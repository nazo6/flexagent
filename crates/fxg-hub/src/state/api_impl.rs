//! Hub client-facing operations (command relay, Node RPC, PTY relay, tokens).
//!
//! Session lifecycle methods live in `sessions.rs`; hub settings and secrets live in
//! `settings.rs`.

use fxg_protocol::CommandId;
use fxg_protocol::client_api::{
    AgentAuthMethodsResponse, AgentCapabilitiesPreview, AgentLoginRequest, AgentLoginResponse,
    AgentManagementSnapshot, AgentMcpAction, AgentMcpDefinition, AgentOpResponse,
    AgentUsageResponse, AgentsResponse, CreateWorktreeRequest, ExternalSessionListResponse,
    IssueNodeTokenRequest, IssueNodeTokenResponse, KillSwitchResponse, NodeTokenSummary,
    NodeTokensResponse, ProbeAgentRequest, ProjectLinkRequest, ProjectLinkResponse, ProjectPreview,
    ProjectPreviewRequest, ProjectScanRequest, ProjectScanResponse, ProjectUnlinkRequest,
    ProjectUnlinkResponse, PruneWorktreesRequest, PushSubscribeRequest, PushSubscribeResponse,
    RemoveWorktreeRequest, RotateAuthTokenResponse, SessionImportRequest, SessionImportResponse,
    WorktreeInfo, WorktreesResponse,
};
use fxg_protocol::common::{
    AgentAction, CommandResult, DiffScope, WorkspaceDiffResponse, WorktreeAction,
};
use fxg_protocol::node_hub::{HubToNodeMsg, NodeRpcRequest, NodeRpcResponse};
use fxg_protocol::util::uuid_v7;
use fxg_protocol::{NodeId, ProjectId};
use fxg_pty::channel::{PtyChannelError, PtyChannelEvent, PtyOpenOutcome, PtyOpenParams};
use fxg_runtime::auth;
use tokio::sync::broadcast;

use crate::api::{ApiError, ClientCommand, ClientInfo};

use super::HubState;

impl HubState {
    /// Executes a command from Client WS or REST and returns a `CommandResult`.
    pub(crate) async fn dispatch_command(&self, command: ClientCommand) -> CommandResult {
        let command_id = command.command_id().to_owned();
        if let ClientCommand::SendPrompt {
            session_id,
            input,
            client_source,
            ..
        } = &command
            && let Some(reason) = self
                .plugin_runtime()
                .check_prompt_before_send(session_id, input, client_source)
                .await
        {
            return command_failure(
                command_id,
                ApiError::from_code(fxg_protocol::common::ErrorCode::Forbidden, reason),
            );
        }
        let (node_id, message) = match &command {
            ClientCommand::SendPrompt {
                session_id,
                input,
                client_source,
                ..
            } => (
                self.session_node(session_id).await,
                HubToNodeMsg::SendPrompt {
                    command_id: command_id.clone(),
                    session_id: session_id.clone(),
                    input: input.clone(),
                    client_source: client_source.clone(),
                },
            ),
            ClientCommand::ControlSession {
                session_id, action, ..
            } => (
                self.session_node(session_id).await,
                HubToNodeMsg::ControlSession {
                    command_id: command_id.clone(),
                    session_id: session_id.clone(),
                    action: action.clone(),
                },
            ),
        };

        match node_id {
            Ok(node_id) => {
                let result = self.run_ws_command(&node_id, &command_id, message).await;
                // A prompt sent to an archived session activates it again (the
                // request may have come from any client, including one still on
                // the Archived tab).
                if let ClientCommand::SendPrompt { session_id, .. } = &command
                    && result.success
                    && let Err(err) = self.unarchive_after_prompt(session_id).await
                {
                    tracing::warn!(
                        session_id = session_id.as_str(),
                        "failed to clear the archive flag after a prompt: {err}"
                    );
                }
                result
            }
            // Return immediately without queueing when the node is offline or the session unknown
            Err(err) => command_failure(command_id, err),
        }
    }

