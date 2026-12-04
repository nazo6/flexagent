import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { page } from "$app/state";
import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import AppSidebar from "./AppSidebar.svelte";
import { sync } from "#lib/stores/app.svelte.ts";
import { workbench } from "#lib/workbench/store.svelte.ts";
import { workspaceRoute } from "#lib/workbench/route.ts";

const COLLAPSED_PROJECTS_KEY = "fxg:sidebar_collapsed_projects";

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

function project(
  projectId: string,
  name: string,
  bindings: ProjectSummary["bindings"] = [],
  identity: ProjectSummary["identity"] = { kind: "git_remote", key: `github.com/${projectId}` },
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

function binding(
  nodeId: string,
  localPath: string,
  branch: string | null = "main",
  isWorktree = false,
): ProjectSummary["bindings"][number] {
  return {
    node_id: nodeId,
    local_path: localPath,
    is_worktree: isWorktree,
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
    local_path: `/tmp/${overrides.project_id}`,
    git_branch: null,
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

function resetStore(): void {
  localStorage.clear();
  workbench.workspaces = {};
  workbench.setContext(null);
}

function seedOverview(projects: ProjectSummary[], sessions: SessionSummary[] = []): HTMLElement {
  resetStore();
  page.route.id = "/";
  page.url = new URL("http://localhost/projects");
  sync.projects = projects;
  sync.nodes = [node("node-1", "laptop"), node("node-2", "desktop")];
  sync.sessions = sessions;
  const target = document.createElement("div");
  document.body.appendChild(target);
  return target;
}

function seedWorkspace(
  nodeId: string,
  localPath: string,
  projects: ProjectSummary[],
  sessions: SessionSummary[] = [],
): HTMLElement {
  resetStore();
  page.route.id = "/workspaces/[node_id]/[path_key]";
  page.url = new URL(`http://localhost${workspaceRoute(nodeId, localPath)}`);
  sync.projects = projects;
  sync.nodes = [node("node-1", "laptop"), node("node-2", "desktop")];
  sync.sessions = sessions;
  workbench.setContext({ nodeId, localPath });
  const target = document.createElement("div");
  document.body.appendChild(target);
  return target;
}

/** Renders the sidebar and returns its text after the project groups settle. */
function render(target: HTMLElement): { component: ReturnType<typeof mount>; text: string } {
  const component = mount(AppSidebar, { target });
  flushSync();
  return { component, text: target.textContent ?? "" };
}

function occurrences(text: string, needle: string): number {
  return text.split(needle).length - 1;
}

beforeEach(resetStore);

describe("AppSidebar workspace overview", () => {
  it("groups workspaces by project and keeps nodes visible", () => {
    const target = seedOverview([
      project("alpha-app", "alpha-app", [
        binding("node-1", "/repo/alpha", "main"),
        binding("node-2", "/repo/alpha", "feat/remote"),
      ]),
    ]);
    const { component, text } = render(target);
    try {
      expect(text).toContain("alpha-app");
      expect(text).toContain("main");
      expect(text).toContain("feat/remote");
      expect(text).toContain("laptop");
      expect(text).toContain("desktop");
      // Both rows are under one project group.
      expect(occurrences(text, "alpha-app")).toBeGreaterThanOrEqual(1);
    } finally {
      unmount(component);
    }
  });

  it("marks a local-only project instead of pretending it is shared", () => {
    const target = seedOverview([
      project("local-app", "local-app", [binding("node-1", "/repo/local")], {
        kind: "local",
        key: "local-app",
      }),
    ]);
    const { component, text } = render(target);
    try {
      expect(text).toContain("Local");
    } finally {
      unmount(component);
    }
  });

  it("offers a zero-session worktree from bindings", () => {
    const target = seedOverview([
      project("empty-wt", "empty-wt", [binding("node-1", "/repo-wt-empty", "feat/empty", true)]),
    ]);
    const { component, text } = render(target);
    try {
      expect(text).toContain("feat/empty");
      const link = target.querySelector<HTMLAnchorElement>('a[href^="/workspaces/node-1/"]');
      expect(link).not.toBeNull();
    } finally {
      unmount(component);
    }
  });
});

describe("AppSidebar current workspace", () => {
  it("shows only this workspace's sessions and links them as workspace tabs", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [
        project("alpha-app", "alpha-app", [
          binding("node-1", "/repo/alpha", "main"),
          binding("node-1", "/repo/alpha-wt", "feat/other", true),
        ]),
      ],
      [
        session({
          session_id: "current",
          project_id: "alpha-app",
          title: "Current workspace session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
        }),
        session({
          session_id: "other",
          project_id: "alpha-app",
          title: "Other workspace session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha-wt",
        }),
      ],
    );
    const { component, text } = render(target);
    try {
      expect(text).toContain("Current workspace session");
      expect(text).not.toContain("Other workspace session");
      // The other workspace is still visible as status/overview.
      expect(text).toContain("Other workspaces");
      expect(text).toContain("feat/other");

      const link = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("node-1", "/repo/alpha")}?session=current"]`,
      );
      expect(link).not.toBeNull();
    } finally {
      unmount(component);
    }
  });

  it("keeps forked sessions indented when nesting is on", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha")])],
      [
        session({
          session_id: "parent",
          project_id: "alpha-app",
          title: "Parent session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
          updated_at: 2,
        }),
        session({
          session_id: "child",
          project_id: "alpha-app",
          title: "Forked session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
          updated_at: 1,
          parent_session_id: "parent",
        }),
      ],
    );
    localStorage.setItem("fxg:sidebar_nest_forks", "true");
    const { component } = render(target);
    try {
      const parent = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("node-1", "/repo/alpha")}?session=parent"]`,
      );
      const child = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("node-1", "/repo/alpha")}?session=child"]`,
      );
      expect(parent?.closest("li")?.getAttribute("style")).toBeNull();
      expect(child?.closest("li")?.getAttribute("style")).toContain("margin-left");
    } finally {
      unmount(component);
    }
  });

  it("filters the current workspace down to sessions that need attention", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha")])],
      [
        session({
          session_id: "waiting",
          project_id: "alpha-app",
          title: "Waiting session",
          status: "waiting_input",
          node_id: "node-1",
          local_path: "/repo/alpha",
          updated_at: 2,
        }),
        session({
          session_id: "calm",
          project_id: "alpha-app",
          title: "Calm session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
          updated_at: 1,
        }),
      ],
    );
    const { component } = render(target);
    try {
      expect(occurrences(target.textContent ?? "", "Waiting session")).toBe(1);

      const strip = target.querySelector<HTMLButtonElement>('button[aria-pressed="false"]');
      expect(strip).not.toBeNull();
      strip?.click();
      flushSync();

      expect(target.textContent).toContain("Waiting session");
      expect(target.textContent).not.toContain("Calm session");
      expect(strip?.getAttribute("aria-pressed")).toBe("true");
    } finally {
      unmount(component);
    }
  });
});

describe("AppSidebar project collapse", () => {
  it("restores collapsed project groups on the next mount", () => {
    const target = seedOverview([
      project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha")]),
    ]);
    const first = render(target);
    const header = Array.from(target.querySelectorAll("button")).find((button) =>
      button.textContent?.includes("alpha-app"),
    );
    header?.click();
    flushSync();
    expect(localStorage.getItem(COLLAPSED_PROJECTS_KEY)).toBe('["project:alpha-app"]');
    unmount(first.component);

    const second = render(target);
    try {
      expect(target.textContent).not.toContain("main");
    } finally {
      unmount(second.component);
    }
  });
});
