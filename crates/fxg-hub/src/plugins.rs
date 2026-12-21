//! Plugin filesystem boundary: manifest inspection, installation and UI assets.
//!
//! PoC scope: a plugin is a directory containing `plugin.json` and a
//! self-contained `index.html` (no external assets). Only those two files are
//! read and copied, under their size limits, so a plugin directory cannot pull
//! arbitrary files into the hub data directory.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use fxg_protocol::PluginId;
use fxg_protocol::plugin::{
    PLUGIN_MANIFEST_MAX_BYTES, PLUGIN_SCRIPT_MAX_BYTES, PLUGIN_UI_MAX_BYTES, PluginInstallRequest,
    PluginManifest, PluginPermission, PluginUiContribution, is_valid_plugin_script_entry,
};

use crate::error::HubError;

/// Manifest files read from a local plugin directory.
pub(crate) struct InspectedPlugin {
    pub manifest: PluginManifest,
    /// Present when the manifest declares a UI panel.
    pub index_html: Option<String>,
    /// Present when the manifest declares a background runtime.
    pub runtime_script: Option<String>,
}

fn read_limited(path: &Path, max_bytes: usize, label: &str) -> Result<Vec<u8>, HubError> {
    let metadata = fs::metadata(path)
        .map_err(|err| HubError::PluginInvalid(format!("{label} is unreadable: {err}")))?;
    if !metadata.is_file() {
        return Err(HubError::PluginInvalid(format!(
            "{label} is not a regular file"
        )));
    }
    let file = fs::File::open(path)
        .map_err(|err| HubError::PluginInvalid(format!("{label} is unreadable: {err}")))?;
    let mut bytes = Vec::new();
    file.take(u64::try_from(max_bytes).unwrap_or(u64::MAX) + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| HubError::PluginInvalid(format!("{label} is unreadable: {err}")))?;
    if bytes.len() > max_bytes {
        return Err(HubError::PluginInvalid(format!(
            "{label} exceeds {max_bytes} bytes"
        )));
    }
    Ok(bytes)
}

/// Reads and validates `plugin.json` + `index.html` from a local directory.
pub(crate) fn inspect_plugin_dir(path: &str) -> Result<InspectedPlugin, HubError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(HubError::PluginInvalid(
            "plugin directory path is required".to_owned(),
        ));
    }
    let dir = Path::new(trimmed);
    let metadata = fs::metadata(dir)
        .map_err(|err| HubError::PluginInvalid(format!("plugin directory is unreadable: {err}")))?;
    if !metadata.is_dir() {
        return Err(HubError::PluginInvalid(
            "plugin path is not a directory".to_owned(),
        ));
    }

    let manifest_bytes = read_limited(
        &dir.join("plugin.json"),
        PLUGIN_MANIFEST_MAX_BYTES,
        "plugin.json",
    )?;
    let manifest: PluginManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|err| HubError::PluginInvalid(format!("invalid plugin.json: {err}")))?;
    manifest.validate().map_err(HubError::PluginInvalid)?;

    let index_html = if manifest.ui.is_some() {
        let html_bytes = read_limited(&dir.join("index.html"), PLUGIN_UI_MAX_BYTES, "index.html")?;
        let html = String::from_utf8(html_bytes)
            .map_err(|err| HubError::PluginInvalid(format!("index.html must be UTF-8: {err}")))?;
        if html.trim().is_empty() {
            return Err(HubError::PluginInvalid(
                "index.html must not be empty".to_owned(),
            ));
        }
        Some(html)
    } else {
        None
    };

    let runtime_script = if let Some(runtime) = &manifest.runtime {
        if !is_valid_plugin_script_entry(&runtime.entry) {
            return Err(HubError::PluginInvalid(
                "invalid runtime entry filename".to_owned(),
            ));
        }
        let script_bytes = read_limited(
            &dir.join(&runtime.entry),
            PLUGIN_SCRIPT_MAX_BYTES,
            &runtime.entry,
        )?;
        let script = String::from_utf8(script_bytes).map_err(|err| {
            HubError::PluginInvalid(format!("runtime script must be UTF-8: {err}"))
        })?;
        if script.trim().is_empty() {
            return Err(HubError::PluginInvalid(
                "runtime script must not be empty".to_owned(),
            ));
        }
        Some(script)
    } else {
        None
    };

    Ok(InspectedPlugin {
        manifest,
        index_html,
        runtime_script,
    })
}

