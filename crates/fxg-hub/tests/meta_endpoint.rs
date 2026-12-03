//! Tests for unauthenticated health probes, auth enforcement, token rotation,
//! and hub diagnostics.

#![allow(
    clippy::disallowed_types,
    reason = "tests assert raw JSON responses; see docs/06-type-safety.md"
)]

use fxg_hub::Hub;
use fxg_hub::state::HubOptions;
use fxg_protocol::paths::{Paths, Role};

async fn start_hub() -> (tempfile::TempDir, Hub) {
    let home = tempfile::tempdir().expect("home");
    let server = Hub::start(HubOptions {
        paths: Paths::portable(home.path(), Role::Hub),
        listen_addr: "127.0.0.1:0".to_owned(),
        allowed_hosts: Vec::new(),
        allowed_origins: Vec::new(),
        log: Default::default(),
    })
    .await
    .expect("start server");
    (home, server)
}

#[tokio::test(flavor = "multi_thread")]
async fn healthz_is_available_without_token_and_meta_is_gone() {
    let (_home, server) = start_hub().await;
    let http = reqwest::Client::new();

    let response = http
        .get(format!("http://{}/healthz", server.listen_addr()))
        .send()
        .await
        .expect("healthz");
    assert_eq!(response.status(), reqwest::StatusCode::OK);

    let token = auth_token(&_home);
    let meta = http
        .get(format!("http://{}/api/v1/meta", server.listen_addr()))
        .bearer_auth(&token)
        .send()
        .await
        .expect("meta");
    assert_eq!(meta.status(), reqwest::StatusCode::OK);
    // Non-API fallback serves the SPA (HTML), not JSON metadata.
    let content_type = meta
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .map_or("", |v| v.to_str().expect("content-type header is UTF-8"));
    assert!(
        !content_type.contains("application/json"),
        "removed /api/v1/meta must not return JSON: {content_type}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn healthz_still_validates_host_header() {
    let (_home, server) = start_hub().await;
    let http = reqwest::Client::new();

    let response = http
        .get(format!("http://{}/healthz", server.listen_addr()))
        .header(reqwest::header::HOST, "evil.example:8080")
        .send()
        .await
        .expect("healthz");
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_endpoints_still_require_token() {
    let (_home, server) = start_hub().await;
    let http = reqwest::Client::new();

    let response = http
        .get(format!(
            "http://{}/api/v1/system/info",
            server.listen_addr()
        ))
        .send()
        .await
        .expect("system info");
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
}

fn auth_token(home: &tempfile::TempDir) -> String {
    std::fs::read_to_string(Paths::portable(home.path(), Role::Hub).auth_token_path())
        .expect("auth token")
        .trim()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn rotate_token_sets_the_new_session_cookie() {
    let (home, server) = start_hub().await;
    let http = reqwest::Client::new();
    let old_token = auth_token(&home);

    let response = http
        .post(format!(
            "http://{}/api/v1/auth/rotate-token",
            server.listen_addr()
        ))
        .bearer_auth(&old_token)
        .send()
        .await
        .expect("rotate");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let cookie = match response.headers().get(reqwest::header::SET_COOKIE) {
        Some(value) => match value.to_str() {
            Ok(value) => value.to_owned(),
            Err(err) => panic!("Set-Cookie is not ASCII: {err}"),
        },
        None => panic!("Set-Cookie is missing"),
    };
    let body: serde_json::Value = response.json().await.expect("json");
    let new_token = body["token"].as_str().expect("token");
    assert!(cookie.contains(&format!("fxg_session_hub={new_token}")));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert!(cookie.contains("Max-Age="));
    assert!(!cookie.contains("Max-Age=0"));

    let old_response = http
        .get(format!(
            "http://{}/api/v1/system/info",
            server.listen_addr()
        ))
        .bearer_auth(&old_token)
        .send()
        .await
        .expect("old token");
    assert_eq!(old_response.status(), reqwest::StatusCode::UNAUTHORIZED);

    let new_response = http
        .get(format!(
            "http://{}/api/v1/system/info",
            server.listen_addr()
        ))
        .bearer_auth(new_token)
        .send()
        .await
        .expect("new token");
    assert_eq!(new_response.status(), reqwest::StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn diagnostics_expose_component_health() {
    let (home, server) = start_hub().await;
    let http = reqwest::Client::new();
    let token = auth_token(&home);
    let diagnostics: serde_json::Value = http
        .get(format!(
            "http://{}/api/v1/diagnostics",
            server.listen_addr()
        ))
        .bearer_auth(&token)
        .send()
        .await
        .expect("diagnostics")
        .json()
        .await
        .expect("json");
    assert!(diagnostics["health"]["components"].is_array());
}
