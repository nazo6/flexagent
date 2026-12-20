//! Shared state and Client API operations for the hub (`fxg hub`).
//!
//! Design: `docs/01-architecture-and-sync.md` §2.2 and §3.1, `docs/03-protocol-and-api.md` §3.
//!
//! The hub holds only a **projection** of session state (`hub.db`); write
//! authority belongs to the executing node. Client operations are relayed to the target node
//! through [`NodeHub`] and responses are returned correlated by `command_id`.
//!
//! - this module: `HubState` core (construction, DB / hub / push accessors, audit)
//! - `settings`: hub settings, secrets and project profiles
//! - `sessions`: session lifecycle operations and their resolution helpers
//! - `api_impl`: client API operations (relay, PTY, hub-only operations)

use std::sync::Arc;

use fxg_db::Db;
use fxg_protocol::NodeId;
use fxg_protocol::node_hub::{NodeRpcRequest, NodeRpcResponse};
use fxg_protocol::paths::{Paths, Role};
use fxg_runtime::{DiagnosticsCounters, auth};
use tokio::sync::{broadcast, watch};

use crate::api::{ApiError, ClientEvent, ClientInfo};
use crate::error::HubError;
use crate::hub::NodeHub;
use crate::provisioner::ProvisionerManager;
use crate::push::{PushService, RunningTurns};

/// Broadcast capacity for Client WS / Node Hub delivery.
const CLIENT_EVENT_CAPACITY: usize = 2048;

/// Startup options for the hub.
#[derive(Debug, Clone)]
pub struct HubOptions {
    /// Role-scoped config/data/state/cache/log paths
    pub paths: Paths,
    /// HTTP/WS bind address (default `0.0.0.0:8080`)
    pub listen_addr: String,
    /// Hosts allowed in addition to `localhost` / `127.0.0.1`
    pub allowed_hosts: Vec<String>,
    /// Origins allowed in addition to the same origin
    pub allowed_origins: Vec<String>,
    /// Effective logging settings (for the read-only settings catalog)
    pub log: fxg_protocol::config::LogConfig,
}

/// Shared state for the hub.
#[derive(Clone)]
pub struct HubState {
    inner: Arc<HubInner>,
}

struct HubInner {
    db: Db,
    /// Web access token (`RwLock` so it can be swapped on rotation).
    auth_token: std::sync::RwLock<String>,
    hub: NodeHub,
    options: HubOptions,
    client_events: broadcast::Sender<ClientEvent>,
    push: PushService,
    /// Sessions whose current turn has been observed as `Running` (completion notifications).
    running_turns: RunningTurns,
    provisioners: ProvisionerManager,
    diagnostics_counters: std::sync::Arc<DiagnosticsCounters>,
    /// Shutdown sender used by `POST /api/v1/system/shutdown` (set at startup)
    shutdown_tx: std::sync::OnceLock<watch::Sender<bool>>,
}

impl std::fmt::Debug for HubState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubState")
            .field("listen_addr", &self.inner.options.listen_addr)
            .finish()
    }
}

impl HubState {
    /// Registers the shutdown sender used by `POST /api/v1/system/shutdown`.
    pub(crate) fn set_shutdown_sender(&self, sender: watch::Sender<bool>) {
        fxg_protocol::discard_with!(
            self.inner.shutdown_tx.set(sender),
            "register the hub shutdown sender"
        );
    }

    /// Requests a graceful hub shutdown.
    pub(crate) fn request_shutdown(&self) {
        if let Some(sender) = self.inner.shutdown_tx.get() {
            fxg_protocol::discard_with!(sender.send(true), "request hub shutdown from the API");
        }
    }