/// Validates the user-approved permissions against the manifest's request and
/// returns them in manifest order (unknown / unrequested entries are rejected,
/// duplicates are ignored).
pub(crate) fn validate_granted(
    manifest: &PluginManifest,
    granted: &[PluginPermission],
) -> Result<Vec<PluginPermission>, String> {
    for permission in granted {
        if !manifest.permissions.contains(permission) {
            return Err(format!(
                "permission was not requested by the manifest: {}",
                permission.as_str()
            ));
        }
    }
    Ok(manifest
        .permissions
        .iter()
        .filter(|permission| granted.contains(permission))
        .cloned()
        .collect())
}

/// Copies the validated manifest + declared files into `<plugins>/<id>/`.
pub(crate) fn write_installed_plugin(
    plugins_dir: &Path,
    manifest: &PluginManifest,
    index_html: Option<&str>,
    runtime_script: Option<&str>,
) -> Result<PathBuf, HubError> {
    fs::create_dir_all(plugins_dir)?;
    let dir = plugins_dir.join(manifest.id.as_str());
    fs::create_dir(&dir).map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            HubError::PluginInvalid(format!(
                "plugin directory already exists: {}",
                dir.display()
            ))
        } else {
            HubError::Io(err)
        }
    })?;

    let write = || -> Result<(), HubError> {
        let manifest_json = serde_json::to_string_pretty(manifest).map_err(|err| {
            HubError::PluginInvalid(format!("failed to serialize manifest: {err}"))
        })?;
        fs::write(dir.join("plugin.json"), manifest_json)?;
        if let Some(html) = index_html {
            fs::write(dir.join("index.html"), html)?;
        }
        if let (Some(runtime), Some(script)) = (&manifest.runtime, runtime_script) {
            fs::write(dir.join(&runtime.entry), script)?;
        }
        Ok(())
    };
    if let Err(err) = write() {
        if let Err(cleanup_err) = fs::remove_dir_all(&dir) {
            tracing::warn!("failed to clean up plugin directory: {cleanup_err}");
        }
        return Err(err);
    }
    Ok(dir)
}

/// Removes an installed plugin's directory (missing directories are ignored).
pub(crate) fn remove_installed_plugin(plugins_dir: &Path, plugin_id: &PluginId) {
    let dir = plugins_dir.join(plugin_id.as_str());
    if let Err(err) = fs::remove_dir_all(&dir)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(
            plugin_id = plugin_id.as_str(),
            "failed to remove plugin directory: {err}"
        );
    }
}

/// Reads an installed plugin's `index.html`.
pub(crate) fn read_installed_ui(
    plugins_dir: &Path,
    plugin_id: &PluginId,
) -> Result<String, HubError> {
    let path = plugins_dir.join(plugin_id.as_str()).join("index.html");
    let bytes = read_limited(&path, PLUGIN_UI_MAX_BYTES, "index.html")?;
    String::from_utf8(bytes)
        .map_err(|err| HubError::PluginInvalid(format!("index.html must be UTF-8: {err}")))
}

/// Reads an installed plugin's background script entry.
pub(crate) fn read_installed_script(
    plugins_dir: &Path,
    plugin_id: &PluginId,
    entry: &str,
) -> Result<String, HubError> {
    if !is_valid_plugin_script_entry(entry) {
        return Err(HubError::PluginInvalid(
            "invalid runtime entry filename".to_owned(),
        ));
    }
    let path = plugins_dir.join(plugin_id.as_str()).join(entry);
    let bytes = read_limited(&path, PLUGIN_SCRIPT_MAX_BYTES, entry)?;
    String::from_utf8(bytes)
        .map_err(|err| HubError::PluginInvalid(format!("runtime script must be UTF-8: {err}")))
}

/// Validates the install request shape and delegates to the filesystem reader.
pub(crate) fn inspect_install_request(
    request: &PluginInstallRequest,
) -> Result<(InspectedPlugin, Vec<PluginPermission>), HubError> {
    let inspected = inspect_plugin_dir(&request.path)?;
    let granted = validate_granted(&inspected.manifest, &request.granted_permissions)
        .map_err(HubError::PluginInvalid)?;
    Ok((inspected, granted))
}

