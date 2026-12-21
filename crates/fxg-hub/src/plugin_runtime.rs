//! Embedded QuickJS background workers for hub plugins.
//!
//! A background plugin declares `worker` in its manifest. When enabled and
//! granted the `background` permission, the hub starts one dedicated OS thread
//! with its own QuickJS runtime and injects a minimal `fxg` host object:
//!
//! - `fxg.log(message)`
//! - `fxg.storage.get(key)` / `fxg.storage.set(key, value)` (`storage`)
//! - `fxg.sessions.list(limit)` (`sessions.read`)
//! - `fxg.rpc.handle(method, handler)` (called from the UI through the hub)
//!
//! Scripts may define `onEvent(topic, event)` for subscribed topics and
//! `onPromptBeforeSend(prompt)` to deny prompts. QuickJS has no filesystem,
//! network or env access: only the host functions above are reachable, and
//! each checks the permissions the user granted to that plugin. Calls are
//! bounded by a wall-clock interrupt deadline and a memory cap; a failing
//! worker is isolated in its thread and never blocks event ingestion.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use fxg_db::Db;
use fxg_protocol::common::{ArchiveState, ClientSource, PromptInput, RawJson};
use fxg_protocol::events::SessionEventEnvelope;
use fxg_protocol::paths::Paths;
use fxg_protocol::plugin::{
    PLUGIN_KV_VALUE_MAX_BYTES, PLUGIN_RPC_RESULT_MAX_BYTES, PluginEventTopic, PluginHook,
    PluginManifest, PluginPermission, PluginRuntimeKind, PluginSummary, is_valid_plugin_kv_key,
};
use fxg_protocol::util::now_ms;
use fxg_protocol::{PluginId, SessionId};
use rquickjs::{Context, Ctx, Exception, Function, Runtime as QuickJsRuntime};
use tokio::sync::{mpsc, oneshot};

/// Per-plugin QuickJS heap limit.
const WORKER_MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
/// QuickJS stack limit per plugin.
const WORKER_MAX_STACK_BYTES: usize = 512 * 1024;
/// Deadline for one event / hook callback or initial script evaluation.
const JS_CALL_DEADLINE_MS: u64 = 500;
/// Deadline for top-level script initialization.
const JS_INIT_DEADLINE_MS: u64 = 2_000;
/// Deadline for one RPC handler invocation.
const JS_RPC_DEADLINE_MS: u64 = 1_000;
/// Maximum time the hub waits for a prompt hook before treating it as allow.
const PROMPT_HOOK_TIMEOUT: Duration = Duration::from_millis(750);
/// Maximum time an RPC caller waits for a worker handler.
const WORKER_RPC_TIMEOUT: Duration = Duration::from_millis(1_500);
/// Maximum number of sessions returned to a worker.
const WORKER_SESSIONS_MAX_LIMIT: u32 = 50;
/// Default number of sessions returned to a worker.
const WORKER_SESSIONS_DEFAULT_LIMIT: u32 = 20;

/// JavaScript prelude defining the ergonomic `fxg` API and dispatchers.
const PRELUDE: &str = r#"
(function () {
  const rpcHandlers = new Map();
  globalThis.fxg = Object.freeze({
    log(message) {
      __fxg_log(String(message));
    },
    storage: Object.freeze({
      get(key) {
        const raw = __fxg_storage_get(String(key));
        return JSON.parse(raw);
      },
      set(key, value) {
        __fxg_storage_set(String(key), JSON.stringify(value === undefined ? null : value));
      },
    }),
    sessions: Object.freeze({
      list(limit) {
        const raw = __fxg_sessions_list(limit === undefined ? 20 : Number(limit));
        return JSON.parse(raw);
      },
    }),
    rpc: Object.freeze({
      handle(method, handler) {
        if (typeof method !== "string" || method.length === 0) {
          throw new Error("RPC_METHOD_INVALID: method must be a non-empty string");
        }
        if (typeof handler !== "function") {
          throw new Error("RPC_HANDLER_INVALID: handler must be a function");
        }
        rpcHandlers.set(method, handler);
      },
    }),
  });

  globalThis.__fxg_dispatch_event = function (topic, payloadJson) {
    if (typeof globalThis.onEvent === "function") {
      globalThis.onEvent(topic, JSON.parse(payloadJson));
    }
  };

  globalThis.__fxg_dispatch_prompt_hook = function (payloadJson) {
    if (typeof globalThis.onPromptBeforeSend !== "function") {
      return JSON.stringify({ allow: true, reason: null });
    }
    const result = globalThis.onPromptBeforeSend(JSON.parse(payloadJson));
    if (result === false) {
      return JSON.stringify({ allow: false, reason: "denied by plugin hook" });
    }
    if (result && typeof result === "object") {
      return JSON.stringify({
        allow: result.allow !== false,
        reason: result.reason === undefined || result.reason === null ? null : String(result.reason),
      });
    }
    return JSON.stringify({ allow: true, reason: null });
  };

  globalThis.__fxg_dispatch_rpc = function (method, paramsJson) {
    const handler = rpcHandlers.get(method);
    if (typeof handler !== "function") {
      throw new Error("RPC_METHOD_NOT_FOUND: " + method);
    }
    const result = handler(JSON.parse(paramsJson));
    const encoded = JSON.stringify(result === undefined ? null : result);
    return encoded === undefined ? "null" : encoded;
  };
})();
"#;

