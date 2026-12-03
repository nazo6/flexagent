//! Hub REST API client (for the CLI).
//!
//! `fxg hub ...` manages the hub process **on this host**. The base comes only
//! from `<state>/hub/hub.addr`, never from the node's pairing (which may point
//! at a remote hub). Session and agent operations live in the hub Web UI, so
//! the CLI only talks to the hub on this host.
//!
//! Authentication uses the Bearer token from the hub's
//! `<data>/hub/auth_token`. When the CLI runs on the same host as the
//! hub, that file matches the hub token, so authentication works as-is.

use anyhow::{Context, Result, bail};
use fxg_protocol::client_api::{
    ApiErrorResponse, IssueNodeTokenRequest, IssueNodeTokenResponse, NodeTokensResponse,
    RotateAuthTokenResponse,
};
use fxg_protocol::config::{EnvLookup, HubConfig};
use fxg_protocol::paths::{Paths, Role};

/// Hub REST client.
pub struct HubClient {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl HubClient {
    /// Build a client for the hub process **on this host**.
    ///
    /// `fxg hub ...` commands use this. The address comes from
    /// `<state>/hub/hub.addr`; the node's pairing is deliberately ignored.
    /// The token is read from the same host without creating one (a running
    /// hub always wrote it at startup).
    pub async fn local(env: EnvLookup<'_>) -> Result<Self> {
        let base = local_hub_base(env)?;
        let token =
            fxg_runtime::auth::load_token(&Paths::resolve(env, Role::Hub).auth_token_path())
                .context("failed to load the hub's auth_token")?;
        Ok(Self::new(base, token))
    }

    fn new(base: String, token: String) -> Self {
        Self {
            base,
            token,
            http: reqwest::Client::new(),
        }
    }

    /// Base URL of the connected hub (`http://host:port`).
    pub fn base(&self) -> &str {
        &self.base
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Send a POST request with a JSON body.
    async fn post<B: serde::Serialize, T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let response = self
            .http
            .post(self.endpoint(path))
            .bearer_auth(&self.token)
            .json(body)
            .send()
            .await
            .with_context(|| format!("failed to reach hub ({})", self.base))?;
        decode(response).await
    }

    /// Send a GET request.
    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let response = self
            .http
            .get(self.endpoint(path))
            .bearer_auth(&self.token)
            .send()
            .await
            .with_context(|| format!("failed to reach hub ({})", self.base))?;
        decode(response).await
    }

    /// `GET /api/v1/system/info`
    pub async fn system_info(&self) -> Result<fxg_protocol::client_api::SystemInfoResponse> {
        self.get("/api/v1/system/info").await
    }

    /// `GET /api/v1/nodes`
    pub async fn nodes(&self) -> Result<fxg_protocol::client_api::NodesResponse> {
        self.get("/api/v1/nodes").await
    }

    /// `GET /api/v1/nodes/tokens`
    pub async fn node_tokens(&self) -> Result<NodeTokensResponse> {
        self.get("/api/v1/nodes/tokens").await
    }

    /// `POST /api/v1/nodes/tokens`
    pub async fn issue_node_token(&self, node_id: &str) -> Result<IssueNodeTokenResponse> {
        self.post(
            "/api/v1/nodes/tokens",
            &IssueNodeTokenRequest {
                node_id: node_id.into(),
            },
        )
        .await
    }

    /// `POST /api/v1/system/shutdown`
    pub async fn shutdown(&self) -> Result<()> {
        let _: ShutdownResponse = self
            .post("/api/v1/system/shutdown", &serde_json::json!({}))
            .await?;
        Ok(())
    }

    /// `POST /api/v1/auth/rotate-token`
    ///
    /// The hub saves the new token and updates its in-memory copy, so later
    /// requests from this client use it too.
    pub async fn rotate_auth_token(&mut self) -> Result<String> {
        let response: RotateAuthTokenResponse = self
            .post("/api/v1/auth/rotate-token", &serde_json::json!({}))
            .await?;
        self.token = response.token.clone();
        Ok(response.token)
    }
}

