import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { page } from "$app/state";
import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import AppSidebar from "./AppSidebar.svelte";
import { m } from "#lib/paraglide/messages.js";
import { connection, sync } from "#lib/stores/app.svelte.ts";
import { workbench } from "#lib/workbench/store.svelte.ts";
import { encodeProjectId, projectRoute, workspaceRoute } from "#lib/workbench/route.ts";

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
  page.params = {};
  page.route.id = "/";
  page.url = new URL("http://localhost/projects");
  sync.projects = [];
  sync.projectsLoading = false;
  sync.sessions = [];
  sync.sessionsLoading = false;
  sync.sidebarSessions = [];
  sync.sidebarLoading = false;
  sync.sidebarError = null;
  sync.nodes = [];
  connection.authenticated = false;
  workbench.workspaces = {};
  workbench.setSidebarPanel("workspaces");
  workbench.setContext(null);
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
        (entry) => entry.node_id === nodeId && entry.local_path === localPath,
      ),
    )?.project_id ??
    sessions.find((entry) => entry.node_id === nodeId && entry.local_path === localPath)
      ?.project_id ??
    projects[0]?.project_id ??
    "";
  page.route.id = "/projects/[project_key]/workspaces/[node_id]/[path_key]";
  page.url = new URL(`http://localhost${workspaceRoute(projectId, nodeId, localPath)}`);
  sync.projects = projects;
  sync.nodes = [node("node-1", "laptop"), node("node-2", "desktop")];
  sync.sessions = sessions;
  sync.sidebarSessions = sessions;
  workbench.setContext({ nodeId, localPath });
  const target = document.createElement("div");
  document.body.appendChild(target);
  return target;
}

function seedProjectHome(
  projectId: string,
  projects: ProjectSummary[],
  sessions: SessionSummary[] = [],
): HTMLElement {
  resetStore();
  page.route.id = "/projects/[project_key]";
  page.params = { project_key: encodeProjectId(projectId) };
  page.url = new URL(`http://localhost${projectRoute(projectId)}`);
  sync.projects = projects;
  sync.nodes = [node("node-1", "laptop"), node("node-2", "desktop")];
  sync.sessions = sessions;
  sync.sidebarSessions = sessions;
  const target = document.createElement("div");
  document.body.appendChild(target);
  return target;
}

function render(target: HTMLElement): { component: ReturnType<typeof mount>; text: string } {
  const component = mount(AppSidebar, { target });
  flushSync();
  return { component, text: target.textContent ?? "" };
}

function buttonWithText(root: ParentNode, text: string): HTMLButtonElement | null {
  return (
    Array.from(root.querySelectorAll<HTMLButtonElement>("button")).find((button) =>
      button.textContent?.replace(/\s+/g, " ").trim().includes(text),
    ) ?? null
  );
}

function cleanup(component: ReturnType<typeof mount>, target: HTMLElement): void {
  unmount(component);
  target.remove();
  document.body.querySelectorAll("[data-popover-content]").forEach((element) => element.remove());
}

beforeEach(resetStore);

