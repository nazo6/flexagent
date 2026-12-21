//! Hub Client API layer (`REST` / `Client WS` / `PTY WS`).
//!
//! The hub (`fxg hub start`, `:8080`) owns the sole client-facing surface
//! (design: `docs/03-protocol-and-api.md` §3).
//!
//! - REST handlers: `handlers`
//! - REST / WS error type: `error`
//! - Client WS (`/api/v1/client/ws`): `ws`
//! - PTY WS (`/api/v1/pty/ws`): `pty`
//! - Security (Host / Origin / Token validation): `security`

pub(crate) mod diagnostics;
pub(crate) mod error;
pub(crate) mod handlers;
pub(crate) mod pty;
pub(crate) mod request_context;
pub(crate) mod security;
pub(crate) mod session;
pub(crate) mod static_ui;
pub(crate) mod ws;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::Request;
use axum::extract::ws::{Message, WebSocket};
use axum::http::{HeaderMap, header};
use axum::middleware;
use axum::routing::{delete, get, patch, post, put};
use futures_util::SinkExt;
use fxg_protocol::client_api::{ClientWsMessage, ServerWsMessage};
use fxg_protocol::common::{ClientSource, PromptInput, SessionControlAction};
use fxg_protocol::events::{SessionEventBatch, SessionEventEnvelope};
use fxg_protocol::{CommandId, DraftId, SessionId};

pub use error::ApiError;
pub use ws::REPLAY_BATCH_SIZE;

use crate::state::HubState;

/// Information about the connected client (for audit logs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    /// Source IP address
    pub ip: String,
    /// User-Agent
    pub user_agent: Option<String>,
    /// Auth subject (`bearer` / `cookie` / `local`)
    pub auth_subject: String,
}

impl ClientInfo {
    /// Builds from request headers, peer address (`local` when ConnectInfo is absent),
    /// and the authenticated subject determined by the security middleware.
    pub fn from_request(headers: &HeaderMap, addr: Option<SocketAddr>, auth_subject: &str) -> Self {
        Self {
            ip: addr
                .map(|addr| addr.ip().to_string())
                .unwrap_or_else(|| "local".to_owned()),
            user_agent: header_str(headers, header::USER_AGENT).map(str::to_owned),
            auth_subject: auth_subject.to_owned(),
        }
    }

    /// Value stored in `audit_logs.auth_subject`.
    pub fn audit_subject(&self) -> String {
        format!("{}:{}", self.auth_subject, self.ip)
    }
}

/// Live event delivered over Client WS.
#[derive(Debug, Clone)]
pub enum ClientEvent {
    /// Event already persisted (cursor committed in `hub.db`)
    Persisted {
        /// Event body
        event: Box<SessionEventEnvelope>,
        /// `session_events.cursor` (delta resume cursor)
        cursor: u64,
    },
    /// Ephemeral chunk mid-stream (not persisted)
    StreamDelta {
        /// Target session ID
        session_id: SessionId,
        /// Delta body
        delta: fxg_protocol::common::StreamDeltaPayload,
    },
    /// Project registry or node bindings changed on the server
    ProjectsUpdated,
    /// A draft was created, updated, or deleted in `hub.db`
    DraftChanged {
        /// Draft ID
        draft_id: DraftId,
        /// Revision after the change
        revision: u64,
        /// Whether the draft was deleted (tombstone)
        deleted: bool,
    },
    /// Non-persisted session list state changed outside the event log (for
    /// example after the WS subscription lagged).
    SessionsInvalidated,
    /// A session's archive / pin state changed in `hub.db`
    SessionOrganizationChanged {
        /// Target session ID
        session_id: SessionId,
        /// Archive time (Unix epoch ms)
        archived_at: Option<i64>,
        /// Pin time (Unix epoch ms)
        pinned_at: Option<i64>,
    },
}

/// Session operation command over Client WS (excluding `Subscribe` / `Ping`).
#[derive(Debug, Clone, PartialEq)]
pub enum ClientCommand {
    /// Prompt submission
    SendPrompt {
        /// Correlation ID
        command_id: CommandId,
        /// Target session ID
        session_id: SessionId,
        /// Prompt body and attachments
        input: PromptInput,
        /// Source (`cli` / `web` / `android`)
        client_source: ClientSource,
    },
    /// Mode switch / configuration change / cancel / kill
    ControlSession {
        /// Correlation ID
        command_id: CommandId,
        /// Target session ID
        session_id: SessionId,
        /// Operation to perform
        action: SessionControlAction,
    },
}

