//! Regression tests for pre-dogfooding lifecycle and persistence fixes.

use fxg_db::{Db, NodeRecord, ProjectBindingRecord, ProjectRecord, Role, SessionFilter};
use fxg_protocol::common::{ArchiveState, ClientSource};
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
async fn session_deleted_tombstone_survives_projection_rebuild() {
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
        SessionEventEnvelope {
            event_id: EventId::from(uuid_v7()),
            session_id: SessionId::from(session_id.as_str()),
            node_seq: 3,
            created_at: now_ms() + 2,
            payload: UnifiedEventPayload::SessionDeleted {},
        },
    ];
    db.append_events(&events).await.expect("append");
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
    assert_eq!(remaining.events.len(), 1);
    assert!(matches!(
        remaining.events[0].payload,
        UnifiedEventPayload::SessionDeleted {}
    ));

    db.rebuild_projections().await.expect("rebuild");
    assert!(
        db.get_session(&session_id).await.expect("get").is_none(),
        "deletion must survive projection rebuild"
    );

    // A stale event replayed after deletion must not resurrect the session.
    let stale = SessionEventEnvelope {
        event_id: EventId::from(uuid_v7()),
        session_id: SessionId::from(session_id.as_str()),
        node_seq: 4,
        created_at: now_ms() + 3,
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
async fn reconcile_hub_startup_marks_nodes_offline() {
    let db = Db::open_in_memory(Role::Hub).await.expect("db");
    let regular = "node-regular";
    let mut record = NodeRecord::new(regular, "Regular", "linux", "x86_64", "0.1.0");
    record.is_online = true;
    db.upsert_node(&record).await.expect("regular node");

    let result = db.reconcile_hub_startup().await.expect("reconcile");
    assert_eq!(result.offline_nodes, 1);
    let row = db.get_node(regular).await.expect("get").expect("node");
    assert!(!row.is_online);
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
