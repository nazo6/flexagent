/**
 * Workspace-scoped workbench layout store.
 *
 * Every workspace owns one pane tree and its active pane. Layouts stay on the
 * device (`localStorage`) because an ultrawide desktop and a phone need
 * different splits. Tabs are deduplicated by resource across the whole
 * workbench; preview slots are per pane.
 */

import {
  addTab,
  clampRatio,
  createLeaf,
  findLeaf,
  findTab,
  firstLeaf,
  activeLeaf,
  moveTab as moveTabInTree,
  removeTab,
  splitLeaf,
} from "./tree.ts";
import {
  chatTabKey,
  diffTabKey,
  fileTabKey,
  terminalTabKey,
  workspaceWorkbenchKey,
  type DiffTabScope,
  type FileDiffScope,
  type FileMode,
  type PaneLeaf,
  type PaneNode,
  type PaneSplit,
  type WorkspaceWorkbench,
  type WorkbenchContext,
  type WorkbenchTab,
} from "./types.ts";

/** The subset of `Storage` the workbench needs (injectable for tests). */
export interface WorkbenchStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface OpenTabOptions {
  /** Target pane; defaults to the active pane. */
  paneId?: string;
}

export interface OpenFileOptions extends OpenTabOptions {
  mode?: FileMode;
  scope?: FileDiffScope;
  line?: number | null;
  /** `true` (default) opens a temporary preview tab. */
  preview?: boolean;
}

export interface OpenDiffOptions extends OpenTabOptions {
  path?: string | null;
  preview?: boolean;
}

const STORAGE_KEY = "fxg:workbench";
const STORAGE_VERSION = 1;
/** Keep the most recently used workspaces; each one carries a whole tree. */
const MAX_WORKSPACES = 20;
const DEFAULT_PANE_ID = "pane-1";

interface PersistedChatTab {
  kind: "chat";
  sessionId: string;
}
interface PersistedFileTab {
  kind: "file";
  path: string;
  mode: FileMode;
  scope: FileDiffScope;
  line: number | null;
  preview: boolean;
}
interface PersistedDiffTab {
  kind: "diff";
  scope: DiffTabScope;
  path: string | null;
  preview: boolean;
}
interface PersistedTerminalTab {
  kind: "terminal";
  terminalId: string;
  seq: number;
}
interface PersistedWelcomeTab {
  kind: "welcome";
}
type PersistedTab =
  | PersistedChatTab
  | PersistedFileTab
  | PersistedDiffTab
  | PersistedTerminalTab
  | PersistedWelcomeTab;

interface PersistedLeaf {
  type: "leaf";
  id: string;
  tabs: PersistedTab[];
  activeKey: string | null;
}
interface PersistedSplit {
  type: "split";
  id: string;
  direction: PaneSplit["direction"];
  ratio: number;
  first: PersistedNode;
  second: PersistedNode;
}
type PersistedNode = PersistedLeaf | PersistedSplit;

interface PersistedWorkbench {
  root: PersistedNode;
  activePaneId: string;
  updatedAt: number;
}

interface PersistedStore {
  version: number;
  workspaces: Record<string, PersistedWorkbench>;
}

function defaultStorage(): WorkbenchStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function positiveInteger(value: unknown, fallback: number): number {
  return typeof value === "number" && Number.isInteger(value) && value > 0 ? value : fallback;
}

function restoreTab(value: unknown): WorkbenchTab | null {
  if (!isRecord(value) || typeof value.kind !== "string") return null;
  switch (value.kind) {
    case "chat": {
      if (typeof value.sessionId !== "string" || value.sessionId.length === 0) return null;
      return {
        kind: "chat",
        key: chatTabKey(value.sessionId),
        sessionId: value.sessionId,
      };
    }
    case "file": {
      if (typeof value.path !== "string" || value.path.length === 0) return null;
      return {
        kind: "file",
        key: fileTabKey(value.path),
        path: value.path,
        mode: value.mode === "diff" ? "diff" : "view",
        scope: value.scope === "branch_base" ? "branch_base" : "uncommitted",
        line: positiveInteger(value.line, 0) || null,
        preview: value.preview === true,
      };
    }
    case "diff": {
      const scope =
        value.scope === "session" || value.scope === "worktree" || value.scope === "branch"
          ? value.scope
          : "session";
      const path = typeof value.path === "string" && value.path.length > 0 ? value.path : null;
      return {
        kind: "diff",
        key: diffTabKey(scope, path),
        scope,
        path,
        preview: value.preview === true,
      };
    }
    case "terminal": {
      if (typeof value.terminalId !== "string" || value.terminalId.length === 0) return null;
      return {
        kind: "terminal",
        key: terminalTabKey(value.terminalId),
        terminalId: value.terminalId,
        seq: positiveInteger(value.seq, 1),
      };
    }
    case "welcome":
      return { kind: "welcome", key: "welcome" };
    default:
      return null;
  }
}

