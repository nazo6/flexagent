//! REST / WS API error type and its HTTP status mapping.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use fxg_db::DbError;
use fxg_protocol::client_api::ApiErrorResponse;
use fxg_protocol::common::{
    CommandResult, DataSafety, ErrorCode, ErrorInfo, RawJson, RecoveryAction,
};

use super::request_context;

/// Role-independent API error (converted to the shared REST / WS error format).
#[derive(Debug, Clone)]
pub struct ApiError {
    /// HTTP status
    pub status: StatusCode,
    /// Structured error code
    pub code: ErrorCode,
    /// English human-readable fallback message
    pub message: Box<str>,
    /// Parameters for message interpolation (path, agent_id, exit_code, ...)
    pub params: Box<std::collections::BTreeMap<String, String>>,
    /// Technical details for the expandable "details" section
    pub details: Option<Box<RawJson>>,
    /// Whether retrying may succeed without a state change
    pub retryable: bool,
    /// Recovery actions the client can offer
    pub recovery: Vec<RecoveryAction>,
    /// Correlation ID shared with logs
    pub request_id: Option<Box<str>>,
    /// What happened to the user's data
    pub data_safety: Option<DataSafety>,
    /// Link to the troubleshooting documentation anchor
    pub docs: Option<Box<str>>,
}

