import { describe, expect, it } from "vitest";
import type { ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import { buildWorkspaceEntries, groupWorkspaceEntries, workspaceLabel } from "./workspaces.ts";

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
});
