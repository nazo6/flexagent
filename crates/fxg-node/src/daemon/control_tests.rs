//! Control API tests: only the lifecycle routes exist, and they require auth.

#![allow(
    clippy::disallowed_types,
    reason = "tests inspect raw JSON responses; see docs/06-type-safety.md"
)]

use std::net::SocketAddr;

use axum::body::Body;
use axum::http::{Request as HttpRequest, StatusCode, header};
use axum::response::Response;
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::daemon::control::router;
use crate::daemon::{DaemonConfig, NodeDaemon};
use fxg_protocol::paths::{Paths, Role};

async fn test_daemon() -> (NodeDaemon, tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut config =
        DaemonConfig::new(Paths::portable(dir.path(), Role::Node), "ctrl-node", "Ctrl");
    config.listen_addr = "127.0.0.1:0".to_owned();
    let daemon = NodeDaemon::start(config).await.expect("start daemon");
    let port = daemon.http_addr().port();
    let host = format!("127.0.0.1:{port}");
    let token = daemon.state().auth_token();
    (daemon, dir, host, token)
}

/// Builds a request with a valid Host header (and an optional bearer token).
fn build(
    host: &str,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> HttpRequest<Body> {
    let mut builder = HttpRequest::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, host);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .expect("request"),
        None => builder.body(Body::empty()).expect("request"),
    }
}

async fn body_json(response: Response) -> serde_json::Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    serde_json::from_slice(&bytes).expect("json body")
}

fn router_for(daemon: &NodeDaemon, host: &str) -> axum::Router {
    let addr: SocketAddr = host.parse().expect("host addr");
    router(daemon.state().clone(), addr)
}

#[tokio::test]
async fn only_lifecycle_routes_exist() {
    let (daemon, _dir, host, token) = test_daemon().await;
    let app = router_for(&daemon, &host);

    // Product API is gone.
    let response = app
        .clone()
        .oneshot(build(&host, "GET", "/api/v1/sessions", Some(&token), None))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    for path in ["/api/v1/client/ws", "/api/v1/pty/ws", "/api/v1/drafts"] {
        let response = app
            .clone()
            .oneshot(build(&host, "GET", path, Some(&token), None))
            .await
            .expect("request");
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }

    // Lifecycle routes exist.
    let response = app
        .clone()
        .oneshot(build(
            &host,
            "GET",
            "/api/v1/control/info",
            Some(&token),
            None,
        ))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::OK);
    let info = body_json(response).await;
    assert_eq!(info["node_id"], "ctrl-node");
    assert!(info["hub_link"]["state"].is_string());

    let response = app
        .oneshot(build(
            &host,
            "GET",
            "/api/v1/control/pairing",
            Some(&token),
            None,
        ))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::OK);

    daemon.shutdown();
    daemon.wait().await;
}

#[tokio::test]
async fn control_api_requires_a_bearer_token_and_a_valid_host() {
    let (daemon, _dir, host, token) = test_daemon().await;
    let app = router_for(&daemon, &host);

    // No token: 401 (health probes stay open).
    let response = app
        .clone()
        .oneshot(build(&host, "GET", "/api/v1/control/info", None, None))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app
        .clone()
        .oneshot(build(&host, "GET", "/healthz", None, None))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::OK);

    // Wrong token: 401.
    let response = app
        .clone()
        .oneshot(build(
            &host,
            "GET",
            "/api/v1/control/info",
            Some("nope"),
            None,
        ))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Foreign Host header (DNS rebinding): 403 even with a valid token.
    let response = app
        .oneshot(build(
            "evil.example:1234",
            "GET",
            "/api/v1/control/info",
            Some(&token),
            None,
        ))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    daemon.shutdown();
    daemon.wait().await;
}

#[tokio::test]
async fn pairing_can_be_set_and_cleared_through_the_control_api() {
    let (daemon, _dir, host, token) = test_daemon().await;
    let app = router_for(&daemon, &host);

    // The pairing row is created with revision 1, so read it before writing.
    let response = app
        .clone()
        .oneshot(build(
            &host,
            "GET",
            "/api/v1/control/pairing",
            Some(&token),
            None,
        ))
        .await
        .expect("request");
    let initial = body_json(response).await;
    let initial_revision = initial["revision"].as_u64().expect("revision");

    let response = app
        .clone()
        .oneshot(build(
            &host,
            "PUT",
            "/api/v1/control/pairing",
            Some(&token),
            Some(&format!(
                r#"{{"hub_url":"http://127.0.0.1:1","token":"pair-token","expected_revision":{initial_revision}}}"#
            )),
        ))
        .await
        .expect("request");
    let status = response.status();
    let pairing = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "{pairing}");
    assert_eq!(pairing["hub_url"], "http://127.0.0.1:1");
    assert_eq!(pairing["token_configured"], true);

    let revision = pairing["revision"].as_u64().expect("revision");
    let response = app
        .oneshot(build(
            &host,
            "DELETE",
            &format!("/api/v1/control/pairing?expected_revision={revision}"),
            Some(&token),
            None,
        ))
        .await
        .expect("request");
    assert_eq!(response.status(), StatusCode::OK);
    let pairing = body_json(response).await;
    assert!(pairing["hub_url"].is_null());

    daemon.shutdown();
    daemon.wait().await;
}
