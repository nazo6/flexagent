import { describe, expect, it } from "vitest";
import type { SessionSummary } from "#lib/generated/bindings.ts";
import { buildSessionRows, compareSessions, groupSessionSections } from "./session-sections.ts";

function session(sessionId: string, overrides: Partial<SessionSummary> = {}): SessionSummary {
  return {
    session_id: sessionId,
    project_id: "p1",
    node_id: "node-1",
    local_path: "/repo",
    git_branch: "main",
    is_worktree: false,
    agent_id: "opencode",
    agent_session_id: null,
    parent_session_id: null,
    title: sessionId,
    status: "idle",
    current_mode: null,
    usage: null,
    last_node_seq: 0,
    created_at: 0,
    updated_at: 0,
    archived_at: null,
    pinned_at: null,
    ...overrides,
  };
}

describe("compareSessions", () => {
  it("puts pinned sessions first and then sorts by updated_at", () => {
    const pinnedOld = session("pinned-old", { pinned_at: 1, updated_at: 1 });
    const recent = session("recent", { updated_at: 20 });
    const older = session("older", { updated_at: 10 });
    expect([older, recent, pinnedOld].toSorted(compareSessions).map((s) => s.session_id)).toEqual([
      "pinned-old",
      "recent",
      "older",
    ]);
  });
});

describe("buildSessionRows", () => {
  it("returns flat rows without fork nesting", () => {
    const rows = buildSessionRows(
      [
        session("parent", { updated_at: 2 }),
        session("child", { updated_at: 1, parent_session_id: "parent" }),
      ],
      false,
    );
    expect(rows.map((row) => [row.session.session_id, row.depth])).toEqual([
      ["parent", 0],
      ["child", 0],
    ]);
  });

  it("nests a loaded fork under its parent", () => {
    const rows = buildSessionRows(
      [
        session("child", { updated_at: 5, parent_session_id: "parent" }),
        session("parent", { updated_at: 2 }),
        session("other", { updated_at: 9 }),
      ],
      true,
    );
    expect(rows.map((row) => [row.session.session_id, row.depth])).toEqual([
      ["other", 0],
      ["parent", 0],
      ["child", 1],
    ]);
  });

  it("keeps orphans at the root and breaks cycles", () => {
    const rows = buildSessionRows(
      [
        session("a", { updated_at: 3, parent_session_id: "b" }),
        session("b", { updated_at: 2, parent_session_id: "a" }),
        session("orphan", { updated_at: 1, parent_session_id: "missing" }),
      ],
      true,
    );
    expect(rows.map((row) => row.session.session_id).toSorted()).toEqual(["a", "b", "orphan"]);
    expect(rows.every((row) => row.depth <= 8)).toBe(true);
    expect(rows.find((row) => row.session.session_id === "orphan")?.depth).toBe(0);
  });
});

describe("groupSessionSections", () => {
  it("splits rows into needs-you, running and recent preserving order", () => {
    const rows = buildSessionRows(
      [
        session("waiting", { status: "waiting_input", updated_at: 5 }),
        session("running", { status: "running", updated_at: 4 }),
        session("idle", { status: "idle", updated_at: 3 }),
        session("error", { status: "error", updated_at: 2, archived_at: null }),
      ],
      false,
    );
    const sections = groupSessionSections(
      rows,
      (entry) =>
        entry.status === "waiting_permission" ||
        entry.status === "waiting_input" ||
        (entry.status === "error" && entry.archived_at === null),
    );
    expect(sections.needsYou.map((row) => row.session.session_id)).toEqual(["waiting", "error"]);
    expect(sections.running.map((row) => row.session.session_id)).toEqual(["running"]);
    expect(sections.recent.map((row) => row.session.session_id)).toEqual(["idle"]);
  });
});
