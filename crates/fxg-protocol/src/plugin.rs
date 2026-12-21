//! Hub plugin manifest and REST API types.
//!
//! A plugin is installed only on the hub. Its UI is a self-contained HTML
//! document rendered inside a sandboxed iframe (opaque origin) and talks to
//! the host only through the host bridge. The manifest declares what the
//! plugin contributes (`ui` panel and chat blocks, `worker` runtime plus
//! events / hooks) and which hub capabilities it requests. The hub derives
//! the permission list from those declarations, stores the subset the user
//! granted, and enforces it at the API and host bridge.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::PluginId;
use crate::common::RawJson;

/// Plugin API version supported by this hub / host.
pub const PLUGIN_API_VERSION: u32 = 1;

crate::open_string_enum! {
    /// Capability a plugin may request through its manifest declarations.
    pub enum PluginPermission {
        /// Render the plugin's sandboxed UI (panel and/or chat blocks).
        UiPanel => "ui.panel",
        /// Render fenced chat blocks declared in `ui.chat_blocks`.
        UiChatBlock => "ui.chat_block",
        /// Read session summaries through the host bridge / worker API.
        SessionsRead => "sessions.read",
        /// Queue reply text into the session composer.
        ComposerQueue => "composer.queue",
        /// Read and write the plugin's own key-value storage.
        Storage => "storage",
        /// Run the plugin's background script worker in the hub.
        Background => "background",
        /// Subscribe to hub event topics declared in `worker.events`.
        EventsSubscribe => "events.subscribe",
        /// Participate in a hook declared in `worker.hooks`.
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

crate::open_string_enum! {
    /// Session capabilities a plugin may request.
    pub enum PluginSessionCapability {
        /// Read session summaries.
        Read => "read",
    }
}

crate::open_string_enum! {
    /// Composer capabilities a plugin may request.
    pub enum PluginComposerCapability {
        /// Queue reply text into the session composer.
        Queue => "queue",
    }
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

/// One fenced chat block language rendered by a plugin inside assistant
/// messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginChatBlock {
    /// Markdown fence info language (lowercase ASCII letters, digits, `-`, `_`)
    pub language: String,
    /// Optional title shown above the embedded block
    #[serde(default)]
    pub title: String,
}

/// UI contribution declared in the manifest. The HTML entry can serve both
/// the dedicated panel and every declared chat block language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginUi {
    /// Title shown in navigation and as the panel heading.
    pub title: String,
    /// Self-contained HTML file in the plugin root (default `index.html`)
    #[serde(default = "default_plugin_ui_entry")]
    pub entry: String,
    /// Fenced chat block languages this UI renders inside the timeline.
    #[serde(default)]
    pub chat_blocks: Vec<PluginChatBlock>,
}

fn default_plugin_ui_entry() -> String {
    "index.html".to_owned()
}

/// Background script worker declaration (`plugin.json` `worker`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginWorker {
    /// Script runtime kind
    pub runtime: PluginRuntimeKind,
    /// Entry script file in the plugin root (single `.js` file, no path separators)
    pub entry: String,
    /// Hub event topics this worker subscribes to.
    #[serde(default)]
    pub events: Vec<PluginEventTopic>,
    /// Synchronous hooks this worker participates in.
    #[serde(default)]
    pub hooks: Vec<PluginHook>,
}

/// Hub capabilities requested by the plugin's UI and worker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
#[serde(deny_unknown_fields)]
pub struct PluginCapabilities {
    /// Read and write the plugin's private key-value storage.
    #[serde(default)]
    pub storage: bool,
    /// Session capabilities requested by the plugin.
    #[serde(default)]
    pub sessions: Vec<PluginSessionCapability>,
    /// Composer capabilities requested by the plugin.
    #[serde(default)]
    pub composer: Vec<PluginComposerCapability>,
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
    /// Optional sandboxed UI (panel and/or chat blocks).
    #[serde(default)]
    pub ui: Option<PluginUi>,
    /// Optional background script worker.
    #[serde(default)]
    pub worker: Option<PluginWorker>,
    /// Hub capabilities the plugin requests; the user may grant a subset.
    #[serde(default)]
    pub capabilities: PluginCapabilities,
}

