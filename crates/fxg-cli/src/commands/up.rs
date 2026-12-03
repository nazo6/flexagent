//! `fxg up` — start and supervise both the local hub and local node on one machine.

use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tokio::process::{Child, Command};
use usage::Args;

use crate::client::NodeClient;
use crate::commands::node::{LocalPairingOutcome, ensure_local_pairing};
use crate::hub_api::HubClient;
use crate::output::{KvList, Role, eprint_block, theme};
use crate::service::ServiceTarget;

use super::push_log_args;

const READY_TIMEOUT: Duration = Duration::from_secs(30);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// `fxg up`
#[derive(Debug, Args)]
pub struct UpArgs {
    /// Hub HTTP/WS bind address (default: 0.0.0.0:8080)
    #[usage(long)]
    hub_listen: Option<String>,
    /// Hub port override (takes precedence over --hub-listen)
    #[usage(long)]
    hub_port: Option<u16>,
    /// Node control API bind address (default: 127.0.0.1:7860)
    #[usage(long)]
    node_listen: Option<String>,
    /// Node port override (takes precedence over --node-listen)
    #[usage(long)]
    node_port: Option<u16>,
    /// Log level (trace | debug | info | warn | error)
    #[usage(long)]
    log_level: Option<String>,
    /// Disable writing to the log file
    #[usage(long)]
    no_log_file: bool,
    /// Log output format (text | json)
    #[usage(long)]
    log_format: Option<String>,
    /// Disable ANSI color output
    #[usage(long)]
    no_color: bool,
}

impl UpArgs {
    /// Whether `--no-color` was passed on the command line.
    pub(crate) fn no_color(&self) -> bool {
        self.no_color
    }

    fn hub_args(&self) -> Vec<String> {
        let mut args = vec!["hub".to_owned(), "start".to_owned()];
        if let Some(listen) = &self.hub_listen {
            args.push("--listen".to_owned());
            args.push(listen.clone());
        }
        if let Some(port) = self.hub_port {
            args.push("--port".to_owned());
            args.push(port.to_string());
        }
        push_log_args(
            &mut args,
            self.log_level.as_deref(),
            None,
            self.no_log_file,
            self.log_format.as_deref(),
            self.no_color,
        );
        args
    }

    fn node_args(&self) -> Vec<String> {
        let mut args = vec!["node".to_owned(), "start".to_owned()];
        if let Some(listen) = &self.node_listen {
            args.push("--listen".to_owned());
            args.push(listen.clone());
        }
        if let Some(port) = self.node_port {
            args.push("--port".to_owned());
            args.push(port.to_string());
        }
        push_log_args(
            &mut args,
            self.log_level.as_deref(),
            None,
            self.no_log_file,
            self.log_format.as_deref(),
            self.no_color,
        );
        args
    }
}

impl usage::RunAsync for UpArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let env = fxg_protocol::config::process_env;

        ensure_not_already_managed(&env).await?;

        let exe = std::env::current_exe().context("failed to resolve the fxg executable path")?;
        let mut hub_child = spawn_child(&exe, &self.hub_args(), "hub")?;

        let hub_client = match wait_for_hub(&env, &mut hub_child).await {
            Ok(client) => client,
            Err(err) => {
                shutdown_children(&env, Some(&mut hub_child), None).await;
                return Err(err);
            }
        };

        let mut node_child = match spawn_child(&exe, &self.node_args(), "node") {
            Ok(child) => child,
            Err(err) => {
                shutdown_children(&env, Some(&mut hub_child), None).await;
                return Err(err);
            }
        };

        let node_client = match wait_for_node(&mut node_child, &mut hub_child).await {
            Ok(client) => client,
            Err(err) => {
                shutdown_children(&env, Some(&mut hub_child), Some(&mut node_child)).await;
                return Err(err);
            }
        };

        let pairing_status = match ensure_local_pairing(&env, false).await {
            Ok(LocalPairingOutcome::Paired { hub_url }) => format!("paired with {hub_url}"),
            Ok(LocalPairingOutcome::AlreadyPaired { hub_url }) => {
                format!("already paired with {hub_url}")
            }
            Ok(LocalPairingOutcome::PairedElsewhere { hub_url }) => {
                format!("kept existing pairing ({hub_url}; run `fxg node pair --local` to switch)")
            }
            Err(err) => {
                shutdown_children(&env, Some(&mut hub_child), Some(&mut node_child)).await;
                return Err(err).context("failed to pair the local node with the local hub");
            }
        };

        print_up_summary(&env, &hub_client, &node_client, &pairing_status).await;

        supervise_children(&env, hub_child, node_child).await
    }
}

