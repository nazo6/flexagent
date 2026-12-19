//! Generic node RPC dispatch.
//!
//! Runs a [`NodeRpcRequest`] requested by the hub and returns a typed
//! [`NodeRpcOutcome`]. Transport concerns (WS / stdio framing, correlation and
//! resend) stay in [`crate::sync`].

use std::path::{Path, PathBuf};

use fxg_protocol::CommandId;
use fxg_protocol::client_api::{
    AgentManagementSnapshot, ProjectLinkResponse, ProjectScanResponse, ProjectUnlinkResponse,
    TerminalStatus, TerminalSummary, TerminalsResponse, WorktreeInfo,
};
use fxg_protocol::common::WorktreeAction;
use fxg_protocol::node_hub::{NodeRpcOutcome, NodeRpcRequest, NodeRpcResponse};

use crate::daemon::{AuditSource, DaemonState};
use crate::error::NodeError;
use crate::session_manager::ResumeParams;

/// Executes a node RPC and converts failures into structured [`ErrorInfo`].
pub(crate) async fn execute(
    state: &DaemonState,
    request_id: &CommandId,
    request: NodeRpcRequest,
    source: &AuditSource,
) -> NodeRpcOutcome {
    match execute_inner(state, request_id, request, source).await {
        Ok(response) => NodeRpcOutcome::Ok { response },
        Err(error) => NodeRpcOutcome::Err {
            error: error.info(),
        },
    }
}

