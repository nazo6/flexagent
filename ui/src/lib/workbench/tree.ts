/**
 * Pure operations on the workbench pane tree.
 *
 * The store owns the mutable `$state` wrapper; these helpers return new trees
 * so the layout rules can be tested without Svelte.
 */

import {
  isPreviewable,
  type PaneLeaf,
  type PaneNode,
  type PaneSplit,
  type WorkbenchTab,
} from "./types.ts";

export const WELCOME_KEY = "welcome";
const MIN_RATIO = 5;
const MAX_RATIO = 95;
const DEFAULT_RATIO = 50;

export function welcomeTab(): WorkbenchTab {
  return { kind: "welcome", key: WELCOME_KEY };
}

export function isWelcome(tab: WorkbenchTab): boolean {
  return tab.kind === "welcome";
}

/** Creates a leaf and guarantees a valid active tab. */
export function createLeaf(
  id: string,
  tabs: WorkbenchTab[] = [],
  activeKey: string | null = null,
): PaneLeaf {
  const unique = dedupeTabs(tabs);
  const normalized = unique.length === 0 ? [welcomeTab()] : withoutWelcome(singlePreview(unique));
  const active =
    activeKey !== null && normalized.some((tab) => tab.key === activeKey)
      ? activeKey
      : (normalized[0]?.key ?? null);
  return { type: "leaf", id, tabs: normalized, activeKey: active };
}

export function welcomeLeaf(id: string): PaneLeaf {
  return createLeaf(id);
}

function dedupeTabs(tabs: WorkbenchTab[]): WorkbenchTab[] {
  const seen = new Set<string>();
  const unique: WorkbenchTab[] = [];
  for (const tab of tabs) {
    if (seen.has(tab.key)) continue;
    seen.add(tab.key);
    unique.push(tab);
  }
  return unique;
}

function withoutWelcome(tabs: WorkbenchTab[]): WorkbenchTab[] {
  return tabs.length > 1 ? tabs.filter((tab) => !isWelcome(tab)) : tabs;
}

/** A pane owns at most one preview tab; older previews become pinned. */
function singlePreview(tabs: WorkbenchTab[]): WorkbenchTab[] {
  const lastPreview = tabs.findLastIndex((tab) => isPreviewable(tab) && tab.preview);
  if (lastPreview === -1) return tabs;
  return tabs.map((tab, index) =>
    isPreviewable(tab) && tab.preview && index !== lastPreview ? { ...tab, preview: false } : tab,
  );
}

/** Normalizes a persisted or edited leaf in place-free form. */
export function normalizeLeaf(leaf: PaneLeaf): PaneLeaf {
  return createLeaf(leaf.id, leaf.tabs, leaf.activeKey);
}

export function findLeaf(node: PaneNode, paneId: string): PaneLeaf | null {
  if (node.type === "leaf") return node.id === paneId ? node : null;
  return findLeaf(node.first, paneId) ?? findLeaf(node.second, paneId);
}

export function findTab(node: PaneNode, key: string): { leaf: PaneLeaf; tab: WorkbenchTab } | null {
  if (node.type === "leaf") {
    const tab = node.tabs.find((candidate) => candidate.key === key);
    return tab === undefined ? null : { leaf: node, tab };
  }
  return findTab(node.first, key) ?? findTab(node.second, key);
}

export function collectLeaves(node: PaneNode): PaneLeaf[] {
  if (node.type === "leaf") return [node];
  return [...collectLeaves(node.first), ...collectLeaves(node.second)];
}

/** All tabs in tree order, skipping the empty-state tab. */
export function collectTabs(node: PaneNode): WorkbenchTab[] {
  return collectLeaves(node).flatMap((leaf) => leaf.tabs.filter((tab) => !isWelcome(tab)));
}

/** First chat tab in tree order, used as the mobile main surface. */
export function firstChatTab(node: PaneNode): WorkbenchTab | null {
  for (const tab of collectTabs(node)) {
    if (tab.kind === "chat") return tab;
  }
  return null;
}

export function firstLeaf(node: PaneNode): PaneLeaf {
  return node.type === "leaf" ? node : firstLeaf(node.first);
}

/** Leaf touching the top-left corner of the pane tree. */
export function topLeftLeafId(node: PaneNode): string {
  return node.type === "leaf" ? node.id : topLeftLeafId(node.first);
}

/** Leaf touching the top-right corner of the pane tree. */
export function topRightLeafId(node: PaneNode): string {
  if (node.type === "leaf") return node.id;
  return node.direction === "horizontal" ? topRightLeafId(node.second) : topRightLeafId(node.first);
}