impl PluginManifest {
    /// Returns the permissions implied by the manifest declarations.
    ///
    /// The user may grant any subset of these at install or later updates.
    pub fn requested_permissions(&self) -> Vec<PluginPermission> {
        let mut permissions = Vec::new();
        if let Some(ui) = &self.ui {
            permissions.push(PluginPermission::UiPanel);
            if !ui.chat_blocks.is_empty() {
                permissions.push(PluginPermission::UiChatBlock);
            }
        }
        if let Some(worker) = &self.worker {
            permissions.push(PluginPermission::Background);
            if !worker.events.is_empty() {
                permissions.push(PluginPermission::EventsSubscribe);
            }
            if worker.hooks.contains(&PluginHook::PromptBeforeSend) {
                permissions.push(PluginPermission::HooksPromptBeforeSend);
            }
        }
        if self.capabilities.storage {
            permissions.push(PluginPermission::Storage);
        }
        if self
            .capabilities
            .sessions
            .contains(&PluginSessionCapability::Read)
        {
            permissions.push(PluginPermission::SessionsRead);
        }
        if self
            .capabilities
            .composer
            .contains(&PluginComposerCapability::Queue)
        {
            permissions.push(PluginPermission::ComposerQueue);
        }
        permissions
    }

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
        if self.ui.is_none() && self.worker.is_none() {
            return Err("plugin must declare a ui or a worker".to_owned());
        }
        if let Some(ui) = &self.ui {
            if ui.title.trim().is_empty() || ui.title.chars().count() > 100 {
                return Err("plugin ui title must be 1-100 characters".to_owned());
            }
            if !is_valid_plugin_html_entry(&ui.entry) {
                return Err(
                    "ui entry must be a plain .html filename (no path separators, max 128 chars)"
                        .to_owned(),
                );
            }
            for (index, block) in ui.chat_blocks.iter().enumerate() {
                if !is_valid_plugin_chat_language(&block.language) {
                    return Err(format!("invalid chat block language: {}", block.language));
                }
                if ui.chat_blocks[..index]
                    .iter()
                    .any(|previous| previous.language == block.language)
                {
                    return Err(format!("duplicate chat block language: {}", block.language));
                }
                if block.title.chars().count() > 100 {
                    return Err("chat block title must be at most 100 characters".to_owned());
                }
            }
        }
        if let Some(worker) = &self.worker {
            if worker.runtime != PluginRuntimeKind::QuickJs {
                return Err(format!(
                    "unsupported plugin runtime: {}",
                    worker.runtime.as_str()
                ));
            }
            if !is_valid_plugin_script_entry(&worker.entry) {
                return Err(
                    "worker entry must be a plain .js filename (no path separators, max 128 chars)"
                        .to_owned(),
                );
            }
            for (index, topic) in worker.events.iter().enumerate() {
                if topic != &PluginEventTopic::SessionEventAppended {
                    return Err(format!("unsupported event topic: {}", topic.as_str()));
                }
                if worker.events[..index].contains(topic) {
                    return Err(format!("duplicate event topic: {}", topic.as_str()));
                }
            }
            for (index, hook) in worker.hooks.iter().enumerate() {
                if hook != &PluginHook::PromptBeforeSend {
                    return Err(format!("unsupported hook: {}", hook.as_str()));
                }
                if worker.hooks[..index].contains(hook) {
                    return Err(format!("duplicate hook: {}", hook.as_str()));
                }
            }
        }
        for (index, capability) in self.capabilities.sessions.iter().enumerate() {
            if capability != &PluginSessionCapability::Read {
                return Err(format!(
                    "unsupported session capability: {}",
                    capability.as_str()
                ));
            }
            if self.capabilities.sessions[..index].contains(capability) {
                return Err(format!(
                    "duplicate session capability: {}",
                    capability.as_str()
                ));
            }
        }
        for (index, capability) in self.capabilities.composer.iter().enumerate() {
            if capability != &PluginComposerCapability::Queue {
                return Err(format!(
                    "unsupported composer capability: {}",
                    capability.as_str()
                ));
            }
            if self.capabilities.composer[..index].contains(capability) {
                return Err(format!(
                    "duplicate composer capability: {}",
                    capability.as_str()
                ));
            }
        }
        if self
            .capabilities
            .composer
            .contains(&PluginComposerCapability::Queue)
            && self.ui.is_none()
        {
            return Err("composer.queue requires a ui declaration".to_owned());
        }
        Ok(())
    }
}

/// Returns whether a runtime entry is a plain `.js` filename inside the plugin
/// directory (no path traversal).
pub fn is_valid_plugin_script_entry(entry: &str) -> bool {
    is_valid_plugin_plain_entry(entry, ".js")
}

/// Returns whether a UI entry is a plain `.html` filename inside the plugin
/// directory (no path traversal).
pub fn is_valid_plugin_html_entry(entry: &str) -> bool {
    is_valid_plugin_plain_entry(entry, ".html")
}

