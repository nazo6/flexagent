// Minimal Generative UI plugin worker.
// Renders ```ui fenced blocks in assistant messages (index.html) and provides
// permission-gated RPC data through fxg.rpc.handle.

fxg.log("genui worker started");

fxg.rpc.handle("stats", function () {
  return {
    choices: fxg.storage.get("choice_count") ?? 0,
    last_choice: fxg.storage.get("last_choice") ?? null,
    active_sessions: fxg.sessions.list(5).length,
  };
});

fxg.rpc.handle("record_choice", function (params) {
  const count = (fxg.storage.get("choice_count") ?? 0) + 1;
  const last = {
    label: String((params && params.label) || ""),
    reply: String((params && params.reply) || ""),
    session_id: String((params && params.session_id) || ""),
  };
  fxg.storage.set("choice_count", count);
  fxg.storage.set("last_choice", last);
  return { count: count, last: last };
});
