//! Projects, nodes, worktrees and provisioners.

use axum::Extension;
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use fxg_protocol::ProjectId;
use fxg_protocol::client_api::{
    CreateWorktreeRequest, NodesResponse, ProjectLinkRequest, ProjectPreviewRequest,
    ProjectScanRequest, ProjectUnlinkRequest, ProjectsResponse, PruneWorktreesRequest,
    RemoveWorktreeRequest,
};
use fxg_protocol::settings::ProvisionerDefinition;

use crate::api::{ApiError, ApiState, ClientInfo};

pub(crate) async fn list_projects(State(state): State<ApiState>) -> Response {
    match state.hub.db().list_projects().await {
        Ok(projects) => Json(ProjectsResponse { projects }).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

pub(crate) async fn list_nodes(State(state): State<ApiState>) -> Response {
    match state.hub.db().list_nodes().await {
        Ok(nodes) => Json(NodesResponse { nodes }).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

pub(crate) async fn list_provisioners(State(state): State<ApiState>) -> Response {
    Json(state.hub.provisioner_summaries()).into_response()
}

/// `POST /api/v1/provisioners/:name/test`: validates provisioner startup and handshake.
pub(crate) async fn test_provisioner(
    State(state): State<ApiState>,
    UrlPath(provisioner): UrlPath<String>,
) -> Response {
    match crate::provisioner::provisioner_test(&state.hub, &provisioner).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `PUT /api/v1/provisioners/:name`: creates or updates a provisioner.
pub(crate) async fn upsert_provisioner(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(provisioner): UrlPath<String>,
    Json(definition): Json<ProvisionerDefinition>,
) -> Response {
    match state
        .hub
        .save_provisioner(&provisioner, definition, &client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `DELETE /api/v1/provisioners/:name`: removes a provisioner.
pub(crate) async fn delete_provisioner(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(provisioner): UrlPath<String>,
) -> Response {
    match state.hub.remove_provisioner(&provisioner, &client).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/v1/projects/:project_id/overview`: Project Home read model.
pub(crate) async fn project_overview(
    State(state): State<ApiState>,
    UrlPath(project_id): UrlPath<String>,
) -> Response {
    match state
        .hub
        .db()
        .project_overview(ProjectId::from(project_id.clone()))
        .await
    {
        Ok(Some(overview)) => Json(overview).into_response(),
        Ok(None) => ApiError::not_found(format!("project not found: {project_id}")).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

pub(crate) async fn list_worktrees(
    State(state): State<ApiState>,
    UrlPath(project_id): UrlPath<String>,
) -> Response {
    match state.hub.list_worktrees(&project_id).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn create_worktree(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(project_id): UrlPath<String>,
    Json(request): Json<CreateWorktreeRequest>,
) -> Response {
    match state
        .hub
        .create_worktree(&project_id, request, client)
        .await
    {
        Ok(worktree) => Json(worktree).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn remove_worktree(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(project_id): UrlPath<String>,
    Json(request): Json<RemoveWorktreeRequest>,
) -> Response {
    match state
        .hub
        .remove_worktree(&project_id, request, client)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn prune_worktrees(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(project_id): UrlPath<String>,
    Json(request): Json<PruneWorktreesRequest>,
) -> Response {
    match state
        .hub
        .prune_worktrees(&project_id, request, client)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn scan_projects(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
    Json(request): Json<ProjectScanRequest>,
) -> Response {
    match state.hub.scan_projects(&node_id, request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn inspect_project(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
    Json(request): Json<ProjectPreviewRequest>,
) -> Response {
    match state.hub.inspect_project(&node_id, request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn add_project(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
    Json(request): Json<ProjectPreviewRequest>,
) -> Response {
    match state.hub.add_project(&node_id, request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn link_project(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
    Json(request): Json<ProjectLinkRequest>,
) -> Response {
    match state.hub.link_project(&node_id, request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn unlink_project(
    State(state): State<ApiState>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(node_id): UrlPath<String>,
    Json(request): Json<ProjectUnlinkRequest>,
) -> Response {
    match state.hub.unlink_project(&node_id, request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}
