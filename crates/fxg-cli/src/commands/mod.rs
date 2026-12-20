//! CLI subcommands.
//!
//! The CLI covers process lifecycle only: `hub`, `node`, `service`, `logs`,
//! `doctor`, the hidden `internal` integration commands, and `agents login`
//! (agent-managed authentication may need an interactive terminal, which the
//! Web UI cannot provide). Session and worktree operations are performed from
//! the hub Web UI (design:
//! `docs/proposals/2026-11-30-hub-only-client-surface.md` §7).

mod agents;
mod backup;
mod doctor;
mod hub;
mod internal;
mod logs;
mod node;
mod service;
mod up;

pub use agents::*;
pub use backup::*;
pub use doctor::*;
pub use hub::*;
pub use internal::*;
pub use logs::*;
pub use node::*;
pub use service::*;
pub use up::*;

use anyhow::Result;

/// Opens `node.db` (CLI-side reads of the agent catalog settings).
async fn node_db(env: fxg_protocol::config::EnvLookup<'_>) -> Result<fxg_db::Db> {
    let paths = fxg_protocol::paths::Paths::resolve(env, fxg_protocol::paths::Role::Node);
    Ok(fxg_db::Db::open(&paths.db_path(), fxg_protocol::paths::Role::Node).await?)
}

/// Replaces the port component of a `host:port` bind address.
pub(super) fn replace_port(listen_addr: &str, port: u16, default_host: &str) -> String {
    let host = listen_addr
        .rsplit_once(':')
        .map(|(host, _)| host)
        .unwrap_or(default_host);
    format!("{host}:{port}")
}

/// Appends logging flags to detached child-process arguments.
pub(super) fn push_log_args(
    args: &mut Vec<String>,
    log_level: Option<&str>,
    log_file: Option<&str>,
    no_log_file: bool,
    log_format: Option<&str>,
    no_color: bool,
) {
    if let Some(level) = log_level {
        args.push("--log-level".to_owned());
        args.push(level.to_owned());
    }
    if let Some(file) = log_file {
        args.push("--log-file".to_owned());
        args.push(file.to_owned());
    }
    if no_log_file {
        args.push("--no-log-file".to_owned());
    }
    if let Some(format) = log_format {
        args.push("--log-format".to_owned());
        args.push(format.to_owned());
    }
    if no_color {
        args.push("--no-color".to_owned());
    }
}