/// Decision returned by a plugin from `onPromptBeforeSend`.
#[derive(Debug, Clone, serde::Deserialize)]
struct PromptHookDecision {
    #[serde(default = "default_allow")]
    allow: bool,
    #[serde(default)]
    reason: Option<String>,
}

fn default_allow() -> bool {
    true
}

/// Commands delivered to one QuickJS worker thread.
enum WorkerCommand {
    Event {
        topic: PluginEventTopic,
        payload_json: String,
    },
    PromptBeforeSend {
        payload_json: String,
        respond: oneshot::Sender<Result<PromptHookDecision, String>>,
    },
    Rpc {
        method: String,
        params_json: String,
        respond: oneshot::Sender<Result<String, String>>,
    },
    Shutdown,
}

/// Error returned when an RPC call to a plugin worker fails.
#[derive(Debug)]
pub(crate) enum PluginRpcError {
    /// No worker is running for the plugin (disabled, not started, or stopped).
    NotRunning,
    /// The worker did not answer within the RPC timeout.
    TimedOut,
    /// The script handler threw an error or returned an invalid / oversized value.
    Failed(String),
}

/// Clone of the worker's runtime metadata used by the manager for dispatch.
struct WorkerHandle {
    plugin_id: String,
    plugin_name: String,
    granted: Vec<PluginPermission>,
    events: Vec<PluginEventTopic>,
    hooks: Vec<PluginHook>,
    tx: mpsc::UnboundedSender<WorkerCommand>,
    stop: Arc<AtomicBool>,
}

#[derive(Clone)]
struct WorkerSnapshot {
    plugin_id: String,
    plugin_name: String,
    granted: Vec<PluginPermission>,
    events: Vec<PluginEventTopic>,
    hooks: Vec<PluginHook>,
    tx: mpsc::UnboundedSender<WorkerCommand>,
}

/// Shared hub-side plugin runtime supervisor.
#[derive(Clone)]
pub(crate) struct PluginRuntimeManager {
    inner: Arc<ManagerInner>,
}

struct ManagerInner {
    db: Db,
    paths: Paths,
    handle: tokio::runtime::Handle,
    workers: Mutex<HashMap<String, WorkerHandle>>,
}

/// Host-side state captured by the QuickJS host functions.
#[derive(Clone)]
struct WorkerHost {
    db: Db,
    plugin_id: PluginId,
    plugin_name: String,
    handle: tokio::runtime::Handle,
}

