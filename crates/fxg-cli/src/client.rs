//! Local node control API client and CLI output helpers.
//!
//! The `fxg` CLI drives the local node through its **loopback control API**
//! (`fxg node start`): liveness, version, the hub link, the Outbox backlog,
//! pairing and shutdown. The node serves no product API — the hub owns the only
//! client-facing surface (design:
//! `docs/proposals/2026-11-30-hub-only-client-surface.md` §4).
//!
//! The address is published in `<state>/node/node.addr`; when the node is not
//! running the CLI fails with a hint instead of starting it implicitly.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use fxg_protocol::client_api::{ApiErrorResponse, NodeControlInfo, NodeControlPairing};
use fxg_protocol::config::{EnvLookup, NodeConfig, process_env};
use fxg_protocol::paths::{Paths, Role};
use fxg_protocol::settings::UpdatePairingRequest;
use serde::de::DeserializeOwned;

/// Runtime status of the local node shown by `fxg node status`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LocalStatus {
    /// Node ID
    pub node_id: String,
    /// fxg version
    pub version: String,
    /// Node ⇔ hub link state
    pub hub_link: fxg_protocol::client_api::HubLinkStatus,
    /// Number of outbox events not yet sent
    pub unsynced_event_count: u64,
    /// Last synchronization time (Unix epoch ms)
    pub last_synced_at: Option<i64>,
    /// Number of sessions stored on the node
    pub session_count: u64,
}

/// HTTP client for the local node control API.
pub struct NodeClient {
    base: String,
    token: String,
    http: reqwest::Client,
}

/// Base URL of the local node (`node.addr` only).
///
/// `node.addr` is written when the node starts and removed when it shuts down,
/// so its presence is the liveness signal for lifecycle commands.
///
/// A wildcard bind address is replaced with loopback: the CLI always talks to the
/// process on this machine, never through the LAN address it may also listen on.
pub(crate) fn local_node_base(env: EnvLookup<'_>) -> Result<String> {
    match read_local_node_addr(env) {
        Some(addr) => Ok(format!("http://{addr}")),
        None => bail!("the local node is not running; start it with `fxg node start --detach`"),
    }
}

/// Reads the bound address of the local node (`<state>/node/node.addr`).
///
/// Returns `None` when the node is not running or the file is empty.
pub(crate) fn read_local_node_addr(env: EnvLookup<'_>) -> Option<String> {
    let addr = match std::fs::read_to_string(Paths::resolve(env, Role::Node).addr_path()) {
        Ok(addr) => addr,
        Err(err) => {
            tracing::debug!(error = %err, "failed to read node.addr");
            return None;
        }
    };
    let addr = addr.trim();
    if addr.is_empty() {
        return None;
    }
    Some(crate::hub_api::normalize_listen(addr))
}

/// Base URL the local node is configured to listen on (`node.toml`).
///
/// Used by `fxg node status` when the node is stopped (it is not a connection
/// target; the node's presence is detected through `node.addr`).
pub(crate) fn configured_node_base(env: EnvLookup<'_>) -> Result<String> {
    let config = NodeConfig::load(env).context("failed to load node.toml")?;
    Ok(format!(
        "http://{}",
        crate::hub_api::normalize_listen(config.resolved_listen_addr())
    ))
}

fn token_path() -> PathBuf {
    Paths::resolve(&process_env, Role::Node).auth_token_path()
}

impl NodeClient {
    /// Connects to a running local node.
    ///
    /// The CLI never starts the node implicitly: a missing node is reported so
    /// that the user (or the init system) stays in control of the process.
    pub async fn connect() -> Result<Self> {
        let base = local_node_base(&process_env)?;
        Self::from_base(base.clone()).await.with_context(|| {
            format!("node is not running ({base}); start it with `fxg node start --detach`")
        })
    }

    /// Base URL of the connected node (`http://host:port`).
    pub fn base(&self) -> &str {
        &self.base
    }

    async fn from_base(base: String) -> Result<Self> {
        let token = fxg_runtime::auth::load_or_create_token(&token_path())
            .context("failed to load <data>/node/auth_token")?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .context("failed to build the node HTTP client")?;
        let client = Self {
            base: base.trim_end_matches('/').to_owned(),
            token,
            http,
        };
        // Probe the control API so a stale `node.addr` fails here.
        client.info().await?;
        Ok(client)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> Result<T> {
        let status = response.status();
        let body = response
            .text()
            .await
            .context("failed to read the node response body")?;
        if !status.is_success() {
            if let Ok(api) = serde_json::from_str::<ApiErrorResponse>(&body) {
                bail!("{}: {}", api.error.code, api.error.message);
            }
            bail!("HTTP {status}: {}", body.trim());
        }
        serde_json::from_str(&body)
            .with_context(|| format!("failed to decode the node response: {body}"))
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let url = self.url(path);
        let response = self
            .http
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .with_context(|| format!("failed to reach the node at {url}"))?;
        Self::decode(response).await
    }

    /// `GET /api/v1/control/info`.
    pub async fn info(&self) -> Result<NodeControlInfo> {
        self.get("/api/v1/control/info").await
    }

    /// `GET /api/v1/control/pairing`.
    pub async fn pairing(&self) -> Result<NodeControlPairing> {
        self.get("/api/v1/control/pairing").await
    }

    /// `PUT /api/v1/control/pairing`.
    pub async fn update_pairing(
        &self,
        request: &UpdatePairingRequest,
    ) -> Result<NodeControlPairing> {
        let url = self.url("/api/v1/control/pairing");
        let response = self
            .http
            .put(&url)
            .bearer_auth(&self.token)
            .json(request)
            .send()
            .await
            .with_context(|| format!("failed to reach the node at {url}"))?;
        Self::decode(response).await
    }

    /// `DELETE /api/v1/control/pairing`.
    pub async fn clear_pairing(&self, expected_revision: u64) -> Result<NodeControlPairing> {
        let url = format!(
            "{}/api/v1/control/pairing?expected_revision={expected_revision}",
            self.base
        );
        let response = self
            .http
            .delete(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .with_context(|| format!("failed to reach the node at {url}"))?;
        Self::decode(response).await
    }

    /// `POST /api/v1/control/shutdown` (graceful stop).
    pub async fn shutdown(&self) -> Result<()> {
        let url = self.url("/api/v1/control/shutdown");
        let response = self
            .http
            .post(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .with_context(|| format!("failed to reach the node at {url}"))?;
        if response.status().is_success() {
            return Ok(());
        }
        let status = response.status();
        let body = match response.text().await {
            Ok(body) => body,
            Err(err) => {
                tracing::debug!("failed to read the error response body: {err}");
                String::new()
            }
        };
        bail!("HTTP {status}: {}", body.trim());
    }

    /// Builds the runtime status shown by `fxg node status`.
    pub async fn local_status(&self) -> Result<LocalStatus> {
        let info = self.info().await?;
        Ok(LocalStatus {
            node_id: info.node_id.as_str().to_owned(),
            version: info.version,
            hub_link: info.hub_link,
            unsynced_event_count: info.unsynced_event_count,
            last_synced_at: info.last_synced_at,
            session_count: info.session_count,
        })
    }
}

/// Formats a Unix epoch ms as UTC (`YYYY-MM-DD HH:MM:SSZ`).
pub(crate) fn format_unix_ms_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-from-civil inverse.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_epoch_ms_as_utc() {
        assert_eq!(format_unix_ms_utc(0), "1970-01-01 00:00:00Z");
        assert_eq!(
            format_unix_ms_utc(1_700_000_000_000),
            "2023-11-14 22:13:20Z"
        );
    }
}
