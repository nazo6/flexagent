//! FlexAgent hub crate (`fxg-hub`).
//!
//! Contains the Axum Client API (`/api/v1/*`, `/api/v1/client/ws`, `/api/v1/pty/ws`),
//! the Node Hub (`/api/v1/node/ws`), event projection application, Web Push delivery,
//! (design: `docs/03-protocol-and-api.md` §2–§3).
//!
//! # Module layout
//!
//! - [`api`]: client REST / Client WS / PTY WS router, security middleware, and UI delivery
//! - [`hub`]: Node Hub (node pairing token auth, `NodeHello`/`ResyncRequest`, idempotent
//!   `EventBatchPush` application and ACK, command relay, PTY relay)
//! - [`push`]: VAPID Web Push delivery
//! - [`state`][]: shared state combining `hub.db` with the node connection registry
//! - [`Hub`] is the startup entry point (CLI `fxg hub start`)

pub mod api;
mod draft_blobs;
mod error;
pub mod hub;
mod plugin_runtime;
mod plugins;
mod process;
pub mod push;
pub mod state;

pub use api::{ApiError, ClientApiOptions, ClientCommand, ClientEvent, ClientInfo, client_router};
pub use error::HubError;
pub use process::Hub;
pub use state::{HubOptions, HubState};
