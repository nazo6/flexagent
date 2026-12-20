//! Shared client-facing query layer.
//!
//! Lets both `node.db` (local direct UI / CLI) and `hub.db` (hub UI) return
//! **the same response types** ([`SessionSummary`] / [`PermissionRequestEntry`], etc.)
//! (design: `docs/02-database-schema.md` §3).
//!
//! # Policy: SQL push-down for list filters
//!
//! List filters are applied in SQL. [`list_session_page`] builds its `WHERE` clause with
//! [`sqlx::QueryBuilder`] because the filter is optional and combinatorial; the row shape is
//! still a typed `SessionRow` (`FromRow`), and the column list is one constant shared by
//! every session-list query. Filtering in Rust would read every session row on each request
//! (O(total sessions) per page) and defeat the keyset indexes.
//!
//! The type-safe macros (`query!` / `query_as!` / `query_scalar!`) remain the default for
//! static SQL. The documented exceptions are:
//!
//! - the session-list filter (`QueryBuilder`, as above),
//! - FTS5 `MATCH` and the LIKE fallback for search terms shorter than 3 characters (special
//!   syntax that cannot go through placeholders, covered by unit tests).
//!
//! # Type overrides
//!
//! SQLite does not add an implicit NOT NULL to `TEXT PRIMARY KEY` columns, so primary key
//! columns are marked non-NULL with `AS "col!"`, and `INTEGER` boolean columns are marked as
//! bool with `AS "col: bool"`.

#![allow(
    clippy::map_err_ignore,
    reason = "integer conversion errors (TryFromIntError) carry no additional context"
)]

use std::collections::HashMap;

use fxg_protocol::common::{
    ArchiveState, AuditAction, AuditLogEntry, ConfigOptionInfo, ElicitationMode,
    ElicitationRequestEntry, ElicitationRequestStatus, EventType, ForkScope, NodeLifecycleStatus,
    NodeSummary, PermissionPolicy, PermissionRequestEntry, PermissionRequestStatus,
    ProjectBindingSummary, ProjectOverview, ProjectSummary, ProjectWorkspaceOverview, ResolvedBy,
    SearchHit, SessionCursor, SessionStatus, SessionSummary, SessionUsage, WorkspaceSessionCounts,
};
use fxg_protocol::events::SessionEventBatch;
use fxg_protocol::node_hub::SessionSyncState;
use fxg_protocol::settings::ProjectIdentityKind;
use fxg_protocol::util::now_ms;
use fxg_protocol::{EventId, NodeId, ProjectId, SessionId};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::error::DbError;
use crate::events::{StoredPermissionDetails, envelope_from_row};

/// Filter conditions for the session list.
#[derive(Debug, Clone, Default)]
pub struct SessionFilter {
    /// Filter by logical project ID
    pub project_id: Option<ProjectId>,
    /// Filter by node ID
    pub node_id: Option<NodeId>,
    /// Filter by agent ID (all agents if `None`)
    pub agent_id: Option<String>,
    /// Filter by session status (all statuses if empty)
    pub statuses: Vec<SessionStatus>,
    /// Which archive states to include (default: active only)
    pub archive_state: ArchiveState,
    /// Free-text metadata search (`title` / project / path / branch / agent),
    /// case-insensitive substring match
    pub query: Option<String>,
    /// Maximum number of results across all projects
    pub limit: Option<u32>,
    /// Per-project cap applied with a window function (`project_id` unset only)
    pub per_project_limit: Option<u32>,
    /// Return only sessions after this keyset cursor
    pub cursor: Option<SessionCursor>,
}

/// One page of the session list.
#[derive(Debug, Clone, Default)]
pub struct SessionPage {
    /// Sessions of this page (newest update first)
    pub sessions: Vec<SessionSummary>,
    /// Whether at least one more session matches the filter after this page
    pub has_more: bool,
    /// Per-project continuation for the projects present in `sessions`.
    ///
    /// Projects that are not part of this page have no entry (their
    /// continuation is unknown). A project with `next_cursor = None` has no
    /// older sessions.
    pub project_cursors: Vec<ProjectSessionCursor>,
}

/// Continuation of one project's session list ([`SessionPage::project_cursors`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSessionCursor {
    /// Logical project ID
    pub project_id: ProjectId,
    /// Cursor of the project's next (older) page (`None` when fully loaded)
    pub next_cursor: Option<SessionCursor>,
}

/// Context character count for LIKE search and snippet generation.
const SNIPPET_CONTEXT_CHARS: usize = 40;

/// A live fxg session bound to an agent-side session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSessionBinding {
    /// Agent that owns the session
    pub agent_id: String,
    /// Agent-side session ID
    pub agent_session_id: String,
    /// fxg session ID
    pub session_id: SessionId,
    /// fxg session title
    pub title: String,
    /// fxg session status
    pub status: SessionStatus,
    /// Last update time of the fxg session (Unix epoch ms)
    pub updated_at: i64,
}

/// Finds the live fxg session that already owns an agent-side session.
///
/// Deleted (tombstone) and archived sessions are ignored so a rolled-back,
/// removed or refreshed import is offered again on the next discovery.
pub async fn find_session_by_agent_session(
    pool: &SqlitePool,
    agent_id: &str,
    agent_session_id: &str,
) -> Result<Option<String>, DbError> {
    let session_id = sqlx::query_scalar!(
        r#"
        SELECT s.session_id AS "session_id!"
          FROM sessions s
          LEFT JOIN session_organization o ON o.session_id = s.session_id
         WHERE s.agent_id = ? AND s.agent_session_id = ?
           AND s.deleted_at IS NULL AND s.hub_deleted_at IS NULL
           AND o.archived_at IS NULL
         ORDER BY s.updated_at DESC
         LIMIT 1
        "#,
        agent_id,
        agent_session_id,
    )
    .fetch_optional(pool)
    .await?;
    Ok(session_id)
}

/// Column list of `SessionRow` (kept in sync with its fields).
///
/// `archive_state` columns come from the `session_organization` join, prefixed
/// so they cannot collide with `sessions` columns.
const SESSION_ROW_COLUMNS: &str = "s.session_id, s.project_id, s.node_id, s.local_path, \
     s.git_branch, s.is_worktree, s.agent_id, s.agent_session_id, s.parent_session_id, \
     s.title, s.status, s.current_mode, s.permission_policy, s.usage_json, \
     s.last_node_seq, s.fork_scope, s.created_at, s.updated_at, \
     o.archived_at AS org_archived_at, o.pinned_at AS org_pinned_at";

/// Retrieves the session list (descending by update time).
///
/// Deleted (tombstone) sessions are always excluded. Archived sessions are excluded when
/// [`SessionFilter::archive_state`] excludes them.
///
/// Without [`SessionFilter::limit`] this reads every matching row; callers that only need
/// identifiers or counts should use the dedicated lightweight queries instead.
pub async fn list_sessions(
    pool: &SqlitePool,
    filter: &SessionFilter,
) -> Result<Vec<SessionSummary>, DbError> {
    Ok(fetch_session_page(pool, filter, false).await?.sessions)
}

/// Retrieves one keyset-paginated page of the session list.
///
/// Ordering depends on [`SessionFilter::archive_state`]:
///
/// - `active` / `all`: pinned first, then `updated_at` descending
/// - `archived`: `archived_at` descending
///
/// The filter's [`SessionFilter::cursor`] is the position of the last entry of
/// the previous page; [`SessionPage::has_more`] tells the caller whether
/// another page exists.
pub async fn list_session_page(
    pool: &SqlitePool,
    filter: &SessionFilter,
) -> Result<SessionPage, DbError> {
    fetch_session_page(pool, filter, true).await
}

/// SQL expression of the keyset sort key (matches [`SessionCursor::sort_key`]).
///
/// The pinned-first order is carried by the cursor's `pinned` flag, not by the
/// sort key: pinned rows are still ordered by `updated_at` within their group.
fn session_sort_key(filter: &SessionFilter) -> &'static str {
    if filter.archive_state == ArchiveState::Archived {
        "o.archived_at"
    } else {
        "s.updated_at"
    }
}