impl ClientCommand {
    /// Extracts a command from a WS message (`Subscribe` / `Ping` yield `None`).
    pub fn from_message(message: &ClientWsMessage) -> Option<Self> {
        match message {
            ClientWsMessage::SendPrompt {
                command_id,
                session_id,
                input,
                client_source,
            } => Some(Self::SendPrompt {
                command_id: command_id.clone(),
                session_id: session_id.clone(),
                input: input.clone(),
                client_source: client_source.clone(),
            }),
            ClientWsMessage::ControlSession {
                command_id,
                session_id,
                action,
            } => Some(Self::ControlSession {
                command_id: command_id.clone(),
                session_id: session_id.clone(),
                action: action.clone(),
            }),
            ClientWsMessage::Subscribe { .. } | ClientWsMessage::Ping => None,
        }
    }

    /// Correlation ID.
    pub fn command_id(&self) -> &CommandId {
        match self {
            Self::SendPrompt { command_id, .. } | Self::ControlSession { command_id, .. } => {
                command_id
            }
        }
    }
}

/// Returns a header value as `&str` (`None` for a missing or non-UTF-8 value).
// `Result::ok` is disallowed by the error-handling policy, so the explicit
// match below is intentional.
#[allow(clippy::manual_ok_err)]
pub(crate) fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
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
    /// Hosts allowed in addition to the `localhost` family (`[hub] allowed_hosts`)
    pub extra_allowed_hosts: Vec<String>,
    /// Origins allowed in addition to the same origin (`[hub] allowed_origins`)
    pub extra_allowed_origins: Vec<String>,
}

/// Shared state for the client API router.
#[derive(Clone)]
pub(crate) struct ApiState {
    /// Hub state
    pub hub: HubState,
    /// Security configuration
    pub options: Arc<ClientApiOptions>,
}

/// Builds the Hub Client REST / WS / PTY WS router.
///
/// The caller must serve it with
/// `axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())`
/// (so the client IP is recorded in audit logs).
/// Workspace file write body ceiling at the hub (the node caps text at 2 MiB;
/// this leaves room for JSON escaping and the path). Axum's default is 2 MiB,
/// which would reject a legal save.
const WORKSPACE_WRITE_BODY_LIMIT: usize = 8 * 1024 * 1024;
/// Draft blob upload body ceiling (10 MiB decoded + Base64/JSON overhead).
const DRAFT_BLOB_UPLOAD_BODY_LIMIT: usize = 16 * 1024 * 1024;

