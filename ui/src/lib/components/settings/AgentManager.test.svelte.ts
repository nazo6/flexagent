import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AgentSummary, AgentsResponse } from "#lib/generated/bindings.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import AgentManager from "./AgentManager.svelte";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function agent(id: string, name: string, nodes: string[]): AgentSummary {
  return {
    id,
    name,
    version: "1.0.0",
    description: null,
    sources: [],
    external_path: null,
    custom_config: null,
    extension: null,
    capabilities: { subagents: true },
    backend: "acp",
    icon: null,
    installed_nodes: nodes,
    has_management: false,
  } as unknown as AgentSummary;
}

function catalog(agents: AgentSummary[]): AgentsResponse {
  return { agents, registry: [] };
}

describe("AgentManager", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("ignores a stale catalog response after switching nodes", async () => {
    const first = deferred<AgentsResponse>();
    const second = deferred<AgentsResponse>();
    const nodeAgentCatalog = vi.spyOn(sync.connection.client, "nodeAgentCatalog");
    nodeAgentCatalog.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const props = $state({ nodeId: "node-a" });
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(AgentManager, { target, props });
    try {
      flushSync();
      await vi.waitFor(() => expect(nodeAgentCatalog).toHaveBeenCalledWith("node-a"));

      props.nodeId = "node-b";
      flushSync();
      await vi.waitFor(() => expect(nodeAgentCatalog).toHaveBeenCalledWith("node-b"));

      second.resolve(catalog([agent("new", "New Agent", ["node-b"])]));
      await vi.waitFor(() => expect(target.textContent).toContain("New Agent"));

      first.resolve(catalog([agent("old", "Old Agent", ["node-a", "node-b"])]));
      await Promise.resolve();
      flushSync();
      expect(target.textContent).toContain("New Agent");
      expect(target.textContent).not.toContain("Old Agent");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
