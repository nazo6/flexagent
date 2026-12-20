//! `fxg backup` / `fxg restore` operational data snapshots.
//!
//! A backup contains both roles' SQLite snapshots, bootstrap configuration,
//! access / pairing tokens, secrets, the VAPID key pair and shared draft blobs.
//! Git worktrees, logs, caches and runtime address files are intentionally not
//! included.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use fxg_protocol::paths::{Paths, Role};
use usage::Args;

/// `fxg backup <dir>`
#[derive(Debug, Args)]
pub struct BackupArgs {
    /// Destination directory (must not exist or must be empty)
    dir: PathBuf,
}

/// `fxg restore <dir>`
#[derive(Debug, Args)]
pub struct RestoreArgs {
    /// Backup directory created by `fxg backup`
    dir: PathBuf,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct BackupManifest {
    format: u32,
    version: String,
    created_at_ms: i64,
    roles: Vec<String>,
}

const BACKUP_FORMAT: u32 = 1;

fn create_private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("create {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("chmod {}", path.display()))?;
    }
    Ok(())
}

fn restrict_file(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .with_context(|| format!("chmod {}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn copy_file(source: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        create_private_dir(parent)?;
    }
    fs::copy(source, dest)
        .with_context(|| format!("copy {} -> {}", source.display(), dest.display()))?;
    restrict_file(dest)?;
    Ok(())
}

fn copy_dir(source: &Path, dest: &Path) -> Result<()> {
    if source.is_dir() {
        create_private_dir(dest)?;
        for entry in fs::read_dir(source).with_context(|| format!("read {}", source.display()))? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let target = dest.join(entry.file_name());
            if file_type.is_dir() {
                copy_dir(&entry.path(), &target)?;
            } else if file_type.is_file() {
                copy_file(&entry.path(), &target)?;
            }
        }
    }
    Ok(())
}

fn clear_dir(path: &Path) -> Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path).with_context(|| format!("remove {}", path.display()))?;
    }
    Ok(())
}

fn role_files(paths: &Paths) -> Vec<(&'static str, PathBuf)> {
    let mut files = vec![
        ("auth_token", paths.auth_token_path()),
        (paths.role().db_file_name(), paths.db_path()),
    ];
    if paths.role() == Role::Node {
        files.push(("node_token", paths.node_token_path()));
    } else {
        files.push(("vapid.json", paths.vapid_path()));
    }
    files
}

async fn backup_role(paths: &Paths, dest: &Path) -> Result<()> {
    create_private_dir(dest)?;
    let role = paths.role();
    let db = paths.db_path();
    if db.is_file() {
        let dest_db = dest.join(role.db_file_name());
        fxg_db::backup::snapshot_database(&db, &dest_db)
            .await
            .with_context(|| format!("snapshot {}", db.display()))?;
        restrict_file(&dest_db)?;
    }
    if paths.config_path().is_file() {
        copy_file(&paths.config_path(), &dest.join(role.config_file_name()))?;
    }
    for (name, source) in role_files(paths) {
        if name == role.db_file_name() {
            continue;
        }
        if source.is_file() {
            copy_file(&source, &dest.join(name))?;
        }
    }
    let secrets = paths.secrets_dir();
    if secrets.is_dir() {
        copy_dir(&secrets, &dest.join("secrets"))?;
    }
    if role == Role::Hub {
        let blobs = paths.drafts_blobs_dir();
        if blobs.is_dir() {
            copy_dir(&blobs, &dest.join("drafts/blobs"))?;
        }
    }
    Ok(())
}

async fn restore_role(paths: &Paths, source: &Path) -> Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    let role = paths.role();
    create_private_dir(&paths.data_dir())?;

    let db_backup = source.join(role.db_file_name());
    if db_backup.is_file() {
        let target = paths.db_path();
        if let Some(parent) = target.parent() {
            create_private_dir(parent)?;
        }
        for suffix in ["-wal", "-shm"] {
            let sidecar = PathBuf::from(format!("{}{suffix}", target.display()));
            if sidecar.exists() {
                fs::remove_file(&sidecar)
                    .with_context(|| format!("remove {}", sidecar.display()))?;
            }
        }
        fs::copy(&db_backup, &target).with_context(|| format!("restore {}", target.display()))?;
        restrict_file(&target)?;
    }

    let config_backup = source.join(role.config_file_name());
    let config_target = paths.config_path();
    match_backup_file(&config_backup, &config_target)?;

    for (name, target) in role_files(paths) {
        if name == role.db_file_name() {
            continue;
        }
        match_backup_file(&source.join(name), &target)?;
    }

    let secrets_backup = source.join("secrets");
    clear_dir(&paths.secrets_dir())?;
    if secrets_backup.is_dir() {
        copy_dir(&secrets_backup, &paths.secrets_dir())?;
    }

    if role == Role::Hub {
        let blobs_backup = source.join("drafts/blobs");
        clear_dir(&paths.drafts_blobs_dir())?;
        if blobs_backup.is_dir() {
            copy_dir(&blobs_backup, &paths.drafts_blobs_dir())?;
        }
    }
    Ok(())
}