impl PluginRuntimeManager {
    /// Creates a manager bound to the hub database and data paths.
    pub(crate) fn new(db: Db, paths: Paths, handle: tokio::runtime::Handle) -> Self {
        Self {
            inner: Arc::new(ManagerInner {
                db,
                paths,
                handle,
                workers: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Starts workers for every enabled plugin with a runtime.
    pub(crate) fn sync_installed(&self, plugins: &[PluginSummary]) {
        for plugin in plugins {
            self.sync_plugin(plugin);
        }
    }

    /// Stops any existing worker for this plugin and starts a fresh one when
    /// the plugin is enabled, has a runtime, and was granted `background`.
    pub(crate) fn sync_plugin(&self, plugin: &PluginSummary) {
        let plugin_id = plugin.manifest.id.as_str().to_owned();
        self.stop_plugin(&plugin_id);
        if !plugin.enabled {
            return;
        }
        let Some(worker_config) = plugin.manifest.worker.as_ref() else {
            return;
        };
        if worker_config.runtime != PluginRuntimeKind::QuickJs {
            tracing::warn!(
                plugin_id,
                "unsupported plugin runtime kind: {}",
                worker_config.runtime
            );
            return;
        }
        if !plugin
            .granted_permissions
            .contains(&PluginPermission::Background)
        {
            return;
        }
        let script = match crate::plugins::read_installed_script(
            &self.inner.paths.plugins_dir(),
            &plugin.manifest.id,
            &worker_config.entry,
        ) {
            Ok(script) => script,
            Err(err) => {
                tracing::warn!(plugin_id, "failed to read plugin worker script: {err}");
                return;
            }
        };

        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = WorkerHandle {
            plugin_id: plugin_id.clone(),
            plugin_name: plugin.manifest.name.clone(),
            granted: plugin.granted_permissions.clone(),
            events: worker_config.events.clone(),
            hooks: worker_config.hooks.clone(),
            tx,
            stop: Arc::clone(&stop),
        };
        self.inner
            .workers
            .lock()
            .expect("plugin worker registry poisoned")
            .insert(plugin_id.clone(), worker);

        let host = WorkerHost {
            db: self.inner.db.clone(),
            plugin_id: plugin.manifest.id.clone(),
            plugin_name: plugin.manifest.name.clone(),
            handle: self.inner.handle.clone(),
        };
        let manifest = plugin.manifest.clone();
        let granted = plugin.granted_permissions.clone();
        let thread_name = format!("fxg-plugin-{plugin_id}");
        let thread_plugin_id = plugin_id.clone();
        let spawn_result = thread::Builder::new().name(thread_name).spawn(move || {
            if let Err(err) = run_worker(host, &manifest, granted, script, rx, stop) {
                tracing::error!(
                    plugin_id = thread_plugin_id.as_str(),
                    "plugin worker stopped with an error: {err}"
                );
            }
        });
        if let Err(err) = spawn_result {
            tracing::error!(
                plugin_id = plugin_id.as_str(),
                "failed to spawn plugin worker thread: {err}"
            );
            self.inner
                .workers
                .lock()
                .expect("plugin worker registry poisoned")
                .remove(plugin_id.as_str());
        }
    }

    /// Stops the worker for `plugin_id` (no-op when none is running).
    pub(crate) fn stop_plugin(&self, plugin_id: &str) {
        let worker = self
            .inner
            .workers
            .lock()
            .expect("plugin worker registry poisoned")
            .remove(plugin_id);
        if let Some(worker) = worker {
            worker.stop.store(true, Ordering::Relaxed);
            if let Err(err) = worker.tx.send(WorkerCommand::Shutdown) {
                tracing::debug!(
                    "plugin worker for {} already stopped: {err}",
                    worker.plugin_id
                );
            }
        }
    }

    fn snapshot_workers(&self) -> Vec<WorkerSnapshot> {
        self.inner
            .workers
            .lock()
            .expect("plugin worker registry poisoned")
            .values()
            .map(|worker| WorkerSnapshot {
                plugin_id: worker.plugin_id.clone(),
                plugin_name: worker.plugin_name.clone(),
                granted: worker.granted.clone(),
                events: worker.events.clone(),
                hooks: worker.hooks.clone(),
                tx: worker.tx.clone(),
            })
            .collect()
    }

    /// Queues a persisted session event for subscribed workers.
    ///
    /// Delivery is fire-and-forget: event ingestion must never wait for a
    /// plugin script.
    pub(crate) fn dispatch_session_event(&self, event: &SessionEventEnvelope, cursor: u64) {
        // JSON is the JS/worker boundary; the event envelope is already typed
        // by the protocol.
        let payload_json = match serde_json::to_string(&serde_json::json!({
            "cursor": cursor,
            "event": event,
        })) {
            Ok(payload) => payload,
            Err(err) => {
                tracing::warn!("failed to serialize plugin event payload: {err}");
                return;
            }
        };
        let topic = PluginEventTopic::SessionEventAppended;
        for worker in self.snapshot_workers() {
            if !worker.has_permission(&PluginPermission::EventsSubscribe)
                || !worker.events.contains(&topic)
            {
                continue;
            }
            if worker
                .tx
                .send(WorkerCommand::Event {
                    topic: topic.clone(),
                    payload_json: payload_json.clone(),
                })
                .is_err()
            {
                tracing::debug!(plugin_id = worker.plugin_id, "plugin worker is stopped");
            }
        }
    }

    /// Runs `onPromptBeforeSend` hooks in plugin-ID order.
    ///
    /// Returns a rejection reason when a plugin denies the prompt. Timeouts
    /// and script errors are logged and fail open (allow), so a broken plugin
    /// cannot lock up prompt sending.
    pub(crate) async fn check_prompt_before_send(
        &self,
        session_id: &SessionId,
        input: &PromptInput,
        client_source: &ClientSource,
    ) -> Option<String> {
        let payload_json = match serde_json::to_string(&serde_json::json!({
            "session_id": session_id.as_str(),
            "text": input.text,
            "attachment_count": input.attachments.len(),
            "client_source": client_source.as_str(),
        })) {
            Ok(payload) => payload,
            Err(err) => {
                tracing::warn!("failed to serialize prompt hook payload: {err}");
                return None;
            }
        };
        let hook = PluginHook::PromptBeforeSend;
        let mut workers: Vec<WorkerSnapshot> = self
            .snapshot_workers()
            .into_iter()
            .filter(|worker| {
                worker.has_permission(&PluginPermission::HooksPromptBeforeSend)
                    && worker.hooks.contains(&hook)
            })
            .collect();
        workers.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));

        for worker in workers {
            let (respond, response) = oneshot::channel();
            if worker
                .tx
                .send(WorkerCommand::PromptBeforeSend {
                    payload_json: payload_json.clone(),
                    respond,
                })
                .is_err()
            {
                continue;
            }
            match tokio::time::timeout(PROMPT_HOOK_TIMEOUT, response).await {
                Ok(Ok(Ok(decision))) => {
                    if !decision.allow {
                        let reason = decision
                            .reason
                            .filter(|reason| !reason.trim().is_empty())
                            .unwrap_or_else(|| "denied by plugin hook".to_owned());
                        return Some(format!(
                            "Blocked by plugin {}: {}",
                            worker.plugin_name, reason
                        ));
                    }
                }
                Ok(Ok(Err(err))) => {
                    tracing::warn!(
                        plugin_id = worker.plugin_id,
                        "prompt hook failed; allowing prompt: {err}"
                    );
                }
                Ok(Err(_)) => {
                    tracing::warn!(
                        plugin_id = worker.plugin_id,
                        "prompt hook worker dropped; allowing prompt"
                    );
                }
                Err(_) => {
                    tracing::warn!(
                        plugin_id = worker.plugin_id,
                        "prompt hook timed out; allowing prompt"
                    );
                }
            }
        }
        None
    }

    /// Calls a handler registered with `fxg.rpc.handle` in the plugin worker.
    ///
    /// The caller checks the plugin's granted permissions before invoking this.
    pub(crate) async fn call_plugin_rpc(
        &self,
        plugin_id: &str,
        method: &str,
        params_json: String,
    ) -> Result<String, PluginRpcError> {
        let worker = {
            let workers = self
                .inner
                .workers
                .lock()
                .expect("plugin worker registry poisoned");
            workers
                .get(plugin_id)
                .map(|worker| (worker.tx.clone(), worker.granted.clone()))
        };
        let Some((tx, granted)) = worker else {
            return Err(PluginRpcError::NotRunning);
        };
        if !granted.contains(&PluginPermission::Background) {
            return Err(PluginRpcError::Failed(
                "background permission is not granted".to_owned(),
            ));
        }
        let (respond, response) = oneshot::channel();
        if let Err(err) = tx.send(WorkerCommand::Rpc {
            method: method.to_owned(),
            params_json,
            respond,
        }) {
            tracing::debug!(plugin_id, "plugin worker RPC channel closed: {err}");
            return Err(PluginRpcError::NotRunning);
        }
        match tokio::time::timeout(WORKER_RPC_TIMEOUT, response).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(err))) => Err(PluginRpcError::Failed(err)),
            Ok(Err(_)) => Err(PluginRpcError::NotRunning),
            Err(_) => {
                tracing::warn!(plugin_id, method, "plugin RPC handler timed out");
                Err(PluginRpcError::TimedOut)
            }
        }
    }
}

