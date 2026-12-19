import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { NodeSummary, ProjectSummary, WorktreeInfo } from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import ProjectCard from "./ProjectCard.svelte";

function node(): NodeSummary {
  return {
    node_id: "node-1",
    name: "laptop",
    os: "linux",
    arch: "x86_64",
    version: "0.0.0",
    is_ephemeral: false,
    provisioner: null,
    lifecycle_status: "ready",
    is_online: true,
    last_seen_at: 0,
    installed_agents: ["opencode"],
  };
}

function project(): ProjectSummary {
  return {
    project_id: "proj",
    name: "flexagent",
    canonical_git_url: null,
    identity: { kind: "git_remote", key: "github.com/nazo6/flexagent" },
    created_at: 0,
    updated_at: 0,
    has_sessions: false,
    active_session_count: 0,
    archived_session_count: 0,
    bindings: [
      {
        node_id: "node-1",
        local_path: "/repo",
        is_worktree: false,
        path_exists: true,
        git_branch: "main",
        last_used_at: 1,
      },
      {
        node_id: "node-1",
        local_path: "/repo-wt",
        is_worktree: true,
        path_exists: true,
        git_branch: "feat/ui",
        last_used_at: 2,
      },
    ],
  };
}

function worktrees(): WorktreeInfo[] {
  return [
    { node_id: "node-1", path: "/repo", branch: "main", head_commit: "abc12345", is_main: true },
    {
      node_id: "node-1",
      path: "/repo-wt",
      branch: "feat/ui",
      head_commit: "def67890",
      is_main: false,
    },
    {
      node_id: "node-1",
      path: "/repo-stale",
      branch: "feat/stale",
      head_commit: "0123abcd",
      is_main: false,
    },
  ];
}

function occurrences(text: string, needle: string): number {
  return text.split(needle).length - 1;
}

describe("ProjectCard", () => {
  it("merges bindings and worktrees and reveals unlinked worktrees on demand", () => {
    const onRefreshWorktrees = vi.fn();
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(ProjectCard, {
      target,
      props: {
        project: project(),
        worktreeState: { data: worktrees(), loading: false, error: null },
        nodes: [node()],
        onRefreshWorktrees,
        onCreateWorktree: vi.fn(),
        onPrune: vi.fn(),
        onNewSession: vi.fn(),
        onRemoveWorktree: vi.fn(),
        onUnlinkBinding: vi.fn(),
      },
    });
    try {
      flushSync();
      expect(target.textContent).toContain("laptop");
      expect(target.textContent).toContain(m.projects_workspaces_count({ count: 2 }));
      expect(target.textContent).not.toContain("/repo-stale");

      const show = [...target.querySelectorAll("button")].find((button) =>
        button.textContent?.includes(m.projects_show_worktrees()),
      );
      show?.click();
      flushSync();

      expect(onRefreshWorktrees).toHaveBeenCalledWith("proj");
      expect(target.textContent).toContain("/repo-stale");
      expect(target.textContent).toContain(m.projects_worktree_unlinked());
      expect(occurrences(target.textContent ?? "", "/repo-wt")).toBe(1);
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
