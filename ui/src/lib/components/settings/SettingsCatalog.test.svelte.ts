import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  HubSettingsSnapshot,
  NodeSettingsSnapshot,
  SecretsResponse,
} from "#lib/generated/bindings.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import SettingsCatalog from "./SettingsCatalog.svelte";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function nodeSnapshot(name: string): NodeSettingsSnapshot {
  return {
    node: { name, project_scan_dirs: [], revision: 1, updated_at: 0 },
    bootstrap: { data_dir: { value: "/data/node", source: "default", source_detail: null } },
  } as unknown as NodeSettingsSnapshot;
}

function hubSnapshot(): HubSettingsSnapshot {
  return {
    hub: { vapid_subject: null, revision: 1 },
    bootstrap: {},
  } as unknown as HubSettingsSnapshot;
}

describe("SettingsCatalog", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("does not apply a stale node settings response after switching nodes", async () => {
    const firstNode = deferred<NodeSettingsSnapshot>();
    const secondNode = deferred<NodeSettingsSnapshot>();
    const nodeSettings = vi.spyOn(sync.connection.client, "nodeSettings");
    nodeSettings.mockReturnValueOnce(firstNode.promise).mockReturnValueOnce(secondNode.promise);
    vi.spyOn(sync.connection.client, "hubSettings").mockResolvedValue(hubSnapshot());
    vi.spyOn(sync.connection.client, "nodeSecrets").mockResolvedValue({
      secrets: [],
    } satisfies SecretsResponse);

    const props = $state({ section: "machine" as const, nodeId: "node-a" });
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(SettingsCatalog, { target, props });
    try {
      flushSync();
      await vi.waitFor(() => expect(nodeSettings).toHaveBeenCalledWith("node-a"));

      props.nodeId = "node-b";
      flushSync();
      await vi.waitFor(() => expect(nodeSettings).toHaveBeenCalledWith("node-b"));

      secondNode.resolve(nodeSnapshot("Node B"));
      await vi.waitFor(() =>
        expect(target.querySelector<HTMLInputElement>("#node-name")?.value).toBe("Node B"),
      );

      firstNode.resolve(nodeSnapshot("Node A"));
      await Promise.resolve();
      flushSync();
      expect(target.querySelector<HTMLInputElement>("#node-name")?.value).toBe("Node B");
      expect(target.textContent).not.toContain("Node A");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
