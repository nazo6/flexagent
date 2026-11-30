//! FlexAgent shared client API layer (`fxg-api`).
//!
//! The hub (`fxg hub start`, `:8080`) and the node's local web server
//! (`fxg node start`, `127.0.0.1:7860`) expose **exactly the same API paths and WebSocket format**
//! (design: `docs/03-protocol-and-api.md` §3).
//!
//! The differences between the two (who owns the DB, how commands execute, whether node relay
//! is involved) are confined to implementations of the [`ClientApiBackend`] trait.
//!
//! - REST handlers: `handlers`
//! - Backend trait and shared types: `backend`
//! - REST / WS error type: `error`
//! - Client WS (`/api/v1/client/ws`): `ws`
//! - PTY WS (`/api/v1/pty/ws`): `pty`
//! - Address publication (`node.addr` / `hub.addr`): [`addr`]
//! - Security (Host / Origin / Token validation): `security`
//! - Token generation and comparison: [`auth`]
//! - Web Push delivery: [`push`]
//! - Graceful shutdown helpers: [`shutdown`]

// Migration baseline: remove this crate-level allow as Phase 1 of
// `docs/proposals/2026-11-08-type-safety-plan.md` lands.
#![allow(
    clippy::wildcard_enum_match_arm,
    reason = "type-safety migration baseline; see docs/06-type-safety.md"
)]

pub mod addr;
pub mod auth;
mod backend;
mod counters;
pub(crate) mod diagnostics;
mod error;
mod handlers;
mod pty;
pub mod push;
mod request_context;
mod security;
mod session;
pub mod shutdown;
mod static_ui;
mod ws;

use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::extract::ws::{Message, WebSocket};
use axum::http::{HeaderMap, header};
use axum::middleware;
use axum::routing::{delete, get, patch, post, put};
use futures_util::SinkExt;
use fxg_protocol::client_api::ServerWsMessage;
use fxg_protocol::events::SessionEventBatch;

pub use backend::{ClientApiBackend, ClientCommand, ClientEvent, ClientInfo, SystemExtras};
pub use counters::{CounterKind, DiagnosticsCounters};
pub use diagnostics::resolve_log_file;
pub use error::ApiError;
pub use pty::{
    PTY_CHANNEL_CAPACITY, PtyChannelError, PtyChannelEvent, PtyOpenOutcome, PtyOpenParams,
    subscribe_with_replay,
};
pub use ws::REPLAY_BATCH_SIZE;

use handlers::admin::{
    issue_node_token, kill_switch, node_tokens, push_subscribe, revoke_node_token,
    rotate_auth_token, shutdown,
};
use handlers::agent_management::{
    management as agent_management, mcp_action, mcp_remove, mcp_upsert,
};
use handlers::agent_usage::usage as agent_usage;
use handlers::agents::{
    agent_auth_methods, agent_login, import_registry_agent, list_agents, probe_agent_config,
    refresh_catalog, remove_custom_agent, upsert_custom_agent,
};
use handlers::drafts::{create_draft, delete_draft, get_draft, list_drafts, update_draft};
use handlers::nodes::{node_audit_logs, node_diagnostics, node_shutdown};
use handlers::projects::{
    add_project, create_worktree, delete_provisioner, inspect_project, link_project, list_nodes,
    list_projects, list_provisioners, list_worktrees, prune_worktrees, remove_worktree,
    scan_projects, test_provisioner, unlink_project, upsert_provisioner,
};
use handlers::sessions::{
    audit_logs, control_session, create_session, delete_session, import_session,
    list_external_sessions, list_sessions, rename_session, respond_elicitation, respond_permission,
    resume_session, search, send_prompt, session_detail, session_diff, session_events,
    update_session_organization,
};
use handlers::settings::{
    browse_fs, clear_pairing, delete_hub_secret, delete_node_secret, hub_secrets, hub_settings,
    list_agents_node, node_secrets, node_settings, test_pairing, update_agent_settings,
    update_hub_settings, update_node_settings, update_pairing, upsert_hub_secret,
    upsert_node_secret,
};
use handlers::stream::{client_ws, pty_ws};
use handlers::system::{auth_login, auth_logout, diagnostics, healthz, meta, readyz, system_info};
use handlers::terminals::list_terminals;
use handlers::workspace::{
    workspace_fs_file, workspace_fs_list, workspace_fs_search, workspace_git_commit,
    workspace_git_diff, workspace_git_pull, workspace_git_push, workspace_git_status,
};

/// Returns a header value as `&str` (`None` for a missing or non-UTF-8 value).
// `Result::ok` is disallowed by the error-handling policy, so the explicit
// match below is intentional.
#[allow(clippy::manual_ok_err)]
pub fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    match headers.get(name) {
        Some(value) => match value.to_str() {
            Ok(value) => Some(value),
            Err(_) => None,
        },
        None => None,
    }
}

