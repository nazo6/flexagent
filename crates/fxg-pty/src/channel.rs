//! Shared PTY channel types and replay helper for hub-to-node PTY relaying.

use fxg_protocol::client_api::PtyServerMessage;
use fxg_protocol::{NodeId, SessionId};
use tokio::sync::broadcast;

/// Broadcast capacity of a client PTY subscription.
pub const PTY_CHANNEL_CAPACITY: usize = 1024;

/// PTY channel error (the code is a wire string rather than an `ErrorCode`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyChannelError {
    /// Error code string (`FORBIDDEN` / `NOT_FOUND` / `NODE_OFFLINE` /
    /// `INVALID_STATE` / `INTERNAL`)
    pub code: String,
    /// Human-readable message
    pub message: String,
}

impl PtyChannelError {
    /// Builds an error with an arbitrary code.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// `FORBIDDEN` (policy rejection / unsupported operation)
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new("FORBIDDEN", message)
    }

    /// `NOT_FOUND`
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("NOT_FOUND", message)
    }

    /// `NODE_OFFLINE` (target node disconnected during hub relay)
    pub fn offline(message: impl Into<String>) -> Self {
        Self::new("NODE_OFFLINE", message)
    }

    /// `INTERNAL`
    pub fn internal(err: impl std::fmt::Display) -> Self {
        tracing::warn!("pty channel error: {err}");
        Self::new("INTERNAL", err.to_string())
    }

    /// Converts to the `PtyServerMessage::Error` sent to the client.
    pub fn to_message(&self) -> PtyServerMessage {
        PtyServerMessage::Error {
            code: self.code.clone(),
            message: self.message.clone(),
        }
    }
}

/// PTY event delivered to subscribers (shared by nodes and the hub relay).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyChannelEvent {
    /// Output chunk
    Output {
        /// Output bytes
        data: Vec<u8>,
        /// Monotonic chunk sequence number (0-based per PTY)
        seq: u64,
    },
    /// Process exit
    Exit {
        /// Exit code
        exit_code: Option<i32>,
    },
    /// The number of attached clients changed.
    Clients {
        /// Number of clients currently attached
        attached_clients: u32,
    },
    /// A client resized the terminal; all subscribers should follow.
    Resized {
        /// Number of columns
        cols: u16,
        /// Number of rows
        rows: u16,
    },
    /// Asynchronous failure notification (e.g. when a relay node returns `PtyError`).
    ///
    /// The receiving Client WS sends `PtyServerMessage::Error` and discards the PTY state.
    Error {
        /// Error code string
        code: String,
        /// Human-readable message
        message: String,
    },
}

/// PTY open parameters passed between the hub and a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyOpenParams {
    /// Proposed PTY ID (the node may reuse an existing terminal instead)
    pub pty_id: String,
    /// Node that owns the workspace
    pub node_id: NodeId,
    /// Workspace directory
    pub path: String,
    /// Session that opened the terminal (origin)
    pub session_id: Option<SessionId>,
    /// Terminal tab identity inside the workspace (`None` = default workspace terminal)
    pub terminal_id: Option<String>,
    /// Number of columns
    pub cols: u16,
    /// Number of rows
    pub rows: u16,
    /// Replace a running terminal with a new shell
    pub new: bool,
    /// Whether the request arrives through the hub (used for the audit source)
    pub remote: bool,
}

/// Result of opening or attaching to a PTY over the hub-to-node channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyOpenOutcome {
    /// Actual PTY ID
    pub pty_id: String,
    /// Canonical workspace path
    pub path: String,
    /// Whether an existing terminal was reused
    pub attached: bool,
    /// Number of columns
    pub cols: u16,
    /// Number of rows
    pub rows: u16,
    /// Number of clients currently attached
    pub attached_clients: u32,
    /// Whether the reused terminal already exited
    pub exited: bool,
    /// Exit code when `exited` is true
    pub exit_code: Option<i32>,
}

/// Wraps a live subscription so the retained output is delivered first.
///
/// The caller must have subscribed to the live stream *before* taking the
/// snapshot. Chunks with `seq < next_seq` are already included in `data` and are
/// dropped.
pub fn subscribe_with_replay(
    mut live: broadcast::Receiver<PtyChannelEvent>,
    data: Vec<u8>,
    next_seq: u64,
) -> broadcast::Receiver<PtyChannelEvent> {
    let (tx, rx) = broadcast::channel(PTY_CHANNEL_CAPACITY);
    if !data.is_empty() {
        fxg_protocol::discard_with!(
            tx.send(PtyChannelEvent::Output {
                data,
                seq: next_seq.saturating_sub(1),
            }),
            "deliver retained pty output"
        );
    }
    fxg_protocol::spawn_guarded!("pty replay forwarder", async move {
        loop {
            match live.recv().await {
                Ok(PtyChannelEvent::Output { data, seq }) => {
                    if seq < next_seq {
                        continue;
                    }
                    if tx.send(PtyChannelEvent::Output { data, seq }).is_err() {
                        break;
                    }
                }
                Ok(event) => {
                    if tx.send(event).is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "pty replay forwarder lagged");
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    rx
}
