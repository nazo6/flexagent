import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AgentManagementSnapshot } from "#lib/generated/bindings.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import AgentManagementPanel from "./AgentManagementPanel.svelte";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function snapshot(agentName: string, version: string): AgentManagementSnapshot {
  return {
    agent_id: "agent-a",
    agent_name: agentName,
    available: true,
    version,
    capabilities: {},
    agents: [],
    models: [],
    providers: [],
    mcp_servers: [],
    skills: [],
    commands: [],
  } as unknown as AgentManagementSnapshot;
}

describe("AgentManagementPanel", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("does not show a stale agent snapshot after the target changes", async () => {
    const first = deferred<AgentManagementSnapshot>();
    const second = deferred<AgentManagementSnapshot>();
    const management = vi.spyOn(sync.connection.client, "agentManagement");
    management.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const props = $state({ nodeId: "node-a", agentId: "agent-a", embedded: true });
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(AgentManagementPanel, { target, props });
    try {
      flushSync();
      await vi.waitFor(() => expect(management).toHaveBeenCalledWith("node-a", "agent-a"));

      props.nodeId = "node-b";
      flushSync();
      await vi.waitFor(() => expect(management).toHaveBeenCalledWith("node-b", "agent-a"));

      second.resolve(snapshot("new-agent", "2.0.0"));
      await vi.waitFor(() => expect(target.textContent).toContain("new-agent"));

      first.resolve(snapshot("old-agent", "1.0.0"));
      await Promise.resolve();
      flushSync();
      expect(target.textContent).toContain("new-agent");
      expect(target.textContent).not.toContain("old-agent");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
