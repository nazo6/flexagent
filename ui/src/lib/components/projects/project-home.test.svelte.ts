import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it } from "vitest";
import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import { workspaceRoute } from "#lib/workbench/route.ts";
import ProjectHome from "./ProjectHome.svelte";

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
    last_seen_at: 0,
    installed_agents: ["opencode"],
  };
}

function project(): ProjectSummary {
  return {
    project_id: "github.com/nazo6/flexagent",
    name: "flexagent",
    canonical_git_url: "https://github.com/nazo6/flexagent",
    identity: { kind: "git_remote", key: "github.com/nazo6/flexagent" },
    created_at: 0,
    updated_at: 0,
    has_sessions: true,
    active_session_count: 2,
    archived_session_count: 0,
    bindings: [
      {
        node_id: "node-1",
        local_path: "/repo",
        is_worktree: false,
        path_exists: true,
        git_branch: "main",
        last_used_at: 0,
      },
      {
        node_id: "node-2",
        local_path: "/repo",
        is_worktree: false,
        path_exists: true,
        git_branch: "main",
        last_used_at: 0,
      },
    ],
  };
}

function session(sessionId: string, nodeId: string, title: string): SessionSummary {
  return {
    session_id: sessionId,
    project_id: "github.com/nazo6/flexagent",
    node_id: nodeId,
    local_path: "/repo",
    git_branch: "main",
    is_worktree: false,
    agent_id: "opencode",
    agent_session_id: null,
    parent_session_id: null,
    title,
    status: "idle",
    current_mode: null,
    usage: null,
    last_node_seq: 0,
    created_at: 0,
    updated_at: 0,
    archived_at: null,
    pinned_at: null,
  };
}

function reset(): void {
  sync.projects = [project()];
  sync.nodes = [node("node-1", "laptop"), node("node-2", "desktop")];
  sync.sessions = [
    session("local", "node-1", "Local session"),
    session("remote", "node-2", "Remote session"),
  ];
}

beforeEach(reset);

describe("ProjectHome", () => {
  it("renders one matrix row per workstream and links each replica", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(ProjectHome, { target, props: { project: project() } });
    flushSync();
    try {
      const text = target.textContent ?? "";
      expect(text).toContain("flexagent");
      expect(text).toContain("laptop");
      expect(text).toContain("desktop");
      expect(text).toContain("main");
      expect(text).toContain("Local session");
      expect(text).toContain("Remote session");

      const remoteLink = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("github.com/nazo6/flexagent", "node-2", "/repo")}?session=remote"]`,
      );
      expect(remoteLink).not.toBeNull();
    } finally {
      unmount(component);
      target.remove();
    }
  });

  it("shows an empty state when the project has no workspaces", () => {
    const empty = project();
    empty.bindings = [];
    sync.projects = [empty];
    sync.sessions = [];
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(ProjectHome, { target, props: { project: empty } });
    flushSync();
    try {
      expect(target.textContent).toContain("No workspaces registered for this project yet.");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
