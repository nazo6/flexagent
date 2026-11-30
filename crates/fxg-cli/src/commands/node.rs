//! `fxg node` commands: local node process lifecycle, pairing and Web access tokens.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use usage::{Args, Subcommands};

use crate::client::NodeClient;
use crate::output::{KvList, KvRow, print_block, theme};
use crate::service::ServiceTarget;
use fxg_protocol::client_api::HubLinkState;

use super::*;

/// `fxg node <command>`
#[derive(Debug, Args)]
#[usage(run_async, arg_required_else_help)]
pub struct NodeArgs {
    #[usage(subcommand)]
    pub(crate) command: NodeCommands,
}

/// Local node process and pairing commands.
#[derive(Debug, Subcommands)]
#[usage(run_async)]
pub enum NodeCommands {
    /// Start the local node in the foreground (or with --detach)
    Start(NodeStartArgs),
    /// Stop the local node (delegates to the OS service when installed)
    Stop(NodeStopArgs),
    /// Restart the local node
    Restart(NodeRestartArgs),
    /// Show the local node status
    Status(NodeStatusArgs),
    /// Pair this node with a hub (stored in node.db and the token file)
    Pair(NodePairArgs),
    /// Remove the hub pairing (keeps the outbox)
    Unpair(NodeUnpairArgs),
}

// ----------------------------------------------------------------------
// fxg node start
// ----------------------------------------------------------------------

/// Arguments of `fxg node start`.
#[derive(Debug, Args)]
pub struct NodeStartArgs {
    /// Run in the background (detached)
    #[usage(long)]
    detach: bool,
    /// Bind address of the node control API (default: 127.0.0.1:7860)
    #[usage(long)]
    listen: Option<String>,
    /// Port override (takes precedence over --listen)
    #[usage(long)]
    port: Option<u16>,
    /// Log level (trace | debug | info | warn | error)
    #[usage(long)]
    pub(crate) log_level: Option<String>,
    /// Log file destination (default: <logs>/node/node.log)
    #[usage(long)]
    pub(crate) log_file: Option<String>,
    /// Disable writing to the log file
    #[usage(long)]
    pub(crate) no_log_file: bool,
    /// Log output format (text | json)
    #[usage(long)]
    pub(crate) log_format: Option<String>,
    /// Disable ANSI color output
    #[usage(long)]
    pub(crate) no_color: bool,
}

impl NodeStartArgs {
    /// Build the logging options.
    pub(crate) fn logging_options(&self) -> crate::logging::LoggingOptions {
        crate::logging::LoggingOptions {
            log_level: self.log_level.clone(),
            verbose: 0,
            quiet: false,
            no_color: self.no_color,
            log_file: if self.no_log_file {
                Some("-".to_owned())
            } else {
                self.log_file.clone()
            },
            log_format: self.log_format.clone(),
            kind: crate::logging::CommandLogKind::Node,
            is_stdio: false,
        }
    }

    /// Build the node config from the loaded `node.toml`.
    pub(crate) fn node_config_from(
        &self,
        config_file: &fxg_protocol::config::NodeConfig,
    ) -> fxg_node::daemon::DaemonConfig {
        let env = fxg_protocol::config::process_env;
        let mut config = fxg_node::daemon::DaemonConfig::from_env(&env);
        if let Some(node_id) = config_file.node_id.clone() {
            config.node_id = node_id;
        }
        if let Some(listen) = self
            .listen
            .clone()
            .or_else(|| config_file.listen_addr.clone())
        {
            config.listen_addr = listen;
            config.listen_addr_explicit = true;
        }
        if let Some(port) = self.port {
            config.listen_addr = replace_port(&config.listen_addr, port, "127.0.0.1");
            config.listen_addr_explicit = true;
        }
        config.allowed_hosts = config_file.allowed_hosts.clone();
        config.allowed_origins = config_file.allowed_origins.clone();
        config.log = self.effective_log_config(config_file);
        config
    }

    /// Effective logging settings after CLI > env > node.toml precedence.
    fn effective_log_config(
        &self,
        config_file: &fxg_protocol::config::NodeConfig,
    ) -> fxg_protocol::config::LogConfig {
        let mut log = config_file.log.clone();
        if let Some(level) = self.log_level.clone() {
            log.level = Some(level);
        }
        if self.no_log_file {
            log.file = Some("-".to_owned());
        } else if let Some(file) = self.log_file.clone() {
            log.file = Some(file);
        }
        if let Some(format) = self.log_format.clone() {
            log.format = Some(format);
        }
        log.no_color = self.no_color || config_file.log.no_color;
        log
    }
}

