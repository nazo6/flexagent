//! Composer draft persistence (`drafts`).

use fxg_db::{Db, DbError, Role};
use fxg_protocol::client_api::{CreateDraftRequest, DraftListQuery, UpdateDraftRequest};
use fxg_protocol::common::AttachmentMeta;
use fxg_protocol::util::now_ms;

async fn db() -> Db {
    Db::open_in_memory(Role::Node).await.expect("db")
}

fn create(body: &str, session_id: Option<&str>) -> CreateDraftRequest {
    CreateDraftRequest {
        title: String::new(),
        body: body.to_owned(),
        session_id: session_id.map(Into::into),
        project_id: None,
        node_id: None,
        attachments: Vec::new(),
        origin_device_id: "device-test".to_owned(),
    }
}

fn update(revision: u64, body: &str) -> UpdateDraftRequest {
    UpdateDraftRequest {
        expected_revision: revision,
        title: String::new(),
        body: body.to_owned(),
        session_id: None,
        project_id: None,
        node_id: None,
        attachments: Vec::new(),
        origin_device_id: "device-test".to_owned(),
    }
}

#[tokio::test]
async fn drafts_roundtrip_and_filter_by_session() {
    let db = db().await;
    let session = db
        .create_draft(&create("session body", Some("session-a")))
        .await
        .unwrap();
    let loose = db.create_draft(&create("loose body", None)).await.unwrap();

    let all = db.list_drafts(&DraftListQuery::default()).await.unwrap();
    assert_eq!(all.len(), 2);

    let by_session = db
        .list_drafts(&DraftListQuery {
            session_id: Some("session-a".into()),
            ..DraftListQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(by_session.len(), 1);
    assert_eq!(by_session[0].draft_id, session.draft_id);

    let sessionless = db
        .list_drafts(&DraftListQuery {
            sessionless: Some(true),
            ..DraftListQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(sessionless.len(), 1);
    assert_eq!(sessionless[0].draft_id, loose.draft_id);
}

#[tokio::test]
async fn draft_updates_use_optimistic_revision() {
    let db = db().await;
    let created = db.create_draft(&create("first", None)).await.unwrap();
    assert_eq!(created.revision, 1);

    let updated = db
        .update_draft(created.draft_id.as_str(), &update(1, "second"))
        .await
        .unwrap()
        .expect("draft");
    assert_eq!(updated.body, "second");
    assert_eq!(updated.revision, 2);

    let err = db
        .update_draft(created.draft_id.as_str(), &update(1, "stale"))
        .await
        .expect_err("stale revision must fail");
    assert!(matches!(err, DbError::RevisionMismatch));

    let stored = db
        .get_draft(created.draft_id.as_str())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.body, "second");
    assert_eq!(stored.revision, 2);
}

#[tokio::test]
async fn draft_delete_is_a_tombstone_and_idempotent() {
    let db = db().await;
    let created = db.create_draft(&create("body", None)).await.unwrap();

    let revision = db.delete_draft(created.draft_id.as_str()).await.unwrap();
    assert_eq!(revision, Some(2));
    assert!(
        db.delete_draft(created.draft_id.as_str())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        db.get_draft(created.draft_id.as_str())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        db.list_drafts(&DraftListQuery::default())
            .await
            .unwrap()
            .is_empty()
    );

    // Updating a deleted draft reports "not found" instead of a revision conflict.
    assert!(
        db.update_draft(created.draft_id.as_str(), &update(2, "after delete"))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn draft_attachments_roundtrip_as_metadata() {
    let db = db().await;
    let mut request = create("", None);
    request.attachments = vec![AttachmentMeta {
        file_name: "image.png".to_owned(),
        mime_type: "image/png".to_owned(),
        size_bytes: 4,
        local_path: None,
        data_b64: None,
        sha256: None,
    }];
    let created = db.create_draft(&request).await.unwrap();
    assert_eq!(created.attachments.len(), 1);
    assert_eq!(created.attachments[0].file_name, "image.png");

    // A newer draft sorts first (the list is `updated_at DESC`).
    let second = db.create_draft(&create("newest", None)).await.unwrap();
    assert!(second.updated_at >= created.updated_at);
    assert!(now_ms() >= second.created_at);
}

#[tokio::test]
async fn draft_body_and_count_limits_are_enforced() {
    let db = db().await;
    let mut too_big = create("x", None);
    too_big.body = "x".repeat(fxg_db::drafts::DRAFT_MAX_BODY_BYTES + 1);
    let err = db
        .create_draft(&too_big)
        .await
        .expect_err("body over limit");
    assert!(matches!(err, DbError::InvalidState(_)));

    let first = db.create_draft(&create("ok", None)).await.unwrap();
    let mut update_big = update(1, "ok");
    update_big.body = "y".repeat(fxg_db::drafts::DRAFT_MAX_BODY_BYTES + 1);
    let err = db
        .update_draft(first.draft_id.as_str(), &update_big)
        .await
        .expect_err("updated body over limit");
    assert!(matches!(err, DbError::InvalidState(_)));

    let mut last = None;
    for index in 1..fxg_db::drafts::DRAFT_MAX_COUNT {
        let request = create(&format!("draft-{index}"), None);
        last = Some(
            db.create_draft(&request)
                .await
                .expect("create within limit"),
        );
    }
    assert!(last.is_some());
    let err = db
        .create_draft(&create("overflow", None))
        .await
        .expect_err("draft count limit");
    assert!(matches!(err, DbError::InvalidState(_)));
}

#[tokio::test]
async fn concurrent_draft_creates_serialize_without_busy_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("node.db"), Role::Node)
        .await
        .expect("db");
    let handles: Vec<_> = (0..8)
        .map(|index| {
            let db = db.clone();
            tokio::spawn(async move {
                db.create_draft(&create(&format!("parallel-{index}"), None))
                    .await
            })
        })
        .collect();
    for handle in handles {
        handle
            .await
            .expect("join")
            .expect("concurrent create draft");
    }
    let drafts = db
        .list_drafts(&DraftListQuery::default())
        .await
        .expect("list");
    assert_eq!(drafts.len(), 8);
}

#[tokio::test]
async fn draft_tombstones_are_pruned_after_the_retention_window() {
    let db = db().await;
    let created = db.create_draft(&create("body", None)).await.unwrap();
    db.delete_draft(created.draft_id.as_str()).await.unwrap();
    let old = now_ms() - (fxg_db::drafts::DRAFT_TOMBSTONE_RETENTION_DAYS + 1) * 24 * 60 * 60 * 1000;
    sqlx::query!(
        r#"UPDATE drafts SET deleted_at = ? WHERE draft_id = ?"#,
        old,
        created.draft_id.as_str(),
    )
    .execute(db.pool())
    .await
    .expect("age tombstone");

    let removed = db.prune_draft_tombstones(now_ms()).await.unwrap();
    assert_eq!(removed, 1);
    assert!(
        db.get_draft(created.draft_id.as_str())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn referenced_draft_blobs_include_tombstones() {
    let db = db().await;
    let sha = "a".repeat(64);
    let mut request = create("with blob", None);
    request.attachments = vec![AttachmentMeta {
        file_name: "image.png".to_owned(),
        mime_type: "image/png".to_owned(),
        size_bytes: 4,
        local_path: None,
        data_b64: None,
        sha256: Some(sha.clone()),
    }];
    let created = db.create_draft(&request).await.unwrap();
    assert!(db.referenced_draft_blobs().await.unwrap().contains(&sha));
    db.delete_draft(created.draft_id.as_str()).await.unwrap();
    assert!(
        db.referenced_draft_blobs().await.unwrap().contains(&sha),
        "tombstones keep their blobs until physical purge"
    );
}

#[tokio::test]
async fn update_draft_returns_none_after_delete_and_conflicts_on_stale_revision() {
    let db = db().await;
    let created = db.create_draft(&create("initial", None)).await.unwrap();

    let updated = db
        .update_draft(
            created.draft_id.as_str(),
            &update(created.revision, "updated"),
        )
        .await
        .unwrap()
        .expect("updated");
    assert_eq!(updated.revision, created.revision + 1);

    let conflict = db
        .update_draft(
            created.draft_id.as_str(),
            &update(created.revision, "stale"),
        )
        .await
        .expect_err("stale revision must conflict");
    assert!(matches!(conflict, DbError::RevisionMismatch));

    db.delete_draft(created.draft_id.as_str()).await.unwrap();
    let missing = db
        .update_draft(
            created.draft_id.as_str(),
            &update(updated.revision, "after delete"),
        )
        .await
        .unwrap();
    assert!(missing.is_none());
}