async fn fetch_session_page(
    pool: &SqlitePool,
    filter: &SessionFilter,
    with_project_cursors: bool,
) -> Result<SessionPage, DbError> {
    // Per-project paging uses a window function so one request returns the first
    // N sessions of *every* project (a busy project can no longer fill the
    // global limit and push the others off the first page). One extra row per
    // project (`N + 1`) tells us whether that project has an older page without
    // an additional probe query.
    let per_project_limit = filter
        .per_project_limit
        .filter(|_| filter.project_id.is_none());
    let archived_order = filter.archive_state == ArchiveState::Archived;
    let limit = filter
        .limit
        .map(|limit| usize::try_from(limit).unwrap_or(usize::MAX));

    let mut builder = QueryBuilder::<Sqlite>::new("SELECT ");
    if per_project_limit.is_some() {
        builder.push("* FROM (SELECT ");
    }
    builder.push(SESSION_ROW_COLUMNS);
    if let Some(cap) = per_project_limit {
        builder.push(", ROW_NUMBER() OVER (PARTITION BY s.project_id ORDER BY ");
        push_order_terms(&mut builder, archived_order);
        builder.push(") AS project_rank");
        builder.push(
            " FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
        );
        push_session_filters(&mut builder, filter);
        builder
            .push(") ranked WHERE ranked.project_rank <= ")
            .push_bind(i64::from(cap) + 1);
        // The inner window ordering already picked the first N (+1) per
        // project; the outer sort restores the global order for display.
        if archived_order {
            builder.push(" ORDER BY ranked.org_archived_at DESC, ranked.session_id ASC");
        } else {
            builder.push(
                " ORDER BY (ranked.org_pinned_at IS NOT NULL) DESC, ranked.updated_at DESC, ranked.session_id ASC",
            );
        }
    } else {
        builder.push(
            " FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
        );
        push_session_filters(&mut builder, filter);
        push_session_order(&mut builder, filter);
    }
    limit_push(&mut builder, filter.limit);

    let (sessions, projects_with_more, has_more) = if let Some(cap) = per_project_limit {
        let cap = usize::try_from(cap).unwrap_or(usize::MAX);
        let rows = builder
            .build_query_as::<RankedSessionRow>()
            .fetch_all(pool)
            .await?;
        let mut projects_with_more = Vec::new();
        let mut sessions = Vec::with_capacity(rows.len());
        for row in rows {
            let rank = usize::try_from(row.project_rank).unwrap_or(usize::MAX);
            if rank > cap {
                // The look-ahead row: the project has an older page.
                projects_with_more.push(row.session.project_id.clone());
                continue;
            }
            sessions.push(row.session.into_summary()?);
        }
        // The global limit still bounds the response. When it cuts rows, the
        // per-project continuation falls back to an explicit probe because the
        // cut rows may belong to projects without a look-ahead row.
        let has_more = limit.is_some_and(|limit| sessions.len() > limit);
        if let Some(limit) = limit {
            sessions.truncate(limit);
        }
        (sessions, Some(projects_with_more), has_more)
    } else {
        let mut rows = builder
            .build_query_as::<SessionRow>()
            .fetch_all(pool)
            .await?;
        let has_more = limit.is_some_and(|limit| rows.len() > limit);
        if let Some(limit) = limit {
            rows.truncate(limit);
        }
        let sessions = rows
            .into_iter()
            .map(SessionRow::into_summary)
            .collect::<Result<Vec<_>, _>>()?;
        (sessions, None, has_more)
    };

    let project_cursors = if with_project_cursors {
        project_cursors(pool, filter, &sessions, has_more, projects_with_more).await?
    } else {
        Vec::new()
    };

    Ok(SessionPage {
        sessions,
        has_more,
        project_cursors,
    })
}

/// Appends `filter.limit` with the one-row `has_more` look-ahead.
fn limit_push(builder: &mut QueryBuilder<Sqlite>, limit: Option<u32>) {
    if let Some(limit) = limit {
        builder.push(" LIMIT ").push_bind(i64::from(limit) + 1);
    }
}

/// Appends the `ORDER BY` terms of the current ordering (without `ORDER BY`).
fn push_order_terms(builder: &mut QueryBuilder<Sqlite>, archived: bool) {
    if archived {
        builder.push("o.archived_at DESC, s.session_id ASC");
    } else {
        builder.push("(o.pinned_at IS NOT NULL) DESC, s.updated_at DESC, s.session_id ASC");
    }
}

/// Cursor of one entry, matching the current ordering.
///
/// Shared with the REST handler so the cursor the API hands back and the
/// cursor the SQL keyset predicate consumes can never drift apart.
pub fn session_cursor(filter: &SessionFilter, session: &SessionSummary) -> SessionCursor {
    let pinned = session.pinned_at.is_some();
    let sort_key = if filter.archive_state == ArchiveState::Archived {
        session.archived_at.unwrap_or(session.updated_at)
    } else {
        session.updated_at
    };
    SessionCursor {
        sort_key,
        pinned,
        session_id: session.session_id.clone(),
    }
}

/// Computes the per-project continuation of one page.
///
/// A project present in `sessions` gets an entry. Its `next_cursor` is the last
/// session of that project in the page when the project has an older matching
/// session, and `None` when it is fully loaded.
///
/// `projects_with_more` is the look-ahead result of the per-project window; a
/// project listed there has an older page without a probe. When the global
/// limit cut the page (`has_more`), the cut rows may belong to projects that
/// had no look-ahead row, so those are probed explicitly.
async fn project_cursors(
    pool: &SqlitePool,
    filter: &SessionFilter,
    sessions: &[SessionSummary],
    has_more: bool,
    projects_with_more: Option<Vec<ProjectId>>,
) -> Result<Vec<ProjectSessionCursor>, DbError> {
    let mut project_ids: Vec<&ProjectId> = Vec::new();
    for session in sessions {
        if !project_ids.contains(&&session.project_id) {
            project_ids.push(&session.project_id);
        }
    }

    let mut cursors = Vec::with_capacity(project_ids.len());
    for project_id in project_ids {
        let last = sessions
            .iter()
            .rev()
            .find(|session| &session.project_id == project_id)
            .expect("project is present in the page");
        let last_cursor = session_cursor(filter, last);

        let needs_probe = projects_with_more
            .as_ref()
            .map_or(has_more, |more| has_more || more.contains(project_id));
        let has_older = if needs_probe {
            let mut probe = filter.clone();
            probe.project_id = Some(project_id.clone());
            probe.cursor = Some(last_cursor.clone());
            probe.limit = None;
            probe.per_project_limit = None;
            let mut builder = QueryBuilder::<Sqlite>::new(
                "SELECT 1 FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
            );
            push_session_filters(&mut builder, &probe);
            builder.push(" LIMIT 1");
            builder
                .build_query_scalar::<i64>()
                .fetch_optional(pool)
                .await?
                .is_some()
        } else {
            false
        };

        cursors.push(ProjectSessionCursor {
            project_id: project_id.clone(),
            next_cursor: has_older.then_some(last_cursor),
        });
    }
    Ok(cursors)
}

/// Appends the `ORDER BY` of the current ordering.
fn push_session_order(builder: &mut QueryBuilder<Sqlite>, filter: &SessionFilter) {
    builder.push(" ORDER BY ");
    push_order_terms(builder, filter.archive_state == ArchiveState::Archived);
}

/// Appends the keyset cursor predicate for the current ordering.
///
/// The ordering is `(pinned DESC, sort_key DESC, session_id ASC)` for
/// `active` / `all`, and `(archived_at DESC, session_id ASC)` for `archived`, so
/// "after the cursor" is written out explicitly instead of relying on a
/// row-value comparison with mixed directions.
fn push_session_cursor(builder: &mut QueryBuilder<Sqlite>, filter: &SessionFilter) {
    let Some(cursor) = filter.cursor.as_ref() else {
        return;
    };
    let sort_key = session_sort_key(filter);
    // `(sort_key, session_id)` strictly after the cursor in list order.
    let after_sort_key = |builder: &mut QueryBuilder<Sqlite>| {
        builder
            .push("(")
            .push(sort_key)
            .push(" < ")
            .push_bind(cursor.sort_key)
            .push(" OR (")
            .push(sort_key)
            .push(" = ")
            .push_bind(cursor.sort_key)
            .push(" AND s.session_id > ")
            .push_bind(cursor.session_id.as_str())
            .push("))");
    };

    if filter.archive_state == ArchiveState::Archived {
        builder.push(" AND ");
        after_sort_key(builder);
        return;
    }

    let pinned = i64::from(cursor.pinned);
    builder
        .push(" AND ((CASE WHEN o.pinned_at IS NOT NULL THEN 1 ELSE 0 END) < ")
        .push_bind(pinned)
        .push(" OR ((CASE WHEN o.pinned_at IS NOT NULL THEN 1 ELSE 0 END) = ")
        .push_bind(pinned)
        .push(" AND ");
    after_sort_key(builder);
    builder.push("))");
}