describe("AppSidebar project scope", () => {
  const projects = () => [
    project("alpha-app", "alpha-app", [
      binding("node-1", "/repo/alpha", "main"),
      binding("node-2", "/repo/alpha", "main"),
      binding("node-1", "/repo/alpha-wt", "feat/other", true),
    ]),
    project("beta-app", "beta-app", [binding("node-1", "/repo/beta", "main")]),
  ];

  const sessions = () => [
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
      session_id: "beta",
      project_id: "beta-app",
      title: "Beta session",
      status: "idle",
      node_id: "node-1",
      local_path: "/repo/beta",
    }),
  ];

  it("lists the selected project's sessions across workspaces with workspace badges", () => {
    const target = seedWorkspace("node-1", "/repo/alpha", projects(), sessions());
    const { component, text } = render(target);
    try {
      expect(text).toContain("Current workspace session");
      expect(text).toContain("Remote machine session");
      expect(text).toContain("Worktree session");
      expect(text).toContain("main @ laptop");
      expect(text).toContain("main @ desktop");
      expect(text).toContain("feat/other @ laptop");
      expect(text).not.toContain("Beta session");

      const projectTrigger = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_switch_project()}"]`,
      );
      expect(projectTrigger?.textContent).toContain("alpha-app");

      const workspaceTrigger = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_switch_workspace()}"]`,
      );
      expect(workspaceTrigger?.textContent).toContain("main @ laptop");

      const currentLink = target.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("alpha-app", "node-1", "/repo/alpha")}?session=current"]`,
      );
      expect(currentLink).not.toBeNull();
    } finally {
      cleanup(component, target);
    }
  });

  it("switches project scope from the menu without navigating the canvas", () => {
    const target = seedWorkspace("node-1", "/repo/alpha", projects(), sessions());
    const { component } = render(target);
    try {
      const beforeUrl = page.url.href;
      const trigger = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_switch_project()}"]`,
      );
      expect(trigger).not.toBeNull();
      trigger?.click();
      flushSync();

      const overview = document.body.querySelector<HTMLAnchorElement>(
        `a[href="${projectRoute("alpha-app")}"]`,
      );
      expect(overview).not.toBeNull();
      expect(document.body.querySelector<HTMLAnchorElement>('a[href="/projects"]')).not.toBeNull();

      const betaRow = Array.from(document.body.querySelectorAll<HTMLButtonElement>("button")).find(
        (button) =>
          button !== trigger &&
          button.textContent?.includes("beta-app") &&
          button.textContent.includes("1 machines"),
      );
      expect(betaRow).toBeDefined();
      betaRow?.click();
      flushSync();

      expect(trigger?.textContent).toContain("beta-app");
      expect(target.textContent).toContain("Beta session");
      expect(target.textContent).not.toContain("Current workspace session");
      expect(page.url.href).toBe(beforeUrl);
      expect(workbench.context).toEqual({ nodeId: "node-1", localPath: "/repo/alpha" });
      expect(localStorage.getItem("fxg:sidebar_project")).toBe("beta-app");
    } finally {
      cleanup(component, target);
    }
  });

  it("marks a local-only project in the project menu", () => {
    const target = seedProjectHome(
      "local-app",
      [
        project("local-app", "local-app", [binding("node-1", "/repo/local")], {
          kind: "local",
          key: "local-app",
        }),
      ],
      [],
    );
    const { component } = render(target);
    try {
      target
        .querySelector<HTMLButtonElement>(`button[aria-label="${m.shell_switch_project()}"]`)
        ?.click();
      flushSync();
      expect(document.body.textContent).toContain(m.projects_identity_local());
    } finally {
      cleanup(component, target);
    }
  });

  it("surfaces needs-you, running and regular sessions in separate sections", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha", "main")])],
      [
        session({
          session_id: "waiting",
          project_id: "alpha-app",
          title: "Waiting session",
          status: "waiting_input",
          updated_at: 3,
        }),
        session({
          session_id: "running",
          project_id: "alpha-app",
          title: "Running session",
          status: "running",
          updated_at: 2,
        }),
        session({
          session_id: "idle",
          project_id: "alpha-app",
          title: "Idle session",
          status: "idle",
          updated_at: 1,
        }),
      ],
    );
    const { component, text } = render(target);
    try {
      const waiting = text.indexOf("Waiting session");
      const running = text.indexOf("Running session");
      const idle = text.indexOf("Idle session");
      const needsHeading = text.indexOf(m.shell_needs_you());
      const runningHeading = text.indexOf(m.status_running());
      const sessionsHeading = text.indexOf(m.workbench_sessions());
      expect(needsHeading).toBeGreaterThan(-1);
      expect(needsHeading).toBeLessThan(waiting);
      expect(waiting).toBeLessThan(runningHeading);
      expect(runningHeading).toBeLessThan(running);
      expect(running).toBeLessThan(sessionsHeading);
      expect(sessionsHeading).toBeLessThan(idle);
    } finally {
      cleanup(component, target);
    }
  });
});

