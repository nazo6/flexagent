//! Hub plugin operations (installed only on the hub; backed by `hub.db` and
//! `<data>/hub/plugins`). The manifest is the contract; the hub derives the
//! requested permissions from it, stores the user's granted subset and
//! enforces availability at its API.

use fxg_db::plugins as db_plugins;
use fxg_protocol::PluginId;
use fxg_protocol::common::RawJson;
use fxg_protocol::plugin::{
    PLUGIN_KV_VALUE_MAX_BYTES, PLUGIN_RPC_PAYLOAD_MAX_BYTES, PluginInspectResponse,
    PluginInstallRequest, PluginKvSetRequest, PluginManifest, PluginPermission, PluginRpcRequest,
    PluginRpcResponse, PluginSummary, PluginUpdateRequest, is_valid_plugin_kv_key,
    is_valid_plugin_rpc_method,
};
use fxg_protocol::util::now_ms;

use crate::api::ClientInfo;
use crate::error::HubError;
use crate::plugin_runtime::PluginRpcError;
use crate::plugins as plugin_fs;

use super::HubState;

impl HubState {
    /// Lists installed plugins (hub-owned registry).
    pub async fn list_plugins(&self) -> Result<Vec<PluginSummary>, HubError> {
        Ok(db_plugins::list_plugins(self.db().pool()).await?)
    }

    /// Inspects a local plugin directory without installing it.
    pub async fn inspect_plugin(&self, path: &str) -> Result<PluginInspectResponse, HubError> {
        let manifest = plugin_fs::inspect_plugin_dir(path)?.manifest;
        let requested_permissions = manifest.requested_permissions();
        Ok(PluginInspectResponse {
            manifest,
            requested_permissions,
        })
    }

    /// Installs a plugin from a local directory and records the granted perms.
    pub async fn install_plugin(
        &self,
        request: &PluginInstallRequest,
        client: &ClientInfo,
    ) -> Result<PluginSummary, HubError> {
        let (inspected, granted) = plugin_fs::inspect_install_request(request)?;
        let manifest = inspected.manifest;
        let plugin_id = manifest.id.clone();
        if db_plugins::installed_plugin(self.db().pool(), &plugin_id)
            .await?
            .is_some()
        {
            return Err(HubError::PluginInvalid(format!(
                "plugin {} is already installed",
                plugin_id.as_str()
            )));
        }
        self.ensure_chat_block_languages_available(&manifest)
            .await?;
        let dir = plugin_fs::write_installed_plugin(
            &self.options().paths.plugins_dir(),
            &manifest,
            inspected.ui_html.as_deref(),
            inspected.worker_script.as_deref(),
        )?;
        let summary = match db_plugins::insert_plugin(
            self.db().pool(),
            &manifest,
            &granted,
            now_ms(),
        )
        .await
        {
            Ok(summary) => summary,
            Err(err) => {
                if let Err(cleanup_err) = std::fs::remove_dir_all(&dir) {
                    tracing::warn!("failed to clean up plugin directory: {cleanup_err}");
                }
                return Err(err.into());
            }
        };
        self.plugin_runtime().sync_plugin(&summary);
        self.record_audit(
            fxg_db::audit::actions::PLUGIN_MANAGE,
            client,
            None,
            serde_json::json!({
                "op": "install",
                "plugin_id": plugin_id.as_str(),
                "permissions": granted.iter().map(PluginPermission::as_str).collect::<Vec<_>>(),
            }),
        )
        .await;
        Ok(summary)
    }

