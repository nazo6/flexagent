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
        /// Read session summaries through the host bridge / worker API.
        SessionsRead => "sessions.read",
        /// Read and write the plugin's own key-value storage.
        Storage => "storage",
        /// Run the plugin's background script worker in the hub.
        Background => "background",
        /// Subscribe to hub event topics declared in the manifest.
        EventsSubscribe => "events.subscribe",
        /// Participate in the prompt-before-send hook declared in the manifest.
        HooksPromptBeforeSend => "hooks.prompt.before_send",
    }
}

crate::open_string_enum! {
    /// Runtime executing a background plugin script.
    pub enum PluginRuntimeKind {
        /// Embedded QuickJS worker (`rquickjs`).
        QuickJs => "quickjs",
    }
}

/// Background script runtime declaration (`plugin.json` `runtime`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginRuntime {
    /// Script runtime kind
    pub kind: PluginRuntimeKind,
    /// Entry script file in the plugin root (single `.js` file, no path separators)
    pub entry: String,
}

crate::open_string_enum! {
    /// Hub event topic a background plugin may subscribe to.
    pub enum PluginEventTopic {
        /// A persisted session event was applied to `hub.db`.
        SessionEventAppended => "session.event_appended",
    }
}

crate::open_string_enum! {
    /// Synchronous hub hook a background plugin may participate in.
    pub enum PluginHook {
        /// Called before a prompt is relayed to its node; may deny the prompt.
        PromptBeforeSend => "prompt.before_send",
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
    /// Optional background script runtime (requires `background` + worker file).
    #[serde(default)]
    pub runtime: Option<PluginRuntime>,
    /// Hub event topics this plugin subscribes to (`events.subscribe`).
    #[serde(default)]
    pub events: Vec<PluginEventTopic>,
    /// Synchronous hooks this plugin participates in.
    #[serde(default)]
    pub hooks: Vec<PluginHook>,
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
        if self.ui.is_none() && self.runtime.is_none() {
            return Err("plugin must declare a ui panel or a background runtime".to_owned());
        }
        if let Some(runtime) = &self.runtime {
            if runtime.kind != PluginRuntimeKind::QuickJs {
                return Err(format!(
                    "unsupported plugin runtime: {}",
                    runtime.kind.as_str()
                ));
            }
            if !is_valid_plugin_script_entry(&runtime.entry) {
                return Err(
                    "runtime entry must be a plain .js filename (no path separators, max 128 chars)"
                        .to_owned(),
                );
            }
            if !self.permissions.contains(&PluginPermission::Background) {
                return Err("manifest runtime requires the background permission".to_owned());
            }
        }
        if !self.events.is_empty() {
            if !self
                .permissions
                .contains(&PluginPermission::EventsSubscribe)
            {
                return Err("manifest events require the events.subscribe permission".to_owned());
            }
            for (index, topic) in self.events.iter().enumerate() {
                if topic != &PluginEventTopic::SessionEventAppended {
                    return Err(format!("unsupported event topic: {}", topic.as_str()));
                }
                if self.events[..index].contains(topic) {
                    return Err(format!("duplicate event topic: {}", topic.as_str()));
                }
            }
        }
        if self.events.is_empty()
            && self
                .permissions
                .contains(&PluginPermission::EventsSubscribe)
        {
            return Err("events.subscribe requires at least one entry in events".to_owned());
        }
        if !self.hooks.is_empty() {
            if !self
                .permissions
                .contains(&PluginPermission::HooksPromptBeforeSend)
            {
                return Err(
                    "manifest hooks require the hooks.prompt.before_send permission".to_owned(),
                );
            }
            for (index, hook) in self.hooks.iter().enumerate() {
                if hook != &PluginHook::PromptBeforeSend {
                    return Err(format!("unsupported hook: {}", hook.as_str()));
                }
                if self.hooks[..index].contains(hook) {
                    return Err(format!("duplicate hook: {}", hook.as_str()));
                }
            }
        }
        if self.hooks.is_empty()
            && self
                .permissions
                .contains(&PluginPermission::HooksPromptBeforeSend)
        {
            return Err("hooks.prompt.before_send requires at least one entry in hooks".to_owned());
        }
        Ok(())
    }
}

/// Returns whether a runtime entry is a plain `.js` filename inside the plugin
/// directory (no path traversal).
pub fn is_valid_plugin_script_entry(entry: &str) -> bool {
    !entry.is_empty()
        && entry.len() <= 128
        && entry.ends_with(".js")
        && entry != ".js"
        && entry
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        && !entry.starts_with('.')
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
    /// Plugin directory path on the hub machine (`plugin.json` plus declared files)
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
/// Maximum size of a plugin's background script entry.
pub const PLUGIN_SCRIPT_MAX_BYTES: usize = 2 * 1024 * 1024;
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
            runtime: None,
            events: Vec::new(),
            hooks: Vec::new(),
        }
    }

    #[test]
    fn background_manifest_requires_declared_runtime_permissions_and_entries() {
        let mut manifest = manifest();
        manifest.ui = None;
        manifest.permissions = vec![
            PluginPermission::Background,
            PluginPermission::EventsSubscribe,
            PluginPermission::HooksPromptBeforeSend,
        ];
        manifest.runtime = Some(PluginRuntime {
            kind: PluginRuntimeKind::QuickJs,
            entry: "worker.js".to_owned(),
        });
        manifest.events = vec![PluginEventTopic::SessionEventAppended];
        manifest.hooks = vec![PluginHook::PromptBeforeSend];
        assert_eq!(manifest.validate(), Ok(()));

        let mut missing_background = manifest.clone();
        missing_background
            .permissions
            .retain(|permission| permission != &PluginPermission::Background);
        assert!(missing_background.validate().is_err());

        let mut traversal = manifest.clone();
        traversal.runtime = Some(PluginRuntime {
            kind: PluginRuntimeKind::QuickJs,
            entry: "../worker.js".to_owned(),
        });
        assert!(traversal.validate().is_err());

        let mut unknown_hook = manifest.clone();
        unknown_hook.hooks = vec![PluginHook::Unknown("danger".to_owned())];
        assert!(unknown_hook.validate().is_err());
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
