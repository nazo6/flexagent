//! Hub plugin lifecycle: inspect, install, permission grants, UI delivery,
//! plugin KV enforcement and uninstall.

use fxg_hub::Hub;
use fxg_hub::state::HubOptions;
use fxg_protocol::paths::{Paths, Role};
use fxg_protocol::plugin::{
    PluginInstallRequest, PluginKvGetResponse, PluginListResponse, PluginManifest,
    PluginPermission, PluginSummary, PluginUpdateRequest,
};
use reqwest::{Method, StatusCode, header};

const TOKEN_HEADER: &str = "authorization";
const UI_HTML: &str =
    "<!doctype html><html><head><title>Hello</title></head><body><p>hello</p></body></html>";
const MANIFEST_JSON: &str = r#"{
  "id": "hello",
  "name": "Hello Plugin",
  "version": "0.1.0",
  "api_version": 1,
  "description": "PoC plugin",
  "permissions": ["ui.panel", "sessions.read", "storage"],
  "ui": { "title": "Hello" }
}"#;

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

fn auth_token(home: &tempfile::TempDir) -> String {
    std::fs::read_to_string(Paths::portable(home.path(), Role::Hub).auth_token_path())
        .expect("auth token")
        .trim()
        .to_owned()
}

fn plugin_source() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("plugin dir");
    std::fs::write(dir.path().join("plugin.json"), MANIFEST_JSON).expect("write manifest");
    std::fs::write(dir.path().join("index.html"), UI_HTML).expect("write html");
    dir
}

async fn request(
    http: &reqwest::Client,
    method: Method,
    url: String,
    token: &str,
    body: Option<&impl serde::Serialize>,
) -> reqwest::Response {
    let mut builder = http
        .request(method, url)
        .header(TOKEN_HEADER, format!("Bearer {token}"));
    if let Some(body) = body {
        builder = builder.json(body);
    }
    builder.send().await.expect("request")
}

#[tokio::test(flavor = "multi_thread")]
async fn plugin_lifecycle_enforces_permissions_and_serves_isolated_ui() {
    let (home, server) = start_hub().await;
    let token = auth_token(&home);
    let http = reqwest::Client::new();
    let base = format!("http://{}", server.listen_addr());
    let source = plugin_source();
    let path = source.path().to_string_lossy().into_owned();

    // Inspect returns the typed manifest without installing.
    let inspect = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/inspect"),
        &token,
        Some(&fxg_protocol::plugin::PluginInspectRequest { path: path.clone() }),
    )
    .await;
    assert_eq!(inspect.status(), StatusCode::OK);
    let manifest: PluginManifest = inspect.json().await.expect("manifest");
    assert_eq!(manifest.id.as_str(), "hello");
    assert_eq!(manifest.permissions.len(), 3);

    // A permission that the manifest did not request is rejected.
    let bad_grant = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/install"),
        &token,
        Some(&PluginInstallRequest {
            path: path.clone(),
            granted_permissions: vec![PluginPermission::Unknown("network".to_owned())],
        }),
    )
    .await;
    assert_eq!(bad_grant.status(), StatusCode::BAD_REQUEST);

    // Install with a subset (do not grant sessions.read yet).
    let install = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/install"),
        &token,
        Some(&PluginInstallRequest {
            path: path.clone(),
            granted_permissions: vec![PluginPermission::UiPanel, PluginPermission::Storage],
        }),
    )
    .await;
    assert_eq!(install.status(), StatusCode::CREATED);
    let summary: PluginSummary = install.json().await.expect("summary");
    assert!(summary.enabled);
    assert_eq!(
        summary.granted_permissions,
        vec![PluginPermission::UiPanel, PluginPermission::Storage]
    );

    // Duplicate install is rejected.
    let duplicate = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/install"),
        &token,
        Some(&PluginInstallRequest {
            path: path.clone(),
            granted_permissions: vec![PluginPermission::UiPanel],
        }),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::BAD_REQUEST);

    // The plugin is listed.
    let list: PluginListResponse = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins"),
        &token,
        None::<&()>,
    )
    .await
    .json()
    .await
    .expect("list");
    assert_eq!(list.plugins.len(), 1);
    assert_eq!(list.plugins[0].manifest.id.as_str(), "hello");

    // UI is served with a restrictive CSP.
    let ui = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/ui"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(ui.status(), StatusCode::OK);
    assert_eq!(
        ui.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/html; charset=utf-8")
    );
    let csp = ui
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .expect("csp");
    assert!(csp.contains("connect-src 'none'"));
    assert_eq!(ui.text().await.expect("html"), UI_HTML);

    // Storage works while the storage permission is granted.
    let put = request(
        &http,
        Method::PUT,
        format!("{base}/api/v1/plugins/hello/kv/counter"),
        &token,
        Some(&serde_json::json!({ "value": { "count": 2 } })),
    )
    .await;
    assert_eq!(put.status(), StatusCode::NO_CONTENT);
    let kv: PluginKvGetResponse = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/kv/counter"),
        &token,
        None::<&()>,
    )
    .await
    .json()
    .await
    .expect("kv");
    assert_eq!(
        kv.value.map(|value| value.into_inner()),
        Some(serde_json::json!({ "count": 2 }))
    );

    // Revoking ui.panel blocks the UI; revoking storage blocks KV reads.
    let update = request(
        &http,
        Method::PATCH,
        format!("{base}/api/v1/plugins/hello"),
        &token,
        Some(&PluginUpdateRequest {
            enabled: None,
            granted_permissions: Some(vec![PluginPermission::SessionsRead]),
        }),
    )
    .await;
    assert_eq!(update.status(), StatusCode::OK);
    let update = request(
        &http,
        Method::PATCH,
        format!("{base}/api/v1/plugins/hello"),
        &token,
        Some(&PluginUpdateRequest {
            enabled: Some(false),
            granted_permissions: Some(vec![PluginPermission::UiPanel]),
        }),
    )
    .await;
    assert_eq!(update.status(), StatusCode::OK);

    let disabled_ui = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/ui"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(disabled_ui.status(), StatusCode::NOT_FOUND);

    let disabled_kv = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/kv/counter"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(disabled_kv.status(), StatusCode::NOT_FOUND);

    // Re-enable with ui.panel only: UI works, storage is denied.
    let update = request(
        &http,
        Method::PATCH,
        format!("{base}/api/v1/plugins/hello"),
        &token,
        Some(&PluginUpdateRequest {
            enabled: Some(true),
            granted_permissions: Some(vec![PluginPermission::UiPanel]),
        }),
    )
    .await;
    assert_eq!(update.status(), StatusCode::OK);
    let enabled_ui = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/ui"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(enabled_ui.status(), StatusCode::OK);
    let denied_kv = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/kv/counter"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(denied_kv.status(), StatusCode::FORBIDDEN);

    // Uninstall removes the plugin from the list and the UI endpoint.
    let delete = request(
        &http,
        Method::DELETE,
        format!("{base}/api/v1/plugins/hello"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    let list: PluginListResponse = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins"),
        &token,
        None::<&()>,
    )
    .await
    .json()
    .await
    .expect("list after delete");
    assert!(list.plugins.is_empty());
    let gone = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/hello/ui"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn plugin_endpoints_require_auth() {
    let (_home, server) = start_hub().await;
    let http = reqwest::Client::new();
    let base = format!("http://{}", server.listen_addr());
    let response = http
        .get(format!("{base}/api/v1/plugins"))
        .send()
        .await
        .expect("plugins");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