impl usage::RunAsync for NodeStartArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let env = fxg_protocol::config::process_env;
        let config_file =
            fxg_protocol::config::NodeConfig::load(&env).context("failed to load node.toml")?;

        if NodeClient::connect().await.is_ok() {
            println!("node is already running");
            return Ok(());
        }

        if crate::service::is_installed(ServiceTarget::Node) {
            crate::service::start(ServiceTarget::Node)?;
            println!("node started (service)");
            return Ok(());
        }

        if self.detach {
            let mut args: Vec<String> = vec!["node".to_owned(), "start".to_owned()];
            if let Some(listen) = &self.listen {
                args.push("--listen".to_owned());
                args.push(listen.clone());
            }
            if let Some(port) = self.port {
                args.push("--port".to_owned());
                args.push(port.to_string());
            }
            push_log_args(
                &mut args,
                self.log_level.as_deref(),
                self.log_file.as_deref(),
                self.no_log_file,
                self.log_format.as_deref(),
                self.no_color,
            );
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let log = crate::spawn::spawn_background(
                &refs,
                fxg_protocol::paths::Role::Node,
                ServiceTarget::Node.log_name(),
            )?;
            let client = wait_for_node().await?;
            println!("node started (detached)");
            print_block(
                &KvList::new()
                    .indent(2)
                    .field("Address:", client.base())
                    .field("Log:", log.display().to_string())
                    .render(theme()),
            );
            return Ok(());
        }

        let config = self.node_config_from(&config_file);
        let node = fxg_node::daemon::NodeDaemon::start(config)
            .await
            .context("fxg node start failed")?;

        let log_file = crate::logging::resolve_log_file_path(
            &self.logging_options(),
            &config_file.log,
            node.state().paths(),
        );
        let auth_token = if cfg!(debug_assertions) {
            Some(node.state().auth_token())
        } else {
            None
        };
        crate::logging::print_node_banner(
            node.state().node_id(),
            &node.http_addr().to_string(),
            log_file.as_deref(),
            node.state().hub_link().hub_url.as_deref(),
            auth_token.as_deref(),
        );

        node.wait().await;
        Ok(())
    }
}

/// Waits until the local node accepts HTTP connections (used after `--detach`).
async fn wait_for_node() -> Result<NodeClient> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match NodeClient::connect().await {
            Ok(client) => return Ok(client),
            Err(err) if Instant::now() < deadline => {
                tracing::trace!("node not ready yet: {err}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(err) => return Err(err),
        }
    }
}

// ----------------------------------------------------------------------
// fxg node stop / restart
// ----------------------------------------------------------------------

/// Arguments of `fxg node stop`.
#[derive(Debug, Args)]
pub struct NodeStopArgs {}

impl usage::RunAsync for NodeStopArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        if crate::service::is_installed(ServiceTarget::Node) {
            crate::service::stop(ServiceTarget::Node)?;
            println!("node stopped (service)");
            return Ok(());
        }
        match NodeClient::connect().await {
            Ok(client) => {
                client.shutdown().await?;
                println!("node stopped");
            }
            Err(_) => println!("node is not running"),
        }
        Ok(())
    }
}

/// Arguments of `fxg node restart`.
#[derive(Debug, Args)]
pub struct NodeRestartArgs {}

impl usage::RunAsync for NodeRestartArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        if crate::service::is_installed(ServiceTarget::Node) {
            crate::service::restart(ServiceTarget::Node)?;
            println!("node restarted (service)");
            return Ok(());
        }
        if let Ok(client) = NodeClient::connect().await {
            client.shutdown().await?;
        }
        crate::spawn::spawn_background(
            &["node", "start"],
            fxg_protocol::paths::Role::Node,
            ServiceTarget::Node.log_name(),
        )?;
        let client = wait_for_node().await?;
        println!("node restarted");
        print_block(
            &KvList::new()
                .indent(2)
                .field("Address:", client.base())
                .render(theme()),
        );
        Ok(())
    }
}

