//! Shared implementation of daemon operations (used by hub relay and stdio).
//!
//! Session creation, project resolution, worktree management, PTY opening and
//! audit logging are driven by hub commands and Node RPC, so the implementation
//! is centralized here. The node has no local product API
//! (`docs/proposals/2026-11-30-hub-only-client-surface.md`).

use std::path::{Path, PathBuf};

use fxg_agent::acp::registry::LocalSource;
use fxg_protocol::CommandId;
use fxg_protocol::client_api::{
    AgentManagementSnapshot, AgentMcpAction, AgentMcpDefinition, AgentSource, AgentSummary,
    AgentsResponse, WorktreeInfo,
};
use fxg_protocol::common::{AgentAction, ProjectSummary};

use super::DaemonState;
use crate::error::NodeError;
use crate::project::{self, ResolvedProject};
use crate::worktree;

/// Maximum search depth for the bulk Git repository scan (Web UI project scan).
const SCAN_MAX_DEPTH: usize = 3;

/// Converts an ACP Registry operation error into [`NodeError::Agent`].
fn agent_error(err: anyhow::Error) -> NodeError {
    NodeError::Agent(format!("{err:#}"))
}

/// Rejects unsafe or reserved secret references in a custom agent definition.
fn validate_custom_agent_env_secrets(
    config: &fxg_protocol::settings::CustomAgentConfig,
) -> Result<(), NodeError> {
    for (key, secret) in &config.env_secrets {
        if key.trim().is_empty() || !secret.is_valid() || secret.is_system() {
            return Err(NodeError::Agent(format!(
                "invalid env_secrets entry: {key}"
            )));
        }
    }
    Ok(())
}

/// Audit log source (client information).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditSource {
    /// Source IP address
    pub client_ip: String,
    /// Authenticated subject (`local` / `bearer:<ip>` etc.)
    pub auth_subject: String,
    /// User-Agent
    pub user_agent: Option<String>,
}

impl AuditSource {
    /// Operation originating from the local process (no request context).
    pub fn local() -> Self {
        Self {
            client_ip: "local".to_owned(),
            auth_subject: "local".to_owned(),
            user_agent: None,
        }
    }

    /// Operation from a remote client (via the hub).
    pub fn remote(node_id: &str) -> Self {
        Self {
            client_ip: "hub".to_owned(),
            auth_subject: format!("node:{node_id}"),
            user_agent: None,
        }
    }
}

pub use crate::worktree::WorktreeAddOutcome;

impl DaemonState {
    /// Records an audit log entry in `node.db.audit_logs` (failures are only warned about).
    pub async fn record_audit(
        &self,
        action: fxg_protocol::common::AuditAction,
        source: &AuditSource,
        session_id: Option<&str>,
        details: impl Into<fxg_protocol::common::RawJson>,
    ) {
        let audit = fxg_db::AuditLogRecord::new(
            action,
            source.client_ip.clone(),
            source.auth_subject.clone(),
        )
        .with_session(session_id)
        .with_node_id(Some(self.node_id()))
        .with_user_agent(source.user_agent.as_deref())
        .with_details(details);
        self.db().record_audit(&audit).await;
    }

