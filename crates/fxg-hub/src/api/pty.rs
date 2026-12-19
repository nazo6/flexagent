//! Handler for the bidirectional web PTY WebSocket (`/api/v1/pty/ws`).
//!
//! Design: `docs/03-protocol-and-api.md` §3.3 and
//! `docs/proposals/2026-11-14-terminal-workspace-scope.md`. Connects the
//! client's terminal to the ConPTY / Unix PTY of a workspace on the target
//! node. A terminal is scoped to `(node_id, path)`: opening the same workspace
//! again attaches to the running shell. Closing the socket detaches; the node
//! keeps the shell until its idle timeout expires.

use axum::extract::ws::{Message, WebSocket};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use fxg_protocol::client_api::{PtyClientMessage, PtyServerMessage};
use fxg_pty::channel::{PtyChannelError, PtyChannelEvent, PtyOpenParams};
use tokio::sync::broadcast;

use super::send_ws_json;
use crate::state::HubState;

/// PTY attached to this socket.
struct AttachedPty {
    pty_id: String,
}

/// Connection handler for the PTY WS.
pub(crate) async fn handle_pty_ws(hub: HubState, socket: WebSocket) {
    let (mut sender, mut receiver) = socket.split();
    let mut attached: Option<AttachedPty> = None;
    let mut output_rx: Option<broadcast::Receiver<PtyChannelEvent>> = None;
    let mut read_only = false;

    async fn send_replay_and_exit(
        sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
        rx: &mut broadcast::Receiver<PtyChannelEvent>,
        exit_code: Option<i32>,
    ) -> Result<(), ()> {
        while let Ok(event) = rx.try_recv() {
            if let PtyChannelEvent::Output { data, seq } = event
                && send_ws_json(
                    sender,
                    &PtyServerMessage::Output {
                        data_b64: BASE64.encode(data),
                        seq,
                    },
                )
                .await
                .is_err()
            {
                return Err(());
            }
        }
        send_ws_json(sender, &PtyServerMessage::Exit { exit_code }).await
    }

    /// The next event to wait for in `select`.
    enum Next {
        Client(Option<Result<Message, axum::Error>>),
        Pty(Result<PtyChannelEvent, broadcast::error::RecvError>),
    }

    loop {
        let next = match output_rx.as_mut() {
            Some(rx) => tokio::select! {
                incoming = receiver.next() => Next::Client(incoming),
                event = rx.recv() => Next::Pty(event),
            },
            None => Next::Client(receiver.next().await),
        };

        match next {
            Next::Client(None) | Next::Client(Some(Err(_))) => break,
            Next::Client(Some(Ok(message))) => match message {
                Message::Text(text) => match serde_json::from_str::<PtyClientMessage>(&text) {
                    Ok(PtyClientMessage::Open {
                        node_id,
                        path,
                        session_id,
                        terminal_id,
                        cols,
                        rows,
                        new,
                        read_only: open_read_only,
                    }) => {
                        if attached.is_some() {
                            if send_error(
                                &mut sender,
                                PtyChannelError::forbidden("already attached to a pty"),
                            )
                            .await
                            .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        let params = PtyOpenParams {
                            pty_id: fxg_protocol::util::uuid_v7(),
                            node_id,
                            path,
                            session_id,
                            terminal_id,
                            cols,
                            rows,
                            new,
                            remote: false,
                        };
                        let outcome = match hub.pty_open(params).await {
                            Ok(outcome) => outcome,
                            Err(err) => {
                                if send_error(&mut sender, err).await.is_err() {
                                    break;
                                }
                                continue;
                            }
                        };
                        match hub.pty_subscribe(&outcome.pty_id).await {
                            Ok(mut rx) => {
                                read_only = open_read_only;
                                if send_ws_json(
                                    &mut sender,
                                    &PtyServerMessage::Opened {
                                        pty_id: outcome.pty_id.clone(),
                                        path: outcome.path.clone(),
                                        attached: outcome.attached,
                                        cols: outcome.cols,
                                        rows: outcome.rows,
                                        attached_clients: outcome.attached_clients,
                                        read_only,
                                        exited: outcome.exited,
                                        exit_code: outcome.exit_code,
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    hub.pty_detach(&outcome.pty_id).await;
                                    break;
                                }
                                if outcome.exited {
                                    let sent = send_replay_and_exit(
                                        &mut sender,
                                        &mut rx,
                                        outcome.exit_code,
                                    )
                                    .await;
                                    hub.pty_detach(&outcome.pty_id).await;
                                    if sent.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                output_rx = Some(rx);
                                attached = Some(AttachedPty {
                                    pty_id: outcome.pty_id.clone(),
                                });
                            }
                            Err(err) => {
                                hub.pty_detach(&outcome.pty_id).await;
                                if send_error(&mut sender, err).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Ok(PtyClientMessage::Attach { pty_id }) => {
                        if attached.is_some() {
                            if send_error(
                                &mut sender,
                                PtyChannelError::forbidden("already attached to a pty"),
                            )
                            .await
                            .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        let outcome = match hub.pty_attach(&pty_id).await {
                            Ok(outcome) => outcome,
                            Err(err) => {
                                if send_error(&mut sender, err).await.is_err() {
                                    break;
                                }
                                continue;
                            }
                        };
                        match hub.pty_subscribe(&outcome.pty_id).await {
                            Ok(mut rx) => {
                                if send_ws_json(
                                    &mut sender,
                                    &PtyServerMessage::Opened {
                                        pty_id: outcome.pty_id.clone(),
                                        path: outcome.path.clone(),
                                        attached: true,
                                        cols: outcome.cols,
                                        rows: outcome.rows,
                                        attached_clients: outcome.attached_clients,
                                        read_only,
                                        exited: outcome.exited,
                                        exit_code: outcome.exit_code,
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    hub.pty_detach(&outcome.pty_id).await;
                                    break;
                                }
                                if outcome.exited {
                                    let sent = send_replay_and_exit(
                                        &mut sender,
                                        &mut rx,
                                        outcome.exit_code,
                                    )
                                    .await;
                                    hub.pty_detach(&outcome.pty_id).await;
                                    if sent.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                output_rx = Some(rx);
                                attached = Some(AttachedPty {
                                    pty_id: outcome.pty_id.clone(),
                                });
                            }
                            Err(err) => {
                                hub.pty_detach(&outcome.pty_id).await;
                                if send_error(&mut sender, err).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Ok(PtyClientMessage::SetReadOnly { read_only: next }) => {
                        read_only = next;
                        if send_ws_json(&mut sender, &PtyServerMessage::ReadOnly { read_only })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(PtyClientMessage::Input { data_b64 }) => {
                        if read_only {
                            continue;
                        }
                        let Some(current) = &attached else {
                            if send_error(
                                &mut sender,
                                PtyChannelError::new("INVALID_STATE", "no pty attached"),
                            )
                            .await
                            .is_err()
                            {
                                break;
                            }
                            continue;
                        };
                        let data = match BASE64.decode(data_b64.as_bytes()) {
                            Ok(data) => data,
                            Err(err) => {
                                if send_error(
                                    &mut sender,
                                    PtyChannelError::new(
                                        "INVALID_STATE",
                                        format!("invalid base64 input: {err}"),
                                    ),
                                )
                                .await
                                .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                        };
                        if let Err(err) = hub.pty_write(&current.pty_id, &data).await
                            && send_error(&mut sender, err).await.is_err()
                        {
                            break;
                        }
                    }
                    Ok(PtyClientMessage::Resize { cols, rows }) => {
                        let Some(current) = &attached else {
                            if send_error(
                                &mut sender,
                                PtyChannelError::new("INVALID_STATE", "no pty attached"),
                            )
                            .await
                            .is_err()
                            {
                                break;
                            }
                            continue;
                        };
                        if let Err(err) = hub.pty_resize(&current.pty_id, cols, rows).await
                            && send_error(&mut sender, err).await.is_err()
                        {
                            break;
                        }
                    }
                    Ok(PtyClientMessage::Kill) => {
                        if let Some(current) = &attached
                            && let Err(err) = hub.pty_kill(&current.pty_id).await
                            && send_error(&mut sender, err).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(err) => {
                        if send_error(
                            &mut sender,
                            PtyChannelError::new(
                                "INVALID_STATE",
                                format!("invalid pty message: {err}"),
                            ),
                        )
                        .await
                        .is_err()
                        {
                            break;
                        }
                    }
                },
                Message::Ping(payload) => {
                    if sender.send(Message::Pong(payload)).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            },
            Next::Pty(event) => match event {
                Ok(PtyChannelEvent::Output { data, seq }) => {
                    let message = PtyServerMessage::Output {
                        data_b64: BASE64.encode(data),
                        seq,
                    };
                    if send_ws_json(&mut sender, &message).await.is_err() {
                        break;
                    }
                }
                Ok(PtyChannelEvent::Clients { attached_clients }) => {
                    if send_ws_json(&mut sender, &PtyServerMessage::Clients { attached_clients })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(PtyChannelEvent::Resized { cols, rows }) => {
                    if send_ws_json(&mut sender, &PtyServerMessage::Resized { cols, rows })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(PtyChannelEvent::Exit { exit_code }) => {
                    if let Some(current) = attached.take() {
                        hub.pty_detach(&current.pty_id).await;
                    }
                    if send_ws_json(&mut sender, &PtyServerMessage::Exit { exit_code })
                        .await
                        .is_err()
                    {
                        break;
                    }
                    // The PTY has exited (subsequent input is ignored). Keep the socket open and
                    // allow new open / attach requests.
                    output_rx = None;
                }
                Ok(PtyChannelEvent::Error { code, message }) => {
                    if let Some(current) = attached.take() {
                        hub.pty_detach(&current.pty_id).await;
                    }
                    if send_error(&mut sender, PtyChannelError::new(code, message))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    output_rx = None;
                }
                // Dropped output is tolerated (the PTY stream favors the latest view)
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "pty output lagged");
                }
                Err(broadcast::error::RecvError::Closed) => {
                    attached = None;
                    output_rx = None;
                }
            },
        }
    }

    // Closing the socket only detaches: the shell keeps running (and keeps its
    // scrollback) until the idle timeout expires.
    if let Some(current) = attached {
        hub.pty_detach(&current.pty_id).await;
    }
}

/// Sends an error.
async fn send_error(
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    error: PtyChannelError,
) -> Result<(), ()> {
    send_ws_json(sender, &error.to_message()).await
}
