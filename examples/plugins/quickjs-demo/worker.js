// Minimal background plugin running in the embedded QuickJS worker.
// Host API: fxg.log / fxg.storage / fxg.sessions (permission-gated).

fxg.log("quickjs-demo started");
fxg.storage.set("started", true);

function onEvent(topic, event) {
  const count = (fxg.storage.get("event_count") ?? 0) + 1;
  fxg.storage.set("event_count", count);
  fxg.storage.set("last_event", {
    topic,
    cursor: event.cursor,
    event_type: event.event && event.event.payload ? event.event.payload.type : null,
    session_id: event.event ? event.event.session_id : null,
    visible_sessions: fxg.sessions.list(5).length,
  });
}

function onPromptBeforeSend(prompt) {
  if (prompt.text.includes("BLOCK_ME")) {
    return {
      allow: false,
      reason: "prompt contains BLOCK_ME",
    };
  }
  return { allow: true };
}