async fn ensure_not_already_managed(env: fxg_protocol::config::EnvLookup<'_>) -> Result<()> {
    if crate::service::is_installed(ServiceTarget::Hub)
        || crate::service::is_installed(ServiceTarget::Node)
    {
        bail!(
            "an OS service is already installed; manage it with `fxg hub start` / `fxg node start` or uninstall it with `fxg service uninstall`"
        );
    }
    if let Ok(client) = HubClient::local(env).await
        && client.system_info().await.is_ok()
    {
        bail!("hub is already running; stop it first with `fxg hub stop`");
    }
    if NodeClient::connect().await.is_ok() {
        bail!("node is already running; stop it first with `fxg node stop`");
    }
    Ok(())
}

fn spawn_child(exe: &std::path::Path, args: &[String], label: &str) -> Result<Child> {
    Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("failed to spawn `{label}` (`fxg {}`)", args.join(" ")))
}

async fn wait_for_hub(
    env: fxg_protocol::config::EnvLookup<'_>,
    hub_child: &mut Child,
) -> Result<HubClient> {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        if let Some(status) = hub_child.try_wait().context("failed to poll hub process")? {
            bail!("hub exited before becoming ready ({status})");
        }
        if let Ok(client) = HubClient::local(env).await
            && client.system_info().await.is_ok()
        {
            return Ok(client);
        }
        if Instant::now() >= deadline {
            bail!("timed out waiting for hub to become ready");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn wait_for_node(node_child: &mut Child, hub_child: &mut Child) -> Result<NodeClient> {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        if let Some(status) = node_child
            .try_wait()
            .context("failed to poll node process")?
        {
            bail!("node exited before becoming ready ({status})");
        }
        if let Some(status) = hub_child.try_wait().context("failed to poll hub process")? {
            bail!("hub exited while waiting for node ({status})");
        }
        if let Ok(client) = NodeClient::connect().await {
            return Ok(client);
        }
        if Instant::now() >= deadline {
            bail!("timed out waiting for node to become ready");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn print_up_summary(
    env: fxg_protocol::config::EnvLookup<'_>,
    hub_client: &HubClient,
    node_client: &NodeClient,
    pairing_status: &str,
) {
    let hub_base = hub_client.base();
    let web_url = if cfg!(debug_assertions) {
        let paths = fxg_protocol::paths::Paths::resolve(env, fxg_protocol::paths::Role::Hub);
        match fxg_runtime::auth::load_token(&paths.auth_token_path()) {
            Ok(token) => format!("{hub_base}/?token={token}"),
            Err(err) => {
                tracing::debug!("failed to read hub auth_token for summary: {err}");
                format!("{hub_base}/")
            }
        }
    } else {
        format!("{hub_base}/")
    };

    let node_id = match node_client.info().await {
        Ok(info) => info.node_id.as_str().to_owned(),
        Err(err) => {
            tracing::debug!("failed to read node info for summary: {err}");
            "unknown".to_owned()
        }
    };

    let mut fields = KvList::new()
        .indent(2)
        .field("Web UI:", web_url)
        .field("Node:", format!("{node_id} ({})", node_client.base()))
        .field("Pairing:", pairing_status);
    fields = fields.field("Stop:", "Press Ctrl+C to stop both hub and node.");
    eprint_block(
        &crate::output::Banner::new(
            format!("FlexAgent v{}", env!("CARGO_PKG_VERSION")),
            Role::Success,
            " ready",
            fields,
        )
        .render(theme()),
    );
}

enum ExitTrigger {
    Signal(&'static str),
    HubExited(Result<ExitStatus, std::io::Error>),
    NodeExited(Result<ExitStatus, std::io::Error>),
}

async fn supervise_children(
    env: fxg_protocol::config::EnvLookup<'_>,
    mut hub_child: Child,
    mut node_child: Child,
) -> Result<()> {
    let trigger = wait_for_exit_trigger(&mut hub_child, &mut node_child).await;
    match trigger {
        ExitTrigger::Signal(name) => {
            tracing::info!(signal = name, "received {name}, stopping hub and node");
            shutdown_children(env, Some(&mut hub_child), Some(&mut node_child)).await;
            Ok(())
        }
        ExitTrigger::HubExited(result) => {
            let status = result.context("failed while waiting for hub process")?;
            shutdown_children(env, None, Some(&mut node_child)).await;
            if status.success() {
                Ok(())
            } else {
                bail!("hub exited with {status}")
            }
        }
        ExitTrigger::NodeExited(result) => {
            let status = result.context("failed while waiting for node process")?;
            shutdown_children(env, Some(&mut hub_child), None).await;
            if status.success() {
                Ok(())
            } else {
                bail!("node exited with {status}")
            }
        }
    }
}

async fn wait_for_exit_trigger(hub_child: &mut Child, node_child: &mut Child) -> ExitTrigger {
    #[cfg(unix)]
    let mut sigterm = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        Ok(signal) => Some(signal),
        Err(err) => {
            tracing::warn!("failed to install SIGTERM handler: {err}");
            None
        }
    };

    #[cfg(unix)]
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => ExitTrigger::Signal("Ctrl-C"),
            () = wait_sigterm(&mut sigterm) => ExitTrigger::Signal("SIGTERM"),
            status = hub_child.wait() => ExitTrigger::HubExited(status),
            status = node_child.wait() => ExitTrigger::NodeExited(status),
        }
    }

    #[cfg(not(unix))]
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => ExitTrigger::Signal("Ctrl-C"),
            status = hub_child.wait() => ExitTrigger::HubExited(status),
            status = node_child.wait() => ExitTrigger::NodeExited(status),
        }
    }
}

