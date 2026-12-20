//! Hub system info, health checks, diagnostics and authentication.

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use fxg_protocol::client_api::{AuthLoginRequest, SystemInfoResponse};
use fxg_protocol::common::ErrorCode;
use fxg_runtime::auth::token_matches;

use crate::api::{ApiError, ApiState, diagnostics, session};

pub(crate) async fn healthz() -> Response {
    (StatusCode::OK, "ok").into_response()
}

pub(crate) async fn readyz(State(state): State<ApiState>) -> Response {
    match state.hub.db().list_projects().await {
        Ok(_) => (StatusCode::OK, "ok").into_response(),
        Err(err) => {
            tracing::warn!("database not ready for /readyz: {err}");
            (StatusCode::SERVICE_UNAVAILABLE, "database not ready").into_response()
        }
    }
}

pub(crate) async fn diagnostics(State(state): State<ApiState>) -> Response {
    Json(diagnostics::build_diagnostics(&state.hub).await).into_response()
}

pub(crate) async fn system_info(State(state): State<ApiState>) -> Response {
    let latest_event_cursor = match state.hub.db().latest_cursor().await {
        Ok(cursor) => cursor,
        Err(err) => return ApiError::from(err).into_response(),
    };
    Json(SystemInfoResponse {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        vapid_public_key: Some(state.hub.push().public_key().to_owned()),
        latest_event_cursor,
    })
    .into_response()
}

/// `POST /api/v1/auth/login`: validates the Web UI's token input and issues the
/// session cookie (`HttpOnly` / `SameSite=Strict`, persisted with `Max-Age`).
///
/// The endpoint itself must also pass the security middleware's authentication
/// (`Authorization: Bearer`), so the token in the body is only re-validated.
pub(crate) async fn auth_login(
    State(state): State<ApiState>,
    Json(request): Json<AuthLoginRequest>,
) -> Response {
    let token = request.token.trim();
    if !token_matches(&state.hub.auth_token(), token) {
        return ApiError::from_code(ErrorCode::Unauthorized, "invalid auth token").into_response();
    }
    let cookie = session::set_cookie(token);
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}

/// `POST /api/v1/auth/logout`: expires the session cookie.
pub(crate) async fn auth_logout() -> Response {
    let cookie = session::clear_cookie();
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}
