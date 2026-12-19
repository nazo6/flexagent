import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import MobileWorkbench from "./MobileWorkbench.svelte";
import type { WorkspaceViewData } from "./context.ts";
import type { NodeSummary, ProjectSummary } from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import { sync } from "#lib/stores/app.svelte.ts";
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

beforeEach(() => {
  localStorage.clear();
  workbench.setContext(null);
  workbench.workspaces = {};
  sync.nodes = [sampleNode()];
  sync.projects = [sampleProject()];
  sync.sessions = [];
  workbench.setContext({ nodeId: "node-1", localPath: "/repo/alpha" });
});

describe("MobileWorkbench welcome header", () => {
  it("renders a slim single-row header without duplicating the local path", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(MobileWorkbench, {
      target,
      props: { workspace: makeWorkspace(), onOpenPalette: vi.fn() },
    });
    try {
      flushSync();
      const header = target.querySelector("header");
      expect(header).not.toBeNull();
      expect(header?.textContent).not.toContain("/repo/alpha");
      expect(header?.querySelector(`button[aria-label="${m.shell_open_menu()}"]`)).not.toBeNull();
      expect(
        header?.querySelector(`button[aria-label="${m.shell_switch_workspace()}"]`),
      ).not.toBeNull();
      expect(
        header?.querySelector(`button[aria-label="${m.workbench_command_palette()}"]`),
      ).not.toBeNull();
      expect(
        header?.querySelector(`button[aria-label="${m.workbench_new_terminal()}"]`),
      ).not.toBeNull();
      expect(header?.querySelector(`button[aria-label="${m.shell_new_session()}"]`)).not.toBeNull();
      // Welcome tab must render the full landing view, not an "Empty pane" overlay sheet.
      expect(target.textContent).not.toContain(m.workbench_empty_pane());
      expect(target.querySelector("h1")?.textContent).toContain("alpha-app");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
