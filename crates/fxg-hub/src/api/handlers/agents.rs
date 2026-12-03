//! Per-node ACP agent operations.

use axum::Extension;
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::response::{IntoResponse, Response};
use fxg_protocol::client_api::{AgentLoginRequest, ImportRegistryAgentRequest, ProbeAgentRequest};
use fxg_protocol::common::AgentAction;
use fxg_protocol::settings::CustomAgentConfig;

use crate::api::{ApiState, ClientInfo};

pub(crate) async fn agent_auth_methods(
    State(state): State<ApiState>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
) -> Response {
    match state.hub.agent_auth_methods(&node_id, &agent_id).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn agent_login(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
    Json(request): Json<AgentLoginRequest>,
) -> Response {
    match state
        .hub
        .agent_login(&node_id, &agent_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn probe_agent_config(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
    Json(request): Json<ProbeAgentRequest>,
) -> Response {
    match state
        .hub
        .probe_agent_config(&node_id, &agent_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn refresh_catalog(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
) -> Response {
    match state
        .hub
        .manage_agent(&node_id, AgentAction::RefreshCatalog, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn upsert_custom_agent(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
    Json(config): Json<CustomAgentConfig>,
) -> Response {
    match state
        .hub
        .manage_agent(
            &node_id,
            AgentAction::UpsertCustom {
                agent_id,
                config: Box::new(config),
            },
            client,
        )
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn remove_custom_agent(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
) -> Response {
    match state
        .hub
        .manage_agent(&node_id, AgentAction::RemoveCustom { agent_id }, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn import_registry_agent(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
    Json(request): Json<ImportRegistryAgentRequest>,
) -> Response {
    match state
        .hub
        .manage_agent(
            &node_id,
            AgentAction::ImportRegistryAgent {
                agent_id,
                extension: request.extension,
            },
            client,
        )
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}
