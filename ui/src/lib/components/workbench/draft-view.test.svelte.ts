import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import DesktopWorkbench from "./DesktopWorkbench.svelte";
import MobileWorkbench from "./MobileWorkbench.svelte";
import type { WorkspaceViewData } from "./context.ts";
import type {
  AgentCapabilitiesPreview,
  AgentSummary,
  NodeSummary,
  ProjectSummary,
} from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import { sync } from "#lib/stores/app.svelte.ts";
import { composerDrafts } from "#lib/stores/composer-drafts.ts";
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
    installed_agents: ["agent-1"],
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

function sampleAgent(): AgentSummary {
  return {
    id: "agent-1",
    name: "Agent One",
    version: "1.0.0",
    description: null,
    sources: [],
    external_path: null,
    custom_config: null,
    extension: null,
    capabilities: {},
    backend: "acp",
    icon: null,
    installed_nodes: ["node-1"],
  } as unknown as AgentSummary;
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
  vi.spyOn(composerDrafts, "ensure").mockResolvedValue(null);
  localStorage.clear();
  layoutState.setSidebarCollapsed(false);
  workbench.setContext(null);
  workbench.workspaces = {};
  sync.nodes = [sampleNode()];
  sync.projects = [sampleProject()];
  sync.sessions = [];
  sync.connection.client.provisioners = async () => [];
  sync.connection.client.nodeAgents = async () => [sampleAgent()];
  sync.connection.client.probeAgent = async () =>
    ({ available_modes: [], config_options: [] }) as AgentCapabilitiesPreview;
  workbench.setContext({ nodeId: "node-1", localPath: "/repo/alpha" });
});

afterEach(() => {
  vi.restoreAllMocks();
});

const draftParams = {
  project: "proj-1",
  node: "node-1",
  path: "/repo/alpha",
  agent: "",
  forkSession: "",
  forkUpTo: null,
};

describe("new session draft view", () => {
  it("replaces the desktop workbench with the draft without touching the layout", async () => {
    const before = JSON.stringify(workbench.root);
    const onClose = vi.fn();
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(DesktopWorkbench, {
      target,
      props: {
        workspace: makeWorkspace(),
        onOpenPalette: vi.fn(),
        newSessionOpen: true,
        newSessionParams: draftParams,
        onCloseNewSession: onClose,
      },
    });
    try {
      flushSync();
      await vi.waitFor(() => expect(target.textContent ?? "").toContain(m.new_session_title()));
      expect(JSON.stringify(workbench.root)).toBe(before);
      expect(target.querySelector('[role="tablist"]')?.closest("[inert]")).not.toBeNull();
      const close = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.common_close()}"]`,
      );
      expect(close).not.toBeNull();
      close?.click();
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      unmount(component);
      target.remove();
    }
  });

  it("keeps the mobile header and offers close instead of workbench controls", async () => {
    const onClose = vi.fn();
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(MobileWorkbench, {
      target,
      props: {
        workspace: makeWorkspace(),
        onOpenPalette: vi.fn(),
        newSessionOpen: true,
        newSessionParams: draftParams,
        onCloseNewSession: onClose,
      },
    });
    try {
      flushSync();
      await vi.waitFor(() => expect(target.textContent ?? "").toContain(m.new_session_title()));
      const header = target.querySelector("header");
      expect(header).not.toBeNull();
      expect(header?.querySelector(`button[aria-label="${m.shell_new_session()}"]`)).toBeNull();
      const close = header?.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.common_close()}"]`,
      );
      expect(close).not.toBeNull();
      close?.click();
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