/// Appends the `WHERE` conditions of `filter` to a session query.
///
/// Every session-list query shares this clause so the SQL push-down stays
/// consistent (and index-friendly) across the page, count and column queries.
/// The query must join `session_organization` as `o`.
fn push_session_filters(builder: &mut QueryBuilder<Sqlite>, filter: &SessionFilter) {
    builder.push(" WHERE s.deleted_at IS NULL AND s.hub_deleted_at IS NULL");
    match filter.archive_state {
        ArchiveState::Active => builder.push(" AND o.archived_at IS NULL"),
        ArchiveState::Archived => builder.push(" AND o.archived_at IS NOT NULL"),
        ArchiveState::All => builder,
    };
    if let Some(project_id) = filter.project_id.as_ref() {
        builder
            .push(" AND s.project_id = ")
            .push_bind(project_id.as_str());
    }
    if let Some(node_id) = filter.node_id.as_ref() {
        builder
            .push(" AND s.node_id = ")
            .push_bind(node_id.as_str());
    }
    if let Some(agent_id) = filter.agent_id.as_deref() {
        builder.push(" AND s.agent_id = ").push_bind(agent_id);
    }
    if let Some(query) = filter
        .query
        .as_deref()
        .map(str::trim)
        .filter(|query| !query.is_empty())
    {
        let pattern = format!("%{}%", escape_like_pattern(query));
        builder
            .push(" AND (s.title LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '\\' OR s.project_id LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '\\' OR EXISTS (SELECT 1 FROM projects p WHERE p.project_id = s.project_id AND p.name LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '\\') OR s.local_path LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '\\' OR COALESCE(s.git_branch, '') LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '\\' OR s.agent_id LIKE ")
            .push_bind(pattern)
            .push(" ESCAPE '\\')");
    }
    if !filter.statuses.is_empty() {
        builder.push(" AND s.status IN (");
        let mut statuses = builder.separated(", ");
        for status in &filter.statuses {
            statuses.push_bind(status.as_str());
        }
        statuses.push_unseparated(")");
    }
    push_session_cursor(builder, filter);
}

/// Appends `filter.limit` as a plain `LIMIT` (no `has_more` look-ahead).
fn push_limit(builder: &mut QueryBuilder<Sqlite>, limit: Option<u32>) {
    if let Some(limit) = limit {
        builder.push(" LIMIT ").push_bind(i64::from(limit));
    }
}

/// Counts the sessions matching `filter`.
///
/// Used by callers that only need a number (e.g. the node control API's
/// session count) instead of loading every summary.
pub async fn count_sessions(pool: &SqlitePool, filter: &SessionFilter) -> Result<u64, DbError> {
    let mut builder = QueryBuilder::<Sqlite>::new(
        "SELECT COUNT(*) FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
    );
    push_session_filters(&mut builder, filter);
    let count = builder.build_query_scalar::<i64>().fetch_one(pool).await?;
    u64::try_from(count)
        .map_err(|_| DbError::InvalidPayload(format!("negative session count: {count}")))
}

/// Lists the IDs of the sessions matching `filter` (order is unspecified).
///
/// Used by startup reconciliation and the kill switch, which only need the
/// session IDs to append a `StatusChanged` event.
pub async fn list_session_ids(
    pool: &SqlitePool,
    filter: &SessionFilter,
) -> Result<Vec<SessionId>, DbError> {
    let mut builder = QueryBuilder::<Sqlite>::new(
        "SELECT s.session_id FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
    );
    push_session_filters(&mut builder, filter);
    push_limit(&mut builder, filter.limit);
    Ok(builder
        .build_query_scalar::<SessionId>()
        .fetch_all(pool)
        .await?)
}

/// Lists the `NodeHello` sync state of the sessions matching `filter`.
///
/// Selects only `(session_id, project_id, last_node_seq)` instead of loading
/// every summary column.
pub async fn list_session_sync_states(
    pool: &SqlitePool,
    filter: &SessionFilter,
) -> Result<Vec<SessionSyncState>, DbError> {
    let mut builder = QueryBuilder::<Sqlite>::new(
        "SELECT s.session_id, s.project_id, s.last_node_seq FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
    );
    push_session_filters(&mut builder, filter);
    push_limit(&mut builder, filter.limit);
    let rows = builder
        .build_query_as::<SessionSyncRow>()
        .fetch_all(pool)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SessionSyncState {
                session_id: row.session_id,
                project_id: row.project_id,
                last_node_seq: u64::try_from(row.last_node_seq)
                    .map_err(|_| DbError::NegativeNodeSeq(row.last_node_seq))?,
            })
        })
        .collect()
}

/// Retrieves one page of `NodeHello` session sync states.
///
/// Used by the node's paged session sync report. `after_session_id` is the
/// exclusive keyset cursor; returns the next cursor when more rows exist.
/// The returned states are ordered by `session_id ASC`.
pub async fn list_session_sync_states_after(
    pool: &SqlitePool,
    after_session_id: Option<&str>,
    limit: u32,
) -> Result<(Vec<SessionSyncState>, Option<SessionId>), DbError> {
    let limit = i64::from(limit.clamp(1, 1000));
    let rows = sqlx::query!(
        r#"
        SELECT session_id AS "session_id!: SessionId",
               project_id AS "project_id!: ProjectId",
               last_node_seq
          FROM sessions
         WHERE deleted_at IS NULL
           AND hub_deleted_at IS NULL
           AND session_id > ?
         ORDER BY session_id ASC
         LIMIT ?
        "#,
        after_session_id.unwrap_or(""),
        limit + 1,
    )
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let states: Vec<SessionSyncState> = rows
        .into_iter()
        .take(limit as usize)
        .map(|row| {
            Ok(SessionSyncState {
                session_id: row.session_id,
                project_id: row.project_id,
                last_node_seq: u64::try_from(row.last_node_seq)
                    .map_err(|_| DbError::NegativeNodeSeq(row.last_node_seq))?,
            })
        })
        .collect::<Result<Vec<_>, DbError>>()?;
    let next = if has_more {
        states.last().map(|state| state.session_id.clone())
    } else {
        None
    };
    Ok((states, next))
}

/// Lists the `local_path` values of the sessions matching `filter`.
///
/// Used by workspace validation and project-link re-resolution, which only
/// compare paths.
pub async fn list_session_local_paths(
    pool: &SqlitePool,
    filter: &SessionFilter,
) -> Result<Vec<String>, DbError> {
    let mut builder = QueryBuilder::<Sqlite>::new(
        "SELECT s.local_path FROM sessions s LEFT JOIN session_organization o ON o.session_id = s.session_id",
    );
    push_session_filters(&mut builder, filter);
    push_limit(&mut builder, filter.limit);
    Ok(builder
        .build_query_scalar::<String>()
        .fetch_all(pool)
        .await?)
}

/// Lists live, non-archived sessions that are bound to an agent-side session.
///
/// Used by external-session discovery to mark the sessions fxg already owns.
pub async fn list_agent_session_bindings(
    pool: &SqlitePool,
) -> Result<Vec<AgentSessionBinding>, DbError> {
    let rows = sqlx::query!(
        r#"
        SELECT s.agent_id, s.agent_session_id AS "agent_session_id!",
               s.session_id AS "session_id!: SessionId", s.title,
               s.status AS "status: SessionStatus", s.updated_at
          FROM sessions s
          LEFT JOIN session_organization o ON o.session_id = s.session_id
         WHERE s.deleted_at IS NULL
           AND s.hub_deleted_at IS NULL
           AND o.archived_at IS NULL
           AND s.agent_session_id IS NOT NULL
        "#,
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| AgentSessionBinding {
            agent_id: row.agent_id,
            agent_session_id: row.agent_session_id,
            session_id: row.session_id,
            title: row.title,
            status: row.status,
            updated_at: row.updated_at,
        })
        .collect())
}

/// Retrieves a single session (`None` if deleted).
pub async fn get_session(
    pool: &SqlitePool,
    session_id: &str,
) -> Result<Option<SessionSummary>, DbError> {
    let row = sqlx::query_as!(
        SessionRow,
        r#"
        SELECT s.session_id AS "session_id!: SessionId",
               s.project_id AS "project_id!: ProjectId",
               s.node_id AS "node_id!: NodeId",
               s.local_path, s.git_branch,
               s.is_worktree AS "is_worktree: bool",
               s.agent_id, s.agent_session_id,
               s.parent_session_id AS "parent_session_id: SessionId",
               s.title, s.status AS "status: SessionStatus", s.current_mode,
               s.permission_policy AS "permission_policy: PermissionPolicy", s.usage_json,
               s.last_node_seq, s.fork_scope AS "fork_scope: ForkScope",
               s.created_at, s.updated_at,
               o.archived_at AS "org_archived_at", o.pinned_at AS "org_pinned_at"
          FROM sessions s
          LEFT JOIN session_organization o ON o.session_id = s.session_id
         WHERE s.session_id = ? AND s.deleted_at IS NULL AND s.hub_deleted_at IS NULL
        "#,
        session_id,
    )
    .fetch_optional(pool)
    .await?;
    row.map(SessionRow::into_summary).transpose()
}