function restoreNode(value: unknown, depth = 0): PaneNode | null {
  if (!isRecord(value) || depth > 32) return null;
  if (typeof value.id !== "string" || value.id.length === 0) return null;

  if (value.type === "leaf") {
    const tabs: WorkbenchTab[] = [];
    if (Array.isArray(value.tabs)) {
      for (const raw of value.tabs) {
        const tab = restoreTab(raw);
        if (tab !== null) tabs.push(tab);
      }
    }
    const activeKey = typeof value.activeKey === "string" ? value.activeKey : null;
    return createLeaf(value.id, tabs, activeKey);
  }

  if (value.type === "split") {
    const direction =
      value.direction === "horizontal" || value.direction === "vertical"
        ? value.direction
        : "horizontal";
    const first = restoreNode(value.first, depth + 1);
    const second = restoreNode(value.second, depth + 1);
    if (first === null || second === null) return null;
    return {
      type: "split",
      id: value.id,
      direction,
      ratio: clampRatio(typeof value.ratio === "number" ? value.ratio : 50),
      first,
      second,
    };
  }

  return null;
}

function restoreWorkspace(value: unknown): WorkspaceWorkbench | null {
  if (!isRecord(value)) return null;
  const root = restoreNode(value.root);
  if (root === null) return null;
  const activePaneId =
    typeof value.activePaneId === "string" && findLeaf(root, value.activePaneId) !== null
      ? value.activePaneId
      : firstLeaf(root).id;
  return {
    root,
    activePaneId,
    updatedAt:
      typeof value.updatedAt === "number" && Number.isFinite(value.updatedAt)
        ? value.updatedAt
        : Date.now(),
  };
}

function persistTab(tab: WorkbenchTab): PersistedTab {
  switch (tab.kind) {
    case "chat":
      return { kind: "chat", sessionId: tab.sessionId };
    case "file":
      return {
        kind: "file",
        path: tab.path,
        mode: tab.mode,
        scope: tab.scope,
        line: tab.line,
        preview: tab.preview,
      };
    case "diff":
      return { kind: "diff", scope: tab.scope, path: tab.path, preview: tab.preview };
    case "terminal":
      return { kind: "terminal", terminalId: tab.terminalId, seq: tab.seq };
    case "welcome":
      return { kind: "welcome" };
  }
}

function persistNode(node: PaneNode): PersistedNode {
  if (node.type === "leaf") {
    return {
      type: "leaf",
      id: node.id,
      tabs: node.tabs.map(persistTab),
      activeKey: node.activeKey,
    };
  }
  return {
    type: "split",
    id: node.id,
    direction: node.direction,
    ratio: node.ratio,
    first: persistNode(node.first),
    second: persistNode(node.second),
  };
}

function load(storage: WorkbenchStorage | null): Record<string, WorkspaceWorkbench> {
  if (storage === null) return {};
  try {
    const raw = storage.getItem(STORAGE_KEY);
    if (raw === null) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed) || parsed.version !== STORAGE_VERSION) return {};
    const workspaces: Record<string, WorkspaceWorkbench> = {};
    if (isRecord(parsed.workspaces)) {
      for (const [key, value] of Object.entries(parsed.workspaces)) {
        const workspace = restoreWorkspace(value);
        if (workspace !== null) workspaces[key] = workspace;
      }
    }
    return pruneToLimit(workspaces, null);
  } catch {
    return {};
  }
}

function serialize(workspaces: Record<string, WorkspaceWorkbench>): string {
  const entries = Object.entries(workspaces)
    .toSorted((a, b) => b[1].updatedAt - a[1].updatedAt)
    .slice(0, MAX_WORKSPACES);
  const persisted: PersistedStore = {
    version: STORAGE_VERSION,
    workspaces: Object.fromEntries(
      entries.map(([key, workspace]) => [
        key,
        {
          root: persistNode(workspace.root),
          activePaneId: workspace.activePaneId,
          updatedAt: workspace.updatedAt,
        } satisfies PersistedWorkbench,
      ]),
    ),
  };
  return JSON.stringify(persisted);
}

