//! Regression tests for pre-dogfooding lifecycle and persistence fixes.

use fxg_db::registration::ProvisionalSessionRecord;
use fxg_db::{Db, NodeRecord, ProjectBindingRecord, ProjectRecord, Role, SessionFilter};
use fxg_protocol::common::{
    ArchiveState, ClientSource, NodeLifecycleStatus, PermissionOption, PermissionOptionKind,
    SessionStatus,
};
use fxg_protocol::events::{SessionEventEnvelope, UnifiedEventPayload};
use fxg_protocol::settings::ProjectIdentity;
use fxg_protocol::util::{now_ms, uuid_v7};
use fxg_protocol::{EventId, NodeId, ProjectId, SessionId};

const PROJECT_ID: &str = "github.com/nazo6/flexagent";

fn created_payload(node_id: &str) -> UnifiedEventPayload {
    UnifiedEventPayload::SessionCreated {
        node_id: NodeId::from(node_id),
        project_id: ProjectId::from(PROJECT_ID),
        project_name: "flexagent".to_owned(),
        local_path: "/repo".to_owned(),
        git_branch: Some("main".to_owned()),
        is_worktree: false,
        agent_id: "opencode".to_owned(),
        parent_session_id: None,
        title: "Test".to_owned(),
    }
}

async fn register_project(db: &Db, node_id: &str) {
    db.upsert_project(&ProjectRecord {
        project_id: PROJECT_ID.into(),
        name: "flexagent".to_owned(),
        canonical_git_url: Some("git@github.com:nazo6/flexagent.git".to_owned()),
        identity: ProjectIdentity::git_remote(),
    })
    .await
    .expect("project");
    db.upsert_project_binding(&ProjectBindingRecord {
        project_id: PROJECT_ID.into(),
        node_id: node_id.into(),
        local_path: "/repo".to_owned(),
        is_worktree: false,
        path_exists: true,
        git_branch: Some("main".to_owned()),
    })
    .await
    .expect("binding");
}

#[tokio::test]
async fn hub_delete_session_hides_and_survives_projection_rebuild() {
    let db = Db::open_in_memory(Role::Hub).await.expect("db");
    let node_id = "node-1";
    db.upsert_node(&NodeRecord::new(
        node_id, "Node", "linux", "x86_64", "0.1.0",
    ))
    .await
    .expect("node");
    register_project(&db, node_id).await;
    let session_id = uuid_v7();
    let events = vec![
        SessionEventEnvelope {
            event_id: EventId::from(uuid_v7()),
            session_id: SessionId::from(session_id.as_str()),
            node_seq: 1,
            created_at: now_ms(),
            payload: created_payload(node_id),
        },
        SessionEventEnvelope {
            event_id: EventId::from(uuid_v7()),
            session_id: SessionId::from(session_id.as_str()),
            node_seq: 2,
            created_at: now_ms() + 1,
            payload: UnifiedEventPayload::UserMessage {
                text: "hello".to_owned(),
                attachments: Vec::new(),
                client_source: ClientSource::Web,
                agent_message_id: None,
            },
        },
    ];
    db.append_events(&events).await.expect("append");
    assert!(db.get_session(&session_id).await.expect("get").is_some());

    assert!(db.hub_delete_session(&session_id).await.expect("delete"));
    assert!(db.get_session(&session_id).await.expect("get").is_none());
    let listed = db
        .list_sessions(&SessionFilter {
            archive_state: ArchiveState::All,
            ..SessionFilter::default()
        })
        .await
        .expect("list");
    assert!(listed.is_empty());
    let remaining = db
        .session_events_after(&session_id, 0, 100)
        .await
        .expect("events");
    assert!(remaining.events.is_empty());
    assert!(
        !db.hub_delete_session(&session_id)
            .await
            .expect("idempotent")
    );

    db.rebuild_projections().await.expect("rebuild");
    assert!(
        db.get_session(&session_id).await.expect("get").is_none(),
        "hub-owned deletion must survive projection rebuild"
    );

    // A stale event replayed after deletion must not resurrect the session.
    let stale = SessionEventEnvelope {
        event_id: EventId::from(uuid_v7()),
        session_id: SessionId::from(session_id.as_str()),
        node_seq: 3,
        created_at: now_ms() + 2,
        payload: UnifiedEventPayload::UserMessage {
            text: "stale".to_owned(),
            attachments: Vec::new(),
            client_source: ClientSource::Web,
            agent_message_id: None,
        },
    };
    let outcomes = db.append_events(&[stale]).await.expect("append stale");
    assert!(!outcomes[0].inserted);
    assert!(db.get_session(&session_id).await.expect("get").is_none());
}

