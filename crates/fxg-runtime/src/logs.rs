//! Log file path resolution helpers.

use std::path::{Path, PathBuf};

/// Resolves the newest file for a logically named log (`node.log`).
///
/// Daily rotation writes `node.log.YYYY-MM-DD`, so callers that only know the
/// configured path use this helper instead of assuming the exact file exists.
pub fn resolve_log_file(path: &Path) -> PathBuf {
    if path.is_file() {
        return path.to_path_buf();
    }
    let Some(parent) = path.parent() else {
        return path.to_path_buf();
    };
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return path.to_path_buf();
    };
    let prefix = format!("{name}.");
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let file_name = entry.file_name();
        if !file_name.to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
            continue;
        };
        if newest
            .as_ref()
            .is_none_or(|(current, _)| modified > *current)
        {
            newest = Some((modified, entry.path()));
        }
    }
    newest
        .map(|(_, path)| path)
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_log_file_finds_a_rotated_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = dir.path().join("node.log");
        let rotated = dir.path().join("node.log.2026-11-16");
        std::fs::write(&rotated, "rotated").expect("write rotated");
        assert_eq!(resolve_log_file(&base), rotated);
    }
}