fn match_backup_file(backup: &Path, target: &Path) -> Result<()> {
    if backup.is_file() {
        copy_file(backup, target)?;
    } else if target.is_file() {
        fs::remove_file(target).with_context(|| format!("remove {}", target.display()))?;
    }
    Ok(())
}

fn ensure_processes_stopped() -> Result<()> {
    for role in [Role::Node, Role::Hub] {
        let paths = Paths::resolve(&fxg_protocol::config::process_env, role);
        let addr = paths.addr_path();
        if addr.is_file() {
            bail!(
                "{role} appears to be running ({}); stop it with `fxg {role} stop` first",
                addr.display()
            );
        }
    }
    Ok(())
}

impl usage::RunAsync for BackupArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let env = fxg_protocol::config::process_env;
        let dest = self.dir;
        if dest.exists() {
            if !dest.is_dir() {
                bail!("backup destination is not a directory: {}", dest.display());
            }
            let mut entries =
                fs::read_dir(&dest).with_context(|| format!("read {}", dest.display()))?;
            if entries.next().is_some() {
                bail!(
                    "backup destination must be empty or absent: {}",
                    dest.display()
                );
            }
        }
        create_private_dir(&dest)?;
        let mut roles = Vec::new();
        for role in [Role::Node, Role::Hub] {
            let paths = Paths::resolve(&env, role);
            backup_role(&paths, &dest.join(role.as_str())).await?;
            roles.push(role.as_str().to_owned());
        }
        let manifest = BackupManifest {
            format: BACKUP_FORMAT,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            created_at_ms: fxg_protocol::util::now_ms(),
            roles,
        };
        let manifest_path = dest.join("manifest.json");
        fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)
            .with_context(|| format!("write {}", manifest_path.display()))?;
        restrict_file(&manifest_path)?;
        println!(
            "Backup created: {} (keep this directory private; it contains tokens and secrets)",
            dest.display()
        );
        Ok(())
    }
}

impl usage::RunAsync for RestoreArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let env = fxg_protocol::config::process_env;
        let source = self.dir;
        if !source.is_dir() {
            bail!("backup directory not found: {}", source.display());
        }
        let manifest_path = source.join("manifest.json");
        let manifest_raw = fs::read_to_string(&manifest_path)
            .with_context(|| format!("read {}", manifest_path.display()))?;
        let manifest: BackupManifest = serde_json::from_str(&manifest_raw)
            .with_context(|| format!("parse {}", manifest_path.display()))?;
        if manifest.format != BACKUP_FORMAT {
            bail!("unsupported backup format: {}", manifest.format);
        }
        ensure_processes_stopped()?;
        for role in [Role::Node, Role::Hub] {
            let paths = Paths::resolve(&env, role);
            restore_role(&paths, &source.join(role.as_str())).await?;
        }
        println!(
            "Restored backup from {} (version {})",
            source.display(),
            manifest.version
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, value: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, value).expect("write");
    }

    #[tokio::test]
    async fn backup_and_restore_copy_role_data() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup_root = dir.path().join("backup");
        let restore_root = dir.path().join("restore");

        let source_base = dir.path().join("source");
        let node_paths = Paths::portable(&source_base, Role::Node);
        let hub_paths = Paths::portable(&source_base, Role::Hub);
        write_file(&node_paths.config_path(), "node_id = \"n1\"\n");
        write_file(&node_paths.auth_token_path(), "node-token");
        write_file(&node_paths.secrets_dir().join("api"), "secret-value");
        write_file(&hub_paths.secrets_dir().join("hub_secret"), "hub-value");
        write_file(&hub_paths.vapid_path(), "{\"keys\":[]}");
        write_file(&hub_paths.drafts_blobs_dir().join("abc"), "blob-content");

        backup_role(&node_paths, &backup_root.join("node"))
            .await
            .expect("backup node");
        backup_role(&hub_paths, &backup_root.join("hub"))
            .await
            .expect("backup hub");
        fs::write(
            backup_root.join("manifest.json"),
            serde_json::to_string(&BackupManifest {
                format: BACKUP_FORMAT,
                version: "test".to_owned(),
                created_at_ms: 1,
                roles: vec!["node".to_owned(), "hub".to_owned()],
            })
            .expect("manifest"),
        )
        .expect("write manifest");

        let restored_node = Paths::portable(&restore_root, Role::Node);
        let restored_hub = Paths::portable(&restore_root, Role::Hub);
        restore_role(&restored_node, &backup_root.join("node"))
            .await
            .expect("restore node");
        restore_role(&restored_hub, &backup_root.join("hub"))
            .await
            .expect("restore hub");
        assert_eq!(
            fs::read_to_string(restored_node.auth_token_path()).expect("token"),
            "node-token"
        );
        assert_eq!(
            fs::read_to_string(restored_node.secrets_dir().join("api")).expect("secret"),
            "secret-value"
        );
        assert_eq!(
            fs::read_to_string(restored_hub.secrets_dir().join("hub_secret")).expect("secret"),
            "hub-value"
        );
        assert_eq!(
            fs::read_to_string(restored_hub.drafts_blobs_dir().join("abc")).expect("blob"),
            "blob-content"
        );
    }
}
