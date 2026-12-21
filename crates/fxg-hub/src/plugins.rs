//! Plugin filesystem boundary: manifest inspection, installation and declared
//! UI / worker assets.
//!
//! PoC scope: a plugin is a directory containing `plugin.json` plus the
//! manifest-declared HTML entry (`ui.entry`) and/or QuickJS worker entry
//! (`worker.entry`). Only those declared files are read and copied, under
//! their size limits, so a plugin directory cannot pull arbitrary files into
//! the hub data directory.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use fxg_protocol::PluginId;
use fxg_protocol::plugin::{
    PLUGIN_MANIFEST_MAX_BYTES, PLUGIN_SCRIPT_MAX_BYTES, PLUGIN_UI_MAX_BYTES, PluginInstallRequest,
    PluginManifest, PluginPermission, is_valid_plugin_html_entry, is_valid_plugin_script_entry,
};

use crate::error::HubError;

/// Manifest files read from a local plugin directory.
pub(crate) struct InspectedPlugin {
    pub manifest: PluginManifest,
    /// Present when the manifest declares a UI (`ui.entry`).
    pub ui_html: Option<String>,
    /// Present when the manifest declares a background worker (`worker.entry`).
    pub worker_script: Option<String>,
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

fn read_utf8_file(
    dir: &Path,
    entry: &str,
    max_bytes: usize,
    label: &str,
) -> Result<String, HubError> {
    let bytes = read_limited(&dir.join(entry), max_bytes, entry)?;
    let text = String::from_utf8(bytes)
        .map_err(|err| HubError::PluginInvalid(format!("{label} must be UTF-8: {err}")))?;
    if text.trim().is_empty() {
        return Err(HubError::PluginInvalid(format!(
            "{label} must not be empty"
        )));
    }
    Ok(text)
}

/// Reads and validates `plugin.json` plus the declared UI / worker files from
/// a local directory.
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

    let ui_html = match &manifest.ui {
        Some(ui) => {
            if !is_valid_plugin_html_entry(&ui.entry) {
                return Err(HubError::PluginInvalid(
                    "invalid ui entry filename".to_owned(),
                ));
            }
            Some(read_utf8_file(
                dir,
                &ui.entry,
                PLUGIN_UI_MAX_BYTES,
                "ui entry",
            )?)
        }
        None => None,
    };

    let worker_script = match &manifest.worker {
        Some(worker) => {
            if !is_valid_plugin_script_entry(&worker.entry) {
                return Err(HubError::PluginInvalid(
                    "invalid worker entry filename".to_owned(),
                ));
            }
            Some(read_utf8_file(
                dir,
                &worker.entry,
                PLUGIN_SCRIPT_MAX_BYTES,
                "worker entry",
            )?)
        }
        None => None,
    };

    Ok(InspectedPlugin {
        manifest,
        ui_html,
        worker_script,
    })
}

/// Validates the user-approved permissions against the manifest's derived
/// request and returns them in manifest order (unknown / unrequested entries
/// are rejected, duplicates are ignored).
pub(crate) fn validate_granted(
    manifest: &PluginManifest,
    granted: &[PluginPermission],
) -> Result<Vec<PluginPermission>, String> {
    let requested = manifest.requested_permissions();
    for permission in granted {
        if !requested.contains(permission) {
            return Err(format!(
                "permission was not requested by the manifest: {}",
                permission.as_str()
            ));
        }
    }
    Ok(requested
        .iter()
        .filter(|permission| granted.contains(permission))
        .cloned()
        .collect())
}