    /// Imports an existing agent session and returns the new FXG session ID.
    ///
    /// Shared by the Client REST endpoint and the hub relay so the
    /// project-binding refresh and audit entry stay identical.
    #[allow(
        clippy::too_many_arguments,
        reason = "shared REST / RPC entry point; grouping the fields would duplicate the request type"
    )]
    pub async fn import_session(
        &self,
        command_id: &CommandId,
        agent_id: &str,
        agent_session_id: &str,
        cwd: &Path,
        title: Option<&str>,
        mirror_history: bool,
        replace_session_id: Option<&fxg_protocol::SessionId>,
        source: &AuditSource,
    ) -> Result<String, NodeError> {
        self.resolve_and_register_project(cwd).await?;
        let session_id = self
            .session_manager()
            .import_session(
                command_id,
                agent_id,
                agent_session_id,
                cwd,
                title,
                mirror_history,
                replace_session_id,
            )
            .await?;
        self.record_audit(
            fxg_db::audit::actions::SESSION_START,
            source,
            Some(&session_id),
            serde_json::json!({
                "agent_id": agent_id,
                "cwd": cwd,
                "agent_session_id": agent_session_id,
                "imported": true,
                "mirror_history": mirror_history,
                "replaced_session_id": replace_session_id,
            }),
        )
        .await;
        Ok(session_id)
    }

    /// Lists sessions that already exist on the agent side (ACP `session/list`).
    pub async fn list_external_sessions(
        &self,
        agents: &[String],
        force: bool,
    ) -> Result<fxg_protocol::client_api::ExternalSessionListResponse, NodeError> {
        self.session_manager()
            .list_external_sessions(agents, force)
            .await
    }

    /// Archives/restores a session (shared implementation for Client REST / hub relay).
    ///
    /// Archiving is a reversible visibility flag; the event log is retained.
    /// Returns the archive timestamp (Unix epoch ms; `None` when restoring).
    pub async fn set_session_archived(
        &self,
        command_id: &CommandId,
        session_id: &str,
        archived: bool,
        source: &AuditSource,
    ) -> Result<Option<i64>, NodeError> {
        let archived_at = self
            .session_manager()
            .set_archived(command_id, session_id, archived)
            .await?;
        self.record_audit(
            fxg_db::audit::actions::SESSION_ARCHIVE,
            source,
            Some(session_id),
            serde_json::json!({ "archived": archived, "archived_at": archived_at }),
        )
        .await;
        Ok(archived_at)
    }

    /// Deletes a session (shared implementation for Client REST / hub relay).
    ///
    /// A running session is stopped first, then `SessionDeleted` (tombstone) is
    /// appended and the event bodies and permission history are purged
    /// (irreversible).
    pub async fn purge_session(
        &self,
        command_id: &CommandId,
        session_id: &str,
        source: &AuditSource,
    ) -> Result<(), NodeError> {
        self.session_manager()
            .delete(command_id, session_id)
            .await?;
        self.record_audit(
            fxg_db::audit::actions::SESSION_DELETE,
            source,
            Some(session_id),
            serde_json::json!({}),
        )
        .await;
        Ok(())
    }

    /// Resolves a project and updates `projects` / `project_node_bindings`.
    pub async fn resolve_and_register_project(
        &self,
        dir: &Path,
    ) -> Result<ResolvedProject, NodeError> {
        let resolved = project::resolve_project(dir, self.node_id(), self.db()).await?;
        self.db()
            .upsert_project(&resolved.to_project_record())
            .await?;

        // Record whether this runs inside a worktree and the current branch
        // (if retrieval fails, register it as the main repository)
        let is_worktree = match &resolved.git_root {
            Some(root) => crate::git::is_worktree(root).await.unwrap_or(false),
            None => false,
        };
        let branch = match &resolved.git_root {
            Some(root) => crate::git::current_branch(root).await.unwrap_or(None),
            None => None,
        };
        self.db()
            .upsert_project_binding(&resolved.to_binding_record(
                self.node_id(),
                is_worktree,
                branch.as_deref(),
            ))
            .await?;

        // Do not leave the old project binding behind when re-linking
        // (e.g. when the project_key is changed in the Web UI)
        self.db()
            .delete_other_project_bindings(
                self.node_id(),
                &resolved.local_path.to_string_lossy(),
                &resolved.project_id,
            )
            .await?;
        self.db().delete_orphan_projects().await?;
        // Report surrounding changes (worktree detection, project binding) to the hub
        self.bump_state_revision().await?;
        Ok(resolved)
    }

    /// Returns the project list with a live check of path existence for the bindings of this node.
    ///
    /// Path existence depends on external factors (manual worktree deletion,
    /// external drive removal, etc.), so it is checked when returning to clients.
    pub async fn list_projects_with_path_state(&self) -> Result<Vec<ProjectSummary>, NodeError> {
        let mut projects = self.db().list_projects().await?;
        self.refresh_binding_path_state(&mut projects);
        Ok(projects)
    }

    /// Resolves and validates the working directory of a workspace terminal.
    ///
    /// Only registered workspaces may run a shell: a project binding
    /// (`project_node_bindings`), an explicit path link (`project_path_links`) or
    /// the `local_path` of an existing session. The check is an exact match on
    /// the canonical path, so a subdirectory of an allowed workspace is rejected.
    pub async fn validate_terminal_path(&self, path: &str) -> Result<PathBuf, NodeError> {
        let canonical = fxg_pty::canonicalize(path).map_err(|err| {
            NodeError::InvalidState(format!("terminal path is not accessible: {err}"))
        })?;
        if !canonical.is_dir() {
            return Err(NodeError::InvalidState(format!(
                "terminal path is not a directory: {}",
                canonical.display()
            )));
        }

        let mut allowed = std::collections::HashSet::new();
        for project in self.db().list_projects().await? {
            for binding in project.bindings {
                if binding.node_id.as_str() == self.node_id()
                    && let Ok(path) = fxg_pty::canonicalize(&binding.local_path)
                {
                    allowed.insert(path);
                }
            }
        }
        for (local_path, _) in self.db().project_path_links().await? {
            if let Ok(path) = fxg_pty::canonicalize(&local_path) {
                allowed.insert(path);
            }
        }
        if allowed.contains(&canonical) {
            return Ok(canonical);
        }

        // Sessions remember the path they were created with; this keeps a live
        // session usable after its binding was removed.
        let session_paths = self
            .db()
            .list_session_local_paths(&fxg_db::SessionFilter {
                node_id: Some(self.node_id().into()),
                include_archived: true,
                ..fxg_db::SessionFilter::default()
            })
            .await?;
        let known_session_path = session_paths
            .iter()
            .any(|path| fxg_pty::canonicalize(path).is_ok_and(|path| path == canonical));
        if known_session_path {
            return Ok(canonical);
        }

        Err(NodeError::InvalidState(format!(
            "path is not a registered workspace: {}",
            canonical.display()
        )))
    }

    /// Writes `path_exists` (live value) into this node's bindings.
    ///
    /// The node-side DB only holds this node's bindings, so other nodes are not checked.
    pub fn refresh_binding_path_state(&self, projects: &mut [ProjectSummary]) {
        for project in projects.iter_mut() {
            for binding in project.bindings.iter_mut() {
                if binding.node_id.as_str() == self.node_id() {
                    binding.path_exists = Path::new(&binding.local_path).is_dir();
                }
            }
        }
    }

    /// Writes an explicit `project_key` link and applies it immediately
    /// (Client API implementation shared with the Web UI).
    ///
    /// Linking a Worktree records the link on the main Worktree root so that other
    /// Worktrees of the same repository inherit it. Existing sessions of every
    /// affected path follow the new `project_id`.
    pub async fn project_link(
        &self,
        dir: &Path,
        project_key: &str,
    ) -> Result<ResolvedProject, NodeError> {
        let project_key = project_key.strip_prefix("user:").unwrap_or(project_key);
        project::validate_project_key(project_key)?;
        let canonical = fxg_pty::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let link_root = match crate::git::toplevel(&canonical).await? {
            Some(root) => {
                if crate::git::is_worktree(&root).await.unwrap_or(false) {
                    crate::git::main_worktree_root(&root).await?.unwrap_or(root)
                } else {
                    root
                }
            }
            None => canonical.clone(),
        };
        let link_path = link_root.to_string_lossy().into_owned();
        self.db()
            .upsert_project_path_link(&link_path, project_key)
            .await?;

        // Re-resolve every path this node knows about so Worktrees and sessions
        // follow the new identity.
        let mut paths: Vec<PathBuf> = vec![link_root.clone(), canonical.clone()];
        let session_paths = self
            .db()
            .list_session_local_paths(&fxg_db::SessionFilter {
                node_id: Some(self.node_id().into()),
                include_archived: true,
                ..fxg_db::SessionFilter::default()
            })
            .await?;
        paths.extend(session_paths.into_iter().map(PathBuf::from));
        paths.sort();
        paths.dedup();

        let mut affected: Vec<(String, String)> = Vec::new();
        for path in paths {
            match self.resolve_and_register_project(&path).await {
                Ok(resolved) => affected.push((
                    resolved.local_path.to_string_lossy().into_owned(),
                    resolved.project_id,
                )),
                Err(err) => {
                    tracing::warn!(
                        path = %path.display(),
                        "failed to re-resolve project after link: {err}"
                    );
                }
            }
        }
        affected.sort();
        affected.dedup();
        self.db()
            .reassign_sessions_project(self.node_id(), &affected)
            .await?;
        for (path, project_id) in &affected {
            self.db()
                .delete_other_project_bindings(self.node_id(), path, project_id)
                .await?;
        }
        self.db().delete_orphan_projects().await?;
        self.bump_state_revision().await?;

        self.resolve_and_register_project(&canonical).await
    }

    /// Scans and registers Git repositories under the given directory (or
    /// `node.project_scan_dirs` when omitted).
    ///
    /// Returns the list of directories actually scanned.
    pub async fn project_scan(&self, dir: Option<&Path>) -> Result<Vec<String>, NodeError> {
        let scan_dirs: Vec<PathBuf> = match dir {
            Some(dir) => vec![dir.to_path_buf()],
            None => self
                .node_settings()
                .project_scan_dirs
                .iter()
                .map(PathBuf::from)
                .collect(),
        };
        if scan_dirs.is_empty() {
            return Err(NodeError::InvalidState(
                "no scan directories configured (set project_scan_dirs in the node settings)"
                    .to_owned(),
            ));
        }
        for scan_dir in &scan_dirs {
            let repositories = crate::git::find_repositories(scan_dir, SCAN_MAX_DEPTH)?;
            for repo in repositories {
                self.resolve_and_register_project(&repo).await?;
            }
        }
        Ok(scan_dirs
            .iter()
            .map(|dir| dir.to_string_lossy().into_owned())
            .collect())
    }

    /// Cleans up worktree administrative data (`git worktree prune`).
    pub async fn worktree_prune(
        &self,
        repo: &Path,
        source: &AuditSource,
    ) -> Result<String, NodeError> {
        let output = worktree::prune_worktrees(repo).await?;
        self.record_audit(
            fxg_db::audit::actions::WORKTREE_PRUNE,
            source,
            None,
            serde_json::json!({
                "repo": repo.to_string_lossy(),
                "output": output.trim(),
            }),
        )
        .await;
        Ok(output)
    }

    /// Returns the available agents and registry import candidates
    /// (`GET /api/v1/agents`).
    pub async fn agents_catalog(&self) -> Result<AgentsResponse, NodeError> {
        let catalog = self.session_manager().catalog();
        let node_id = self.node_id().to_owned();
        let agents = catalog
            .list()
            .into_iter()
            .map(|entry| {
                let available = entry.is_available();
                let mut sources = Vec::new();
                if entry.custom.is_some() {
                    sources.push(AgentSource::Custom);
                }
                let mut external_path = None;
                for source in &entry.sources {
                    if let LocalSource::External(path) = source {
                        external_path = Some(path.to_string_lossy().into_owned());
                        sources.push(AgentSource::External);
                    }
                }
                AgentSummary {
                    id: entry.id,
                    name: entry.name,
                    version: entry.version,
                    description: entry.description,
                    sources,
                    external_path,
                    custom_config: entry.custom,
                    extension: entry.extension,
                    capabilities: entry.capabilities,
                    backend: entry.backend,
                    has_management: entry.has_management,
                    icon: entry.icon,
                    installed_nodes: if available {
                        vec![node_id.clone()]
                    } else {
                        Vec::new()
                    },
                }
            })
            .collect();

        // The registry is only used by the import dialog. A failed or slow
        // fetch must not hide the built-in and custom agents above.
        let custom_ids: std::collections::BTreeSet<String> =
            catalog.custom_agents().into_keys().collect();
        let registry =
            match tokio::time::timeout(std::time::Duration::from_secs(5), catalog.index(false))
                .await
            {
                Ok(Ok(index)) => index
                    .agents
                    .iter()
                    .map(|agent| {
                        catalog
                            .registry()
                            .import_summary(agent, custom_ids.contains(&agent.id))
                    })
                    .collect(),
                Ok(Err(err)) => {
                    tracing::warn!("failed to load ACP registry: {err:#}");
                    Vec::new()
                }
                Err(_) => {
                    tracing::warn!("timed out while loading the ACP registry import catalog");
                    Vec::new()
                }
            };
        Ok(AgentsResponse { agents, registry })
    }

    /// Runs an agent management action and returns a display message.
    ///
    /// On success, updates the node's own `nodes` row (the list of available agents).
    pub async fn manage_agent(&self, action: &AgentAction) -> Result<String, NodeError> {
        let message = self.manage_agent_action(action).await?;
        self.bump_state_revision().await?;
        Ok(message)
    }

    /// The body of [`Self::manage_agent`] (does not update the node row).
    async fn manage_agent_action(&self, action: &AgentAction) -> Result<String, NodeError> {
        let catalog = self.session_manager().catalog();
        match action {
            AgentAction::RefreshCatalog => {
                catalog.index(true).await.map_err(agent_error)?;
                Ok("refreshed catalog".to_owned())
            }
            AgentAction::UpsertCustom { agent_id, config } => {
                if agent_id.trim().is_empty()
                    || agent_id.contains(|ch: char| ch.is_whitespace() || ch == '/' || ch == '\\')
                {
                    return Err(NodeError::Agent(format!(
                        "invalid custom agent id: {agent_id:?}"
                    )));
                }
                if config.command.trim().is_empty() {
                    return Err(NodeError::Agent(format!(
                        "custom agent {agent_id} requires a non-empty command"
                    )));
                }
                if catalog.is_driver_backed(agent_id) {
                    return Err(NodeError::Agent(format!(
                        "custom agent id {agent_id} is reserved by a built-in driver"
                    )));
                }
                if let Some(extension) = config.extension.as_deref()
                    && catalog.extension(extension).is_none()
                {
                    return Err(NodeError::Agent(format!(
                        "custom agent {agent_id} references an unknown extension: {extension}"
                    )));
                }
                validate_custom_agent_env_secrets(config)?;
                self.db().upsert_custom_agent(agent_id, config).await?;
                self.refresh_agent_catalog().await?;
                Ok(format!(
                    "saved custom agent {agent_id} ({})",
                    config.command
                ))
            }
            AgentAction::RemoveCustom { agent_id } => {
                let removed = self.db().delete_custom_agent(agent_id).await? > 0;
                self.refresh_agent_catalog().await?;
                Ok(if removed {
                    format!("removed custom agent {agent_id}")
                } else {
                    format!("custom agent {agent_id} is not defined")
                })
            }
            AgentAction::ImportRegistryAgent {
                agent_id,
                extension,
            } => {
                let id = catalog.resolve_alias(agent_id);
                if catalog.is_driver_backed(&id) {
                    return Err(NodeError::Agent(format!(
                        "agent id {id} is reserved by a built-in driver"
                    )));
                }
                if catalog.custom_agents().contains_key(&id) {
                    return Err(NodeError::Agent(format!(
                        "custom agent {id} already exists; edit or remove it instead"
                    )));
                }
                if let Some(extension) = extension.as_deref()
                    && catalog.extension(extension).is_none()
                {
                    return Err(NodeError::Agent(format!(
                        "registry agent {id} references an unknown extension: {extension}"
                    )));
                }
                let index = catalog.index(false).await.map_err(agent_error)?;
                let agent = index.find(&id).ok_or_else(|| {
                    NodeError::Agent(format!("agent not found in registry: {id}"))
                })?;
                let config = catalog
                    .registry()
                    .import_custom_config(agent, extension.clone())
                    .map_err(agent_error)?;
                validate_custom_agent_env_secrets(&config)?;
                self.db().upsert_custom_agent(&id, &config).await?;
                self.refresh_agent_catalog().await?;
                Ok(format!(
                    "imported {id} from the registry ({})",
                    config.command
                ))
            }
        }
    }

    /// Resolves the local path of the project's main repository (not a worktree).
    ///
    /// If there is no main binding, returns the path of the first binding.
    pub async fn project_main_repo(&self, project_id: &str) -> Result<PathBuf, NodeError> {
        let projects = self.db().list_projects().await?;
        let project = projects
            .iter()
            .find(|project| project.project_id.as_str() == project_id)
            .ok_or_else(|| NodeError::InvalidWorktree(format!("unknown project: {project_id}")))?;
        let mut bindings: Vec<_> = project
            .bindings
            .iter()
            .filter(|binding| binding.node_id.as_str() == self.node_id())
            .collect();
        if bindings.is_empty() {
            return Err(NodeError::InvalidWorktree(format!(
                "project is not bound to this node: {project_id}"
            )));
        }
        bindings.sort_by_key(|binding| (binding.is_worktree, -binding.last_used_at));
        Ok(PathBuf::from(&bindings[0].local_path))
    }

    /// Returns the worktree list (resolved from `cwd` or the main repositories of registered projects).
    pub async fn worktree_list(
        &self,
        cwd: Option<&Path>,
        project_id: Option<&str>,
    ) -> Result<Vec<WorktreeInfo>, NodeError> {
        let repos: Vec<PathBuf> = match cwd {
            Some(cwd) => vec![cwd.to_path_buf()],
            None => {
                let projects = self.db().list_projects().await?;
                projects
                    .into_iter()
                    .filter(|project| project_id.is_none_or(|id| id == project.project_id.as_str()))
                    .flat_map(|project| {
                        project
                            .bindings
                            .into_iter()
                            .filter(|binding| {
                                binding.node_id.as_str() == self.node_id() && !binding.is_worktree
                            })
                            .map(|binding| PathBuf::from(binding.local_path))
                    })
                    .collect()
            }
        };

        let mut worktrees = Vec::new();
        for repo in repos {
            let entries = worktree::list_worktrees(&repo).await?;
            for entry in entries {
                worktrees.push(WorktreeInfo {
                    node_id: self.node_id().into(),
                    path: entry.path.to_string_lossy().into_owned(),
                    branch: entry.branch,
                    head_commit: entry.head,
                    is_main: entry.is_main,
                });
            }
        }
        worktrees.sort_by(|a, b| a.path.cmp(&b.path));
        worktrees.dedup_by(|a, b| a.path == b.path);
        Ok(worktrees)
    }

    /// Creates a new worktree and updates the binding and audit log.
    ///
    /// If `expected_project_id` is given and does not match the resolution of
    /// `repo`, the request is rejected (detects mistakes from the CLI).
    pub async fn worktree_add(
        &self,
        repo: &Path,
        expected_project_id: Option<&str>,
        branch: &str,
        base_branch: Option<String>,
        source: &AuditSource,
    ) -> Result<WorktreeAddOutcome, NodeError> {
        let resolved = self.resolve_and_register_project(repo).await?;
        let repo_root = resolved
            .git_root
            .clone()
            .ok_or_else(|| NodeError::NotARepository(repo.to_path_buf()))?;
        if let Some(expected) = expected_project_id
            && expected != resolved.project_id
        {
            return Err(NodeError::InvalidWorktree(format!(
                "project_id mismatch: {expected} (resolved: {})",
                resolved.project_id
            )));
        }

        let worktrees_dir = self.paths().worktrees_dir();
        let outcome = worktree::ensure_worktree(&worktree::WorktreeAddRequest {
            repo: &repo_root,
            project_id: &resolved.project_id,
            branch,
            base_branch: base_branch.as_deref(),
            worktrees_dir: &worktrees_dir,
        })
        .await?;

        // Register the worktree as a node binding
        self.db()
            .upsert_project(&resolved.to_project_record())
            .await?;
        let mut binding = resolved.to_binding_record(self.node_id(), true, Some(branch));
        binding.local_path = outcome.path.to_string_lossy().into_owned();
        self.db().upsert_project_binding(&binding).await?;

        self.record_audit(
            fxg_db::audit::actions::WORKTREE_MANAGE,
            source,
            None,
            serde_json::json!({
                "action": "add",
                "branch": branch,
                "path": outcome.path.to_string_lossy(),
                "created": outcome.created,
            }),
        )
        .await;

        Ok(outcome)
    }

    /// Removes a worktree and updates the binding and audit log.
    ///
    /// Without `repo_hint`, searches the worktree lists of registered main
    /// repositories for the repository containing `target`.
    pub async fn worktree_remove(
        &self,
        repo_hint: Option<&Path>,
        target: &Path,
        force: bool,
        source: &AuditSource,
    ) -> Result<(), NodeError> {
        let repo = match repo_hint {
            Some(repo) => repo.to_path_buf(),
            None => self.find_repo_for_worktree(target).await?,
        };
        worktree::remove_worktree(&repo, target, force).await?;
        if let Err(err) = self
            .db()
            .delete_project_binding(self.node_id(), &target.to_string_lossy())
            .await
        {
            tracing::warn!(
                path = %target.display(),
                "worktree removed but its project binding could not be deleted: {err}"
            );
        }

        self.record_audit(
            fxg_db::audit::actions::WORKTREE_MANAGE,
            source,
            None,
            serde_json::json!({
                "action": "remove",
                "path": target.to_string_lossy(),
                "force": force,
            }),
        )
        .await;
        self.trigger_node_hello();
        Ok(())
    }

    /// Finds the main repository containing the worktree at `target`.
    async fn find_repo_for_worktree(&self, target: &Path) -> Result<PathBuf, NodeError> {
        let projects = self.db().list_projects().await?;
        let main_roots: Vec<PathBuf> = projects
            .iter()
            .flat_map(|project| {
                project
                    .bindings
                    .iter()
                    .filter(|binding| {
                        binding.node_id.as_str() == self.node_id() && !binding.is_worktree
                    })
                    .map(|binding| PathBuf::from(&binding.local_path))
            })
            .collect();
        let canonical_target = match fxg_pty::canonicalize(target) {
            Ok(path) => Some(path),
            Err(err) => {
                tracing::debug!(
                    path = %target.display(),
                    "failed to canonicalize the target worktree: {err}"
                );
                None
            }
        };
        let mut failures = Vec::new();
        for root in main_roots {
            let entries = match worktree::list_worktrees(&root).await {
                Ok(entries) => entries,
                Err(err) => {
                    tracing::warn!(
                        root = %root.display(),
                        "failed to list worktrees while resolving {}: {err}",
                        target.display()
                    );
                    failures.push(format!("{}: {err}", root.display()));
                    continue;
                }
            };
            let found = entries.iter().any(|entry| {
                let canonical_entry = match fxg_pty::canonicalize(&entry.path) {
                    Ok(path) => Some(path),
                    Err(err) => {
                        tracing::debug!(
                            path = %entry.path.display(),
                            "failed to canonicalize a worktree entry: {err}"
                        );
                        None
                    }
                };
                entry.path == target
                    || (canonical_target.is_some() && canonical_entry == canonical_target)
            });
            if found {
                return Ok(root);
            }
        }
        let detail = if failures.is_empty() {
            String::new()
        } else {
            format!(
                " (some repositories could not be inspected: {})",
                failures.join("; ")
            )
        };
        Err(NodeError::InvalidWorktree(format!(
            "worktree not found: {}{detail}",
            target.display()
        )))
    }
}

