import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import DesktopWorkbench from "./DesktopWorkbench.svelte";
import type { WorkspaceViewData } from "./context.ts";
import type { NodeSummary, ProjectSummary } from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import { sync } from "#lib/stores/app.svelte.ts";
import { layoutState } from "#lib/stores/layout.svelte.ts";
import { workbench } from "#lib/workbench/store.svelte.ts";

function sampleNode(): NodeSummary {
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

function sampleProject(): ProjectSummary {
  return {
    project_id: "proj-1",
    name: "alpha-app",
    canonical_git_url: null,
    identity: { kind: "git_remote", key: "github.com/alpha" },
    created_at: 0,
    updated_at: 0,
    has_sessions: false,
    active_session_count: 0,
    archived_session_count: 0,
    bindings: [
      {
        node_id: "node-1",
        local_path: "/repo/alpha",
        is_worktree: false,
        path_exists: true,
        git_branch: "main",
        last_used_at: 0,
      },
    ],
  };
}

function makeWorkspace(): WorkspaceViewData {
  return {
    projectName: "alpha-app",
    projectId: "proj-1",
    nodeId: "node-1",
    localPath: "/repo/alpha",
    branch: "main",
    node: sampleNode(),
    sessions: [],
    onNewSession: vi.fn(),
    onOpenSession: vi.fn(),
  };
}

function reset(): void {
  localStorage.clear();
  layoutState.setSidebarCollapsed(false);
  workbench.setContext(null);
  workbench.workspaces = {};
  sync.nodes = [sampleNode()];
  sync.projects = [sampleProject()];
  sync.sessions = [];
  workbench.setContext({ nodeId: "node-1", localPath: "/repo/alpha" });
}

beforeEach(reset);

describe("DesktopWorkbench top chrome integration", () => {
  it("omits the standalone workspace bar and keeps the workspace chip visible with the sidebar open", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(DesktopWorkbench, {
      target,
      props: { workspace: makeWorkspace(), onOpenPalette: vi.fn() },
    });
    try {
      flushSync();
      // No standalone <header> WorkspaceBar above the pane tree.
      expect(target.querySelector("header")).toBeNull();
      // Sidebar is expanded: the top-left pane shows the workspace chip but
      // not the sidebar reopen control.
      expect(target.querySelector(`button[aria-label="${m.shell_show_sidebar()}"]`)).toBeNull();
      const expandedSwitcher = target.querySelector(
        `button[aria-label="${m.shell_switch_workspace()}"]`,
      );
      expect(expandedSwitcher).not.toBeNull();
      expect(expandedSwitcher?.textContent).toContain("main");
      expect(expandedSwitcher?.textContent).toContain("laptop");
      expect(expandedSwitcher?.getAttribute("title")).toContain("alpha-app");
      // Top-right workbench controls sit in the tab bar.
      expect(target.querySelectorAll(`button[aria-label="${m.workbench_presets()}"]`)).toHaveLength(
        1,
      );
      expect(
        target.querySelectorAll(`button[aria-label="${m.workbench_command_palette()}"]`),
      ).toHaveLength(1);
      expect(target.querySelectorAll(`button[aria-label="${m.shell_new_session()}"]`)).toHaveLength(
        1,
      );

      layoutState.setSidebarCollapsed(true);
      flushSync();
      expect(
        target.querySelectorAll(`button[aria-label="${m.shell_show_sidebar()}"]`),
      ).toHaveLength(1);
      const switcher = target.querySelector(`button[aria-label="${m.shell_switch_workspace()}"]`);
      expect(switcher).not.toBeNull();
      expect(switcher?.textContent).toContain("main");
      expect(switcher?.textContent).toContain("laptop");
    } finally {
      unmount(component);
      target.remove();
    }
  });

  it("restarts the workspace flash on each switch, even before the previous one ends", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(DesktopWorkbench, {
      target,
      props: { workspace: makeWorkspace(), onOpenPalette: vi.fn() },
    });
    try {
      flushSync();
      const switcher = target.querySelector(`button[aria-label="${m.shell_switch_workspace()}"]`);
      expect(switcher).not.toBeNull();
      expect(switcher?.querySelector(".workspace-switch-flash")).toBeNull();
      expect(target.querySelector(".workspace-content-switch")).toBeNull();

      workbench.setContext({ nodeId: "node-1", localPath: "/repo/worktree" });
      flushSync();
      const firstChipFlash = switcher?.querySelector(".workspace-switch-flash");
      const firstContentFlash = target.querySelector(".workspace-content-switch");
      expect(firstChipFlash).not.toBeNull();
      expect(firstContentFlash).not.toBeNull();

      workbench.setContext({ nodeId: "node-1", localPath: "/repo/other" });
      flushSync();
      const secondChipFlash = switcher?.querySelector(".workspace-switch-flash");
      const secondContentFlash = target.querySelector(".workspace-content-switch");
      expect(secondChipFlash).not.toBeNull();
      expect(secondContentFlash).not.toBeNull();
      expect(secondChipFlash).not.toBe(firstChipFlash);
      expect(secondContentFlash).not.toBe(firstContentFlash);
    } finally {
      unmount(component);
      target.remove();
    }
  });

  it("places top-left and top-right controls on single corner panes when split", () => {
    workbench.splitPane("horizontal");
    layoutState.setSidebarCollapsed(true);

    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(DesktopWorkbench, {
      target,
      props: { workspace: makeWorkspace(), onOpenPalette: vi.fn() },
    });
    try {
      flushSync();
      expect(target.querySelectorAll('[role="tablist"]')).toHaveLength(2);
      expect(
        target.querySelectorAll(`button[aria-label="${m.shell_show_sidebar()}"]`),
      ).toHaveLength(1);
      expect(
        target.querySelectorAll(`button[aria-label="${m.shell_switch_workspace()}"]`),
      ).toHaveLength(1);
      expect(target.querySelectorAll(`button[aria-label="${m.workbench_presets()}"]`)).toHaveLength(
        1,
      );
      expect(
        target.querySelectorAll(`button[aria-label="${m.workbench_command_palette()}"]`),
      ).toHaveLength(1);
      expect(target.querySelectorAll(`button[aria-label="${m.shell_new_session()}"]`)).toHaveLength(
        1,
      );
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