fn is_valid_plugin_plain_entry(entry: &str, extension: &str) -> bool {
    let Some(stem) = entry.strip_suffix(extension) else {
        return false;
    };
    !stem.is_empty()
        && entry.len() <= 128
        && !stem.starts_with('.')
        && entry
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

/// Returns whether a chat block fence language is valid.
pub fn is_valid_plugin_chat_language(language: &str) -> bool {
    !language.is_empty()
        && language.len() <= 32
        && language.chars().enumerate().all(|(index, ch)| {
            if index == 0 {
                ch.is_ascii_lowercase() || ch.is_ascii_digit()
            } else {
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_')
            }
        })
}

/// Installed plugin summary returned by the hub API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginSummary {
    /// Parsed manifest (declarations that imply the requested permissions)
    pub manifest: PluginManifest,
    /// Permissions derived from the manifest declarations
    pub requested_permissions: Vec<PluginPermission>,
    /// Permissions currently granted by the user (subset of `requested_permissions`)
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

/// `POST /api/v1/plugins/inspect` response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginInspectResponse {
    /// Parsed and validated manifest
    pub manifest: PluginManifest,
    /// Permissions derived from the manifest declarations
    pub requested_permissions: Vec<PluginPermission>,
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

/// `POST /api/v1/plugins/{plugin_id}/rpc` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginRpcRequest {
    /// Handler method name registered with `fxg.rpc.handle` in the worker
    pub method: String,
    /// JSON value passed to the handler
    pub params: RawJson,
}

/// `POST /api/v1/plugins/{plugin_id}/rpc` response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[specta(collect)]
pub struct PluginRpcResponse {
    /// JSON value returned by the worker handler
    pub result: RawJson,
}

/// Maximum size of a plugin's `plugin.json` manifest.
pub const PLUGIN_MANIFEST_MAX_BYTES: usize = 64 * 1024;
/// Maximum size of a plugin's HTML UI entry.
pub const PLUGIN_UI_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Maximum size of a plugin's background script entry.
pub const PLUGIN_SCRIPT_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Maximum size of one serialized plugin storage value.
pub const PLUGIN_KV_VALUE_MAX_BYTES: usize = 64 * 1024;
/// Maximum length of one plugin storage key.
pub const PLUGIN_KV_KEY_MAX_LEN: usize = 64;
/// Maximum serialized size of one RPC request payload.
pub const PLUGIN_RPC_PAYLOAD_MAX_BYTES: usize = 64 * 1024;
/// Maximum serialized size of one RPC result payload.
pub const PLUGIN_RPC_RESULT_MAX_BYTES: usize = 256 * 1024;
/// Maximum length of an RPC method name.
pub const PLUGIN_RPC_METHOD_MAX_LEN: usize = 64;

/// Returns whether a plugin storage key is valid.
pub fn is_valid_plugin_kv_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= PLUGIN_KV_KEY_MAX_LEN
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        && !key.starts_with('.')
}

