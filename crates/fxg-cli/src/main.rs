//! Entry point of the `fxg` binary (CLI).
//!
//! CLI parsing uses **`usage-rs`** (the `usage` crate), not `clap`.
//! The `#[derive(Cli)]` / `Args` / `Subcommands` declarations are the single
//! source of truth, and the KDL spec, shell completions, manpage and Markdown
//! reference are generated from `__usage_spec__` (design:
//! `docs/05-cli-and-config.md` §1).
//!
//! The CLI covers process lifecycle and operational data only: the local node
//! (`fxg node ...`), the hub (`fxg hub ...`), the OS autostart service (`fxg
//! service ...`), backup / restore (`fxg backup` / `fxg restore`), support
//! utilities (`logs` / `doctor`), `agents login` (agent-managed authentication
//! that may need an interactive terminal) and the hidden `internal` namespace.
//! Session, agent and worktree operations live in the hub Web UI (design:
//! `docs/proposals/2026-11-30-hub-only-client-surface.md` §7).

extern crate usage_rs as usage;

use std::process::ExitCode;

use usage::{Cli, RunAsync, Subcommands};

mod client;
mod commands;
mod hub_api;
pub mod logging;
mod output;
mod service;
mod spawn;

use commands::{BackupArgs, HubCommands, InternalCommands, NodeCommands, RestoreArgs};
use fxg_protocol::config::{HubConfig, LogConfig, NodeConfig};
use fxg_protocol::paths::{Paths, Role};

/// Root command of `fxg`.
#[derive(Debug, Cli)]
#[usage(run_async)]
#[usage(
    bin = "fxg",
    version = env!("CARGO_PKG_VERSION"),
    about = "FlexAgent: a local-first agent manager",
    subcommand_help_heading = "Other commands",
    arg_required_else_help
)]
struct Fxg {
    #[usage(subcommand)]
    command: Commands,
}

/// Top-level subcommands.
#[derive(Debug, Subcommands)]
#[usage(run_async)]
enum Commands {
    /// Agent authentication (login / logout)
    Agents(commands::AgentsArgs),
    /// Show local logs (node / hub)
    Logs(commands::LogsArgs),
    /// Check the local configuration, database, logs and toolchain
    Doctor(commands::DoctorArgs),
    /// Start and manage the local node (sessions, agents and the control API)
    #[usage(help_heading = "Main commands", display_order = 0)]
    Node(commands::NodeArgs),
    /// Start and manage the hub (node sync and remote access)
    #[usage(help_heading = "Main commands", display_order = 1)]
    Hub(commands::HubArgs),
    /// Start both the local hub and local node together on this machine
    #[usage(help_heading = "Main commands", display_order = 2)]
    Up(commands::UpArgs),
    /// Manage the OS login autostart service
    Service(commands::ServiceArgs),
    /// Back up hub and node data (database snapshots, secrets, tokens, draft blobs)
    Backup(BackupArgs),
    /// Restore a backup created by `fxg backup` (stop node and hub first)
    Restore(RestoreArgs),
    /// Internal commands invoked by Git, provisioners, or system integrations
    #[usage(hide)]
    Internal(commands::InternalArgs),
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Fxg::parse();

    let env = fxg_protocol::config::process_env;
    let role = match &cli.command {
        Commands::Hub(_) => Role::Hub,
        _ => Role::Node,
    };
    let paths = Paths::resolve(&env, role);
    let log_config = match role {
        Role::Node => NodeConfig::load(&env).map(|config| config.log),
        Role::Hub => HubConfig::load(&env).map(|config| config.log),
    };
    let log_config = match log_config {
        Ok(config) => config,
        Err(err) => {
            // Logging is not initialized yet, so report this on stderr. Commands
            // that need the configuration fail with the same error later.
            eprintln!(
                "fxg: failed to load {role} configuration (using defaults for logging): {err}"
            );
            LogConfig::default()
        }
    };

    let logging_options = match &cli.command {
        Commands::Node(args) => match &args.command {
            NodeCommands::Start(start) => start.logging_options(),
            _ => cli_logging(),
        },
        Commands::Hub(args) => match &args.command {
            HubCommands::Start(start) => start.logging_options(),
            _ => cli_logging(),
        },
        Commands::Internal(args) => match &args.command {
            InternalCommands::Stdio(stdio) => stdio.logging_options(),
            InternalCommands::Wipe(_) => cli_logging(),
        },
        _ => cli_logging(),
    };
    logging::init_logging(&logging_options, &log_config, &paths);
    output::init(cli_no_color(&cli.command) || log_config.no_color);

    match cli.run_async().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("fxg: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn cli_logging() -> logging::LoggingOptions {
    logging::LoggingOptions {
        kind: logging::CommandLogKind::Cli,
        ..Default::default()
    }
}

/// The explicit `--no-color` switch of the command being run, if it has one.
fn cli_no_color(command: &Commands) -> bool {
    match command {
        Commands::Node(args) => match &args.command {
            NodeCommands::Start(start) => start.logging_options().no_color,
            _ => false,
        },
        Commands::Hub(args) => match &args.command {
            HubCommands::Start(start) => start.logging_options().no_color,
            _ => false,
        },
        Commands::Internal(args) => match &args.command {
            InternalCommands::Stdio(stdio) => stdio.logging_options().no_color,
            _ => false,
        },
        Commands::Up(up) => up.no_color(),
        _ => false,
    }
}