#[tokio::test]
async fn reconcile_hub_startup_clears_stale_nodes_and_ephemeral_sessions() {
    let db = Db::open_in_memory(Role::Hub).await.expect("db");
    let regular = "node-regular";
    let ephemeral = "eph-1";
    let mut regular_record = NodeRecord::new(regular, "Regular", "linux", "x86_64", "0.1.0");
    regular_record.is_online = true;
    db.upsert_node(&regular_record).await.expect("regular node");
    let mut ephemeral_record = NodeRecord::new(ephemeral, "VM", "linux", "x86_64", "0.1.0");
    ephemeral_record.is_online = true;
    ephemeral_record.is_ephemeral = true;
    ephemeral_record.lifecycle_status = NodeLifecycleStatus::Ready;
    db.upsert_node(&ephemeral_record)
        .await
        .expect("ephemeral node");
    register_project(&db, ephemeral).await;

    let session_id = uuid_v7();
    db.upsert_provisional_session(&ProvisionalSessionRecord {
        session_id: session_id.clone(),
        project_id: PROJECT_ID.into(),
        project_name: "flexagent".to_owned(),
        node_id: ephemeral.to_owned(),
        local_path: "/repo".to_owned(),
        git_branch: Some("main".to_owned()),
        agent_id: "opencode".to_owned(),
        title: "Test".to_owned(),
    })
    .await
    .expect("provisional");
    let request = SessionEventEnvelope {
        event_id: EventId::from(uuid_v7()),
        session_id: SessionId::from(session_id.as_str()),
        node_seq: 1,
        created_at: now_ms(),
        payload: UnifiedEventPayload::PermissionRequest {
            request_id: "req-1".to_owned(),
            tool_name: "bash".to_owned(),
            summary: "run".to_owned(),
            options: vec![PermissionOption {
                option_id: "allow".to_owned(),
                name: "Allow".to_owned(),
                kind: PermissionOptionKind::AllowOnce,
            }],
            details: serde_json::json!({}).into(),
            subagent_id: None,
        },
    };
    db.append_events(&[request]).await.expect("request");

    let result = db.reconcile_hub_startup().await.expect("reconcile");
    assert_eq!(result.offline_nodes, 2);
    assert_eq!(result.terminated_ephemeral_nodes, 1);
    assert_eq!(result.pruned_bindings, 1);
    assert_eq!(result.stopped_sessions, 1);

    let regular_row = db.get_node(regular).await.expect("get").expect("node");
    assert!(!regular_row.is_online);
    let ephemeral_row = db.get_node(ephemeral).await.expect("get").expect("node");
    assert!(!ephemeral_row.is_online);
    assert_eq!(
        ephemeral_row.lifecycle_status,
        NodeLifecycleStatus::Terminated
    );
    let session = db
        .get_session(&session_id)
        .await
        .expect("get")
        .expect("session");
    assert_eq!(session.status, SessionStatus::Stopped);
    assert!(db.pending_permissions().await.expect("pending").is_empty());
    let projects = db.list_projects().await.expect("projects");
    let project = projects
        .iter()
        .find(|project| project.project_id.as_str() == PROJECT_ID)
        .expect("project");
    assert!(project.bindings.is_empty());
}

#[tokio::test]
async fn discard_provisional_session_removes_node_and_orphan_project() {
    let db = Db::open_in_memory(Role::Hub).await.expect("db");
    let ephemeral = "eph-failed";
    let mut record = NodeRecord::new(ephemeral, "VM", "linux", "x86_64", "0.1.0");
    record.is_ephemeral = true;
    record.lifecycle_status = NodeLifecycleStatus::Provisioning;
    db.upsert_node(&record).await.expect("node");
    let session_id = uuid_v7();
    db.upsert_provisional_session(&ProvisionalSessionRecord {
        session_id: session_id.clone(),
        project_id: "local:new".into(),
        project_name: "new".to_owned(),
        node_id: ephemeral.to_owned(),
        local_path: String::new(),
        git_branch: None,
        agent_id: "opencode".to_owned(),
        title: "Test".to_owned(),
    })
    .await
    .expect("provisional");

    assert!(
        db.discard_provisional_session(&session_id, ephemeral)
            .await
            .expect("discard")
    );
    assert!(db.get_session(&session_id).await.expect("get").is_none());
    assert!(db.get_node(ephemeral).await.expect("get").is_none());
    assert!(
        !db.list_projects()
            .await
            .expect("projects")
            .iter()
            .any(|project| project.project_id.as_str() == "local:new")
    );
}

#[tokio::test]
async fn session_sync_states_paginate_in_session_id_order() {
    let db = Db::open_in_memory(Role::Node).await.expect("db");
    let node_id = "node-1";
    db.upsert_node(&NodeRecord::new(
        node_id, "Node", "linux", "x86_64", "0.1.0",
    ))
    .await
    .expect("node");
    register_project(&db, node_id).await;
    let mut ids = Vec::new();
    for _ in 0..5 {
        let session_id = uuid_v7();
        db.append_events(&[SessionEventEnvelope {
            event_id: EventId::from(uuid_v7()),
            session_id: SessionId::from(session_id.clone()),
            node_seq: 1,
            created_at: now_ms(),
            payload: created_payload(node_id),
        }])
        .await
        .expect("append");
        ids.push(session_id);
    }
    ids.sort();

    let (page1, next1) = db
        .list_session_sync_states_after(None, 2)
        .await
        .expect("page1");
    assert_eq!(page1.len(), 2);
    assert_eq!(page1[0].session_id.as_str(), ids[0]);
    let cursor1 = next1.expect("next1");
    assert_eq!(cursor1.as_str(), ids[1]);

    let (page2, next2) = db
        .list_session_sync_states_after(Some(cursor1.as_str()), 2)
        .await
        .expect("page2");
    assert_eq!(page2.len(), 2);
    assert_eq!(page2[0].session_id.as_str(), ids[2]);
    let next2 = next2.expect("next2");
    assert_eq!(next2.as_str(), ids[3]);

    let (page3, next3) = db
        .list_session_sync_states_after(Some(next2.as_str()), 2)
        .await
        .expect("page3");
    assert_eq!(page3.len(), 1);
    assert_eq!(page3[0].session_id.as_str(), ids[4]);
    assert!(next3.is_none());
}
