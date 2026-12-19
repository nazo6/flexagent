/**
 * Built-in workbench perspectives.
 *
 * A preset only rearranges the tabs that are already open. It never opens a
 * session, file, or terminal on its own: an empty slot becomes a welcome pane
 * with quick actions. Tabs that do not fit any slot keep the nearest pane that
 * accepts their kind, and are never dropped.
 */

import { collectTabs, createLeaf, firstLeaf, welcomeLeaf } from "./tree.ts";
import type {
  PaneNode,
  PaneSplit,
  WorkbenchPreset,
  WorkbenchTab,
  WorkbenchTabKind,
} from "./types.ts";

interface PresetSlot {
  accepts: WorkbenchTabKind[];
}

interface PresetLeafSpec {
  type: "leaf";
  slot: number;
}

interface PresetSplitSpec {
  type: "split";
  direction: PaneSplit["direction"];
  ratio: number;
  first: PresetSpec;
  second: PresetSpec;
}

type PresetSpec = PresetLeafSpec | PresetSplitSpec;

interface PresetDefinition {
  slots: PresetSlot[];
  root: PresetSpec;
}

const ALL_KINDS: WorkbenchTabKind[] = ["chat", "file", "diff", "terminal"];

const PRESETS: Record<WorkbenchPreset, PresetDefinition> = {
  agent: {
    slots: [{ accepts: ALL_KINDS }],
    root: { type: "leaf", slot: 0 },
  },
  review: {
    slots: [{ accepts: ["diff", "file", "terminal"] }, { accepts: ["chat"] }],
    root: {
      type: "split",
      direction: "horizontal",
      ratio: 65,
      first: { type: "leaf", slot: 0 },
      second: { type: "leaf", slot: 1 },
    },
  },
  develop: {
    slots: [{ accepts: ["chat"] }, { accepts: ["file", "diff"] }, { accepts: ["terminal"] }],
    root: {
      type: "split",
      direction: "horizontal",
      ratio: 50,
      first: { type: "leaf", slot: 0 },
      second: {
        type: "split",
        direction: "vertical",
        ratio: 58,
        first: { type: "leaf", slot: 1 },
        second: { type: "leaf", slot: 2 },
      },
    },
  },
  terminal: {
    slots: [{ accepts: ["chat", "file", "diff"] }, { accepts: ["terminal"] }],
    root: {
      type: "split",
      direction: "vertical",
      ratio: 60,
      first: { type: "leaf", slot: 0 },
      second: { type: "leaf", slot: 1 },
    },
  },
};

/** Largest numeric suffix in the tree, so preset panes get fresh ids. */
function nextPaneNumber(root: PaneNode): number {
  let max = 0;
  const visit = (node: PaneNode): void => {
    if (node.type === "split") {
      visit(node.first);
      visit(node.second);
      return;
    }
    const match = /^pane-(\d+)$/.exec(node.id);
    if (match?.[1] !== undefined) max = Math.max(max, Number(match[1]));
  };
  visit(root);
  return max + 1;
}

function assignTabs(
  tabs: WorkbenchTab[],
  slots: PresetSlot[],
): { assigned: WorkbenchTab[][]; activeSlot: number } {
  const assigned: WorkbenchTab[][] = slots.map(() => []);
  for (const tab of tabs) {
    const slot = slots.findIndex((candidate) => candidate.accepts.includes(tab.kind));
    if (slot !== -1) assigned[slot]?.push(tab);
  }

  // Anything left (an unknown kind or a future view) stays in the first pane
  // rather than disappearing.
  const placed = new Set(assigned.flat().map((tab) => tab.key));
  const leftovers = tabs.filter((tab) => !placed.has(tab.key));
  if (leftovers.length > 0) assigned[0]?.push(...leftovers);

  const activeSlot = assigned.findIndex((tabsInSlot) =>
    tabsInSlot.some((tab) => tab.kind === "chat"),
  );
  return { assigned, activeSlot: activeSlot === -1 ? 0 : activeSlot };
}

export interface PresetResult {
  root: PaneNode;
  activePaneId: string;
}

/** Rearranges the open tabs into a preset layout. */
export function applyPreset(root: PaneNode, preset: WorkbenchPreset): PresetResult {
  const definition = PRESETS[preset];
  const tabs = collectTabs(root);
  const { assigned, activeSlot } = assignTabs(tabs, definition.slots);

  let nextNumber = nextPaneNumber(root);
  const paneIds: string[] = definition.slots.map(() => `pane-${nextNumber++}`);

  const build = (spec: PresetSpec): PaneNode => {
    if (spec.type === "leaf") {
      const paneId = paneIds[spec.slot] ?? `pane-${nextNumber++}`;
      const slotTabs = assigned[spec.slot] ?? [];
      if (slotTabs.length === 0) return welcomeLeaf(paneId);
      return createLeaf(
        paneId,
        slotTabs,
        slotTabs.find((tab) => tab.kind === "chat")?.key ?? slotTabs[0]?.key ?? null,
      );
    }
    return {
      type: "split",
      id: `split-${nextNumber++}`,
      direction: spec.direction,
      ratio: spec.ratio,
      first: build(spec.first),
      second: build(spec.second),
    };
  };

  const nextRoot = build(definition.root);
  const activePaneId = paneIds[activeSlot] ?? firstLeaf(nextRoot).id;
  return { root: nextRoot, activePaneId };
}

/** Labels for the preset switcher; kept here so the store and UI agree. */
export const PRESET_ORDER: readonly WorkbenchPreset[] = ["agent", "review", "develop", "terminal"];