/// Persisted session configuration re-applied when the session resumes.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionResumeConfig {
    /// Last selected mode (`None` = keep the agent default)
    pub current_mode: Option<String>,
    /// Last reported / selected configuration options
    pub config_options: Vec<ConfigOptionInfo>,
}

/// Retrieves the configuration baseline for resuming a session.
///
/// The projection stores the last capabilities reported by the agent. While a
/// session is stopped, `set_config` / `set_mode` update the same projection, so
/// this is also the desired configuration for the next resume. Returns `None`
/// when the session does not exist (or is deleted).
pub async fn session_resume_config(
    pool: &SqlitePool,
    session_id: &str,
) -> Result<Option<SessionResumeConfig>, DbError> {
    let row = sqlx::query!(
        r#"
        SELECT current_mode, config_options_json
          FROM sessions
         WHERE session_id = ? AND deleted_at IS NULL AND hub_deleted_at IS NULL
        "#,
        session_id,
    )
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(SessionResumeConfig {
        current_mode: row.current_mode,
        config_options: serde_json::from_str(&row.config_options_json)?,
    }))
}

/// Returns the node that owns a session, including tombstoned (deleted) rows.
///
/// The hub uses this to reject events sent by a node other than the session
/// owner. Unlike [`get_session`], deleted sessions are included so a replayed
/// `SessionDeleted` tombstone can still be attributed to its owner.
pub async fn session_owner(pool: &SqlitePool, session_id: &str) -> Result<Option<NodeId>, DbError> {
    let owner = sqlx::query_scalar!(
        r#"SELECT node_id AS "node_id: NodeId" FROM sessions WHERE session_id = ?"#,
        session_id,
    )
    .fetch_optional(pool)
    .await?;
    Ok(owner)
}

/// Number of persisted events of one session.
pub async fn session_event_count(pool: &SqlitePool, session_id: &str) -> Result<u64, DbError> {
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM session_events WHERE session_id = ?"#,
        session_id,
    )
    .fetch_one(pool)
    .await?;
    u64::try_from(count)
        .map_err(|err| DbError::InvalidPayload(format!("negative event count: {err}")))
}

/// Retrieves the event history after `after_cursor` in batches (for resuming incremental sync).
///
/// The returned batch's `cursor` is the cursor of the last event that could be retrieved; if
/// there are no matching events, `after_cursor` is returned unchanged.
pub async fn session_events_after(
    pool: &SqlitePool,
    session_id: &str,
    after_cursor: u64,
    limit: u32,
) -> Result<SessionEventBatch, DbError> {
    let after = i64::try_from(after_cursor).map_err(|_| DbError::CursorOutOfRange(after_cursor))?;
    let rows = sqlx::query!(
        r#"
        SELECT cursor, event_id, session_id, node_seq, payload_json, created_at
          FROM session_events
         WHERE session_id = ? AND cursor > ?
         ORDER BY cursor ASC
         LIMIT ?
        "#,
        session_id,
        after,
        i64::from(limit),
    )
    .fetch_all(pool)
    .await?;

    let mut cursor = after_cursor;
    let mut first_cursor = 0;
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        let row_cursor =
            u64::try_from(row.cursor).map_err(|_| DbError::NegativeNodeSeq(row.cursor))?;
        if first_cursor == 0 {
            first_cursor = row_cursor;
        }
        cursor = row_cursor;
        events.push(envelope_from_row(
            row.event_id,
            row.session_id,
            row.node_seq,
            row.payload_json,
            row.created_at,
        )?);
    }
    Ok(SessionEventBatch {
        events,
        cursor,
        first_cursor,
    })
}

/// Retrieves the most recent events before `before_cursor` (oldest first).
///
/// `None` means "the end of the log" and is used for the tail shown by
/// `fxg session show` / `GET /api/v1/sessions/:id`.
pub async fn session_events_before(
    pool: &SqlitePool,
    session_id: &str,
    before_cursor: Option<u64>,
    limit: u32,
) -> Result<SessionEventBatch, DbError> {
    let before = match before_cursor {
        Some(cursor) => i64::try_from(cursor).map_err(|_| DbError::CursorOutOfRange(cursor))?,
        None => i64::MAX,
    };
    let rows = sqlx::query!(
        r#"
        SELECT cursor, event_id, session_id, node_seq, payload_json, created_at
          FROM session_events
         WHERE session_id = ? AND cursor < ?
         ORDER BY cursor DESC
         LIMIT ?
        "#,
        session_id,
        before,
        i64::from(limit),
    )
    .fetch_all(pool)
    .await?;

    let rows = rows
        .into_iter()
        .rev()
        .map(|row| {
            (
                row.cursor,
                row.event_id,
                row.session_id,
                row.node_seq,
                row.payload_json,
                row.created_at,
            )
        })
        .collect();
    batch_from_rows(rows, 0)
}

/// Builds a [`SessionEventBatch`] from `(cursor, event_id, session_id, node_seq, payload_json,
/// created_at)` rows (shared routine).
fn batch_from_rows(
    rows: Vec<(i64, String, String, i64, String, i64)>,
    after_cursor: u64,
) -> Result<SessionEventBatch, DbError> {
    let mut cursor = after_cursor;
    let mut first_cursor = 0;
    let mut events = Vec::with_capacity(rows.len());
    for (row_cursor, event_id, session_id, node_seq, payload_json, created_at) in rows {
        let row_cursor =
            u64::try_from(row_cursor).map_err(|_| DbError::NegativeNodeSeq(row_cursor))?;
        if first_cursor == 0 {
            first_cursor = row_cursor;
        }
        cursor = row_cursor;
        events.push(envelope_from_row(
            event_id,
            session_id,
            node_seq,
            payload_json,
            created_at,
        )?);
    }
    Ok(SessionEventBatch {
        events,
        cursor,
        first_cursor,
    })
}

/// Retrieves events after `after_cursor` across all sessions.
///
/// Used for Client WS replay (`Subscribe { since_cursor }`) and outbox resumption.
/// The returned batch's `cursor` is the cursor of the last event retrieved.
pub async fn events_after_cursor(
    pool: &SqlitePool,
    after_cursor: u64,
    limit: u32,
) -> Result<SessionEventBatch, DbError> {
    let after = i64::try_from(after_cursor).map_err(|_| DbError::CursorOutOfRange(after_cursor))?;
    let rows = sqlx::query!(
        r#"
        SELECT cursor, event_id, session_id, node_seq, payload_json, created_at
          FROM session_events
         WHERE cursor > ?
         ORDER BY cursor ASC
         LIMIT ?
        "#,
        after,
        i64::from(limit),
    )
    .fetch_all(pool)
    .await?;

    let rows = rows
        .into_iter()
        .map(|row| {
            (
                row.cursor,
                row.event_id,
                row.session_id,
                row.node_seq,
                row.payload_json,
                row.created_at,
            )
        })
        .collect();
    batch_from_rows(rows, after_cursor)
}

/// Returns the latest cursor of `session_events` (0 when there are no events).
///
/// Used to detect when Client WS `Subscribe { since_cursor }` exceeds the end of the store
/// (stale cursor left after DB recreation / reset).
pub async fn latest_cursor(pool: &SqlitePool) -> Result<u64, DbError> {
    let cursor = sqlx::query_scalar!(
        r#"
        SELECT MAX(cursor)
          FROM session_events
        "#,
    )
    .fetch_one(pool)
    .await?;
    match cursor {
        Some(value) => u64::try_from(value).map_err(|_| DbError::NegativeNodeSeq(value)),
        None => Ok(0),
    }
}