/// `POST /api/v1/system/shutdown` response.
#[derive(serde::Deserialize)]
struct ShutdownResponse {
    #[allow(dead_code)]
    ok: bool,
}

/// Decode an HTTP response (unwraps the error body `{ error: { code, message } }`).
async fn decode<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    let status = response.status();
    let bytes = response.bytes().await.context("failed to read response")?;
    if !status.is_success() {
        if let Ok(error) = serde_json::from_slice::<ApiErrorResponse>(&bytes) {
            bail!(
                "hub error: {} ({})",
                error.error.message,
                error.error.code.as_str()
            );
        }
        bail!(
            "hub returned {status}: {}",
            String::from_utf8_lossy(&bytes).trim()
        );
    }
    serde_json::from_slice(&bytes).context("failed to decode hub response")
}

/// Normalize a listen address for a loopback HTTP URL.
pub(crate) fn normalize_listen(addr: &str) -> String {
    match addr.rsplit_once(':') {
        Some((host, port)) if host.is_empty() || host == "0.0.0.0" || host == "[::]" => {
            format!("127.0.0.1:{port}")
        }
        _ => addr.to_owned(),
    }
}

/// Base URL of the hub process on this host.
///
/// `hub.addr` is written when the hub starts and removed when it shuts down, so
/// its presence is the liveness signal for local `fxg hub ...` commands.
pub fn local_hub_base(env: EnvLookup<'_>) -> Result<String> {
    match read_local_hub_addr(env) {
        Some(addr) => Ok(format!("http://{addr}")),
        None => bail!("the local hub is not running; start it with `fxg hub start --detach`"),
    }
}

/// Reads the bound address of the local hub (`<state>/hub/hub.addr`).
///
/// Returns `None` when the hub is not running or the file is empty.
pub fn read_local_hub_addr(env: EnvLookup<'_>) -> Option<String> {
    let addr_path = Paths::resolve(env, Role::Hub).addr_path();
    let raw = match std::fs::read_to_string(addr_path) {
        Ok(raw) => raw,
        Err(err) => {
            tracing::debug!(error = %err, "failed to read hub.addr");
            return None;
        }
    };
    let addr = raw.trim();
    if addr.is_empty() {
        return None;
    }
    Some(normalize_listen(addr))
}

/// Base URL the local hub is configured to listen on (`hub.toml`).
///
/// Used by `fxg hub status` when the hub is stopped; it is not a connection
/// target (the hub's presence is detected through `hub.addr`).
pub fn configured_hub_base(env: EnvLookup<'_>) -> Result<String> {
    let config = HubConfig::load(env).context("failed to load hub.toml")?;
    Ok(format!(
        "http://{}",
        normalize_listen(config.resolved_listen_addr())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn portable_env(home: &std::path::Path) -> impl Fn(&str) -> Option<String> + '_ {
        move |key: &str| {
            (key == fxg_protocol::paths::ENV_FXG_HOME).then(|| home.display().to_string())
        }
    }

    #[test]
    fn local_hub_base_uses_only_hub_addr() {
        let dir = tempfile::tempdir().expect("tempdir");
        let home = dir.path().join("home");
        let env = portable_env(&home);
        let paths = Paths::portable(&home, Role::Hub);

        assert!(read_local_hub_addr(&env).is_none());
        assert!(local_hub_base(&env).is_err());

        std::fs::create_dir_all(paths.state_dir()).expect("mkdir state");
        std::fs::write(paths.addr_path(), "0.0.0.0:8080\n").expect("write addr");

        assert_eq!(read_local_hub_addr(&env).as_deref(), Some("127.0.0.1:8080"));
        assert_eq!(
            local_hub_base(&env).expect("local base"),
            "http://127.0.0.1:8080"
        );
    }

    #[test]
    fn normalize_listen_replaces_wildcard_hosts_with_loopback() {
        assert_eq!(normalize_listen("127.0.0.1:7860"), "127.0.0.1:7860");
        assert_eq!(normalize_listen("0.0.0.0:7860"), "127.0.0.1:7860");
        assert_eq!(normalize_listen("[::]:7860"), "127.0.0.1:7860");
        assert_eq!(normalize_listen(":7860"), "127.0.0.1:7860");
    }
}
