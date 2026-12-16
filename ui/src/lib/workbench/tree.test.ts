import { describe, expect, it } from "vitest";
import {
  addTab,
  clampRatio,
  collectLeaves,
  createLeaf,
  findTab,
  focusTab,
  isTopRowLeaf,
  moveTab,
  removeTab,
  splitLeaf,
  splitTabToEdge,
  joinLeaf,
  topLeftLeafId,
  topRightLeafId,
  updateTab,
} from "./tree.ts";
import {
  chatTabKey,
  fileTabKey,
  isPreviewable,
  terminalTabKey,
  type ChatTab,
  type FileTab,
  type TerminalTab,
} from "./types.ts";

function chat(sessionId: string, preview = false): ChatTab {
  return { kind: "chat", key: chatTabKey(sessionId), sessionId, preview };
}

function file(path: string, preview = false): FileTab {
  return {
    kind: "file",
    key: fileTabKey(path),
    path,
    mode: "view",
    scope: "uncommitted",
    line: null,
    preview,
  };
}

function terminal(id: string): TerminalTab {
  return { kind: "terminal", key: terminalTabKey(id), terminalId: id, seq: 1 };
}

describe("workbench tree", () => {
  it("starts an empty leaf with a welcome tab", () => {
    const leaf = createLeaf("pane-1");
    expect(leaf.tabs).toHaveLength(1);
    expect(leaf.tabs[0]?.kind).toBe("welcome");
    expect(leaf.activeKey).toBe("welcome");
  });

  it("adds tabs, removes the welcome tab and focuses the new tab", () => {
    const leaf = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    expect(leaf.type).toBe("leaf");
    if (leaf.type !== "leaf") return;
    expect(leaf.tabs.map((tab) => tab.kind)).toEqual(["chat"]);
    expect(leaf.activeKey).toBe(chatTabKey("s1"));
  });

  it("updates an existing tab instead of adding a duplicate", () => {
    const root = addTab(addTab(createLeaf("pane-1"), "pane-1", file("/repo/a.ts")), "pane-1", {
      ...file("/repo/a.ts", false),
      mode: "diff",
      line: 12,
    });
    if (root.type !== "leaf") throw new Error("expected leaf");
    expect(root.tabs).toHaveLength(1);
    expect(root.tabs[0]).toMatchObject({ mode: "diff", line: 12, preview: false });
  });

  it("replaces a preview tab in the same pane", () => {
    const root = addTab(
      addTab(createLeaf("pane-1"), "pane-1", file("/repo/a.ts", true)),
      "pane-1",
      file("/repo/b.ts", true),
    );
    if (root.type !== "leaf") throw new Error("expected leaf");
    expect(root.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual(["/repo/b.ts"]);
  });

  it("keeps pinned tabs and replaces only the preview slot", () => {
    const root = addTab(
      addTab(
        addTab(createLeaf("pane-1"), "pane-1", file("/repo/pinned.ts")),
        "pane-1",
        file("/repo/a.ts", true),
      ),
      "pane-1",
      file("/repo/b.ts", true),
    );
    if (root.type !== "leaf") throw new Error("expected leaf");
    expect(root.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual([
      "/repo/pinned.ts",
      "/repo/b.ts",
    ]);
  });

  it("pins a preview with unsaved text instead of replacing it", () => {
    const root = addTab(
      addTab(createLeaf("pane-1"), "pane-1", file("/repo/a.ts", true)),
      "pane-1",
      file("/repo/b.ts", true),
      { keepPreview: (key) => key === fileTabKey("/repo/a.ts") },
    );
    if (root.type !== "leaf") throw new Error("expected leaf");
    expect(root.tabs.map((tab) => tab.kind === "file" && tab.path)).toEqual([
      "/repo/a.ts",
      "/repo/b.ts",
    ]);
    expect(root.tabs[0]).toMatchObject({ preview: false });
    expect(root.tabs[1]).toMatchObject({ preview: true });
  });

  it("focuses an existing tab across panes", () => {
    const root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    const split = splitLeaf(root, "pane-1", "horizontal", "pane-2").root;
    const withFile = addTab(split, "pane-2", file("/repo/a.ts"));
    const focused = focusTab(withFile, chatTabKey("s1"));
    expect(focused?.activePaneId).toBe("pane-1");
  });

  it("collapses an empty pane into its sibling", () => {
    const root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    const split = splitLeaf(root, "pane-1", "vertical", "pane-2").root;
    const withFile = addTab(split, "pane-2", file("/repo/a.ts"));
    const next = removeTab(withFile, "pane-2", fileTabKey("/repo/a.ts"));
    expect(next.type).toBe("leaf");
    if (next.type !== "leaf") return;
    expect(next.id).toBe("pane-1");
  });

  it("moves a tab between panes and collapses the empty source", () => {
    const root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    const split = splitLeaf(root, "pane-1", "horizontal", "pane-2").root;
    const next = moveTab(split, "pane-1", chatTabKey("s1"), "pane-2");
    const leaves = collectLeaves(next);
    expect(leaves).toHaveLength(1);
    expect(leaves[0]?.id).toBe("pane-2");
    expect(leaves[0]?.tabs[0]?.kind).toBe("chat");
  });

  it("reorders a tab inside one pane", () => {
    const root = addTab(
      addTab(addTab(createLeaf("pane-1"), "pane-1", chat("s1")), "pane-1", terminal("t1")),
      "pane-1",
      file("/repo/a.ts"),
    );
    const next = moveTab(root, "pane-1", chatTabKey("s1"), "pane-1", 2);
    if (next.type !== "leaf") throw new Error("expected leaf");
    expect(next.tabs.map((tab) => tab.key)).toEqual([
      terminalTabKey("t1"),
      fileTabKey("/repo/a.ts"),
      chatTabKey("s1"),
    ]);
  });

  it("splits with a tab and leaves an empty source as welcome", () => {
    const root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    const result = splitLeaf(root, "pane-1", "horizontal", "pane-2", chatTabKey("s1"));
    const leaves = collectLeaves(result.root);
    expect(leaves.find((leaf) => leaf.id === "pane-1")?.tabs[0]?.kind).toBe("welcome");
    expect(leaves.find((leaf) => leaf.id === "pane-2")?.tabs[0]?.kind).toBe("chat");
    expect(result.activePaneId).toBe("pane-2");
  });

  it("keeps only one tab per key", () => {
    const root = addTab(addTab(createLeaf("pane-1"), "pane-1", chat("s1")), "pane-1", chat("s1"));
    if (root.type !== "leaf") throw new Error("expected leaf");
    expect(root.tabs).toHaveLength(1);
    expect(findTab(root, chatTabKey("s1"))?.tab.kind).toBe("chat");
  });

  it("moves a tab from another pane into a new split", () => {
    let root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    root = addTab(root, "pane-1", file("/repo/a.ts"));
    const split = splitLeaf(root, "pane-1", "horizontal", "pane-2", fileTabKey("/repo/a.ts"));
    const result = splitTabToEdge(
      split.root,
      "pane-2",
      "vertical",
      "pane-3",
      fileTabKey("/repo/a.ts"),
      "before",
    );
    const leaves = collectLeaves(result.root);
    expect(leaves).toHaveLength(2);
    expect(result.activePaneId).toBe("pane-3");
    const paneOne = leaves.find((leaf) => leaf.id === "pane-1");
    expect(paneOne?.tabs[0]?.key).toBe(chatTabKey("s1"));
    const paneThree = leaves.find((leaf) => leaf.id === "pane-3");
    expect(paneThree?.tabs[0]?.key).toBe(fileTabKey("/repo/a.ts"));
  });

  it("splits a last tab onto its own edge without losing either half", () => {
    const root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    const result = splitTabToEdge(
      root,
      "pane-1",
      "horizontal",
      "pane-2",
      chatTabKey("s1"),
      "after",
    );
    const leaves = collectLeaves(result.root);
    expect(leaves.map((leaf) => leaf.id).toSorted()).toEqual(["pane-1", "pane-2"]);
    expect(leaves.reduce((count, leaf) => count + leaf.tabs.length, 0)).toBe(2);
    expect(result.activePaneId).toBe("pane-2");
  });

  it("joins a pane into its sibling without dropping tabs", () => {
    let root = addTab(createLeaf("pane-1"), "pane-1", chat("s1"));
    root = addTab(root, "pane-1", file("/repo/a.ts"));
    const split = splitLeaf(root, "pane-1", "horizontal", "pane-2", fileTabKey("/repo/a.ts"));
    const joined = joinLeaf(split.root, "pane-2");
    if (joined === null) throw new Error("expected joined root");
    const leaves = collectLeaves(joined);
    expect(leaves).toHaveLength(1);
    expect(leaves[0]?.tabs.map((tab) => tab.key).toSorted()).toEqual(
      [chatTabKey("s1"), fileTabKey("/repo/a.ts")].toSorted(),
    );
  });

  it("updates a tab in place", () => {
    const root = addTab(createLeaf("pane-1"), "pane-1", file("/repo/a.ts"));
    const next = updateTab(root, fileTabKey("/repo/a.ts"), (tab) =>
      tab.kind === "file" ? { ...tab, mode: "diff", preview: false } : tab,
    );
    const found = findTab(next, fileTabKey("/repo/a.ts"));
    expect(found?.tab.kind === "file" && found.tab.mode).toBe("diff");
  });

  it("replaces a preview chat tab and keeps pinned chat tabs", () => {
    const root = addTab(
      addTab(addTab(createLeaf("pane-1"), "pane-1", chat("pinned")), "pane-1", chat("a", true)),
      "pane-1",
      chat("b", true),
    );
    if (root.type !== "leaf") throw new Error("expected leaf");
    expect(root.tabs.map((tab) => tab.kind === "chat" && tab.sessionId)).toEqual(["pinned", "b"]);
  });

  it("promotes a preview chat when reopened pinned", () => {
    const preview = addTab(createLeaf("pane-1"), "pane-1", chat("s1", true));
    const pinned = addTab(preview, "pane-1", chat("s1", false));
    if (pinned.type !== "leaf") throw new Error("expected leaf");
    expect(pinned.tabs[0]).toMatchObject({ kind: "chat", preview: false });

    const reopened = addTab(pinned, "pane-1", chat("s1", true));
    if (reopened.type !== "leaf") throw new Error("expected leaf");
    expect(reopened.tabs[0]).toMatchObject({ kind: "chat", preview: false });
  });

  it("keeps at most one preview tab in a pane", () => {
    const leaf = createLeaf("pane-1", [
      chat("s1", true),
      chat("s2", true),
      file("/repo/a.ts", true),
    ]);
    const previews = leaf.tabs.filter((tab) => isPreviewable(tab) && tab.preview);
    expect(previews).toHaveLength(1);
    expect(previews[0]?.key).toBe(fileTabKey("/repo/a.ts"));
  });

  it("clamps split ratios", () => {
    expect(clampRatio(0)).toBe(5);
    expect(clampRatio(100)).toBe(95);
    expect(clampRatio(Number.NaN)).toBe(50);
    expect(clampRatio(42)).toBe(42);
  });

  it("identifies top-left, top-right and top-row leaves", () => {
    const single = createLeaf("p1");
    expect(topLeftLeafId(single)).toBe("p1");
    expect(topRightLeafId(single)).toBe("p1");
    expect(isTopRowLeaf(single, "p1")).toBe(true);

    // Develop-like tree: left pane ("p1") | right column (top "p2" / bottom "p3")
    const horizontal = splitLeaf(single, "p1", "horizontal", "p2").root;
    const nested = splitLeaf(horizontal, "p2", "vertical", "p3").root;
    expect(topLeftLeafId(nested)).toBe("p1");
    expect(topRightLeafId(nested)).toBe("p2");
    expect(isTopRowLeaf(nested, "p1")).toBe(true);
    expect(isTopRowLeaf(nested, "p2")).toBe(true);
    expect(isTopRowLeaf(nested, "p3")).toBe(false);

    // Vertical root: top "p1" / bottom "p2"
    const vertical = splitLeaf(single, "p1", "vertical", "p2").root;
    expect(topLeftLeafId(vertical)).toBe("p1");
    expect(topRightLeafId(vertical)).toBe("p1");
    expect(isTopRowLeaf(vertical, "p1")).toBe(true);
    expect(isTopRowLeaf(vertical, "p2")).toBe(false);
  });
});
