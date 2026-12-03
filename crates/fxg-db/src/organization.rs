//! Session organization (archive / pin) persistence.
//!
//! Design: `docs/proposals/2026-11-28-session-management-overhaul.md`.
//!
//! Archive and pin describe how the user *organizes* the session list, not the
//! session's execution history. They therefore live in their own sparse table
//! (`session_organization`) instead of `session_events`: the hub can update them
//! while the owning node is offline, and no list click advances `node_seq`.
//!
//! Invariants:
//!
//! - A missing row means "active and not pinned"; a row that becomes empty again
//!   is deleted so the table stays sparse.
//! - Archiving unpins in the same transaction (the `CHECK` constraint forbids an
//!   archived and pinned row).
//! - Pinning an archived session without restoring it is rejected.
//! - Deleting a session removes its row (also enforced by `ON DELETE CASCADE`).

use fxg_protocol::SessionId;
use fxg_protocol::client_api::{SessionOrganizationResponse, UpdateSessionOrganizationRequest};
use fxg_protocol::util::now_ms;
use sqlx::SqlitePool;

use crate::error::DbError;

/// Reads the organization state of one session.
///
/// Returns `(archived_at, pinned_at)`; both `None` when the session is active
/// and not pinned.
pub async fn get_organization(
    pool: &SqlitePool,
    session_id: &SessionId,
) -> Result<(Option<i64>, Option<i64>), DbError> {
    let row = sqlx::query!(
        r#"
        SELECT archived_at, pinned_at
          FROM session_organization
         WHERE session_id = ?
        "#,
        session_id.as_str(),
    )
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some(row) => (row.archived_at, row.pinned_at),
        None => (None, None),
    })
}