    /// Opens `hub.db`, loads the Web access token and initializes the state.
    pub async fn new(options: HubOptions) -> Result<Self, HubError> {
        options.paths.ensure_dirs()?;
        let db = Db::open(&options.paths.db_path(), Role::Hub).await?;
        let reconciled = db.reconcile_hub_startup().await?;
        if reconciled.offline_nodes
            + reconciled.terminated_ephemeral_nodes
            + reconciled.pruned_bindings
            + reconciled.stopped_sessions
            > 0
        {
            tracing::info!(
                offline_nodes = reconciled.offline_nodes,
                terminated_ephemeral_nodes = reconciled.terminated_ephemeral_nodes,
                pruned_bindings = reconciled.pruned_bindings,
                stopped_sessions = reconciled.stopped_sessions,
                "reconciled stale node and session state after hub restart"
            );
        }
        let auth_token = auth::load_or_create_token(&options.paths.auth_token_path())?;
        let (client_events, _) = broadcast::channel(CLIENT_EVENT_CAPACITY);
        let hub = NodeHub::new(db.clone(), client_events.clone());
        let push = PushService::load_or_create(&options.paths)
            .map_err(|err| HubError::Hub(format!("web push init failed: {err}")))?;
        let hub_settings = db.ensure_hub_settings().await?;
        push.set_subject(hub_settings.vapid_subject.as_deref());
        // Seed completion-notification tracking so a turn that started before the hub
        // restarted still produces a notification when it ends.
        let running_turns = RunningTurns::from_session_ids(
            db.list_session_ids(&fxg_db::SessionFilter {
                statuses: vec![fxg_protocol::common::SessionStatus::Running],
                archive_state: fxg_protocol::common::ArchiveState::All,
                ..fxg_db::SessionFilter::default()
            })
            .await?
            .into_iter()
            .map(|session_id| session_id.as_str().to_owned()),
        );
        let provisioners = ProvisionerManager::new(options.paths.clone(), db.provisioners().await?);
        Ok(Self {
            inner: Arc::new(HubInner {
                db,
                auth_token: std::sync::RwLock::new(auth_token),
                hub,
                options,
                client_events,
                push,
                running_turns,
                provisioners,
                diagnostics_counters: std::sync::Arc::new(DiagnosticsCounters::new()),
                shutdown_tx: std::sync::OnceLock::new(),
            }),
        })
    }

    /// Temporary VM provisioner management.
    pub fn provisioners(&self) -> &ProvisionerManager {
        &self.inner.provisioners
    }

    /// `hub.db`.
    pub fn db(&self) -> &Db {
        &self.inner.db
    }

    /// Node connection registry.
    pub fn hub(&self) -> &NodeHub {
        &self.inner.hub
    }

    /// Executes a generic node RPC with a fresh correlation ID.
    async fn node_rpc(
        &self,
        node_id: &NodeId,
        request: NodeRpcRequest,
    ) -> Result<NodeRpcResponse, ApiError> {
        self.execute_node_rpc(node_id, request, None).await
    }

    /// VAPID Web Push delivery service.
    pub fn push(&self) -> &PushService {
        &self.inner.push
    }

    /// Tracks sessions whose turn is running (for completion notifications).
    pub(crate) fn running_turns(&self) -> &RunningTurns {
        &self.inner.running_turns
    }

    /// Process-local delivery counters exposed by diagnostics.
    pub fn diagnostics_counters(&self) -> &DiagnosticsCounters {
        &self.inner.diagnostics_counters
    }

    /// Shared counter handle for spawned tasks.
    pub fn diagnostics_counters_arc(&self) -> std::sync::Arc<DiagnosticsCounters> {
        std::sync::Arc::clone(&self.inner.diagnostics_counters)
    }

    /// Subscribes to live events for Client WS.
    pub fn subscribe_client_events(&self) -> broadcast::Receiver<ClientEvent> {
        self.inner.client_events.subscribe()
    }

    /// Broadcasts a process-local client event to connected WebSocket clients.
    pub fn publish_client_event(&self, event: ClientEvent) {
        fxg_protocol::discard_with!(
            self.inner.client_events.send(event),
            "broadcast a client event"
        );
    }

    /// Startup options.
    pub fn options(&self) -> &HubOptions {
        &self.inner.options
    }

    /// Web access token.
    pub fn auth_token(&self) -> String {
        self.inner
            .auth_token
            .read()
            .expect("auth token poisoned")
            .clone()
    }

    /// Regenerates the Web access token and saves it to disk.
    ///
    /// The old token (Bearer / the role's session cookie) is invalidated immediately.
    pub fn rotate_auth_token(&self) -> std::io::Result<String> {
        let token = auth::generate_token();
        auth::save_token(&self.inner.options.paths.auth_token_path(), &token)?;
        *self.inner.auth_token.write().expect("auth token poisoned") = token.clone();
        Ok(token)
    }

    /// Records an audit log entry in `hub.db.audit_logs` (failures only warn).
    pub async fn record_audit(
        &self,
        action: fxg_protocol::common::AuditAction,
        client: &ClientInfo,
        session_id: Option<&str>,
        details: impl Into<fxg_protocol::common::RawJson>,
    ) {
        let audit =
            fxg_db::AuditLogRecord::new(action, client.ip.clone(), client.auth_subject.clone())
                .with_session(session_id)
                .with_user_agent(client.user_agent.as_deref())
                .with_details(details);
        self.inner.db.record_audit(&audit).await;
    }
}

mod api_impl;
mod sessions;
pub(crate) mod settings;
