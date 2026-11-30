//! Session listing, events, diffs, search and lifecycle actions.

use std::str::FromStr;

use axum::Extension;
use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use fxg_db::SessionFilter;
use fxg_protocol::client_api::{
    AuditLogsResponse, ControlSessionRequest, CreateSessionRequest, ProjectSessionCursor,
    RespondElicitationRequest, RespondPermissionRequest, ResumeSessionRequest, SearchResponse,
    SendPromptRequest, SessionDetail, SessionImportRequest, SessionListResponse,
    SessionRenameRequest, UpdateSessionOrganizationRequest,
};
use fxg_protocol::common::{ArchiveState, DiffScope, SessionCursor, SessionStatus};

use crate::{
    ApiError, ClientApiBackend, ClientApiState, ClientCommand, ClientInfo, REPLAY_BATCH_SIZE,
};

#[derive(Debug, serde::Deserialize)]
pub(crate) struct SessionListQuery {
    project_id: Option<String>,
    node_id: Option<String>,
    agent_id: Option<String>,
    /// Comma-separated statuses (`waiting_permission,waiting_input`)
    status: Option<String>,
    /// `active` (default) / `archived` / `all`
    archive_state: Option<String>,
    /// Metadata search (`title` / project / path / branch / agent)
    q: Option<String>,
    /// Per-project cap for grouped sidebars (`project_id` unset only)
    per_project_limit: Option<u32>,
    limit: Option<u32>,
    /// Opaque keyset cursor from a previous response's `next_cursor`
    cursor: Option<String>,
}

pub(crate) async fn list_sessions<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Query(params): Query<SessionListQuery>,
) -> Response {
    let statuses = match params.status.as_deref() {
        Some(raw) => {
            let mut statuses = Vec::new();
            for part in raw
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                match SessionStatus::from_str(part) {
                    Ok(status) => statuses.push(status),
                    Err(err) => return ApiError::bad_request(err.to_string()).into_response(),
                }
            }
            statuses
        }
        None => Vec::new(),
    };
    let archive_state = match params.archive_state.as_deref() {
        Some(raw) => match ArchiveState::parse(raw) {
            Some(state) => state,
            None => {
                return ApiError::bad_request(
                    "archive_state must be active, archived or all".to_owned(),
                )
                .into_response();
            }
        },
        None => ArchiveState::Active,
    };
    let cursor = match params.cursor.as_deref() {
        Some(raw) => match SessionCursor::decode(raw) {
            Some(cursor) => Some(cursor),
            None => return ApiError::bad_request("invalid session cursor").into_response(),
        },
        None => None,
    };
    let filter = SessionFilter {
        project_id: params.project_id.map(fxg_protocol::ProjectId::from),
        node_id: params.node_id.map(fxg_protocol::NodeId::from),
        agent_id: params.agent_id,
        statuses,
        archive_state,
        query: params.q,
        limit: Some(params.limit.unwrap_or(100).clamp(1, 200)),
        // The per-project cap is a display aid; keep it small enough to bound the
        // response when many projects exist.
        per_project_limit: params.per_project_limit.map(|limit| limit.clamp(1, 50)),
        cursor,
    };
    match state.backend.db().list_session_page(&filter).await {
        Ok(page) => {
            let next_cursor = page
                .sessions
                .last()
                .filter(|_| page.has_more)
                .map(|session| {
                    let pinned = session.pinned_at.is_some();
                    let sort_key = match archive_state {
                        ArchiveState::Archived => session.archived_at.unwrap_or(session.updated_at),
                        _ => session.pinned_at.unwrap_or(session.updated_at),
                    };
                    SessionCursor {
                        sort_key,
                        pinned,
                        session_id: session.session_id.clone(),
                    }
                    .encode()
                });
            let project_cursors = page
                .project_cursors
                .into_iter()
                .map(|cursor| ProjectSessionCursor {
                    project_id: cursor.project_id,
                    next_cursor: cursor.next_cursor.map(|cursor| cursor.encode()),
                })
                .collect();
            Json(SessionListResponse {
                sessions: page.sessions,
                next_cursor,
                project_cursors,
            })
            .into_response()
        }
        Err(err) => ApiError::from(err).into_response(),
    }
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct SessionDetailQuery {
    /// Number of recent events to include (default 20)
    recent_events: Option<u32>,
}

