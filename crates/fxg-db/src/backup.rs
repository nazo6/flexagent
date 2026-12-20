//! Online SQLite snapshots for user-initiated backups.
//!
//! `VACUUM INTO` produces a consistent copy of a live database (including
//! committed WAL contents) without stopping the node / hub process.

use std::path::Path;

use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

use crate::error::DbError;

/// Writes a consistent snapshot of the SQLite database at `source` to `dest`.
///
/// The destination is replaced if it already exists.
pub async fn snapshot_database(source: &Path, dest: &Path) -> Result<(), DbError> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if dest.exists() {
        std::fs::remove_file(dest)?;
    }
    let options = SqliteConnectOptions::new()
        .filename(source)
        .create_if_missing(false);
    let mut conn = SqliteConnection::connect_with(&options).await?;
    // VACUUM INTO accepts a bound expression; the statement cannot run inside
    // a transaction, so it uses its own connection.
    let result = sqlx::query("VACUUM INTO ?")
        .bind(dest.to_string_lossy().as_ref())
        .execute(&mut conn)
        .await;
    let close = conn.close().await;
    result?;
    close?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn snapshot_is_consistent_and_readable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = dir.path().join("source.db");
        let dest = dir.path().join("nested/backup.db");
        let options = SqliteConnectOptions::new()
            .filename(&source)
            .create_if_missing(true);
        let mut conn = SqliteConnection::connect_with(&options)
            .await
            .expect("connect");
        sqlx::query("CREATE TABLE t (value TEXT NOT NULL)")
            .execute(&mut conn)
            .await
            .expect("create");
        sqlx::query("INSERT INTO t (value) VALUES ('hello')")
            .execute(&mut conn)
            .await
            .expect("insert");
        conn.close().await.expect("close");

        snapshot_database(&source, &dest).await.expect("snapshot");
        assert!(dest.is_file());

        let mut restored = SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(&dest)
                .create_if_missing(false),
        )
        .await
        .expect("open snapshot");
        let value: String = sqlx::query_scalar("SELECT value FROM t")
            .fetch_one(&mut restored)
            .await
            .expect("query");
        assert_eq!(value, "hello");
        restored.close().await.expect("close");
    }
}
