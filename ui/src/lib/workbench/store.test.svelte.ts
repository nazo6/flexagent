import { describe, expect, it } from "vitest";
import { collectLeaves } from "./tree.ts";
import { WorkbenchStore, type WorkbenchStorage } from "./store.svelte.ts";
import { chatTabKey, fileTabKey, terminalTabKey, workspaceWorkbenchKey } from "./types.ts";

const STORAGE_KEY = "fxg:workbench";

class MemoryStorage implements WorkbenchStorage {
  readonly values = new Map<string, string>();

  getItem(key: string): string | null {
    return this.values.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.values.set(key, value);
  }
}

function context(nodeId = "node-1", localPath = "/repo"): { nodeId: string; localPath: string } {
  return { nodeId, localPath };
}

function newStore(storage = new MemoryStorage()): {
  store: WorkbenchStore;
  storage: MemoryStorage;
} {
  return { store: new WorkbenchStore(storage), storage };
}

function leafTabs(store: WorkbenchStore): string[][] {
  const root = store.root;
  if (root === null) return [];
  return collectLeaves(root).map((leaf) => leaf.tabs.map((tab) => tab.kind));
}

describe("WorkbenchStore", () => {
  it("starts a workspace with a welcome pane", () => {
    const { store } = newStore();
    store.setContext(context());

    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["welcome"]);
    expect(store.activePane?.activeKey).toBe("welcome");
  });

  it("keeps the tree when another session opens in the same workspace", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    store.openFile("/repo/a.ts");

    store.setContext(context());

    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["chat", "file"]);
  });

  it("swaps state when the workspace changes", () => {
    const { store } = newStore();
    store.setContext(context("node-1", "/repo"));
    store.openChat("s1");

    store.setContext(context("node-1", "/worktree"));
    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["welcome"]);

    store.setContext(context("node-1", "/repo"));
    expect(store.activePane?.tabs[0]?.kind).toBe("chat");
  });

  it("deduplicates a chat tab across panes and focuses the existing pane", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    const newPane = store.splitPane("horizontal", chatTabKey("s1"));
    expect(newPane).not.toBeNull();

    store.openChat("s1");
    expect(store.activePane?.id).toBe(newPane);
    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["chat"]);
    expect(leafTabs(store)).toHaveLength(2);
    expect(leafTabs(store)).toContainEqual(["welcome"]);
  });

  it("keeps one preview slot per pane", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openFile("/repo/a.ts");
    const secondPane = store.splitPane("horizontal");
    expect(secondPane).not.toBeNull();

    store.openFile("/repo/b.ts");
    store.openFile("/repo/c.ts");

    const leaves = collectLeaves(store.root as NonNullable<typeof store.root>);
    const first = leaves.find((leaf) => leaf.id === "pane-1");
    const second = leaves.find((leaf) => leaf.id === secondPane);
    expect(first?.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual(["/repo/a.ts"]);
    expect(second?.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual(["/repo/c.ts"]);
  });

  it("promotes a preview tab when it is opened pinned", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openFile("/repo/a.ts");
    store.openFile("/repo/a.ts", { preview: false });
    store.openFile("/repo/b.ts");

    expect(store.activePane?.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual([
      "/repo/a.ts",
      "/repo/b.ts",
    ]);
  });

  it("reopens the same file without adding a tab", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openFile("/repo/a.ts", { mode: "view" });
    store.openFile("/repo/a.ts", { mode: "diff", line: 42 });

    expect(store.activePane?.tabs).toHaveLength(1);
    expect(store.activeTab).toMatchObject({ kind: "file", mode: "diff", line: 42 });
  });

  it("deduplicates terminal tabs", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openTerminal("terminal-1", 1);
    store.openTerminal("terminal-1", 2);

    expect(store.activePane?.tabs).toHaveLength(1);
    expect(store.activePane?.tabs[0]?.key).toBe(terminalTabKey("terminal-1"));
  });

  it("leaves a welcome tab after the last tab closes", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    store.closeTab("pane-1", chatTabKey("s1"));

    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["welcome"]);
  });

  it("persists and restores tabs", () => {
    const { store, storage } = newStore();
    store.setContext(context());
    store.openChat("s1");
    store.openFile("/repo/a.ts", { mode: "diff", scope: "branch_base", line: 12, preview: false });
    store.openTerminal("terminal-1", 1);

    const restored = new WorkbenchStore(storage);
    restored.setContext(context());
    expect(restored.activePane?.tabs.map((tab) => tab.kind)).toEqual(["chat", "file", "terminal"]);
    expect(restored.activePane?.tabs[1]).toMatchObject({
      kind: "file",
      path: "/repo/a.ts",
      mode: "diff",
      scope: "branch_base",
      line: 12,
      preview: false,
    });
  });

  it("drops entries written by an unknown version", () => {
    const storage = new MemoryStorage();
    storage.setItem(STORAGE_KEY, JSON.stringify({ version: 999, workspaces: {} }));
    const store = new WorkbenchStore(storage);
    store.setContext(context());

    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["welcome"]);
  });

  it("drops invalid persisted tabs", () => {
    const storage = new MemoryStorage();
    storage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 1,
        workspaces: {
          [workspaceWorkbenchKey("node-1", "/repo")]: {
            root: {
              type: "leaf",
              id: "pane-1",
              tabs: [
                { kind: "chat", sessionId: "" },
                { kind: "file", path: "/repo/a.ts", mode: "bogus", scope: "bogus", line: -1 },
                { kind: "terminal", terminalId: "t1", seq: 2 },
              ],
              activeKey: fileTabKey("/repo/a.ts"),
            },
            activePaneId: "pane-1",
            updatedAt: 1,
          },
        },
      }),
    );
    const store = new WorkbenchStore(storage);
    store.setContext(context());

    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["file", "terminal"]);
    expect(store.activePane?.tabs[0]).toMatchObject({
      mode: "view",
      scope: "uncommitted",
      line: null,
    });
  });

  it("prunes workspaces that no longer exist but keeps the current one", () => {
    const { store } = newStore();
    store.setContext(context("node-1", "/repo"));
    store.openChat("s1");
    store.setContext(context("node-1", "/gone"));
    store.openChat("s2");
    store.setContext(context("node-1", "/other"));
    store.openChat("s3");

    store.pruneWorkspaces([workspaceWorkbenchKey("node-1", "/repo")]);

    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/repo")]).toBeDefined();
    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/gone")]).toBeUndefined();
    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/other")]).toBeDefined();
  });

  it("caps the number of stored workspaces", () => {
    const { store } = newStore();
    for (let index = 0; index < 22; index += 1) {
      store.setContext(context("node-1", `/repo/${index}`));
      store.openChat(`s${index}`);
    }

    expect(Object.keys(store.workspaces).length).toBeLessThanOrEqual(20);
    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/repo/21")]).toBeDefined();
  });
});
