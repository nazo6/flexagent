//! Hub diagnostics (`GET /api/v1/diagnostics`).

use std::path::Path;

use fxg_protocol::client_api::DiagnosticsResponse;
use fxg_protocol::common::{ComponentHealth, ComponentName, ComponentState, SystemStatus};
use fxg_protocol::util::now_ms;

use crate::state::HubState;

/// Free disk space below this is degraded (bytes).
const DISK_DEGRADED_BYTES: u64 = 1024 * 1024 * 1024;
/// Free disk space below this is an error (bytes).
const DISK_ERROR_BYTES: u64 = 100 * 1024 * 1024;

/// Builds the component health snapshot for the hub.
async fn build_system_status(hub: &HubState) -> SystemStatus {
    let now = now_ms();
    let mut components = Vec::new();

    match hub.db().health_check().await {
        Ok(()) => {
            components.push(ComponentHealth::ok(ComponentName::Db, now));
            components.push(ComponentHealth::ok(ComponentName::Migrations, now));
        }
        Err(err) => {
            let message = format!("database unavailable: {err}");
            components.push(ComponentHealth::failed(
                ComponentName::Db,
                ComponentState::Error,
                &message,
                now,
            ));
            components.push(ComponentHealth::failed(
                ComponentName::Migrations,
                ComponentState::Error,
                message,
                now,
            ));
        }
    }

    components.push(ComponentHealth::ok(ComponentName::Http, now));
    components.push(ComponentHealth::ok(ComponentName::Hub, now));
    components.push(disk_health(&hub.options().paths.data_dir(), now));

    SystemStatus {
        checked_at: now,
        components,
        counters: hub.diagnostics_counters().snapshot(),
    }
}

/// Free-space check of the data directory.
fn disk_health(home: &Path, now: i64) -> ComponentHealth {
    match fs4::available_space(home) {
        Ok(available) if available < DISK_ERROR_BYTES => ComponentHealth::failed(
            ComponentName::Disk,
            ComponentState::Error,
            format!("only {available} bytes are free in the data directory"),
            now,
        ),
        Ok(available) if available < DISK_DEGRADED_BYTES => ComponentHealth::failed(
            ComponentName::Disk,
            ComponentState::Degraded,
            format!("only {available} bytes are free in the data directory"),
            now,
        ),
        Ok(_) => ComponentHealth::ok(ComponentName::Disk, now),
        Err(err) => ComponentHealth::failed(
            ComponentName::Disk,
            ComponentState::NotMeasured,
            format!("failed to read free disk space: {err}"),
            now,
        ),
    }
}

/// Builds the hub diagnostics response (`GET /api/v1/diagnostics`).
pub(crate) async fn build_diagnostics(hub: &HubState) -> DiagnosticsResponse {
    DiagnosticsResponse {
        node_id: "hub".to_owned(),
        generated_at: now_ms(),
        agents: Vec::new(),
        node_log: Some(
            hub.options()
                .paths
                .log_path()
                .to_string_lossy()
                .into_owned(),
        ),
        health: build_system_status(hub).await,
    }
}