/// Returns whether a manifest declares a UI panel.
pub(crate) fn has_ui(manifest: &PluginManifest) -> bool {
    manifest
        .ui
        .as_ref()
        .is_some_and(|PluginUiContribution { title }| !title.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_plugin(dir: &Path, manifest: &str, html: &str) {
        fs::create_dir_all(dir).expect("create plugin dir");
        fs::write(dir.join("plugin.json"), manifest).expect("write manifest");
        fs::write(dir.join("index.html"), html).expect("write html");
    }

    #[test]
    fn inspect_accepts_valid_directory_and_rejects_bad_manifests() {
        let root = tempfile::tempdir().expect("tempdir");
        write_plugin(
            &root.path().join("ok"),
            r#"{"id":"hello","name":"Hello","version":"0.1.0","api_version":1,"permissions":["ui.panel"],"ui":{"title":"Hello"}}"#,
            "<!doctype html><html><body>hi</body></html>",
        );
        let inspected =
            inspect_plugin_dir(root.path().join("ok").to_str().expect("path")).expect("valid");
        assert_eq!(inspected.manifest.id.as_str(), "hello");
        assert!(has_ui(&inspected.manifest));

        write_plugin(
            &root.path().join("bad"),
            r#"{"id":"../bad","name":"Bad","version":"1","api_version":1}"#,
            "<html></html>",
        );
        assert!(inspect_plugin_dir(root.path().join("bad").to_str().expect("path")).is_err());
    }

    #[test]
    fn granted_permissions_must_be_requested_and_keep_manifest_order() {
        let manifest = PluginManifest {
            id: PluginId::new("hello"),
            name: "Hello".to_owned(),
            version: "1.0.0".to_owned(),
            api_version: 1,
            description: String::new(),
            permissions: vec![PluginPermission::UiPanel, PluginPermission::Storage],
            ui: Some(PluginUiContribution {
                title: "Hello".to_owned(),
            }),
            runtime: None,
            events: Vec::new(),
            hooks: Vec::new(),
        };
        let granted = validate_granted(
            &manifest,
            &[PluginPermission::Storage, PluginPermission::Storage],
        )
        .expect("valid");
        assert_eq!(granted, vec![PluginPermission::Storage]);
        assert!(validate_granted(&manifest, &[PluginPermission::SessionsRead]).is_err());
    }

    #[test]
    fn inspect_accepts_runtime_only_plugin_and_copies_worker_script() {
        let root = tempfile::tempdir().expect("tempdir");
        let source = root.path().join("worker-only");
        fs::create_dir_all(&source).expect("create plugin dir");
        fs::write(
            source.join("plugin.json"),
            r#"{"id":"worker","name":"Worker","version":"0.1.0","api_version":1,"permissions":["background"],"runtime":{"kind":"quickjs","entry":"worker.js"}}"#,
        )
        .expect("write manifest");
        fs::write(source.join("worker.js"), "fxg.storage.set('ok', true);").expect("write script");

        let inspected = inspect_plugin_dir(source.to_str().expect("path")).expect("valid");
        assert!(inspected.index_html.is_none());
        assert_eq!(
            inspected.runtime_script.as_deref(),
            Some("fxg.storage.set('ok', true);")
        );
        let plugins_dir = root.path().join("plugins");
        let dir = write_installed_plugin(
            &plugins_dir,
            &inspected.manifest,
            inspected.index_html.as_deref(),
            inspected.runtime_script.as_deref(),
        )
        .expect("install files");
        assert!(dir.join("worker.js").is_file());
        assert!(!dir.join("index.html").exists());
        assert_eq!(
            read_installed_script(&plugins_dir, &inspected.manifest.id, "worker.js")
                .expect("read script"),
            "fxg.storage.set('ok', true);"
        );
    }

    #[test]
    fn write_installed_plugin_refuses_to_overwrite_existing_directory() {
        let root = tempfile::tempdir().expect("tempdir");
        let manifest = PluginManifest {
            id: PluginId::new("hello"),
            name: "Hello".to_owned(),
            version: "1.0.0".to_owned(),
            api_version: 1,
            description: String::new(),
            permissions: vec![PluginPermission::UiPanel],
            ui: Some(PluginUiContribution {
                title: "Hello".to_owned(),
            }),
            runtime: None,
            events: Vec::new(),
            hooks: Vec::new(),
        };
        let plugins_dir = root.path().join("plugins");
        let dir = write_installed_plugin(&plugins_dir, &manifest, Some("<html></html>"), None)
            .expect("write");
        assert!(dir.join("plugin.json").is_file());
        assert!(
            write_installed_plugin(&plugins_dir, &manifest, Some("<html></html>"), None).is_err()
        );
    }
}