// ----------------------------------------------------------------------
// Typed settings snapshots and secrets
// ----------------------------------------------------------------------

use fxg_protocol::SecretId;
use fxg_protocol::config::{NodeConfig, process_env};
use fxg_protocol::settings::{
    ConfigSource, NodeBootstrapView, NodeSettingsSnapshot, SecretSummary, SourcedValue,
    UpsertSecretRequest, sourced_bool, sourced_list, sourced_option, sourced_string,
};

impl DaemonState {
    /// Builds the typed settings snapshot exposed by
    /// `GET /api/v1/nodes/{node_id}/settings`.
    pub async fn node_settings_snapshot(&self) -> Result<NodeSettingsSnapshot, NodeError> {
        let config = match NodeConfig::load_from_path(&self.paths().config_path(), &process_env) {
            Ok(config) => config,
            Err(err) => {
                tracing::warn!("failed to read node.toml for the settings view: {err}");
                NodeConfig::default()
            }
        };
        let env = process_env;
        let data_dir_source = if env(fxg_protocol::paths::ENV_FXG_HOME).is_some() {
            ConfigSource::Env
        } else {
            ConfigSource::Default
        };
        let data_dir = SourcedValue::new(
            self.paths().data_dir().to_string_lossy().into_owned(),
            data_dir_source.clone(),
            (data_dir_source == ConfigSource::Env)
                .then(|| fxg_protocol::paths::ENV_FXG_HOME.to_owned()),
        );

        let node_id = sourced_string(
            &env,
            self.config().node_id.clone(),
            fxg_protocol::config::env_keys::NODE_ID,
            config.node_id.clone(),
            "node_id",
            None,
            None,
        );
        let listen_addr = sourced_string(
            &env,
            self.config().listen_addr.clone(),
            fxg_protocol::config::env_keys::NODE_LISTEN_ADDR,
            config.listen_addr.clone(),
            "listen_addr",
            Some(NodeConfig::DEFAULT_LISTEN_ADDR),
            Some("--listen"),
        );
        let allowed_hosts = sourced_list(
            &env,
            self.config().allowed_hosts.clone(),
            fxg_protocol::config::env_keys::NODE_ALLOWED_HOSTS,
            &config.allowed_hosts,
            "allowed_hosts",
        );
        let allowed_origins = sourced_list(
            &env,
            self.config().allowed_origins.clone(),
            fxg_protocol::config::env_keys::NODE_ALLOWED_ORIGINS,
            &config.allowed_origins,
            "allowed_origins",
        );
        let log = &self.config().log;
        let log_level = sourced_string(
            &env,
            log.level.clone().unwrap_or_else(|| "info".to_owned()),
            fxg_protocol::config::env_keys::LOG_LEVEL,
            config.log.level.clone(),
            "log.level",
            Some("info"),
            Some("--log-level"),
        );
        let log_file = sourced_option(
            &env,
            log.file.clone().filter(|value| value != "-"),
            fxg_protocol::config::env_keys::LOG_FILE,
            config.log.file.clone(),
            "log.file",
            Some("--log-file"),
        );
        let log_format = sourced_string(
            &env,
            log.format.clone().unwrap_or_else(|| "text".to_owned()),
            fxg_protocol::config::env_keys::LOG_FORMAT,
            config.log.format.clone(),
            "log.format",
            Some("text"),
            Some("--log-format"),
        );
        let log_no_color = sourced_bool(
            &env,
            log.no_color,
            fxg_protocol::config::env_keys::LOG_NO_COLOR,
            config.log.no_color,
            "log.no_color",
            false,
            Some("--no-color"),
        );

        Ok(NodeSettingsSnapshot {
            bootstrap: NodeBootstrapView {
                data_dir,
                node_id,
                listen_addr,
                allowed_hosts,
                allowed_origins,
                log_level,
                log_file,
                log_format,
                log_no_color,
            },
            node: self.node_settings(),
            agents: self.agent_settings(),
            pairing: self.pairing_settings().await?,
        })
    }