// ----------------------------------------------------------------------
// fxg node status
// ----------------------------------------------------------------------

/// Arguments of `fxg node status`.
#[derive(Debug, Args)]
pub struct NodeStatusArgs {
    /// Output as JSON
    #[usage(long)]
    json: bool,
}

impl usage::RunAsync for NodeStatusArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let env = fxg_protocol::config::process_env;
        let service_installed = crate::service::is_installed(ServiceTarget::Node);
        let running = match NodeClient::connect().await {
            Ok(client) => {
                let address = client.base().to_owned();
                Some((address, client.local_status().await?))
            }
            Err(_) => None,
        };
        let address = match running.as_ref() {
            Some((address, _)) => Some(address.clone()),
            None => crate::client::read_local_node_addr(&env)
                .map(|addr| format!("http://{addr}"))
                .or_else(|| match crate::client::configured_node_base(&env) {
                    Ok(address) => Some(address),
                    Err(err) => {
                        tracing::debug!("failed to resolve the configured node address: {err}");
                        None
                    }
                }),
        };

        if self.json {
            let value = serde_json::json!({
                "service_installed": service_installed,
                "running": running.is_some(),
                "address": address,
                "status": running.as_ref().map(|(_, status)| status),
            });
            println!("{}", serde_json::to_string_pretty(&value)?);
            return Ok(());
        }

        let mut list = KvList::new()
            .field(
                "service:",
                if service_installed {
                    "installed"
                } else {
                    "not installed"
                },
            )
            .field("running:", if running.is_some() { "yes" } else { "no" });
        if let Some(address) = address {
            list = list.field("address:", address);
        }
        if let Some((_, status)) = running {
            let state = match status.hub_link.state {
                HubLinkState::Standalone => "not paired",
                HubLinkState::Connecting => "connecting",
                HubLinkState::Connected => "connected",
                HubLinkState::Unauthorized => "unauthorized",
                HubLinkState::Failed => "failed",
            };
            list = list.field("hub:", state);
            if let Some(message) = status.hub_link.message.as_deref() {
                list = list.push(KvRow::continuation(message));
            }
            if let Some(url) = status.hub_link.hub_url.as_deref() {
                list = list.push(KvRow::continuation(url));
            }
            list = list
                .field("outbox:", status.unsynced_event_count.to_string())
                .field("sessions:", status.session_count.to_string());
            if let Some(last) = status.last_synced_at {
                list = list.field("synced:", crate::client::format_unix_ms_utc(last));
            }
        }
        print_block(&list.render(theme()));
        Ok(())
    }
}

// ----------------------------------------------------------------------
// fxg node pair / unpair
// ----------------------------------------------------------------------

/// `fxg node pair --hub <url> --token <token>`
#[derive(Debug, Args)]
pub struct NodePairArgs {
    /// Hub address (`http://host:port`; a full ws:// URL is also accepted)
    #[usage(long)]
    hub: String,
    /// Pairing token issued on the hub (`fxg hub pairing-token issue`)
    #[usage(long)]
    token: String,
}

impl usage::RunAsync for NodePairArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let token = self.token.trim();
        if token.is_empty() {
            bail!("the pairing token must not be empty");
        }
        let request = fxg_protocol::settings::UpdatePairingRequest {
            hub_url: self.hub.clone(),
            token: Some(token.to_owned()),
            expected_revision: 0,
        };
        let client = NodeClient::connect().await?;
        let revision = client.pairing().await?.revision;
        let snapshot = client
            .update_pairing(&fxg_protocol::settings::UpdatePairingRequest {
                expected_revision: revision,
                ..request
            })
            .await?;

        let hub_url = snapshot.hub_url.unwrap_or_else(|| self.hub.clone());
        println!("paired with {hub_url}");
        println!("the node reconnects immediately (no restart needed)");
        Ok(())
    }
}

/// `fxg node unpair`
#[derive(Debug, Args)]
pub struct NodeUnpairArgs {}

impl usage::RunAsync for NodeUnpairArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let client = NodeClient::connect().await?;
        let revision = client.pairing().await?.revision;
        client.clear_pairing(revision).await?;
        println!(
            "unpaired; the inventory is unavailable until a hub is paired (the outbox is kept)"
        );
        Ok(())
    }
}