    /// Enables / disables a plugin and updates the granted permission subset.
    pub async fn update_plugin(
        &self,
        plugin_id: &PluginId,
        request: &PluginUpdateRequest,
        client: &ClientInfo,
    ) -> Result<PluginSummary, HubError> {
        let existing = db_plugins::installed_plugin(self.db().pool(), plugin_id)
            .await?
            .ok_or_else(|| {
                HubError::PluginNotFound(format!("plugin {} is not installed", plugin_id.as_str()))
            })?;
        let granted = match &request.granted_permissions {
            Some(requested) => plugin_fs::validate_granted(&existing.manifest, requested)
                .map_err(HubError::PluginInvalid)?,
            None => existing.granted_permissions.clone(),
        };
        let updated = db_plugins::update_plugin(
            self.db().pool(),
            plugin_id,
            request.enabled,
            Some(&granted),
            now_ms(),
        )
        .await?
        .ok_or_else(|| {
            HubError::PluginNotFound(format!("plugin {} is not installed", plugin_id.as_str()))
        })?;
        self.plugin_runtime().sync_plugin(&updated);
        self.record_audit(
            fxg_db::audit::actions::PLUGIN_MANAGE,
            client,
            None,
            serde_json::json!({
                "op": "update",
                "plugin_id": plugin_id.as_str(),
                "enabled": updated.enabled,
                "permissions": updated.granted_permissions.iter().map(PluginPermission::as_str).collect::<Vec<_>>(),
            }),
        )
        .await;
        Ok(updated)
    }

    /// Uninstalls a plugin and removes its directory and private storage.
    pub async fn delete_plugin(
        &self,
        plugin_id: &PluginId,
        client: &ClientInfo,
    ) -> Result<(), HubError> {
        if !db_plugins::delete_plugin(self.db().pool(), plugin_id).await? {
            return Err(HubError::PluginNotFound(format!(
                "plugin {} is not installed",
                plugin_id.as_str()
            )));
        }
        self.plugin_runtime().stop_plugin(plugin_id.as_str());
        plugin_fs::remove_installed_plugin(&self.options().paths.plugins_dir(), plugin_id);
        self.record_audit(
            fxg_db::audit::actions::PLUGIN_MANAGE,
            client,
            None,
            serde_json::json!({ "op": "uninstall", "plugin_id": plugin_id.as_str() }),
        )
        .await;
        Ok(())
    }

    /// Returns the installed UI HTML when the plugin is enabled, declares a
    /// UI, and grants either `ui.panel` or `ui.chat_block` (when it declares
    /// chat blocks).
    pub async fn plugin_ui_html(&self, plugin_id: &PluginId) -> Result<String, HubError> {
        let plugin = self.plugin_for_ui(plugin_id).await?;
        let Some(ui) = plugin.manifest.ui.as_ref() else {
            return Err(HubError::PluginNotFound(format!(
                "plugin {} has no UI",
                plugin_id.as_str()
            )));
        };
        let can_panel = plugin
            .granted_permissions
            .contains(&PluginPermission::UiPanel);
        let can_chat_block = plugin
            .granted_permissions
            .contains(&PluginPermission::UiChatBlock)
            && !ui.chat_blocks.is_empty();
        if !can_panel && !can_chat_block {
            return Err(HubError::PluginForbidden(format!(
                "ui is not granted to plugin {}",
                plugin_id.as_str()
            )));
        }
        plugin_fs::read_installed_ui(&self.options().paths.plugins_dir(), plugin_id, &ui.entry)
    }

    /// Calls a worker-registered RPC handler (`fxg.rpc.handle`).
    pub async fn plugin_rpc(
        &self,
        plugin_id: &PluginId,
        request: &PluginRpcRequest,
    ) -> Result<PluginRpcResponse, HubError> {
        let plugin = self
            .require_plugin_permission(plugin_id, PluginPermission::Background)
            .await?;
        if plugin.manifest.worker.is_none() {
            return Err(HubError::PluginNotFound(format!(
                "plugin {} has no worker",
                plugin_id.as_str()
            )));
        }
        if !is_valid_plugin_rpc_method(&request.method) {
            return Err(HubError::PluginInvalid(
                "invalid plugin RPC method name".to_owned(),
            ));
        }
        let params_json = serde_json::to_string(&request.params.0).map_err(|err| {
            HubError::PluginInvalid(format!("failed to serialize RPC params: {err}"))
        })?;
        if params_json.len() > PLUGIN_RPC_PAYLOAD_MAX_BYTES {
            return Err(HubError::PluginInvalid(format!(
                "RPC params exceed {PLUGIN_RPC_PAYLOAD_MAX_BYTES} bytes"
            )));
        }
        let result_json = self
            .plugin_runtime()
            .call_plugin_rpc(plugin_id.as_str(), &request.method, params_json)
            .await
            .map_err(|err| match err {
                PluginRpcError::NotRunning => HubError::PluginNotFound(format!(
                    "plugin {} worker is not running",
                    plugin_id.as_str()
                )),
                PluginRpcError::TimedOut => {
                    HubError::PluginRpc(format!("plugin {} RPC timed out", plugin_id.as_str()))
                }
                PluginRpcError::Failed(message) => HubError::PluginRpc(message),
            })?;
        let value: serde_json::Value = serde_json::from_str(&result_json)
            .map_err(|err| HubError::PluginRpc(format!("invalid RPC result JSON: {err}")))?;
        Ok(PluginRpcResponse {
            result: RawJson::new(value),
        })
    }

