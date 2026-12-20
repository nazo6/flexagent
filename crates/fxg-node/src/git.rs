//! `git` CLI wrapper.
//!
//! FlexAgent depends on Git plumbing commands (`git worktree`, `git rev-parse`,
//! `git write-tree`, and so on), so it invokes the **CLI (`git`)** rather than using
//! the `git2` bindings (this always matches the user's Git configuration, hooks, and
//! `GIT_*` environment variables).
//!
//! The executable is resolved with [`fxg_pty::resolve_command`]
//! (on Windows this resolves `git.exe` including `PATHEXT`).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fxg_protocol::common::{DiffScope, FileDiff, WorkspaceDiffResponse};
use tokio::process::Command;

use crate::error::NodeError;

/// Result of running `git` (including the raw byte output).
#[derive(Debug, Clone)]
pub struct GitOutput {
    /// Whether the exit status was successful
    pub success: bool,
    /// Standard output (raw bytes)
    pub stdout: Vec<u8>,
    /// Standard error (trimmed string)
    pub stderr: String,
}

impl GitOutput {
    /// Returns standard output as a UTF-8 (lossy) string.
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Returns standard output as a trimmed string.
    pub fn stdout_trimmed(&self) -> String {
        self.stdout_text().trim().to_owned()
    }
}