/// Returns whether a plugin RPC method name is valid.
pub fn is_valid_plugin_rpc_method(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= PLUGIN_RPC_METHOD_MAX_LEN
        && method.chars().enumerate().all(|(index, ch)| {
            if index == 0 {
                ch.is_ascii_alphanumeric()
            } else {
                ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_')
            }
        })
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
            ui: Some(PluginUi {
                title: "Hello".to_owned(),
                entry: "index.html".to_owned(),
                chat_blocks: Vec::new(),
            }),
            worker: None,
            capabilities: PluginCapabilities::default(),
        }
    }

    #[test]
    fn valid_manifest_passes() {
        assert_eq!(manifest().validate(), Ok(()));
        assert_eq!(
            manifest().requested_permissions(),
            vec![PluginPermission::UiPanel]
        );
    }

    #[test]
    fn requested_permissions_are_derived_from_declarations() {
        let mut manifest = manifest();
        manifest.ui.as_mut().expect("ui").chat_blocks = vec![PluginChatBlock {
            language: "ui".to_owned(),
            title: "Cards".to_owned(),
        }];
        manifest.worker = Some(PluginWorker {
            runtime: PluginRuntimeKind::QuickJs,
            entry: "worker.js".to_owned(),
            events: vec![PluginEventTopic::SessionEventAppended],
            hooks: vec![PluginHook::PromptBeforeSend],
        });
        manifest.capabilities = PluginCapabilities {
            storage: true,
            sessions: vec![PluginSessionCapability::Read],
            composer: vec![PluginComposerCapability::Queue],
        };
        assert_eq!(manifest.validate(), Ok(()));
        assert_eq!(
            manifest.requested_permissions(),
            vec![
                PluginPermission::UiPanel,
                PluginPermission::UiChatBlock,
                PluginPermission::Background,
                PluginPermission::EventsSubscribe,
                PluginPermission::HooksPromptBeforeSend,
                PluginPermission::Storage,
                PluginPermission::SessionsRead,
                PluginPermission::ComposerQueue,
            ]
        );
    }

    #[test]
    fn background_worker_manifest_requires_valid_runtime_entries_and_topics() {
        let mut manifest = manifest();
        manifest.ui = None;
        manifest.worker = Some(PluginWorker {
            runtime: PluginRuntimeKind::QuickJs,
            entry: "worker.js".to_owned(),
            events: vec![PluginEventTopic::SessionEventAppended],
            hooks: vec![PluginHook::PromptBeforeSend],
        });
        assert_eq!(manifest.validate(), Ok(()));

        let mut traversal = manifest.clone();
        traversal.worker.as_mut().expect("worker").entry = "../worker.js".to_owned();
        assert!(traversal.validate().is_err());

        let mut unknown_hook = manifest.clone();
        unknown_hook.worker.as_mut().expect("worker").hooks =
            vec![PluginHook::Unknown("danger".to_owned())];
        assert!(unknown_hook.validate().is_err());

        let mut unknown_event = manifest.clone();
        unknown_event.worker.as_mut().expect("worker").events =
            vec![PluginEventTopic::Unknown("secret".to_owned())];
        assert!(unknown_event.validate().is_err());

        let mut duplicate_hook = manifest.clone();
        duplicate_hook.worker.as_mut().expect("worker").hooks =
            vec![PluginHook::PromptBeforeSend, PluginHook::PromptBeforeSend];
        assert!(duplicate_hook.validate().is_err());
    }

    #[test]
    fn rejects_unknown_capabilities_and_unsafe_manifests() {
        let mut unsafe_id = manifest();
        unsafe_id.id = PluginId::new("../evil");
        assert!(unsafe_id.validate().is_err());

        let mut future_api = manifest();
        future_api.api_version = PLUGIN_API_VERSION + 1;
        assert!(future_api.validate().is_err());

        let mut no_contribution = manifest();
        no_contribution.ui = None;
        assert!(no_contribution.validate().is_err());

        let mut traversal_ui = manifest();
        traversal_ui.ui.as_mut().expect("ui").entry = "../index.html".to_owned();
        assert!(traversal_ui.validate().is_err());

        let mut bad_language = manifest();
        bad_language.ui.as_mut().expect("ui").chat_blocks = vec![PluginChatBlock {
            language: "UI".to_owned(),
            title: String::new(),
        }];
        assert!(bad_language.validate().is_err());

        let mut composer_without_ui = manifest();
        composer_without_ui.ui = None;
        composer_without_ui.worker = Some(PluginWorker {
            runtime: PluginRuntimeKind::QuickJs,
            entry: "worker.js".to_owned(),
            events: Vec::new(),
            hooks: Vec::new(),
        });
        composer_without_ui.capabilities.composer = vec![PluginComposerCapability::Queue];
        assert!(composer_without_ui.validate().is_err());

        let mut unknown_capability = manifest();
        unknown_capability.capabilities.sessions =
            vec![PluginSessionCapability::Unknown("write".to_owned())];
        assert!(unknown_capability.validate().is_err());
    }

    #[test]
    fn rejects_legacy_permissions_field() {
        let mut value = serde_json::to_value(manifest()).expect("serialize");
        value
            .as_object_mut()
            .expect("object")
            .insert("permissions".to_owned(), serde_json::json!(["ui.panel"]));
        assert!(serde_json::from_value::<PluginManifest>(value).is_err());
    }

    #[test]
    fn kv_key_and_rpc_method_validation() {
        assert!(is_valid_plugin_kv_key("counter"));
        assert!(is_valid_plugin_kv_key("a.b-c_d"));
        assert!(!is_valid_plugin_kv_key(""));
        assert!(!is_valid_plugin_kv_key(".hidden"));
        assert!(!is_valid_plugin_kv_key("a/b"));
        assert!(!is_valid_plugin_kv_key(&"a".repeat(65)));

        assert!(is_valid_plugin_rpc_method("stats"));
        assert!(is_valid_plugin_rpc_method("card.click-1"));
        assert!(!is_valid_plugin_rpc_method(""));
        assert!(!is_valid_plugin_rpc_method(".hidden"));
        assert!(!is_valid_plugin_rpc_method("a/b"));
        assert!(!is_valid_plugin_rpc_method(&"a".repeat(65)));
    }
}
