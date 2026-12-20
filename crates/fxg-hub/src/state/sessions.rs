//! Session lifecycle operations and their node / project resolution helpers.

use crate::api::{ApiError, ClientInfo};
use fxg_protocol::CommandId;
use fxg_protocol::client_api::{
    CreateSessionRequest, CreateSessionResponse, RespondElicitationRequest,
    RespondElicitationResponse, RespondPermissionRequest, RespondPermissionResponse,
    ResumeSessionRequest, ResumeSessionResponse, SessionOrganizationResponse, SessionRenameRequest,
    SessionRenameResponse, UpdateSessionOrganizationRequest,
};
use fxg_protocol::common::{ErrorCode, WorktreeAction};
use fxg_protocol::node_hub::{HubToNodeMsg, NodeRpcRequest, NodeRpcResponse};
use fxg_protocol::util::uuid_v7;

use super::HubState;

impl HubState {
    /// Resolves the executing node for a session (`NODE_OFFLINE` is returned early here).
    pub(super) async fn session_node(
        &self,
        session_id: &fxg_protocol::SessionId,
    ) -> Result<fxg_protocol::NodeId, ApiError> {
        let session = self
            .inner
            .db
            .get_session(session_id.as_str())
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::not_found(format!("session not found: {session_id}")))?;
        if !self.inner.hub.is_online(&session.node_id).await {
            return Err(ApiError::node_offline(
                session.node_id.as_str(),
                format!("node is offline: {}", session.node_id),
            ));
        }
        Ok(session.node_id)
    }

    /// Picks one online node that can serve the ACP Registry catalog.
    ///
    /// Resolves the default working directory for a project on this node from the most
    /// recently used binding (including worktrees)
    /// ([`fxg_db::queries::resolve_default_local_path`]).
    async fn project_local_path(
        &self,
        project_id: &fxg_protocol::ProjectId,
        node_id: &fxg_protocol::NodeId,
    ) -> Result<String, ApiError> {
        self.inner
            .db
            .resolve_default_local_path(project_id, node_id)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::not_found(format!(
                    "no default directory for project {project_id} on node {node_id}; \
                     specify local_path or register the project (scan / link / worktree)"
                ))
            })
    }

    /// When `always = true`, returns the `option_id` promoted to an `allow_always` option.
    async fn resolve_permission_option(
        &self,
        session_id: &str,
        request_id: &str,
        request: &RespondPermissionRequest,
    ) -> Result<String, ApiError> {
        if !request.always {
            return Ok(request.selected_option_id.clone());
        }
        let pending = self
            .inner
            .db
            .find_permission_request(session_id, request_id)
            .await
            .map_err(ApiError::from)?;
        if let Some(entry) = pending
            && entry.status == fxg_protocol::common::PermissionRequestStatus::Pending
            && let Some(option) = entry.options.iter().find(|option| option.kind.is_always())
        {
            return Ok(option.option_id.clone());
        }
        Ok(request.selected_option_id.clone())
    }
}

impl HubState {
    pub(crate) async fn create_session_impl(
        &self,
        request: CreateSessionRequest,
        client: ClientInfo,
    ) -> Result<CreateSessionResponse, ApiError> {
        // ACP-native fork: it must run on the node that owns the source session.
        // Cross-node / cross-agent forks are not supported.
        let fork_source = match &request.fork {
            Some(fork) => Some(
                self.inner
                    .db
                    .get_session(fork.from_session_id.as_str())
                    .await
                    .map_err(ApiError::from)?
                    .ok_or_else(|| {
                        ApiError::not_found(format!("session not found: {}", fork.from_session_id))
                    })?,
            ),
            None => None,
        };

        let node_id = match fork_source.as_ref() {
            Some(source) => {
                if let Some(requested) = &request.node_id
                    && requested != &source.node_id
                {
                    return Err(ApiError::bad_request(format!(
                        "a native fork must run on the source node ({})",
                        source.node_id
                    )));
                }
                source.node_id.clone()
            }
            None => request
                .node_id
                .clone()
                .ok_or_else(|| ApiError::bad_request("node_id is required"))?,
        };
        if !self.inner.hub.is_online(&node_id).await {
            return Err(ApiError::node_offline(
                node_id.as_str(),
                format!("node is offline: {node_id}"),
            ));
        }

        // When creating a worktree at the same time, create it on the node and use the real path
        let local_path = if let Some(spec) = &request.worktree {
            let info = match self
                .node_rpc(
                    &node_id,
                    NodeRpcRequest::ManageWorktree {
                        project_id: request.project_id.clone(),
                        action: WorktreeAction::Add {
                            branch: spec.branch.clone(),
                            base_branch: spec.base_branch.clone(),
                        },
                    },
                )
                .await?
            {
                NodeRpcResponse::Worktree {
                    worktree: Some(info),
                } => info,
                _ => return Err(ApiError::internal("node returned no worktree info")),
            };
            info.path
        } else if let Some(path) = request.local_path.clone() {
            path
        } else if let Some(source) = fork_source.as_ref() {
            source.local_path.clone()
        } else {
            self.project_local_path(&request.project_id, &node_id)
                .await?
        };

        let session_id = uuid_v7();
        let agent_id = fork_source.as_ref().map_or_else(
            || request.agent_id.clone(),
            |source| source.agent_id.clone(),
        );
        let result = self
            .inner
            .hub
            .command(
                &node_id,
                &request.command_id,
                HubToNodeMsg::StartSession {
                    command_id: request.command_id.clone(),
                    session_id: session_id.clone().into(),
                    project_id: request.project_id.clone(),
                    local_path: local_path.clone(),
                    agent_id: agent_id.clone(),
                    initial_prompt: request.initial_prompt.clone(),
                    initial_config: request.initial_config.clone(),
                    mode: request.mode.clone(),
                    extra_args: request.extra_args.clone(),
                    fork_from_session_id: fork_source
                        .as_ref()
                        .map(|source| source.session_id.clone()),
                    fork_up_to_node_seq: request.fork.as_ref().and_then(|fork| fork.up_to_node_seq),
                },
            )
            .await?;
        if !result.success {
            return Err(ApiError::from_command(result));
        }

        self.record_audit(
            fxg_db::audit::actions::SESSION_START,
            &client,
            Some(&session_id),
            serde_json::json!({
                "node_id": node_id,
                "agent_id": agent_id,
                "local_path": local_path,
                "project_id": request.project_id,
            }),
        )
        .await;

        Ok(CreateSessionResponse {
            session_id: session_id.into(),
            command_id: result.command_id,
        })
    }