describe("AppSidebar workspace controls", () => {
  function workspaceSetup(): {
    projects: ProjectSummary[];
    sessions: SessionSummary[];
  } {
    return {
      projects: [
        project("alpha-app", "alpha-app", [
          binding("node-1", "/repo/alpha", "main"),
          binding("node-2", "/repo/alpha", "main"),
          binding("node-1", "/repo/alpha-wt", "feat/other", true),
        ]),
      ],
      sessions: [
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
      ],
    };
  }

  it("lists project workspaces in the workspace menu and links to each workspace", () => {
    const { projects, sessions } = workspaceSetup();
    const target = seedWorkspace("node-1", "/repo/alpha", projects, sessions);
    const { component } = render(target);
    try {
      const trigger = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_switch_workspace()}"]`,
      );
      trigger?.click();
      flushSync();

      const remoteLink = document.body.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("alpha-app", "node-2", "/repo/alpha")}"]`,
      );
      const worktreeLink = document.body.querySelector<HTMLAnchorElement>(
        `a[href="${workspaceRoute("alpha-app", "node-1", "/repo/alpha-wt")}"]`,
      );
      expect(remoteLink).not.toBeNull();
      expect(worktreeLink).not.toBeNull();
      expect(document.body.textContent).toContain("Workspaces in alpha-app");
      expect(document.body.textContent).toContain("New session here");
      expect(document.body.querySelector<HTMLAnchorElement>('a[href="/projects"]')).not.toBeNull();
    } finally {
      cleanup(component, target);
    }
  });

  it("filters sessions to the active workspace and follows workspace changes", () => {
    const { projects, sessions } = workspaceSetup();
    const target = seedWorkspace("node-1", "/repo/alpha", projects, sessions);
    const { component } = render(target);
    try {
      expect(target.textContent).toContain("Current workspace session");
      expect(target.textContent).toContain("Remote machine session");

      const only = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_workspace_only()}"]`,
      );
      expect(only).not.toBeNull();
      only?.click();
      flushSync();

      expect(target.textContent).toContain("Current workspace session");
      expect(target.textContent).not.toContain("Remote machine session");
      expect(target.textContent).not.toContain("Worktree session");

      workbench.setContext({ nodeId: "node-2", localPath: "/repo/alpha" });
      flushSync();

      expect(only?.getAttribute("aria-pressed")).toBe("true");
      expect(target.textContent).toContain("Remote machine session");
      expect(target.textContent).not.toContain("Current workspace session");
      expect(
        target.querySelector<HTMLButtonElement>(
          `button[aria-label="${m.shell_switch_workspace()}"]`,
        )?.textContent,
      ).toContain("main @ desktop");
    } finally {
      cleanup(component, target);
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
          git_branch: "main",
          updated_at: 2,
        }),
        session({
          session_id: "child",
          project_id: "alpha-app",
          title: "Forked session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
          git_branch: "main",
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
      cleanup(component, target);
    }
  });

  it("offers workspace tools from the Project tab when a workspace is active", () => {
    const { projects, sessions } = workspaceSetup();
    const target = seedWorkspace("node-1", "/repo/alpha", projects, sessions);
    const { component } = render(target);
    try {
      const tools = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_workspace_tools()}"]`,
      );
      expect(tools).not.toBeNull();
      tools?.click();
      flushSync();
      const text = document.body.textContent ?? "";
      expect(text).toContain(m.workbench_panel_files());
      expect(text).toContain(m.workbench_panel_changes());
      expect(text).toContain(m.workbench_panel_search());
    } finally {
      cleanup(component, target);
    }
  });

  it("shows archive controls and switches to archived sessions", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha")])],
      [
        session({
          session_id: "active",
          project_id: "alpha-app",
          title: "Active session",
          status: "idle",
          updated_at: 2,
        }),
        session({
          session_id: "archived",
          project_id: "alpha-app",
          title: "Archived session",
          status: "idle",
          updated_at: 1,
          archived_at: 10,
        }),
      ],
    );
    const { component } = render(target);
    try {
      expect(target.textContent).toContain("Active session");
      expect(target.textContent).not.toContain("Archived session");

      const archiveButton = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_archive_filter()}"]`,
      );
      archiveButton?.click();
      flushSync();
      const archivedOption = Array.from(
        document.body.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]'),
      ).find((button) => button.textContent?.trim() === m.shell_tab_archived());
      expect(archivedOption).toBeDefined();
      archivedOption?.click();
      flushSync();

      expect(target.textContent).not.toContain("Active session");
      expect(target.textContent).toContain("Archived session");
      expect(localStorage.getItem("fxg:sidebar_tab")).toBe("archived");
    } finally {
      cleanup(component, target);
    }
  });
});

