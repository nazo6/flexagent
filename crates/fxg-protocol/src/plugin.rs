//! Hub plugin manifest and REST API types.
//!
//! A plugin is installed only on the hub. Its UI is a self-contained
//! `index.html` rendered inside a sandboxed iframe (opaque origin) and talks to
//! the host only through the host bridge. The manifest declares the
//! capabilities the plugin may request; the hub stores which ones the user
//! granted and the host bridge enforces them.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::PluginId;
use crate::common::RawJson;

/// Plugin API version supported by this hub / host.
pub const PLUGIN_API_VERSION: u32 = 1;

crate::open_string_enum! {
    /// Capability a plugin may request in its manifest.
    pub enum PluginPermission {
        /// Render the plugin's self-contained UI panel.
        UiPanel => "ui.panel",
        /// Read session summaries through the host bridge.
        SessionsRead => "sessions.read",
        /// Read and write the plugin's own key-value storage.
        Storage => "storage",
    }
}

/// UI contribution declared in the manifest (one panel per plugin).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginUiContribution {
    /// Title shown in navigation and as the panel heading.
    pub title: String,
}

/// Contents of `plugin.json` (the plugin manifest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    /// Stable plugin identifier (lowercase ASCII, digits, `-`, `_`).
    pub id: PluginId,
    /// Display name
    pub name: String,
    /// Plugin version
    pub version: String,
    /// Plugin API version (`PLUGIN_API_VERSION`)
    pub api_version: u32,
    /// Short description
    #[serde(default)]
    pub description: String,
    /// Capabilities the plugin requests; the user may grant a subset.
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
    /// Optional UI panel contribution (requires `ui.panel` in `permissions`).
    #[serde(default)]
    pub ui: Option<PluginUiContribution>,
}

impl PluginManifest {
    /// Validates manifest invariants that do not need filesystem access.
    pub fn validate(&self) -> Result<(), String> {
        if !self.id.is_valid() {
            return Err(
                "plugin id must be 1-64 lowercase ASCII alphanumerics, '-' or '_'".to_owned(),
            );
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 100 {
            return Err("plugin name must be 1-100 characters".to_owned());
        }
        if self.version.trim().is_empty() || self.version.chars().count() > 64 {
            return Err("plugin version must be 1-64 characters".to_owned());
        }
        if self.api_version != PLUGIN_API_VERSION {
            return Err(format!(
                "unsupported plugin api_version {} (expected {PLUGIN_API_VERSION})",
                self.api_version
            ));
        }
        if self.description.chars().count() > 2000 {
            return Err("plugin description must be at most 2000 characters".to_owned());
        }
        for (index, permission) in self.permissions.iter().enumerate() {
            if self.permissions[..index].contains(permission) {
                return Err(format!("duplicate permission: {}", permission.as_str()));
            }
        }
        if let Some(ui) = &self.ui {
            if ui.title.trim().is_empty() || ui.title.chars().count() > 100 {
                return Err("plugin ui title must be 1-100 characters".to_owned());
            }
            if !self.permissions.contains(&PluginPermission::UiPanel) {
                return Err("manifest ui requires the ui.panel permission".to_owned());
            }
        }
        Ok(())
    }
}

/// Installed plugin summary returned by the hub API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginSummary {
    /// Parsed manifest (includes requested permissions)
    pub manifest: PluginManifest,
    /// Permissions currently granted by the user (subset of `manifest.permissions`)
    pub granted_permissions: Vec<PluginPermission>,
    /// Whether the plugin is enabled
    pub enabled: bool,
    /// Install time (Unix epoch ms)
    pub installed_at: i64,
    /// Last metadata change time (Unix epoch ms)
    pub updated_at: i64,
}

/// `GET /api/v1/plugins` response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginListResponse {
    /// Installed plugins, oldest first
    pub plugins: Vec<PluginSummary>,
}

/// `POST /api/v1/plugins/inspect` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginInspectRequest {
    /// Plugin directory path on the hub machine (`plugin.json` + `index.html`)
    pub path: String,
}

/// `POST /api/v1/plugins/install` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginInstallRequest {
    /// Plugin directory path on the hub machine
    pub path: String,
    /// Permissions the user approved at install time (subset of requested)
    pub granted_permissions: Vec<PluginPermission>,
}

/// `PATCH /api/v1/plugins/{plugin_id}` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginUpdateRequest {
    /// Enable / disable the plugin
    pub enabled: Option<bool>,
    /// Update granted permissions (subset of the manifest's requested permissions)
    pub granted_permissions: Option<Vec<PluginPermission>>,
}

/// `GET /api/v1/plugins/{plugin_id}/kv/{key}` response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginKvGetResponse {
    /// Stored JSON value, or `None` when the key does not exist
    pub value: Option<RawJson>,
}

/// `PUT /api/v1/plugins/{plugin_id}/kv/{key}` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginKvSetRequest {
    /// JSON value to store (must serialize to at most 64 KiB)
    pub value: RawJson,
}

/// Maximum size of a plugin's `plugin.json` manifest.
pub const PLUGIN_MANIFEST_MAX_BYTES: usize = 64 * 1024;
/// Maximum size of a plugin's `index.html` panel.
pub const PLUGIN_UI_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Maximum size of one serialized plugin storage value.
pub const PLUGIN_KV_VALUE_MAX_BYTES: usize = 64 * 1024;
/// Maximum length of one plugin storage key.
pub const PLUGIN_KV_KEY_MAX_LEN: usize = 64;

/// Returns whether a plugin storage key is valid.
pub fn is_valid_plugin_kv_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= PLUGIN_KV_KEY_MAX_LEN
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        && !key.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> PluginManifest {
        PluginManifest {
            id: PluginId::new("hello"),
            name: "Hello".to_owned(),
            version: "0.1.0".to_owned(),
            api_version: PLUGIN_API_VERSION,
            description: String::new(),
            permissions: vec![PluginPermission::UiPanel],
            ui: Some(PluginUiContribution {
                title: "Hello".to_owned(),
            }),
        }
    }

    #[test]
    fn valid_manifest_passes() {
        assert_eq!(manifest().validate(), Ok(()));
    }

    #[test]
    fn ui_requires_ui_panel_permission() {
        let mut manifest = manifest();
        manifest.permissions.clear();
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn rejects_unsafe_ids_and_unknown_api_version() {
        let mut unsafe_id = manifest();
        unsafe_id.id = PluginId::new("../evil");
        assert!(unsafe_id.validate().is_err());

        let mut future_api = manifest();
        future_api.api_version = PLUGIN_API_VERSION + 1;
        assert!(future_api.validate().is_err());
    }

    #[test]
    fn kv_key_validation() {
        assert!(is_valid_plugin_kv_key("counter"));
        assert!(is_valid_plugin_kv_key("a.b-c_d"));
        assert!(!is_valid_plugin_kv_key(""));
        assert!(!is_valid_plugin_kv_key(".hidden"));
        assert!(!is_valid_plugin_kv_key("a/b"));
        assert!(!is_valid_plugin_kv_key(&"a".repeat(65)));
    }
}
