//! Tests for unauthenticated health probes, auth enforcement, token rotation,
//! and hub diagnostics.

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

#[tokio::test(flavor = "multi_thread")]
async fn draft_blob_upload_download_and_reference_roundtrip() {
    use base64::Engine as _;
    use fxg_protocol::client_api::{UploadDraftBlobRequest, UploadDraftBlobResponse};

    let (home, server) = start_hub().await;
    let http = reqwest::Client::new();
    let token = auth_token(&home);
    let base = format!("http://{}", server.listen_addr());
    let payload = b"png-bytes";

    let upload = http
        .post(format!("{base}/api/v1/drafts/blobs"))
        .bearer_auth(&token)
        .json(&UploadDraftBlobRequest {
            data_b64: base64::engine::general_purpose::STANDARD.encode(payload),
            mime_type: "image/png".to_owned(),
        })
        .send()
        .await
        .expect("upload");
    assert_eq!(upload.status(), reqwest::StatusCode::CREATED);
    let uploaded: UploadDraftBlobResponse = upload.json().await.expect("upload json");
    assert_eq!(uploaded.size_bytes, payload.len() as u64);
    assert_eq!(uploaded.sha256.len(), 64);

    let download = http
        .get(format!("{base}/api/v1/drafts/blobs/{}", uploaded.sha256))
        .bearer_auth(&token)
        .send()
        .await
        .expect("download");
    assert_eq!(download.status(), reqwest::StatusCode::OK);
    assert_eq!(download.bytes().await.expect("bytes").as_ref(), payload);

    let rejected = http
        .post(format!("{base}/api/v1/drafts/blobs"))
        .bearer_auth(&token)
        .json(&UploadDraftBlobRequest {
            data_b64: base64::engine::general_purpose::STANDARD.encode(b"text"),
            mime_type: "text/plain".to_owned(),
        })
        .send()
        .await
        .expect("rejected upload");
    assert_eq!(rejected.status(), reqwest::StatusCode::BAD_REQUEST);

    let draft_request = format!(
        r#"{{"title":"","body":"with blob","session_id":null,"project_id":null,"node_id":null,"attachments":[{{"file_name":"a.png","mime_type":"image/png","size_bytes":9,"local_path":null,"data_b64":null,"sha256":"{}"}}],"origin_device_id":"test"}}"#,
        uploaded.sha256
    );
    let created = http
        .post(format!("{base}/api/v1/drafts"))
        .bearer_auth(&token)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(draft_request)
        .send()
        .await
        .expect("create draft");
    assert_eq!(created.status(), reqwest::StatusCode::CREATED);
    let draft: fxg_protocol::client_api::Draft = created.json().await.expect("draft json");
    assert_eq!(
        draft.attachments[0].sha256.as_deref(),
        Some(uploaded.sha256.as_str())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hub_settings_conflicts_return_409_and_secrets_record_cookie_audit_subject() {
    use fxg_protocol::client_api::AuditLogsResponse;
    use fxg_protocol::common::{AuditAction, ErrorCode};
    use fxg_protocol::settings::{
        HubSettingsSnapshot, UpdateHubSettingsRequest, UpsertSecretRequest,
    };

    let (home, server) = start_hub().await;
    let http = reqwest::Client::new();
    let token = auth_token(&home);
    let base = format!("http://{}", server.listen_addr());

    let snapshot: HubSettingsSnapshot = http
        .get(format!("{base}/api/v1/hub/settings"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("get hub settings")
        .json()
        .await
        .expect("settings json");

    let stale = http
        .patch(format!("{base}/api/v1/hub/settings"))
        .bearer_auth(&token)
        .json(&UpdateHubSettingsRequest {
            vapid_subject: Some("mailto:admin@example.com".to_owned()),
            expected_revision: snapshot.hub.revision + 99,
        })
        .send()
        .await
        .expect("stale hub settings");
    assert_eq!(stale.status(), reqwest::StatusCode::CONFLICT);
    let stale_err: fxg_protocol::client_api::ApiErrorResponse =
        stale.json().await.expect("error json");
    assert_eq!(stale_err.error.code, ErrorCode::RevisionMismatch);

    // Send a bogus Bearer header alongside a valid session cookie to verify
    // `verify_auth` attributes the audit log to `cookie`, not `bearer`.
    let upsert = http
        .put(format!("{base}/api/v1/hub/secrets/OPENAI_API_KEY"))
        .header(reqwest::header::AUTHORIZATION, "Bearer invalid-token")
        .header(reqwest::header::COOKIE, format!("fxg_session_hub={token}"))
        .json(&UpsertSecretRequest {
            value: "sk-test".to_owned(),
            description: Some("test key".to_owned()),
        })
        .send()
        .await
        .expect("upsert secret");
    assert_eq!(upsert.status(), reqwest::StatusCode::OK);

    let ok_patch = http
        .patch(format!("{base}/api/v1/hub/settings"))
        .bearer_auth(&token)
        .json(&UpdateHubSettingsRequest {
            vapid_subject: Some("mailto:admin@example.com".to_owned()),
            expected_revision: snapshot.hub.revision,
        })
        .send()
        .await
        .expect("patch hub settings");
    assert_eq!(ok_patch.status(), reqwest::StatusCode::OK);

    let logs: AuditLogsResponse = http
        .get(format!("{base}/api/v1/audit/logs?limit=20"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("audit logs")
        .json()
        .await
        .expect("audit json");
    let secret_entry = logs
        .logs
        .iter()
        .find(|entry| entry.action == AuditAction::SecretManage)
        .expect("secret audit entry");
    assert_eq!(
        secret_entry.auth_subject, "cookie",
        "expected cookie auth subject, got {}",
        secret_entry.auth_subject
    );
    assert!(
        logs.logs
            .iter()
            .any(|entry| entry.action == AuditAction::SettingsUpdate),
        "expected hub settings audit entry"
    );
}