    /// Lists secret metadata with `used_by` and `configured` filled in.
    pub async fn node_secrets(&self) -> Result<Vec<SecretSummary>, NodeError> {
        Ok(fxg_db::secrets::list_secrets(self.db(), self.paths()).await?)
    }

    /// Stores a node-owned secret (write-only).
    pub async fn upsert_node_secret(
        &self,
        id: &SecretId,
        request: &UpsertSecretRequest,
    ) -> Result<Vec<SecretSummary>, NodeError> {
        Ok(fxg_db::secrets::upsert_secret(self.db(), self.paths(), id, request).await?)
    }

    /// Deletes a node-owned secret after checking references.
    pub async fn delete_node_secret(&self, id: &SecretId) -> Result<Vec<SecretSummary>, NodeError> {
        Ok(fxg_db::secrets::delete_secret(self.db(), self.paths(), id).await?)
    }
}

// ----------------------------------------------------------------------
// Operations driven by the hub (Node RPC / commands)
// ----------------------------------------------------------------------

use fxg_api::PtyChannelError;

impl DaemonState {
    /// Rejects a request addressed to another node.
    pub(crate) fn ensure_local_node(&self, node_id: &str) -> Result<(), NodeError> {
        if node_id == self.node_id() {
            Ok(())
        } else {
            Err(NodeError::InvalidState(format!(
                "requested node {node_id} but this node is {}",
                self.node_id()
            )))
        }
    }