    pub(crate) async fn respond_permission_impl(
        &self,
        session_id: &str,
        request_id: &str,
        request: RespondPermissionRequest,
        client: ClientInfo,
    ) -> Result<RespondPermissionResponse, ApiError> {
        let node_id = self
            .session_node(&fxg_protocol::SessionId::from(session_id))
            .await?;
        let selected = self
            .resolve_permission_option(session_id, request_id, &request)
            .await?;
        let command_id = CommandId::from(uuid_v7());
        let result = self
            .inner
            .hub
            .command(
                &node_id,
                &command_id,
                HubToNodeMsg::RespondPermission {
                    command_id: command_id.clone(),
                    session_id: session_id.into(),
                    request_id: request_id.to_owned(),
                    selected_option_id: selected.clone(),
                    resolved_by: request.resolved_by.clone(),
                },
            )
            .await?;

        if result.success {
            self.record_audit(
                fxg_db::audit::actions::PERMISSION_RESOLVED,
                &client,
                Some(session_id),
                serde_json::json!({
                    "request_id": request_id,
                    "selected_option_id": selected,
                    "resolved_by": request.resolved_by,
                    "node_id": node_id,
                }),
            )
            .await;
            Ok(RespondPermissionResponse {
                already_resolved: false,
            })
        } else if result
            .error
            .as_ref()
            .is_some_and(|error| error.code == ErrorCode::AlreadyResolved)
        {
            // Idempotent resolution across all clients (later calls are normal transitions)
            Ok(RespondPermissionResponse {
                already_resolved: true,
            })
        } else {
            Err(ApiError::from_command(result))
        }
    }

    pub(crate) async fn respond_elicitation_impl(
        &self,
        session_id: &str,
        elicitation_id: &str,
        request: RespondElicitationRequest,
        client: ClientInfo,
    ) -> Result<RespondElicitationResponse, ApiError> {
        let node_id = self
            .session_node(&fxg_protocol::SessionId::from(session_id))
            .await?;
        let command_id = CommandId::from(uuid_v7());
        let result = self
            .inner
            .hub
            .command(
                &node_id,
                &command_id,
                HubToNodeMsg::RespondElicitation {
                    command_id: command_id.clone(),
                    session_id: session_id.into(),
                    elicitation_id: elicitation_id.to_owned(),
                    action: request.action,
                    content: request.content.clone(),
                    resolved_by: request.resolved_by.clone(),
                },
            )
            .await?;

        if result.success {
            self.record_audit(
                fxg_db::audit::actions::ELICITATION_RESOLVED,
                &client,
                Some(session_id),
                serde_json::json!({
                    "elicitation_id": elicitation_id,
                    "action": request.action.as_str(),
                    "resolved_by": request.resolved_by,
                    "node_id": node_id,
                }),
            )
            .await;
            Ok(RespondElicitationResponse {
                already_resolved: false,
            })
        } else if result
            .error
            .as_ref()
            .is_some_and(|error| error.code == ErrorCode::AlreadyResolved)
        {
            // Idempotent resolution across all clients (later calls are normal transitions)
            Ok(RespondElicitationResponse {
                already_resolved: true,
            })
        } else {
            Err(ApiError::from_command(result))
        }
    }