/// Whether the `git` version can be obtained (for detecting environments without git).
pub async fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Runs `git` and returns the raw output (exit code is [`GitOutput::success`]).
pub async fn capture(
    cwd: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<GitOutput, NodeError> {
    let program = fxg_pty::resolve_command("git", cwd)
        .map_err(|err| NodeError::GitUnavailable(err.to_string()))?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().await.map_err(NodeError::Plain)?;
    Ok(GitOutput {
        success: output.status.success(),
        stdout: output.stdout,
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// Runs `git` with a timeout. The child is killed when the timeout elapses.
pub async fn capture_with_timeout(
    cwd: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
) -> Result<GitOutput, NodeError> {
    match tokio::time::timeout(timeout, capture(cwd, args, env)).await {
        Ok(result) => result,
        Err(_) => Err(NodeError::Timeout(format!(
            "git {} timed out after {}s",
            args.join(" "),
            timeout.as_secs()
        ))),
    }
}

/// Runs `git` and returns the standard output (trimmed) on success.
pub async fn run_git(cwd: &Path, args: &[&str]) -> Result<String, NodeError> {
    run_git_with_env(cwd, args, &[]).await
}

/// Runs `git` with environment variables and returns the standard output (trimmed)
/// on success.
pub async fn run_git_with_env(
    cwd: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<String, NodeError> {
    let output = capture(cwd, args, env).await?;
    if !output.success {
        return Err(NodeError::Git {
            cwd: cwd.to_path_buf(),
            args: args.join(" "),
            message: output.stderr,
        });
    }
    Ok(output.stdout_trimmed())
}

/// Runs `git` and treats failure (non-zero exit) as `None`.
///
/// Used to detect an unset `remote.origin.url` or a non-Git directory.
pub async fn try_git(cwd: &Path, args: &[&str]) -> Result<Option<String>, NodeError> {
    let output = capture(cwd, args, &[]).await?;
    if output.success {
        Ok(Some(output.stdout_trimmed()))
    } else {
        Ok(None)
    }
}

/// Validates a user-supplied ref / commit-ish before it is passed to Git.
///
/// `git check-ref-format --branch` accepts branch names, remote branches and
/// commit SHAs while rejecting option-like values (`--output=...`) and range
/// syntax (`a..b`). Callers must still put `--` before file paths.
pub async fn validate_ref_name(cwd: &Path, value: &str) -> Result<(), NodeError> {
    let value = value.trim();
    if value.is_empty() || value.starts_with('-') || value.contains('\0') {
        return Err(NodeError::InvalidState(format!(
            "invalid git ref: {value:?}"
        )));
    }
    let output = capture(cwd, &["check-ref-format", "--branch", value], &[]).await?;
    if !output.success {
        return Err(NodeError::InvalidState(format!(
            "invalid git ref: {value:?}"
        )));
    }
    Ok(())
}

/// Runs `git` and returns the raw standard output bytes on success.
///
/// Used for parsing `-z` (NUL-separated) output and similar cases.
pub async fn run_git_bytes(cwd: &Path, args: &[&str]) -> Result<Vec<u8>, NodeError> {
    let output = capture(cwd, args, &[]).await?;
    if !output.success {
        return Err(NodeError::Git {
            cwd: cwd.to_path_buf(),
            args: args.join(" "),
            message: output.stderr,
        });
    }
    Ok(output.stdout)
}

/// Root of the Git repository (`git rev-parse --show-toplevel`). `None` if not a Git repo.
pub async fn toplevel(cwd: &Path) -> Result<Option<PathBuf>, NodeError> {
    let Some(root) = try_git(cwd, &["rev-parse", "--show-toplevel"]).await? else {
        return Ok(None);
    };
    if root.is_empty() {
        return Ok(None);
    }
    // Normalize with dunce so the `\\?\` prefix is not added on Windows
    Ok(Some(
        fxg_pty::canonicalize(&root).unwrap_or_else(|_| PathBuf::from(root)),
    ))
}

/// `remote.origin.url`. `None` if unset.
pub async fn remote_origin_url(repo: &Path) -> Result<Option<String>, NodeError> {
    match try_git(repo, &["config", "--get", "remote.origin.url"]).await? {
        Some(url) if !url.is_empty() => Ok(Some(url)),
        _ => Ok(None),
    }
}

/// Current branch name. `None` for a detached HEAD or an uncommitted repository.
pub async fn current_branch(repo: &Path) -> Result<Option<String>, NodeError> {
    match try_git(repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await? {
        Some(branch) if !branch.is_empty() && branch != "HEAD" => Ok(Some(branch)),
        _ => Ok(None),
    }
}

/// Upstream ref of the current branch (for example `origin/main`).
///
/// `None` for a detached HEAD or a branch without an upstream.
pub async fn upstream_ref(repo: &Path) -> Result<Option<String>, NodeError> {
    match try_git(
        repo,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .await?
    {
        Some(value) if !value.is_empty() => Ok(Some(value)),
        _ => Ok(None),
    }
}

/// Current HEAD commit. `None` if there are no commits.
pub async fn head_commit(repo: &Path) -> Result<Option<String>, NodeError> {
    match try_git(repo, &["rev-parse", "HEAD"]).await? {
        Some(commit) if !commit.is_empty() => Ok(Some(commit)),
        _ => Ok(None),
    }
}

/// Whether the directory is inside a Git repository.
pub async fn is_inside_work_tree(cwd: &Path) -> Result<bool, NodeError> {
    Ok(try_git(cwd, &["rev-parse", "--is-inside-work-tree"])
        .await?
        .map(|value| value == "true")
        .unwrap_or(false))
}

/// Whether the given directory is a Git worktree (other than the main repository).
///
/// Determined by the difference between `--git-dir` (for a worktree:
/// `<repo>/.git/worktrees/<name>`) and `--git-common-dir` (`<repo>/.git`).
pub async fn is_worktree(repo: &Path) -> Result<bool, NodeError> {
    let git_dir = match try_git(repo, &["rev-parse", "--path-format=absolute", "--git-dir"]).await?
    {
        Some(value) => Some(value),
        None => try_git(repo, &["rev-parse", "--git-dir"]).await?,
    };
    let common_dir = match try_git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?
    {
        Some(value) => Some(value),
        None => try_git(repo, &["rev-parse", "--git-common-dir"]).await?,
    };

    Ok(matches!((git_dir, common_dir), (Some(a), Some(b)) if a != b))
}

/// Root path of the main Worktree of a repository.
///
/// For a Worktree checked out in another directory, resolves the repository's main
/// checkout through `git worktree list --porcelain` (first entry) and falls back to
/// the parent of `git rev-parse --git-common-dir` (`<repo>/.git`). Returns `None`
/// when the directory is not a Git repository.
pub async fn main_worktree_root(repo: &Path) -> Result<Option<PathBuf>, NodeError> {
    if let Some(list) = try_git(repo, &["worktree", "list", "--porcelain"]).await?
        && let Some(first) = list.lines().next()
        && let Some(path) = first.strip_prefix("worktree ")
        && !path.is_empty()
    {
        let path = PathBuf::from(path);
        return Ok(Some(fxg_pty::canonicalize(&path).unwrap_or(path)));
    }
    let common_dir = match try_git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?
    {
        Some(value) => value,
        None => match try_git(repo, &["rev-parse", "--git-common-dir"]).await? {
            Some(value) => value,
            None => return Ok(None),
        },
    };
    let common_dir = PathBuf::from(common_dir);
    if common_dir.file_name().is_some_and(|name| name == ".git") {
        return Ok(common_dir.parent().map(Path::to_path_buf));
    }
    Ok(None)
}

/// Retrieves the Git diff of the workspace (`GET /api/v1/sessions/:id/diff` /
/// `GetGitDiff`).
///
/// - [`DiffScope::Uncommitted`] is the uncommitted diff (`git diff HEAD`)
/// - [`DiffScope::BranchBase`] is the cumulative diff against the base branch
///   (`git diff <base>...HEAD`; when `base_branch` is omitted, use the default
///   branch of `origin/HEAD`, or `main` if that is unavailable)
pub async fn workspace_diff(
    cwd: &Path,
    scope: DiffScope,
    base_branch: Option<&str>,
) -> Result<WorkspaceDiffResponse, NodeError> {
    workspace_diff_file(cwd, scope, base_branch, None).await
}

/// Retrieves the Git diff of the workspace, optionally limited to one file.
///
/// Untracked files are returned as a synthetic new-file diff because
/// `git diff HEAD` does not include them.
pub async fn workspace_diff_file(
    cwd: &Path,
    scope: DiffScope,
    base_branch: Option<&str>,
    file: Option<&str>,
) -> Result<WorkspaceDiffResponse, NodeError> {
    let head = head_commit(cwd).await?.unwrap_or_default();
    let base = match scope {
        DiffScope::Uncommitted => None,
        DiffScope::BranchBase => Some(match base_branch.filter(|base| !base.trim().is_empty()) {
            Some(base) => base.to_owned(),
            None => default_branch(cwd).await?,
        }),
    };

    if let Some(base) = &base {
        validate_ref_name(cwd, base).await?;
    }

    if let Some(file) = file
        && is_untracked(cwd, file).await?
    {
        return Ok(WorkspaceDiffResponse {
            scope,
            base_branch: base,
            head_commit: head,
            files: vec![untracked_file_diff(cwd, file).await?],
            truncated: false,
        });
    }

    let mut args: Vec<String> = vec![
        // Keep non-ASCII paths readable in the unified diff. Quoted paths are
        // still possible (control bytes), so the parser unquotes them below.
        "-c".to_owned(),
        "core.quotePath=false".to_owned(),
        "diff".to_owned(),
        "--no-color".to_owned(),
        "--no-ext-diff".to_owned(),
    ];
    args.push(match &base {
        Some(base) => format!("{base}...HEAD"),
        None => "HEAD".to_owned(),
    });
    if let Some(file) = file {
        args.push("--".to_owned());
        args.push(file.to_owned());
    }

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = capture(cwd, &arg_refs, &[]).await?;
    if !output.success {
        return Err(NodeError::Git {
            cwd: cwd.to_path_buf(),
            args: args.join(" "),
            message: output.stderr,
        });
    }

    let (diff_text, truncated) = truncate_diff(&output.stdout, MAX_DIFF_BYTES);
    Ok(WorkspaceDiffResponse {
        scope,
        base_branch: base,
        head_commit: head,
        files: parse_unified_diff(&diff_text),
        truncated,
    })
}

/// Maximum raw `git diff` output included in one response (2 MiB).
const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

/// Truncates a unified diff at the last complete `diff --git` boundary.
fn truncate_diff(bytes: &[u8], max_bytes: usize) -> (String, bool) {
    if bytes.len() <= max_bytes {
        return (String::from_utf8_lossy(bytes).into_owned(), false);
    }
    let text = String::from_utf8_lossy(&bytes[..max_bytes]).into_owned();
    let truncated = match text.rfind("\ndiff --git ") {
        Some(index) if index > 0 => text[..index].to_owned(),
        _ => text,
    };
    (truncated, true)
}

/// Maximum untracked file size included in a synthetic diff (2 MiB).
const UNTRACKED_DIFF_LIMIT: u64 = 2 * 1024 * 1024;

async fn is_untracked(cwd: &Path, file: &str) -> Result<bool, NodeError> {
    let Some(status) = try_git(cwd, &["status", "--porcelain", "--", file]).await? else {
        return Ok(false);
    };
    Ok(status.lines().any(|line| line.starts_with("??")))
}

async fn untracked_file_diff(cwd: &Path, file: &str) -> Result<FileDiff, NodeError> {
    let path = cwd.join(file);
    let metadata = tokio::fs::metadata(&path)
        .await
        .map_err(|err| NodeError::io(&path, err))?;
    if metadata.len() > UNTRACKED_DIFF_LIMIT {
        return Ok(empty_file_diff(file));
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|err| NodeError::io(&path, err))?;
    if bytes.contains(&0) {
        return Ok(empty_file_diff(file));
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(empty_file_diff(file));
    };

    let additions = u32::try_from(text.lines().count()).unwrap_or(u32::MAX);
    let mut unified_diff = String::new();
    unified_diff.push_str("--- /dev/null\n");
    unified_diff.push_str(&format!("+++ b/{file}\n"));
    if additions == 0 {
        unified_diff.push_str("@@ -0,0 +0,0 @@\n");
    } else {
        unified_diff.push_str(&format!("@@ -0,0 +1,{additions} @@\n"));
        for line in text.lines() {
            unified_diff.push('+');
            unified_diff.push_str(line);
            unified_diff.push('\n');
        }
    }

    Ok(FileDiff {
        path: file.to_owned(),
        old_text: Some(String::new()),
        new_text: Some(text),
        unified_diff,
        additions,
        deletions: 0,
    })
}

fn empty_file_diff(file: &str) -> FileDiff {
    FileDiff {
        path: file.to_owned(),
        old_text: None,
        new_text: None,
        unified_diff: String::new(),
        additions: 0,
        deletions: 0,
    }
}

/// Resolves the default branch (`origin/HEAD`). Falls back to `main` if unknown.
async fn default_branch(repo: &Path) -> Result<String, NodeError> {
    if let Some(value) = try_git(
        repo,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .await?
        && let Some(name) = value.strip_prefix("origin/")
        && !name.is_empty()
    {
        return Ok(name.to_owned());
    }
    Ok("main".to_owned())
}

/// Splits a unified diff (`git diff` output) into per-file [`FileDiff`] entries.
pub fn parse_unified_diff(diff: &str) -> Vec<FileDiff> {
    struct FileAcc {
        path: String,
        old_path: Option<String>,
        header: String,
        additions: u32,
        deletions: u32,
        in_hunk: bool,
        text: String,
    }

    let mut files: Vec<FileAcc> = Vec::new();
    let mut current_old_path: Option<String> = None;

    for line in diff.lines() {
        if let Some(header) = line.strip_prefix("diff --git ") {
            files.push(FileAcc {
                path: String::new(),
                old_path: None,
                header: header.to_owned(),
                additions: 0,
                deletions: 0,
                in_hunk: false,
                text: String::new(),
            });
            current_old_path = None;
            if let Some(file) = files.last_mut() {
                file.text.push_str(line);
                file.text.push('\n');
            }
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        // Only the header before the first hunk contains `---` / `+++` paths.
        // A hunk line that starts with `---` / `+++` is content (a removed line
        // beginning with `-- ` or an added line beginning with `++ `).
        if !file.in_hunk {
            if let Some(rest) = line.strip_prefix("--- ") {
                current_old_path = diff_path(rest, "a/");
            } else if let Some(rest) = line.strip_prefix("+++ ") {
                let new_path = diff_path(rest, "b/");
                file.path = new_path.or(current_old_path.clone()).unwrap_or_default();
            } else if line.starts_with("@@") {
                file.in_hunk = true;
            }
        }
        if let Some(file) = files.last_mut() {
            if file.in_hunk {
                if line.starts_with('+') {
                    file.additions += 1;
                } else if line.starts_with('-') {
                    file.deletions += 1;
                }
            }
            file.text.push_str(line);
            file.text.push('\n');
        }
    }

    files
        .into_iter()
        .map(|mut file| {
            if file.path.is_empty() {
                // When there is no `+++` line, as in binary diffs, infer the path
                // from the `diff --git` header (`a/<path> b/<path>`).
                let (old_path, path) = paths_from_diff_header(&file.header);
                file.old_path = old_path;
                file.path = path;
            }
            FileDiff {
                path: file.path,
                old_text: None,
                new_text: None,
                unified_diff: file.text,
                additions: file.additions,
                deletions: file.deletions,
            }
        })
        .collect()
}

/// Returns the path on a `---` / `+++` line, without the `a/` / `b/` prefix.
///
/// Git appends a tab before an optional timestamp, and in practice also when
/// the path contains a space. Paths that need C-style quoting (control bytes,
/// or non-ASCII when `core.quotePath` is enabled) are unquoted with Git's own
/// rules.
fn diff_path(raw: &str, prefix: &str) -> Option<String> {
    let path = decode_diff_path(raw)?;
    if path == "/dev/null" {
        return None;
    }
    Some(path.strip_prefix(prefix).unwrap_or(&path).to_owned())
}

/// Decodes one path from a diff line (`"a/..."`, `a/with space.txt\t`, ...).
fn decode_diff_path(raw: &str) -> Option<String> {
    let raw = raw.strip_suffix('\r').unwrap_or(raw);
    if raw.starts_with('"') {
        return decode_quoted_path(raw).map(|(path, _consumed)| path);
    }
    // The first tab starts the optional timestamp (or is the delimiter Git adds
    // for paths containing spaces).
    Some(
        raw.split_once('\t')
            .map_or(raw, |(path, _)| path)
            .to_owned(),
    )
}

/// Unquotes a Git C-style quoted path and returns it with the consumed length.
fn decode_quoted_path(input: &str) -> Option<(String, usize)> {
    let (unquoted, consumed) = match gix_quote::ansi_c::undo(input.as_bytes().into()) {
        Ok(decoded) => decoded,
        Err(err) => {
            tracing::debug!(error = ?err, "failed to unquote a diff path");
            return None;
        }
    };
    let bytes: &[u8] = unquoted.as_ref();
    Some((String::from_utf8_lossy(bytes).into_owned(), consumed))
}

/// Extracts the old / new path from a `diff --git` header.
fn paths_from_diff_header(header: &str) -> (Option<String>, String) {
    if header.starts_with('"')
        && let Some((left, consumed)) = decode_quoted_path(header)
        && let Some(right) = decode_diff_path(header.get(consumed..).unwrap_or("").trim_start())
    {
        return (
            Some(strip_path_prefix(&left, "a/")),
            strip_path_prefix(&right, "b/"),
        );
    }
    // `core.quotePath=false` leaves spaces unquoted, so split at the last ` b/`
    // (only ambiguous when the path itself contains that sequence).
    if let Some((left, right)) = header.rsplit_once(" b/") {
        return (Some(strip_path_prefix(left, "a/")), right.to_owned());
    }
    (None, header.to_owned())
}

/// Strips the `a/` / `b/` prefix.
fn strip_path_prefix(path: &str, prefix: &str) -> String {
    path.strip_prefix(prefix).unwrap_or(path).to_owned()
}

/// Recursively searches the given path for Git repositories (directories containing
/// a `.git` directory).
///
/// Used by the Web UI project scan. Symbolic links are not followed.
pub fn find_repositories(root: &Path, max_depth: usize) -> Result<Vec<PathBuf>, NodeError> {
    let mut repositories = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > max_depth {
            continue;
        }
        if dir.join(".git").exists() {
            repositories.push(dir.clone());
            continue; // Do not search for nested repositories inside a repository
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // `DirEntry::file_type()` does not follow symlinks, so a link inside
            // the scan root cannot escape to an unrelated repository.
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            stack.push((path, depth + 1));
        }
    }
    repositories.sort();
    Ok(repositories)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::init_test_repo;

    #[tokio::test]
    async fn detects_repository_and_metadata() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_test_repo(dir.path()).await;

        assert!(is_inside_work_tree(dir.path()).await.expect("inside"));
        let root = toplevel(dir.path()).await.expect("toplevel").expect("repo");
        assert_eq!(
            fxg_pty::canonicalize(root).expect("canonical"),
            fxg_pty::canonicalize(dir.path()).expect("canonical tempdir")
        );
        assert_eq!(
            current_branch(dir.path()).await.expect("branch").as_deref(),
            Some("main")
        );
        assert!(head_commit(dir.path()).await.expect("head").is_some());
        assert!(
            remote_origin_url(dir.path())
                .await
                .expect("remote")
                .is_none()
        );
    }

    #[tokio::test]
    async fn non_repository_is_detected() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!is_inside_work_tree(dir.path()).await.expect("inside"));
        assert!(toplevel(dir.path()).await.expect("toplevel").is_none());
        assert!(
            try_git(dir.path(), &["rev-parse", "HEAD"])
                .await
                .expect("try")
                .is_none()
        );
    }

    #[tokio::test]
    async fn failing_git_command_reports_context() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_test_repo(dir.path()).await;
        let err = run_git(dir.path(), &["rev-parse", "does-not-exist"])
            .await
            .expect_err("must fail");
        match err {
            NodeError::Git { args, .. } => assert!(args.contains("does-not-exist")),
            other => panic!("unexpected error: {other}"),
        }
    }

    #[tokio::test]
    async fn find_repositories_scans_children() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo_a = dir.path().join("a");
        let repo_b = dir.path().join("nested/b");
        std::fs::create_dir_all(&repo_a).expect("mkdir a");
        std::fs::create_dir_all(&repo_b).expect("mkdir b");
        init_test_repo(&repo_a).await;
        init_test_repo(&repo_b).await;
        std::fs::write(dir.path().join("not-a-repo.txt"), "x").expect("write");

        let found = find_repositories(dir.path(), 3).expect("scan");
        assert_eq!(found.len(), 2, "found: {found:?}");
        assert!(found.iter().any(|path| path.ends_with("a")));
        assert!(found.iter().any(|path| path.ends_with("b")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn find_repositories_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside");
        init_test_repo(outside.path()).await;
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link"))
            .expect("create symlink");

        let found = find_repositories(dir.path(), 3).expect("scan");
        assert!(found.is_empty(), "found: {found:?}");
    }

    #[test]
    fn parse_unified_diff_splits_files_and_counts_lines() {
        let diff = "diff --git a/src/main.rs b/src/main.rs\n\
index 1234567..89abcde 100644\n\
--- a/src/main.rs\n\
+++ b/src/main.rs\n\
@@ -1,3 +1,4 @@\n\
 fn main() {\n\
-    old();\n\
+    new();\n\
+    extra();\n\
 }\n\
diff --git a/new.txt b/new.txt\n\
new file mode 100644\n\
--- /dev/null\n\
+++ b/new.txt\n\
@@ -0,0 +1 @@\n\
+hello\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "src/main.rs");
        assert_eq!(files[0].additions, 2);
        assert_eq!(files[0].deletions, 1);
        assert!(files[0].unified_diff.contains("-    old();"));
        assert_eq!(files[1].path, "new.txt");
        assert_eq!(files[1].additions, 1);
        assert_eq!(files[1].deletions, 0);
    }

    #[test]
    fn parse_unified_diff_strips_path_tabs_and_keeps_non_ascii() {
        // allow-japanese: multi-byte git diff path test
        let diff = "diff --git a/日本語 ファイル.txt b/日本語 ファイル.txt\n\
index 1234567..89abcde 100644\n\
--- a/日本語 ファイル.txt\t\n\
+++ b/日本語 ファイル.txt\t\n\
@@ -1 +1,2 @@\n\
 one\n\
+two\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "日本語 ファイル.txt"); // allow-japanese: multi-byte git diff path test
        assert_eq!(files[0].additions, 1);
        assert_eq!(files[0].deletions, 0);
    }

    #[test]
    fn parse_unified_diff_unquotes_c_style_paths() {
        let diff = "diff --git \"a/\\346\\227\\245.txt\" \"b/\\346\\227\\245.txt\"\n\
index 1234567..89abcde 100644\n\
--- \"a/\\346\\227\\245.txt\"\n\
+++ \"b/\\346\\227\\245.txt\"\n\
@@ -1 +1,2 @@\n\
 one\n\
+two\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "日.txt"); // allow-japanese: octal-escaped multi-byte git path test
        assert_eq!(files[0].additions, 1);
    }

    #[test]
    fn parse_unified_diff_counts_hunk_lines_that_look_like_headers() {
        let diff = "diff --git a/a.txt b/a.txt\n\
--- a/a.txt\n\
+++ b/a.txt\n\
@@ -1,2 +1,2 @@\n\
--- removed content that starts with two dashes\n\
+++ added content that starts with two pluses\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "a.txt");
        assert_eq!(files[0].additions, 1);
        assert_eq!(files[0].deletions, 1);
    }

    #[test]
    fn parse_unified_diff_infers_binary_paths_from_the_header() {
        let with_spaces = "diff --git a/with space.bin b/with space.bin\n\
Binary files a/with space.bin and b/with space.bin differ\n";
        let files = parse_unified_diff(with_spaces);
        assert_eq!(files[0].path, "with space.bin");

        let quoted = "diff --git \"a/\\346\\227\\245.bin\" \"b/\\346\\227\\245.bin\"\n\
Binary files \"a/\\346\\227\\245.bin\" and \"b/\\346\\227\\245.bin\" differ\n";
        let files = parse_unified_diff(quoted);
        assert_eq!(files[0].path, "日.bin"); // allow-japanese: octal-escaped multi-byte binary git path test
    }

    #[tokio::test]
    async fn workspace_diff_reports_uncommitted_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_test_repo(dir.path()).await;
        std::fs::write(dir.path().join("README.md"), "# test\n\nchanged\n").expect("write");
        std::fs::write(dir.path().join("added.txt"), "new file\n").expect("write");
        // Untracked files do not appear in `git diff HEAD`, so stage them first
        run_git(dir.path(), &["add", "added.txt"])
            .await
            .expect("git add");

        let diff = workspace_diff(dir.path(), DiffScope::Uncommitted, None)
            .await
            .expect("diff");
        assert_eq!(diff.scope, DiffScope::Uncommitted);
        assert!(diff.base_branch.is_none());
        assert!(!diff.head_commit.is_empty());
        let paths: Vec<&str> = diff.files.iter().map(|file| file.path.as_str()).collect();
        assert!(paths.contains(&"README.md"), "files: {paths:?}");
        assert!(paths.contains(&"added.txt"), "files: {paths:?}");
        let readme = diff
            .files
            .iter()
            .find(|file| file.path == "README.md")
            .expect("readme diff");
        // Two lines are added: a blank line and "changed"
        assert_eq!(readme.additions, 2);
    }

    #[tokio::test]
    async fn workspace_diff_reports_paths_with_spaces_and_non_ascii() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_test_repo(dir.path()).await;
        let names = ["with space.txt", "日本語 ファイル.txt"]; // allow-japanese: multi-byte workspace diff path test
        for name in names {
            std::fs::write(dir.path().join(name), "one\n").expect("write");
        }
        run_git(dir.path(), &["add", "-A"]).await.expect("git add");
        run_git(dir.path(), &["commit", "-q", "-m", "add fixtures"])
            .await
            .expect("git commit");
        for name in names {
            std::fs::write(dir.path().join(name), "one\ntwo\n").expect("write");
        }

        let diff = workspace_diff(dir.path(), DiffScope::Uncommitted, None)
            .await
            .expect("diff");
        let paths: Vec<&str> = diff.files.iter().map(|file| file.path.as_str()).collect();
        for name in names {
            assert!(paths.contains(&name), "files: {paths:?}");
        }
    }

    #[tokio::test]
    async fn workspace_diff_file_returns_untracked_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_test_repo(dir.path()).await;
        std::fs::write(dir.path().join("new.txt"), "one\ntwo\n").expect("write");

        let diff = workspace_diff_file(dir.path(), DiffScope::Uncommitted, None, Some("new.txt"))
            .await
            .expect("diff");

        assert_eq!(diff.files.len(), 1);
        let file = &diff.files[0];
        assert_eq!(file.path, "new.txt");
        assert_eq!(file.old_text.as_deref(), Some(""));
        assert_eq!(file.new_text.as_deref(), Some("one\ntwo\n"));
        assert_eq!(file.additions, 2);
        assert_eq!(file.deletions, 0);
        assert!(file.unified_diff.contains("+++ b/new.txt"));
    }

    #[tokio::test]
    async fn validate_ref_name_rejects_option_injection() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_test_repo(dir.path()).await;

        assert!(validate_ref_name(dir.path(), "main").await.is_ok());
        assert!(validate_ref_name(dir.path(), "origin/main").await.is_ok());
        assert!(
            validate_ref_name(dir.path(), "--output=/tmp/x")
                .await
                .is_err()
        );
        assert!(validate_ref_name(dir.path(), "a..b").await.is_err());
    }

    #[test]
    fn truncate_diff_keeps_complete_file_boundaries() {
        let raw = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-old\n+new\n\
diff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-old\n+new\n";
        let (text, truncated) = truncate_diff(raw, 70);
        assert!(truncated);
        assert!(text.starts_with("diff --git a/a"));
        assert!(
            !text.contains("a/b"),
            "the incomplete second file must be dropped"
        );

        let (text, truncated) = truncate_diff(b"short diff", 1024);
        assert!(!truncated);
        assert_eq!(text, "short diff");
    }
}
