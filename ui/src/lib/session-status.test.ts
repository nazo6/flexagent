import { describe, expect, it } from "vitest";
import type { SessionSummary } from "#lib/generated/bindings.ts";
import { sessionNeedsAttention } from "./session-status.ts";

function makeSession(overrides: Partial<SessionSummary> = {}): SessionSummary {
  return {
    session_id: "s-1",
    project_id: "github.com/nazo6/flexagent",
    node_id: "n-1",
    local_path: "/repo",
    git_branch: "main",
    is_worktree: false,
    agent_id: "opencode2",
    agent_session_id: null,
    parent_session_id: null,
    title: "Session",
    status: "idle",
    current_mode: null,
    usage: null,
    last_node_seq: 1,
    fork_scope: "none",
    created_at: 100,
    updated_at: 100,
    archived_at: null,
    pinned_at: null,
    ...overrides,
  };
}

describe("session-status helpers", () => {
  it("keeps waiting sessions needing attention even when archived", () => {
    expect(sessionNeedsAttention(makeSession({ status: "waiting_permission" }), false)).toBe(true);
    expect(
      sessionNeedsAttention(makeSession({ status: "waiting_permission", archived_at: 200 }), false),
    ).toBe(true);
    expect(
      sessionNeedsAttention(makeSession({ status: "waiting_input", archived_at: 200 }), false),
    ).toBe(true);
  });

  it("surfaces errors only while unarchived and unseen", () => {
    expect(sessionNeedsAttention(makeSession({ status: "error", archived_at: null }), true)).toBe(
      true,
    );
    expect(sessionNeedsAttention(makeSession({ status: "error", archived_at: null }), false)).toBe(
      false,
    );
    expect(sessionNeedsAttention(makeSession({ status: "error", archived_at: 200 }), true)).toBe(
      false,
    );
    expect(sessionNeedsAttention(makeSession({ status: "running" }), true)).toBe(false);
    expect(sessionNeedsAttention(makeSession({ status: "idle" }), true)).toBe(false);
    expect(sessionNeedsAttention(makeSession({ status: "stopped" }), true)).toBe(false);
  });
});
