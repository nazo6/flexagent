//! Generic agent-native management (relayed to the target node).

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::response::{IntoResponse, Response};
use fxg_protocol::client_api::{AgentMcpAction, AgentMcpDefinition};

use crate::api::{ApiError, ApiState};

pub(crate) async fn management(
    State(state): State<ApiState>,
    UrlPath((node_id, agent_id)): UrlPath<(String, String)>,
) -> Response {
    match state.hub.agent_management(&node_id, &agent_id).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn mcp_action(
    State(state): State<ApiState>,
    UrlPath((node_id, agent_id, name, action)): UrlPath<(String, String, String, String)>,
) -> Response {
    let action = match action.as_str() {
        "connect" => AgentMcpAction::Connect,
        "disconnect" => AgentMcpAction::Disconnect,
        _ => {
            return ApiError::from_code(
                fxg_protocol::common::ErrorCode::InvalidState,
                format!("unknown agent MCP action: {action}"),
            )
            .into_response();
        }
    };
    match state
        .hub
        .agent_mcp_action(&node_id, &agent_id, &name, action)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn mcp_upsert(
    State(state): State<ApiState>,
    UrlPath((node_id, agent_id, name)): UrlPath<(String, String, String)>,
    Json(definition): Json<AgentMcpDefinition>,
) -> Response {
    match state
        .hub
        .agent_mcp_upsert(&node_id, &agent_id, &name, definition)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn mcp_remove(
    State(state): State<ApiState>,
    UrlPath((node_id, agent_id, name)): UrlPath<(String, String, String)>,
) -> Response {
    match state.hub.agent_mcp_remove(&node_id, &agent_id, &name).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}
