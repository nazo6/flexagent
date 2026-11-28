use super::prompt::*;
use super::replay::*;
use super::stream::*;
use super::*;

impl SessionManager {
    /// Starts a new session (`fxg session new`).
    pub async fn ensure_session(
        &self,
        command_id: &CommandId,
        cwd: &Path,
        agent_id: &str,
        extra_args: &[String],
        initial_mode: Option<&str>,
    ) -> Result<EnsureSessionOutcome, NodeError> {
        if !self.begin_command(command_id) {
            return Err(NodeError::CommandDuplicate(command_id.to_string()));
        }

        let resolved =
            project::resolve_project(cwd, &self.inner.node_id, self.inner.bus.db()).await?;
        let session_id = uuid_v7();

        let spec = self
            .resolve_launch_spec(agent_id, &resolved.local_path, extra_args)
            .await?;

        // SessionCreated (node_seq = 1)
        let (git_branch, is_worktree) =
            git_metadata_or_warn(&resolved.local_path, &session_id).await;
        let title = format!("{} @ {}", spec.display_name, resolved.name);
        self.inner
            .bus
            .create_session(
                &session_id,
                UnifiedEventPayload::SessionCreated {
                    node_id: self.inner.node_id.clone().into(),
                    project_id: resolved.project_id.clone().into(),
                    project_name: resolved.name.clone(),
                    local_path: resolved.local_path.to_string_lossy().into_owned(),
                    git_branch,
                    is_worktree,
                    agent_id: spec.agent_id.clone(),
                    parent_session_id: None,
                    title: title.clone(),
                },
            )
            .await?;

        let _started = self
            .start_driver_session(StartDriverParams {
                session_id: &session_id,
                title: &title,
                cwd: &resolved.local_path,
                spec: &spec,
                extra_args: extra_args.to_vec(),
                initial_mode: initial_mode.map(str::to_owned),
                has_custom_title: false,
                resume: None,
                fork_from: None,
                fork_before_message_id: None,
                initial_config: Vec::new(),
            })
            .await?;

        Ok(EnsureSessionOutcome { session_id })
    }

    /// Starts a new session with an explicit session ID (`StartSession` / local REST).
    ///
    /// Differs from [`Self::ensure_session`] in that (1) the caller assigns
    /// `session_id` and (2) it takes a resolved `local_path` instead of `cwd`.
    /// Project resolution (`project_id`) uses the node-side authoritative data.
    pub async fn start_session(
        &self,
        params: StartSessionParams<'_>,
    ) -> Result<EnsureSessionOutcome, NodeError> {
        if !self.begin_command(params.command_id) {
            return Err(NodeError::CommandDuplicate(params.command_id.to_string()));
        }
        self.start_session_inner(params).await
    }

