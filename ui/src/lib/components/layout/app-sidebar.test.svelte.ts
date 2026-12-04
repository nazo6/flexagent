import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { page } from "$app/state";
import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import AppSidebar from "./AppSidebar.svelte";
import { sync } from "#lib/stores/app.svelte.ts";
import { workbench } from "#lib/workbench/store.svelte.ts";
import { projectRoute, workspaceRoute } from "#lib/workbench/route.ts";

const EXPANDED_PROJECTS_KEY = "fxg:sidebar_expanded_projects";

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
  const projectId =
    projects.find((candidate) =>
      candidate.bindings.some(
        (binding) => binding.node_id === nodeId && binding.local_path === localPath,
      ),
    )?.project_id ??
    sessions.find((session) => session.node_id === nodeId && session.local_path === localPath)
      ?.project_id ??
    projects[0]?.project_id ??
    "";
  page.route.id = "/projects/[project_key]/workspaces/[node_id]/[path_key]";
  page.url = new URL(`http://localhost${workspaceRoute(projectId, nodeId, localPath)}`);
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
      expect(text).toContain("laptop");
      expect(text).toContain("desktop");
      // Collapsed to one project row by default; expanding reveals individual workspaces.
      expect(occurrences(text, "alpha-app")).toBe(1);

      const toggle = target.querySelector<HTMLButtonElement>(
        'button[aria-label="Toggle project workspaces"]',
      );
      expect(toggle).not.toBeNull();
      toggle?.click();
      flushSync();

      expect(target.textContent).toContain("main");
      expect(target.textContent).toContain("feat/remote");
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
      const link = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("empty-wt", "node-1", "/repo-wt-empty")}"]`,
      );
      expect(link).not.toBeNull();
      expect(
        target.querySelector<HTMLAnchorElement>(`a[href="${projectRoute("empty-wt")}"]`),
      ).not.toBeNull();
    } finally {
      unmount(component);
    }
  });

  it("does not render a duplicate workspace switcher in overview mode", () => {
    const target = seedOverview([
      project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha", "main")]),
    ]);
    const { component } = render(target);
    try {
      const switcher = target.querySelector('button[aria-label="Switch project"]');
      expect(switcher).toBeNull();
    } finally {
      unmount(component);
    }
  });
});

describe("AppSidebar current workspace", () => {
  it("shows sessions across machines and worktrees in the same project while excluding other projects", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [
        project("alpha-app", "alpha-app", [
          binding("node-1", "/repo/alpha", "main"),
          binding("node-2", "/repo/alpha", "main"),
          binding("node-1", "/repo/alpha-wt", "feat/other", true),
        ]),
        project("beta-app", "beta-app", [binding("node-1", "/repo/beta", "main")]),
      ],
      [
        session({
          session_id: "current",
          project_id: "alpha-app",
          title: "Current workspace session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
          git_branch: "main",
        }),
        session({
          session_id: "remote",
          project_id: "alpha-app",
          title: "Remote machine session",
          status: "idle",
          node_id: "node-2",
          local_path: "/repo/alpha",
          git_branch: "main",
        }),
        session({
          session_id: "worktree",
          project_id: "alpha-app",
          title: "Worktree session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha-wt",
          git_branch: "feat/other",
        }),
        session({
          session_id: "other-project",
          project_id: "beta-app",
          title: "Other project session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/beta",
        }),
      ],
    );
    const { component, text } = render(target);
    try {
      expect(text).toContain("Current workspace session");
      expect(text).toContain("Remote machine session");
      expect(text).toContain("Worktree session");
      expect(text).toContain("desktop");
      expect(text).toContain("feat/other");
      expect(text).not.toContain("Other project session");
      expect(text).toContain("Other projects");
      expect(text).toContain("beta-app");
      expect(text).toContain("Sessions");

      const switcher = target.querySelector('button[aria-label="Switch project"]');
      expect(switcher).not.toBeNull();
      expect(switcher?.textContent).toContain("alpha-app");
      expect(switcher?.textContent).toContain("main");

      const currentLink = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("alpha-app", "node-1", "/repo/alpha")}?session=current"]`,
      );
      const remoteLink = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("alpha-app", "node-2", "/repo/alpha")}?session=remote"]`,
      );
      expect(currentLink).not.toBeNull();
      expect(remoteLink).not.toBeNull();
    } finally {
      unmount(component);
    }
  });

  it("surfaces running and attention counts from other projects on the switcher", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [
        project("alpha-app", "alpha-app", [
          binding("node-1", "/repo/alpha", "main"),
          binding("node-2", "/repo/alpha", "main"),
        ]),
        project("beta-app", "beta-app", [binding("node-2", "/repo/beta", "main")]),
      ],
      [
        session({
          session_id: "same-project-remote",
          project_id: "alpha-app",
          title: "Same project on another node",
          status: "running",
          node_id: "node-2",
          local_path: "/repo/alpha",
        }),
        session({
          session_id: "other-running",
          project_id: "beta-app",
          title: "Running elsewhere",
          status: "running",
          node_id: "node-2",
          local_path: "/repo/beta",
        }),
        session({
          session_id: "other-waiting",
          project_id: "beta-app",
          title: "Waiting elsewhere",
          status: "waiting_permission",
          node_id: "node-2",
          local_path: "/repo/beta",
        }),
      ],
    );
    const { component } = render(target);
    try {
      const switcher = target.querySelector('button[aria-label="Switch project"]');
      expect(
        switcher?.querySelector('[aria-label="Other projects: 1 running"]')?.textContent?.trim(),
      ).toBe("1");
      expect(
        switcher
          ?.querySelector('[aria-label="Other projects: 1 need attention"]')
          ?.textContent?.trim(),
      ).toBe("1");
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
        `a[href="${workspaceRoute("alpha-app", "node-1", "/repo/alpha")}?session=parent"]`,
      );
      const child = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("alpha-app", "node-1", "/repo/alpha")}?session=child"]`,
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

describe("AppSidebar project expansion", () => {
  it("restores expanded multi-workspace project groups on the next mount", () => {
    const target = seedOverview([
      project("alpha-app", "alpha-app", [
        binding("node-1", "/repo/alpha", "main"),
        binding("node-2", "/repo/alpha", "feat/remote"),
      ]),
    ]);
    const first = render(target);
    expect(target.textContent).not.toContain("feat/remote");
    const toggle = target.querySelector<HTMLButtonElement>(
      'button[aria-label="Toggle project workspaces"]',
    );
    toggle?.click();
    flushSync();
    expect(localStorage.getItem(EXPANDED_PROJECTS_KEY)).toBe('["alpha-app"]');
    unmount(first.component);

    const second = render(target);
    try {
      expect(target.textContent).toContain("feat/remote");
    } finally {
      unmount(second.component);
    }
  });
});