/** Whether `leafId` sits along the top edge of the workbench tree. */
export function isTopRowLeaf(node: PaneNode, leafId: string): boolean {
  if (node.type === "leaf") return node.id === leafId;
  if (node.direction === "horizontal") {
    return isTopRowLeaf(node.first, leafId) || isTopRowLeaf(node.second, leafId);
  }
  return isTopRowLeaf(node.first, leafId);
}

export function activeLeaf(node: PaneNode, activePaneId: string): PaneLeaf {
  return findLeaf(node, activePaneId) ?? firstLeaf(node);
}

/** Replaces one leaf and leaves the rest of the tree untouched. */
function mapLeaf(node: PaneNode, paneId: string, change: (leaf: PaneLeaf) => PaneLeaf): PaneNode {
  if (node.type === "leaf") return node.id === paneId ? change(node) : node;
  const first = mapLeaf(node.first, paneId, change);
  const second = mapLeaf(node.second, paneId, change);
  if (first === node.first && second === node.second) return node;
  return { ...node, first, second };
}

export interface AddTabOptions {
  /**
   * Pins the pane's current preview tab instead of replacing it when this
   * returns `true` for its key. The store uses it to keep a preview tab that
   * holds an unsaved edit, so opening another file cannot discard the draft.
   */
  keepPreview?: (key: string) => boolean;
}

/** Adds a tab to a leaf, or updates the existing tab with the same key. */
export function addTab(
  root: PaneNode,
  paneId: string,
  tab: WorkbenchTab,
  options: AddTabOptions = {},
): PaneNode {
  return mapLeaf(root, paneId, (leaf) => {
    const existing = leaf.tabs.findIndex((candidate) => candidate.key === tab.key);
    if (existing !== -1) {
      const tabs = leaf.tabs.map((candidate, index) =>
        index === existing ? mergeTab(candidate, tab) : candidate,
      );
      return { ...leaf, tabs, activeKey: tab.key };
    }

    let tabs = leaf.tabs;
    let previewIndex =
      isPreviewable(tab) && tab.preview
        ? leaf.tabs.findIndex((candidate) => isPreviewable(candidate) && candidate.preview)
        : -1;
    if (previewIndex !== -1) {
      const current = leaf.tabs[previewIndex];
      if (current !== undefined && options.keepPreview?.(current.key) === true) {
        tabs = leaf.tabs.map((candidate, index) =>
          index === previewIndex && isPreviewable(candidate)
            ? { ...candidate, preview: false }
            : candidate,
        );
        previewIndex = -1;
      }
    }
    if (previewIndex !== -1) {
      const replaced = tabs.map((candidate, index) => (index === previewIndex ? tab : candidate));
      return { ...leaf, tabs: replaced, activeKey: tab.key };
    }

    const added = withoutWelcome([...tabs, tab]);
    return { ...leaf, tabs: added, activeKey: tab.key };
  });
}

/** Keeps the existing position when reopening the same resource. */
function mergeTab(current: WorkbenchTab, next: WorkbenchTab): WorkbenchTab {
  if (current.kind === "chat" && next.kind === "chat") {
    return { ...current, preview: current.preview && next.preview };
  }
  if (current.kind === "file" && next.kind === "file") {
    return {
      ...current,
      mode: next.mode,
      scope: next.scope,
      line: next.line,
      preview: current.preview && next.preview,
    };
  }
  if (current.kind === "diff" && next.kind === "diff") {
    return { ...current, preview: current.preview && next.preview };
  }
  return current;
}

/** Replaces one tab's metadata without changing its pane or position. */
export function updateTab(
  root: PaneNode,
  key: string,
  change: (tab: WorkbenchTab) => WorkbenchTab,
): PaneNode {
  const found = findTab(root, key);
  if (found === null) return root;
  return mapLeaf(root, found.leaf.id, (leaf) => ({
    ...leaf,
    tabs: leaf.tabs.map((tab) => (tab.key === key ? change(tab) : tab)),
  }));
}

/** Focuses an existing tab wherever it lives in the tree. */
export function focusTab(
  root: PaneNode,
  key: string,
): { root: PaneNode; activePaneId: string } | null {
  const found = findTab(root, key);
  if (found === null) return null;
  return {
    root: mapLeaf(root, found.leaf.id, (leaf) => ({ ...leaf, activeKey: key })),
    activePaneId: found.leaf.id,
  };
}

/**
 * Removes a tab and collapses an empty pane into its sibling.
 *
 * The last pane never disappears: removing its final tab leaves a `welcome`
 * pane so the workbench always has a place to open the next view.
 */
