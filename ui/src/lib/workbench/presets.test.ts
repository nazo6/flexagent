import { describe, expect, it } from "vitest";
import { applyPreset } from "./presets.ts";
import { collectLeaves, collectTabs, createLeaf, addTab } from "./tree.ts";
import {
  chatTabKey,
  diffTabKey,
  fileTabKey,
  terminalTabKey,
  type PaneNode,
  type WorkbenchTab,
} from "./types.ts";

function sampleRoot(): PaneNode {
  let root: PaneNode = createLeaf("pane-1");
  const tabs: WorkbenchTab[] = [
    { kind: "chat", key: chatTabKey("s1"), sessionId: "s1", preview: false },
    {
      kind: "chat",
      key: chatTabKey("s2"),
      sessionId: "s2",
      preview: false,
    },
    {
      kind: "file",
      key: fileTabKey("/repo/a.ts"),
      path: "/repo/a.ts",
      mode: "view",
      scope: "uncommitted",
      line: null,
      preview: false,
    },
    {
      kind: "diff",
      key: diffTabKey("session", null, "s1"),
      scope: "session",
      sessionId: "s1",
      path: null,
      preview: false,
    },
    {
      kind: "terminal",
      key: terminalTabKey("terminal-1"),
      terminalId: "terminal-1",
      seq: 1,
    },
  ];
  for (const tab of tabs) root = addTab(root, "pane-1", tab);
  return root;
}

function kindsByLeaf(root: PaneNode): string[][] {
  return collectLeaves(root).map((leaf) => leaf.tabs.map((tab) => tab.kind));
}

describe("workbench presets", () => {
  it("keeps every open resource exactly once", () => {
    const root = sampleRoot();
    for (const preset of ["agent", "review", "develop", "terminal"] as const) {
      const result = applyPreset(root, preset);
      const keys = collectTabs(result.root).map((tab) => tab.key);
      expect(keys.toSorted()).toEqual(
        collectTabs(root)
          .map((tab) => tab.key)
          .toSorted(),
      );
    }
  });

  it("collapses to one pane for the Agent preset", () => {
    const result = applyPreset(sampleRoot(), "agent");
    expect(collectLeaves(result.root)).toHaveLength(1);
    expect(kindsByLeaf(result.root)).toEqual([["chat", "chat", "file", "diff", "terminal"]]);
  });

  it("puts review surfaces beside chat for the Review preset", () => {
    const result = applyPreset(sampleRoot(), "review");
    expect(result.root.type).toBe("split");
    if (result.root.type !== "split") return;
    expect(result.root.direction).toBe("horizontal");
    expect(result.root.ratio).toBe(65);
    expect(kindsByLeaf(result.root)).toEqual([
      ["file", "diff", "terminal"],
      ["chat", "chat"],
    ]);
  });

  it("arranges chat, file and terminal for the Develop preset", () => {
    const result = applyPreset(sampleRoot(), "develop");
    expect(kindsByLeaf(result.root)).toEqual([["chat", "chat"], ["file", "diff"], ["terminal"]]);
  });

  it("puts a wide terminal below the work surface", () => {
    const result = applyPreset(sampleRoot(), "terminal");
    expect(result.root.type).toBe("split");
    if (result.root.type !== "split") return;
    expect(result.root.direction).toBe("vertical");
    expect(kindsByLeaf(result.root)).toEqual([["chat", "chat", "file", "diff"], ["terminal"]]);
  });

  it("uses a welcome pane for an empty slot", () => {
    let root: PaneNode = createLeaf("pane-1");
    root = addTab(root, "pane-1", {
      kind: "chat",
      key: chatTabKey("s1"),
      sessionId: "s1",
      preview: false,
    });
    const result = applyPreset(root, "develop");
    const leaves = collectLeaves(result.root);
    expect(leaves).toHaveLength(3);
    expect(leaves[1]?.tabs.map((tab) => tab.kind)).toEqual(["welcome"]);
    expect(leaves[2]?.tabs.map((tab) => tab.kind)).toEqual(["welcome"]);
  });

  it("selects a chat pane as the active pane", () => {
    const result = applyPreset(sampleRoot(), "review");
    const active = collectLeaves(result.root).find((leaf) => leaf.id === result.activePaneId);
    expect(active?.tabs.some((tab) => tab.kind === "chat")).toBe(true);
  });
});
