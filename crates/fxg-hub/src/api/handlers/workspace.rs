//! Workspace file browsing and Git inspection (`/api/v1/nodes/:id/workspace/*`).
//!
//! The node enforces that the path belongs to a registered workspace. The hub
//! relays these calls to the owning node.

use axum::Extension;
use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::response::{IntoResponse, Response};
use fxg_protocol::NodeId;
use fxg_protocol::client_api::{
    WorkspaceFsGrepQuery, WorkspaceFsQuery, WorkspaceFsSearchQuery, WorkspaceFsWriteRequest,
    WorkspaceGitCommitRequest, WorkspaceGitDiffQuery, WorkspaceGitStatusQuery,
    WorkspaceGitSyncRequest,
};
use fxg_protocol::common::DiffScope;
use fxg_protocol::node_hub::{NodeRpcRequest, NodeRpcResponse};

use crate::api::{ApiError, ApiState, ClientInfo};

pub(crate) async fn workspace_fs_list(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Query(query): Query<WorkspaceFsQuery>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceFsList { path: query.path },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceFsList { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_fs_search(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Query(query): Query<WorkspaceFsSearchQuery>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    let limit = query.limit.unwrap_or(50);
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceFsSearch {
                path: query.path,
                query: query.q,
                limit,
            },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceFsSearch { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_fs_file(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Query(query): Query<WorkspaceFsQuery>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceFsFile { path: query.path },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceFile { file }) => Json(file).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_fs_write(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<WorkspaceFsWriteRequest>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceFsWrite {
                path: request.path,
                text: request.text,
                expected_content_hash: request.expected_content_hash,
            },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceFileWritten { file }) => Json(file).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_fs_grep(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Query(query): Query<WorkspaceFsGrepQuery>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    let limit = query.limit.unwrap_or(50);
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceFsGrep {
                path: query.path,
                query: query.q,
                case_sensitive: query.case_sensitive.unwrap_or(false),
                limit,
            },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceFsGrep { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_git_status(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Query(query): Query<WorkspaceGitStatusQuery>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceGitStatus { path: query.path },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceGitStatus { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_git_diff(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Query(query): Query<WorkspaceGitDiffQuery>,
    Extension(client): Extension<ClientInfo>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceGitDiff {
                path: query.path,
                scope: query.scope.unwrap_or(DiffScope::Uncommitted),
                base_branch: query.base,
                file: query.file,
            },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceGitDiff { diff }) => Json(diff).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_git_commit(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<WorkspaceGitCommitRequest>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceGitCommit {
                path: request.path,
                message: request.message,
            },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceGitCommit { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_git_pull(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<WorkspaceGitSyncRequest>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceGitPull { path: request.path },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceGitPull { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn workspace_git_push(
    State(state): State<ApiState>,
    UrlPath(node_id): UrlPath<String>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<WorkspaceGitSyncRequest>,
) -> Response {
    match state
        .hub
        .execute_node_rpc(
            &NodeId::from(node_id),
            NodeRpcRequest::WorkspaceGitPush { path: request.path },
            Some(client),
        )
        .await
    {
        Ok(NodeRpcResponse::WorkspaceGitPush { response }) => Json(response).into_response(),
        Ok(_) => ApiError::internal("unexpected node RPC response").into_response(),
        Err(err) => err.into_response(),
    }
}
