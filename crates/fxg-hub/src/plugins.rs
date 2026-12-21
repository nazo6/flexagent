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
    PLUGIN_MANIFEST_MAX_BYTES, PLUGIN_UI_MAX_BYTES, PluginInstallRequest, PluginManifest,
    PluginPermission, PluginUiContribution,
};

use crate::error::HubError;

/// Manifest and panel read from a local plugin directory.
pub(crate) struct InspectedPlugin {
    pub manifest: PluginManifest,
    pub index_html: String,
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

    let html_bytes = read_limited(&dir.join("index.html"), PLUGIN_UI_MAX_BYTES, "index.html")?;
    let index_html = String::from_utf8(html_bytes)
        .map_err(|err| HubError::PluginInvalid(format!("index.html must be UTF-8: {err}")))?;
    if index_html.trim().is_empty() {
        return Err(HubError::PluginInvalid(
            "index.html must not be empty".to_owned(),
        ));
    }
    Ok(InspectedPlugin {
        manifest,
        index_html,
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

/// Copies the validated manifest + panel into `<plugins>/<id>/`.
pub(crate) fn write_installed_plugin(
    plugins_dir: &Path,
    manifest: &PluginManifest,
    index_html: &str,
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
        fs::write(dir.join("index.html"), index_html)?;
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

/// Validates the install request shape and delegates to the filesystem reader.
pub(crate) fn inspect_install_request(
    request: &PluginInstallRequest,
) -> Result<(PluginManifest, String, Vec<PluginPermission>), HubError> {
    let inspected = inspect_plugin_dir(&request.path)?;
    let granted = validate_granted(&inspected.manifest, &request.granted_permissions)
        .map_err(HubError::PluginInvalid)?;
    Ok((inspected.manifest, inspected.index_html, granted))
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
        };
        let plugins_dir = root.path().join("plugins");
        let dir = write_installed_plugin(&plugins_dir, &manifest, "<html></html>").expect("write");
        assert!(dir.join("plugin.json").is_file());
        assert!(write_installed_plugin(&plugins_dir, &manifest, "<html></html>").is_err());
    }
}
