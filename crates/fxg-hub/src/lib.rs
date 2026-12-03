//! FlexAgent hub crate (`fxg-hub`).
//!
//! Contains the Axum Client API (`/api/v1/*`, `/api/v1/client/ws`, `/api/v1/pty/ws`),
//! the Node Hub (`/api/v1/node/ws`), event projection application, Web Push delivery,
//! and temporary VM provisioner management (design: `docs/03-protocol-and-api.md` §2–§3).
//!
//! # Module layout
//!
//! - [`api`]: client REST / Client WS / PTY WS router, security middleware, and UI delivery
//! - [`hub`]: Node Hub (node pairing token auth, `NodeHello`/`ResyncRequest`, idempotent
//!   `EventBatchPush` application and ACK, command relay, PTY relay)
//! - [`provisioner`][]: provisioner management for temporary VM / sandbox nodes (launches
//!   `fxg internal stdio` as a child process and uses stdin/stdout as the JSON Lines
//!   transport)
//! - [`push`]: VAPID Web Push delivery
//! - [`state`][]: shared state combining `hub.db` with the node connection registry
//! - [`Hub`] is the startup entry point (CLI `fxg hub start`)

// Migration baseline: remove this crate-level allow as Phase 1 of
// `docs/proposals/2026-11-08-type-safety-plan.md` lands.
#![allow(
    clippy::wildcard_enum_match_arm,
    reason = "type-safety migration baseline; see docs/06-type-safety.md"
)]

pub mod api;
mod error;
pub mod hub;
mod process;
pub mod provisioner;
pub mod push;
pub mod state;

pub use api::{ApiError, ClientApiOptions, ClientCommand, ClientEvent, ClientInfo, client_router};
pub use error::HubError;
pub use process::Hub;
pub use state::{HubOptions, HubState};