impl Drop for ManagerInner {
    fn drop(&mut self) {
        let workers: Vec<WorkerHandle> = self
            .workers
            .lock()
            .expect("plugin worker registry poisoned")
            .drain()
            .map(|(_, worker)| worker)
            .collect();
        for worker in workers {
            worker.stop.store(true, Ordering::Relaxed);
            if let Err(err) = worker.tx.send(WorkerCommand::Shutdown) {
                tracing::debug!(
                    "plugin worker for {} already stopped: {err}",
                    worker.plugin_id
                );
            }
        }
    }
}

impl WorkerSnapshot {
    fn has_permission(&self, permission: &PluginPermission) -> bool {
        self.granted.contains(permission)
    }
}

fn deadline_ms() -> u64 {
    u64::try_from(now_ms()).unwrap_or(0)
}

fn arm_deadline(deadline: &AtomicU64, budget_ms: u64) {
    deadline.store(deadline_ms().saturating_add(budget_ms), Ordering::Relaxed);
}

fn describe_js_error(ctx: &Ctx<'_>, err: rquickjs::Error) -> String {
    if matches!(err, rquickjs::Error::Exception) {
        let caught = ctx.catch();
        if let Some(exception) = caught.as_exception()
            && let Some(message) = exception.message()
        {
            return message;
        }
        return "JavaScript exception".to_owned();
    }
    format!("{err:?}")
}

