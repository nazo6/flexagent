import { describe, expect, it } from "vitest";
import type {
  NodeSummary,
  ProjectOverview,
  ProjectSummary,
  SessionSummary,
} from "#lib/generated/bindings.ts";
import {
  buildProjectHome,
  buildProjectHomeFromOverview,
  projectHomeCellKey,
} from "./project-home.ts";

function node(nodeId: string, name: string, online = true): NodeSummary {
  return {
    node_id: nodeId,
    name,
    os: "linux",
    arch: "x86_64",
    version: "0.0.0",
    is_ephemeral: false,
    provisioner: null,
    lifecycle_status: "ready",
    is_online: online,
    last_seen_at: 10,
    installed_agents: ["opencode"],
  };
}

function project(bindings: ProjectSummary["bindings"]): ProjectSummary {
  return {
    project_id: "github.com/nazo6/flexagent",
    name: "flexagent",
    canonical_git_url: "https://github.com/nazo6/flexagent",
    identity: { kind: "git_remote", key: "github.com/nazo6/flexagent" },
    created_at: 0,
    updated_at: 0,
    has_sessions: bindings.length > 0,
    active_session_count: 0,
    archived_session_count: 0,
    bindings,
  };
}

function binding(nodeId: string, localPath: string, branch: string | null = "main") {
  return {
    node_id: nodeId,
    local_path: localPath,
    is_worktree: false,
    path_exists: true,
    git_branch: branch,
    last_used_at: 0,
  };
}

