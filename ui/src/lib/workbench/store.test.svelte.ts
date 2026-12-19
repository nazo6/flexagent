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

  it("keeps the tree when another tab opens in the same workspace", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1", { preview: false });
    store.openFile("/repo/a.ts");

    store.setContext(context());

    expect(store.activePane?.tabs.map((tab) => tab.kind)).toEqual(["chat", "file"]);
  });

  it("keeps the context identity when pointed at the same workspace", () => {
    const { store } = newStore();
    store.setContext(context());
    const identity = store.context;

    // Route effects can call setContext again after unrelated URL changes.
    // Replacing the object would re-run every effect that watches `context`.
    store.setContext(context());

    expect(store.context).toBe(identity);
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

  it("counts only direct workspace switches and clears the flash timestamp on exit", () => {
    const { store } = newStore();
    expect(store.switchVersion).toBe(0);
    expect(store.lastSwitchAt).toBe(0);

    store.setContext(context("node-1", "/repo"));
    expect(store.switchVersion).toBe(0);
    expect(store.lastSwitchAt).toBe(0);

    store.setContext(context("node-1", "/repo"));
    expect(store.switchVersion).toBe(0);

    store.setContext(context("node-1", "/worktree"));
    expect(store.switchVersion).toBe(1);
    expect(store.lastSwitchAt).toBeGreaterThan(0);

    store.setContext(null);
    expect(store.lastSwitchAt).toBe(0);
    store.setContext(context("node-2", "/repo"));
    expect(store.switchVersion).toBe(1);
    expect(store.lastSwitchAt).toBe(0);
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

  it("replaces a preview chat tab until it is pinned", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    expect(store.activeTab).toMatchObject({ kind: "chat", sessionId: "s1", preview: true });

    store.openChat("s2");
    expect(store.activePane?.tabs.map((tab) => tab.kind === "chat" && tab.sessionId)).toEqual([
      "s2",
    ]);

    store.pinTab(chatTabKey("s2"));
    store.openChat("s3");
    expect(store.activePane?.tabs.map((tab) => tab.kind === "chat" && tab.sessionId)).toEqual([
      "s2",
      "s3",
    ]);
  });

  it("promotes a preview chat tab when it is opened pinned", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    store.openChat("s1", { preview: false });
    store.openChat("s2");

    expect(store.activePane?.tabs.map((tab) => tab.kind === "chat" && tab.sessionId)).toEqual([
      "s1",
      "s2",
    ]);
    expect(store.activePane?.tabs[0]).toMatchObject({ kind: "chat", preview: false });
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

  it("keeps a dirty preview open instead of replacing it", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openFile("/repo/a.ts");
    store.setDraft(fileTabKey("/repo/a.ts"), {
      text: "changed",
      baselineText: "original",
      baselineHash: "hash-a",
    });

    store.openFile("/repo/b.ts");

    expect(store.activePane?.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual([
      "/repo/a.ts",
      "/repo/b.ts",
    ]);
    expect(store.getDraft(fileTabKey("/repo/a.ts"))?.text).toBe("changed");
  });

  it("scopes drafts to the workspace and drops them on close", () => {
    const { store } = newStore();
    store.setContext(context("node-1", "/repo"));
    store.openFile("/repo/a.ts");
    const key = fileTabKey("/repo/a.ts");
    store.setDraft(key, { text: "draft", baselineText: "", baselineHash: "h" });

    store.setContext(context("node-1", "/other"));
    expect(store.getDraft(key)).toBeNull();

    store.setContext(context("node-1", "/repo"));
    expect(store.getDraft(key)?.text).toBe("draft");

    store.closeTab("pane-1", key);
    expect(store.getDraft(key)).toBeNull();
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
    expect(restored.activePane?.tabs[0]).toMatchObject({
      kind: "chat",
      sessionId: "s1",
      preview: true,
    });
    expect(restored.activePane?.tabs[1]).toMatchObject({
      kind: "file",
      path: "/repo/a.ts",
      mode: "diff",
      scope: "branch_base",
      line: 12,
      preview: false,
    });
  });

  it("restores legacy chat tabs without a preview flag as pinned", () => {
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
                { kind: "chat", sessionId: "legacy" },
                { kind: "chat", sessionId: "preview", preview: true },
              ],
              activeKey: chatTabKey("end"),
            },
            activePaneId: "pane-1",
            updatedAt: 1,
          },
        },
      }),
    );
    const store = new WorkbenchStore(storage);
    store.setContext(context());

    expect(store.activePane?.tabs).toMatchObject([
      { kind: "chat", sessionId: "legacy", preview: false },
      { kind: "chat", sessionId: "preview", preview: true },
    ]);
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

  it("prunes one node's deleted workspaces and keeps the others", () => {
    const { store } = newStore();
    store.setContext(context("node-1", "/repo"));
    store.openChat("s1");
    store.setContext(context("node-1", "/gone"));
    store.openChat("s2");
    store.setContext(context("node-1", "/other"));
    store.openChat("s3");
    store.setContext(context("node-2", "/untouched"));
    store.openChat("s4");

    store.pruneNodeWorkspaces("node-1", ["/repo", "/other"]);

    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/repo")]).toBeDefined();
    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/gone")]).toBeUndefined();
    expect(store.workspaces[workspaceWorkbenchKey("node-1", "/other")]).toBeDefined();
    expect(store.workspaces[workspaceWorkbenchKey("node-2", "/untouched")]).toBeDefined();
  });

  it("opens terminal tabs with stable ordinals", () => {
    const { store } = newStore();
    store.setContext(context());
    const first = store.openNewTerminal();
    expect(first).toBe("terminal-1");
    expect(store.activeTab?.kind).toBe("terminal");
    const active = store.activePane;
    if (active === null || first === null) throw new Error("missing terminal tab");

    store.closeTab(active.id, terminalTabKey(first));
    expect(store.activeTab?.kind).toBe("welcome");
    expect(store.openNewTerminal()).toBe("terminal-2");
  });

  it("switches a file tab between view and diff and pins previews", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openFile("/repo/a.txt");
    expect(store.activeTab?.kind).toBe("file");
    if (store.activeTab?.kind !== "file") return;
    expect(store.activeTab.preview).toBe(true);

    store.setFileMode("/repo/a.txt", "diff");
    store.pinTab(fileTabKey("/repo/a.txt"));
    const tab = store.activeTab;
    expect(tab?.kind).toBe("file");
    if (tab?.kind !== "file") return;
    expect(tab.mode).toBe("diff");
    expect(tab.preview).toBe(false);
  });

  it("keeps session diff tabs separate per session", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openDiff("session", { sessionId: "s1", preview: false });
    store.openDiff("session", { sessionId: "s2", preview: false });
    const root = store.root;
    if (root === null || root.type !== "leaf") throw new Error("expected one pane");
    const diffs = root.tabs.filter((tab) => tab.kind === "diff");
    expect(diffs).toHaveLength(2);
    expect(diffs.map((tab) => (tab.kind === "diff" ? tab.sessionId : null))).toEqual(["s1", "s2"]);
  });

  it("applies a preset without dropping tabs", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1", { preview: false });
    store.openFile("/repo/a.ts");
    store.openNewTerminal();
    const before = collectLeaves(store.root ?? { type: "leaf", id: "", tabs: [], activeKey: null })
      .flatMap((leaf) => leaf.tabs.map((tab) => tab.key))
      .toSorted();

    store.applyPreset("develop");
    expect(store.preset).toBe("develop");
    expect(store.maximizedPaneId).toBeNull();
    const root = store.root;
    if (root === null) throw new Error("missing root");
    expect(collectLeaves(root)).toHaveLength(3);
    expect(
      collectLeaves(root)
        .flatMap((leaf) => leaf.tabs.map((tab) => tab.key))
        .filter((key) => key !== "welcome")
        .toSorted(),
    ).toEqual(before);
  });

  it("clears maximize when focus moves to another pane", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    const pane = store.activePane;
    if (pane === null) throw new Error("missing pane");
    const other = store.splitPane("horizontal");
    if (other === null) throw new Error("missing split");
    store.openChat("s2");
    expect(store.activePane?.id).toBe(other);

    store.toggleMaximize(pane.id);
    expect(store.maximizedPaneId).toBe(pane.id);

    expect(store.focusTab(chatTabKey("s2"))).toBe(true);
    expect(store.maximizedPaneId).toBeNull();
  });

  it("persists maximize, preset and sidebar panel choices", () => {
    const { store, storage } = newStore();
    store.setContext(context());
    store.openChat("s1");
    const pane = store.activePane;
    if (pane === null) throw new Error("missing pane");
    store.toggleMaximize(pane.id);
    store.applyPreset("review");
    const reviewPane = store.activePane;
    if (reviewPane === null) throw new Error("missing review pane");
    store.toggleMaximize(reviewPane.id);
    store.setSidebarPanel("changes");

    expect(store.maximizedPaneId).toBe(reviewPane.id);
    expect(store.sidebarPanel).toBe("changes");

    const restored = new WorkbenchStore(storage);
    restored.setContext(context());
    expect(restored.maximizedPaneId).toBe(reviewPane.id);
    expect(restored.sidebarPanel).toBe("changes");
    expect(restored.preset).toBe("review");
  });

  it("keeps the sidebar panel across workspace switches", () => {
    const { store } = newStore();
    store.setContext(context("node-1", "/repo"));
    store.setSidebarPanel("changes");

    store.setContext(context("node-1", "/worktree"));

    expect(store.sidebarPanel).toBe("changes");
  });

  it("migrates a legacy per-workspace sidebar panel", () => {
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
              tabs: [{ kind: "welcome" }],
              activeKey: "welcome",
            },
            activePaneId: "pane-1",
            sidebarPanel: "files",
            updatedAt: 1,
          },
        },
      }),
    );
    const store = new WorkbenchStore(storage);
    store.setContext(context("node-1", "/repo"));

    expect(store.sidebarPanel).toBe("files");
  });

  it("drops a tab onto an edge and prunes the empty source", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1", { preview: false });
    store.openFile("/repo/a.ts");
    const firstPane = store.activePane;
    if (firstPane === null) throw new Error("missing pane");
    const split = store.splitPane("horizontal", fileTabKey("/repo/a.ts"));
    expect(split).not.toBeNull();

    store.splitPaneWithTab(split, "vertical", fileTabKey("/repo/a.ts"), "before");
    const root = store.root;
    if (root === null) throw new Error("missing root");
    expect(collectLeaves(root)).toHaveLength(2);
    expect(store.activeTab?.kind).toBe("file");
  });

  it("clears maximize when a manual split changes the tree", () => {
    const { store } = newStore();
    store.setContext(context());
    store.openChat("s1");
    const pane = store.activePane;
    if (pane === null) throw new Error("missing pane");
    store.toggleMaximize(pane.id);
    expect(store.maximizedPaneId).toBe(pane.id);
    store.splitPane("horizontal");
    expect(store.maximizedPaneId).toBeNull();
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