fn run_worker(
    host: WorkerHost,
    manifest: &PluginManifest,
    granted: Vec<PluginPermission>,
    script: String,
    mut rx: mpsc::UnboundedReceiver<WorkerCommand>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let runtime = QuickJsRuntime::new().map_err(|err| format!("QuickJS init failed: {err:?}"))?;
    runtime.set_memory_limit(WORKER_MEMORY_LIMIT_BYTES);
    runtime.set_max_stack_size(WORKER_MAX_STACK_BYTES);
    let deadline = Arc::new(AtomicU64::new(0));
    let interrupt_stop = Arc::clone(&stop);
    let interrupt_deadline = Arc::clone(&deadline);
    runtime.set_interrupt_handler(Some(Box::new(move || {
        interrupt_stop.load(Ordering::Relaxed) || {
            let limit = interrupt_deadline.load(Ordering::Relaxed);
            limit != 0 && deadline_ms() >= limit
        }
    })));
    let ctx = Context::full(&runtime).map_err(|err| format!("QuickJS context failed: {err:?}"))?;

    let setup = ctx.with(|ctx| -> rquickjs::Result<()> {
        install_host_api(&ctx, &host, &granted)?;
        ctx.eval::<(), _>(PRELUDE)?;
        Ok(())
    });
    if let Err(err) = setup {
        let message = ctx.with(|ctx| describe_js_error(&ctx, err));
        tracing::error!(
            plugin_id = host.plugin_id.as_str(),
            "failed to initialize plugin worker runtime: {message}"
        );
        return Err(message);
    }

    arm_deadline(&deadline, JS_INIT_DEADLINE_MS);
    let eval_result = ctx.with(|ctx| ctx.eval::<(), _>(script));
    deadline.store(0, Ordering::Relaxed);
    if let Err(err) = eval_result {
        let message = ctx.with(|ctx| describe_js_error(&ctx, err));
        tracing::error!(
            plugin_id = host.plugin_id.as_str(),
            "failed to evaluate plugin script: {message}"
        );
        return Err(message);
    }
    tracing::info!(
        plugin_id = host.plugin_id.as_str(),
        plugin = manifest.name,
        "plugin worker started"
    );

    while let Some(command) = rx.blocking_recv() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match command {
            WorkerCommand::Shutdown => break,
            WorkerCommand::Event {
                topic,
                payload_json,
            } => {
                arm_deadline(&deadline, JS_CALL_DEADLINE_MS);
                let result = ctx.with(|ctx| -> rquickjs::Result<()> {
                    let dispatch: Function = ctx.globals().get("__fxg_dispatch_event")?;
                    let _: rquickjs::Value = dispatch.call((topic.as_str(), payload_json))?;
                    Ok(())
                });
                deadline.store(0, Ordering::Relaxed);
                if let Err(err) = result {
                    let message = ctx.with(|ctx| describe_js_error(&ctx, err));
                    tracing::warn!(
                        plugin_id = host.plugin_id.as_str(),
                        topic = topic.as_str(),
                        "plugin event handler failed: {message}"
                    );
                }
            }
            WorkerCommand::PromptBeforeSend {
                payload_json,
                respond,
            } => {
                arm_deadline(&deadline, JS_CALL_DEADLINE_MS);
                let result = ctx.with(|ctx| -> rquickjs::Result<String> {
                    let dispatch: Function = ctx.globals().get("__fxg_dispatch_prompt_hook")?;
                    dispatch.call((payload_json,))
                });
                deadline.store(0, Ordering::Relaxed);
                let outcome = match result {
                    Ok(json) => serde_json::from_str::<PromptHookDecision>(&json)
                        .map_err(|err| format!("invalid hook decision JSON: {err}")),
                    Err(err) => Err(ctx.with(|ctx| describe_js_error(&ctx, err))),
                };
                if respond.send(outcome).is_err() {
                    tracing::debug!(
                        plugin_id = host.plugin_id.as_str(),
                        "prompt hook response receiver already closed"
                    );
                }
            }
            WorkerCommand::Rpc {
                method,
                params_json,
                respond,
            } => {
                arm_deadline(&deadline, JS_RPC_DEADLINE_MS);
                let result = ctx.with(|ctx| -> rquickjs::Result<String> {
                    let dispatch: Function = ctx.globals().get("__fxg_dispatch_rpc")?;
                    dispatch.call((method.as_str(), params_json))
                });
                deadline.store(0, Ordering::Relaxed);
                let outcome = match result {
                    Ok(json) if json.len() > PLUGIN_RPC_RESULT_MAX_BYTES => Err(format!(
                        "plugin RPC result exceeds {PLUGIN_RPC_RESULT_MAX_BYTES} bytes"
                    )),
                    Ok(json) => Ok(json),
                    Err(err) => Err(ctx.with(|ctx| describe_js_error(&ctx, err))),
                };
                if respond.send(outcome).is_err() {
                    tracing::debug!(
                        plugin_id = host.plugin_id.as_str(),
                        "plugin RPC response receiver already closed"
                    );
                }
            }
        }
    }
    tracing::info!(plugin_id = host.plugin_id.as_str(), "plugin worker stopped");
    Ok(())
}