    /// Opens (or attaches to) a workspace terminal for a hub request.
    ///
    /// The workspace path is validated against the registered project bindings so
    /// the hub cannot open a PTY in an arbitrary directory.
    pub async fn pty_open(
        &self,
        params: fxg_api::PtyOpenParams,
    ) -> Result<fxg_api::PtyOpenOutcome, PtyChannelError> {
        self.ensure_local_node(params.node_id.as_str())
            .map_err(|err| PtyChannelError::not_found(err.to_string()))?;
        let path = self
            .validate_terminal_path(&params.path)
            .await
            .map_err(|err| PtyChannelError::forbidden(err.to_string()))?;
        let mut request = fxg_pty::PtySpawnRequest::new(params.pty_id.clone());
        request.session_id = params.session_id.as_ref().map(ToString::to_string);
        request.workspace = Some(path.clone());
        request.terminal_id = params.terminal_id.clone();
        request.cwd = Some(path.clone());
        request.cols = params.cols;
        request.rows = params.rows;
        let opened = self
            .pty()
            .open(request, params.new)
            .map_err(PtyChannelError::internal)?;
        let source = if params.remote {
            AuditSource::remote(self.node_id())
        } else {
            AuditSource::local()
        };
        self.record_audit(
            fxg_db::audit::actions::PTY_SPAWN,
            &source,
            params.session_id.as_ref().map(|id| id.as_str()),
            serde_json::json!({
                "pty_id": opened.info.pty_id,
                "path": path.to_string_lossy(),
                "attached": opened.attached,
            }),
        )
        .await;
        Ok(fxg_api::PtyOpenOutcome {
            pty_id: opened.info.pty_id,
            path: opened.info.path.to_string_lossy().into_owned(),
            attached: opened.attached,
            cols: opened.info.cols,
            rows: opened.info.rows,
        })
    }

