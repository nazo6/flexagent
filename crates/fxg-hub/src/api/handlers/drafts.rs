//! Composer drafts (`/api/v1/drafts`), owned by `hub.db`.
//!
//! Design: `docs/proposals/2026-11-27-composer-drafts-and-sync.md`.

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fxg_db::DbError;
use fxg_protocol::client_api::{
    CreateDraftRequest, DraftListQuery, UpdateDraftRequest, UploadDraftBlobRequest,
};
use fxg_protocol::common::ErrorCode;

use crate::api::{ApiError, ApiState, ClientEvent};

/// Maps draft DB errors to the structured API error (revision conflicts are 409).
fn draft_error(err: DbError) -> ApiError {
    match err {
        DbError::RevisionMismatch => ApiError::from_code(
            ErrorCode::RevisionMismatch,
            "the draft was changed by another device",
        ),
        other => ApiError::from(other),
    }
}

/// `GET /api/v1/drafts`
pub(crate) async fn list_drafts(
    State(state): State<ApiState>,
    Query(query): Query<DraftListQuery>,
) -> Response {
    match state.hub.db().list_drafts(&query).await {
        Ok(drafts) => Json(fxg_protocol::client_api::DraftListResponse { drafts }).into_response(),
        Err(err) => draft_error(err).into_response(),
    }
}

/// `POST /api/v1/drafts`
pub(crate) async fn create_draft(
    State(state): State<ApiState>,
    Json(request): Json<CreateDraftRequest>,
) -> Response {
    match state.hub.db().create_draft(&request).await {
        Ok(draft) => {
            state.hub.publish_client_event(ClientEvent::DraftChanged {
                draft_id: draft.draft_id.clone(),
                revision: draft.revision,
                deleted: false,
            });
            (StatusCode::CREATED, Json(draft)).into_response()
        }
        Err(err) => draft_error(err).into_response(),
    }
}

/// `GET /api/v1/drafts/{draft_id}`
pub(crate) async fn get_draft(
    State(state): State<ApiState>,
    UrlPath(draft_id): UrlPath<String>,
) -> Response {
    match state.hub.db().get_draft(&draft_id).await {
        Ok(Some(draft)) => Json(draft).into_response(),
        Ok(None) => ApiError::not_found("draft not found").into_response(),
        Err(err) => draft_error(err).into_response(),
    }
}

/// `PATCH /api/v1/drafts/{draft_id}`
pub(crate) async fn update_draft(
    State(state): State<ApiState>,
    UrlPath(draft_id): UrlPath<String>,
    Json(request): Json<UpdateDraftRequest>,
) -> Response {
    match state.hub.db().update_draft(&draft_id, &request).await {
        Ok(Some(draft)) => {
            state.hub.publish_client_event(ClientEvent::DraftChanged {
                draft_id: draft.draft_id.clone(),
                revision: draft.revision,
                deleted: false,
            });
            Json(draft).into_response()
        }
        Ok(None) => ApiError::not_found("draft not found").into_response(),
        Err(err) => draft_error(err).into_response(),
    }
}

/// `DELETE /api/v1/drafts/{draft_id}` (idempotent)
pub(crate) async fn delete_draft(
    State(state): State<ApiState>,
    UrlPath(draft_id): UrlPath<String>,
) -> Response {
    match state.hub.db().delete_draft(&draft_id).await {
        Ok(revision) => {
            if let Some(revision) = revision {
                state.hub.publish_client_event(ClientEvent::DraftChanged {
                    draft_id: fxg_protocol::DraftId::from(draft_id),
                    revision,
                    deleted: true,
                });
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => draft_error(err).into_response(),
    }
}

/// `POST /api/v1/drafts/blobs` (content-addressed attachment upload).
pub(crate) async fn upload_blob(
    State(state): State<ApiState>,
    Json(request): Json<UploadDraftBlobRequest>,
) -> Response {
    match crate::draft_blobs::upload_blob(&state.hub.options().paths, &request) {
        Ok(response) => (StatusCode::CREATED, Json(response)).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/v1/drafts/blobs/{sha256}` (download a shared attachment).
pub(crate) async fn get_blob(
    State(state): State<ApiState>,
    UrlPath(sha256): UrlPath<String>,
) -> Response {
    match crate::draft_blobs::read_blob(&state.hub.options().paths, &sha256) {
        Ok(bytes) => {
            let mut response = bytes.into_response();
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            );
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=31536000, immutable"),
            );
            response
        }
        Err(err) => err.into_response(),
    }
}