fn require_permission<'js>(
    ctx: &Ctx<'js>,
    granted: &[PluginPermission],
    permission: PluginPermission,
) -> rquickjs::Result<()> {
    if granted.contains(&permission) {
        Ok(())
    } else {
        Err(Exception::throw_message(
            ctx,
            &format!("PERMISSION_DENIED: {}", permission.as_str()),
        ))
    }
}

fn install_host_api<'js>(
    ctx: &Ctx<'js>,
    host: &WorkerHost,
    granted: &[PluginPermission],
) -> rquickjs::Result<()> {
    let storage_get_host = host.clone();
    let storage_get_granted = granted.to_vec();
    let storage_get = Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>, key: String| -> rquickjs::Result<String> {
            require_permission(&ctx, &storage_get_granted, PluginPermission::Storage)?;
            if !is_valid_plugin_kv_key(&key) {
                return Err(Exception::throw_message(&ctx, "invalid storage key"));
            }
            let value = storage_get_host
                .handle
                .block_on(fxg_db::plugins::get_plugin_kv(
                    storage_get_host.db.pool(),
                    &storage_get_host.plugin_id,
                    &key,
                ))
                .map_err(|err| {
                    Exception::throw_message(&ctx, &format!("storage read failed: {err}"))
                })?;
            match value {
                Some(raw) => serde_json::to_string(&raw.0).map_err(|err| {
                    Exception::throw_message(&ctx, &format!("storage encode failed: {err}"))
                }),
                None => Ok("null".to_owned()),
            }
        },
    )?;
    ctx.globals().set("__fxg_storage_get", storage_get)?;

    let storage_set_host = host.clone();
    let storage_set_granted = granted.to_vec();
    let storage_set = Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>, key: String, value_json: String| -> rquickjs::Result<()> {
            require_permission(&ctx, &storage_set_granted, PluginPermission::Storage)?;
            if !is_valid_plugin_kv_key(&key) {
                return Err(Exception::throw_message(&ctx, "invalid storage key"));
            }
            let value: serde_json::Value = serde_json::from_str(&value_json)
                .map_err(|err| Exception::throw_message(&ctx, &format!("invalid JSON: {err}")))?;
            let serialized_len = serde_json::to_string(&value)
                .map_err(|err| Exception::throw_message(&ctx, &format!("invalid JSON: {err}")))?
                .len();
            if serialized_len > PLUGIN_KV_VALUE_MAX_BYTES {
                return Err(Exception::throw_message(
                    &ctx,
                    &format!("storage value exceeds {PLUGIN_KV_VALUE_MAX_BYTES} bytes"),
                ));
            }
            storage_set_host
                .handle
                .block_on(fxg_db::plugins::set_plugin_kv(
                    storage_set_host.db.pool(),
                    &storage_set_host.plugin_id,
                    &key,
                    &RawJson::new(value),
                    now_ms(),
                ))
                .map_err(|err| {
                    Exception::throw_message(&ctx, &format!("storage write failed: {err}"))
                })?;
            Ok(())
        },
    )?;
    ctx.globals().set("__fxg_storage_set", storage_set)?;

    let sessions_host = host.clone();
    let sessions_granted = granted.to_vec();
    let sessions_list = Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>, limit: f64| -> rquickjs::Result<String> {
            require_permission(&ctx, &sessions_granted, PluginPermission::SessionsRead)?;
            let limit = if limit.is_finite() {
                limit
                    .trunc()
                    .clamp(1.0, f64::from(WORKER_SESSIONS_MAX_LIMIT)) as u32
            } else {
                WORKER_SESSIONS_DEFAULT_LIMIT
            };
            let page = sessions_host
                .handle
                .block_on(sessions_host.db.list_session_page(&fxg_db::SessionFilter {
                    archive_state: ArchiveState::Active,
                    limit: Some(limit),
                    ..fxg_db::SessionFilter::default()
                }))
                .map_err(|err| {
                    Exception::throw_message(&ctx, &format!("session query failed: {err}"))
                })?;
            let sessions: Vec<serde_json::Value> = page
                .sessions
                .iter()
                .map(|session| {
                    serde_json::json!({
                        "session_id": session.session_id.as_str(),
                        "title": session.title,
                        "status": session.status.as_str(),
                        "agent_id": session.agent_id,
                        "updated_at": session.updated_at,
                    })
                })
                .collect();
            serde_json::to_string(&sessions).map_err(|err| {
                Exception::throw_message(&ctx, &format!("session encode failed: {err}"))
            })
        },
    )?;
    ctx.globals().set("__fxg_sessions_list", sessions_list)?;

    let log_host = host.clone();
    let log_fn = Function::new(
        ctx.clone(),
        move |_ctx: Ctx<'js>, message: String| -> rquickjs::Result<()> {
            tracing::info!(
                plugin_id = log_host.plugin_id.as_str(),
                plugin = log_host.plugin_name.as_str(),
                "plugin: {message}"
            );
            Ok(())
        },
    )?;
    ctx.globals().set("__fxg_log", log_fn)?;
    Ok(())
}