/// Retrieves the logical project list (including node / Worktree bindings).
pub async fn list_projects(pool: &SqlitePool) -> Result<Vec<ProjectSummary>, DbError> {
    let project_rows = sqlx::query_as!(
        ProjectRow,
        r#"
        SELECT project_id AS "project_id!",
               name, canonical_git_url,
               identity_kind AS "identity_kind!: ProjectIdentityKind",
               project_key, created_at, updated_at,
               EXISTS (
                   SELECT 1
                     FROM sessions s
                    WHERE s.project_id = projects.project_id
                      AND s.deleted_at IS NULL
                      AND s.hub_deleted_at IS NULL
               ) AS "has_sessions!: bool",
               (
                   SELECT COUNT(*)
                     FROM sessions s
                     LEFT JOIN session_organization o ON o.session_id = s.session_id
                    WHERE s.project_id = projects.project_id
                      AND s.deleted_at IS NULL
                      AND s.hub_deleted_at IS NULL
                      AND o.archived_at IS NULL
               ) AS "active_session_count!: i64",
               (
                   SELECT COUNT(*)
                     FROM sessions s
                     JOIN session_organization o ON o.session_id = s.session_id
                    WHERE s.project_id = projects.project_id
                      AND s.deleted_at IS NULL
                      AND s.hub_deleted_at IS NULL
                      AND o.archived_at IS NOT NULL
               ) AS "archived_session_count!: i64",
               (
                   SELECT COUNT(*)
                     FROM sessions s
                    WHERE s.project_id = projects.project_id
                      AND s.deleted_at IS NULL
                      AND s.hub_deleted_at IS NULL
                      AND s.status = 'running'
               ) AS "running_session_count!: i64",
               (
                   SELECT COUNT(*)
                     FROM sessions s
                    WHERE s.project_id = projects.project_id
                      AND s.deleted_at IS NULL
                      AND s.hub_deleted_at IS NULL
                      AND s.status IN ('waiting_permission', 'waiting_input')
               ) AS "waiting_session_count!: i64",
               (
                   SELECT COUNT(*)
                     FROM sessions s
                     LEFT JOIN session_organization o ON o.session_id = s.session_id
                    WHERE s.project_id = projects.project_id
                      AND s.deleted_at IS NULL
                      AND s.hub_deleted_at IS NULL
                      AND o.archived_at IS NULL
                      AND s.status = 'error'
               ) AS "error_session_count!: i64"
          FROM projects
         ORDER BY updated_at DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let binding_rows = sqlx::query_as!(
        BindingRow,
        r#"
        SELECT project_id, node_id, local_path,
               is_worktree AS "is_worktree: bool",
               path_exists AS "path_exists: bool",
               git_branch, last_used_at
          FROM project_node_bindings
         ORDER BY last_used_at DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut projects: Vec<ProjectSummary> = project_rows
        .into_iter()
        .map(|row| ProjectSummary {
            project_id: row.project_id,
            name: row.name,
            canonical_git_url: row.canonical_git_url,
            identity: fxg_protocol::settings::ProjectIdentity {
                kind: row.identity_kind,
                key: row.project_key,
            },
            created_at: row.created_at,
            updated_at: row.updated_at,
            has_sessions: row.has_sessions,
            active_session_count: to_u32(row.active_session_count),
            archived_session_count: to_u32(row.archived_session_count),
            running_session_count: to_u32(row.running_session_count),
            waiting_session_count: to_u32(row.waiting_session_count),
            error_session_count: to_u32(row.error_session_count),
            bindings: Vec::new(),
        })
        .collect();

    for binding in binding_rows {
        if let Some(project) = projects
            .iter_mut()
            .find(|project| project.project_id == binding.project_id)
        {
            project.bindings.push(ProjectBindingSummary {
                node_id: binding.node_id,
                local_path: binding.local_path,
                is_worktree: binding.is_worktree,
                path_exists: binding.path_exists,
                git_branch: binding.git_branch,
                last_used_at: binding.last_used_at,
            });
        }
    }
    Ok(projects)
}

/// Builds the Project Home overview for one logical project.
///
/// Returns `None` when the project does not exist. The overview unions bindings with
/// session-only `(node_id, local_path)` pairs so a removed binding stays addressable
/// while its sessions exist, and it includes archived sessions in `total` / `archived`.
pub async fn project_overview(
    pool: &SqlitePool,
    project_id: &ProjectId,
) -> Result<Option<ProjectOverview>, DbError> {
    let projects = list_projects(pool).await?;
    let Some(project) = projects
        .into_iter()
        .find(|project| project.project_id == *project_id)
    else {
        return Ok(None);
    };

    let mut count_builder =
        QueryBuilder::<Sqlite>::new("SELECT s.node_id, s.local_path, COUNT(*) AS total");
    // Status columns come from the enum so a renamed variant cannot silently
    // count zero. Error excludes archived sessions; totals include them.
    for status in [
        SessionStatus::Provisioning,
        SessionStatus::Idle,
        SessionStatus::Running,
        SessionStatus::WaitingPermission,
        SessionStatus::WaitingInput,
        SessionStatus::Stopped,
    ] {
        count_builder.push(", COALESCE(SUM(CASE WHEN s.status = ");
        count_builder.push_bind(status.as_str());
        count_builder.push(" THEN 1 ELSE 0 END), 0) AS ");
        count_builder.push(status.as_str());
    }
    count_builder.push(", COALESCE(SUM(CASE WHEN s.status = ");
    count_builder.push_bind(SessionStatus::Error.as_str());
    count_builder.push(" AND o.archived_at IS NULL THEN 1 ELSE 0 END), 0) AS error");
    count_builder.push(
        ", COALESCE(SUM(CASE WHEN o.archived_at IS NOT NULL THEN 1 ELSE 0 END), 0) AS archived, \
         COALESCE(MAX(s.updated_at), 0) AS last_activity_at \
         FROM sessions s \
         LEFT JOIN session_organization o ON o.session_id = s.session_id \
         WHERE s.project_id = ",
    );
    count_builder.push_bind(project_id.as_str());
    count_builder.push(
        " AND s.deleted_at IS NULL AND s.hub_deleted_at IS NULL GROUP BY s.node_id, s.local_path",
    );
    let count_rows = count_builder
        .build_query_as::<WorkspaceCountRow>()
        .fetch_all(pool)
        .await?;
    let mut counts: HashMap<String, WorkspaceCountRow> = count_rows
        .into_iter()
        .map(|row| (workspace_key(&row.node_id, &row.local_path), row))
        .collect();

    // Latest session per workspace (including sessions outside the first list page).
    let mut latest_builder = QueryBuilder::<Sqlite>::new("SELECT * FROM (SELECT ");
    latest_builder.push(SESSION_ROW_COLUMNS);
    latest_builder.push(
        ", ROW_NUMBER() OVER (PARTITION BY s.node_id, s.local_path \
         ORDER BY s.updated_at DESC, s.session_id ASC) AS workspace_rank \
         FROM sessions s \
         LEFT JOIN session_organization o ON o.session_id = s.session_id \
         WHERE s.project_id = ",
    );
    latest_builder.push_bind(project_id.as_str());
    latest_builder.push(
        " AND s.deleted_at IS NULL AND s.hub_deleted_at IS NULL) ranked WHERE ranked.workspace_rank = 1",
    );
    let latest_rows = latest_builder
        .build_query_as::<SessionRow>()
        .fetch_all(pool)
        .await?;
    let mut latest: HashMap<String, SessionSummary> = HashMap::new();
    for row in latest_rows {
        let key = workspace_key(&row.node_id, &row.local_path);
        latest.insert(key, row.into_summary()?);
    }

    // Bounded attention list for Project Home. Waiting sessions stay visible even
    // when archived; errors only count while they are active.
    let mut attention_builder = QueryBuilder::<Sqlite>::new("SELECT ");
    attention_builder.push(SESSION_ROW_COLUMNS);
    attention_builder.push(
        " FROM sessions s \
         LEFT JOIN session_organization o ON o.session_id = s.session_id \
         WHERE s.project_id = ",
    );
    attention_builder.push_bind(project_id.as_str());
    attention_builder
        .push(" AND s.deleted_at IS NULL AND s.hub_deleted_at IS NULL AND (s.status IN (");
    attention_builder.push_bind(SessionStatus::WaitingPermission.as_str());
    attention_builder.push(", ");
    attention_builder.push_bind(SessionStatus::WaitingInput.as_str());
    attention_builder.push(") OR (s.status = ");
    attention_builder.push_bind(SessionStatus::Error.as_str());
    attention_builder.push(
        " AND o.archived_at IS NULL)) \
          ORDER BY s.updated_at DESC, s.session_id ASC LIMIT 50",
    );
    let attention_sessions = attention_builder
        .build_query_as::<SessionRow>()
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(SessionRow::into_summary)
        .collect::<Result<Vec<_>, _>>()?;

    let node_map: HashMap<String, NodeSummary> = list_nodes(pool)
        .await?
        .into_iter()
        .map(|node| (node.node_id.as_str().to_owned(), node))
        .collect();

    let mut workspaces = Vec::with_capacity(project.bindings.len().max(counts.len()));
    for binding in &project.bindings {
        let key = workspace_key(&binding.node_id, &binding.local_path);
        let latest_session = latest.remove(&key);
        workspaces.push(ProjectWorkspaceOverview {
            node_id: binding.node_id.clone(),
            local_path: binding.local_path.clone(),
            git_branch: binding.git_branch.clone().or_else(|| {
                latest_session
                    .as_ref()
                    .and_then(|session| session.git_branch.clone())
            }),
            is_worktree: binding.is_worktree,
            path_exists: Some(binding.path_exists),
            last_used_at: binding.last_used_at.max(
                latest_session
                    .as_ref()
                    .map_or(0, |session| session.updated_at),
            ),
            node: node_map.get(binding.node_id.as_str()).cloned(),
            session_counts: counts
                .remove(&key)
                .map_or_else(WorkspaceSessionCounts::default, |row| row.to_counts()),
            latest_session,
        });
    }

    // A binding can be removed while its sessions remain. Keep those paths addressable.
    for (key, row) in counts {
        let latest_session = latest.remove(&key);
        let last_activity_at = latest_session
            .as_ref()
            .map_or(row.last_activity_at, |session| {
                session.updated_at.max(row.last_activity_at)
            });
        workspaces.push(ProjectWorkspaceOverview {
            node_id: row.node_id.clone(),
            local_path: row.local_path.clone(),
            git_branch: latest_session
                .as_ref()
                .and_then(|session| session.git_branch.clone()),
            is_worktree: latest_session
                .as_ref()
                .is_some_and(|session| session.is_worktree),
            path_exists: None,
            last_used_at: last_activity_at,
            // Multiple session-only workspaces can share a node; do not consume
            // the entry, or every one after the first loses its node.
            node: node_map.get(row.node_id.as_str()).cloned(),
            session_counts: row.to_counts(),
            latest_session,
        });
    }

    workspaces.sort_by(|a, b| {
        b.last_used_at
            .cmp(&a.last_used_at)
            .then_with(|| a.node_id.as_str().cmp(b.node_id.as_str()))
            .then_with(|| a.local_path.cmp(&b.local_path))
    });

    Ok(Some(ProjectOverview {
        project,
        workspaces,
        attention_sessions,
        generated_at: now_ms(),
    }))
}

/// Resolves the default execution directory path.
///
/// Returns the **most recently used** `(project_id, node_id)` binding, including Worktrees
/// (see [`select_default_binding_path`]). Sessions always register their binding when they
/// start, so the binding table is the only source of a default path.
///
/// Used as the default when `local_path` is omitted in a session start request, shared by both
/// the node and the hub (design: docs/01-architecture-and-sync.md §4).
pub async fn resolve_default_local_path(
    pool: &SqlitePool,
    project_id: &ProjectId,
    node_id: &NodeId,
) -> Result<Option<String>, DbError> {
    let projects = list_projects(pool).await?;
    Ok(projects
        .iter()
        .find(|project| &project.project_id == project_id)
        .and_then(|project| select_default_binding_path(&project.bindings, node_id)))
}

/// Chooses the default path from a list of bindings.
///
/// Chooses the most recently used (`last_used_at`) among **existing** bindings. Worktrees are
/// also candidates (the most recent working location becomes the default). On ties, the main
/// repository (`is_worktree = false`) is preferred.
///
/// If there is no existing binding, returns the most recently used binding
/// (the UI is responsible for UX warnings so that non-existent paths are not used silently).
pub fn select_default_binding_path(
    bindings: &[ProjectBindingSummary],
    node_id: &NodeId,
) -> Option<String> {
    let candidates: Vec<&ProjectBindingSummary> = bindings
        .iter()
        .filter(|binding| &binding.node_id == node_id)
        .collect();
    let latest_existing = candidates
        .iter()
        .filter(|binding| binding.path_exists)
        .max_by_key(|binding| (binding.last_used_at, !binding.is_worktree));
    latest_existing
        .copied()
        .or_else(|| {
            candidates
                .into_iter()
                .max_by_key(|binding| (binding.last_used_at, !binding.is_worktree))
        })
        .map(|binding| binding.local_path.clone())
}

/// Retrieves one node summary (`None` when the node is not registered).
pub async fn get_node(pool: &SqlitePool, node_id: &str) -> Result<Option<NodeSummary>, DbError> {
    let row = sqlx::query_as!(
        NodeRow,
        r#"
        SELECT node_id AS "node_id!",
               name, os, arch, version, installed_agents_json,
               is_ephemeral AS "is_ephemeral: bool",
               provisioner, lifecycle_status AS "lifecycle_status: NodeLifecycleStatus",
               is_online AS "is_online: bool",
               last_seen_at
          FROM nodes
         WHERE node_id = ?
        "#,
        node_id,
    )
    .fetch_optional(pool)
    .await?;
    row.map(NodeRow::into_summary).transpose()
}

/// Retrieves the node list (including online state and ephemeral node attributes).
pub async fn list_nodes(pool: &SqlitePool) -> Result<Vec<NodeSummary>, DbError> {
    let rows = sqlx::query_as!(
        NodeRow,
        r#"
        SELECT node_id AS "node_id!",
               name, os, arch, version, installed_agents_json,
               is_ephemeral AS "is_ephemeral: bool",
               provisioner, lifecycle_status AS "lifecycle_status: NodeLifecycleStatus",
               is_online AS "is_online: bool",
               last_seen_at
          FROM nodes
         ORDER BY last_seen_at DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(NodeRow::into_summary).collect()
}

/// Retrieves unresolved (`pending`) permission requests (global approval inbox).
pub async fn pending_permissions(
    pool: &SqlitePool,
) -> Result<Vec<PermissionRequestEntry>, DbError> {
    let rows = sqlx::query_as!(
        PermissionRow,
        r#"
        SELECT request_id AS "request_id!",
               session_id, node_id, tool_name, summary, details_json,
               status AS "status: PermissionRequestStatus", created_at, resolved_at,
               resolved_by AS "resolved_by: ResolvedBy"
          FROM permission_requests
         WHERE status = ?
         ORDER BY created_at DESC
        "#,
        PermissionRequestStatus::Pending.as_str(),
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(PermissionRow::into_entry).collect()
}

/// Retrieves unresolved (`pending`) permission requests of one session.
pub async fn pending_permissions_for_session(
    pool: &SqlitePool,
    session_id: &str,
) -> Result<Vec<PermissionRequestEntry>, DbError> {
    let rows = sqlx::query_as!(
        PermissionRow,
        r#"
        SELECT request_id AS "request_id!",
               session_id, node_id, tool_name, summary, details_json,
               status AS "status: PermissionRequestStatus", created_at, resolved_at,
               resolved_by AS "resolved_by: ResolvedBy"
          FROM permission_requests
         WHERE session_id = ? AND status = ?
         ORDER BY created_at DESC
        "#,
        session_id,
        PermissionRequestStatus::Pending.as_str(),
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(PermissionRow::into_entry).collect()
}

/// Retrieves unresolved (`pending`) elicitation requests of one session.
pub async fn pending_elicitations_for_session(
    pool: &SqlitePool,
    session_id: &str,
) -> Result<Vec<ElicitationRequestEntry>, DbError> {
    let rows = sqlx::query_as!(
        ElicitationRow,
        r#"
        SELECT elicitation_id AS "elicitation_id!",
               session_id, node_id, message, mode AS "mode: ElicitationMode", schema_json,
               tool_call_id, status AS "status: ElicitationRequestStatus", content_json,
               created_at, resolved_at, resolved_by AS "resolved_by: ResolvedBy"
          FROM elicitation_requests
         WHERE session_id = ? AND status = ?
         ORDER BY created_at DESC
        "#,
        session_id,
        ElicitationRequestStatus::Pending.as_str(),
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(ElicitationRow::into_entry).collect()
}

/// Retrieves a single permission request (used e.g. to determine the response to
/// `PermissionResolved`).
pub async fn find_permission_request(
    pool: &SqlitePool,
    session_id: &str,
    request_id: &str,
) -> Result<Option<PermissionRequestEntry>, DbError> {
    let row = sqlx::query_as!(
        PermissionRow,
        r#"
        SELECT request_id AS "request_id!",
               session_id, node_id, tool_name, summary, details_json,
               status AS "status: PermissionRequestStatus", created_at, resolved_at,
               resolved_by AS "resolved_by: ResolvedBy"
          FROM permission_requests
         WHERE session_id = ? AND request_id = ?
        "#,
        session_id,
        request_id,
    )
    .fetch_optional(pool)
    .await?;
    row.map(PermissionRow::into_entry).transpose()
}

/// Retrieves unresolved (`pending`) elicitation requests (question inbox).
pub async fn pending_elicitations(
    pool: &SqlitePool,
) -> Result<Vec<ElicitationRequestEntry>, DbError> {
    let rows = sqlx::query_as!(
        ElicitationRow,
        r#"
        SELECT elicitation_id AS "elicitation_id!",
               session_id, node_id, message, mode AS "mode: ElicitationMode", schema_json,
               tool_call_id, status AS "status: ElicitationRequestStatus", content_json,
               created_at, resolved_at, resolved_by AS "resolved_by: ResolvedBy"
          FROM elicitation_requests
         WHERE status = ?
         ORDER BY created_at DESC
        "#,
        ElicitationRequestStatus::Pending.as_str(),
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(ElicitationRow::into_entry).collect()
}

/// Retrieves a single elicitation request (used e.g. to determine the response to
/// `ElicitationResolved`).
pub async fn find_elicitation_request(
    pool: &SqlitePool,
    session_id: &str,
    elicitation_id: &str,
) -> Result<Option<ElicitationRequestEntry>, DbError> {
    let row = sqlx::query_as!(
        ElicitationRow,
        r#"
        SELECT elicitation_id AS "elicitation_id!",
               session_id, node_id, message, mode AS "mode: ElicitationMode", schema_json,
               tool_call_id, status AS "status: ElicitationRequestStatus", content_json,
               created_at, resolved_at, resolved_by AS "resolved_by: ResolvedBy"
          FROM elicitation_requests
         WHERE session_id = ? AND elicitation_id = ?
        "#,
        session_id,
        elicitation_id,
    )
    .fetch_optional(pool)
    .await?;
    row.map(ElicitationRow::into_entry).transpose()
}

/// FTS5 full-text search. Search terms shorter than 3 characters fall back to LIKE.
///
/// The trigram tokenizer does not match search terms shorter than 3 characters
/// (design: `docs/02-database-schema.md` §3). `session_id` limits the search to
/// one conversation (in-session search); `None` searches every session.
pub async fn search(
    pool: &SqlitePool,
    query: &str,
    limit: u32,
    session_id: Option<&str>,
) -> Result<Vec<SearchHit>, DbError> {
    let needle = query.trim();
    if needle.is_empty() {
        return Err(DbError::EmptySearchQuery);
    }
    let limit = i64::from(limit.clamp(1, 500));

    if needle.chars().count() < 3 {
        return search_like(pool, needle, limit, session_id).await;
    }

    // FTS5 MATCH requires embedding phrase quotes into the SQL string, which cannot be
    // expressed with placeholders alone (a documented exception).
    // The search term is passed as a double-quoted phrase to avoid errors from FTS5 operator
    // interpretation of `-`, `"`, etc.
    let match_query = format!("\"{}\"", needle.replace('"', "\"\""));
    let rows = sqlx::query_as::<_, SearchRow>(
        r#"
        SELECT e.event_id AS event_id,
               e.session_id AS session_id,
               e.node_seq AS node_seq,
               e.event_type AS event_type,
               e.created_at AS created_at,
               snippet(session_events_fts, 2, '[', ']', '…', 12) AS snippet
          FROM session_events_fts
          JOIN session_events e ON e.cursor = session_events_fts.rowid
         WHERE session_events_fts MATCH ?
           AND (? IS NULL OR e.session_id = ?)
         ORDER BY e.created_at DESC
         LIMIT ?
        "#,
    )
    .bind(match_query)
    .bind(session_id)
    .bind(session_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows.into_iter().filter_map(SearchRow::into_hit).collect())
}

/// LIKE fallback for search terms shorter than 3 characters.
async fn search_like(
    pool: &SqlitePool,
    needle: &str,
    limit: i64,
    session_id: Option<&str>,
) -> Result<Vec<SearchHit>, DbError> {
    // The LIKE pattern also cannot be expressed with placeholders (wildcards must be
    // concatenated).
    let pattern = format!("%{}%", escape_like_pattern(needle));
    let rows = sqlx::query_as::<_, SearchRow>(
        r#"
        SELECT event_id, session_id, node_seq, event_type, created_at,
               searchable_text AS snippet
          FROM session_events
         WHERE searchable_text LIKE ? ESCAPE '\'
           AND (? IS NULL OR session_id = ?)
         ORDER BY created_at DESC
         LIMIT ?
        "#,
    )
    .bind(pattern)
    .bind(session_id)
    .bind(session_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let text = row.snippet.as_deref()?;
            let snippet = excerpt_around(text, needle, SNIPPET_CONTEXT_CHARS);
            let node_seq = match u64::try_from(row.node_seq) {
                Ok(node_seq) => node_seq,
                Err(_) => return None,
            };
            Some(SearchHit {
                event_id: row.event_id,
                session_id: row.session_id,
                node_seq,
                event_type: row.event_type,
                snippet,
                created_at: row.created_at,
            })
        })
        .collect())
}

/// Retrieves the audit log list (newest first).
#[allow(
    clippy::manual_unwrap_or_default,
    reason = "a corrupt audit details column degrades to an empty object"
)]
pub async fn audit_logs(pool: &SqlitePool, limit: u32) -> Result<Vec<AuditLogEntry>, DbError> {
    let rows = sqlx::query_as!(
        AuditRow,
        r#"
        SELECT id, action AS "action: AuditAction",
               session_id AS "session_id: SessionId",
               node_id AS "node_id: NodeId", client_ip,
               client_user_agent,
               auth_subject, details_json, created_at
          FROM audit_logs
         ORDER BY created_at DESC, id DESC
         LIMIT ?
        "#,
        i64::from(limit.clamp(1, 1000)),
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| AuditLogEntry {
            id: row.id,
            action: row.action,
            session_id: row.session_id,
            node_id: row.node_id,
            client_ip: row.client_ip,
            client_user_agent: row.client_user_agent,
            auth_subject: row.auth_subject,
            details: match serde_json::from_str::<fxg_protocol::common::RawJson>(&row.details_json)
            {
                Ok(details) => details,
                Err(_) => fxg_protocol::common::RawJson::default(),
            },
            created_at: row.created_at,
        })
        .collect())
}

// ----------------------------------------------------------------------
// Row structs (for the type-safe sqlx macros)
// ----------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct SessionRow {
    session_id: SessionId,
    project_id: ProjectId,
    node_id: NodeId,
    local_path: String,
    git_branch: Option<String>,
    is_worktree: bool,
    agent_id: String,
    agent_session_id: Option<String>,
    parent_session_id: Option<SessionId>,
    title: String,
    status: SessionStatus,
    current_mode: Option<String>,
    permission_policy: PermissionPolicy,
    usage_json: Option<String>,
    last_node_seq: i64,
    fork_scope: ForkScope,
    created_at: i64,
    updated_at: i64,
    org_archived_at: Option<i64>,
    org_pinned_at: Option<i64>,
}

impl SessionRow {
    fn into_summary(self) -> Result<SessionSummary, DbError> {
        Ok(SessionSummary {
            session_id: self.session_id,
            project_id: self.project_id,
            node_id: self.node_id,
            local_path: self.local_path,
            git_branch: self.git_branch,
            is_worktree: self.is_worktree,
            agent_id: self.agent_id,
            agent_session_id: self.agent_session_id,
            parent_session_id: self.parent_session_id,
            title: self.title,
            status: self.status,
            current_mode: self.current_mode,
            permission_policy: self.permission_policy,
            usage: self
                .usage_json
                .as_deref()
                .map(serde_json::from_str::<SessionUsage>)
                .transpose()
                .map_err(|err| DbError::InvalidEnumValue(err.to_string()))?,
            last_node_seq: u64::try_from(self.last_node_seq)
                .map_err(|_| DbError::NegativeNodeSeq(self.last_node_seq))?,
            fork_scope: self.fork_scope,
            created_at: self.created_at,
            updated_at: self.updated_at,
            archived_at: self.org_archived_at,
            pinned_at: self.org_pinned_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct RankedSessionRow {
    #[sqlx(flatten)]
    session: SessionRow,
    /// 1-based position within the project (`per_project_limit` window)
    project_rank: i64,
}

#[derive(sqlx::FromRow)]
struct SessionSyncRow {
    session_id: SessionId,
    project_id: ProjectId,
    last_node_seq: i64,
}

struct ProjectRow {
    project_id: ProjectId,
    name: String,
    canonical_git_url: Option<String>,
    identity_kind: ProjectIdentityKind,
    project_key: Option<String>,
    created_at: i64,
    updated_at: i64,
    has_sessions: bool,
    active_session_count: i64,
    archived_session_count: i64,
    running_session_count: i64,
    waiting_session_count: i64,
    error_session_count: i64,
}

struct BindingRow {
    project_id: ProjectId,
    node_id: NodeId,
    local_path: String,
    is_worktree: bool,
    path_exists: bool,
    git_branch: Option<String>,
    last_used_at: i64,
}

#[derive(sqlx::FromRow)]
struct WorkspaceCountRow {
    node_id: NodeId,
    local_path: String,
    total: i64,
    provisioning: i64,
    idle: i64,
    running: i64,
    waiting_permission: i64,
    waiting_input: i64,
    stopped: i64,
    error: i64,
    archived: i64,
    last_activity_at: i64,
}

impl WorkspaceCountRow {
    fn to_counts(&self) -> WorkspaceSessionCounts {
        WorkspaceSessionCounts {
            total: to_u32(self.total),
            provisioning: to_u32(self.provisioning),
            idle: to_u32(self.idle),
            running: to_u32(self.running),
            waiting_permission: to_u32(self.waiting_permission),
            waiting_input: to_u32(self.waiting_input),
            stopped: to_u32(self.stopped),
            error: to_u32(self.error),
            archived: to_u32(self.archived),
        }
    }
}

fn workspace_key(node_id: &NodeId, local_path: &str) -> String {
    format!("{}\u{0}{local_path}", node_id.as_str())
}

fn to_u32(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

struct NodeRow {
    node_id: NodeId,
    name: String,
    os: String,
    arch: String,
    version: String,
    installed_agents_json: String,
    is_ephemeral: bool,
    provisioner: Option<String>,
    lifecycle_status: NodeLifecycleStatus,
    is_online: bool,
    last_seen_at: i64,
}

impl NodeRow {
    fn into_summary(self) -> Result<NodeSummary, DbError> {
        let installed_agents: Vec<String> = serde_json::from_str(&self.installed_agents_json)
            .map_err(|err| {
                DbError::InvalidPayload(format!(
                    "nodes.installed_agents_json for {}: {err}",
                    self.node_id
                ))
            })?;
        Ok(NodeSummary {
            node_id: self.node_id,
            name: self.name,
            os: self.os,
            arch: self.arch,
            version: self.version,
            is_ephemeral: self.is_ephemeral,
            provisioner: self.provisioner,
            lifecycle_status: self.lifecycle_status,
            is_online: self.is_online,
            last_seen_at: self.last_seen_at,
            installed_agents,
        })
    }
}

struct PermissionRow {
    request_id: String,
    session_id: SessionId,
    node_id: NodeId,
    tool_name: String,
    summary: String,
    details_json: String,
    status: PermissionRequestStatus,
    created_at: i64,
    resolved_at: Option<i64>,
    resolved_by: Option<ResolvedBy>,
}

impl PermissionRow {
    fn into_entry(self) -> Result<PermissionRequestEntry, DbError> {
        let stored: StoredPermissionDetails =
            serde_json::from_str(&self.details_json).map_err(|err| {
                DbError::InvalidPayload(format!(
                    "permission_requests.details_json for {}: {err}",
                    self.request_id
                ))
            })?;
        Ok(PermissionRequestEntry {
            request_id: self.request_id,
            session_id: self.session_id,
            node_id: self.node_id,
            tool_name: self.tool_name,
            summary: self.summary,
            options: stored.options,
            details: stored.details,
            status: self.status,
            created_at: self.created_at,
            resolved_at: self.resolved_at,
            resolved_by: self.resolved_by,
        })
    }
}

struct ElicitationRow {
    elicitation_id: String,
    session_id: SessionId,
    node_id: NodeId,
    message: String,
    mode: ElicitationMode,
    schema_json: String,
    tool_call_id: Option<String>,
    status: ElicitationRequestStatus,
    content_json: String,
    created_at: i64,
    resolved_at: Option<i64>,
    resolved_by: Option<ResolvedBy>,
}

impl ElicitationRow {
    fn into_entry(self) -> Result<ElicitationRequestEntry, DbError> {
        let requested_schema: fxg_protocol::common::ElicitationSchema =
            serde_json::from_str(&self.schema_json).map_err(|err| {
                DbError::InvalidPayload(format!(
                    "elicitation_requests.schema_json for {}: {err}",
                    self.elicitation_id
                ))
            })?;
        let content: Option<fxg_protocol::common::ElicitationContent> =
            serde_json::from_str(&self.content_json).map_err(|err| {
                DbError::InvalidPayload(format!(
                    "elicitation_requests.content_json for {}: {err}",
                    self.elicitation_id
                ))
            })?;
        Ok(ElicitationRequestEntry {
            elicitation_id: self.elicitation_id,
            session_id: self.session_id,
            node_id: self.node_id,
            message: self.message,
            mode: self.mode,
            requested_schema,
            tool_call_id: self.tool_call_id,
            content,
            status: self.status,
            created_at: self.created_at,
            resolved_at: self.resolved_at,
            resolved_by: self.resolved_by,
        })
    }
}

#[derive(sqlx::FromRow)]
struct SearchRow {
    event_id: EventId,
    session_id: SessionId,
    node_seq: i64,
    event_type: EventType,
    created_at: i64,
    snippet: Option<String>,
}

impl SearchRow {
    fn into_hit(self) -> Option<SearchHit> {
        let node_seq = match u64::try_from(self.node_seq) {
            Ok(node_seq) => node_seq,
            Err(_) => return None,
        };
        Some(SearchHit {
            event_id: self.event_id,
            session_id: self.session_id,
            node_seq,
            event_type: self.event_type,
            snippet: self.snippet?,
            created_at: self.created_at,
        })
    }
}

struct AuditRow {
    id: i64,
    action: AuditAction,
    session_id: Option<SessionId>,
    node_id: Option<NodeId>,
    client_ip: String,
    client_user_agent: Option<String>,
    auth_subject: String,
    details_json: String,
    created_at: i64,
}

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------

/// Escapes LIKE pattern metacharacters (`%` / `_` / `\`).
///
/// Use together with LIKE specifying `ESCAPE '\'`.
fn escape_like_pattern(needle: &str) -> String {
    let mut escaped = String::with_capacity(needle.len());
    for ch in needle.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

/// Extracts `context_chars` characters before and after the match position to build a snippet.
///
/// If no match is found, cuts from the beginning (a fallback for languages whose length changes
/// under case folding, etc.). Byte positions always snap to character boundaries.
fn excerpt_around(text: &str, needle: &str, context_chars: usize) -> String {
    let lower_text = text.to_lowercase();
    let lower_needle = needle.to_lowercase();

    let Some(found) = lower_text.find(&lower_needle) else {
        return text.chars().take(context_chars * 2).collect();
    };
    let found_end = (found + needle.len()).min(text.len());

    let mut start = found.min(text.len());
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = found_end;
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }

    let before: String = text[..start]
        .chars()
        .rev()
        .take(context_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let after: String = text[end..].chars().take(context_chars).collect();

    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    snippet.push_str(&before);
    snippet.push_str(&text[start..end]);
    snippet.push_str(&after);
    if end < text.len() {
        snippet.push('…');
    }
    snippet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_like_pattern_escapes_metacharacters() {
        assert_eq!(escape_like_pattern("50%_off"), "50\\%\\_off");
        assert_eq!(escape_like_pattern("back\\slash"), "back\\\\slash");
        assert_eq!(escape_like_pattern("plain"), "plain");
    }

    #[test]
    fn excerpt_around_centers_on_match() {
        let text = "0123456789あいうえおかきくけこabcdefghij"; // allow-japanese: multibyte snippet boundary test
        let snippet = excerpt_around(text, "あいうえお", 4); // allow-japanese: multibyte snippet boundary test
        assert_eq!(snippet, "…6789あいうえおかきくけ…"); // allow-japanese: multibyte snippet boundary test
    }

    #[test]
    fn excerpt_around_handles_missing_match() {
        let snippet = excerpt_around("abcdef", "zzz", 2);
        assert_eq!(snippet, "abcd");
    }

    #[test]
    fn excerpt_around_keeps_multibyte_intact() {
        let text = "こんにちは世界、これはテストです"; // allow-japanese: multibyte snippet test
        let snippet = excerpt_around(text, "世界", 3); // allow-japanese: multibyte snippet test
        assert!(snippet.contains("世界")); // allow-japanese: multibyte snippet test
        assert!(!snippet.is_empty());
    }
}