function pruneToLimit(
  workspaces: Record<string, WorkspaceWorkbench>,
  keepKey: string | null,
): Record<string, WorkspaceWorkbench> {
  const keys = Object.keys(workspaces);
  if (keys.length <= MAX_WORKSPACES) return workspaces;
  const removable = keys
    .filter((key) => key !== keepKey)
    .toSorted((a, b) => (workspaces[a]?.updatedAt ?? 0) - (workspaces[b]?.updatedAt ?? 0));
  const pruned = { ...workspaces };
  for (const key of removable.slice(0, keys.length - MAX_WORKSPACES)) {
    delete pruned[key];
  }
  return pruned;
}

/** Next free `pane-N` id inside a tree. */
function nextPaneId(root: PaneNode): string {
  const ids = new Set<number>();
  const visit = (node: PaneNode): void => {
    if (node.type === "split") {
      visit(node.first);
      visit(node.second);
      return;
    }
    const match = /^pane-(\d+)$/.exec(node.id);
    if (match?.[1] !== undefined) ids.add(Number(match[1]));
  };
  visit(root);
  let next = 1;
  while (ids.has(next)) next += 1;
  return `pane-${next}`;
}

/**
 * Workbench state for one browser profile.
 *
 * `setContext` swaps the current workspace; switching sessions inside the same
 * workspace only updates the context and keeps the tree.
 */
export class WorkbenchStore {
  workspaces = $state<Record<string, WorkspaceWorkbench>>({});
  currentKey = $state<string | null>(null);
  context = $state<WorkbenchContext | null>(null);

  private storage: WorkbenchStorage | null;

  constructor(storage: WorkbenchStorage | null = defaultStorage()) {
    this.storage = storage;
    this.workspaces = load(storage);
  }

  get workspace(): WorkspaceWorkbench | null {
    return this.currentKey === null ? null : (this.workspaces[this.currentKey] ?? null);
  }

  get root(): PaneNode | null {
    return this.workspace?.root ?? null;
  }

  get activePane(): PaneLeaf | null {
    const workspace = this.workspace;
    if (workspace === null) return null;
    return activeLeaf(workspace.root, workspace.activePaneId);
  }

  get activeTab(): WorkbenchTab | null {
    const pane = this.activePane;
    if (pane === null || pane.activeKey === null) return null;
    return pane.tabs.find((tab) => tab.key === pane.activeKey) ?? null;
  }

  /** Points the workbench at a workspace. Only a workspace change swaps state. */
  setContext(context: WorkbenchContext | null): void {
    this.context = context;
    if (context === null) {
      this.currentKey = null;
      return;
    }
    const key = workspaceWorkbenchKey(context.nodeId, context.localPath);
    if (key === this.currentKey) return;
    this.currentKey = key;
    if (this.workspaces[key] === undefined) {
      this.workspaces = pruneToLimit(
        {
          ...this.workspaces,
          [key]: {
            root: createLeaf(DEFAULT_PANE_ID),
            activePaneId: DEFAULT_PANE_ID,
            updatedAt: Date.now(),
          },
        },
        key,
      );
      this.persist();
    }
  }

  openChat(sessionId: string, options: OpenTabOptions = {}): void {
    this.openTab({ kind: "chat", key: chatTabKey(sessionId), sessionId }, options);
  }

  openFile(path: string, options: OpenFileOptions = {}): void {
    this.openTab(
      {
        kind: "file",
        key: fileTabKey(path),
        path,
        mode: options.mode ?? "view",
        scope: options.scope ?? "uncommitted",
        line: options.line ?? null,
        preview: options.preview ?? true,
      },
      options,
    );
  }

  openDiff(scope: DiffTabScope, options: OpenDiffOptions = {}): void {
    const path = options.path ?? null;
    this.openTab(
      {
        kind: "diff",
        key: diffTabKey(scope, path),
        scope,
        path,
        preview: options.preview ?? true,
      },
      options,
    );
  }

  openTerminal(terminalId: string, seq: number, options: OpenTabOptions = {}): void {
    this.openTab(
      {
        kind: "terminal",
        key: terminalTabKey(terminalId),
        terminalId,
        seq: positiveInteger(seq, 1),
      },
      options,
    );
  }