/// Convenience used by tests and host wiring: lists worker IDs currently loaded.
#[cfg(test)]
impl PluginRuntimeManager {
    fn running_plugin_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .inner
            .workers
            .lock()
            .expect("plugin worker registry poisoned")
            .keys()
            .cloned()
            .collect();
        ids.sort();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fxg_protocol::paths::Role;
    use fxg_protocol::plugin::{
        PluginCapabilities, PluginRuntimeKind, PluginSessionCapability, PluginWorker,
    };
    use fxg_protocol::{PluginId, SessionId};
    use std::time::Duration;

    fn background_manifest() -> PluginManifest {
        PluginManifest {
            id: PluginId::new("quickjs-demo"),
            name: "QuickJS Demo".to_owned(),
            version: "0.1.0".to_owned(),
            api_version: 1,
            description: String::new(),
            ui: None,
            worker: Some(PluginWorker {
                runtime: PluginRuntimeKind::QuickJs,
                entry: "worker.js".to_owned(),
                events: vec![PluginEventTopic::SessionEventAppended],
                hooks: vec![PluginHook::PromptBeforeSend],
            }),
            capabilities: PluginCapabilities {
                storage: true,
                sessions: vec![PluginSessionCapability::Read],
                composer: Vec::new(),
            },
        }
    }

    fn summary(manifest: PluginManifest, granted: Vec<PluginPermission>) -> PluginSummary {
        let requested_permissions = manifest.requested_permissions();
        PluginSummary {
            manifest,
            requested_permissions,
            granted_permissions: granted,
            enabled: true,
            installed_at: 1,
            updated_at: 1,
        }
    }

