//! SQLite connection management and migration application.

use std::path::Path;
use std::time::Duration;

use fxg_protocol::ProjectId;
use fxg_protocol::client_api::{CreateDraftRequest, Draft, DraftListQuery, UpdateDraftRequest};
use fxg_protocol::common::{
    AuditLogEntry, ElicitationRequestEntry, NodeSummary, PermissionRequestEntry, ProjectOverview,
    ProjectSummary, SearchHit, SessionSummary,
};
use fxg_protocol::events::{SessionEventBatch, SessionEventEnvelope, UnifiedEventPayload};
use fxg_protocol::node_hub::SessionSyncState;
use fxg_protocol::paths::Role;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

use crate::error::DbError;
use crate::{audit, drafts, events, outbox, queries, registration, settings};

/// SQLite DB handle (connection pool + execution role).
///
/// `Db` is cheap to clone (the pool is an `Arc` handle), so it is shared by the
/// daemon state and the API layer.
#[derive(Clone)]
pub struct Db {
    pool: SqlitePool,
    role: Role,
}

impl Db {
    /// Opens a file-backed DB. Creates the parent directory and applies migrations.
    ///
    /// WAL mode / `foreign_keys = ON` / `busy_timeout` are applied to every connection
    /// (`PRAGMA` inside migrations has no effect within a transaction).
    pub async fn open(path: &Path, role: Role) -> Result<Self, DbError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await?;
        Self::from_pool(pool, role).await
    }

    /// Opens an in-memory DB (for tests).
    ///
    /// Because in-memory DBs are independent per connection, the pool is pinned to a single
    /// connection.
    pub async fn open_in_memory(role: Role) -> Result<Self, DbError> {
        let options = SqliteConnectOptions::new()
            .in_memory(true)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        Self::from_pool(pool, role).await
    }

    async fn from_pool(pool: SqlitePool, role: Role) -> Result<Self, DbError> {
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool, role })
    }

    /// Returns a reference to the connection pool (when using the shared query layer directly).
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Returns the execution role.
    pub fn role(&self) -> Role {
        self.role
    }

    /// Closes the connection pool.
    pub async fn close(self) {
        self.pool.close().await;
    }

    // ------------------------------------------------------------------
    // Event application engine (crate::events)
    // ------------------------------------------------------------------

    /// Appends events idempotently and updates projections in the same transaction.
    pub async fn append_events(
        &self,
        events: &[SessionEventEnvelope],
    ) -> Result<Vec<events::ApplyOutcome>, DbError> {
        events::append_events(&self.pool, events).await
    }

    /// Appends a single event idempotently and updates projections.
    pub async fn append_event(
        &self,
        event: &SessionEventEnvelope,
    ) -> Result<events::ApplyOutcome, DbError> {
        events::append_events(&self.pool, std::slice::from_ref(event))
            .await
            .map(|mut outcomes| outcomes.remove(0))
    }

    /// Allocates the session's next `node_seq` and appends the event (executing node only).
    pub async fn append_next_event(
        &self,
        session_id: &str,
        payload: UnifiedEventPayload,
    ) -> Result<events::AppendedEvent, DbError> {
        events::append_next_event(&self.pool, session_id, payload).await
    }

    /// Rebuilds the `sessions` / `permission_requests` projections from the full event log.
    pub async fn rebuild_projections(&self) -> Result<(), DbError> {
        events::rebuild_projections(&self.pool).await
    }

    /// Regenerates `searchable_text` / `event_type` from the payloads.
    pub async fn regenerate_searchable_text(&self) -> Result<u64, DbError> {
        events::regenerate_searchable_text(&self.pool).await
    }

    /// Rebuilds the FTS5 external content index from the content table.
    pub async fn rebuild_fts_index(&self) -> Result<(), DbError> {
        events::rebuild_fts_index(&self.pool).await
    }

    // ------------------------------------------------------------------
    // Watermark-based outbox (crate::outbox)
    // ------------------------------------------------------------------

    /// Extracts one page of unsent events grouped by session.
    ///
    /// Repeat with [`OutboxPage::next`] until it is `None`.
    pub async fn extract_outbox_page(
        &self,
        after: Option<&outbox::OutboxCursor>,
        limit: u32,
    ) -> Result<outbox::OutboxPage, DbError> {
        outbox::extract_outbox_page(&self.pool, after, limit).await
    }

    /// For `ResyncRequest`: extracts the given session from `from_node_seq` onward regardless
    /// of the watermark (at most `limit` events).
    pub async fn extract_outbox_after(
        &self,
        session_id: &str,
        from_node_seq: u64,
        limit: u32,
    ) -> Result<Vec<SessionEventEnvelope>, DbError> {
        outbox::extract_outbox_after(&self.pool, session_id, from_node_seq, limit).await
    }

    /// Watermark update upon receiving `EventBatchAck` (`synced_up_to_node_seq`).
    pub async fn ack_watermark(
        &self,
        session_id: &str,
        acked_up_to_node_seq: u64,
    ) -> Result<(), DbError> {
        outbox::ack_watermark(&self.pool, session_id, acked_up_to_node_seq).await
    }

    /// Number of unsynced outbox events (for the sync badge in the UI).
    pub async fn unsynced_event_count(&self) -> Result<u64, DbError> {
        outbox::unsynced_event_count(&self.pool).await
    }

    /// Time of the last ACKed event (last sync time).
    pub async fn last_synced_at(&self) -> Result<Option<i64>, DbError> {
        outbox::last_synced_at(&self.pool).await
    }

    // ------------------------------------------------------------------
    // Node self-registration and project binding (crate::registration)
    // ------------------------------------------------------------------

    /// Upserts node information (`token_hash` is preserved).
    pub async fn upsert_node(&self, record: &registration::NodeRecord) -> Result<(), DbError> {
        registration::upsert_node(&self.pool, record).await
    }

    /// Reconciles persisted state after a hub restart (see
    /// [`registration::reconcile_hub_startup`]).
    pub async fn reconcile_hub_startup(
        &self,
    ) -> Result<registration::HubStartupReconciliation, DbError> {
        registration::reconcile_hub_startup(&self.pool).await
    }

    /// Removes a provisional session and its ephemeral node after a spawn failure.
    pub async fn discard_provisional_session(
        &self,
        session_id: &str,
        node_id: &str,
    ) -> Result<bool, DbError> {
        registration::discard_provisional_session(&self.pool, session_id, node_id).await
    }

    /// Records a hub-owned deletion tombstone and purges conversation data.
    pub async fn hub_delete_session(&self, session_id: &str) -> Result<bool, DbError> {
        registration::hub_delete_session(&self.pool, session_id).await
    }

    /// Removes bindings reported by a terminated ephemeral node.
    pub async fn prune_ephemeral_node_bindings(&self, node_id: &str) -> Result<u64, DbError> {
        registration::prune_ephemeral_node_bindings(&self.pool, node_id).await
    }

    /// Prunes stale terminated ephemeral nodes, bindings, and old deletion tombstones.
    pub async fn prune_stale_ephemeral_state(
        &self,
        now: i64,
    ) -> Result<registration::EphemeralCleanup, DbError> {
        registration::prune_stale_ephemeral_state(&self.pool, now).await
    }

    /// Updates the node's online state.
    pub async fn set_node_online(&self, node_id: &str, is_online: bool) -> Result<(), DbError> {
        registration::set_node_online(&self.pool, node_id, is_online).await
    }

    /// Updates the node's lifecycle state (ephemeral VM provisioning / terminated, etc.).
    pub async fn set_node_lifecycle(
        &self,
        node_id: &str,
        status: fxg_protocol::common::NodeLifecycleStatus,
    ) -> Result<(), DbError> {
        registration::set_node_lifecycle(&self.pool, node_id, status).await
    }

    /// Updates the session state while an ephemeral VM is being provisioned (hub only).
    pub async fn set_provisional_session_status(
        &self,
        session_id: &str,
        status: fxg_protocol::common::SessionStatus,
    ) -> Result<(), DbError> {
        registration::set_provisional_session_status(&self.pool, session_id, status).await
    }

    /// Sets or revokes the hash of a node pairing token.
    pub async fn set_node_token_hash(
        &self,
        node_id: &str,
        token_hash: Option<&str>,
    ) -> Result<(), DbError> {
        registration::set_node_token_hash(&self.pool, node_id, token_hash).await
    }

    /// Returns the list of node pairing token hashes `(node_id, token_hash)`.
    pub async fn list_node_tokens(&self) -> Result<Vec<(String, String)>, DbError> {
        registration::list_node_tokens(&self.pool).await
    }

    /// Upserts a logical project.
    pub async fn upsert_project(
        &self,
        record: &registration::ProjectRecord,
    ) -> Result<(), DbError> {
        registration::upsert_project(&self.pool, record).await
    }

    /// Upserts a project × node local path binding.
    pub async fn upsert_project_binding(
        &self,
        record: &registration::ProjectBindingRecord,
    ) -> Result<(), DbError> {
        registration::upsert_project_binding(&self.pool, record).await
    }

    /// Deletes a project × node local path binding (returns the number of deleted rows).
    pub async fn delete_project_binding(
        &self,
        node_id: &str,
        local_path: &str,
    ) -> Result<u64, DbError> {
        registration::delete_project_binding(&self.pool, node_id, local_path).await
    }

    /// Deletes bindings of other projects that share the same `(node_id, local_path)`.
    pub async fn delete_other_project_bindings(
        &self,
        node_id: &str,
        local_path: &str,
        keep_project_id: &str,
    ) -> Result<u64, DbError> {
        registration::delete_other_project_bindings(
            &self.pool,
            node_id,
            local_path,
            keep_project_id,
        )
        .await
    }

    /// Deletes orphan projects that have neither bindings nor sessions.
    pub async fn delete_orphan_projects(&self) -> Result<u64, DbError> {
        registration::delete_orphan_projects(&self.pool).await
    }

    /// Inserts a provisional session row while an ephemeral VM is provisioning (hub only,
    /// idempotent).
    pub async fn upsert_provisional_session(
        &self,
        record: &registration::ProvisionalSessionRecord,
    ) -> Result<(), DbError> {
        registration::upsert_provisional_session(&self.pool, record).await
    }

    // ------------------------------------------------------------------
    // Shared client-facing queries (crate::queries)
    // ------------------------------------------------------------------

    /// Archive / pin state of one session (`(archived_at, pinned_at)`).
    pub async fn session_organization(
        &self,
        session_id: &fxg_protocol::SessionId,
    ) -> Result<(Option<i64>, Option<i64>), DbError> {
        crate::organization::get_organization(&self.pool, session_id).await
    }

    /// Applies an archive / pin change atomically.
    pub async fn update_session_organization(
        &self,
        session_id: &fxg_protocol::SessionId,
        request: &fxg_protocol::client_api::UpdateSessionOrganizationRequest,
    ) -> Result<fxg_protocol::client_api::SessionOrganizationResponse, DbError> {
        crate::organization::update_organization(&self.pool, session_id, request).await
    }

    /// Clears the archive flag when a prompt arrived after the archive time.
    pub async fn unarchive_if_message_is_newer(
        &self,
        session_id: &fxg_protocol::SessionId,
        message_created_at: i64,
    ) -> Result<Option<(Option<i64>, Option<i64>)>, DbError> {
        crate::organization::unarchive_if_message_is_newer(
            &self.pool,
            session_id,
            message_created_at,
        )
        .await
    }

    /// Session list (descending by update time).
    pub async fn list_sessions(
        &self,
        filter: &queries::SessionFilter,
    ) -> Result<Vec<SessionSummary>, DbError> {
        queries::list_sessions(&self.pool, filter).await
    }

    /// One keyset-paginated page of the session list.
    pub async fn list_session_page(
        &self,
        filter: &queries::SessionFilter,
    ) -> Result<queries::SessionPage, DbError> {
        queries::list_session_page(&self.pool, filter).await
    }

    /// Number of sessions matching the filter (no summary columns).
    pub async fn count_sessions(&self, filter: &queries::SessionFilter) -> Result<u64, DbError> {
        queries::count_sessions(&self.pool, filter).await
    }

    /// IDs of the sessions matching the filter.
    pub async fn list_session_ids(
        &self,
        filter: &queries::SessionFilter,
    ) -> Result<Vec<fxg_protocol::SessionId>, DbError> {
        queries::list_session_ids(&self.pool, filter).await
    }

    /// `(session_id, project_id, last_node_seq)` of the sessions matching the filter.
    pub async fn list_session_sync_states(
        &self,
        filter: &queries::SessionFilter,
    ) -> Result<Vec<SessionSyncState>, DbError> {
        queries::list_session_sync_states(&self.pool, filter).await
    }

    /// One page of session sync states for the paged `NodeHello` handshake.
    pub async fn list_session_sync_states_after(
        &self,
        after_session_id: Option<&str>,
        limit: u32,
    ) -> Result<(Vec<SessionSyncState>, Option<fxg_protocol::SessionId>), DbError> {
        queries::list_session_sync_states_after(&self.pool, after_session_id, limit).await
    }

    /// `local_path` values of the sessions matching the filter.
    pub async fn list_session_local_paths(
        &self,
        filter: &queries::SessionFilter,
    ) -> Result<Vec<String>, DbError> {
        queries::list_session_local_paths(&self.pool, filter).await
    }

    /// Live, non-archived sessions bound to an agent-side session.
    pub async fn list_agent_session_bindings(
        &self,
    ) -> Result<Vec<queries::AgentSessionBinding>, DbError> {
        queries::list_agent_session_bindings(&self.pool).await
    }

    /// Retrieves a single session.
    pub async fn get_session(&self, session_id: &str) -> Result<Option<SessionSummary>, DbError> {
        queries::get_session(&self.pool, session_id).await
    }

    /// Configuration baseline re-applied when a session resumes.
    pub async fn session_resume_config(
        &self,
        session_id: &str,
    ) -> Result<Option<queries::SessionResumeConfig>, DbError> {
        queries::session_resume_config(&self.pool, session_id).await
    }

    /// Returns the node that owns a session (including deleted / tombstoned rows).
    pub async fn session_owner(
        &self,
        session_id: &str,
    ) -> Result<Option<fxg_protocol::NodeId>, DbError> {
        queries::session_owner(&self.pool, session_id).await
    }

    /// Finds the live session that already owns an agent-side session.
    pub async fn find_session_by_agent_session(
        &self,
        agent_id: &str,
        agent_session_id: &str,
    ) -> Result<Option<String>, DbError> {
        queries::find_session_by_agent_session(&self.pool, agent_id, agent_session_id).await
    }

    /// Resolves the default execution directory path from the project bindings.
    pub async fn resolve_default_local_path(
        &self,
        project_id: &fxg_protocol::ProjectId,
        node_id: &fxg_protocol::NodeId,
    ) -> Result<Option<String>, DbError> {
        queries::resolve_default_local_path(&self.pool, project_id, node_id).await
    }

    /// Retrieves the event history after `after_cursor` (batch for incremental resume).
    pub async fn session_events_after(
        &self,
        session_id: &str,
        after_cursor: u64,
        limit: u32,
    ) -> Result<SessionEventBatch, DbError> {
        queries::session_events_after(&self.pool, session_id, after_cursor, limit).await
    }

    /// Copies the conversation of a forked source session into the new session
    /// (ACP-native fork history mirroring).
    pub async fn copy_fork_conversation(
        &self,
        source_session_id: &str,
        target_session_id: &str,
        up_to_node_seq: u64,
    ) -> Result<Vec<events::AppendedEvent>, DbError> {
        events::copy_fork_conversation(
            &self.pool,
            source_session_id,
            target_session_id,
            up_to_node_seq,
        )
        .await
    }

    /// Retrieves the most recent events before `before_cursor` (oldest first).
    ///
    /// `None` means the end of the log (used for the `fxg session show` tail).
    pub async fn session_events_before(
        &self,
        session_id: &str,
        before_cursor: Option<u64>,
        limit: u32,
    ) -> Result<SessionEventBatch, DbError> {
        queries::session_events_before(&self.pool, session_id, before_cursor, limit).await
    }

    /// Returns the total persisted event count and the last `recent` events.
    pub async fn session_event_tail(
        &self,
        session_id: &str,
        recent: u32,
    ) -> Result<(u64, Vec<fxg_protocol::events::SessionEventEnvelope>), DbError> {
        let count = queries::session_event_count(&self.pool, session_id).await?;
        let batch = self.session_events_before(session_id, None, recent).await?;
        Ok((count, batch.events))
    }

    /// Retrieves events after `after_cursor` across all sessions
    /// (for Client WS replay).
    pub async fn events_after_cursor(
        &self,
        after_cursor: u64,
        limit: u32,
    ) -> Result<SessionEventBatch, DbError> {
        queries::events_after_cursor(&self.pool, after_cursor, limit).await
    }

    /// Latest cursor of `session_events` (0 when there are no events).
    pub async fn latest_cursor(&self) -> Result<u64, DbError> {
        queries::latest_cursor(&self.pool).await
    }

    /// Logical project list (including node / Worktree bindings).
    pub async fn list_projects(&self) -> Result<Vec<ProjectSummary>, DbError> {
        queries::list_projects(&self.pool).await
    }

    /// Project Home overview (per-workspace session counts and latest sessions).
    pub async fn project_overview(
        &self,
        project_id: ProjectId,
    ) -> Result<Option<ProjectOverview>, DbError> {
        queries::project_overview(&self.pool, &project_id).await
    }

    /// Node list (including online state and ephemeral node attributes).
    pub async fn list_nodes(&self) -> Result<Vec<NodeSummary>, DbError> {
        queries::list_nodes(&self.pool).await
    }

    /// One node summary (`None` when not registered).
    pub async fn get_node(&self, node_id: &str) -> Result<Option<NodeSummary>, DbError> {
        queries::get_node(&self.pool, node_id).await
    }

    /// Unresolved (`pending`) permission requests (global approval inbox).
    pub async fn pending_permissions(&self) -> Result<Vec<PermissionRequestEntry>, DbError> {
        queries::pending_permissions(&self.pool).await
    }

    /// Retrieves a single permission request inside a session.
    pub async fn find_permission_request(
        &self,
        session_id: &str,
        request_id: &str,
    ) -> Result<Option<PermissionRequestEntry>, DbError> {
        queries::find_permission_request(&self.pool, session_id, request_id).await
    }

    /// Unresolved (`pending`) permission requests of one session.
    pub async fn pending_permissions_for_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<PermissionRequestEntry>, DbError> {
        queries::pending_permissions_for_session(&self.pool, session_id).await
    }

    /// Unresolved (`pending`) elicitation requests (question inbox).
    pub async fn pending_elicitations(&self) -> Result<Vec<ElicitationRequestEntry>, DbError> {
        queries::pending_elicitations(&self.pool).await
    }

    /// Retrieves a single elicitation request inside a session.
    pub async fn find_elicitation_request(
        &self,
        session_id: &str,
        elicitation_id: &str,
    ) -> Result<Option<ElicitationRequestEntry>, DbError> {
        queries::find_elicitation_request(&self.pool, session_id, elicitation_id).await
    }

    /// Unresolved (`pending`) elicitation requests of one session.
    pub async fn pending_elicitations_for_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<ElicitationRequestEntry>, DbError> {
        queries::pending_elicitations_for_session(&self.pool, session_id).await
    }

    /// FTS5 full-text search (falls back to LIKE for queries shorter than 3 characters).
    ///
    /// `session_id` limits the search to one conversation; `None` searches all.
    pub async fn search(
        &self,
        query: &str,
        limit: u32,
        session_id: Option<&str>,
    ) -> Result<Vec<SearchHit>, DbError> {
        queries::search(&self.pool, query, limit, session_id).await
    }

    /// Audit log list (newest first).
    pub async fn audit_logs(&self, limit: u32) -> Result<Vec<AuditLogEntry>, DbError> {
        queries::audit_logs(&self.pool, limit).await
    }

    /// Records an audit log entry.
    pub async fn append_audit_log(&self, record: &audit::AuditLogRecord) -> Result<i64, DbError> {
        audit::append_audit_log(&self.pool, record).await
    }

    /// Records an audit log entry and only warns when the insert fails.
    ///
    /// Audit logging must never fail the operation that produced it.
    pub async fn record_audit(&self, record: &audit::AuditLogRecord) {
        if let Err(err) = self.append_audit_log(record).await {
            tracing::warn!(
                action = %record.action,
                "failed to record audit log: {err}"
            );
        }
    }

    // ------------------------------------------------------------------
    // Health
    // ------------------------------------------------------------------

    /// Verifies that the database answers a trivial query.
    pub async fn health_check(&self) -> Result<(), DbError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Runs SQLite's lightweight integrity check (`PRAGMA quick_check`).
    pub async fn quick_check(&self) -> Result<String, DbError> {
        let result: String = sqlx::query_scalar("PRAGMA quick_check")
            .fetch_one(&self.pool)
            .await?;
        Ok(result)
    }

    // ------------------------------------------------------------------
    // Web Push subscriptions (hub)
    // ------------------------------------------------------------------

    /// Registers or updates a Web Push subscription (same `endpoint` overwrites the keys).
    pub async fn upsert_push_subscription(
        &self,
        record: &crate::push::PushSubscriptionRecord,
    ) -> Result<(), DbError> {
        crate::push::upsert_push_subscription(&self.pool, record).await
    }

    /// Retrieves all Web Push subscriptions.
    pub async fn list_push_subscriptions(
        &self,
    ) -> Result<Vec<crate::push::PushSubscriptionRecord>, DbError> {
        crate::push::list_push_subscriptions(&self.pool).await
    }

    /// Deletes a Web Push subscription (cleanup of expired subscriptions).
    pub async fn delete_push_subscription(&self, endpoint: &str) -> Result<(), DbError> {
        crate::push::delete_push_subscription(&self.pool, endpoint).await
    }

    // ------------------------------------------------------------------
    // Settings, project links, profiles and secret metadata (crate::settings)
    // ------------------------------------------------------------------

    /// Ensures the single `node_settings` row exists and returns it.
    pub async fn ensure_node_settings(
        &self,
        default_name: &str,
    ) -> Result<fxg_protocol::settings::NodeSettings, DbError> {
        settings::ensure_node_settings(&self.pool, default_name).await
    }

    /// Returns the `node_settings` row when it exists.
    pub async fn node_settings(
        &self,
    ) -> Result<Option<fxg_protocol::settings::NodeSettings>, DbError> {
        settings::get_node_settings(&self.pool).await
    }

    /// Updates node settings under an optimistic lock.
    pub async fn update_node_settings(
        &self,
        request: &fxg_protocol::settings::UpdateNodeSettingsRequest,
    ) -> Result<fxg_protocol::settings::NodeSettings, DbError> {
        settings::update_node_settings(&self.pool, request).await
    }

    /// Ensures the single `node_pairing` row exists and returns it.
    pub async fn ensure_node_pairing(&self) -> Result<settings::NodePairing, DbError> {
        settings::ensure_node_pairing(&self.pool).await
    }

    /// Returns the `node_pairing` row when it exists.
    pub async fn node_pairing(&self) -> Result<Option<settings::NodePairing>, DbError> {
        settings::get_node_pairing(&self.pool).await
    }

    /// Sets (or clears) the paired hub address under an optimistic lock.
    pub async fn set_node_pairing_hub_url(
        &self,
        hub_url: Option<&str>,
        expected_revision: u64,
    ) -> Result<settings::NodePairing, DbError> {
        settings::set_node_pairing_hub_url(&self.pool, hub_url, expected_revision).await
    }

    /// Ensures the single `agent_settings` row exists and returns it.
    pub async fn ensure_agent_settings(
        &self,
    ) -> Result<fxg_protocol::settings::AgentSettings, DbError> {
        settings::ensure_agent_settings(&self.pool).await
    }

    /// Returns the `agent_settings` row when it exists.
    pub async fn agent_settings(
        &self,
    ) -> Result<Option<fxg_protocol::settings::AgentSettings>, DbError> {
        settings::get_agent_settings(&self.pool).await
    }

    /// Updates agent settings and aliases under an optimistic lock.
    pub async fn update_agent_settings(
        &self,
        request: &fxg_protocol::settings::UpdateAgentSettingsRequest,
    ) -> Result<fxg_protocol::settings::AgentSettings, DbError> {
        settings::update_agent_settings(&self.pool, request).await
    }

    /// Lists every custom agent definition.
    pub async fn custom_agents(
        &self,
    ) -> Result<
        std::collections::BTreeMap<String, fxg_protocol::settings::CustomAgentConfig>,
        DbError,
    > {
        settings::list_custom_agents(&self.pool).await
    }

    /// Inserts or replaces a custom agent definition.
    pub async fn upsert_custom_agent(
        &self,
        agent_id: &str,
        config: &fxg_protocol::settings::CustomAgentConfig,
    ) -> Result<(), DbError> {
        settings::upsert_custom_agent(&self.pool, agent_id, config).await
    }

    /// Deletes a custom agent definition.
    pub async fn delete_custom_agent(&self, agent_id: &str) -> Result<u64, DbError> {
        settings::delete_custom_agent(&self.pool, agent_id).await
    }

    /// Returns the explicit project key linked to a local path.
    pub async fn project_key_for_path(&self, local_path: &str) -> Result<Option<String>, DbError> {
        settings::find_project_key(&self.pool, local_path).await
    }

    /// Lists every explicit path link.
    pub async fn project_path_links(&self) -> Result<Vec<(String, String)>, DbError> {
        settings::list_project_path_links(&self.pool).await
    }

    /// Inserts or replaces the explicit link of a local path.
    pub async fn upsert_project_path_link(
        &self,
        local_path: &str,
        project_key: &str,
    ) -> Result<(), DbError> {
        settings::upsert_project_path_link(&self.pool, local_path, project_key).await
    }

    /// Deletes the explicit link of a local path.
    pub async fn delete_project_path_link(&self, local_path: &str) -> Result<u64, DbError> {
        settings::delete_project_path_link(&self.pool, local_path).await
    }

    /// Ensures the single `hub_settings` row exists and returns it.
    pub async fn ensure_hub_settings(
        &self,
    ) -> Result<fxg_protocol::settings::HubSettings, DbError> {
        settings::ensure_hub_settings(&self.pool).await
    }

    /// Returns the `hub_settings` row when it exists.
    pub async fn hub_settings(
        &self,
    ) -> Result<Option<fxg_protocol::settings::HubSettings>, DbError> {
        settings::get_hub_settings(&self.pool).await
    }

    /// Updates hub settings under an optimistic lock.
    pub async fn update_hub_settings(
        &self,
        request: &fxg_protocol::settings::UpdateHubSettingsRequest,
    ) -> Result<fxg_protocol::settings::HubSettings, DbError> {
        settings::update_hub_settings(&self.pool, request).await
    }

    /// Lists every provisioner definition.
    pub async fn provisioners(
        &self,
    ) -> Result<
        std::collections::BTreeMap<String, fxg_protocol::settings::ProvisionerDefinition>,
        DbError,
    > {
        settings::list_provisioners(&self.pool).await
    }

    /// Inserts or replaces a provisioner definition.
    pub async fn upsert_provisioner(
        &self,
        definition: &fxg_protocol::settings::ProvisionerDefinition,
    ) -> Result<(), DbError> {
        settings::upsert_provisioner(&self.pool, definition).await
    }

    /// Deletes a provisioner definition.
    pub async fn delete_provisioner(&self, name: &str) -> Result<u64, DbError> {
        settings::delete_provisioner(&self.pool, name).await
    }

    /// Lists secret metadata (values are never stored in the DB).
    pub async fn secrets(&self) -> Result<Vec<fxg_protocol::settings::SecretSummary>, DbError> {
        settings::list_secrets(&self.pool).await
    }

    /// Returns the metadata of a single secret.
    pub async fn secret(
        &self,
        id: &fxg_protocol::SecretId,
    ) -> Result<Option<fxg_protocol::settings::SecretSummary>, DbError> {
        settings::get_secret(&self.pool, id).await
    }

    /// Inserts or updates secret metadata.
    pub async fn upsert_secret_metadata(
        &self,
        id: &fxg_protocol::SecretId,
        description: Option<&str>,
    ) -> Result<(), DbError> {
        settings::upsert_secret_metadata(&self.pool, id, description).await
    }

    /// Deletes secret metadata.
    pub async fn delete_secret_metadata(
        &self,
        id: &fxg_protocol::SecretId,
    ) -> Result<u64, DbError> {
        settings::delete_secret_metadata(&self.pool, id).await
    }

    /// Returns the `state_revision` recorded for a node.
    pub async fn node_state_revision(&self, node_id: &str) -> Result<Option<u64>, DbError> {
        registration::node_state_revision(&self.pool, node_id).await
    }

    /// Increments `nodes.state_revision` and returns the new value.
    pub async fn bump_node_state_revision(&self, node_id: &str) -> Result<u64, DbError> {
        registration::bump_node_state_revision(&self.pool, node_id).await
    }

    /// Deletes the project bindings of a node that are absent from a complete report.
    pub async fn prune_node_project_bindings(
        &self,
        node_id: &str,
        keep_local_paths: &[String],
    ) -> Result<u64, DbError> {
        registration::prune_node_project_bindings(&self.pool, node_id, keep_local_paths).await
    }

    /// Reassigns the sessions of a node by local path.
    pub async fn reassign_sessions_project(
        &self,
        node_id: &str,
        assignments: &[(String, String)],
    ) -> Result<u64, DbError> {
        registration::reassign_sessions_project(&self.pool, node_id, assignments).await
    }

    /// Reassigns a single session to a logical project (scoped to its owning node).
    pub async fn reassign_session_project(
        &self,
        node_id: &str,
        session_id: &str,
        project_id: &str,
    ) -> Result<u64, DbError> {
        registration::reassign_session_project(&self.pool, node_id, session_id, project_id).await
    }

    // ------------------------------------------------------------------
    // Composer drafts
    // ------------------------------------------------------------------

    /// Lists active drafts, newest first.
    pub async fn list_drafts(&self, query: &DraftListQuery) -> Result<Vec<Draft>, DbError> {
        drafts::list_drafts(&self.pool, query).await
    }

    /// Loads one active draft.
    pub async fn get_draft(&self, draft_id: &str) -> Result<Option<Draft>, DbError> {
        drafts::get_draft(&self.pool, draft_id).await
    }

    /// Creates a draft.
    pub async fn create_draft(&self, request: &CreateDraftRequest) -> Result<Draft, DbError> {
        drafts::create_draft(&self.pool, request).await
    }

    /// Replaces a draft when `expected_revision` still matches.
    pub async fn update_draft(
        &self,
        draft_id: &str,
        request: &UpdateDraftRequest,
    ) -> Result<Option<Draft>, DbError> {
        drafts::update_draft(&self.pool, draft_id, request).await
    }

    /// Soft-deletes a draft (idempotent).
    pub async fn delete_draft(&self, draft_id: &str) -> Result<Option<u64>, DbError> {
        drafts::delete_draft(&self.pool, draft_id).await
    }

    /// Physically removes draft tombstones older than the retention window.
    pub async fn prune_draft_tombstones(&self, now: i64) -> Result<u64, DbError> {
        drafts::prune_tombstones(&self.pool, now).await
    }

    /// Blob SHA-256 values referenced by any draft row (including tombstones).
    pub async fn referenced_draft_blobs(
        &self,
    ) -> Result<std::collections::BTreeSet<String>, DbError> {
        drafts::referenced_blobs(&self.pool).await
    }
}