export function removeTab(root: PaneNode, paneId: string, key: string): PaneNode {
  const next = mapLeaf(root, paneId, (leaf) => {
    const index = leaf.tabs.findIndex((tab) => tab.key === key);
    if (index === -1) return leaf;
    const tabs = leaf.tabs.filter((tab) => tab.key !== key);
    if (tabs.length === 0) return { ...leaf, tabs: [], activeKey: null };
    const activeKey =
      leaf.activeKey === key
        ? (tabs[Math.min(index, tabs.length - 1)]?.key ?? null)
        : leaf.activeKey;
    return normalizeLeaf({ ...leaf, tabs, activeKey });
  });
  return pruneEmpty(next) ?? welcomeLeaf(paneId);
}

/** Removes empty leaves, promoting the remaining sibling. */
function pruneEmpty(node: PaneNode): PaneNode | null {
  if (node.type === "leaf") {
    return node.tabs.length === 0 ? null : normalizeLeaf(node);
  }
  const first = pruneEmpty(node.first);
  const second = pruneEmpty(node.second);
  if (first === null) return second;
  if (second === null) return first;
  if (first === node.first && second === node.second) return node;
  return { ...node, first, second };
}

/**
 * Moves a tab between panes, or reorders it inside one pane.
 *
 * A source pane that becomes empty is collapsed into its sibling.
 */
export function moveTab(
  root: PaneNode,
  fromPaneId: string,
  key: string,
  toPaneId: string,
  index: number | null = null,
): PaneNode {
  const source = findLeaf(root, fromPaneId);
  const target = findLeaf(root, toPaneId);
  if (source === null || target === null) return root;
  const sourceIndex = source.tabs.findIndex((tab) => tab.key === key);
  if (sourceIndex === -1) return root;

  if (fromPaneId === toPaneId) {
    const tab = source.tabs[sourceIndex];
    if (tab === undefined) return root;
    const tabs = source.tabs.filter((candidate) => candidate.key !== key);
    const insertAt = clampIndex(index, tabs.length);
    tabs.splice(insertAt, 0, tab);
    return mapLeaf(root, fromPaneId, (leaf) => ({ ...leaf, tabs, activeKey: key }));
  }

  const tab = source.tabs[sourceIndex];
  if (tab === undefined) return root;
  const next = mapLeaf(
    mapLeaf(root, fromPaneId, (leaf) => {
      const tabs = leaf.tabs.filter((candidate) => candidate.key !== key);
      return tabs.length === 0
        ? { ...leaf, tabs: [], activeKey: null }
        : normalizeLeaf({
            ...leaf,
            tabs,
            activeKey:
              leaf.activeKey === key
                ? (tabs[Math.min(sourceIndex, tabs.length - 1)]?.key ?? null)
                : leaf.activeKey,
          });
    }),
    toPaneId,
    (leaf) => {
      const tabs = withoutWelcome(leaf.tabs.filter((candidate) => candidate.key !== key));
      const insertAt = clampIndex(index, tabs.length);
      tabs.splice(insertAt, 0, tab);
      return { ...leaf, tabs, activeKey: key };
    },
  );
  return pruneEmpty(next) ?? welcomeLeaf(fromPaneId);
}

function clampIndex(index: number | null, length: number): number {
  if (index === null || !Number.isInteger(index)) return length;
  return Math.max(0, Math.min(length, index));
}

/**
 * Splits a pane. When `key` is given, that tab moves into the new pane;
 * otherwise the new pane starts empty with a `welcome` tab.
 */
export function splitLeaf(
  root: PaneNode,
  paneId: string,
  direction: PaneSplit["direction"],
  newPaneId: string,
  key: string | null = null,
): { root: PaneNode; activePaneId: string } {
  const leaf = findLeaf(root, paneId);
  if (leaf === null) return { root, activePaneId: paneId };

  let source = leaf;
  let moved: WorkbenchTab | null = null;
  if (key !== null) {
    const index = leaf.tabs.findIndex((tab) => tab.key === key);
    if (index !== -1) {
      moved = leaf.tabs[index] ?? null;
      const tabs = leaf.tabs.filter((candidate) => candidate.key !== key);
      source = tabs.length === 0 ? welcomeLeaf(leaf.id) : normalizeLeaf({ ...leaf, tabs });
    }
  }

  const target =
    moved === null
      ? welcomeLeaf(newPaneId)
      : { ...welcomeLeaf(newPaneId), tabs: [moved], activeKey: moved.key };
  const split: PaneSplit = {
    type: "split",
    id: `split-${newPaneId}`,
    direction,
    ratio: DEFAULT_RATIO,
    first: source,
    second: target,
  };
  return { root: replaceLeafWithSplit(root, paneId, split), activePaneId: newPaneId };
}

