//! Internal commands for system integrations and development.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail};
use fxg_protocol::paths::{Paths, Role};
use usage::{Args, Subcommands};

/// `fxg internal <command>`
#[derive(Debug, Args)]
#[usage(run_async, arg_required_else_help)]
pub struct InternalArgs {
    #[usage(subcommand)]
    pub(crate) command: InternalCommands,
}

/// Internal commands for system integrations and development.
#[derive(Debug, Subcommands)]
#[usage(run_async)]
pub enum InternalCommands {
    /// Delete all local data for development (node and hub)
    Wipe(WipeArgs),
}

// ----------------------------------------------------------------------
// fxg internal wipe
// ----------------------------------------------------------------------

/// Arguments of `fxg internal wipe` (development helper).
///
/// Wipes the data, state, cache and log directories of both roles. Refuses to
/// run while a node or hub is writing to them, because the running process
/// keeps SQLite handles and appenders open. Lists the targets and asks for a
/// confirmation before deleting anything.
#[derive(Debug, Args)]
pub struct WipeArgs {
    /// Also delete node.toml / hub.toml
    #[usage(long)]
    config: bool,
}

impl usage::RunAsync for WipeArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let env = fxg_protocol::config::process_env;
        let roles = [
            (Role::Node, Paths::resolve(&env, Role::Node)),
            (Role::Hub, Paths::resolve(&env, Role::Hub)),
        ];

        for (role, paths) in &roles {
            let addr = paths.addr_path();
            if addr.is_file() {
                bail!(
                    "{role} appears to be running ({}); stop it with `fxg {role} stop` first",
                    addr.display()
                );
            }
        }

        // On macOS the config, data and state roots are the same directory, so
        // the same path may appear twice. Deduplicate before removing.
        let mut targets = BTreeSet::new();
        for (_, paths) in &roles {
            targets.insert(paths.data_dir());
            targets.insert(paths.state_dir());
            targets.insert(paths.cache_dir());
            targets.insert(paths.log_dir());
            if self.config {
                targets.insert(paths.config_path());
            }
        }

        eprintln!("fxg internal wipe deletes:");
        for path in &targets {
            eprintln!("  {}", path.display());
        }
        if !confirm("Delete these paths?")? {
            eprintln!("aborted; nothing was deleted");
            return Ok(());
        }

        for path in &targets {
            remove_path(path)?;
        }
        Ok(())
    }
}

/// Asks a yes/no question on stderr and reads the answer from stdin.
///
/// A missing answer (EOF) counts as "no", so non-interactive callers never
/// delete data by accident.
fn confirm(question: &str) -> Result<bool> {
    use std::io::Write;

    eprint!("{question} [y/N] ");
    std::io::stderr()
        .flush()
        .context("failed to flush the confirmation prompt")?;
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .context("failed to read the confirmation")?;
    let answer = answer.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

/// Removes a file or directory tree, ignoring a path that is already absent.
fn remove_path(path: &Path) -> Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => {
            return Err(err).with_context(|| format!("failed to inspect {}", path.display()));
        }
    };
    let result = if metadata.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    result.with_context(|| format!("failed to remove {}", path.display()))?;
    println!("removed {}", path.display());
    Ok(())
}