async fn execute_inner(
    state: &DaemonState,
    request_id: &CommandId,
    request: NodeRpcRequest,
    source: &AuditSource,
) -> Result<NodeRpcResponse, NodeError> {
    match request {
        NodeRpcRequest::GetGitDiff {
            session_id,
            scope,
            base_branch,
        } => {
            let session = state
                .db()
                .get_session(session_id.as_str())
                .await?
                .ok_or_else(|| NodeError::InvalidSession(session_id.to_string()))?;
            let diff = crate::git::workspace_diff(
                Path::new(&session.local_path),
                scope,
                base_branch.as_deref(),
            )
            .await?;
            Ok(NodeRpcResponse::GitDiff { diff })
        }
        NodeRpcRequest::ManageWorktree { project_id, action } => {
            let worktree = match action {
                WorktreeAction::Add {
                    branch,
                    base_branch,
                } => {
                    let repo = state.project_main_repo(project_id.as_str()).await?;
                    let outcome = state
                        .worktree_add(
                            &repo,
                            Some(project_id.as_str()),
                            &branch,
                            base_branch,
                            source,
                        )
                        .await?;
                    let head_commit = crate::git::head_commit(&outcome.path).await.unwrap_or(None);
                    Some(WorktreeInfo {
                        node_id: state.node_id().into(),
                        path: outcome.path.to_string_lossy().into_owned(),
                        branch: Some(outcome.branch),
                        head_commit,
                        is_main: false,
                    })
                }
                WorktreeAction::Remove { path, force } => {
                    state
                        .worktree_remove(None, Path::new(&path), force, source)
                        .await?;
                    None
                }
                WorktreeAction::Prune => {
                    let repo = state.project_main_repo(project_id.as_str()).await?;
                    state.worktree_prune(&repo, source).await?;
                    None
                }
            };
            // Report the worktree change to the hub (project_node_bindings update).
            state.trigger_node_hello();
            Ok(NodeRpcResponse::Worktree { worktree })
        }
        NodeRpcRequest::BrowseFs { path } => {
            let response = crate::fs_browse::browse_fs(path.as_deref())?;
            Ok(NodeRpcResponse::BrowseFs { response })
        }
        NodeRpcRequest::WorkspaceFsList { path } => {
            let response = crate::workspace::list_workspace(state, &path).await?;
            Ok(NodeRpcResponse::WorkspaceFsList { response })
        }
        NodeRpcRequest::WorkspaceFsFile { path } => {
            let file = crate::workspace::read_workspace_file(state, &path).await?;
            Ok(NodeRpcResponse::WorkspaceFile { file })
        }
        NodeRpcRequest::WorkspaceFsWrite {
            path,
            text,
            expected_content_hash,
        } => {
            let file = crate::workspace::write_workspace_file(
                state,
                &path,
                &text,
                expected_content_hash.as_deref(),
            )
            .await?;
            state
                .record_audit(
                    fxg_db::audit::actions::WORKSPACE_FILE_WRITE,
                    source,
                    None,
                    serde_json::json!({
                        "path": file.path.clone(),
                        "size": file.size,
                        "content_hash": file.content_hash.clone(),
                    }),
                )
                .await;
            Ok(NodeRpcResponse::WorkspaceFileWritten { file })
        }
        NodeRpcRequest::WorkspaceFsGrep {
            path,
            query,
            case_sensitive,
            limit,
        } => {
            let response =
                crate::workspace::grep_workspace(state, &path, &query, case_sensitive, limit)
                    .await?;
            Ok(NodeRpcResponse::WorkspaceFsGrep { response })
        }
        NodeRpcRequest::WorkspaceFsSearch { path, query, limit } => {
            let response =
                crate::workspace::search_workspace_files(state, &path, &query, limit).await?;
            Ok(NodeRpcResponse::WorkspaceFsSearch { response })
        }
        NodeRpcRequest::WorkspaceGitStatus { path } => {
            let response = crate::workspace::workspace_git_status(state, &path).await?;
            Ok(NodeRpcResponse::WorkspaceGitStatus { response })
        }
        NodeRpcRequest::WorkspaceGitDiff {
            path,
            scope,
            base_branch,
            file,
        } => {
            let diff = crate::workspace::workspace_git_diff(
                state,
                &path,
                scope,
                base_branch.as_deref(),
                file.as_deref(),
            )
            .await?;
            Ok(NodeRpcResponse::WorkspaceGitDiff { diff })
        }
        NodeRpcRequest::WorkspaceGitCommit { path, message } => {
            let response = crate::workspace::workspace_git_commit(state, &path, &message).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::WORKSPACE_GIT_COMMIT,
                    source,
                    None,
                    serde_json::json!({
                        "path": path,
                        "commit": response.commit.clone(),
                        "branch": response.branch.clone(),
                        "files": response.files,
                    }),
                )
                .await;
            Ok(NodeRpcResponse::WorkspaceGitCommit { response })
        }
        NodeRpcRequest::WorkspaceGitPull { path } => {
            let response = crate::workspace::workspace_git_pull(state, &path).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::WORKSPACE_GIT_PULL,
                    source,
                    None,
                    serde_json::json!({
                        "path": path,
                        "branch": response.branch.clone(),
                        "upstream": response.upstream.clone(),
                        "commit": response.commit.clone(),
                        "updated": response.updated,
                    }),
                )
                .await;
            Ok(NodeRpcResponse::WorkspaceGitPull { response })
        }
        NodeRpcRequest::WorkspaceGitPush { path } => {
            let response = crate::workspace::workspace_git_push(state, &path).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::WORKSPACE_GIT_PUSH,
                    source,
                    None,
                    serde_json::json!({
                        "path": path,
                        "branch": response.branch.clone(),
                        "upstream": response.upstream.clone(),
                        "commit": response.commit.clone(),
                    }),
                )
                .await;
            Ok(NodeRpcResponse::WorkspaceGitPush { response })
        }
        NodeRpcRequest::ProjectScan { dir } => {
            let scanned_dirs = state.project_scan(dir.as_deref().map(Path::new)).await?;
            let projects = state.list_projects_with_path_state().await?;
            let response = ProjectScanResponse {
                scanned_dirs,
                projects,
            };
            state
                .record_audit(
                    fxg_db::audit::actions::PROJECT_LINK,
                    source,
                    None,
                    serde_json::json!({
                        "action": "scan",
                        "scanned_dirs": &response.scanned_dirs,
                        "projects": response.projects.len(),
                    }),
                )
                .await;
            Ok(NodeRpcResponse::ProjectScan { response })
        }
        NodeRpcRequest::ProjectLink {
            project_id,
            local_path,
        } => {
            let dir = PathBuf::from(&local_path);
            if !dir.is_dir() {
                return Err(NodeError::InvalidState(format!(
                    "directory not found: {local_path}"
                )));
            }
            let resolved = state.project_link(&dir, project_id.as_str()).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::PROJECT_LINK,
                    source,
                    None,
                    serde_json::json!({
                        "action": "link",
                        "project_id": &resolved.project_id,
                        "local_path": resolved.local_path.to_string_lossy(),
                    }),
                )
                .await;
            let response = ProjectLinkResponse {
                project_id: resolved.project_id.into(),
                local_path: resolved.local_path.to_string_lossy().into_owned(),
            };
            Ok(NodeRpcResponse::ProjectLink { response })
        }
        NodeRpcRequest::InspectProject { local_path } => {
            let dir = PathBuf::from(&local_path);
            if !dir.is_dir() {
                return Err(NodeError::InvalidState(format!(
                    "directory not found: {local_path}"
                )));
            }
            let resolved =
                crate::project::resolve_project(&dir, state.node_id(), state.db()).await?;
            Ok(NodeRpcResponse::ProjectPreview {
                preview: project_preview(&resolved).await,
            })
        }
        NodeRpcRequest::AddProject { local_path } => {
            let dir = PathBuf::from(&local_path);
            if !dir.is_dir() {
                return Err(NodeError::InvalidState(format!(
                    "directory not found: {local_path}"
                )));
            }
            let resolved = state.resolve_and_register_project(&dir).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::PROJECT_LINK,
                    source,
                    None,
                    serde_json::json!({
                        "action": "add",
                        "project_id": &resolved.project_id,
                        "local_path": resolved.local_path.to_string_lossy(),
                    }),
                )
                .await;
            Ok(NodeRpcResponse::ProjectPreview {
                preview: project_preview(&resolved).await,
            })
        }
        NodeRpcRequest::UnlinkProject { local_path } => {
            let deleted = state
                .db()
                .delete_project_binding(state.node_id(), &local_path)
                .await?;
            if deleted == 0 {
                return Err(NodeError::InvalidState(format!(
                    "no project binding for {local_path}"
                )));
            }
            state.db().delete_orphan_projects().await?;
            state
                .record_audit(
                    fxg_db::audit::actions::PROJECT_LINK,
                    source,
                    None,
                    serde_json::json!({
                        "action": "unlink",
                        "local_path": local_path,
                    }),
                )
                .await;
            state.trigger_node_hello();
            Ok(NodeRpcResponse::ProjectUnlinked {
                response: ProjectUnlinkResponse { local_path },
            })
        }
        NodeRpcRequest::ListAgents => {
            let response = state.agents_catalog().await?;
            Ok(NodeRpcResponse::Agents { response })
        }
        NodeRpcRequest::ListTerminals => {
            let terminals = state
                .pty()
                .list_terminals()
                .into_iter()
                .map(|info| TerminalSummary {
                    pty_id: info.pty_id,
                    node_id: state.node_id().into(),
                    path: info.path.to_string_lossy().into_owned(),
                    terminal_id: info.terminal_id,
                    session_id: info.session_id.map(Into::into),
                    status: if info.exited {
                        TerminalStatus::Exited
                    } else {
                        TerminalStatus::Running
                    },
                    exit_code: info.exit_code,
                    pid: info.pid,
                    cols: info.cols,
                    rows: info.rows,
                    attached_clients: info.attached,
                    created_at: info.created_at,
                })
                .collect();
            Ok(NodeRpcResponse::Terminals {
                response: TerminalsResponse { terminals },
            })
        }
        NodeRpcRequest::ProbeAgentConfig {
            agent_id,
            local_path,
            force,
            initial_config,
        } => {
            let preview = state
                .session_manager()
                .probe_agent_capabilities(&agent_id, Path::new(&local_path), &initial_config, force)
                .await?;
            Ok(NodeRpcResponse::AgentCapabilities { preview })
        }
        NodeRpcRequest::AgentAuthMethods { agent_id } => {
            let methods = crate::agent_auth::discover(state.session_manager().catalog(), &agent_id)
                .await
                .map_err(|err| {
                    NodeError::Agent(format!(
                        "failed to discover authentication methods: {err:#}"
                    ))
                })?;
            Ok(NodeRpcResponse::AgentAuthMethods { methods })
        }
        NodeRpcRequest::AgentLogin {
            agent_id,
            method_id,
        } => {
            crate::agent_auth::login(state.session_manager().catalog(), &agent_id, &method_id)
                .await
                .map_err(|err| NodeError::Agent(format!("{err:#}")))?;
            state
                .record_audit(
                    fxg_db::audit::actions::AGENT_MANAGE,
                    source,
                    None,
                    serde_json::json!({
                        "action": "login",
                        "agent_id": agent_id,
                        "method_id": method_id,
                    }),
                )
                .await;
            Ok(NodeRpcResponse::AgentLogin { agent_id })
        }
        NodeRpcRequest::AgentUsage {
            agent_id,
            local_path,
            force,
        } => {
            let cwd = local_path
                .map(PathBuf::from)
                .filter(|path| path.is_dir())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let usage = state
                .session_manager()
                .catalog()
                .usage_limits(&agent_id, &cwd, force)
                .await
                .map_err(|err| NodeError::Agent(format!("{err:#}")))?;
            Ok(NodeRpcResponse::AgentUsage { usage })
        }
        NodeRpcRequest::AgentManagement { agent_id } => {
            let Some(management) = state.session_manager().catalog().management(&agent_id) else {
                return Ok(NodeRpcResponse::AgentManagement {
                    snapshot: Box::new(AgentManagementSnapshot::unavailable(&agent_id, &agent_id)),
                });
            };
            let snapshot = management.snapshot().await.map_err(|err| {
                NodeError::Agent(format!("agent management request failed: {err:#}"))
            })?;
            Ok(NodeRpcResponse::AgentManagement {
                snapshot: Box::new(snapshot),
            })
        }
        NodeRpcRequest::AgentMcpAction {
            agent_id,
            name,
            action,
        } => {
            let snapshot = state
                .agent_mcp_action(state.node_id(), &agent_id, &name, action)
                .await?;
            state
                .record_audit(
                    fxg_db::audit::actions::AGENT_MANAGE,
                    source,
                    None,
                    serde_json::json!({
                        "agent_id": agent_id,
                        "action": "mcp_action",
                        "name": name,
                        "operation": action,
                    }),
                )
                .await;
            Ok(NodeRpcResponse::AgentManagement {
                snapshot: Box::new(snapshot),
            })
        }
        NodeRpcRequest::AgentMcpUpsert {
            agent_id,
            name,
            definition,
        } => {
            let snapshot = state
                .agent_mcp_upsert(state.node_id(), &agent_id, &name, definition)
                .await?;
            state
                .record_audit(
                    fxg_db::audit::actions::AGENT_MANAGE,
                    source,
                    None,
                    serde_json::json!({
                        "agent_id": agent_id,
                        "action": "mcp_upsert",
                        "name": name,
                    }),
                )
                .await;
            Ok(NodeRpcResponse::AgentManagement {
                snapshot: Box::new(snapshot),
            })
        }
        NodeRpcRequest::AgentMcpRemove { agent_id, name } => {
            let snapshot = state
                .agent_mcp_remove(state.node_id(), &agent_id, &name)
                .await?;
            state
                .record_audit(
                    fxg_db::audit::actions::AGENT_MANAGE,
                    source,
                    None,
                    serde_json::json!({
                        "agent_id": agent_id,
                        "action": "mcp_remove",
                        "name": name,
                    }),
                )
                .await;
            Ok(NodeRpcResponse::AgentManagement {
                snapshot: Box::new(snapshot),
            })
        }
        NodeRpcRequest::Diagnostics => {
            let diagnostics = state.diagnostics_response().await?;
            Ok(NodeRpcResponse::Diagnostics {
                diagnostics: Box::new(diagnostics),
            })
        }
        NodeRpcRequest::ListAuditLogs { limit } => Ok(NodeRpcResponse::AuditLogs {
            logs: state.db().audit_logs(limit).await?,
        }),
        NodeRpcRequest::Shutdown => {
            state
                .record_audit(
                    fxg_db::audit::actions::NODE_SHUTDOWN,
                    source,
                    None,
                    serde_json::json!({ "reason": "shutdown requested" }),
                )
                .await;
            // Let the correlated response reach the hub before the process stops.
            let shutdown_state = state.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                shutdown_state.request_shutdown();
            });
            Ok(NodeRpcResponse::Shutdown)
        }
        NodeRpcRequest::GetNodeSettings => Ok(NodeRpcResponse::NodeSettings {
            snapshot: Box::new(state.node_settings_snapshot().await?),
        }),
        NodeRpcRequest::UpdateNodeSettings { request } => {
            state.update_node_settings(&request).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::SETTINGS_UPDATE,
                    source,
                    None,
                    serde_json::json!({ "section": "node" }),
                )
                .await;
            Ok(NodeRpcResponse::NodeSettings {
                snapshot: Box::new(state.node_settings_snapshot().await?),
            })
        }
        NodeRpcRequest::UpdateAgentSettings { request } => {
            state.update_agent_settings(&request).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::SETTINGS_UPDATE,
                    source,
                    None,
                    serde_json::json!({ "section": "agents" }),
                )
                .await;
            Ok(NodeRpcResponse::NodeSettings {
                snapshot: Box::new(state.node_settings_snapshot().await?),
            })
        }
        NodeRpcRequest::UpdatePairing { request } => {
            state.update_pairing(&request, source).await?;
            Ok(NodeRpcResponse::NodeSettings {
                snapshot: Box::new(state.node_settings_snapshot().await?),
            })
        }
        NodeRpcRequest::ClearPairing { expected_revision } => {
            state.clear_pairing(expected_revision, source).await?;
            Ok(NodeRpcResponse::NodeSettings {
                snapshot: Box::new(state.node_settings_snapshot().await?),
            })
        }
        NodeRpcRequest::TestPairing { request } => Ok(NodeRpcResponse::HubLink {
            status: state.test_pairing(&request).await?,
        }),
        NodeRpcRequest::GetSecrets => Ok(NodeRpcResponse::Secrets {
            secrets: state.node_secrets().await?,
        }),
        NodeRpcRequest::UpsertSecret { id, request } => {
            let secrets = state.upsert_node_secret(&id, &request).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::SECRET_MANAGE,
                    source,
                    None,
                    serde_json::json!({
                        "action": "upsert",
                        "secret_id": id.as_str(),
                        "has_description": request.description.is_some(),
                    }),
                )
                .await;
            Ok(NodeRpcResponse::Secrets { secrets })
        }
        NodeRpcRequest::DeleteSecret { id } => {
            let secrets = state.delete_node_secret(&id).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::SECRET_MANAGE,
                    source,
                    None,
                    serde_json::json!({ "action": "delete", "secret_id": id.as_str() }),
                )
                .await;
            Ok(NodeRpcResponse::Secrets { secrets })
        }
        NodeRpcRequest::ManageAgent { action } => {
            let message = state.manage_agent(&action).await?;
            state
                .record_audit(
                    fxg_db::audit::actions::AGENT_MANAGE,
                    source,
                    None,
                    serde_json::json!({ "action": action, "message": &message }),
                )
                .await;
            state.trigger_node_hello();
            Ok(NodeRpcResponse::AgentOp {
                message: Some(message),
            })
        }
        NodeRpcRequest::ImportSession {
            agent_id,
            agent_session_id,
            cwd,
            title,
            mirror_history,
            replace_session_id,
        } => {
            let session_id = state
                .import_session(
                    request_id,
                    &agent_id,
                    &agent_session_id,
                    Path::new(&cwd),
                    title.as_deref(),
                    mirror_history,
                    replace_session_id.as_ref(),
                    source,
                )
                .await?;
            Ok(NodeRpcResponse::SessionImported {
                session_id: session_id.into(),
            })
        }
        NodeRpcRequest::ListExternalSessions { agents, force } => {
            let response = state.list_external_sessions(&agents, force).await?;
            Ok(NodeRpcResponse::ExternalSessions { response })
        }
        NodeRpcRequest::ResumeSession {
            session_id,
            force_replay,
        } => {
            let outcome = state
                .session_manager()
                .resume(ResumeParams {
                    command_id: request_id,
                    session_id: session_id.as_str(),
                    force_replay,
                })
                .await?;
            state
                .record_audit(
                    fxg_db::audit::actions::SESSION_RESUME,
                    source,
                    Some(session_id.as_str()),
                    serde_json::json!({ "force_replay": force_replay }),
                )
                .await;
            Ok(NodeRpcResponse::Resume {
                context_restored: outcome.context_restored,
            })
        }
        NodeRpcRequest::RenameSession { session_id, title } => {
            let title = state
                .session_manager()
                .rename(request_id, session_id.as_str(), &title)
                .await?;
            state
                .record_audit(
                    fxg_db::audit::actions::SESSION_RENAME,
                    source,
                    Some(session_id.as_str()),
                    serde_json::json!({ "title": title }),
                )
                .await;
            Ok(NodeRpcResponse::Renamed { title })
        }
        NodeRpcRequest::DeleteSession { session_id } => {
            state
                .purge_session(request_id, session_id.as_str(), source)
                .await?;
            Ok(NodeRpcResponse::Delete)
        }
    }
}

/// Builds the client-facing preview for a resolved project.
async fn project_preview(
    resolved: &crate::project::ResolvedProject,
) -> fxg_protocol::client_api::ProjectPreview {
    let is_worktree = match &resolved.git_root {
        Some(root) => crate::git::is_worktree(root).await.unwrap_or(false),
        None => false,
    };
    resolved.to_preview(is_worktree)
}