    /// Reads one private storage value through the plugin's KV API.
    pub async fn plugin_kv_get(
        &self,
        plugin_id: &PluginId,
        key: &str,
    ) -> Result<Option<RawJson>, HubError> {
        self.require_plugin_permission(plugin_id, PluginPermission::Storage)
            .await?;
        if !is_valid_plugin_kv_key(key) {
            return Err(HubError::PluginInvalid(
                "invalid plugin storage key".to_owned(),
            ));
        }
        Ok(db_plugins::get_plugin_kv(self.db().pool(), plugin_id, key).await?)
    }

    /// Writes one private storage value through the plugin's KV API.
    pub async fn plugin_kv_set(
        &self,
        plugin_id: &PluginId,
        key: &str,
        request: &PluginKvSetRequest,
    ) -> Result<(), HubError> {
        self.require_plugin_permission(plugin_id, PluginPermission::Storage)
            .await?;
        if !is_valid_plugin_kv_key(key) {
            return Err(HubError::PluginInvalid(
                "invalid plugin storage key".to_owned(),
            ));
        }
        let serialized_len = serde_json::to_string(&request.value.0)
            .map_err(|err| HubError::PluginInvalid(format!("invalid plugin storage value: {err}")))?
            .len();
        if serialized_len > PLUGIN_KV_VALUE_MAX_BYTES {
            return Err(HubError::PluginInvalid(format!(
                "plugin storage value exceeds {PLUGIN_KV_VALUE_MAX_BYTES} bytes"
            )));
        }
        db_plugins::set_plugin_kv(self.db().pool(), plugin_id, key, &request.value, now_ms())
            .await?;
        Ok(())
    }

    async fn ensure_chat_block_languages_available(
        &self,
        manifest: &PluginManifest,
    ) -> Result<(), HubError> {
        let Some(ui) = manifest.ui.as_ref() else {
            return Ok(());
        };
        if ui.chat_blocks.is_empty() {
            return Ok(());
        }
        let existing = db_plugins::list_plugins(self.db().pool()).await?;
        for plugin in existing {
            let Some(existing_ui) = plugin.manifest.ui.as_ref() else {
                continue;
            };
            for block in &ui.chat_blocks {
                if existing_ui
                    .chat_blocks
                    .iter()
                    .any(|existing| existing.language == block.language)
                {
                    return Err(HubError::PluginInvalid(format!(
                        "chat block language {} is already provided by plugin {}",
                        block.language,
                        plugin.manifest.id.as_str()
                    )));
                }
            }
        }
        Ok(())
    }

    async fn plugin_for_ui(&self, plugin_id: &PluginId) -> Result<PluginSummary, HubError> {
        let plugin = db_plugins::installed_plugin(self.db().pool(), plugin_id)
            .await?
            .ok_or_else(|| {
                HubError::PluginNotFound(format!("plugin {} is not installed", plugin_id.as_str()))
            })?;
        if !plugin.enabled {
            return Err(HubError::PluginNotFound(format!(
                "plugin {} is disabled",
                plugin_id.as_str()
            )));
        }
        Ok(plugin)
    }

    async fn require_plugin_permission(
        &self,
        plugin_id: &PluginId,
        permission: PluginPermission,
    ) -> Result<PluginSummary, HubError> {
        let plugin = self.plugin_for_ui(plugin_id).await?;
        if !plugin.granted_permissions.contains(&permission) {
            return Err(HubError::PluginForbidden(format!(
                "{} is not granted to plugin {}",
                permission.as_str(),
                plugin_id.as_str()
            )));
        }
        Ok(plugin)
    }
}
