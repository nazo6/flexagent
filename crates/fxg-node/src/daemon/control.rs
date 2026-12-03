//! Loopback control API of `fxg node start`.
//!
//! Design: `docs/proposals/2026-11-30-hub-only-client-surface.md` §4.
//!
//! The node serves **no product API**: the hub owns the only client-facing
//! surface (Web UI / REST / Client WS / Web Push). What remains here is process
//! management, which the CLI needs and the hub does not:
//!
//! - `GET /healthz` / `GET /readyz` — liveness (no authentication)
//! - `GET /api/v1/control/info` — version, hub link, Outbox backlog, session count
//! - `GET` / `PUT` / `DELETE /api/v1/control/pairing` — read, set and clear the pairing
//! - `POST /api/v1/control/shutdown` — graceful stop (`fxg node stop`)
//!
//! Everything binds to loopback. Authentication is a `Bearer` token from
//! `<data>/node/auth_token`; the `Host` header is validated against the loopback
//! family plus the configured `[node] allowed_hosts`. No cookies and no `Origin`
//! checks are needed: no browser ever talks to this API.

use std::net::SocketAddr;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use fxg_db::Db;
use fxg_protocol::client_api::{NodeControlInfo, NodeControlPairing};
use fxg_protocol::settings::UpdatePairingRequest;
use serde::Deserialize;
use tokio::sync::watch;

use super::DaemonState;
use super::ops::AuditSource;

/// Starts the control API (runs until a shutdown request arrives).
pub async fn serve(
    state: DaemonState,
    listener: tokio::net::TcpListener,
    mut shutdown: watch::Receiver<bool>,
) {
    let http_addr = listener
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], 0)));
    let app = router(state, http_addr);
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        if let Err(err) = shutdown.changed().await {
            tracing::debug!("shutdown sender dropped; stopping the control API: {err}");
        }
    });
    tracing::info!(addr = %http_addr, "node control API listening");
    if let Err(err) = server.await {
        tracing::error!("node control API stopped: {err}");
    }
}

/// Builds the control router (`pub(crate)` so tests can use it directly).
pub(crate) fn router(state: DaemonState, http_addr: SocketAddr) -> Router {
    let options = ControlOptions {
        port: http_addr.port(),
        extra_allowed_hosts: state.config().allowed_hosts.clone(),
        token: state.auth_token(),
    };
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/v1/control/info", get(info))
        .route(
            "/api/v1/control/pairing",
            get(pairing).put(update_pairing).delete(clear_pairing),
        )
        .route("/api/v1/control/shutdown", post(shutdown))
        .layer(middleware::from_fn_with_state(
            options.clone(),
            authenticate,
        ))
        .with_state(ControlState { daemon: state })
}

#[derive(Clone)]
struct ControlState {
    daemon: DaemonState,
}

#[derive(Clone)]
struct ControlOptions {
    port: u16,
    extra_allowed_hosts: Vec<String>,
    token: String,
}

async fn healthz() -> Response {
    (StatusCode::OK, "ok").into_response()
}

async fn readyz(State(state): State<ControlState>) -> Response {
    match state.daemon.db().list_projects().await {
        Ok(_) => (StatusCode::OK, "ok").into_response(),
        Err(err) => {
            // `readyz` is unauthenticated: log the cause and answer with a fixed
            // body so the database error text does not leak.
            tracing::warn!("readiness probe failed: {err}");
            (StatusCode::SERVICE_UNAVAILABLE, "database not ready").into_response()
        }
    }
}

async fn info(State(state): State<ControlState>) -> Response {
    let daemon = &state.daemon;
    let unsynced_event_count = match daemon.db().unsynced_event_count().await {
        Ok(count) => count,
        Err(err) => return db_error(err),
    };
    let last_synced_at = match daemon.db().last_synced_at().await {
        Ok(value) => value,
        Err(err) => return db_error(err),
    };
    let session_count = match count_sessions(daemon.db()).await {
        Ok(count) => count,
        Err(err) => return db_error(err),
    };
    Json(NodeControlInfo {
        node_id: daemon.node_id().into(),
        version: daemon.version().to_owned(),
        hub_link: daemon.hub_link(),
        unsynced_event_count,
        last_synced_at,
        session_count,
    })
    .into_response()
}