/// Router construction options.
#[derive(Debug, Clone)]
pub struct ClientApiOptions {
    /// The port actually bound (for Host / Origin validation of localhost / 127.0.0.1)
    pub port: u16,
    /// Hosts allowed in addition to the `localhost` family
    /// (the hub's `[hub] allowed_hosts`, the node's `[node] allowed_hosts`)
    pub extra_allowed_hosts: Vec<String>,
    /// Origins allowed in addition to the same origin
    /// (the hub's `[hub] allowed_origins`, the node's `[node] allowed_origins`)
    pub extra_allowed_origins: Vec<String>,
}

/// Shared state for the router.
#[derive(Clone)]
pub struct ClientApiState<B: ClientApiBackend> {
    /// Backend implementation
    pub backend: B,
    /// Security configuration
    pub options: Arc<ClientApiOptions>,
}

/// Unauthenticated connection metadata endpoint (`GET /api/v1/meta`).
///
/// The security middleware ([`security::security`]) exempts only this path from authentication
/// (Host / Origin validation still applies).
pub(crate) const META_PATH: &str = "/api/v1/meta";

/// Builds the shared Client REST / WS / PTY WS router.
///
/// The caller must serve it with
/// `axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())`
/// (so the client IP is recorded in audit logs).
pub fn client_router<B: ClientApiBackend>(backend: B, options: ClientApiOptions) -> Router {
    let state = ClientApiState {
        backend,
        options: Arc::new(options),
    };
    let api = Router::new()
        .route(META_PATH, get(meta::<B>))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz::<B>))
        .route("/api/v1/system/info", get(system_info::<B>))
        .route("/api/v1/system/kill-switch", post(kill_switch::<B>))
        .route("/api/v1/system/shutdown", post(shutdown::<B>))
        .route("/api/v1/diagnostics", get(diagnostics::<B>))
        .route("/api/v1/auth/login", post(auth_login::<B>))
        .route("/api/v1/auth/logout", post(auth_logout::<B>))
        .route("/api/v1/projects", get(list_projects::<B>))
        .route(
            "/api/v1/drafts",
            get(list_drafts::<B>).post(create_draft::<B>),
        )
        .route(
            "/api/v1/drafts/{draft_id}",
            get(get_draft::<B>)
                .patch(update_draft::<B>)
                .delete(delete_draft::<B>),
        )
        .route(
            "/api/v1/projects/{project_id}/worktrees",
            get(list_worktrees::<B>)
                .post(create_worktree::<B>)
                .delete(remove_worktree::<B>),
        )
        .route(
            "/api/v1/projects/{project_id}/worktrees/prune",
            post(prune_worktrees::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/scan",
            post(scan_projects::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/link",
            post(link_project::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/unlink",
            post(unlink_project::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/inspect",
            post(inspect_project::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/add",
            post(add_project::<B>),
        )
        .route("/api/v1/agents", get(list_agents::<B>))
        .route(
            "/api/v1/nodes/{node_id}/agents/refresh",
            post(refresh_catalog::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/custom/{agent_id}",
            put(upsert_custom_agent::<B>).delete(remove_custom_agent::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/registry/{agent_id}/import",
            post(import_registry_agent::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/probe",
            post(probe_agent_config::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/auth-methods",
            get(agent_auth_methods::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/login",
            post(agent_login::<B>),
        )
        .route(
            "/api/v1/nodes/tokens",
            get(node_tokens::<B>).post(issue_node_token::<B>),
        )
        .route(
            "/api/v1/nodes/tokens/{node_id}",
            delete(revoke_node_token::<B>),
        )
        .route("/api/v1/auth/rotate-token", post(rotate_auth_token::<B>))
        .route("/api/v1/nodes", get(list_nodes::<B>))
        .route(
            "/api/v1/nodes/{node_id}/diagnostics",
            get(node_diagnostics::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/audit/logs",
            get(node_audit_logs::<B>),
        )
        .route("/api/v1/nodes/{node_id}/shutdown", post(node_shutdown::<B>))
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/management",
            get(agent_management::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/usage",
            get(agent_usage::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/management/mcp/{name}",
            put(mcp_upsert::<B>).delete(mcp_remove::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/management/mcp/{name}/{action}",
            post(mcp_action::<B>),
        )
        .route("/api/v1/nodes/{node_id}/fs/browse", get(browse_fs::<B>))
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/list",
            get(workspace_fs_list::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/file",
            get(workspace_fs_file::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/search",
            get(workspace_fs_search::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/status",
            get(workspace_git_status::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/diff",
            get(workspace_git_diff::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/commit",
            post(workspace_git_commit::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/pull",
            post(workspace_git_pull::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/push",
            post(workspace_git_push::<B>),
        )
        .route(
            "/api/v1/hub/settings",
            get(hub_settings::<B>).patch(update_hub_settings::<B>),
        )
        .route("/api/v1/nodes/{node_id}/settings", get(node_settings::<B>))
        .route(
            "/api/v1/nodes/{node_id}/settings/node",
            patch(update_node_settings::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/agents",
            patch(update_agent_settings::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/pairing",
            put(update_pairing::<B>).delete(clear_pairing::<B>),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/pairing/test",
            post(test_pairing::<B>),
        )
        .route("/api/v1/hub/secrets", get(hub_secrets::<B>))
        .route(
            "/api/v1/hub/secrets/{secret_id}",
            put(upsert_hub_secret::<B>).delete(delete_hub_secret::<B>),
        )
        .route("/api/v1/nodes/{node_id}/secrets", get(node_secrets::<B>))
        .route(
            "/api/v1/nodes/{node_id}/secrets/{secret_id}",
            put(upsert_node_secret::<B>).delete(delete_node_secret::<B>),
        )
        .route("/api/v1/nodes/{node_id}/agents", get(list_agents_node::<B>))
        .route("/api/v1/provisioners", get(list_provisioners::<B>))
        .route(
            "/api/v1/provisioners/{provisioner}",
            put(upsert_provisioner::<B>).delete(delete_provisioner::<B>),
        )
        .route(
            "/api/v1/provisioners/{provisioner}/test",
            post(test_provisioner::<B>),
        )
        .route(
            "/api/v1/sessions",
            get(list_sessions::<B>).post(create_session::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/events",
            get(session_events::<B>),
        )
        .route("/api/v1/sessions/import", post(import_session::<B>))
        .route(
            "/api/v1/sessions/external",
            get(list_external_sessions::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/prompt",
            post(send_prompt::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/control",
            post(control_session::<B>),
        )
        .route("/api/v1/sessions/{session_id}/diff", get(session_diff::<B>))
        .route(
            "/api/v1/sessions/{session_id}/permissions/{request_id}/respond",
            post(respond_permission::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/elicitations/{elicitation_id}/respond",
            post(respond_elicitation::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/resume",
            post(resume_session::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/title",
            post(rename_session::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}/organization",
            patch(update_session_organization::<B>),
        )
        .route(
            "/api/v1/sessions/{session_id}",
            get(session_detail::<B>).delete(delete_session::<B>),
        )
        .route("/api/v1/search", get(search::<B>))
        .route("/api/v1/push/subscribe", post(push_subscribe::<B>))
        .route("/api/v1/audit/logs", get(audit_logs::<B>))
        .route("/api/v1/terminals", get(list_terminals::<B>))
        .route("/api/v1/client/ws", get(client_ws::<B>))
        .route("/api/v1/pty/ws", get(pty_ws::<B>))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security::security::<B>,
        ))
        .layer(middleware::from_fn(request_context::request_context))
        .with_state(state);
    // Serve the embedded Web UI (SPA) for every non-API path.
    // It sits outside the security middleware (the UI assets themselves need no token).
    api.fallback(get(static_ui::serve_ui))
}

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------

/// Shared helper for sending over WS (`send_json`).
#[allow(
    clippy::result_unit_err,
    reason = "the caller treats any failure as a disconnected socket"
)]
pub async fn send_ws_json<T: serde::Serialize>(
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    message: &T,
) -> Result<(), ()> {
    let text = serde_json::to_string(message).map_err(|err| {
        tracing::warn!("failed to encode ws message: {err}");
    })?;
    sender
        .send(Message::Text(text.into()))
        .await
        .map_err(|err| {
            tracing::debug!("ws send failed: {err}");
        })
}

/// Sends all events from `cursor` onward as `SessionEventBatch` messages.
pub(crate) async fn replay_events<B: ClientApiBackend>(
    backend: &B,
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    cursor: &mut u64,
) -> Result<(), String> {
    loop {
        let batch: SessionEventBatch = backend
            .db()
            .events_after_cursor(*cursor, REPLAY_BATCH_SIZE)
            .await
            .map_err(|err| {
                tracing::warn!("failed to load events for replay: {err}");
                format!("failed to load events for replay: {err}")
            })?;
        if batch.events.is_empty() {
            return Ok(());
        }
        let full_batch = batch.events.len() as u32 >= REPLAY_BATCH_SIZE;
        *cursor = (*cursor).max(batch.cursor);
        send_ws_json(
            sender,
            &ServerWsMessage::EventBatch {
                events: batch.events,
                cursor: batch.cursor,
            },
        )
        .await
        .map_err(|()| "failed to send replayed events".to_owned())?;
        if !full_batch {
            return Ok(());
        }
    }
}

/// Whether the `Request` is a WebSocket upgrade.
pub(crate) fn is_websocket_upgrade(request: &Request) -> bool {
    header_str(request.headers(), header::UPGRADE)
        .map(|value| value.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false)
}