/// `GET /api/v1/sessions/:id`
pub(crate) async fn session_detail<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    UrlPath(session_id): UrlPath<String>,
    Query(params): Query<SessionDetailQuery>,
) -> Response {
    let db = state.backend.db();
    let session = match db.get_session(&session_id).await {
        Ok(Some(session)) => session,
        Ok(None) => {
            return ApiError::not_found(format!("session not found: {session_id}")).into_response();
        }
        Err(err) => return ApiError::from(err).into_response(),
    };
    let recent = params.recent_events.unwrap_or(20).min(500);
    let (event_count, recent_events) = match db.session_event_tail(&session_id, recent).await {
        Ok(tail) => tail,
        Err(err) => return ApiError::from(err).into_response(),
    };
    let pending_permissions = match db.pending_permissions().await {
        Ok(entries) => entries
            .into_iter()
            .filter(|entry| entry.session_id.as_str() == session_id)
            .collect(),
        Err(err) => return ApiError::from(err).into_response(),
    };
    let pending_elicitations = match db.pending_elicitations().await {
        Ok(entries) => entries
            .into_iter()
            .filter(|entry| entry.session_id.as_str() == session_id)
            .collect(),
        Err(err) => return ApiError::from(err).into_response(),
    };
    Json(SessionDetail {
        session,
        event_count,
        recent_events,
        pending_permissions,
        pending_elicitations,
    })
    .into_response()
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct EventsQuery {
    after_cursor: Option<u64>,
    before_cursor: Option<u64>,
    /// Return the latest page (`before_cursor` from the end) instead of the oldest page
    tail: Option<bool>,
    limit: Option<u32>,
}

pub(crate) async fn session_events<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    UrlPath(session_id): UrlPath<String>,
    Query(params): Query<EventsQuery>,
) -> Response {
    let limit = params.limit.unwrap_or(REPLAY_BATCH_SIZE).clamp(1, 500);
    let db = state.backend.db();
    let result = if params.tail.unwrap_or(false) {
        db.session_events_before(&session_id, None, limit).await
    } else if let Some(before) = params.before_cursor {
        db.session_events_before(&session_id, Some(before), limit)
            .await
    } else {
        db.session_events_after(&session_id, params.after_cursor.unwrap_or(0), limit)
            .await
    };
    match result {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct DiffQuery {
    scope: Option<String>,
    base: Option<String>,
}

pub(crate) async fn session_diff<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    UrlPath(session_id): UrlPath<String>,
    Query(params): Query<DiffQuery>,
) -> Response {
    let scope = match params.scope.as_deref() {
        None | Some("") | Some("uncommitted") => DiffScope::Uncommitted,
        Some("branch_base") => DiffScope::BranchBase,
        Some(other) => {
            return ApiError::bad_request(format!("unknown diff scope: {other}")).into_response();
        }
    };
    match state
        .backend
        .workspace_diff(&session_id, scope, params.base)
        .await
    {
        Ok(diff) => Json(diff).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct SearchQuery {
    q: Option<String>,
    limit: Option<u32>,
    /// Restrict the search to one session (in-session search).
    session_id: Option<String>,
}

pub(crate) async fn search<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Query(params): Query<SearchQuery>,
) -> Response {
    let query = params.q.unwrap_or_default();
    let limit = params.limit.unwrap_or(50);

    match state
        .backend
        .db()
        .search(&query, limit, params.session_id.as_deref())
        .await
    {
        Ok(hits) => Json(SearchResponse { hits }).into_response(),
        Err(fxg_db::DbError::EmptySearchQuery) => {
            ApiError::bad_request("search query must not be empty").into_response()
        }
        Err(err) => ApiError::from(err).into_response(),
    }
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct AuditQuery {
    limit: Option<u32>,
}

pub(crate) async fn audit_logs<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Query(params): Query<AuditQuery>,
) -> Response {
    match state
        .backend
        .db()
        .audit_logs(params.limit.unwrap_or(50))
        .await
    {
        Ok(logs) => Json(AuditLogsResponse { logs }).into_response(),
        Err(err) => ApiError::from(err).into_response(),
    }
}

pub(crate) async fn create_session<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<CreateSessionRequest>,
) -> Response {
    match state.backend.create_session(request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `POST /api/v1/sessions/:id/prompt`
pub(crate) async fn send_prompt<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    UrlPath(session_id): UrlPath<String>,
    Json(request): Json<SendPromptRequest>,
) -> Response {
    let command = ClientCommand::SendPrompt {
        command_id: request.command_id,
        session_id: session_id.into(),
        input: request.input,
        client_source: request.client_source,
    };
    let result = state.backend.dispatch_command(command).await;
    Json(result).into_response()
}

/// `POST /api/v1/sessions/:id/control`
pub(crate) async fn control_session<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    UrlPath(session_id): UrlPath<String>,
    Json(request): Json<ControlSessionRequest>,
) -> Response {
    let command = ClientCommand::ControlSession {
        command_id: request.command_id,
        session_id: session_id.into(),
        action: request.action,
    };
    let result = state.backend.dispatch_command(command).await;
    Json(result).into_response()
}

/// `POST /api/v1/sessions/import`
pub(crate) async fn import_session<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    Json(request): Json<SessionImportRequest>,
) -> Response {
    match state.backend.import_session(request, client).await {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/v1/sessions/external` query.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct ExternalSessionQuery {
    /// Node to query (hub only; omitted on a local node)
    node_id: Option<String>,
    /// Comma-separated agent IDs (omitted = every available agent)
    agent: Option<String>,
    /// Bypass the node's short-lived discovery cache
    #[serde(default)]
    force: bool,
}

/// `GET /api/v1/sessions/external`
pub(crate) async fn list_external_sessions<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Query(query): Query<ExternalSessionQuery>,
) -> Response {
    let agents: Vec<String> = query
        .agent
        .as_deref()
        .map(|agent| {
            agent
                .split(',')
                .map(str::trim)
                .filter(|agent| !agent.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    match state
        .backend
        .list_external_sessions(query.node_id.as_deref(), &agents, query.force)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn respond_permission<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((session_id, request_id)): UrlPath<(String, String)>,
    Json(request): Json<RespondPermissionRequest>,
) -> Response {
    match state
        .backend
        .respond_permission(&session_id, &request_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn respond_elicitation<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    UrlPath((session_id, elicitation_id)): UrlPath<(String, String)>,
    Json(request): Json<RespondElicitationRequest>,
) -> Response {
    match state
        .backend
        .respond_elicitation(&session_id, &elicitation_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn resume_session<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(session_id): UrlPath<String>,
    Json(request): Json<ResumeSessionRequest>,
) -> Response {
    match state
        .backend
        .resume_session(&session_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn update_session_organization<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(session_id): UrlPath<String>,
    Json(request): Json<UpdateSessionOrganizationRequest>,
) -> Response {
    match state
        .backend
        .update_session_organization(&session_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn rename_session<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(session_id): UrlPath<String>,
    Json(request): Json<SessionRenameRequest>,
) -> Response {
    match state
        .backend
        .rename_session(&session_id, request, client)
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(err) => err.into_response(),
    }
}

pub(crate) async fn delete_session<B: ClientApiBackend>(
    State(state): State<ClientApiState<B>>,
    Extension(client): Extension<ClientInfo>,
    UrlPath(session_id): UrlPath<String>,
) -> Response {
    match state.backend.delete_session(&session_id, client).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}