    async fn wait_for_kv(
        db: &Db,
        plugin_id: &PluginId,
        key: &str,
        expected: serde_json::Value,
    ) -> serde_json::Value {
        for _ in 0..100 {
            if let Some(value) = fxg_db::plugins::get_plugin_kv(db.pool(), plugin_id, key)
                .await
                .expect("get kv")
                && value.0 == expected
            {
                return value.0;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("timed out waiting for plugin KV {key}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn quickjs_worker_starts_handles_events_and_prompt_hooks() {
        let home = tempfile::tempdir().expect("tempdir");
        let paths = Paths::portable(home.path(), Role::Hub);
        let db = Db::open_in_memory(Role::Hub).await.expect("db");
        let manifest = background_manifest();
        let plugin_dir = paths.plugins_dir().join(manifest.id.as_str());
        std::fs::create_dir_all(&plugin_dir).expect("plugin dir");
        std::fs::write(
            plugin_dir.join("worker.js"),
            r#"
fxg.storage.set("started", true);
function onEvent(topic, event) {
  const count = (fxg.storage.get("count") ?? 0) + 1;
  fxg.storage.set("count", count);
  fxg.storage.set("last_topic", topic);
  fxg.storage.set("session_count", fxg.sessions.list(5).length);
}
function onPromptBeforeSend(prompt) {
  if (prompt.text.includes("BLOCK_ME")) {
    return { allow: false, reason: "contains BLOCK_ME" };
  }
  return { allow: true };
}
fxg.rpc.handle("echo", function (params) {
  return { value: params.value, count: fxg.sessions.list(5).length };
});
"#,
        )
        .expect("script");
        let granted = manifest.requested_permissions();
        fxg_db::plugins::insert_plugin(db.pool(), &manifest, &granted, 1)
            .await
            .expect("insert plugin");

        let manager =
            PluginRuntimeManager::new(db.clone(), paths, tokio::runtime::Handle::current());
        manager.sync_installed(&[summary(manifest.clone(), granted)]);
        assert_eq!(manager.running_plugin_ids(), vec!["quickjs-demo"]);
        wait_for_kv(&db, &manifest.id, "started", serde_json::json!(true)).await;

        let event = SessionEventEnvelope {
            event_id: fxg_protocol::EventId::new("event-1"),
            session_id: SessionId::new("session-1"),
            node_seq: 1,
            created_at: 1,
            payload: fxg_protocol::events::UnifiedEventPayload::UserMessage {
                text: "hello".to_owned(),
                attachments: Vec::new(),
                client_source: ClientSource::Web,
                agent_message_id: None,
            },
        };
        manager.dispatch_session_event(&event, 42);
        wait_for_kv(&db, &manifest.id, "count", serde_json::json!(1)).await;
        wait_for_kv(
            &db,
            &manifest.id,
            "last_topic",
            serde_json::json!("session.event_appended"),
        )
        .await;
        wait_for_kv(&db, &manifest.id, "session_count", serde_json::json!(0)).await;

        let allowed = manager
            .check_prompt_before_send(
                &SessionId::new("session-1"),
                &PromptInput::text("hello"),
                &ClientSource::Web,
            )
            .await;
        assert!(allowed.is_none());
        let denied = manager
            .check_prompt_before_send(
                &SessionId::new("session-1"),
                &PromptInput::text("please BLOCK_ME now"),
                &ClientSource::Web,
            )
            .await;
        assert_eq!(
            denied.as_deref(),
            Some("Blocked by plugin QuickJS Demo: contains BLOCK_ME")
        );

        let rpc = manager
            .call_plugin_rpc("quickjs-demo", "echo", r#"{"value":7}"#.to_owned())
            .await
            .expect("rpc result");
        let rpc: serde_json::Value = serde_json::from_str(&rpc).expect("rpc json");
        assert_eq!(rpc, serde_json::json!({ "value": 7, "count": 0 }));
        let missing = manager
            .call_plugin_rpc("quickjs-demo", "missing", "null".to_owned())
            .await;
        assert!(
            matches!(missing, Err(PluginRpcError::Failed(message)) if message.contains("RPC_METHOD_NOT_FOUND"))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn quickjs_worker_enforces_permissions_and_survives_a_runaway_handler() {
        let home = tempfile::tempdir().expect("tempdir");
        let paths = Paths::portable(home.path(), Role::Hub);
        let db = Db::open_in_memory(Role::Hub).await.expect("db");
        let manifest = background_manifest();
        let plugin_dir = paths.plugins_dir().join(manifest.id.as_str());
        std::fs::create_dir_all(&plugin_dir).expect("plugin dir");
        std::fs::write(
            plugin_dir.join("worker.js"),
            r#"
function onEvent(topic, event) {
  const count = (fxg.storage.get("count") ?? 0) + 1;
  fxg.storage.set("count", count);
  let sessionsDenied = false;
  try {
    fxg.sessions.list(5);
  } catch (error) {
    sessionsDenied = String(error.message).includes("PERMISSION_DENIED");
  }
  fxg.storage.set("sessions_denied", sessionsDenied);
  if (count === 1) {
    while (true) {}
  }
}
"#,
        )
        .expect("script");
        let granted = vec![
            PluginPermission::Background,
            PluginPermission::EventsSubscribe,
            PluginPermission::Storage,
        ];
        fxg_db::plugins::insert_plugin(db.pool(), &manifest, &granted, 1)
            .await
            .expect("insert plugin");
        let manager =
            PluginRuntimeManager::new(db.clone(), paths, tokio::runtime::Handle::current());
        manager.sync_installed(&[summary(manifest.clone(), granted)]);

        let event = SessionEventEnvelope {
            event_id: fxg_protocol::EventId::new("event-2"),
            session_id: SessionId::new("session-1"),
            node_seq: 2,
            created_at: 2,
            payload: fxg_protocol::events::UnifiedEventPayload::UserMessage {
                text: "hello".to_owned(),
                attachments: Vec::new(),
                client_source: ClientSource::Web,
                agent_message_id: None,
            },
        };
        manager.dispatch_session_event(&event, 43);
        wait_for_kv(&db, &manifest.id, "count", serde_json::json!(1)).await;
        wait_for_kv(
            &db,
            &manifest.id,
            "sessions_denied",
            serde_json::json!(true),
        )
        .await;

        // The first handler is killed by the QuickJS interrupt deadline; the
        // second event must still be processed afterwards.
        tokio::time::sleep(Duration::from_millis(700)).await;
        manager.dispatch_session_event(&event, 44);
        wait_for_kv(&db, &manifest.id, "count", serde_json::json!(2)).await;
        manager.stop_plugin(manifest.id.as_str());
    }
}