function replaceLeafWithSplit(node: PaneNode, paneId: string, split: PaneSplit): PaneNode {
  if (node.type === "leaf") return node.id === paneId ? split : node;
  return {
    ...node,
    first: replaceLeafWithSplit(node.first, paneId, split),
    second: replaceLeafWithSplit(node.second, paneId, split),
  };
}

/**
 * Removes a tab for a move without leaving a `welcome` placeholder behind.
 *
 * Returns `root: null` when the source pane was the only leaf and became empty;
 * the caller decides whether the tab lands in a new split or nowhere.
 */
function detachTab(
  root: PaneNode,
  paneId: string,
  key: string,
): { root: PaneNode | null; tab: WorkbenchTab | null } {
  const leaf = findLeaf(root, paneId);
  if (leaf === null) return { root, tab: null };
  const index = leaf.tabs.findIndex((tab) => tab.key === key);
  if (index === -1) return { root, tab: null };
  const tab = leaf.tabs[index] ?? null;
  const tabs = leaf.tabs.filter((candidate) => candidate.key !== key);
  const next = mapLeaf(root, paneId, () =>
    tabs.length === 0
      ? { ...leaf, tabs: [], activeKey: null }
      : normalizeLeaf({
          ...leaf,
          tabs,
          activeKey:
            leaf.activeKey === key
              ? (tabs[Math.min(index, tabs.length - 1)]?.key ?? null)
              : leaf.activeKey,
        }),
  );
  return { root: pruneEmpty(next), tab };
}

/**
 * Moves a tab and splits the target pane on one of its edges.
 *
 * `placement` decides whether the moved tab becomes the first (left/top) or the
 * second (right/bottom) child of the new split. Dropping a pane's last tab onto
 * its own edge keeps both halves alive.
 */
export function splitTabToEdge(
  root: PaneNode,
  targetPaneId: string,
  direction: PaneSplit["direction"],
  newPaneId: string,
  key: string,
  placement: "before" | "after",
): { root: PaneNode; activePaneId: string } {
  const found = findTab(root, key);
  if (found === null) return { root, activePaneId: targetPaneId };
  const detached = detachTab(root, found.leaf.id, key);
  const tab = detached.tab;
  if (tab === null) return { root, activePaneId: targetPaneId };

  // The target can disappear when it was the source pane's last tab.
  const base = detached.root ?? welcomeLeaf(targetPaneId);
  const target = findLeaf(base, targetPaneId) ?? firstLeaf(base);
  const moved = createLeaf(newPaneId, [tab], tab.key);
  const split: PaneSplit = {
    type: "split",
    id: `split-${newPaneId}`,
    direction,
    ratio: DEFAULT_RATIO,
    first: placement === "before" ? moved : target,
    second: placement === "before" ? target : moved,
  };
  return {
    root: replaceLeafWithSplit(base, target.id, split),
    activePaneId: newPaneId,
  };
}

/**
 * Joins a leaf pane into its sibling and collapses the split.
 *
 * Tabs move to the first leaf of the sibling subtree so nothing is lost. Only a
 * leaf that is a direct child of a split is joined; deeper panes are closed by
 * closing their tabs or by splitting again.
 */
export function joinLeaf(root: PaneNode, paneId: string): PaneNode | null {
  if (root.type === "leaf") return null;

  if (root.first.type === "leaf" && root.first.id === paneId) {
    return mergeLeafIntoSibling(root.first, root.second);
  }
  if (root.second.type === "leaf" && root.second.id === paneId) {
    return mergeLeafIntoSibling(root.second, root.first);
  }

  const first = joinLeaf(root.first, paneId);
  if (first !== null) return { ...root, first };
  const second = joinLeaf(root.second, paneId);
  if (second !== null) return { ...root, second };
  return null;
}

function mergeLeafIntoSibling(source: PaneLeaf, sibling: PaneNode): PaneNode {
  const tabs = source.tabs.filter((tab) => !isWelcome(tab));
  if (tabs.length === 0) return sibling;
  const target = firstLeaf(sibling);
  let next = sibling;
  for (const tab of tabs) next = addTab(next, target.id, tab);
  return next;
}

export function clampRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) return DEFAULT_RATIO;
  return Math.max(MIN_RATIO, Math.min(MAX_RATIO, ratio));
}