/// Copies the validated manifest + declared files into `<plugins>/<id>/`.
pub(crate) fn write_installed_plugin(
    plugins_dir: &Path,
    manifest: &PluginManifest,
    ui_html: Option<&str>,
    worker_script: Option<&str>,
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
        if let (Some(ui), Some(html)) = (&manifest.ui, ui_html) {
            fs::write(dir.join(&ui.entry), html)?;
        }
        if let (Some(worker), Some(script)) = (&manifest.worker, worker_script) {
            fs::write(dir.join(&worker.entry), script)?;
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

/// Reads an installed plugin's UI HTML entry.
pub(crate) fn read_installed_ui(
    plugins_dir: &Path,
    plugin_id: &PluginId,
    entry: &str,
) -> Result<String, HubError> {
    if !is_valid_plugin_html_entry(entry) {
        return Err(HubError::PluginInvalid(
            "invalid ui entry filename".to_owned(),
        ));
    }
    let path = plugins_dir.join(plugin_id.as_str()).join(entry);
    let bytes = read_limited(&path, PLUGIN_UI_MAX_BYTES, entry)?;
    String::from_utf8(bytes)
        .map_err(|err| HubError::PluginInvalid(format!("ui entry must be UTF-8: {err}")))
}

/// Reads an installed plugin's background script entry.
pub(crate) fn read_installed_script(
    plugins_dir: &Path,
    plugin_id: &PluginId,
    entry: &str,
) -> Result<String, HubError> {
    if !is_valid_plugin_script_entry(entry) {
        return Err(HubError::PluginInvalid(
            "invalid worker entry filename".to_owned(),
        ));
    }
    let path = plugins_dir.join(plugin_id.as_str()).join(entry);
    let bytes = read_limited(&path, PLUGIN_SCRIPT_MAX_BYTES, entry)?;
    String::from_utf8(bytes)
        .map_err(|err| HubError::PluginInvalid(format!("worker entry must be UTF-8: {err}")))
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

#[cfg(test)]
mod tests {
    use super::*;
    use fxg_protocol::plugin::{PluginCapabilities, PluginUi};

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
            r#"{"id":"hello","name":"Hello","version":"0.1.0","api_version":1,"ui":{"title":"Hello"}}"#,
            "<!doctype html><html><body>hi</body></html>",
        );
        let inspected =
            inspect_plugin_dir(root.path().join("ok").to_str().expect("path")).expect("valid");
        assert_eq!(inspected.manifest.id.as_str(), "hello");
        assert_eq!(
            inspected.manifest.ui.as_ref().expect("ui").entry,
            "index.html"
        );
        assert!(inspected.ui_html.is_some());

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
            ui: Some(PluginUi {
                title: "Hello".to_owned(),
                entry: "index.html".to_owned(),
                chat_blocks: Vec::new(),
            }),
            worker: None,
            capabilities: PluginCapabilities {
                storage: true,
                sessions: Vec::new(),
                composer: Vec::new(),
            },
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
    fn inspect_accepts_worker_only_plugin_and_copies_declared_entries() {
        let root = tempfile::tempdir().expect("tempdir");
        let source = root.path().join("worker-only");
        fs::create_dir_all(&source).expect("create plugin dir");
        fs::write(
            source.join("plugin.json"),
            r#"{"id":"worker","name":"Worker","version":"0.1.0","api_version":1,"worker":{"runtime":"quickjs","entry":"main.js"}}"#,
        )
        .expect("write manifest");
        fs::write(source.join("main.js"), "fxg.storage.set('ok', true);").expect("write script");

        let inspected = inspect_plugin_dir(source.to_str().expect("path")).expect("valid");
        assert!(inspected.ui_html.is_none());
        assert_eq!(
            inspected.worker_script.as_deref(),
            Some("fxg.storage.set('ok', true);")
        );
        let plugins_dir = root.path().join("plugins");
        let dir = write_installed_plugin(
            &plugins_dir,
            &inspected.manifest,
            inspected.ui_html.as_deref(),
            inspected.worker_script.as_deref(),
        )
        .expect("install files");
        assert!(dir.join("main.js").is_file());
        assert!(!dir.join("worker.js").exists());
        assert!(!dir.join("index.html").exists());
        assert_eq!(
            read_installed_script(&plugins_dir, &inspected.manifest.id, "main.js")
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
            ui: Some(PluginUi {
                title: "Hello".to_owned(),
                entry: "index.html".to_owned(),
                chat_blocks: Vec::new(),
            }),
            worker: None,
            capabilities: PluginCapabilities::default(),
        };
        let plugins_dir = root.path().join("plugins");
        let dir = write_installed_plugin(&plugins_dir, &manifest, Some("<html></html>"), None)
            .expect("write");
        assert!(dir.join("plugin.json").is_file());
        assert!(dir.join("index.html").is_file());
        assert!(
            write_installed_plugin(&plugins_dir, &manifest, Some("<html></html>"), None).is_err()
        );
    }
}