  closeTab(paneId: string, key: string): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const root = removeTab(workspace.root, paneId, key);
    const activePaneId = findLeaf(root, workspace.activePaneId)?.id ?? firstLeaf(root).id;
    this.update((current) => ({ ...current, root, activePaneId }));
  }

  activateTab(paneId: string, key: string): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const leaf = findLeaf(workspace.root, paneId);
    if (leaf === null || !leaf.tabs.some((tab) => tab.key === key)) return;
    if (leaf.activeKey === key && workspace.activePaneId === paneId) return;
    this.update((current) => ({
      ...current,
      root: mapLeafActive(current.root, paneId, key),
      activePaneId: paneId,
    }));
  }

  activatePane(paneId: string): void {
    const workspace = this.workspace;
    if (workspace === null || findLeaf(workspace.root, paneId) === null) return;
    if (workspace.activePaneId === paneId) return;
    this.update((current) => ({ ...current, activePaneId: paneId }));
  }

  moveTab(fromPaneId: string, key: string, toPaneId: string, index: number | null = null): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const root = moveTabInTree(workspace.root, fromPaneId, key, toPaneId, index);
    const activePaneId = findLeaf(root, toPaneId)?.id ?? firstLeaf(root).id;
    this.update((current) => ({ ...current, root, activePaneId }));
  }

  splitPane(direction: PaneSplit["direction"], key: string | null = null): string | null {
    const workspace = this.workspace;
    if (workspace === null) return null;
    const newPaneId = nextPaneId(workspace.root);
    const result = splitLeaf(workspace.root, workspace.activePaneId, direction, newPaneId, key);
    if (result.root === workspace.root) return null;
    this.update((current) => ({
      ...current,
      root: result.root,
      activePaneId: result.activePaneId,
    }));
    return result.activePaneId;
  }

  setSplitRatio(splitId: string, ratio: number): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const next = mapSplitRatio(workspace.root, splitId, clampRatio(ratio));
    if (next === workspace.root) return;
    this.update((current) => ({ ...current, root: next }));
  }

  /**
   * Drops layouts for workspaces that no longer exist.
   *
   * Call only with a complete workspace list (project bindings loaded for an
   * online node). The current workspace is kept so a transient load does not
   * drop the layout the reader is using.
   */
  pruneWorkspaces(knownKeys: Iterable<string>): void {
    const known = new Set(knownKeys);
    if (this.currentKey !== null) known.add(this.currentKey);
    const next: Record<string, WorkspaceWorkbench> = {};
    let changed = false;
    for (const [key, workspace] of Object.entries(this.workspaces)) {
      if (known.has(key)) {
        next[key] = workspace;
      } else {
        changed = true;
      }
    }
    if (!changed) return;
    this.workspaces = next;
    this.persist();
  }

  private openTab(tab: WorkbenchTab, options: OpenTabOptions): void {
    const workspace = this.workspace;
    if (workspace === null) return;

    const existing = findTab(workspace.root, tab.key);
    if (existing !== null) {
      const root = addTab(workspace.root, existing.leaf.id, tab);
      this.update((current) => ({ ...current, root, activePaneId: existing.leaf.id }));
      return;
    }

    const target =
      findLeaf(workspace.root, options.paneId ?? "") ??
      findLeaf(workspace.root, workspace.activePaneId) ??
      firstLeaf(workspace.root);
    const root = addTab(workspace.root, target.id, tab);
    this.update((current) => ({ ...current, root, activePaneId: target.id }));
  }

  private update(change: (workspace: WorkspaceWorkbench) => WorkspaceWorkbench): void {
    const key = this.currentKey;
    if (key === null) return;
    const current = this.workspaces[key];
    if (current === undefined) return;
    const next = { ...change(current), updatedAt: Date.now() };
    this.workspaces = pruneToLimit({ ...this.workspaces, [key]: next }, key);
    this.persist();
  }

  private persist(): void {
    if (this.storage === null) return;
    try {
      this.storage.setItem(STORAGE_KEY, serialize(this.workspaces));
    } catch {
      /* Ignore quota / storage errors. */
    }
  }
}

function mapLeafActive(root: PaneNode, paneId: string, key: string): PaneNode {
  if (root.type === "leaf") {
    return root.id === paneId ? { ...root, activeKey: key } : root;
  }
  const first = mapLeafActive(root.first, paneId, key);
  const second = mapLeafActive(root.second, paneId, key);
  if (first === root.first && second === root.second) return root;
  return { ...root, first, second };
}

function mapSplitRatio(root: PaneNode, splitId: string, ratio: number): PaneNode {
  if (root.type === "leaf") return root;
  const first = mapSplitRatio(root.first, splitId, ratio);
  const second = mapSplitRatio(root.second, splitId, ratio);
  if (root.id === splitId) {
    return first === root.first && second === root.second && root.ratio === ratio
      ? root
      : { ...root, ratio, first, second };
  }
  if (first === root.first && second === root.second) return root;
  return { ...root, first, second };
}

export const workbench = new WorkbenchStore();
