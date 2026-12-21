//! Hub plugin management and plugin host-bridge REST endpoints.

use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use fxg_protocol::PluginId;
use fxg_protocol::plugin::{
    PluginInspectRequest, PluginInstallRequest, PluginKvGetResponse, PluginKvSetRequest,
    PluginListResponse, PluginRpcRequest, PluginUpdateRequest,
};

use crate::api::{ApiError, ApiState, ClientInfo};

/// `GET /api/v1/plugins`
pub(crate) async fn list_plugins(State(state): State<ApiState>) -> Response {
    match state.hub.list_plugins().await {
        Ok(plugins) => Json(PluginListResponse { plugins }).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `POST /api/v1/plugins/inspect`
pub(crate) async fn inspect_plugin(
    State(state): State<ApiState>,
    Json(request): Json<PluginInspectRequest>,
) -> Response {
    match state.hub.inspect_plugin(&request.path).await {
        Ok(manifest) => Json(manifest).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `POST /api/v1/plugins/install`
pub(crate) async fn install_plugin(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<PluginInstallRequest>,
) -> Response {
    match state.hub.install_plugin(&request, &client).await {
        Ok(plugin) => (StatusCode::CREATED, Json(plugin)).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `PATCH /api/v1/plugins/{plugin_id}`
pub(crate) async fn update_plugin(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(plugin_id): UrlPath<String>,
    Json(request): Json<PluginUpdateRequest>,
) -> Response {
    match state
        .hub
        .update_plugin(&PluginId::new(plugin_id), &request, &client)
        .await
    {
        Ok(plugin) => Json(plugin).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `DELETE /api/v1/plugins/{plugin_id}`
pub(crate) async fn delete_plugin(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(plugin_id): UrlPath<String>,
) -> Response {
    match state
        .hub
        .delete_plugin(&PluginId::new(plugin_id), &client)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `GET /api/v1/plugins/{plugin_id}/ui` (self-contained HTML panel).
pub(crate) async fn plugin_ui(
    State(state): State<ApiState>,
    UrlPath(plugin_id): UrlPath<String>,
) -> Response {
    match state.hub.plugin_ui_html(&PluginId::new(plugin_id)).await {
        Ok(html) => {
            let mut response = Response::new(Body::from(html));
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(
                    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'",
                ),
            );
            response
        }
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `GET /api/v1/plugins/{plugin_id}/kv/{key}`
pub(crate) async fn plugin_kv_get(
    State(state): State<ApiState>,
    UrlPath((plugin_id, key)): UrlPath<(String, String)>,
) -> Response {
    match state
        .hub
        .plugin_kv_get(&PluginId::new(plugin_id), &key)
        .await
    {
        Ok(value) => Json(PluginKvGetResponse { value }).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `PUT /api/v1/plugins/{plugin_id}/kv/{key}`
pub(crate) async fn plugin_kv_set(
    State(state): State<ApiState>,
    UrlPath((plugin_id, key)): UrlPath<(String, String)>,
    Json(request): Json<PluginKvSetRequest>,
) -> Response {
    match state
        .hub
        .plugin_kv_set(&PluginId::new(plugin_id), &key, &request)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// `POST /api/v1/plugins/{plugin_id}/rpc`
pub(crate) async fn plugin_rpc(
    State(state): State<ApiState>,
    UrlPath(plugin_id): UrlPath<String>,
    Json(request): Json<PluginRpcRequest>,
) -> Response {
    match state
        .hub
        .plugin_rpc(&PluginId::new(plugin_id), &request)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}
