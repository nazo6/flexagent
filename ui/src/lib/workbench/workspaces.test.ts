import { describe, expect, it } from "vitest";
import type {
  NodeSummary,
  ProjectSummary,
  SessionSummary,
  WorktreeInfo,
} from "#lib/generated/bindings.ts";
import {
  buildProjectRows,
  buildProjectWorkspaceTree,
  buildWorkspaceEntries,
  formatWorkspaceLabel,
  groupWorkspaceEntries,
  workspaceLabel,
} from "./workspaces.ts";

function project(
  projectId: string,
  name: string,
  bindings: ProjectSummary["bindings"] = [],
  identity: ProjectSummary["identity"] = { kind: "local", key: projectId },
): ProjectSummary {
  return {
    project_id: projectId,
    name,
    canonical_git_url: null,
    identity,
    created_at: 0,
    updated_at: 0,
    has_sessions: bindings.length > 0,
    active_session_count: 0,
    archived_session_count: 0,
    bindings,
  };
}

function session(
  overrides: Partial<SessionSummary> &
    Pick<SessionSummary, "session_id" | "project_id" | "node_id" | "local_path" | "status">,
): SessionSummary {
  return {
    git_branch: "main",
    is_worktree: false,
    agent_id: "opencode",
    agent_session_id: null,
    parent_session_id: null,
    title: overrides.session_id,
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

describe("buildWorkspaceEntries", () => {
  it("keeps one row per node and path, even for the same project", () => {
    const entries = buildWorkspaceEntries(
      [
        project("p", "app", [
          {
            node_id: "laptop",
            local_path: "/work/app",
            is_worktree: false,
            path_exists: true,
            git_branch: "main",
            last_used_at: 1,
          },
          {
            node_id: "desktop",
            local_path: "/work/app",
            is_worktree: false,
            path_exists: true,
            git_branch: "main",
            last_used_at: 2,
          },
        ]),
      ],
      [],
    );

    expect(entries).toHaveLength(2);
    expect(entries.map((entry) => entry.nodeId).toSorted()).toEqual(["desktop", "laptop"]);
    expect(entries.every((entry) => entry.projectId === "p")).toBe(true);
    expect(entries.every((entry) => entry.projectIsLocal)).toBe(true);
  });

  it("merges sessions into their binding and keeps zero-session worktrees", () => {
    const entries = buildWorkspaceEntries(
      [
        project("p", "app", [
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
            git_branch: "feat/empty",
            last_used_at: 0,
          },
        ]),
      ],
      [
        session({
          session_id: "s1",
          project_id: "p",
          node_id: "node-1",
          local_path: "/repo",
          status: "running",
          updated_at: 10,
        }),
        session({
          session_id: "s2",
          project_id: "p",
          node_id: "node-1",
          local_path: "/repo",
          status: "waiting_input",
          updated_at: 20,
        }),
      ],
    );

    const main = entries.find((entry) => entry.localPath === "/repo");
    expect(main?.sessions.map((row) => row.session_id)).toEqual(["s2", "s1"]);
    expect(main?.runningCount).toBe(1);
    expect(main?.waitingCount).toBe(1);
    expect(main?.latestUpdatedAt).toBe(20);
    expect(entries.some((entry) => entry.localPath === "/repo-wt")).toBe(true);
  });

  it("keeps a session path after its binding is removed", () => {
    const entries = buildWorkspaceEntries(
      [],
      [
        session({
          session_id: "s1",
          project_id: "p",
          node_id: "node-1",
          local_path: "/old",
          status: "idle",
        }),
      ],
    );

    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({
      bound: false,
      pathExists: null,
      projectName: "p",
      projectIsLocal: false,
    });
  });
});

describe("groupWorkspaceEntries", () => {
  it("groups rows by project without merging nodes", () => {
    const entries = buildWorkspaceEntries(
      [
        project("a", "alpha", [
          {
            node_id: "n1",
            local_path: "/a",
            is_worktree: false,
            path_exists: true,
            git_branch: "main",
            last_used_at: 1,
          },
        ]),
        project("b", "beta", [
          {
            node_id: "n2",
            local_path: "/b",
            is_worktree: false,
            path_exists: true,
            git_branch: "main",
            last_used_at: 2,
          },
        ]),
      ],
      [],
    );

    const groups = groupWorkspaceEntries(entries);
    expect(groups.map((group) => group.projectName)).toEqual(["beta", "alpha"]);
    expect(groups.flatMap((group) => group.entries)).toHaveLength(2);
  });

  it("prefers project-wide counts over the loaded workspace rows", () => {
    const entries = buildWorkspaceEntries(
      [
        project("a", "alpha", [
          {
            node_id: "n1",
            local_path: "/a",
            is_worktree: false,
            path_exists: true,
            git_branch: "main",
            last_used_at: 1,
          },
        ]),
      ],
      [
        session({
          session_id: "s1",
          project_id: "a",
          node_id: "n1",
          local_path: "/a",
          status: "running",
        }),
      ],
    );

    const [group] = groupWorkspaceEntries(
      entries,
      new Map([["a", { running: 3, waiting: 2, error: 1 }]]),
    );
    expect(group.runningCount).toBe(3);
    expect(group.waitingCount).toBe(2);
    expect(group.errorCount).toBe(1);
  });

  it("marks local projects and keeps git-remote projects mergeable", () => {
    const entries = buildWorkspaceEntries(
      [
        project(
          "remote",
          "remote-app",
          [
            {
              node_id: "n1",
              local_path: "/remote-a",
              is_worktree: false,
              path_exists: true,
              git_branch: "main",
              last_used_at: 1,
            },
            {
              node_id: "n2",
              local_path: "/remote-b",
              is_worktree: false,
              path_exists: true,
              git_branch: "main",
              last_used_at: 2,
            },
          ],
          { kind: "git_remote", key: "github.com/example/app" },
        ),
        project(
          "local",
          "local-app",
          [
            {
              node_id: "n1",
              local_path: "/local-app",
              is_worktree: false,
              path_exists: true,
              git_branch: "main",
              last_used_at: 3,
            },
          ],
          { kind: "local", key: "local-app" },
        ),
      ],
      [],
    );

    const groups = groupWorkspaceEntries(entries);
    const remote = groups.find((group) => group.projectId === "remote");
    const local = groups.find((group) => group.projectId === "local");
    expect(remote?.entries).toHaveLength(2);
    expect(remote?.isLocal).toBe(false);
    expect(local?.isLocal).toBe(true);
  });
});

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

function worktree(
  nodeId: string,
  path: string,
  branch: string | null,
  isMain = false,
  head: string | null = "abc12345",
): WorktreeInfo {
  return { node_id: nodeId, path, branch, head_commit: head, is_main: isMain };
}

describe("buildProjectRows", () => {
  it("summarizes machines, workspaces and project-wide counts", () => {
    const project: ProjectSummary = {
      project_id: "p",
      name: "app",
      canonical_git_url: null,
      identity: { kind: "git_remote", key: "github.com/o/app" },
      created_at: 0,
      updated_at: 0,
      has_sessions: true,
      active_session_count: 1,
      archived_session_count: 0,
      bindings: [
        {
          node_id: "n1",
          local_path: "/repo/old",
          is_worktree: false,
          path_exists: true,
          git_branch: "main",
          last_used_at: 5,
        },
        {
          node_id: "n2",
          local_path: "/repo/new",
          is_worktree: false,
          path_exists: true,
          git_branch: "main",
          last_used_at: 10,
        },
      ],
    };
    const entries = buildWorkspaceEntries(
      [project],
      [
        session({
          session_id: "s1",
          project_id: "p",
          node_id: "n2",
          local_path: "/repo/new",
          status: "running",
          updated_at: 20,
        }),
      ],
    );

    const [row] = buildProjectRows(
      [project],
      entries,
      new Map([["p", { running: 2, waiting: 1, error: 0 }]]),
    );

    expect(row.machineCount).toBe(2);
    expect(row.workspaceCount).toBe(2);
    expect(row.sessionCount).toBe(1);
    expect(row.runningCount).toBe(2);
    expect(row.waitingCount).toBe(1);
    expect(row.lastWorkspace?.localPath).toBe("/repo/new");
    expect(row.latestUpdatedAt).toBe(20);
  });
});

describe("buildProjectWorkspaceTree", () => {
  it("merges bindings and worktrees by node and path", () => {
    const project = {
      project_id: "p",
      name: "app",
      canonical_git_url: null,
      identity: { kind: "git_remote", key: "github.com/o/app" },
      created_at: 0,
      updated_at: 0,
      has_sessions: true,
      active_session_count: 0,
      archived_session_count: 0,
      bindings: [
        {
          node_id: "n1",
          local_path: "/repo",
          is_worktree: false,
          path_exists: true,
          git_branch: "main",
          last_used_at: 5,
        },
        {
          node_id: "n1",
          local_path: "/repo-wt",
          is_worktree: true,
          path_exists: true,
          git_branch: "feat/wt",
          last_used_at: 10,
        },
      ],
    } satisfies ProjectSummary;

    const groups = buildProjectWorkspaceTree(
      project,
      [
        worktree("n1", "/repo", "main", true),
        worktree("n1", "/repo-wt", "feat/wt"),
        worktree("n1", "/stale", "feat/stale"),
      ],
      [node("n1", "laptop")],
    );

    expect(groups).toHaveLength(1);
    expect(groups[0].workspaces).toHaveLength(3);
    expect(groups[0].workspaces.map((row) => row.localPath)).toEqual([
      "/repo",
      "/repo-wt",
      "/stale",
    ]);
    expect(groups[0].workspaces[0]).toMatchObject({
      isMain: true,
      bound: true,
      isWorktree: false,
      headCommit: "abc12345",
    });
    expect(groups[0].workspaces[2]).toMatchObject({
      bound: false,
      isWorktree: true,
      branch: "feat/stale",
    });
  });
});

describe("workspaceLabel", () => {
  it("prefers the branch and falls back to the folder name", () => {
    const [withBranch] = buildWorkspaceEntries(
      [
        project("p", "app", [
          {
            node_id: "n",
            local_path: "/repo/feature",
            is_worktree: true,
            path_exists: true,
            git_branch: "feat/ui",
            last_used_at: 1,
          },
        ]),
      ],
      [],
    );
    expect(workspaceLabel(withBranch)).toBe("feat/ui");

    const [withoutBranch] = buildWorkspaceEntries(
      [
        project("p", "app", [
          {
            node_id: "n",
            local_path: "/repo/feature",
            is_worktree: true,
            path_exists: true,
            git_branch: null,
            last_used_at: 1,
          },
        ]),
      ],
      [],
    );
    expect(workspaceLabel(withoutBranch)).toBe("feature");
  });

  it("formats a workspace context with its node name", () => {
    expect(
      formatWorkspaceLabel("main", "/repo", "node-1", [{ node_id: "node-1", name: "laptop" }]),
    ).toBe("main @ laptop");
    expect(
      formatWorkspaceLabel(null, "/repo/feature", "node-2", [
        { node_id: "node-1", name: "laptop" },
      ]),
    ).toContain("@ node-2");
  });
});