function session(
  overrides: Partial<SessionSummary> &
    Pick<SessionSummary, "session_id" | "project_id" | "title" | "status">,
): SessionSummary {
  return {
    node_id: "node-1",
    local_path: "/repo",
    git_branch: "main",
    is_worktree: false,
    agent_id: "opencode",
    agent_session_id: null,
    parent_session_id: null,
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

describe("buildProjectHome", () => {
  it("groups the same branch across nodes into one workstream with per-node cells", () => {
    const data = buildProjectHome(
      project([binding("node-1", "/repo"), binding("node-2", "C:\\repo")]),
      [],
      [node("node-1", "laptop"), node("node-2", "desktop", false)],
    );

    expect(data.workstreams).toHaveLength(1);
    expect(data.workstreams[0].label).toBe("main");
    expect(data.nodes.map((entry) => entry.nodeId)).toEqual(["node-1", "node-2"]);
    expect(data.cells.get(projectHomeCellKey(data.workstreams[0].key, "node-1"))).toHaveLength(1);
    expect(data.cells.get(projectHomeCellKey(data.workstreams[0].key, "node-2"))).toHaveLength(1);
  });

  it("keeps different branches in separate workstreams", () => {
    const data = buildProjectHome(
      project([binding("node-1", "/repo", "main"), binding("node-1", "/repo-wt", "feat/auth")]),
      [],
      [node("node-1", "laptop")],
    );

    expect(data.workstreams.map((entry) => entry.label)).toEqual(["feat/auth", "main"]);
  });

  it("falls back to the path when the branch is unknown", () => {
    const data = buildProjectHome(
      project([binding("node-1", "/repo", null)]),
      [],
      [node("node-1", "laptop")],
    );

    expect(data.workstreams).toHaveLength(1);
    expect(data.workstreams[0].branch).toBeNull();
    expect(data.workstreams[0].label).toBe("repo");
  });

  it("includes session-only workspaces whose binding is gone", () => {
    const data = buildProjectHome(
      project([binding("node-1", "/repo", "main")]),
      [
        session({
          session_id: "old",
          project_id: "github.com/nazo6/flexagent",
          title: "Old session",
          status: "idle",
          local_path: "/repo-old",
          git_branch: "main",
        }),
      ],
      [node("node-1", "laptop")],
    );

    expect(data.workstreams).toHaveLength(1);
    expect(data.workstreams[0].entries.map((entry) => entry.localPath).sort()).toEqual([
      "/repo",
      "/repo-old",
    ]);
  });

  it("totals running, waiting and error sessions without merging replicas", () => {
    const data = buildProjectHome(
      project([binding("node-1", "/repo"), binding("node-2", "/repo")]),
      [
        session({
          session_id: "run",
          project_id: "github.com/nazo6/flexagent",
          title: "Running",
          status: "running",
          node_id: "node-1",
        }),
        session({
          session_id: "wait",
          project_id: "github.com/nazo6/flexagent",
          title: "Waiting",
          status: "waiting_permission",
          node_id: "node-2",
        }),
        session({
          session_id: "error",
          project_id: "github.com/nazo6/flexagent",
          title: "Error",
          status: "error",
          node_id: "node-2",
        }),
      ],
      [node("node-1", "laptop"), node("node-2", "desktop")],
    );

    expect(data.totals).toEqual({
      running: 1,
      waiting: 1,
      error: 1,
      sessions: 3,
      lastActivityAt: 0,
    });
    expect(data.attention.map((entry) => entry.session_id).sort()).toEqual(["error", "wait"]);
  });

  it("sorts online nodes before offline nodes", () => {
    const data = buildProjectHome(
      project([binding("node-1", "/repo"), binding("node-2", "/repo")]),
      [],
      [node("node-1", "aaa", false), node("node-2", "zzz", true)],
    );

    expect(data.nodes.map((entry) => entry.nodeId)).toEqual(["node-2", "node-1"]);
  });
});

describe("buildProjectHomeFromOverview", () => {
  it("uses API counts and latest sessions even when no local sessions are loaded", () => {
    const overview: ProjectOverview = {
      project: project([binding("node-1", "/repo"), binding("node-2", "/repo")]),
      generated_at: 1,
      workspaces: [
        {
          node_id: "node-1",
          local_path: "/repo",
          git_branch: "main",
          is_worktree: false,
          path_exists: true,
          last_used_at: 100,
          node: node("node-1", "laptop"),
          session_counts: {
            total: 4,
            provisioning: 0,
            idle: 1,
            running: 1,
            waiting_permission: 1,
            waiting_input: 1,
            stopped: 0,
            error: 0,
            archived: 0,
          },
          latest_session: session({
            session_id: "local",
            project_id: "github.com/nazo6/flexagent",
            title: "Local session",
            status: "running",
            node_id: "node-1",
            updated_at: 100,
          }),
        },
        {
          node_id: "node-2",
          local_path: "/repo",
          git_branch: "main",
          is_worktree: false,
          path_exists: true,
          last_used_at: 200,
          node: node("node-2", "desktop"),
          session_counts: {
            total: 1,
            provisioning: 0,
            idle: 0,
            running: 0,
            waiting_permission: 0,
            waiting_input: 0,
            stopped: 1,
            error: 0,
            archived: 0,
          },
          latest_session: session({
            session_id: "remote",
            project_id: "github.com/nazo6/flexagent",
            title: "Remote session",
            status: "stopped",
            node_id: "node-2",
            updated_at: 200,
          }),
        },
      ],
      attention_sessions: [
        session({
          session_id: "attention",
          project_id: "github.com/nazo6/flexagent",
          title: "Needs attention",
          status: "waiting_input",
          node_id: "node-1",
          updated_at: 150,
        }),
      ],
    };

    const data = buildProjectHomeFromOverview(overview, []);

    expect(data.workstreams).toHaveLength(1);
    expect(data.workstreams[0].entries.map((entry) => entry.nodeId)).toEqual(["node-2", "node-1"]);
    expect(data.totals).toEqual({
      running: 1,
      waiting: 2,
      error: 0,
      sessions: 5,
      lastActivityAt: 200,
    });
    expect(
      data.cells.get(projectHomeCellKey(data.workstreams[0].key, "node-1"))?.[0]?.latestSession
        ?.title,
    ).toBe("Local session");
    expect(data.attention.map((entry) => entry.session_id)).toEqual(["attention"]);
  });

  it("keeps session-only paths and marks path existence unknown", () => {
    const overview: ProjectOverview = {
      project: project([]),
      generated_at: 1,
      workspaces: [
        {
          node_id: "node-1",
          local_path: "/repo-old",
          git_branch: "main",
          is_worktree: false,
          path_exists: null,
          last_used_at: 50,
          node: null,
          session_counts: {
            total: 1,
            provisioning: 0,
            idle: 1,
            running: 0,
            waiting_permission: 0,
            waiting_input: 0,
            stopped: 0,
            error: 0,
            archived: 0,
          },
          latest_session: session({
            session_id: "old",
            project_id: "github.com/nazo6/flexagent",
            title: "Old session",
            status: "idle",
            node_id: "node-1",
            local_path: "/repo-old",
          }),
        },
      ],
      attention_sessions: [],
    };

    const data = buildProjectHomeFromOverview(overview, []);

    expect(data.workstreams[0].entries[0].pathExists).toBeNull();
    expect(data.workstreams[0].entries[0].latestSession?.session_id).toBe("old");
  });
});
