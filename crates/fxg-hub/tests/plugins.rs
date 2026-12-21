//! Hub plugin lifecycle: inspect, install, permission grants, UI delivery,
//! plugin KV enforcement and uninstall.

use fxg_hub::Hub;
use fxg_hub::state::HubOptions;
use fxg_protocol::client_api::SendPromptRequest;
use fxg_protocol::common::{ClientSource, CommandResult, PromptInput};
use fxg_protocol::paths::{Paths, Role};
use fxg_protocol::plugin::{
    PluginHook, PluginInspectResponse, PluginInstallRequest, PluginKvGetResponse,
    PluginListResponse, PluginPermission, PluginRpcRequest, PluginRpcResponse, PluginRuntimeKind,
    PluginSummary, PluginUpdateRequest,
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
  "ui": { "title": "Hello" },
  "capabilities": { "sessions": ["read"], "storage": true }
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
    let inspected: PluginInspectResponse = inspect.json().await.expect("inspect response");
    let manifest = &inspected.manifest;
    assert_eq!(manifest.id.as_str(), "hello");
    assert_eq!(inspected.requested_permissions.len(), 3);
    assert!(
        inspected
            .requested_permissions
            .contains(&PluginPermission::UiPanel)
    );
    assert!(
        inspected
            .requested_permissions
            .contains(&PluginPermission::SessionsRead)
    );
    assert!(
        inspected
            .requested_permissions
            .contains(&PluginPermission::Storage)
    );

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
async fn genui_chat_block_manifest_derives_permissions_and_serves_ui() {
    let (home, server) = start_hub().await;
    let token = auth_token(&home);
    let http = reqwest::Client::new();
    let base = format!("http://{}", server.listen_addr());
    let source = tempfile::tempdir().expect("plugin dir");
    std::fs::write(
        source.path().join("plugin.json"),
        r#"{
  "id": "genui",
  "name": "Generative UI",
  "version": "0.1.0",
  "api_version": 1,
  "ui": {
    "title": "Generative UI",
    "entry": "index.html",
    "chat_blocks": [{ "language": "ui", "title": "Card" }]
  },
  "capabilities": { "storage": true, "composer": ["queue"] }
}"#,
    )
    .expect("write manifest");
    std::fs::write(source.path().join("index.html"), UI_HTML).expect("write html");
    let path = source.path().to_string_lossy().into_owned();

    let inspect = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/inspect"),
        &token,
        Some(&fxg_protocol::plugin::PluginInspectRequest { path: path.clone() }),
    )
    .await;
    assert_eq!(inspect.status(), StatusCode::OK);
    let inspected: PluginInspectResponse = inspect.json().await.expect("inspect");
    assert_eq!(
        inspected.requested_permissions,
        vec![
            PluginPermission::UiPanel,
            PluginPermission::UiChatBlock,
            PluginPermission::Storage,
            PluginPermission::ComposerQueue,
        ]
    );

    let install = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/install"),
        &token,
        Some(&PluginInstallRequest {
            path: path.clone(),
            granted_permissions: vec![
                PluginPermission::UiChatBlock,
                PluginPermission::ComposerQueue,
            ],
        }),
    )
    .await;
    assert_eq!(install.status(), StatusCode::CREATED);
    let summary: PluginSummary = install.json().await.expect("summary");
    assert_eq!(
        summary.granted_permissions,
        vec![
            PluginPermission::UiChatBlock,
            PluginPermission::ComposerQueue
        ]
    );

    // Chat-block permission alone is enough to fetch the shared UI document.
    let ui = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/genui/ui"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(ui.status(), StatusCode::OK);

    // A second plugin cannot claim the same fence language.
    let duplicate = tempfile::tempdir().expect("plugin dir");
    std::fs::write(
        duplicate.path().join("plugin.json"),
        r#"{
  "id": "genui-two",
  "name": "Generative UI Two",
  "version": "0.1.0",
  "api_version": 1,
  "ui": {
    "title": "Generative UI Two",
    "chat_blocks": [{ "language": "ui" }]
  }
}"#,
    )
    .expect("write manifest");
    std::fs::write(duplicate.path().join("index.html"), UI_HTML).expect("write html");
    let duplicate_install = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/install"),
        &token,
        Some(&PluginInstallRequest {
            path: duplicate.path().to_string_lossy().into_owned(),
            granted_permissions: vec![PluginPermission::UiChatBlock],
        }),
    )
    .await;
    assert_eq!(duplicate_install.status(), StatusCode::BAD_REQUEST);

    // Revoking ui.chat_block blocks UI delivery again.
    let update = request(
        &http,
        Method::PATCH,
        format!("{base}/api/v1/plugins/genui"),
        &token,
        Some(&PluginUpdateRequest {
            enabled: None,
            granted_permissions: Some(vec![PluginPermission::ComposerQueue]),
        }),
    )
    .await;
    assert_eq!(update.status(), StatusCode::OK);
    let denied_ui = request(
        &http,
        Method::GET,
        format!("{base}/api/v1/plugins/genui/ui"),
        &token,
        None::<&()>,
    )
    .await;
    assert_eq!(denied_ui.status(), StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn quickjs_background_plugin_starts_and_blocks_prompts() {
    let (home, server) = start_hub().await;
    let token = auth_token(&home);
    let http = reqwest::Client::new();
    let base = format!("http://{}", server.listen_addr());
    let source = tempfile::tempdir().expect("plugin dir");
    std::fs::write(
        source.path().join("plugin.json"),
        r#"{
  "id": "quickjs-blocker",
  "name": "QuickJS Blocker",
  "version": "0.1.0",
  "api_version": 1,
  "worker": {
    "runtime": "quickjs",
    "entry": "worker.js",
    "hooks": ["prompt.before_send"]
  },
  "capabilities": { "storage": true }
}"#,
    )
    .expect("write manifest");
    std::fs::write(
        source.path().join("worker.js"),
        r#"
fxg.storage.set("started", true);
function onPromptBeforeSend(prompt) {
  if (prompt.text.includes("BLOCK_ME")) {
    return { allow: false, reason: "test block" };
  }
  return { allow: true };
}
fxg.rpc.handle("record_choice", function (params) {
  const count = (fxg.storage.get("choice_count") ?? 0) + 1;
  fxg.storage.set("choice_count", count);
  return { count: count, label: params.label };
});
"#,
    )
    .expect("write script");
    let path = source.path().to_string_lossy().into_owned();

    let installed = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/install"),
        &token,
        Some(&PluginInstallRequest {
            path,
            granted_permissions: vec![
                PluginPermission::Background,
                PluginPermission::Storage,
                PluginPermission::HooksPromptBeforeSend,
            ],
        }),
    )
    .await;
    assert_eq!(installed.status(), StatusCode::CREATED);
    let summary: PluginSummary = installed.json().await.expect("summary");
    let worker = summary.manifest.worker.as_ref().expect("worker");
    assert_eq!(worker.runtime, PluginRuntimeKind::QuickJs);
    assert_eq!(worker.entry, "worker.js");
    assert_eq!(worker.hooks, vec![PluginHook::PromptBeforeSend]);
    assert!(
        summary
            .requested_permissions
            .contains(&PluginPermission::Background)
    );
    assert!(
        summary
            .requested_permissions
            .contains(&PluginPermission::Storage)
    );
    assert!(
        summary
            .requested_permissions
            .contains(&PluginPermission::HooksPromptBeforeSend)
    );

    // The QuickJS worker starts in the background and runs its top-level script.
    let mut started = false;
    for _ in 0..100 {
        let response = request(
            &http,
            Method::GET,
            format!("{base}/api/v1/plugins/quickjs-blocker/kv/started"),
            &token,
            None::<&()>,
        )
        .await;
        if response.status() == StatusCode::OK {
            let kv: PluginKvGetResponse = response.json().await.expect("kv");
            if kv.value.map(|value| value.into_inner()) == Some(serde_json::json!(true)) {
                started = true;
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(started, "QuickJS worker did not run the startup script");

    let rpc = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/plugins/quickjs-blocker/rpc"),
        &token,
        Some(&PluginRpcRequest {
            method: "record_choice".to_owned(),
            params: fxg_protocol::common::RawJson::new(serde_json::json!({
                "label": "Ship it"
            })),
        }),
    )
    .await;
    assert_eq!(rpc.status(), StatusCode::OK);
    let rpc: PluginRpcResponse = rpc.json().await.expect("rpc response");
    assert_eq!(
        rpc.result.into_inner(),
        serde_json::json!({ "count": 1, "label": "Ship it" })
    );

    let blocked = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/sessions/session-1/prompt"),
        &token,
        Some(&SendPromptRequest {
            command_id: fxg_protocol::CommandId::new("cmd-blocked"),
            input: PromptInput::text("please BLOCK_ME now"),
            client_source: ClientSource::Web,
        }),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::OK);
    let result: CommandResult = blocked.json().await.expect("blocked result");
    assert!(!result.success);
    let error = result.error.expect("error");
    assert_eq!(error.code, fxg_protocol::common::ErrorCode::Forbidden);
    assert!(
        error.message.contains("QuickJS Blocker") && error.message.contains("test block"),
        "unexpected hook error: {}",
        error.message
    );

    // Disabling the plugin stops the worker; the prompt is no longer routed through it.
    let disabled = request(
        &http,
        Method::PATCH,
        format!("{base}/api/v1/plugins/quickjs-blocker"),
        &token,
        Some(&PluginUpdateRequest {
            enabled: Some(false),
            granted_permissions: None,
        }),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::OK);
    let not_blocked = request(
        &http,
        Method::POST,
        format!("{base}/api/v1/sessions/session-1/prompt"),
        &token,
        Some(&SendPromptRequest {
            command_id: fxg_protocol::CommandId::new("cmd-allowed"),
            input: PromptInput::text("please BLOCK_ME now"),
            client_source: ClientSource::Web,
        }),
    )
    .await;
    assert_eq!(not_blocked.status(), StatusCode::OK);
    let result: CommandResult = not_blocked.json().await.expect("result");
    assert!(
        result
            .error
            .as_ref()
            .is_none_or(|error| !error.message.contains("Blocked by plugin")),
        "disabled plugin should not block prompts"
    );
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