    /// Agent-managed MCP operation requested by the hub.
    pub async fn agent_mcp_action(
        &self,
        node_id: &str,
        agent_id: &str,
        name: &str,
        action: AgentMcpAction,
    ) -> Result<AgentManagementSnapshot, NodeError> {
        self.ensure_local_node(node_id)?;
        let management = self
            .session_manager()
            .catalog()
            .management(agent_id)
            .ok_or_else(|| agent_management_unavailable(agent_id))?;
        management
            .mcp_action(name, action)
            .await
            .map_err(agent_error)?;
        management.snapshot().await.map_err(agent_error)
    }

    /// Agent-managed MCP definition upsert requested by the hub.
    pub async fn agent_mcp_upsert(
        &self,
        node_id: &str,
        agent_id: &str,
        name: &str,
        definition: AgentMcpDefinition,
    ) -> Result<AgentManagementSnapshot, NodeError> {
        self.ensure_local_node(node_id)?;
        let management = self
            .session_manager()
            .catalog()
            .management(agent_id)
            .ok_or_else(|| agent_management_unavailable(agent_id))?;
        management
            .upsert_mcp(name, &definition)
            .await
            .map_err(agent_error)?;
        management.snapshot().await.map_err(agent_error)
    }

    /// Agent-managed MCP removal requested by the hub.
    pub async fn agent_mcp_remove(
        &self,
        node_id: &str,
        agent_id: &str,
        name: &str,
    ) -> Result<AgentManagementSnapshot, NodeError> {
        self.ensure_local_node(node_id)?;
        let management = self
            .session_manager()
            .catalog()
            .management(agent_id)
            .ok_or_else(|| agent_management_unavailable(agent_id))?;
        management.remove_mcp(name).await.map_err(agent_error)?;
        management.snapshot().await.map_err(agent_error)
    }
    /// Detaches a hub client from a PTY (output is retained for reattach).
    pub fn pty_detach(&self, pty_id: &str) {
        self.pty().detach(pty_id);
    }
}