    pub(crate) async fn resume_session_impl(
        &self,
        session_id: &str,
        request: ResumeSessionRequest,
        client: ClientInfo,
    ) -> Result<ResumeSessionResponse, ApiError> {
        // Relay to the executing node (offline yields `NODE_OFFLINE`)
        let node_id = self
            .session_node(&fxg_protocol::SessionId::from(session_id))
            .await?;
        let context_restored = match self
            .node_rpc(
                &node_id,
                NodeRpcRequest::ResumeSession {
                    session_id: session_id.into(),
                    force_replay: request.force_replay,
                },
            )
            .await?
        {
            NodeRpcResponse::Resume { context_restored } => context_restored,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::SESSION_RESUME,
            &client,
            Some(session_id),
            serde_json::json!({
                "node_id": node_id,
                "force_replay": request.force_replay,
                "context_restored": context_restored,
            }),
        )
        .await;
        Ok(ResumeSessionResponse {
            session_id: session_id.into(),
            context_restored,
        })
    }

    /// Restores an archived session to `Active` after a prompt was accepted.
    pub(super) async fn unarchive_after_prompt(
        &self,
        session_id: &fxg_protocol::SessionId,
    ) -> Result<(), ApiError> {
        let (archived_at, _) = self
            .inner
            .db
            .session_organization(session_id)
            .await
            .map_err(ApiError::from)?;
        if archived_at.is_none() {
            return Ok(());
        }
        let response = self
            .inner
            .db
            .update_session_organization(
                session_id,
                &UpdateSessionOrganizationRequest {
                    archived: Some(false),
                    pinned: None,
                },
            )
            .await
            .map_err(ApiError::from)?;
        fxg_protocol::discard_with!(
            self.inner
                .client_events
                .send(crate::api::ClientEvent::SessionOrganizationChanged {
                    session_id: response.session_id.clone(),
                    archived_at: response.archived_at,
                    pinned_at: response.pinned_at,
                }),
            "broadcast an automatic unarchive"
        );
        Ok(())
    }

    /// Applies an archive / pin change to `hub.db`.
    ///
    /// Organization metadata is hub-owned: no node RPC is involved, so a
    /// session on an offline node can be organized immediately.
    pub(crate) async fn update_session_organization_impl(
        &self,
        session_id: &str,
        request: UpdateSessionOrganizationRequest,
        client: ClientInfo,
    ) -> Result<SessionOrganizationResponse, ApiError> {
        if request.archived == Some(true) && request.pinned == Some(true) {
            return Err(ApiError::bad_request(
                "a session cannot be archived and pinned at the same time",
            ));
        }
        let session_id = fxg_protocol::SessionId::from(session_id);
        // Pin / archive conflicts are a client error, not an internal one, so
        // the database's `InvalidPayload` is checked here first.
        let (current_archived_at, _) = self
            .inner
            .db
            .session_organization(&session_id)
            .await
            .map_err(ApiError::from)?;
        if request.pinned == Some(true)
            && current_archived_at.is_some()
            && request.archived != Some(false)
        {
            return Err(ApiError::new(
                axum::http::StatusCode::BAD_REQUEST,
                fxg_protocol::common::ErrorCode::InvalidState,
                "cannot pin an archived session; restore it first",
            ));
        }
        let response = self
            .inner
            .db
            .update_session_organization(&session_id, &request)
            .await
            .map_err(ApiError::from)?;
        self.record_audit(
            fxg_db::audit::actions::SESSION_ORGANIZATION_UPDATE,
            &client,
            Some(session_id.as_str()),
            serde_json::json!({
                "archived": response.archived_at.is_some(),
                "pinned": response.pinned_at.is_some(),
            }),
        )
        .await;
        fxg_protocol::discard_with!(
            self.inner
                .client_events
                .send(crate::api::ClientEvent::SessionOrganizationChanged {
                    session_id: response.session_id.clone(),
                    archived_at: response.archived_at,
                    pinned_at: response.pinned_at,
                }),
            "broadcast a session organization change"
        );
        Ok(response)
    }

    pub(crate) async fn rename_session_impl(
        &self,
        session_id: &str,
        request: SessionRenameRequest,
        client: ClientInfo,
    ) -> Result<SessionRenameResponse, ApiError> {
        let node_id = self
            .session_node(&fxg_protocol::SessionId::from(session_id))
            .await?;
        let title = match self
            .node_rpc(
                &node_id,
                NodeRpcRequest::RenameSession {
                    session_id: session_id.into(),
                    title: request.title,
                },
            )
            .await?
        {
            NodeRpcResponse::Renamed { title } => title,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::SESSION_RENAME,
            &client,
            Some(session_id),
            serde_json::json!({ "node_id": node_id, "title": title }),
        )
        .await;
        Ok(SessionRenameResponse {
            session_id: session_id.into(),
            title,
        })
    }

    pub(crate) async fn delete_session_impl(
        &self,
        session_id: &str,
        client: ClientInfo,
    ) -> Result<(), ApiError> {
        // Relay to the executing node (existence check / offline is returned by `session_node`)
        let node_id = self
            .session_node(&fxg_protocol::SessionId::from(session_id))
            .await?;
        self.node_rpc(
            &node_id,
            NodeRpcRequest::DeleteSession {
                session_id: session_id.into(),
            },
        )
        .await?;
        self.record_audit(
            fxg_db::audit::actions::SESSION_DELETE,
            &client,
            Some(session_id),
            serde_json::json!({ "node_id": node_id }),
        )
        .await;
        Ok(())
    }
}