async fn count_sessions(db: &Db) -> Result<u64, fxg_db::DbError> {
    // "Sessions stored on this node" includes archived ones; only tombstones
    // are excluded (by the filter).
    let filter = fxg_db::queries::SessionFilter {
        archive_state: fxg_protocol::common::ArchiveState::All,
        ..Default::default()
    };
    let page = db.list_session_page(&filter).await?;
    Ok(page.sessions.len() as u64)
}

async fn pairing(State(state): State<ControlState>) -> Response {
    match state.daemon.pairing_settings().await {
        Ok(settings) => Json(NodeControlPairing {
            hub_url: settings.hub_url,
            token_configured: settings.token_configured,
            revision: settings.revision,
            connection: settings.connection,
        })
        .into_response(),
        Err(err) => control_error(StatusCode::INTERNAL_SERVER_ERROR, err),
    }
}

async fn update_pairing(
    State(state): State<ControlState>,
    Json(request): Json<UpdatePairingRequest>,
) -> Response {
    match state
        .daemon
        .update_pairing(&request, &AuditSource::local())
        .await
    {
        Ok(settings) => Json(NodeControlPairing {
            hub_url: settings.hub_url,
            token_configured: settings.token_configured,
            revision: settings.revision,
            connection: settings.connection,
        })
        .into_response(),
        Err(err) => control_error(StatusCode::BAD_REQUEST, err),
    }
}

/// `DELETE /api/v1/control/pairing?expected_revision=N`.
#[derive(Debug, Deserialize)]
struct ClearPairingQuery {
    expected_revision: u64,
}

async fn clear_pairing(
    State(state): State<ControlState>,
    axum::extract::Query(query): axum::extract::Query<ClearPairingQuery>,
) -> Response {
    match state
        .daemon
        .clear_pairing(query.expected_revision, &AuditSource::local())
        .await
    {
        Ok(settings) => Json(NodeControlPairing {
            hub_url: settings.hub_url,
            token_configured: settings.token_configured,
            revision: settings.revision,
            connection: settings.connection,
        })
        .into_response(),
        Err(err) => control_error(StatusCode::BAD_REQUEST, err),
    }
}

async fn shutdown(State(state): State<ControlState>) -> Response {
    state.daemon.request_shutdown();
    (StatusCode::ACCEPTED, "shutting down").into_response()
}

fn db_error(err: fxg_db::DbError) -> Response {
    control_error(StatusCode::INTERNAL_SERVER_ERROR, err.into())
}

fn control_error(status: StatusCode, err: crate::error::NodeError) -> Response {
    let body = fxg_protocol::client_api::ApiErrorResponse { error: err.info() };
    (status, Json(body)).into_response()
}

/// Middleware: `Host` validation (loopback + configured hosts) and `Bearer` auth.
///
/// No `Origin` check and no cookie: nothing in a browser talks to this API.
async fn authenticate(
    State(options): State<ControlOptions>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(response) = verify_host(&options, request.headers()) {
        return response;
    }
    if !is_health_probe(&request) && !verify_token(&options, request.headers()) {
        return (StatusCode::UNAUTHORIZED, "invalid or missing bearer token").into_response();
    }
    next.run(request).await
}

fn is_health_probe(request: &Request) -> bool {
    request.method() == axum::http::Method::GET
        && matches!(request.uri().path(), "/healthz" | "/readyz")
}

fn verify_token(options: &ControlOptions, headers: &HeaderMap) -> bool {
    let Some(value) = headers.get(header::AUTHORIZATION) else {
        return false;
    };
    let Ok(value) = value.to_str() else {
        return false;
    };
    let Some(provided) = value.strip_prefix("Bearer ") else {
        return false;
    };
    super::token_matches(&options.token, provided.trim())
}

fn verify_host(options: &ControlOptions, headers: &HeaderMap) -> Option<Response> {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let Some(host) = host else {
        return Some((StatusCode::FORBIDDEN, "missing Host header").into_response());
    };
    let port = options.port;
    let loopback = [
        format!("localhost:{port}"),
        format!("127.0.0.1:{port}"),
        format!("[::1]:{port}"),
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "[::1]".to_owned(),
    ];
    if loopback
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(host))
        || options
            .extra_allowed_hosts
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(host))
    {
        None
    } else {
        Some((StatusCode::FORBIDDEN, format!("host not allowed: {host}")).into_response())
    }
}