/// The agent does not expose native management operations.
fn agent_management_unavailable(agent_id: &str) -> NodeError {
    NodeError::InvalidState(format!(
        "agent {agent_id} does not expose native management"
    ))
}

impl DaemonState {
    /// Builds the diagnostics payload returned to the hub
    /// (`NodeRpcRequest::Diagnostics`).
    pub async fn diagnostics_response(
        &self,
    ) -> Result<fxg_protocol::client_api::DiagnosticsResponse, NodeError> {
        use fxg_protocol::common::{ComponentHealth, ComponentName, ComponentState, SystemStatus};
        use fxg_protocol::util::now_ms;

        let now = now_ms();
        let mut components = Vec::new();
        match self.db().health_check().await {
            Ok(()) => {
                components.push(ComponentHealth::ok(ComponentName::Db, now));
                components.push(ComponentHealth::ok(ComponentName::Migrations, now));
            }
            Err(err) => {
                let message = format!("database unavailable: {err}");
                components.push(ComponentHealth::failed(
                    ComponentName::Db,
                    ComponentState::Error,
                    &message,
                    now,
                ));
                components.push(ComponentHealth::failed(
                    ComponentName::Migrations,
                    ComponentState::Error,
                    message,
                    now,
                ));
            }
        }
        components.push(ComponentHealth::ok(ComponentName::Http, now));
        components.extend(self.role_health(now).await);
        components.push(self.disk_health(now));

        let agents = self
            .session_manager()
            .agent_diagnostics()
            .into_iter()
            .map(
                |(agent_id, stderr_tail)| fxg_protocol::client_api::AgentDiagnostics {
                    agent_id,
                    stderr_tail,
                },
            )
            .collect();

        Ok(fxg_protocol::client_api::DiagnosticsResponse {
            node_id: self.node_id().to_owned(),
            generated_at: now,
            agents,
            node_log: Some(self.paths().log_path().to_string_lossy().into_owned()),
            health: SystemStatus {
                checked_at: now,
                components,
                counters: self.diagnostics_counters().snapshot(),
            },
        })
    }