    /// Body of [`Self::start_session`] (the caller owns command deduplication).
    pub(super) async fn start_session_inner(
        &self,
        params: StartSessionParams<'_>,
    ) -> Result<EnsureSessionOutcome, NodeError> {
        // ACP-native fork: the source session must live on this node and use the
        // same agent. The caller-provided agent ID is ignored in that case.
        let fork_source = if let Some(source_id) = params.fork_from_session_id {
            Some(
                self.inner
                    .bus
                    .db()
                    .get_session(source_id)
                    .await?
                    .ok_or_else(|| NodeError::InvalidSession(source_id.to_owned()))?,
            )
        } else {
            None
        };
        let fork_from = match fork_source.as_ref() {
            Some(source) => Some(source.agent_session_id.clone().ok_or_else(|| {
                NodeError::ForkUnsupported(format!(
                    "source session {} has no agent session binding",
                    source.session_id
                ))
            })?),
            None => None,
        };
        // The ACP-native fork path can only fork the agent's current state. A
        // boundary earlier than the latest event is therefore not supported yet;
        // reject it explicitly so clients can disable that Fork action instead of
        // silently producing a fork that contains later history.
        let mut fork_before_message_id = None;
        let fork_up_to_node_seq = match (fork_source.as_ref(), params.fork_up_to_node_seq) {
            (Some(source), Some(up_to)) => {
                if up_to > source.last_node_seq {
                    return Err(NodeError::InvalidSession(format!(
                        "fork boundary {up_to} is beyond the source's latest event {}",
                        source.last_node_seq
                    )));
                }
                if up_to != source.last_node_seq {
                    if !source.fork_scope.supports_message_boundary() {
                        return Err(NodeError::ForkScopeUnsupported(format!(
                            "the agent can only fork at the current end of the source session ({}), not at {up_to}",
                            source.last_node_seq
                        )));
                    }
                    fork_before_message_id = self
                        .next_agent_message_id_after(source.session_id.as_str(), up_to)
                        .await?;
                    if fork_before_message_id.is_none() {
                        return Err(NodeError::ForkScopeUnsupported(format!(
                            "no agent message boundary is available after {up_to}"
                        )));
                    }
                }
                up_to
            }
            (Some(source), None) => source.last_node_seq,
            (None, Some(_)) => {
                return Err(NodeError::InvalidState(
                    "a fork boundary was provided without a source session".to_owned(),
                ));
            }
            (None, None) => 0,
        };
        let effective_agent_id = fork_source
            .as_ref()
            .map_or(params.agent_id, |source| source.agent_id.as_str());

        let resolved =
            project::resolve_project(params.local_path, &self.inner.node_id, self.inner.bus.db())
                .await?;
        let extra_args_vec: Vec<String> = params.extra_args.map(|s| s.to_vec()).unwrap_or_default();
        let spec = self
            .resolve_launch_spec(effective_agent_id, &resolved.local_path, &extra_args_vec)
            .await?;

        // SessionCreated (node_seq = 1)
        let (git_branch, is_worktree) =
            git_metadata_or_warn(&resolved.local_path, params.session_id).await;
        let default_title = match fork_source.as_ref() {
            Some(source) => format!("Fork of {}", source.title),
            None => format!("{} @ {}", spec.display_name, resolved.name),
        };
        let (title, has_custom_title) = if let Some(prompt) = params.initial_prompt
            && let Some(derived) = derive_title_from_prompt(&prompt.text)
        {
            (derived, true)
        } else {
            (default_title, false)
        };
        self.inner
            .bus
            .create_session(
                params.session_id,
                UnifiedEventPayload::SessionCreated {
                    node_id: self.inner.node_id.clone().into(),
                    project_id: resolved.project_id.clone().into(),
                    project_name: resolved.name.clone(),
                    local_path: resolved.local_path.to_string_lossy().into_owned(),
                    git_branch,
                    is_worktree,
                    agent_id: spec.agent_id.clone(),
                    parent_session_id: fork_source.as_ref().map(|source| source.session_id.clone()),
                    title: title.clone(),
                },
            )
            .await?;

        let _started = self
            .start_driver_session(StartDriverParams {
                session_id: params.session_id,
                title: &title,
                cwd: &resolved.local_path,
                spec: &spec,
                extra_args: extra_args_vec,
                initial_mode: params.mode.map(str::to_owned),
                has_custom_title,
                resume: None,
                fork_from: fork_from.as_deref(),
                fork_before_message_id,
                initial_config: params.initial_config.to_vec(),
            })
            .await?;

        // ACP-native forks inherit the agent-side conversation, but the child's
        // event log starts empty. Mirror the parent's conversation so the Web UI
        // and CLI show what the agent already knows (session-scoped meta events
        // stay with the source).
        if let Some(source) = fork_source.as_ref() {
            let copied = self
                .inner
                .bus
                .copy_conversation_events(
                    source.session_id.as_str(),
                    params.session_id,
                    fork_up_to_node_seq,
                )
                .await?;
            tracing::debug!(
                session_id = params.session_id,
                source_session_id = source.session_id.as_str(),
                copied,
                "copied the inherited fork conversation"
            );
        }

        // Initial prompt (executed as-is when a session is started remotely)
        if let Some(prompt) = params.initial_prompt.filter(|prompt| !prompt.is_empty())
            && let Err(err) = self
                .start_turn(params.session_id, prompt, ClientSource::Web)
                .await
        {
            return Err(self
                .fail_context_injection(params.session_id, "initial prompt injection", err)
                .await);
        }

        Ok(EnsureSessionOutcome {
            session_id: params.session_id.to_owned(),
        })
    }