impl ApiError {
    /// Builds an error with an explicit status and code.
    pub fn new(status: StatusCode, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into().into_boxed_str(),
            params: Box::default(),
            details: None,
            retryable: code.is_retryable(),
            recovery: Vec::new(),
            request_id: None,
            data_safety: None,
            docs: None,
        }
    }

    /// Builds an error, choosing the recommended status from the `ErrorCode`.
    pub fn from_code(code: ErrorCode, message: impl Into<String>) -> Self {
        let status = match code {
            ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
            ErrorCode::Forbidden | ErrorCode::PermissionDenied => StatusCode::FORBIDDEN,
            ErrorCode::NodeOffline | ErrorCode::SyncBacklog | ErrorCode::VersionMismatch => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            ErrorCode::AlreadyResolved
            | ErrorCode::Busy
            | ErrorCode::CommandDuplicate
            | ErrorCode::ResumeRequired
            | ErrorCode::ForkUnsupported
            | ErrorCode::ForkScopeUnsupported
            | ErrorCode::HistoryUnavailable
            | ErrorCode::AuthRequired
            | ErrorCode::WorktreeConflict
            | ErrorCode::AgentNotInstalled
            | ErrorCode::AgentLaunchFailed
            | ErrorCode::AgentProtocolError
            | ErrorCode::GitUnavailable
            | ErrorCode::GitFailed
            | ErrorCode::Cancelled
            | ErrorCode::RevisionMismatch
            | ErrorCode::SecretInUse => StatusCode::CONFLICT,
            ErrorCode::InvalidState | ErrorCode::ConfigInvalid | ErrorCode::SecretInvalid => {
                StatusCode::BAD_REQUEST
            }
            ErrorCode::NotFound | ErrorCode::SecretMissing => StatusCode::NOT_FOUND,
            ErrorCode::Timeout => StatusCode::GATEWAY_TIMEOUT,
            ErrorCode::DiskFull => StatusCode::INSUFFICIENT_STORAGE,
            ErrorCode::Internal
            | ErrorCode::IoError
            | ErrorCode::PtyFailed
            | ErrorCode::HubError
            | ErrorCode::DbCorrupt => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, code, message)
    }

    /// Adds technical details.
    pub fn with_details(mut self, details: impl Into<RawJson>) -> Self {
        self.details = Some(Box::new(details.into()));
        self
    }

    /// Adds an interpolation parameter for the localized message.
    pub fn with_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.insert(key.into(), value.into());
        self
    }

    /// Links the error to its troubleshooting anchor.
    pub fn with_docs(mut self, docs: impl Into<String>) -> Self {
        self.docs = Some(docs.into().into_boxed_str());
        self
    }

    /// Adds a recovery action.
    pub fn with_recovery(mut self, action: RecoveryAction) -> Self {
        self.recovery.push(action);
        self
    }

    /// Attaches the correlation ID.
    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into().into_boxed_str());
        self
    }

    /// Declares what happened to the user's data.
    pub fn with_data_safety(mut self, data_safety: DataSafety) -> Self {
        self.data_safety = Some(data_safety);
        self
    }

    /// Builds from a structured error returned by a node.
    pub fn from_info(info: ErrorInfo) -> Self {
        let ErrorInfo {
            code,
            message,
            params,
            details,
            retryable,
            recovery,
            request_id,
            data_safety,
            docs,
        } = info;
        let mut api = Self::from_code(code, message);
        api.params = Box::new(params);
        api.details = details.map(Box::new);
        api.retryable = retryable;
        api.recovery = recovery;
        api.request_id = request_id.map(String::into_boxed_str);
        api.data_safety = data_safety;
        api.docs = docs.map(String::into_boxed_str);
        api
    }

    /// Builds from a failed `CommandResult`, falling back to `INTERNAL` when the
    /// node did not attach an error body.
    pub fn from_command(result: CommandResult) -> Self {
        match result.error {
            Some(info) => Self::from_info(info),
            None => Self::internal("command failed without an error body"),
        }
    }

    /// Converts into the structured error body.
    ///
    /// Fills in the request correlation ID from the current request when the
    /// error itself did not come with one (e.g. errors raised by handlers).
    pub fn into_info(self) -> ErrorInfo {
        ErrorInfo {
            code: self.code,
            message: self.message.into(),
            params: *self.params,
            details: self.details.map(|details| *details),
            retryable: self.retryable,
            recovery: self.recovery,
            request_id: self
                .request_id
                .map(String::from)
                .or_else(request_context::current_request_id),
            data_safety: self.data_safety,
            docs: self.docs.map(String::from),
        }
    }

    /// `503 NODE_OFFLINE` with reconnect / select-node recovery actions.
    pub fn node_offline(node_id: &str, message: impl Into<String>) -> Self {
        Self::from_code(ErrorCode::NodeOffline, message)
            .with_recovery(RecoveryAction::ReconnectNode {
                node_id: node_id.into(),
            })
            .with_recovery(RecoveryAction::SelectOnlineNode)
    }

    /// `400 INVALID_STATE`
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::from_code(ErrorCode::InvalidState, message)
    }

    /// `404 NOT_FOUND`
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::from_code(ErrorCode::NotFound, message)
    }

    /// `403 FORBIDDEN`
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::from_code(ErrorCode::Forbidden, message)
    }

    /// `500 INTERNAL` (also logged)
    pub fn internal(err: impl std::fmt::Display) -> Self {
        tracing::warn!("api error: {err}");
        Self::from_code(ErrorCode::Internal, err.to_string())
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ApiError {}

impl From<DbError> for ApiError {
    fn from(err: DbError) -> Self {
        match &err {
            DbError::SessionNotFound(_)
            | DbError::NodeNotFound(_)
            | DbError::PermissionRequestNotFound(_) => Self::not_found(err.to_string()),
            DbError::InvalidState(message) => Self::bad_request(message.clone()),
            DbError::RevisionMismatch => {
                Self::from_code(ErrorCode::RevisionMismatch, err.to_string())
            }
            DbError::SecretInUse { id, used_by } => Self::from_code(
                ErrorCode::SecretInUse,
                format!("secret {} is in use: {}", id.as_str(), used_by.join(", ")),
            ),
            DbError::SecretInvalid(message) => {
                Self::from_code(ErrorCode::SecretInvalid, message.clone())
            }
            _ => Self::internal(err),
        }
    }
}

impl From<crate::error::HubError> for ApiError {
    fn from(err: crate::error::HubError) -> Self {
        match err {
            crate::error::HubError::Db(db) => Self::from(db),
            crate::error::HubError::SecretInvalid(message) => {
                Self::from_code(ErrorCode::SecretInvalid, message)
            }
            crate::error::HubError::PluginInvalid(message) => {
                Self::from_code(ErrorCode::ConfigInvalid, message)
            }
            crate::error::HubError::PluginNotFound(message) => Self::not_found(message),
            crate::error::HubError::PluginForbidden(message) => {
                Self::from_code(ErrorCode::PermissionDenied, message)
            }
            crate::error::HubError::PluginRpc(message) => {
                Self::new(StatusCode::BAD_GATEWAY, ErrorCode::HubError, message)
            }
            other => Self::internal(other),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status;
        let info = self.into_info();
        (status, Json(ApiErrorResponse { error: info })).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_info_roundtrip_preserves_all_error_fields() {
        let mut info = ErrorInfo::new(ErrorCode::AuthRequired, "authentication required")
            .with_param("agent_id", "agy")
            .with_details(serde_json::json!({ "methods": ["terminal"] }))
            .with_recovery(RecoveryAction::LoginAgent {
                agent_id: "agy".to_owned(),
            })
            .with_data_safety(DataSafety::Preserved);
        info.docs = Some("AUTH_REQUIRED".to_owned());

        let restored = ApiError::from_info(info.clone()).into_info();

        assert_eq!(restored, info);
    }
}
