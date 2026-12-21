//! FlexAgent SQLite schema management, event application engine, and shared query layer (`fxg-db`)
//!
//! `node.db` (each node) and `hub.db` (the hub) share the same schema
//! generated from [a single migration set](./migrations). The only differences are the
//! "row scope" and the "execution role" ([`Role`]).
//!
//! See
//! [`docs/02-database-schema.md`](https://github.com/nazo6/flexagent/blob/master/docs/02-database-schema.md)
//! for the design specification.
//!
//! # Module layout
//!
//! - `events`: event application engine (idempotent append + projection update) and rebuild
//! - `outbox`: watermark-based outbox extraction and ACK watermark updates
//! - `queries`: client-facing query layer shared by Local Node / Central Server
//! - `registration`: upsert for node self-registration and project binding
//! - `audit`: audit log recording
//! - `organization`: session archive / pin metadata (hub-owned, not event log)
//! - `push`: Web Push subscription management
//! - `searchable`: FTS5 `searchable_text` generation logic
//!
//! # SQL conventions
//!
//! SQL must use `sqlx::query!` / `query_as!` / `query_scalar!` (compile-time verification).
//! Runtime string SQL is limited to documented exceptions: the session-list filter
//! (`QueryBuilder` for its optional filters, see `queries` module docs) and special syntax
//! such as FTS5 `MATCH`. The `.sqlx/` directory for offline builds is generated with
//! `cargo sqlx prepare` and committed (`SQLX_OFFLINE=true`).

#![warn(missing_docs)]

pub mod audit;
pub mod backup;
pub mod drafts;
pub mod error;
pub mod events;
pub mod organization;
pub mod outbox;
pub mod plugins;
pub mod push;
pub mod queries;
pub mod registration;
pub mod searchable;
pub mod secrets;
pub mod settings;

mod db;

pub use db::Db;
pub use error::DbError;
pub use fxg_protocol::paths::Role;

// Re-exported types (keeps imports on the caller side short)
pub use audit::AuditLogRecord;
pub use events::{AppendedEvent, ApplyOutcome};
pub use outbox::{OutboxCursor, OutboxPage, SessionOutboxBatch};
pub use push::PushSubscriptionRecord;
pub use queries::ProjectSessionCursor;
pub use queries::SessionFilter;
pub use queries::SessionPage;
pub use queries::SessionResumeConfig;
pub use registration::{NodeRecord, ProjectBindingRecord, ProjectRecord};
pub use settings::NodePairing;
