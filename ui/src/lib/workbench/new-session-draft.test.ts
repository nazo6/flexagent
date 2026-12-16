import { describe, expect, it } from "vitest";
import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import {
  clearNewSessionSearch,
  parseNewSessionLaunchParams,
  resolveNewSessionWorkspace,
} from "./new-session-draft.ts";

function node(nodeId: string, online = true): NodeSummary {
  return {
    node_id: nodeId,
    name: nodeId,
    os: "linux",
    arch: "x86_64",
    version: "0.0.0",
    is_ephemeral: false,
    provisioner: null,
    lifecycle_status: "ready",
    is_online: online,
    last_seen_at: 0,
    installed_agents: [],
  };
}

function project(projectId: string, bindings: ProjectSummary["bindings"] = []): ProjectSummary {
  return {
    project_id: projectId,
    name: projectId,
    canonical_git_url: null,
    identity: { kind: "local", key: projectId },
    created_at: 0,
    updated_at: 0,
    has_sessions: bindings.length > 0,
    active_session_count: 0,
    archived_session_count: 0,
    bindings,
  };
}

function binding(nodeId: string, localPath: string, lastUsedAt = 0) {
  return {
    node_id: nodeId,
    local_path: localPath,
    is_worktree: false,
    path_exists: true,
    git_branch: "main",
    last_used_at: lastUsedAt,
  };
}

function session(
  sessionId: string,
  projectId: string,
  nodeId: string,
  localPath: string,
  updatedAt = 0,
): SessionSummary {
  return {
    session_id: sessionId,
    project_id: projectId,
    node_id: nodeId,
    local_path: localPath,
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
    updated_at: updatedAt,
    archived_at: null,
    pinned_at: null,
  };
}

describe("new session draft URL helpers", () => {
  it("parses launch options and keeps workspace context defaults", () => {
    const params = new URLSearchParams(
      "project=other&node=n2&path=/repo/other&agent=opencode&fork_session=s1&fork_upto=4",
    );
    expect(
      parseNewSessionLaunchParams(params, {
        project: "p1",
        node: "n1",
        path: "/repo/main",
      }),
    ).toEqual({
      project: "p1",
      node: "n1",
      path: "/repo/main",
      agent: "opencode",
      forkSession: "s1",
      forkUpTo: 4,
    });
  });

  it("ignores invalid fork positions and reads URL defaults without context", () => {
    const params = new URLSearchParams("project=p1&path=/repo/custom&fork_upto=nope");
    expect(parseNewSessionLaunchParams(params)).toEqual({
      project: "p1",
      node: "",
      path: "/repo/custom",
      agent: "",
      forkSession: "",
      forkUpTo: null,
    });
  });

  it("removes only draft and launch keys when closing", () => {
    const params = new URLSearchParams(
      "session=s1&seq=3&new=1&agent=opencode&fork_session=s0&fork_upto=2",
    );
    expect(clearNewSessionSearch(params).toString()).toBe("session=s1&seq=3");
  });
});

describe("resolveNewSessionWorkspace", () => {
  it("uses an existing workspace for explicit project/node/path", () => {
    const projects = [project("p1", [binding("n1", "/repo/main")])];
    expect(
      resolveNewSessionWorkspace(
        { project: "p1", node: "n1", path: "/repo/main" },
        projects,
        [node("n1")],
        [],
      ),
    ).toEqual({ projectId: "p1", nodeId: "n1", localPath: "/repo/main" });
  });

  it("keeps unregistered custom paths on the global host", () => {
    const projects = [project("p1", [binding("n1", "/repo/main")])];
    expect(
      resolveNewSessionWorkspace(
        { project: "p1", node: "n1", path: "/repo/custom" },
        projects,
        [node("n1")],
        [],
      ),
    ).toBeNull();
  });

  it("resolves project-only launches through the default node and path", () => {
    const projects = [
      project("p1", [binding("n1", "/repo/old", 10), binding("n1", "/repo/new", 20)]),
    ];
    expect(resolveNewSessionWorkspace({ project: "p1" }, projects, [node("n1")], [])).toEqual({
      projectId: "p1",
      nodeId: "n1",
      localPath: "/repo/new",
    });
  });

  it("resolves a session-only workspace when no binding exists", () => {
    const projects = [project("p1")];
    const sessions = [session("s1", "p1", "n1", "/repo/session", 30)];
    expect(resolveNewSessionWorkspace({ project: "p1" }, projects, [node("n1")], sessions)).toEqual(
      { projectId: "p1", nodeId: "n1", localPath: "/repo/session" },
    );
  });

  it("resolves node/path without a project from known workspaces", () => {
    const projects = [project("p1", [binding("n1", "/repo/main")])];
    expect(
      resolveNewSessionWorkspace({ node: "n1", path: "/repo/main" }, projects, [node("n1")], []),
    ).toEqual({ projectId: "p1", nodeId: "n1", localPath: "/repo/main" });
  });

  it("returns null for project-only launches with no workspace", () => {
    expect(
      resolveNewSessionWorkspace({ project: "p1" }, [project("p1")], [node("n1")], []),
    ).toBeNull();
  });
});