/// Applies an archive / pin change atomically.
///
/// Omitted request fields are left unchanged. See the module docs for the
/// invariants enforced here.
pub async fn update_organization(
    pool: &SqlitePool,
    session_id: &SessionId,
    request: &UpdateSessionOrganizationRequest,
) -> Result<SessionOrganizationResponse, DbError> {
    if request.archived.is_none() && request.pinned.is_none() {
        // Nothing to change: return the current state instead of writing, but
        // still verify the session exists (an empty PATCH on a missing session
        // must be a 404, not a 200 with a phantom broadcast).
        let exists = sqlx::query_scalar!(
            r#"SELECT 1 AS "found!: i64" FROM sessions WHERE session_id = ? AND deleted_at IS NULL"#,
            session_id.as_str(),
        )
        .fetch_optional(pool)
        .await?;
        if exists.is_none() {
            return Err(DbError::SessionNotFound(session_id.to_string()));
        }
        let (archived_at, pinned_at) = get_organization(pool, session_id).await?;
        return Ok(SessionOrganizationResponse {
            session_id: session_id.clone(),
            archived_at,
            pinned_at,
        });
    }

    // `BEGIN IMMEDIATE` takes the write lock before the reads. A deferred
    // transaction would upgrade from a read snapshot on the INSERT and can fail
    // with `SQLITE_BUSY_SNAPSHOT` when node sync commits in between (the busy
    // timeout does not cover that upgrade, so it surfaced as a 500).
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;

    // The session must exist. A missing row here is a real 404, not "active".
    let exists = sqlx::query_scalar!(
        r#"SELECT 1 AS "found!: i64" FROM sessions WHERE session_id = ? AND deleted_at IS NULL"#,
        session_id.as_str(),
    )
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_none() {
        return Err(DbError::SessionNotFound(session_id.to_string()));
    }

    let current = sqlx::query!(
        r#"
        SELECT archived_at, pinned_at
          FROM session_organization
         WHERE session_id = ?
        "#,
        session_id.as_str(),
    )
    .fetch_optional(&mut *tx)
    .await?;
    let current_archived = current.as_ref().and_then(|row| row.archived_at);
    let current_pinned = current.as_ref().and_then(|row| row.pinned_at);

    let now = now_ms();
    let archived_at = match request.archived {
        Some(true) => Some(current_archived.unwrap_or(now)),
        Some(false) => None,
        None => current_archived,
    };
    let mut pinned_at = match request.pinned {
        Some(true) => Some(current_pinned.unwrap_or(now)),
        Some(false) => None,
        None => current_pinned,
    };

    // Archiving always unpins.
    if request.archived == Some(true) {
        pinned_at = None;
    }
    // Pinning an archived session without restoring it first is invalid.
    // This is a typed state error (400 `INVALID_STATE`), not a payload error:
    // a concurrent archive can land between the hub's pre-check and this
    // transaction, and that race must not surface as a 500.
    if request.pinned == Some(true) && archived_at.is_some() && request.archived != Some(false) {
        return Err(DbError::InvalidState(
            "cannot pin an archived session; restore it first".to_owned(),
        ));
    }

    match (archived_at, pinned_at) {
        (None, None) => {
            sqlx::query!(
                "DELETE FROM session_organization WHERE session_id = ?",
                session_id.as_str(),
            )
            .execute(&mut *tx)
            .await?;
        }
        (archived_at, pinned_at) => {
            sqlx::query!(
                r#"
                INSERT INTO session_organization (session_id, archived_at, pinned_at, updated_at)
                VALUES (?, ?, ?, ?)
                ON CONFLICT(session_id) DO UPDATE SET
                    archived_at = excluded.archived_at,
                    pinned_at = excluded.pinned_at,
                    updated_at = excluded.updated_at
                "#,
                session_id.as_str(),
                archived_at,
                pinned_at,
                now,
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await?;

    Ok(SessionOrganizationResponse {
        session_id: session_id.clone(),
        archived_at,
        pinned_at,
    })
}

/// Clears `archived_at` when a user message arrived after the archive time.
///
/// Called when the hub ingests a `UserMessage` from a node (or forwards a prompt):
/// an archived session that receives a new prompt becomes active again. The
/// `created_at` check keeps a historical `UserMessage` replayed by
/// `ResyncRequest` from resurrecting an archived session.
///
/// Returns the new organization state when it changed.
pub async fn unarchive_if_message_is_newer(
    pool: &SqlitePool,
    session_id: &SessionId,
    message_created_at: i64,
) -> Result<Option<(Option<i64>, Option<i64>)>, DbError> {
    let archived_at = sqlx::query_scalar!(
        r#"
        SELECT archived_at
          FROM session_organization
         WHERE session_id = ?
        "#,
        session_id.as_str(),
    )
    .fetch_optional(pool)
    .await?
    .flatten();
    let Some(archived_at) = archived_at else {
        return Ok(None);
    };
    if message_created_at <= archived_at {
        return Ok(None);
    }
    sqlx::query!(
        "UPDATE session_organization SET archived_at = NULL, updated_at = ? WHERE session_id = ?",
        now_ms(),
        session_id.as_str(),
    )
    .execute(pool)
    .await?;
    let (archived_at, pinned_at) = get_organization(pool, session_id).await?;
    Ok(Some((archived_at, pinned_at)))
}

/// Removes the organization row of a deleted session.
///
/// `ON DELETE CASCADE` covers physical deletes; tombstones keep the `sessions`
/// row, so the event projection calls this explicitly.
pub async fn delete_organization(pool: &SqlitePool, session_id: &SessionId) -> Result<(), DbError> {
    sqlx::query!(
        "DELETE FROM session_organization WHERE session_id = ?",
        session_id.as_str(),
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Db, Role};
    use fxg_protocol::paths::Paths;

    async fn test_db() -> (Db, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Db::open(&Paths::portable(dir.path(), Role::Hub).db_path(), Role::Hub)
            .await
            .expect("open db");
        (db, dir)
    }

    async fn insert_session(db: &Db, session_id: &str) {
        db.upsert_node(&crate::NodeRecord::new("node-1", "n", "linux", "x86", "0"))
            .await
            .expect("node");
        sqlx::query(
            r#"
            INSERT INTO projects (project_id, name, identity_kind, project_key, created_at, updated_at)
            VALUES ('local:test', 'test', 'local', NULL, 0, 0)
            ON CONFLICT(project_id) DO NOTHING
            "#,
        )
        .execute(db.pool())
        .await
        .expect("project");
        sqlx::query(
            r#"
            INSERT INTO sessions (session_id, project_id, node_id, local_path, agent_id,
                                  title, status, created_at, updated_at)
            VALUES (?, 'local:test', 'node-1', '/tmp', 'test', 't', 'idle', 0, 0)
            "#,
        )
        .bind(session_id)
        .execute(db.pool())
        .await
        .expect("session");
    }

    fn session(id: &str) -> SessionId {
        SessionId::from(id)
    }

    #[tokio::test]
    async fn archive_unpins_and_sparse_row_is_deleted() {
        let (db, _dir) = test_db().await;
        insert_session(&db, "s1").await;

        let pinned = update_organization(
            db.pool(),
            &session("s1"),
            &UpdateSessionOrganizationRequest {
                archived: None,
                pinned: Some(true),
            },
        )
        .await
        .expect("pin");
        assert!(pinned.pinned_at.is_some());
        assert!(pinned.archived_at.is_none());

        let archived = update_organization(
            db.pool(),
            &session("s1"),
            &UpdateSessionOrganizationRequest {
                archived: Some(true),
                pinned: None,
            },
        )
        .await
        .expect("archive");
        assert!(archived.archived_at.is_some());
        assert!(archived.pinned_at.is_none(), "archiving must unpin");

        let restored = update_organization(
            db.pool(),
            &session("s1"),
            &UpdateSessionOrganizationRequest {
                archived: Some(false),
                pinned: None,
            },
        )
        .await
        .expect("restore");
        assert!(restored.archived_at.is_none());
        assert!(restored.pinned_at.is_none());
        let remaining = sqlx::query_scalar!("SELECT COUNT(*) FROM session_organization")
            .fetch_one(db.pool())
            .await
            .expect("count");
        assert_eq!(remaining, 0, "an empty row is removed");
    }

    #[tokio::test]
    async fn rejects_pinning_an_archived_session() {
        let (db, _dir) = test_db().await;
        insert_session(&db, "s1").await;
        update_organization(
            db.pool(),
            &session("s1"),
            &UpdateSessionOrganizationRequest {
                archived: Some(true),
                pinned: None,
            },
        )
        .await
        .expect("archive");

        let err = update_organization(
            db.pool(),
            &session("s1"),
            &UpdateSessionOrganizationRequest {
                archived: None,
                pinned: Some(true),
            },
        )
        .await
        .expect_err("must reject");
        assert!(err.to_string().contains("cannot pin an archived session"));
    }

    #[tokio::test]
    async fn missing_session_is_reported() {
        let (db, _dir) = test_db().await;
        let err = update_organization(
            db.pool(),
            &session("missing"),
            &UpdateSessionOrganizationRequest {
                archived: Some(true),
                pinned: None,
            },
        )
        .await
        .expect_err("must reject");
        assert!(matches!(err, DbError::SessionNotFound(_)));
    }

    #[tokio::test]
    async fn an_empty_request_still_checks_existence() {
        let (db, _dir) = test_db().await;
        let err = update_organization(
            db.pool(),
            &session("missing"),
            &UpdateSessionOrganizationRequest {
                archived: None,
                pinned: None,
            },
        )
        .await
        .expect_err("an empty patch must not invent a session");
        assert!(matches!(err, DbError::SessionNotFound(_)));
    }

    #[tokio::test]
    async fn unarchive_only_when_the_message_is_newer_than_the_archive() {
        let (db, _dir) = test_db().await;
        insert_session(&db, "s1").await;
        update_organization(
            db.pool(),
            &session("s1"),
            &UpdateSessionOrganizationRequest {
                archived: Some(true),
                pinned: None,
            },
        )
        .await
        .expect("archive");
        let (archived_at, _) = get_organization(db.pool(), &session("s1"))
            .await
            .expect("read");
        let archived_at = archived_at.expect("archived");

        // A replayed message from before (or exactly at) the archive time is a
        // `ResyncRequest` artifact and must not resurrect the session.
        assert!(
            unarchive_if_message_is_newer(db.pool(), &session("s1"), archived_at - 1)
                .await
                .expect("older")
                .is_none()
        );
        assert!(
            unarchive_if_message_is_newer(db.pool(), &session("s1"), archived_at)
                .await
                .expect("boundary")
                .is_none()
        );
        assert!(
            unarchive_if_message_is_newer(db.pool(), &session("s1"), archived_at + 1)
                .await
                .expect("newer")
                .is_some()
        );
        assert_eq!(
            get_organization(db.pool(), &session("s1"))
                .await
                .expect("read"),
            (None, None)
        );
    }
}
