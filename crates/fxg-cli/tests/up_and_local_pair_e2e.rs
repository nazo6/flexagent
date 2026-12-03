//! End-to-end tests for `fxg up` and `fxg node pair --local`.

#![allow(
    clippy::disallowed_types,
    reason = "test assertions inspect JSON responses directly"
)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use fxg_protocol::client_api::NodesResponse;
use fxg_protocol::paths::{ENV_FXG_HOME, Paths, Role};

fn fxg_bin() -> &'static str {
    env!("CARGO_BIN_EXE_fxg")
}

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn take(&mut self) -> Child {
        self.0.take().expect("child present")
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            fxg_protocol::discard_with!(child.kill(), "kill leaked child process in test");
            fxg_protocol::discard_with!(child.wait(), "wait for leaked child process in test");
        }
    }
}

async fn wait_until<F, Fut>(what: &str, timeout: Duration, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + timeout;
    loop {
        if check().await {
            return;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for: {what}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn read_addr(path: &Path) -> Option<String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(_) => return None,
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn up_starts_and_pairs_hub_and_node_and_shuts_down() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let hub_paths = Paths::portable(&home, Role::Hub);
    let node_paths = Paths::portable(&home, Role::Node);

    let child = Command::new(fxg_bin())
        .args([
            "up",
            "--hub-listen",
            "127.0.0.1:0",
            "--node-listen",
            "127.0.0.1:0",
            "--no-log-file",
        ])
        .env(ENV_FXG_HOME, &home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn fxg up");
    let mut guard = ChildGuard::new(child);

    let http = reqwest::Client::new();
    wait_until("hub and node connected", Duration::from_secs(30), || {
        let hub_addr_path = hub_paths.addr_path();
        let node_addr_path = node_paths.addr_path();
        let hub_token_path = hub_paths.auth_token_path();
        let http = http.clone();
        async move {
            let Some(hub_addr) = read_addr(&hub_addr_path) else {
                return false;
            };
            if read_addr(&node_addr_path).is_none() {
                return false;
            }
            let Ok(token) = fxg_runtime::auth::load_token(&hub_token_path) else {
                return false;
            };
            let Ok(response) = http
                .get(format!("http://{hub_addr}/api/v1/nodes"))
                .bearer_auth(&token)
                .send()
                .await
            else {
                return false;
            };
            if !response.status().is_success() {
                return false;
            }
            let Ok(nodes) = response.json::<NodesResponse>().await else {
                return false;
            };
            nodes.nodes.iter().any(|node| node.is_online)
        }
    })
    .await;

    // Request graceful shutdown via the hub shutdown endpoint; `fxg up` should
    // tear down the node too and exit cleanly.
    let hub_addr = read_addr(&hub_paths.addr_path()).expect("hub addr");
    let hub_token = fxg_runtime::auth::load_token(&hub_paths.auth_token_path()).expect("hub token");
    let shutdown_res = http
        .post(format!("http://{hub_addr}/api/v1/system/shutdown"))
        .bearer_auth(&hub_token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .expect("shutdown hub");
    assert!(shutdown_res.status().is_success());

    let mut child = guard.take();
    let status = tokio::task::spawn_blocking(move || child.wait())
        .await
        .expect("join wait")
        .expect("wait child");
    assert!(status.success(), "fxg up exited with {status}");
    assert!(
        !hub_paths.addr_path().exists(),
        "hub.addr should be removed"
    );
    assert!(
        !node_paths.addr_path().exists(),
        "node.addr should be removed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn node_pair_local_pairs_running_processes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let hub_paths = Paths::portable(&home, Role::Hub);
    let node_paths = Paths::portable(&home, Role::Node);

    let hub_child = Command::new(fxg_bin())
        .args(["hub", "start", "--listen", "127.0.0.1:0", "--no-log-file"])
        .env(ENV_FXG_HOME, &home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn hub");
    let mut hub_guard = ChildGuard::new(hub_child);

    let node_child = Command::new(fxg_bin())
        .args(["node", "start", "--listen", "127.0.0.1:0", "--no-log-file"])
        .env(ENV_FXG_HOME, &home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn node");
    let mut node_guard = ChildGuard::new(node_child);

    let http = reqwest::Client::new();
    wait_until("hub ready", Duration::from_secs(30), || {
        let hub_addr_path = hub_paths.addr_path();
        let http = http.clone();
        async move {
            let Some(hub_addr) = read_addr(&hub_addr_path) else {
                return false;
            };
            let Ok(res) = http.get(format!("http://{hub_addr}/readyz")).send().await else {
                return false;
            };
            res.status().is_success()
        }
    })
    .await;

    wait_until("node ready", Duration::from_secs(30), || {
        let node_addr_path = node_paths.addr_path();
        let http = http.clone();
        async move {
            let Some(node_addr) = read_addr(&node_addr_path) else {
                return false;
            };
            let Ok(res) = http.get(format!("http://{node_addr}/readyz")).send().await else {
                return false;
            };
            res.status().is_success()
        }
    })
    .await;

    let home_for_pair = home.clone();
    let pair_output = tokio::task::spawn_blocking(move || {
        Command::new(fxg_bin())
            .args(["node", "pair", "--local"])
            .env(ENV_FXG_HOME, &home_for_pair)
            .output()
            .expect("run fxg node pair --local")
    })
    .await
    .expect("join pair");
    assert!(
        pair_output.status.success(),
        "fxg node pair --local failed: {}",
        String::from_utf8_lossy(&pair_output.stderr)
    );

    wait_until("node online on hub", Duration::from_secs(30), || {
        let hub_addr_path = hub_paths.addr_path();
        let hub_token_path = hub_paths.auth_token_path();
        let http = http.clone();
        async move {
            let Some(hub_addr) = read_addr(&hub_addr_path) else {
                return false;
            };
            let Ok(token) = fxg_runtime::auth::load_token(&hub_token_path) else {
                return false;
            };
            let Ok(response) = http
                .get(format!("http://{hub_addr}/api/v1/nodes"))
                .bearer_auth(&token)
                .send()
                .await
            else {
                return false;
            };
            let Ok(nodes) = response.json::<NodesResponse>().await else {
                return false;
            };
            nodes.nodes.iter().any(|node| node.is_online)
        }
    })
    .await;

    // Cleanly stop both via CLI.
    let home_for_stop = home.clone();
    let node_stop = tokio::task::spawn_blocking(move || {
        Command::new(fxg_bin())
            .args(["node", "stop"])
            .env(ENV_FXG_HOME, &home_for_stop)
            .status()
            .expect("node stop")
    })
    .await
    .expect("join node stop");
    assert!(node_stop.success());

    let home_for_hub_stop = home.clone();
    let hub_stop = tokio::task::spawn_blocking(move || {
        Command::new(fxg_bin())
            .args(["hub", "stop"])
            .env(ENV_FXG_HOME, &home_for_hub_stop)
            .status()
            .expect("hub stop")
    })
    .await
    .expect("join hub stop");
    assert!(hub_stop.success());

    let mut node_child = node_guard.take();
    let mut hub_child = hub_guard.take();
    assert!(node_child.wait().expect("wait node").success());
    assert!(hub_child.wait().expect("wait hub").success());
}
