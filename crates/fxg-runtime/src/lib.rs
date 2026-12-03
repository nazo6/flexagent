//! Shared process runtime helpers for FlexAgent (`fxg-hub`, `fxg-node`, `fxg-cli`).
//!
//! Keeps low-level process lifecycle, token persistence, address publication,
//! delivery counters, log file discovery, and loopback host validation free of
//! any HTTP router or UI asset dependencies.

pub mod addr;
pub mod auth;
pub mod counters;
pub mod host;
pub mod logs;
pub mod shutdown;

pub use addr::AddressFile;
pub use counters::{CounterKind, DiagnosticsCounters};
pub use host::{is_allowed_host, is_loopback_host};
pub use logs::resolve_log_file;