pub fn client_router(hub: HubState, options: ClientApiOptions) -> Router {
    let state = ApiState {
        hub,
        options: Arc::new(options),
    };
    let api = Router::new()
        .route("/healthz", get(handlers::system::healthz))
        .route("/readyz", get(handlers::system::readyz))
        .route("/api/v1/system/info", get(handlers::system::system_info))
        .route(
            "/api/v1/system/kill-switch",
            post(handlers::admin::kill_switch),
        )
        .route("/api/v1/system/shutdown", post(handlers::admin::shutdown))
        .route("/api/v1/diagnostics", get(handlers::system::diagnostics))
        .route("/api/v1/auth/login", post(handlers::system::auth_login))
        .route("/api/v1/auth/logout", post(handlers::system::auth_logout))
        .route("/api/v1/projects", get(handlers::projects::list_projects))
        .route(
            "/api/v1/projects/{project_id}/overview",
            get(handlers::projects::project_overview),
        )
        .route(
            "/api/v1/drafts",
            get(handlers::drafts::list_drafts).post(handlers::drafts::create_draft),
        )
        .route(
            "/api/v1/drafts/blobs",
            post(handlers::drafts::upload_blob)
                .layer(DefaultBodyLimit::max(DRAFT_BLOB_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/v1/drafts/blobs/{sha256}",
            get(handlers::drafts::get_blob),
        )
        .route(
            "/api/v1/drafts/{draft_id}",
            get(handlers::drafts::get_draft)
                .patch(handlers::drafts::update_draft)
                .delete(handlers::drafts::delete_draft),
        )
        .route("/api/v1/plugins", get(handlers::plugins::list_plugins))
        .route(
            "/api/v1/plugins/inspect",
            post(handlers::plugins::inspect_plugin),
        )
        .route(
            "/api/v1/plugins/install",
            post(handlers::plugins::install_plugin),
        )
        .route(
            "/api/v1/plugins/{plugin_id}",
            axum::routing::patch(handlers::plugins::update_plugin)
                .delete(handlers::plugins::delete_plugin),
        )
        .route(
            "/api/v1/plugins/{plugin_id}/ui",
            get(handlers::plugins::plugin_ui),
        )
        .route(
            "/api/v1/plugins/{plugin_id}/kv/{key}",
            get(handlers::plugins::plugin_kv_get).put(handlers::plugins::plugin_kv_set),
        )
        .route(
            "/api/v1/plugins/{plugin_id}/rpc",
            post(handlers::plugins::plugin_rpc).layer(DefaultBodyLimit::max(
                fxg_protocol::plugin::PLUGIN_RPC_PAYLOAD_MAX_BYTES + 8 * 1024,
            )),
        )
        .route(
            "/api/v1/projects/{project_id}/worktrees",
            get(handlers::projects::list_worktrees)
                .post(handlers::projects::create_worktree)
                .delete(handlers::projects::remove_worktree),
        )
        .route(
            "/api/v1/projects/{project_id}/worktrees/prune",
            post(handlers::projects::prune_worktrees),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/scan",
            post(handlers::projects::scan_projects),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/link",
            post(handlers::projects::link_project),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/unlink",
            post(handlers::projects::unlink_project),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/inspect",
            post(handlers::projects::inspect_project),
        )
        .route(
            "/api/v1/nodes/{node_id}/projects/add",
            post(handlers::projects::add_project),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/refresh",
            post(handlers::agents::refresh_catalog),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/custom/{agent_id}",
            put(handlers::agents::upsert_custom_agent)
                .delete(handlers::agents::remove_custom_agent),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/registry/{agent_id}/import",
            post(handlers::agents::import_registry_agent),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/probe",
            post(handlers::agents::probe_agent_config),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/auth-methods",
            get(handlers::agents::agent_auth_methods),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/login",
            post(handlers::agents::agent_login),
        )
        .route(
            "/api/v1/nodes/tokens",
            get(handlers::admin::node_tokens).post(handlers::admin::issue_node_token),
        )
        .route(
            "/api/v1/nodes/tokens/{node_id}",
            delete(handlers::admin::revoke_node_token),
        )
        .route(
            "/api/v1/auth/rotate-token",
            post(handlers::admin::rotate_auth_token),
        )
        .route("/api/v1/nodes", get(handlers::projects::list_nodes))
        .route(
            "/api/v1/nodes/{node_id}/diagnostics",
            get(handlers::nodes::node_diagnostics),
        )
        .route(
            "/api/v1/nodes/{node_id}/audit/logs",
            get(handlers::nodes::node_audit_logs),
        )
        .route(
            "/api/v1/nodes/{node_id}/shutdown",
            post(handlers::nodes::node_shutdown),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/management",
            get(handlers::agent_management::management),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/usage",
            get(handlers::agent_usage::usage),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/management/mcp/{name}",
            put(handlers::agent_management::mcp_upsert)
                .delete(handlers::agent_management::mcp_remove),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents/{agent_id}/management/mcp/{name}/{action}",
            post(handlers::agent_management::mcp_action),
        )
        .route(
            "/api/v1/nodes/{node_id}/fs/browse",
            get(handlers::settings::browse_fs),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/list",
            get(handlers::workspace::workspace_fs_list),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/file",
            get(handlers::workspace::workspace_fs_file),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/write",
            post(handlers::workspace::workspace_fs_write)
                .layer(DefaultBodyLimit::max(WORKSPACE_WRITE_BODY_LIMIT)),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/grep",
            get(handlers::workspace::workspace_fs_grep),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/fs/search",
            get(handlers::workspace::workspace_fs_search),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/status",
            get(handlers::workspace::workspace_git_status),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/diff",
            get(handlers::workspace::workspace_git_diff),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/commit",
            post(handlers::workspace::workspace_git_commit),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/pull",
            post(handlers::workspace::workspace_git_pull),
        )
        .route(
            "/api/v1/nodes/{node_id}/workspace/git/push",
            post(handlers::workspace::workspace_git_push),
        )
        .route(
            "/api/v1/hub/settings",
            get(handlers::settings::hub_settings).patch(handlers::settings::update_hub_settings),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings",
            get(handlers::settings::node_settings),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/node",
            patch(handlers::settings::update_node_settings),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/agents",
            patch(handlers::settings::update_agent_settings),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/pairing",
            put(handlers::settings::update_pairing).delete(handlers::settings::clear_pairing),
        )
        .route(
            "/api/v1/nodes/{node_id}/settings/pairing/test",
            post(handlers::settings::test_pairing),
        )
        .route("/api/v1/hub/secrets", get(handlers::settings::hub_secrets))
        .route(
            "/api/v1/hub/secrets/{secret_id}",
            put(handlers::settings::upsert_hub_secret)
                .delete(handlers::settings::delete_hub_secret),
        )
        .route(
            "/api/v1/nodes/{node_id}/secrets",
            get(handlers::settings::node_secrets),
        )
        .route(
            "/api/v1/nodes/{node_id}/secrets/{secret_id}",
            put(handlers::settings::upsert_node_secret)
                .delete(handlers::settings::delete_node_secret),
        )
        .route(
            "/api/v1/nodes/{node_id}/agents",
            get(handlers::settings::list_agents_node),
        )
        .route(
            "/api/v1/sessions",
            get(handlers::sessions::list_sessions).post(handlers::sessions::create_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/events",
            get(handlers::sessions::session_events),
        )
        .route(
            "/api/v1/sessions/import",
            post(handlers::sessions::import_session),
        )
        .route(
            "/api/v1/sessions/external",
            get(handlers::sessions::list_external_sessions),
        )
        .route(
            "/api/v1/sessions/{session_id}/prompt",
            post(handlers::sessions::send_prompt),
        )
        .route(
            "/api/v1/sessions/{session_id}/control",
            post(handlers::sessions::control_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/diff",
            get(handlers::sessions::session_diff),
        )
        .route(
            "/api/v1/sessions/{session_id}/permissions/{request_id}/respond",
            post(handlers::sessions::respond_permission),
        )
        .route(
            "/api/v1/sessions/{session_id}/elicitations/{elicitation_id}/respond",
            post(handlers::sessions::respond_elicitation),
        )
        .route(
            "/api/v1/sessions/{session_id}/resume",
            post(handlers::sessions::resume_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/title",
            post(handlers::sessions::rename_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/organization",
            patch(handlers::sessions::update_session_organization),
        )
        .route(
            "/api/v1/sessions/{session_id}",
            get(handlers::sessions::session_detail).delete(handlers::sessions::delete_session),
        )
        .route("/api/v1/search", get(handlers::sessions::search))
        .route(
            "/api/v1/push/subscribe",
            post(handlers::admin::push_subscribe),
        )
        .route("/api/v1/audit/logs", get(handlers::sessions::audit_logs))
        .route(
            "/api/v1/terminals",
            get(handlers::terminals::list_terminals),
        )
        .route("/api/v1/client/ws", get(handlers::stream::client_ws))
        .route("/api/v1/pty/ws", get(handlers::stream::pty_ws))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security::security,
        ))
        .layer(middleware::from_fn(request_context::request_context))
        .with_state(state);
    // Serve the embedded Web UI (SPA) for every non-API path.
    // It sits outside the security middleware (the UI assets themselves need no token).
    api.fallback(get(static_ui::serve_ui))
}

/// Shared helper for sending over WS (`send_json`).
#[allow(
    clippy::result_unit_err,
    reason = "the caller treats any failure as a disconnected socket"
)]
pub(crate) async fn send_ws_json<T: serde::Serialize>(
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
pub(crate) async fn replay_events(
    hub: &HubState,
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    cursor: &mut u64,
) -> Result<(), String> {
    loop {
        let batch: SessionEventBatch = hub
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