describe("AppSidebar All projects tab", () => {
  it("lists sessions across projects with project badges and filters by project chip", () => {
    const target = seedWorkspace(
      "node-1",
      "/repo/alpha",
      [
        project("alpha-app", "alpha-app", [binding("node-1", "/repo/alpha", "main")]),
        project("beta-app", "beta-app", [binding("node-1", "/repo/beta", "main")]),
      ],
      [
        session({
          session_id: "alpha-waiting",
          project_id: "alpha-app",
          title: "Alpha waiting",
          status: "waiting_input",
          node_id: "node-1",
          local_path: "/repo/alpha",
          git_branch: "main",
          updated_at: 5,
        }),
        session({
          session_id: "beta-running",
          project_id: "beta-app",
          title: "Beta running",
          status: "running",
          node_id: "node-1",
          local_path: "/repo/beta",
          git_branch: "main",
          updated_at: 4,
        }),
        session({
          session_id: "beta-idle",
          project_id: "beta-app",
          title: "Beta idle",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/beta",
          git_branch: "main",
          updated_at: 3,
        }),
      ],
    );
    const { component } = render(target);
    try {
      const allTab = buttonWithText(target, "All projects");
      expect(allTab).not.toBeNull();
      allTab?.click();
      flushSync();

      expect(localStorage.getItem("fxg:sidebar_scope")).toBe("all");
      expect(target.textContent).toContain("Alpha waiting");
      expect(target.textContent).toContain("Beta running");
      expect(target.textContent).toContain("Beta idle");
      expect(target.textContent).toContain("alpha-app");
      expect(target.textContent).toContain("beta-app");
      expect(target.textContent).toContain(m.shell_needs_you());
      expect(target.textContent).toContain(m.status_running());
      expect(target.textContent).toContain(m.shell_recent());

      const betaChip = buttonWithText(target, "beta-app");
      // The project menu trigger also contains the current project name; the
      // filter chip is the one with aria-pressed.
      const betaFilter = Array.from(
        target.querySelectorAll<HTMLButtonElement>("button[aria-pressed]"),
      ).find((button) => button.textContent?.trim() === "beta-app");
      expect(betaFilter).toBeDefined();
      expect(betaChip).not.toBeNull();
      betaFilter?.click();
      flushSync();

      expect(target.textContent).toContain("Beta running");
      expect(target.textContent).not.toContain("Alpha waiting");
      expect(betaFilter?.getAttribute("aria-pressed")).toBe("true");
    } finally {
      cleanup(component, target);
    }
  });
});

describe("AppSidebar project home scope", () => {
  it("keeps project sessions visible and shows a workspace chooser without an active workspace", () => {
    const target = seedProjectHome(
      "alpha-app",
      [
        project("alpha-app", "alpha-app", [
          binding("node-1", "/repo/alpha", "main"),
          binding("node-2", "/repo/alpha", "feat/remote"),
        ]),
      ],
      [
        session({
          session_id: "laptop",
          project_id: "alpha-app",
          title: "Laptop session",
          status: "idle",
          node_id: "node-1",
          local_path: "/repo/alpha",
          git_branch: "main",
        }),
        session({
          session_id: "desktop",
          project_id: "alpha-app",
          title: "Desktop session",
          status: "idle",
          node_id: "node-2",
          local_path: "/repo/alpha",
          git_branch: "feat/remote",
        }),
      ],
    );
    const { component, text } = render(target);
    try {
      expect(text).toContain("Laptop session");
      expect(text).toContain("Desktop session");
      expect(
        target.querySelector<HTMLButtonElement>(`button[aria-label="${m.shell_switch_project()}"]`)
          ?.textContent,
      ).toContain("alpha-app");
      const workspaceTrigger = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_switch_workspace()}"]`,
      );
      expect(workspaceTrigger?.textContent).toContain(m.shell_choose_workspace());
      const only = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.shell_workspace_only()}"]`,
      );
      expect(only?.disabled).toBe(true);
    } finally {
      cleanup(component, target);
    }
  });
});