    pub(crate) async fn prune_worktrees(
        &self,
        project_id: &str,
        request: PruneWorktreesRequest,
        client: ClientInfo,
    ) -> Result<(), ApiError> {
        if !self.inner.hub.is_online(&request.node_id).await {
            return Err(ApiError::node_offline(
                request.node_id.as_str(),
                format!("node is offline: {}", request.node_id),
            ));
        }
        self.node_rpc(
            &request.node_id,
            NodeRpcRequest::ManageWorktree {
                project_id: project_id.into(),
                action: WorktreeAction::Prune,
            },
        )
        .await?;
        self.record_audit(
            fxg_db::audit::actions::WORKTREE_PRUNE,
            &client,
            None,
            serde_json::json!({
                "node_id": request.node_id,
                "project_id": project_id,
            }),
        )
        .await;
        Ok(())
    }

    pub(crate) async fn scan_projects(
        &self,
        node_id: &str,
        request: ProjectScanRequest,
        client: ClientInfo,
    ) -> Result<ProjectScanResponse, ApiError> {
        if !self.inner.hub.is_online(&NodeId::from(node_id)).await {
            return Err(ApiError::node_offline(
                node_id,
                format!("node is offline: {node_id}"),
            ));
        }
        let response = match self
            .node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::ProjectScan {
                    dir: request.dir.clone(),
                },
            )
            .await?
        {
            NodeRpcResponse::ProjectScan { response } => response,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::PROJECT_LINK,
            &client,
            None,
            serde_json::json!({
                "action": "scan",
                "node_id": node_id,
                "dir": request.dir,
                "scanned_dirs": response.scanned_dirs,
            }),
        )
        .await;
        Ok(response)
    }

    pub(crate) async fn link_project(
        &self,
        node_id: &str,
        request: ProjectLinkRequest,
        client: ClientInfo,
    ) -> Result<ProjectLinkResponse, ApiError> {
        if !self.inner.hub.is_online(&NodeId::from(node_id)).await {
            return Err(ApiError::node_offline(
                node_id,
                format!("node is offline: {node_id}"),
            ));
        }
        let response = match self
            .node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::ProjectLink {
                    project_id: request.project_id.clone(),
                    local_path: request.local_path.clone(),
                },
            )
            .await?
        {
            NodeRpcResponse::ProjectLink { response } => response,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::PROJECT_LINK,
            &client,
            None,
            serde_json::json!({
                "action": "link",
                "node_id": node_id,
                "project_id": response.project_id,
                "local_path": response.local_path,
            }),
        )
        .await;
        Ok(response)
    }

    pub(crate) async fn unlink_project(
        &self,
        node_id: &str,
        request: ProjectUnlinkRequest,
        client: ClientInfo,
    ) -> Result<ProjectUnlinkResponse, ApiError> {
        if !self.inner.hub.is_online(&NodeId::from(node_id)).await {
            return Err(ApiError::node_offline(
                node_id,
                format!("node is offline: {node_id}"),
            ));
        }
        let response = match self
            .node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::UnlinkProject {
                    local_path: request.local_path.clone(),
                },
            )
            .await?
        {
            NodeRpcResponse::ProjectUnlinked { response } => response,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::PROJECT_LINK,
            &client,
            None,
            serde_json::json!({
                "action": "unlink",
                "node_id": node_id,
                "local_path": response.local_path,
            }),
        )
        .await;
        Ok(response)
    }

    pub(crate) async fn inspect_project(
        &self,
        node_id: &str,
        request: ProjectPreviewRequest,
        client: ClientInfo,
    ) -> Result<ProjectPreview, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::InspectProject {
                    local_path: request.local_path,
                },
                Some(client),
            )
            .await?;
        match response {
            NodeRpcResponse::ProjectPreview { preview } => Ok(preview),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn add_project(
        &self,
        node_id: &str,
        request: ProjectPreviewRequest,
        client: ClientInfo,
    ) -> Result<ProjectPreview, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AddProject {
                    local_path: request.local_path,
                },
                Some(client),
            )
            .await?;
        match response {
            NodeRpcResponse::ProjectPreview { preview } => Ok(preview),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn list_agents_node(&self, node_id: &str) -> Result<AgentsResponse, ApiError> {
        let mut response = match self
            .node_rpc(&NodeId::from(node_id), NodeRpcRequest::ListAgents)
            .await?
        {
            NodeRpcResponse::Agents { response } => response,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };

        // Merge availability across all nodes (installed_agents from NodeHello)
        let nodes = self.inner.db.list_nodes().await.map_err(ApiError::from)?;
        for agent in &mut response.agents {
            agent.installed_nodes = nodes
                .iter()
                .filter(|node| node.installed_agents.iter().any(|id| id == &agent.id))
                .map(|node| node.node_id.as_str().to_owned())
                .collect();
        }
        Ok(response)
    }

    pub(crate) async fn probe_agent_config(
        &self,
        node_id: &str,
        agent_id: &str,
        request: ProbeAgentRequest,
        client: ClientInfo,
    ) -> Result<AgentCapabilitiesPreview, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::ProbeAgentConfig {
                    agent_id: agent_id.to_owned(),
                    local_path: request.local_path,
                    force: request.force,
                    initial_config: request.initial_config,
                },
                Some(client),
            )
            .await?;
        match response {
            NodeRpcResponse::AgentCapabilities { preview } => Ok(preview),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_usage(
        &self,
        node_id: &str,
        agent_id: &str,
        local_path: Option<String>,
        force: bool,
    ) -> Result<AgentUsageResponse, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentUsage {
                    agent_id: agent_id.to_owned(),
                    local_path,
                    force,
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentUsage { usage } => Ok(AgentUsageResponse { usage }),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_auth_methods(
        &self,
        node_id: &str,
        agent_id: &str,
    ) -> Result<AgentAuthMethodsResponse, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentAuthMethods {
                    agent_id: agent_id.to_owned(),
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentAuthMethods { methods } => {
                Ok(AgentAuthMethodsResponse { methods })
            }
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_login(
        &self,
        node_id: &str,
        agent_id: &str,
        request: AgentLoginRequest,
        client: ClientInfo,
    ) -> Result<AgentLoginResponse, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentLogin {
                    agent_id: agent_id.to_owned(),
                    method_id: request.method_id.clone(),
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentLogin { agent_id } => {
                self.record_audit(
                    fxg_db::audit::actions::AGENT_MANAGE,
                    &client,
                    None,
                    serde_json::json!({
                        "node_id": node_id,
                        "action": "login",
                        "agent_id": agent_id,
                        "method_id": request.method_id,
                    }),
                )
                .await;
                Ok(AgentLoginResponse { agent_id })
            }
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_management(
        &self,
        node_id: &str,
        agent_id: &str,
    ) -> Result<AgentManagementSnapshot, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentManagement {
                    agent_id: agent_id.to_owned(),
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentManagement { snapshot } => Ok(*snapshot),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_mcp_action(
        &self,
        node_id: &str,
        agent_id: &str,
        name: &str,
        action: AgentMcpAction,
    ) -> Result<AgentManagementSnapshot, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentMcpAction {
                    agent_id: agent_id.to_owned(),
                    name: name.to_owned(),
                    action,
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentManagement { snapshot } => Ok(*snapshot),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_mcp_upsert(
        &self,
        node_id: &str,
        agent_id: &str,
        name: &str,
        definition: AgentMcpDefinition,
    ) -> Result<AgentManagementSnapshot, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentMcpUpsert {
                    agent_id: agent_id.to_owned(),
                    name: name.to_owned(),
                    definition,
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentManagement { snapshot } => Ok(*snapshot),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn agent_mcp_remove(
        &self,
        node_id: &str,
        agent_id: &str,
        name: &str,
    ) -> Result<AgentManagementSnapshot, ApiError> {
        let response = self
            .execute_node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::AgentMcpRemove {
                    agent_id: agent_id.to_owned(),
                    name: name.to_owned(),
                },
                None,
            )
            .await?;
        match response {
            NodeRpcResponse::AgentManagement { snapshot } => Ok(*snapshot),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn manage_agent(
        &self,
        node_id: &str,
        action: AgentAction,
        client: ClientInfo,
    ) -> Result<AgentOpResponse, ApiError> {
        if !self.inner.hub.is_online(&NodeId::from(node_id)).await {
            return Err(ApiError::node_offline(
                node_id,
                format!("node is offline: {node_id}"),
            ));
        }
        let message = match self
            .node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::ManageAgent {
                    action: action.clone(),
                },
            )
            .await?
        {
            NodeRpcResponse::AgentOp { message } => message,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::AGENT_MANAGE,
            &client,
            None,
            serde_json::json!({
                "node_id": node_id,
                "action": action,
                "message": &message,
            }),
        )
        .await;
        Ok(AgentOpResponse { message })
    }

    pub(crate) async fn rotate_web_auth_token(
        &self,
        client: ClientInfo,
    ) -> Result<RotateAuthTokenResponse, ApiError> {
        let token = self.rotate_auth_token().map_err(ApiError::internal)?;
        self.record_audit(
            fxg_db::audit::actions::AUTH_TOKEN_ROTATE,
            &client,
            None,
            serde_json::json!({ "scope": "server" }),
        )
        .await;
        Ok(RotateAuthTokenResponse { token })
    }

    pub(crate) async fn node_tokens(&self) -> Result<NodeTokensResponse, ApiError> {
        let tokens = self
            .inner
            .db
            .list_node_tokens()
            .await
            .map_err(ApiError::from)?;
        Ok(NodeTokensResponse {
            tokens: tokens
                .into_iter()
                .map(|(node_id, hash)| NodeTokenSummary {
                    node_id: node_id.into(),
                    token_prefix: hash.chars().take(12).collect(),
                })
                .collect(),
        })
    }

    pub(crate) async fn issue_node_token(
        &self,
        request: IssueNodeTokenRequest,
        client: ClientInfo,
    ) -> Result<IssueNodeTokenResponse, ApiError> {
        let node_id = request.node_id.as_str().trim().to_owned();
        if node_id.is_empty() {
            return Err(ApiError::bad_request("node_id must not be empty"));
        }
        // Register an unregistered node as a placeholder
        // (overwritten with real info by `NodeHello` when the node connects)
        let nodes = self.inner.db.list_nodes().await.map_err(ApiError::from)?;
        if !nodes.iter().any(|node| node.node_id.as_str() == node_id) {
            self.inner
                .db
                .upsert_node(&fxg_db::NodeRecord::pending(node_id.clone()))
                .await
                .map_err(ApiError::from)?;
        }
        let token = auth::generate_token();
        self.inner
            .db
            .set_node_token_hash(&node_id, Some(&auth::hash_token(&token)))
            .await
            .map_err(ApiError::from)?;
        // A token rotation invalidates the old credential; drop any live
        // connection that authenticated with it.
        self.inner
            .hub
            .disconnect_node(&NodeId::from(node_id.as_str()))
            .await;
        self.record_audit(
            fxg_db::audit::actions::NODE_TOKEN_MANAGE,
            &client,
            None,
            serde_json::json!({ "action": "issue", "node_id": &node_id }),
        )
        .await;
        Ok(IssueNodeTokenResponse {
            node_id: node_id.into(),
            token,
        })
    }

    pub(crate) async fn revoke_node_token(
        &self,
        node_id: &str,
        client: ClientInfo,
    ) -> Result<(), ApiError> {
        self.inner
            .db
            .set_node_token_hash(node_id, None)
            .await
            .map_err(ApiError::from)?;
        self.inner.hub.disconnect_node(&NodeId::from(node_id)).await;
        self.record_audit(
            fxg_db::audit::actions::NODE_TOKEN_MANAGE,
            &client,
            None,
            serde_json::json!({ "action": "revoke", "node_id": node_id }),
        )
        .await;
        Ok(())
    }

    pub(crate) async fn import_session(
        &self,
        request: SessionImportRequest,
        client: ClientInfo,
    ) -> Result<SessionImportResponse, ApiError> {
        let node_id = request.node_id.clone().ok_or_else(|| {
            ApiError::bad_request("node_id is required to import a session through the hub")
        })?;
        let response = self
            .node_rpc(
                &node_id,
                NodeRpcRequest::ImportSession {
                    agent_id: request.agent_id.clone(),
                    agent_session_id: request.agent_session_id.clone(),
                    cwd: request.cwd.clone(),
                    title: request.title.clone(),
                    mirror_history: request.mirror_history,
                    replace_session_id: request.replace_session_id.clone(),
                },
            )
            .await?;
        let session_id = match response {
            NodeRpcResponse::SessionImported { session_id } => session_id,
            _ => return Err(ApiError::internal("unexpected node RPC response")),
        };
        self.record_audit(
            fxg_db::audit::actions::SESSION_START,
            &client,
            Some(session_id.as_str()),
            serde_json::json!({
                "node_id": node_id,
                "agent_id": request.agent_id,
                "local_path": request.cwd,
                "imported_agent_session_id": request.agent_session_id,
            }),
        )
        .await;
        Ok(SessionImportResponse {
            session_id,
            command_id: request.command_id,
        })
    }

    pub(crate) async fn list_external_sessions(
        &self,
        node_id: Option<&str>,
        agents: &[String],
        force: bool,
    ) -> Result<ExternalSessionListResponse, ApiError> {
        let node_id = node_id.ok_or_else(|| {
            ApiError::bad_request("node_id is required to list external sessions through the hub")
        })?;
        let response = self
            .node_rpc(
                &NodeId::from(node_id),
                NodeRpcRequest::ListExternalSessions {
                    agents: agents.to_vec(),
                    force,
                },
            )
            .await?;
        match response {
            NodeRpcResponse::ExternalSessions { response } => Ok(response),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn list_worktrees(
        &self,
        project_id: &str,
    ) -> Result<WorktreesResponse, ApiError> {
        let projects = self
            .inner
            .db
            .list_projects()
            .await
            .map_err(ApiError::from)?;
        let project = projects
            .iter()
            .find(|project| project.project_id.as_str() == project_id)
            .ok_or_else(|| ApiError::not_found(format!("project not found: {project_id}")))?;
        let worktrees = project
            .bindings
            .iter()
            .map(|binding| WorktreeInfo {
                node_id: binding.node_id.clone(),
                path: binding.local_path.clone(),
                branch: binding.git_branch.clone(),
                // HEAD commits are not included in the node's real-time reports (NodeHello)
                head_commit: None,
                is_main: !binding.is_worktree,
            })
            .collect();
        Ok(WorktreesResponse { worktrees })
    }

    pub(crate) async fn create_worktree(
        &self,
        project_id: &str,
        request: CreateWorktreeRequest,
        client: ClientInfo,
    ) -> Result<WorktreeInfo, ApiError> {
        if !self.inner.hub.is_online(&request.node_id).await {
            return Err(ApiError::node_offline(
                request.node_id.as_str(),
                format!("node is offline: {}", request.node_id),
            ));
        }
        let info = match self
            .node_rpc(
                &request.node_id,
                NodeRpcRequest::ManageWorktree {
                    project_id: ProjectId::from(project_id),
                    action: WorktreeAction::Add {
                        branch: request.branch.clone(),
                        base_branch: request.base_branch.clone(),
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
        self.record_audit(
            fxg_db::audit::actions::WORKTREE_MANAGE,
            &client,
            None,
            serde_json::json!({
                "action": "add",
                "project_id": project_id,
                "node_id": request.node_id,
                "branch": request.branch,
                "base_branch": request.base_branch,
                "path": info.path,
            }),
        )
        .await;
        Ok(info)
    }

    pub(crate) async fn remove_worktree(
        &self,
        project_id: &str,
        request: RemoveWorktreeRequest,
        client: ClientInfo,
    ) -> Result<(), ApiError> {
        if !self.inner.hub.is_online(&request.node_id).await {
            return Err(ApiError::node_offline(
                request.node_id.as_str(),
                format!("node is offline: {}", request.node_id),
            ));
        }
        self.node_rpc(
            &request.node_id,
            NodeRpcRequest::ManageWorktree {
                project_id: ProjectId::from(project_id),
                action: WorktreeAction::Remove {
                    path: request.path.clone(),
                    force: request.force,
                },
            },
        )
        .await?;
        self.inner
            .hub
            .close_terminals_under(&request.node_id, &request.path)
            .await;
        self.record_audit(
            fxg_db::audit::actions::WORKTREE_MANAGE,
            &client,
            None,
            serde_json::json!({
                "action": "remove",
                "project_id": project_id,
                "node_id": request.node_id,
                "path": request.path,
                "force": request.force,
            }),
        )
        .await;
        Ok(())
    }

    pub(crate) async fn workspace_diff(
        &self,
        session_id: &str,
        scope: DiffScope,
        base_branch: Option<String>,
    ) -> Result<WorkspaceDiffResponse, ApiError> {
        let node_id = self
            .session_node(&fxg_protocol::SessionId::from(session_id))
            .await?;
        match self
            .node_rpc(
                &node_id,
                NodeRpcRequest::GetGitDiff {
                    session_id: session_id.into(),
                    scope,
                    base_branch,
                },
            )
            .await?
        {
            NodeRpcResponse::GitDiff { diff } => Ok(diff),
            _ => Err(ApiError::internal("unexpected node RPC response")),
        }
    }

    pub(crate) async fn execute_node_rpc(
        &self,
        node_id: &NodeId,
        request: NodeRpcRequest,
        _client: Option<ClientInfo>,
    ) -> Result<NodeRpcResponse, ApiError> {
        let request_id = CommandId::from(uuid_v7());
        self.inner.hub.rpc(node_id, &request_id, request).await
    }

    pub(crate) async fn kill_switch(
        &self,
        reason: &str,
        client: ClientInfo,
    ) -> Result<KillSwitchResponse, ApiError> {
        let notified = self
            .inner
            .hub
            .broadcast(HubToNodeMsg::KillAllSessions {
                reason: reason.to_owned(),
            })
            .await;
        self.record_audit(
            fxg_db::audit::actions::KILL_SWITCH,
            &client,
            None,
            serde_json::json!({
                "reason": reason,
                "notified_nodes": notified,
            }),
        )
        .await;
        Ok(KillSwitchResponse {
            notified_nodes: notified.len() as u64,
        })
    }

    pub(crate) async fn push_subscribe(
        &self,
        request: PushSubscribeRequest,
        client: ClientInfo,
    ) -> Result<PushSubscribeResponse, ApiError> {
        crate::push::register_subscription(&self.inner.db, &request, &client).await
    }

    pub(crate) async fn pty_open(
        &self,
        params: PtyOpenParams,
    ) -> Result<PtyOpenOutcome, PtyChannelError> {
        self.inner.hub.pty_open(params).await
    }

    pub(crate) async fn pty_attach(&self, pty_id: &str) -> Result<PtyOpenOutcome, PtyChannelError> {
        self.inner.hub.pty_attach(pty_id).await
    }

    pub(crate) async fn pty_subscribe(
        &self,
        pty_id: &str,
    ) -> Result<broadcast::Receiver<PtyChannelEvent>, PtyChannelError> {
        self.inner
            .hub
            .pty_subscribe(pty_id)
            .await
            .ok_or_else(|| PtyChannelError::not_found(format!("pty session not found: {pty_id}")))
    }

    pub(crate) async fn pty_write(&self, pty_id: &str, data: &[u8]) -> Result<(), PtyChannelError> {
        use base64::Engine as _;
        let data_b64 = base64::engine::general_purpose::STANDARD.encode(data);
        self.inner
            .hub
            .pty_send(
                pty_id,
                HubToNodeMsg::PtyInput {
                    pty_id: pty_id.to_owned(),
                    data_b64,
                },
            )
            .await
    }

    pub(crate) async fn pty_resize(
        &self,
        pty_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(), PtyChannelError> {
        self.inner.hub.pty_resize(pty_id, cols, rows).await
    }

    pub(crate) async fn pty_kill(&self, pty_id: &str) -> Result<(), PtyChannelError> {
        let result = self
            .inner
            .hub
            .pty_send(
                pty_id,
                HubToNodeMsg::PtyKill {
                    pty_id: pty_id.to_owned(),
                },
            )
            .await;
        if result.is_ok() {
            self.inner.hub.remove_pty(pty_id).await;
        }
        result
    }

    pub(crate) async fn pty_detach(&self, pty_id: &str) {
        self.inner.hub.pty_detach(pty_id).await;
    }

    /// Relays a WS command to a node and returns the `CommandResult`.
    async fn run_ws_command(
        &self,
        node_id: &NodeId,
        command_id: &CommandId,
        message: HubToNodeMsg,
    ) -> CommandResult {
        match self.inner.hub.command(node_id, command_id, message).await {
            Ok(result) => result,
            Err(err) => command_failure(command_id.clone(), err),
        }
    }
}

/// Helper that builds a `CommandResult`.
fn command_failure(command_id: CommandId, err: ApiError) -> CommandResult {
    CommandResult::failure(command_id, err.into_info())
}