    /// Node ⇔ hub link health as a component.
    async fn role_health(&self, now: i64) -> Vec<fxg_protocol::common::ComponentHealth> {
        use fxg_protocol::common::{ComponentHealth, ComponentName, ComponentState};

        let link = self.hub_link();
        let mut sync = match link.state {
            fxg_protocol::client_api::HubLinkState::Standalone => ComponentHealth {
                component: ComponentName::Sync,
                state: ComponentState::NotMeasured,
                message: Some("hub is not configured (local-only mode)".to_owned()),
                last_ok_at: None,
                last_error_at: None,
            },
            fxg_protocol::client_api::HubLinkState::Connected => {
                ComponentHealth::ok(ComponentName::Sync, now)
            }
            fxg_protocol::client_api::HubLinkState::Connecting => ComponentHealth::failed(
                ComponentName::Sync,
                ComponentState::Degraded,
                "connecting to the hub",
                now,
            ),
            fxg_protocol::client_api::HubLinkState::Unauthorized => ComponentHealth::failed(
                ComponentName::Sync,
                ComponentState::Error,
                link.message
                    .clone()
                    .unwrap_or_else(|| "the hub rejected the pairing token".to_owned()),
                now,
            ),
            fxg_protocol::client_api::HubLinkState::Failed => ComponentHealth::failed(
                ComponentName::Sync,
                ComponentState::Error,
                link.message
                    .clone()
                    .unwrap_or_else(|| "not connected to the hub".to_owned()),
                now,
            ),
        };
        if !matches!(
            link.state,
            fxg_protocol::client_api::HubLinkState::Standalone
        ) {
            match self.db().unsynced_event_count().await {
                Ok(backlog) if backlog > 1000 => {
                    sync = ComponentHealth::failed(
                        ComponentName::Sync,
                        ComponentState::Degraded,
                        format!("{backlog} events are waiting in the outbox"),
                        now,
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::debug!("failed to read the outbox backlog: {err}");
                }
            }
        }
        vec![sync]
    }

    /// Free-space check of the data directory.
    fn disk_health(&self, now: i64) -> fxg_protocol::common::ComponentHealth {
        use fxg_protocol::common::{ComponentHealth, ComponentName, ComponentState};

        const DEGRADED: u64 = 1024 * 1024 * 1024;
        const ERROR: u64 = 100 * 1024 * 1024;
        let home = self.paths().data_dir();
        match fs4::available_space(home) {
            Ok(available) if available < ERROR => ComponentHealth::failed(
                ComponentName::Disk,
                ComponentState::Error,
                format!("only {available} bytes are free in the data directory"),
                now,
            ),
            Ok(available) if available < DEGRADED => ComponentHealth::failed(
                ComponentName::Disk,
                ComponentState::Degraded,
                format!("only {available} bytes are free in the data directory"),
                now,
            ),
            Ok(_) => ComponentHealth::ok(ComponentName::Disk, now),
            Err(err) => ComponentHealth::failed(
                ComponentName::Disk,
                ComponentState::NotMeasured,
                format!("failed to read free disk space: {err}"),
                now,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fxg_protocol::SecretId;
    use fxg_protocol::settings::CustomAgentConfig;

    #[test]
    fn rejects_system_and_traversal_secret_ids() {
        let mut config = CustomAgentConfig::default();
        config
            .env_secrets
            .insert("TOKEN".to_owned(), SecretId::new("system.auth_token"));
        assert!(validate_custom_agent_env_secrets(&config).is_err());

        config
            .env_secrets
            .insert("TOKEN".to_owned(), SecretId::new("../auth_token"));
        assert!(validate_custom_agent_env_secrets(&config).is_err());

        config
            .env_secrets
            .insert("TOKEN".to_owned(), SecretId::new("OPENAI_API_KEY"));
        assert!(validate_custom_agent_env_secrets(&config).is_ok());
    }
}
