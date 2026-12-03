//! Hub administration: tokens, kill switch, shutdown and Web Push.

use axum::Extension;
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use fxg_protocol::client_api::{IssueNodeTokenRequest, KillSwitchRequest, PushSubscribeRequest};

use crate::api::{ApiState, ClientInfo};

pub(crate) async fn rotate_auth_token(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    match state.hub.rotate_web_auth_token(client).await {
        Ok(response) => {
            // The old token is invalidated immediately. Set the new cookie in
            // the same response so a browser never has to re-login (and cannot
            // be locked out if a follow-up request fails).
            let cookie = crate::api::session::set_cookie(&response.token);
            let mut response = Json(response).into_response();
            match cookie.parse() {
                Ok(value) => {
                    response.headers_mut().insert(header::SET_COOKIE, value);
                }
                Err(err) => {
                    tracing::warn!("failed to build the rotated session cookie: {err}");
                }
            }
            response
        }
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn node_tokens(State(state): State<ApiState>) -> Response {
    match state.hub.node_tokens().await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn issue_node_token(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<IssueNodeTokenRequest>,
) -> Response {
    match state.hub.issue_node_token(request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn revoke_node_token(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
) -> Response {
    match state.hub.revoke_node_token(&node_id, client).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn kill_switch(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<KillSwitchRequest>,
) -> Response {
    let reason = if request.reason.trim().is_empty() {
        "kill switch".to_owned()
    } else {
        request.reason
    };
    match state.hub.kill_switch(&reason, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn shutdown(State(state): State<ApiState>) -> Response {
    state.hub.request_shutdown();
    Json(fxg_protocol::client_api::ShutdownResponse { ok: true }).into_response()
}

pub(crate) async fn push_subscribe(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<PushSubscribeRequest>,
) -> Response {
    match state.hub.push_subscribe(request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}