#[cfg(unix)]
async fn wait_sigterm(sigterm: &mut Option<tokio::signal::unix::Signal>) {
    if let Some(stream) = sigterm.as_mut()
        && stream.recv().await.is_some()
    {
        return;
    }
    std::future::pending::<()>().await;
}

/// Request graceful shutdown via HTTP for any still-running children, then wait
/// up to `SHUTDOWN_TIMEOUT` (or force-kill on a second signal or timeout).
async fn shutdown_children(
    env: fxg_protocol::config::EnvLookup<'_>,
    mut hub_child: Option<&mut Child>,
    mut node_child: Option<&mut Child>,
) {
    if node_child.is_some()
        && let Ok(client) = NodeClient::connect().await
        && let Err(err) = client.shutdown().await
    {
        tracing::debug!("node shutdown request failed (may already be stopping): {err}");
    }
    if hub_child.is_some()
        && let Ok(client) = HubClient::local(env).await
        && let Err(err) = client.shutdown().await
    {
        tracing::debug!("hub shutdown request failed (may already be stopping): {err}");
    }

    let wait_both = async {
        if let Some(child) = node_child.as_deref_mut()
            && let Err(err) = child.wait().await
        {
            tracing::debug!("waiting for node exit failed: {err}");
        }
        if let Some(child) = hub_child.as_deref_mut()
            && let Err(err) = child.wait().await
        {
            tracing::debug!("waiting for hub exit failed: {err}");
        }
    };

    tokio::select! {
        () = wait_both => return,
        _ = tokio::signal::ctrl_c() => {
            tracing::warn!("received second Ctrl-C; force-killing remaining child processes");
        }
        () = tokio::time::sleep(SHUTDOWN_TIMEOUT) => {
            tracing::warn!("timed out waiting for graceful shutdown; killing remaining child processes");
        }
    }

    if let Some(child) = node_child
        && let Err(err) = child.kill().await
    {
        tracing::debug!("failed to kill node child: {err}");
    }
    if let Some(child) = hub_child
        && let Err(err) = child.kill().await
    {
        tracing::debug!("failed to kill hub child: {err}");
    }
}
