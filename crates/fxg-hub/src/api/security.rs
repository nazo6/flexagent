//! Hub security middleware (Host / Origin / Token validation).
//!
//! Design: `docs/03-protocol-and-api.md` §3.0 / `docs/01-architecture-and-sync.md` §6.1–§6.3.
//!
//! 1. **Host header validation** (DNS rebinding mitigation): anything other than `localhost` /
//!    `127.0.0.1` / `[::1]` and `[hub] allowed_hosts` gets `403 Forbidden`
//! 2. **Origin header validation** (CSWSH mitigation): on a WebSocket handshake, anything other
//!    than the same origin or `[hub] allowed_origins` gets `403 Forbidden` (non-browser clients
//!    without `Origin` are allowed)
//! 3. **Authentication**: `Authorization: Bearer <auth_token>` or the session cookie
//!    (`Cookie: fxg_session_hub=<auth_token>`, see [`super::session`]).
//!    Unauthenticated requests get `401 Unauthorized` (except `/healthz` and `/readyz`).

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use fxg_runtime::auth::token_matches;

use super::{ApiError, ApiState, ClientInfo, header_str, is_websocket_upgrade};

/// Middleware that validates Host / Origin / Token.
///
/// For authenticated requests it inserts [`ClientInfo`] (source IP / UA / auth subject) into the
/// extensions (handlers receive it as `Extension<ClientInfo>`).
pub(crate) async fn security(
    State(state): State<ApiState>,
    mut request: Request,
    next: Next,
) -> Response {
    if let Some(response) = verify_host(&state, request.headers()) {
        return response;
    }
    if let Some(response) = verify_origin(&state, &request) {
        return response;
    }
    let auth_subject = if is_auth_exempt(&request) {
        "local"
    } else {
        match verify_auth(&state, request.headers()) {
            Ok(subject) => subject,
            Err(response) => return response,
        }
    };
    let info = client_info(&request, auth_subject);
    request.extensions_mut().insert(info);
    next.run(request).await
}

/// Whether the route is exempt from authentication (health probes).
///
/// Host / Origin validation still applies as usual.
fn is_auth_exempt(request: &Request) -> bool {
    request.method() == Method::GET && matches!(request.uri().path(), "/healthz" | "/readyz")
}

/// Builds [`ClientInfo`] from the connection details.
///
/// `ConnectInfo` is inserted into the extensions via `into_make_service_with_connect_info`
/// (treated as `local` when absent, e.g. in tests).
fn client_info(request: &Request, auth_subject: &str) -> ClientInfo {
    let addr = request
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr);
    ClientInfo::from_request(request.headers(), addr, auth_subject)
}

/// Host header validation (DNS rebinding mitigation). Returns an error response on rejection.
fn verify_host(state: &ApiState, headers: &HeaderMap) -> Option<Response> {
    let Some(host) = header_str(headers, header::HOST) else {
        return Some(ApiError::forbidden("missing Host header").into_response());
    };
    if fxg_runtime::is_allowed_host(host, state.options.port, &state.options.extra_allowed_hosts) {
        None
    } else {
        Some(ApiError::forbidden(format!("host not allowed: {host}")).into_response())
    }
}

/// Origin validation for WebSocket handshakes (CSWSH mitigation).
///
/// Non-browser clients (CLI / native) do not send `Origin`, so they are allowed.
fn verify_origin(state: &ApiState, request: &Request) -> Option<Response> {
    if !is_websocket_upgrade(request) {
        return None;
    }
    // Allow requests without an Origin header (non-browser clients)
    let origin = header_str(request.headers(), header::ORIGIN)?;
    let port = state.options.port;
    let allowed = [
        format!("http://localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
        format!("http://[::1]:{port}"),
    ];
    if allowed.iter().any(|candidate| candidate == origin)
        || state
            .options
            .extra_allowed_origins
            .iter()
            .any(|candidate| candidate == origin)
    {
        None
    } else {
        Some(ApiError::forbidden(format!("origin not allowed: {origin}")).into_response())
    }
}

/// Authentication (Bearer header or the session cookie). Returns 401 on rejection.
fn verify_auth(state: &ApiState, headers: &HeaderMap) -> Result<&'static str, Response> {
    let expected = state.hub.auth_token();

    if let Some(value) = header_str(headers, header::AUTHORIZATION)
        && let Some(provided) = value.strip_prefix("Bearer ")
        && token_matches(&expected, provided.trim())
    {
        return Ok("bearer");
    }

    if let Some(cookie_header) = header_str(headers, header::COOKIE)
        && let Some(provided) = extract_cookie(cookie_header, super::session::SESSION_COOKIE_NAME)
        && token_matches(&expected, &provided)
    {
        return Ok("cookie");
    }

    Err(ApiError::new(
        axum::http::StatusCode::UNAUTHORIZED,
        fxg_protocol::common::ErrorCode::Unauthorized,
        "missing or invalid auth token",
    )
    .into_response())
}

/// Extracts the value of the given key from a `Cookie` header.
fn extract_cookie(header: &str, key: &str) -> Option<String> {
    header.split(';').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        if name.trim() == key {
            Some(value.trim().to_owned())
        } else {
            None
        }
    })
}
