//! Hub plugin registry and private plugin key-value storage (`hub.db` only).
//!
//! Plugins are a hub-owned aggregate: they are never synchronized to nodes.
//! The manifest is stored as JSON and parsed back into the typed
//! [`PluginManifest`] on every read so unknown or corrupt rows fail loudly.

use fxg_protocol::PluginId;
use fxg_protocol::common::RawJson;
use fxg_protocol::plugin::{PluginManifest, PluginPermission, PluginSummary};
use sqlx::SqlitePool;

use crate::error::DbError;

fn decode_manifest(manifest_json: &str) -> Result<PluginManifest, DbError> {
    serde_json::from_str(manifest_json)
        .map_err(|err| DbError::InvalidPayload(format!("plugin manifest: {err}")))
}

fn decode_permissions(granted_permissions_json: &str) -> Result<Vec<PluginPermission>, DbError> {
    serde_json::from_str(granted_permissions_json)
        .map_err(|err| DbError::InvalidPayload(format!("plugin permissions: {err}")))
}

fn summary_from_row(
    manifest_json: &str,
    granted_permissions_json: &str,
    enabled: bool,
    installed_at: i64,
    updated_at: i64,
) -> Result<PluginSummary, DbError> {
    let manifest = decode_manifest(manifest_json)?;
    let requested_permissions = manifest.requested_permissions();
    Ok(PluginSummary {
        manifest,
        requested_permissions,
        granted_permissions: decode_permissions(granted_permissions_json)?,
        enabled,
        installed_at,
        updated_at,
    })
}

/// Lists installed plugins, oldest first.
pub async fn list_plugins(pool: &SqlitePool) -> Result<Vec<PluginSummary>, DbError> {
    let rows = sqlx::query!(
        r#"
        SELECT manifest_json, granted_permissions_json, enabled AS "enabled: bool",
               installed_at, updated_at
          FROM plugins
         ORDER BY installed_at ASC, id ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|row| {
            summary_from_row(
                &row.manifest_json,
                &row.granted_permissions_json,
                row.enabled,
                row.installed_at,
                row.updated_at,
            )
        })
        .collect()
}

/// Loads one installed plugin.
pub async fn installed_plugin(
    pool: &SqlitePool,
    plugin_id: &PluginId,
) -> Result<Option<PluginSummary>, DbError> {
    let row = sqlx::query!(
        r#"
        SELECT manifest_json, granted_permissions_json, enabled AS "enabled: bool",
               installed_at, updated_at
          FROM plugins
         WHERE id = ?
        "#,
        plugin_id.as_str(),
    )
    .fetch_optional(pool)
    .await?;

    row.map(|row| {
        summary_from_row(
            &row.manifest_json,
            &row.granted_permissions_json,
            row.enabled,
            row.installed_at,
            row.updated_at,
        )
    })
    .transpose()
}

/// Inserts a newly installed plugin (enabled by default).
///
/// Returns `DbError::InvalidState` when a plugin with the same ID is already
/// installed, so concurrent installs cannot overwrite an existing plugin.
pub async fn insert_plugin(
    pool: &SqlitePool,
    manifest: &PluginManifest,
    granted_permissions: &[PluginPermission],
    now: i64,
) -> Result<PluginSummary, DbError> {
    let manifest_json = serde_json::to_string(manifest)?;
    let granted_permissions_json = serde_json::to_string(granted_permissions)?;
    let result = sqlx::query!(
        r#"
        INSERT INTO plugins
            (id, manifest_json, granted_permissions_json, enabled, installed_at, updated_at)
        VALUES (?, ?, ?, 1, ?, ?)
        ON CONFLICT(id) DO NOTHING
        "#,
        manifest.id.as_str(),
        manifest_json,
        granted_permissions_json,
        now,
        now,
    )
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::InvalidState(format!(
            "plugin {} is already installed",
            manifest.id
        )));
    }
    Ok(PluginSummary {
        manifest: manifest.clone(),
        requested_permissions: manifest.requested_permissions(),
        granted_permissions: granted_permissions.to_vec(),
        enabled: true,
        installed_at: now,
        updated_at: now,
    })
}

/// Updates the enabled flag and/or granted permissions of an installed plugin.
pub async fn update_plugin(
    pool: &SqlitePool,
    plugin_id: &PluginId,
    enabled: Option<bool>,
    granted_permissions: Option<&[PluginPermission]>,
    now: i64,
) -> Result<Option<PluginSummary>, DbError> {
    let Some(current) = installed_plugin(pool, plugin_id).await? else {
        return Ok(None);
    };
    let enabled = enabled.unwrap_or(current.enabled);
    let granted = match granted_permissions {
        Some(granted) => granted.to_vec(),
        None => current.granted_permissions,
    };
    let granted_permissions_json = serde_json::to_string(&granted)?;
    let result = sqlx::query!(
        r#"
        UPDATE plugins
           SET enabled = ?, granted_permissions_json = ?, updated_at = ?
         WHERE id = ?
        "#,
        enabled,
        granted_permissions_json,
        now,
        plugin_id.as_str(),
    )
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(None);
    }
    Ok(Some(PluginSummary {
        enabled,
        granted_permissions: granted,
        updated_at: now,
        ..current
    }))
}

/// Deletes an installed plugin and its private key-value storage.
///
/// Returns `false` when the plugin was not installed.
pub async fn delete_plugin(pool: &SqlitePool, plugin_id: &PluginId) -> Result<bool, DbError> {
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM plugin_kv WHERE plugin_id = ?",
        plugin_id.as_str()
    )
    .execute(&mut *tx)
    .await?;
    let result = sqlx::query!("DELETE FROM plugins WHERE id = ?", plugin_id.as_str())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result.rows_affected() > 0)
}

/// Reads one private key-value entry of a plugin.
pub async fn get_plugin_kv(
    pool: &SqlitePool,
    plugin_id: &PluginId,
    key: &str,
) -> Result<Option<RawJson>, DbError> {
    let row = sqlx::query!(
        "SELECT value_json FROM plugin_kv WHERE plugin_id = ? AND key = ?",
        plugin_id.as_str(),
        key,
    )
    .fetch_optional(pool)
    .await?;
    row.map(|row| {
        serde_json::from_str::<serde_json::Value>(&row.value_json)
            .map(RawJson::new)
            .map_err(|err| DbError::InvalidPayload(format!("plugin value: {err}")))
    })
    .transpose()
}

/// Upserts one private key-value entry of a plugin.
pub async fn set_plugin_kv(
    pool: &SqlitePool,
    plugin_id: &PluginId,
    key: &str,
    value: &RawJson,
    now: i64,
) -> Result<(), DbError> {
    let value_json = serde_json::to_string(&value.0)?;
    sqlx::query!(
        r#"
        INSERT INTO plugin_kv (plugin_id, key, value_json, updated_at)
        VALUES (?, ?, ?, ?)
        ON CONFLICT(plugin_id, key) DO UPDATE SET
            value_json = excluded.value_json,
            updated_at = excluded.updated_at
        "#,
        plugin_id.as_str(),
        key,
        value_json,
        now,
    )
    .execute(pool)
    .await?;
    Ok(())
}
