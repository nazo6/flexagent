import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "$app/state";
import type {
  AgentCapabilitiesPreview,
  AgentSummary,
  NodeSummary,
  ProjectSummary,
} from "#lib/generated/bindings.ts";
import NewSessionChat from "./NewSessionChat.svelte";
import { m } from "#lib/paraglide/messages.js";
import { problems } from "#lib/stores/problems.svelte.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import { composerDrafts } from "#lib/stores/composer-drafts.ts";

// The component loads drafts from the connected endpoint on mount; keep these
// tests offline and focused on the new-session form.
beforeEach(() => {
  vi.spyOn(composerDrafts, "ensure").mockResolvedValue(null);
});

afterEach(() => {
  vi.restoreAllMocks();
  sync.wsConnected = false;
  sync.wsReconnecting = false;
  problems.clear();
});

function agent(id: string, name: string): AgentSummary {
  return {
    id,
    name,
    version: "1.0.0",
    description: null,
    sources: [],
    external_path: null,
    custom_config: null,
    extension: null,
    capabilities: {},
    backend: "acp",
    icon: null,
    installed_nodes: ["n1"],
  } as unknown as AgentSummary;
}

function node(): NodeSummary {
  return {
    node_id: "n1",
    name: "Node One",
    os: "linux",
    arch: "x86_64",
    version: "0.1.0",
    is_ephemeral: false,
    provisioner: null,
    lifecycle_status: "ready",
    is_online: true,
    last_seen_at: 0,
    installed_agents: ["agent2"],
  } as unknown as NodeSummary;
}

function project(): ProjectSummary {
  return {
    project_id: "p1",
    name: "Demo Repo",
    canonical_git_url: null,
    identity: { kind: "local", key: "p1" },
    created_at: 0,
    updated_at: 0,
    has_sessions: true,
    bindings: [
      {
        node_id: "n1",
        local_path: "/repo/main",
        is_worktree: false,
        path_exists: true,
        git_branch: "main",
        last_used_at: 100,
      },
    ],
  } as unknown as ProjectSummary;
}

/** Seed the sync singleton and the node / agent APIs used on mount. */
function seed(url: string): void {
  page.url = new URL(url);
  sync.projects = [project()];
  sync.nodes = [node()];
  sync.sessions = [];
  sync.connection.client.provisioners = async () => [];
  sync.connection.client.nodeAgents = async () => [agent("agent2", "Second Agent")];
  sync.connection.client.probeAgent = async () =>
    ({ available_modes: [], config_options: [] }) as AgentCapabilitiesPreview;
}

/**
 * The screen resolves project / node / path / agent from derived defaults
 * instead of initialization effects. Mounting would throw
 * `effect_update_depth_exceeded` if a derived default fed itself.
 */
describe("NewSessionChat defaults", () => {
  it("resolves project / node / path / agent", async () => {
    seed("http://localhost/");
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(NewSessionChat, { target });
    try {
      flushSync();
      await vi.waitFor(() => expect(target.textContent ?? "").toContain("Second Agent"));
      const text = target.textContent ?? "";
      expect(text).toContain("Demo Repo");
      expect(text).toContain("main");
    } finally {
      unmount(component);
    }
  });

  it("keeps the prompt and unlocks the form when navigation fails after creating", async () => {
    seed("http://localhost/");
    sync.wsConnected = true;
    sync.wsReconnecting = false;
    vi.spyOn(composerDrafts, "setText").mockImplementation(() => {});
    const createSession = vi
      .spyOn(sync.connection.client, "createSession")
      .mockResolvedValue({ session_id: "created-1", command_id: "cmd-1" });
    vi.spyOn(sync, "refreshSessions").mockResolvedValue(undefined);
    vi.spyOn(sync.connection.client, "sessionDetail").mockRejectedValue(new Error("offline"));
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(NewSessionChat, { target });
    try {
      flushSync();
      await vi.waitFor(() => expect(target.textContent ?? "").toContain("Second Agent"));
      const send = target.querySelector<HTMLButtonElement>(
        `button[aria-label="${m.new_session_start()}"]`,
      );
      if (send === null) throw new Error("send button missing");
      expect(send.disabled).toBe(false);
      const textarea = target.querySelector<HTMLTextAreaElement>("textarea");
      if (textarea === null) throw new Error("textarea missing");
      textarea.value = "keep me";
      textarea.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();

      send.click();
      await vi.waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
      await vi.waitFor(() => expect(send.disabled).toBe(false));
      expect(textarea.value).toBe("keep me");
    } finally {
      unmount(component);
      target.remove();
      problems.clear();
    }
  });

  it("applies deep-link parameters once", async () => {
    seed("http://localhost/?project=p1&node=n1&path=/repo/custom&agent=ghost-agent");
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(NewSessionChat, { target });
    try {
      flushSync();
      // The agent is missing from the catalog, so the raw ID is shown.
      await vi.waitFor(() => expect(target.textContent ?? "").toContain("ghost-agent"));
      const text = target.textContent ?? "";
      expect(text).toContain("Demo Repo");
      expect(text).toContain("custom");
    } finally {
      unmount(component);
    }
  });
});