    /// Returns the first agent-side user message ID after `after_node_seq`.
    async fn next_agent_message_id_after(
        &self,
        session_id: &str,
        after_node_seq: u64,
    ) -> Result<Option<String>, NodeError> {
        let mut cursor = 0;
        loop {
            let batch = self
                .inner
                .bus
                .db()
                .session_events_after(session_id, cursor, EVENT_LOAD_BATCH)
                .await?;
            if batch.events.is_empty() {
                return Ok(None);
            }
            cursor = batch.cursor;
            for event in batch.events {
                if event.node_seq <= after_node_seq {
                    continue;
                }
                if let UnifiedEventPayload::UserMessage {
                    agent_message_id: Some(id),
                    ..
                } = event.payload
                {
                    return Ok(Some(id));
                }
            }
        }
    }

    /// Resolves the launch spec (custom / built-in agents only).
    pub(super) async fn resolve_launch_spec(
        &self,
        agent_id: &str,
        cwd: &Path,
        extra_args: &[String],
    ) -> Result<AgentLaunchSpec, NodeError> {
        self.inner
            .catalog
            .launch_spec(agent_id, cwd, extra_args)
            .await
            .map_err(|err| NodeError::Agent(err.to_string()))
    }

    /// Launches the driver, registers it in the active list, and starts the event pump.
    ///
    /// Records `StatusChanged(Error)` on launch failure. On success, returns the
    /// handle used by the CLI to decide attach mode and the native restore result.
    pub(super) async fn start_driver_session(
        &self,
        params: StartDriverParams<'_>,
    ) -> Result<StartedDriverSession, NodeError> {
        let driver =
            (self.inner.factory)(params.spec).map_err(|err| NodeError::Agent(err.to_string()))?;
        self.remember_driver(&driver);
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let started = match driver
            .start_session(
                fxg_agent::StartSessionRequest {
                    session_id: params.session_id.to_owned(),
                    title: Some(params.title.to_owned()),
                    cwd: params.cwd.to_path_buf(),
                    launch: params.spec.clone(),
                    extra_args: params.extra_args.clone(),
                    initial_mode: params.initial_mode.clone(),
                    resume: params.resume.clone(),
                    fork_from: params.fork_from.map(str::to_owned),
                    fork_before_message_id: params.fork_before_message_id.clone(),
                    initial_config: params.initial_config.clone(),
                },
                event_tx.clone(),
            )
            .await
        {
            Ok(started) => started,
            Err(err) => {
                // The agent requires authentication before a session can be created.
                // Surface the advertised methods so CLI / UI can guide the login flow.
                if let Some(required) = err.downcast_ref::<AgentAuthRequired>() {
                    let message = format!(
                        "agent {} requires authentication ({} method(s) advertised)",
                        params.spec.agent_id,
                        required.0.len()
                    );
                    tracing::info!(session_id = params.session_id, "{message}");
                    self.inner
                        .bus
                        .record(
                            params.session_id,
                            UnifiedEventPayload::StatusChanged {
                                status: SessionStatus::Error,
                                error_message: Some(message),
                            },
                        )
                        .await?;
                    return Err(NodeError::AuthRequired {
                        agent_id: params.spec.agent_id.clone(),
                        methods: required.0.clone(),
                    });
                }
                // ACP-native forks are the only fork implementation. Report the
                // missing capability instead of silently degrading to a replay.
                if let Some(unavailable) = err.downcast_ref::<NativeForkUnavailable>() {
                    tracing::info!(
                        session_id = params.session_id,
                        "native session fork is not available: {unavailable}"
                    );
                    return Err(NodeError::ForkUnsupported(unavailable.0.clone()));
                }
                // An explicit history capture asked for `session/load`, but the
                // agent cannot replay the session.
                if let Some(unavailable) = err.downcast_ref::<HistoryCaptureUnavailable>() {
                    tracing::info!(
                        session_id = params.session_id,
                        "session history is not available: {unavailable}"
                    );
                    return Err(NodeError::HistoryUnavailable(unavailable.0.clone()));
                }
                // In native-only auto-resume (`allow_fresh = false`), return
                // "native restore unavailable" to the caller while leaving the session stopped
                // (do not implicitly run a history replay; prompt for an explicit Resume)
                if let Some(unavailable) = err.downcast_ref::<NativeResumeUnavailable>() {
                    tracing::info!(
                        session_id = params.session_id,
                        "native resume is not available: {unavailable}"
                    );
                    return Err(NodeError::ResumeRequired {
                        session_id: params.session_id.to_owned(),
                        reason: unavailable.0.clone(),
                    });
                }
                let message = format!("failed to start agent: {err:#}");
                tracing::warn!(session_id = params.session_id, "{message}");
                self.inner
                    .bus
                    .record(
                        params.session_id,
                        UnifiedEventPayload::StatusChanged {
                            status: SessionStatus::Error,
                            error_message: Some(message.clone()),
                        },
                    )
                    .await?;
                return Err(NodeError::Agent(message));
            }
        };

        let context_restored = started.context_restored;
        let handle: Arc<dyn ActiveSessionHandle> = Arc::from(started.handle);
        // Restore the persisted approval policy so a resumed session keeps the
        // setting the clients already show (and auto-approved turns stay consistent).
        let permission_policy = self
            .inner
            .bus
            .db()
            .get_session(params.session_id)
            .await?
            .map_or_else(PermissionPolicy::default, |session| {
                session.permission_policy
            });
        {
            let mut sessions = self.inner.sessions.lock().expect("sessions poisoned");
            sessions.active.insert(
                params.session_id.to_owned(),
                ActiveSession {
                    handle: Arc::clone(&handle),
                    cwd: params.cwd.to_path_buf(),
                    agent_id: params.spec.agent_id.clone(),
                    status: SessionStatus::Idle,
                    busy: false,
                    pending_prompts: VecDeque::new(),
                    pending_permissions: HashMap::new(),
                    pending_elicitations: HashMap::new(),
                    has_custom_title: params.has_custom_title,
                    permission_policy,
                },
            );
        }

        // Event pump
        let inner = Arc::clone(&self.inner);
        let pump_session_id = params.session_id.to_owned();
        let (flushed_tx, flushed_rx) = if params
            .resume
            .as_ref()
            .is_some_and(|resume| resume.capture_history)
        {
            let (tx, rx) = tokio::sync::oneshot::channel();
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        fxg_protocol::spawn_guarded!(
            "session event pump",
            pump_events(inner, pump_session_id, event_rx, flushed_tx)
        );
        if let Some(rx) = flushed_rx
            && tokio::time::timeout(Duration::from_secs(5), rx)
                .await
                .is_err()
        {
            tracing::warn!(
                session_id = %params.session_id,
                "timed out waiting for initial imported events to flush to node.db"
            );
        }
        Ok(StartedDriverSession { context_restored })
    }
    /// Imports an existing agent session by recording its agent-side ID and
    /// resuming it natively (`session/resume` / `session/load`).
    ///
    /// The import is idempotent: when a live, non-archived fxg session already
    /// owns the agent session, its ID is returned instead of creating a second
    /// binding. `replace_session_id` refreshes an existing import: the current
    /// agent state is imported into a new session and the old session is
    /// archived (and unarchived again when the import fails).
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors the REST / RPC import fields so callers share one entry point"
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
    ) -> Result<String, NodeError> {
        if !self.begin_command(command_id) {
            return Err(NodeError::CommandDuplicate(command_id.to_string()));
        }
        if replace_session_id.is_some() && !mirror_history {
            return Err(NodeError::InvalidState(
                "refreshing an external session requires mirror_history".to_owned(),
            ));
        }
        // Serialize the check + create so two concurrent clients cannot bind the
        // same agent session twice.
        let _import_guard = self.inner.import_lock.lock().await;

        let existing = self
            .inner
            .bus
            .db()
            .find_session_by_agent_session(agent_id, agent_session_id)
            .await?;
        if let Some(existing) = &existing {
            match replace_session_id {
                None => return Ok(existing.clone()),
                Some(replace) if replace.as_str() == existing => {}
                Some(replace) => {
                    return Err(NodeError::InvalidState(format!(
                        "agent session {agent_session_id} is already bound to {existing}, not {replace}"
                    )));
                }
            }
        }

        let mut archived_old = false;
        let mut old_title = None;
        if let Some(replace_id) = replace_session_id {
            let old = self
                .inner
                .bus
                .db()
                .get_session(replace_id.as_str())
                .await?
                .ok_or_else(|| NodeError::InvalidSession(replace_id.to_string()))?;
            if old.agent_id != agent_id || old.agent_session_id.as_deref() != Some(agent_session_id)
            {
                return Err(NodeError::InvalidState(format!(
                    "session {} is not bound to agent session {agent_session_id}",
                    replace_id
                )));
            }
            old_title = Some(old.title);
            self.stop_if_active(replace_id.as_str()).await?;
            if old.archived_at.is_none() {
                self.set_archived(&CommandId::from(uuid_v7()), replace_id.as_str(), true)
                    .await?;
                archived_old = true;
            }
        }

        let resolved =
            project::resolve_project(cwd, &self.inner.node_id, self.inner.bus.db()).await?;
        let spec = self
            .resolve_launch_spec(agent_id, &resolved.local_path, &[])
            .await?;
        let session_id = uuid_v7();
        let (git_branch, is_worktree) =
            git_metadata_or_warn(&resolved.local_path, &session_id).await;
        let title = title
            .filter(|title| !title.trim().is_empty())
            .map(str::to_owned)
            .or(old_title)
            .unwrap_or_else(|| format!("{} (imported)", spec.display_name));
        let created = self
            .inner
            .bus
            .create_session(
                &session_id,
                UnifiedEventPayload::SessionCreated {
                    node_id: self.inner.node_id.clone().into(),
                    project_id: resolved.project_id.clone().into(),
                    project_name: resolved.name.clone(),
                    local_path: resolved.local_path.to_string_lossy().into_owned(),
                    git_branch,
                    is_worktree,
                    agent_id: spec.agent_id.clone(),
                    parent_session_id: None,
                    title: title.clone(),
                },
            )
            .await;
        if let Err(err) = created {
            if archived_old {
                self.unarchive_after_failed_import(replace_session_id).await;
            }
            self.inner.invalidate_external();
            return Err(err);
        }

        if let Err(err) = self
            .start_driver_session(StartDriverParams {
                session_id: &session_id,
                title: &title,
                cwd: &resolved.local_path,
                spec: &spec,
                extra_args: Vec::new(),
                initial_mode: None,
                has_custom_title: true,
                resume: Some(ResumeRequest {
                    agent_session_id: Some(agent_session_id.to_owned()),
                    allow_fresh: false,
                    capture_history: mirror_history,
                }),
                fork_from: None,
                fork_before_message_id: None,
                initial_config: Vec::new(),
            })
            .await
        {
            // A failed import must not leave an empty session behind (the UI
            // imports lazily, so a ghost row would look like a successful import).
            tracing::warn!(
                session_id = %session_id,
                "session import failed; rolling back the created session: {err}"
            );
            if let Err(cleanup) = self
                .inner
                .bus
                .record(&session_id, UnifiedEventPayload::SessionDeleted {})
                .await
            {
                tracing::warn!(
                    session_id = %session_id,
                    "failed to roll back the imported session: {cleanup:#}"
                );
            }
            if archived_old {
                self.unarchive_after_failed_import(replace_session_id).await;
            }
            self.inner.invalidate_external();
            return Err(err);
        }

        // `SessionAgentBound` is applied by the event pump. Wait briefly so an
        // immediate discovery or retry sees the new owner instead of starting a
        // duplicate import.
        let binding_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < binding_deadline {
            match self
                .inner
                .bus
                .db()
                .find_session_by_agent_session(agent_id, agent_session_id)
                .await
            {
                Ok(Some(found)) if found == session_id => break,
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        session_id = %session_id,
                        "failed to verify the imported agent binding: {err}"
                    );
                    break;
                }
            }
            tokio::time::sleep(RESUME_WAIT_INTERVAL).await;
        }
        self.inner.invalidate_external();
        Ok(session_id)
    }

    /// Restores the archived session when replacing it with a new import fails.
    async fn unarchive_after_failed_import(
        &self,
        replace_session_id: Option<&fxg_protocol::SessionId>,
    ) {
        let Some(replace_id) = replace_session_id else {
            return;
        };
        if let Err(err) = self
            .set_archived(&CommandId::from(uuid_v7()), replace_id.as_str(), false)
            .await
        {
            tracing::warn!(
                session_id = %replace_id,
                "failed to unarchive the old session after a failed refresh: {err}"
            );
        }
    }

    /// Branches the session with the ACP-native `session/fork` + `session/load`
    /// pair (`fxg session fork`).
    ///
    /// - The source session must use the same agent and have an
    ///   `agent_session_id`; otherwise [`NodeError::ForkUnsupported`] is returned.
    /// - The new session records `parent_session_id` for lineage and mirrors the
    ///   parent's conversation events into its own log.
    pub async fn fork(
        &self,
        command_id: &CommandId,
        session_id: &str,
        new_cwd: Option<&Path>,
    ) -> Result<EnsureSessionOutcome, NodeError> {
        if !self.begin_command(command_id) {
            return Err(NodeError::CommandDuplicate(command_id.to_string()));
        }

        let source = self
            .inner
            .bus
            .db()
            .get_session(session_id)
            .await?
            .ok_or_else(|| NodeError::InvalidSession(session_id.to_owned()))?;

        let new_session_id = uuid_v7();
        let cwd = new_cwd
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(&source.local_path));
        self.start_session_inner(StartSessionParams {
            command_id,
            session_id: &new_session_id,
            local_path: &cwd,
            agent_id: &source.agent_id,
            initial_prompt: None,
            initial_config: &[],
            mode: None,
            extra_args: None,
            fork_from_session_id: Some(source.session_id.as_str()),
            fork_up_to_node_seq: None,
        })
        .await
    }

    /// Resumes a stopped session (`fxg session resume`).
    ///
    /// - Starts the agent under the same `session_id`, preferring native restore
    ///   (`session/resume` → `session/load` → bind an existing agent session).
    ///   If restore fails, continues by injecting a history replay.
    /// - Resumability is based on `sessions.active` (the actual running state).
    ///   On forced termination no transition to `stopped` is written, so resuming
    ///   is allowed even when the DB `status` is still `idle` / `running`.
    /// - Ephemeral VM (`provisioning`) sessions cannot be resumed in v1
    ///   (design: `docs/04-agent-drivers-and-windows.md` §4.1).
    pub async fn resume(&self, params: ResumeParams<'_>) -> Result<ResumeOutcome, NodeError> {
        if !self.begin_command(params.command_id) {
            return Err(NodeError::CommandDuplicate(params.command_id.to_string()));
        }

        // Exclude double resumes (reject both active and currently starting sessions)
        {
            let mut sessions = self.inner.sessions.lock().expect("sessions poisoned");
            if sessions.active.contains_key(params.session_id)
                || !sessions.resuming.insert(params.session_id.to_owned())
            {
                return Err(NodeError::InvalidState(format!(
                    "session is already active or resuming: {}",
                    params.session_id
                )));
            }
        }
        let result = self.resume_session_state(params).await;
        self.inner
            .sessions
            .lock()
            .expect("sessions poisoned")
            .resuming
            .remove(params.session_id);
        result
    }

    /// The body of [`Self::resume`] (the caller releases the exclusive guard).
    pub(super) async fn resume_session_state(
        &self,
        params: ResumeParams<'_>,
    ) -> Result<ResumeOutcome, NodeError> {
        let (started, events) = self
            .resume_stopped_session(
                params.session_id,
                ResumeMode::AllowReplay {
                    force_replay: params.force_replay,
                },
            )
            .await?;

        // If native restore failed, continue the context via history replay
        if !started.context_restored {
            let up_to_seq = events.last().map(|event| event.node_seq).unwrap_or(0);
            if let Some(context) = build_history_replay_context(&events, up_to_seq)
                && let Err(err) = self
                    .start_turn(
                        params.session_id,
                        &PromptInput::text(context),
                        ClientSource::Resume,
                    )
                    .await
            {
                return Err(self
                    .fail_context_injection(params.session_id, "resume context injection", err)
                    .await);
            }
        }

        Ok(ResumeOutcome {
            session_id: params.session_id.to_owned(),
            context_restored: started.context_restored,
        })
    }

    /// Validates a stopped session, launches the driver, and records up to
    /// `StatusChanged(Idle)` (shared by explicit resume / auto-resume on send).
    ///
    /// - Ephemeral VM (`provisioning`) sessions and missing
    ///   working directories are rejected with [`NodeError::InvalidState`].
    /// - When native restore is impossible in [`ResumeMode::NativeOnly`], the driver
    ///   returns [`NativeResumeUnavailable`], which reaches the caller as
    ///   [`NodeError::ResumeRequired`] (the session remains stopped).
    ///
    /// Returns the started session and the loaded events (for replay decisions).
    pub(super) async fn resume_stopped_session(
        &self,
        session_id: &str,
        mode: ResumeMode,
    ) -> Result<(StartedDriverSession, Vec<SessionEventEnvelope>), NodeError> {
        let session = self
            .inner
            .bus
            .db()
            .get_session(session_id)
            .await?
            .ok_or_else(|| NodeError::InvalidSession(session_id.to_owned()))?;

        // Resuming an ephemeral VM (provisioner) session is v2 (not yet supported)
        if session.status == SessionStatus::Provisioning {
            return Err(NodeError::InvalidState(format!(
                "resuming ephemeral sessions is not supported yet: {session_id}"
            )));
        }

        // Cannot resume if the working directory is gone (e.g. worktree removed)
        let cwd = PathBuf::from(&session.local_path);
        if !cwd.is_dir() {
            return Err(NodeError::InvalidState(format!(
                "session workspace does not exist: {}",
                session.local_path
            )));
        }

        let events = self.load_session_events(session_id).await?;
        let spec = self
            .resolve_launch_spec(&session.agent_id, &cwd, &[])
            .await?;

        // Re-apply the persisted baseline so model / mode changes made while
        // the session was stopped survive the resume (and the history-replay
        // fallback, which creates a fresh agent session).
        let resume_config = self
            .inner
            .bus
            .db()
            .session_resume_config(session_id)
            .await?
            .ok_or_else(|| NodeError::InvalidSession(session_id.to_owned()))?;
        let initial_mode = resume_config.current_mode;
        // Keep the mode selector in `initial_config` as well: agents that expose
        // modes as config options apply it on that channel even when a native
        // resume response omits the option list. `initial_mode` covers agents
        // that only report legacy session modes.
        let mut config_options: Vec<_> = resume_config.config_options;
        // Apply the model first: dependent options (effort levels, ...) are
        // validated against the selected model.
        config_options.sort_by_key(|option| !is_model_option(option));
        let initial_config: Vec<InitialConfig> = config_options
            .into_iter()
            .map(|option| InitialConfig {
                key: option.key,
                value: option.current_value,
            })
            .collect();

        // Attempt native restore (the caller injects a replay if it fails)
        let (agent_session_id, allow_fresh) = match mode {
            // With `--replay`, do not pass the agent-side ID so a fresh session is created
            ResumeMode::AllowReplay { force_replay: true } => (None, true),
            ResumeMode::AllowReplay {
                force_replay: false,
            } => (session.agent_session_id.clone(), true),
            ResumeMode::NativeOnly => (session.agent_session_id.clone(), false),
        };
        let started = self
            .start_driver_session(StartDriverParams {
                session_id,
                title: &session.title,
                cwd: &cwd,
                spec: &spec,
                extra_args: Vec::new(),
                initial_mode,
                has_custom_title: true,
                resume: Some(ResumeRequest {
                    agent_session_id,
                    allow_fresh,
                    capture_history: false,
                }),
                fork_from: None,
                fork_before_message_id: None,
                initial_config,
            })
            .await?;

        // Reflect the resume in the state projection (stopped / error → idle)
        self.inner
            .bus
            .record(
                session_id,
                UnifiedEventPayload::StatusChanged {
                    status: SessionStatus::Idle,
                    error_message: None,
                },
            )
            .await?;

        Ok((started, events))
    }

    /// Automatically resumes a stopped session via native restore (before sending a prompt).
    ///
    /// Serialized by the same `resuming` guard as explicit resume; if another
    /// resume is in progress, waits for it to finish before returning control.
    /// Returns [`NodeError::ResumeRequired`] when native restore is impossible and
    /// leaves the session stopped (does not implicitly run a history replay; prompts
    /// the client for an explicit Resume).
    pub(super) async fn auto_resume_for_prompt(&self, session_id: &str) -> Result<(), NodeError> {
        let deadline = Instant::now() + AUTO_RESUME_TIMEOUT;
        loop {
            // Confine guard acquisition and checks to a scope so the lock is not held across await
            let acquired = {
                let mut sessions = self.inner.sessions.lock().expect("sessions poisoned");
                if sessions.active.contains_key(session_id) {
                    return Ok(());
                }
                sessions.resuming.insert(session_id.to_owned())
            };
            if acquired {
                let result = self
                    .resume_stopped_session(session_id, ResumeMode::NativeOnly)
                    .await
                    .map(|(started, _events)| {
                        // Driver contract: in native-only mode (`allow_fresh = false`)
                        // launch fails (Err) when restore is impossible, so only
                        // `context_restored = true` is normal here
                        if !started.context_restored {
                            tracing::warn!(
                                session_id,
                                "native-only resume returned a fresh session"
                            );
                        }
                    });
                self.inner
                    .sessions
                    .lock()
                    .expect("sessions poisoned")
                    .resuming
                    .remove(session_id);
                return result;
            }
            if Instant::now() >= deadline {
                return Err(NodeError::InvalidState(format!(
                    "session is resuming: {session_id}"
                )));
            }
            tokio::time::sleep(RESUME_WAIT_INTERVAL).await;
        }
    }
    /// Archives/restores a session (`fxg session archive` / Web UI).
    ///
    /// Archiving is a reversible visibility flag; it does not change the running state.
    /// Returns the archive timestamp (Unix epoch ms; `None` when restoring).
    pub async fn set_archived(
        &self,
        command_id: &CommandId,
        session_id: &str,
        archived: bool,
    ) -> Result<Option<i64>, NodeError> {
        if !self.begin_command(command_id) {
            return Err(NodeError::CommandDuplicate(command_id.to_string()));
        }
        self.ensure_session_exists(session_id).await?;
        let envelope = self
            .inner
            .bus
            .record(
                session_id,
                UnifiedEventPayload::SessionArchived { archived },
            )
            .await?;
        self.inner.invalidate_external();
        Ok(archived.then_some(envelope.created_at))
    }

    /// Renames a session (updates the title shown in lists).
    ///
    /// Emits `SessionTitleChanged`, which the event store applies to
    /// `sessions.title` and syncs to the hub like any other session event.
    pub async fn rename(
        &self,
        command_id: &CommandId,
        session_id: &str,
        title: &str,
    ) -> Result<String, NodeError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(NodeError::InvalidState(
                "session title must not be empty".to_owned(),
            ));
        }
        if title.chars().count() > 200 {
            return Err(NodeError::InvalidState(
                "session title must be at most 200 characters".to_owned(),
            ));
        }
        if !self.begin_command(command_id) {
            return Err(NodeError::CommandDuplicate(command_id.to_string()));
        }
        self.ensure_session_exists(session_id).await?;
        self.inner
            .bus
            .record(
                session_id,
                UnifiedEventPayload::SessionTitleChanged {
                    title: title.to_owned(),
                },
            )
            .await?;
        Ok(title.to_owned())
    }

    /// Deletes a session (`fxg session delete` / Web UI).
    ///
    /// If active (agent process alive), waits for it to stop before appending
    /// `SessionDeleted` (tombstone). Event bodies before this event are purged in
    /// the same transaction (irreversible).
    pub async fn delete(&self, command_id: &CommandId, session_id: &str) -> Result<(), NodeError> {
        if !self.begin_command(command_id) {
            return Err(NodeError::CommandDuplicate(command_id.to_string()));
        }
        self.ensure_session_exists(session_id).await?;
        {
            let sessions = self.inner.sessions.lock().expect("sessions poisoned");
            if sessions.resuming.contains(session_id) {
                return Err(NodeError::InvalidState(format!(
                    "session is resuming: {session_id}"
                )));
            }
        }
        self.stop_if_active(session_id).await?;
        self.inner
            .bus
            .record(session_id, UnifiedEventPayload::SessionDeleted {})
            .await?;
        self.inner.invalidate_external();
        Ok(())
    }
}

/// Returns the current branch and the worktree determination.
pub(super) async fn branch_and_worktree(cwd: &Path) -> Result<(Option<String>, bool), NodeError> {
    let branch = crate::git::try_git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let git_dir = crate::git::try_git(cwd, &["rev-parse", "--git-dir"]).await?;
    let is_worktree = git_dir
        .as_deref()
        .map(|dir| dir.contains("worktrees"))
        .unwrap_or(false);
    Ok((branch, is_worktree))
}

/// Resolves git metadata for `SessionCreated`, degrading to "unknown" with a
/// warning instead of silently losing the branch / worktree flags.
pub(super) async fn git_metadata_or_warn(cwd: &Path, session_id: &str) -> (Option<String>, bool) {
    match branch_and_worktree(cwd).await {
        Ok(metadata) => metadata,
        Err(err) => {
            tracing::warn!(
                session_id,
                cwd = %cwd.display(),
                "failed to resolve git metadata: {err:#}"
            );
            (None, false)
        }
    }
}
