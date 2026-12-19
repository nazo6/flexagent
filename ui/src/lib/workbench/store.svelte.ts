/**
 * Workspace-scoped workbench layout store.
 *
 * Every workspace owns one pane tree and its active pane. Layouts stay on the
 * device (`localStorage`) because an ultrawide desktop and a phone need
 * different splits. Tabs are deduplicated by resource across the whole
 * workbench; preview slots are per pane.
 */

import {
  activeLeaf,
  addTab,
  clampRatio,
  collectLeaves,
  collectTabs,
  createLeaf,
  findLeaf,
  findTab,
  firstChatTab,
  firstLeaf,
  focusTab as focusTabInTree,
  joinLeaf,
  moveTab as moveTabInTree,
  removeTab,
  splitLeaf,
  splitTabToEdge,
  updateTab,
} from "./tree.ts";
import { applyPreset as arrangePreset } from "./presets.ts";
import {
  chatTabKey,
  diffTabKey,
  fileTabKey,
  isPreviewable,
  isWorkbenchPreset,
  isWorkbenchSidebarPanelId,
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
  type WorkbenchPreset,
  type WorkbenchSidebarPanelId,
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

export interface OpenChatOptions extends OpenTabOptions {
  /** `true` (default) opens a temporary preview tab. */
  preview?: boolean;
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
  /** Chat that supplies the "session" scope. */
  sessionId?: string | null;
}

/**
 * Live editor buffer kept outside the tab so moving a tab between panes (which
 * remounts its view) does not discard unsaved text. Only in-memory: a draft is
 * never written to storage and disappears with the tab or the page.
 */
export interface FileDraft {
  text: string;
  baselineText: string;
  baselineHash: string | null;
}

const STORAGE_KEY = "fxg:workbench";
const STORAGE_VERSION = 1;
/** Keep the most recently used workspaces; each one carries a whole tree. */
const MAX_WORKSPACES = 20;
const MAX_TERMINALS = 8;
const DEFAULT_PANE_ID = "pane-1";

interface PersistedChatTab {
  kind: "chat";
  sessionId: string;
  preview: boolean;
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
  sessionId: string | null;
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
  maximizedPaneId: string | null;
  terminalSeq: number;
  preset: WorkbenchPreset | null;
  updatedAt: number;
}

interface PersistedStore {
  version: number;
  /**
   * Sidebar panel selection is device-wide because the panel hosts
   * project-level lists (sessions) and workspace-level tools (files, changes).
   * Keeping it out of a workspace layout means switching workspaces does not
   * replace the project-wide sessions panel.
   */
  sidebarPanel: WorkbenchSidebarPanelId;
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
        preview: value.preview === true,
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
      const sessionId =
        scope === "session" && typeof value.sessionId === "string" && value.sessionId.length > 0
          ? value.sessionId
          : null;
      return {
        kind: "diff",
        key: diffTabKey(scope, path, sessionId),
        scope,
        sessionId,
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
  const maximizedPaneId =
    typeof value.maximizedPaneId === "string" && findLeaf(root, value.maximizedPaneId) !== null
      ? value.maximizedPaneId
      : null;
  return {
    root,
    activePaneId,
    maximizedPaneId,
    terminalSeq: Math.max(positiveInteger(value.terminalSeq, 1), maxTerminalSeq(root) + 1),
    preset: isWorkbenchPreset(value.preset) ? value.preset : null,
    updatedAt:
      typeof value.updatedAt === "number" && Number.isFinite(value.updatedAt)
        ? value.updatedAt
        : Date.now(),
  };
}

/** Highest terminal ordinal present in a restored tree. */
function maxTerminalSeq(node: PaneNode): number {
  let max = 0;
  const visit = (current: PaneNode): void => {
    if (current.type === "split") {
      visit(current.first);
      visit(current.second);
      return;
    }
    for (const tab of current.tabs) {
      if (tab.kind === "terminal") max = Math.max(max, tab.seq);
    }
  };
  visit(node);
  return max;
}

function persistTab(tab: WorkbenchTab): PersistedTab {
  switch (tab.kind) {
    case "chat":
      return { kind: "chat", sessionId: tab.sessionId, preview: tab.preview };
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
      return {
        kind: "diff",
        scope: tab.scope,
        sessionId: tab.sessionId,
        path: tab.path,
        preview: tab.preview,
      };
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

interface LoadedStore {
  workspaces: Record<string, WorkspaceWorkbench>;
  sidebarPanel: WorkbenchSidebarPanelId;
}

/** Reads a pre-global panel selection from the most recently used legacy workspace. */
function legacySidebarPanel(parsed: Record<string, unknown>): WorkbenchSidebarPanelId {
  if (isRecord(parsed.workspaces)) {
    let best: { panel: WorkbenchSidebarPanelId; updatedAt: number } | null = null;
    for (const value of Object.values(parsed.workspaces)) {
      if (!isRecord(value) || !isWorkbenchSidebarPanelId(value.sidebarPanel)) continue;
      const updatedAt = typeof value.updatedAt === "number" ? value.updatedAt : 0;
      if (best === null || updatedAt > best.updatedAt) {
        best = { panel: value.sidebarPanel, updatedAt };
      }
    }
    if (best !== null) return best.panel;
  }
  return "workspaces";
}

function load(storage: WorkbenchStorage | null): LoadedStore {
  if (storage === null) return { workspaces: {}, sidebarPanel: "workspaces" };
  try {
    const raw = storage.getItem(STORAGE_KEY);
    if (raw === null) return { workspaces: {}, sidebarPanel: "workspaces" };
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed) || parsed.version !== STORAGE_VERSION) {
      return { workspaces: {}, sidebarPanel: "workspaces" };
    }
    const workspaces: Record<string, WorkspaceWorkbench> = {};
    if (isRecord(parsed.workspaces)) {
      for (const [key, value] of Object.entries(parsed.workspaces)) {
        const workspace = restoreWorkspace(value);
        if (workspace !== null) workspaces[key] = workspace;
      }
    }
    return {
      workspaces: pruneToLimit(workspaces, null),
      sidebarPanel: isWorkbenchSidebarPanelId(parsed.sidebarPanel)
        ? parsed.sidebarPanel
        : legacySidebarPanel(parsed),
    };
  } catch {
    return { workspaces: {}, sidebarPanel: "workspaces" };
  }
}

function serialize(
  workspaces: Record<string, WorkspaceWorkbench>,
  sidebarPanel: WorkbenchSidebarPanelId,
): string {
  const entries = Object.entries(workspaces)
    .toSorted((a, b) => b[1].updatedAt - a[1].updatedAt)
    .slice(0, MAX_WORKSPACES);
  const persisted: PersistedStore = {
    version: STORAGE_VERSION,
    sidebarPanel,
    workspaces: Object.fromEntries(
      entries.map(([key, workspace]) => [
        key,
        {
          root: persistNode(workspace.root),
          activePaneId: workspace.activePaneId,
          maximizedPaneId: workspace.maximizedPaneId,
          terminalSeq: workspace.terminalSeq,
          preset: workspace.preset,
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
  /**
   * Selected sidebar panel, shared by every workspace.
   *
   * The panel hosts project-level lists (sessions) and workspace tools
   * (files, changes), so the selection must survive a workspace switch.
   */
  sidebarPanel = $state<WorkbenchSidebarPanelId>("workspaces");
  /** Increments whenever a tab is opened or re-focused (mobile sheet hint). */
  tabOpenVersion = $state(0);
  /** Increments after a workspace file is saved (Changes panel refresh hint). */
  fileChangeVersion = $state(0);
  /**
   * Increments when the context moves directly from one workspace to another.
   * Initial entry, same-workspace updates, and leaving the workbench do not
   * count, so views can highlight only real workspace switches.
   */
  switchVersion = $state(0);
  /** Wall-clock time of the latest direct switch for remount-safe highlights. */
  lastSwitchAt = 0;

  private storage: WorkbenchStorage | null;
  /** Unsaved editor buffers, keyed by workspace then tab key. Never persisted. */
  private drafts = $state<Record<string, Record<string, FileDraft>>>({});

  constructor(storage: WorkbenchStorage | null = defaultStorage()) {
    this.storage = storage;
    const loaded = load(storage);
    this.workspaces = loaded.workspaces;
    this.sidebarPanel = loaded.sidebarPanel;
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

  /** Chat driving workspace-scoped tools such as session changes. */
  get chatSessionId(): string | null {
    const root = this.root;
    if (root === null) return null;
    const active = this.activeTab;
    if (active?.kind === "chat") return active.sessionId;
    // A file or terminal is focused: prefer a chat in the same pane, then the
    // first chat anywhere in the workspace.
    const paneChat = this.activePane?.tabs.find((tab) => tab.kind === "chat");
    if (paneChat?.kind === "chat") return paneChat.sessionId;
    const first = firstChatTab(root);
    return first?.kind === "chat" ? first.sessionId : null;
  }

  get maximizedPaneId(): string | null {
    return this.workspace?.maximizedPaneId ?? null;
  }

  get preset(): WorkbenchPreset | null {
    return this.workspace?.preset ?? null;
  }

  /** Points the workbench at a workspace. Only a workspace change swaps state. */
  setContext(context: WorkbenchContext | null): void {
    if (context === null) {
      if (this.context === null && this.currentKey === null) return;
      this.context = null;
      this.currentKey = null;
      this.lastSwitchAt = 0;
      return;
    }
    const key = workspaceWorkbenchKey(context.nodeId, context.localPath);
    // Keep the context identity stable for the same workspace. Replacing it on
    // every call would re-run effects that watch `context` (notably the URL
    // synchronizer) even though nothing changed.
    if (key === this.currentKey) return;
    if (this.currentKey !== null) {
      this.switchVersion += 1;
      this.lastSwitchAt = Date.now();
    } else {
      this.lastSwitchAt = 0;
    }
    this.context = context;
    this.currentKey = key;
    if (this.workspaces[key] === undefined) {
      this.workspaces = pruneToLimit(
        {
          ...this.workspaces,
          [key]: {
            root: createLeaf(DEFAULT_PANE_ID),
            activePaneId: DEFAULT_PANE_ID,
            maximizedPaneId: null,
            terminalSeq: 1,
            preset: "agent",
            updatedAt: Date.now(),
          },
        },
        key,
      );
      this.persist();
    }
  }

  /** The unsaved buffer for a tab in the current workspace, if any. */
  getDraft(tabKey: string): FileDraft | null {
    const key = this.currentKey;
    return key === null ? null : (this.drafts[key]?.[tabKey] ?? null);
  }

  /** Mirrors an editor buffer so a remount (pane move, preset) can restore it. */
  setDraft(tabKey: string, draft: FileDraft): void {
    const key = this.currentKey;
    if (key === null) return;
    (this.drafts[key] ??= {})[tabKey] = draft;
  }

  /** Drops the buffer after it is saved, discarded, or the tab is closed. */
  clearDraft(tabKey: string): void {
    const key = this.currentKey;
    if (key === null) return;
    const drafts = this.drafts[key];
    if (drafts !== undefined) delete drafts[tabKey];
  }

  /** Whether the tab holds text that differs from what was last read. */
  private isDirtyDraft(tabKey: string): boolean {
    const draft = this.getDraft(tabKey);
    return draft !== null && draft.text !== draft.baselineText;
  }

  openChat(sessionId: string, options: OpenChatOptions = {}): void {
    this.openTab(
      {
        kind: "chat",
        key: chatTabKey(sessionId),
        sessionId,
        preview: options.preview ?? true,
      },
      options,
    );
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
    const sessionId = scope === "session" ? (options.sessionId ?? this.chatSessionId) : null;
    this.openTab(
      {
        kind: "diff",
        key: diffTabKey(scope, path, sessionId),
        scope,
        sessionId,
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
    this.clearDraft(key);
    const root = removeTab(workspace.root, paneId, key);
    const activePaneId = findLeaf(root, workspace.activePaneId)?.id ?? firstLeaf(root).id;
    const maximizedPaneId =
      workspace.maximizedPaneId !== null && findLeaf(root, workspace.maximizedPaneId) !== null
        ? workspace.maximizedPaneId
        : null;
    const collapsed = collectLeaves(root).length !== collectLeaves(workspace.root).length;
    this.update((current) => ({
      ...current,
      root,
      activePaneId,
      maximizedPaneId,
      preset: collapsed ? null : current.preset,
    }));
  }

  /** Updates one file tab's mode (view / diff) and focuses it. */
  /** Marks a workspace file as changed so the Changes panel reloads. */
  notifyFileChanged(): void {
    this.fileChangeVersion += 1;
  }

  setFileMode(path: string, mode: FileMode): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const key = fileTabKey(path);
    const found = findTab(workspace.root, key);
    if (found === null) return;
    const root = updateTab(workspace.root, key, (tab) =>
      tab.kind === "file" ? { ...tab, mode } : tab,
    );
    this.update((current) => ({ ...current, root, activePaneId: found.leaf.id }));
  }

  /** Promotes a preview tab so later preview opens keep it. */
  pinTab(key: string): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const root = updateTab(workspace.root, key, (tab) =>
      isPreviewable(tab) ? { ...tab, preview: false } : tab,
    );
    if (root === workspace.root) return;
    this.update((current) => ({ ...current, root }));
  }

  setSidebarPanel(panel: WorkbenchSidebarPanelId): void {
    if (this.sidebarPanel === panel) return;
    this.sidebarPanel = panel;
    this.persist();
  }

  /** Arranges the open tabs into a built-in perspective. */
  applyPreset(preset: WorkbenchPreset): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const result = arrangePreset(workspace.root, preset);
    this.update((current) => ({
      ...current,
      root: result.root,
      activePaneId: result.activePaneId,
      maximizedPaneId: null,
      preset,
    }));
  }

  /** Maximizes one pane, or restores the split tree when it is already maximized. */
  toggleMaximize(paneId: string): void {
    const workspace = this.workspace;
    if (workspace === null || findLeaf(workspace.root, paneId) === null) return;
    const maximizedPaneId = workspace.maximizedPaneId === paneId ? null : paneId;
    this.update((current) => ({
      ...current,
      maximizedPaneId,
      activePaneId: maximizedPaneId ?? current.activePaneId,
    }));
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

  /** Focuses an existing tab anywhere in the tree. */
  focusTab(key: string): boolean {
    const workspace = this.workspace;
    if (workspace === null) return false;
    const result = focusTabInTree(workspace.root, key);
    if (result === null) return false;
    this.update((current) => ({
      ...current,
      root: result.root,
      activePaneId: result.activePaneId,
      // A focused pane outside the maximized one must become visible.
      maximizedPaneId:
        current.maximizedPaneId === result.activePaneId ? current.maximizedPaneId : null,
    }));
    return true;
  }

  moveTab(fromPaneId: string, key: string, toPaneId: string, index: number | null = null): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const root = moveTabInTree(workspace.root, fromPaneId, key, toPaneId, index);
    const activePaneId = findLeaf(root, toPaneId)?.id ?? firstLeaf(root).id;
    this.update((current) => ({
      ...current,
      root,
      activePaneId,
      preset: fromPaneId === toPaneId ? current.preset : null,
    }));
  }

  splitPane(direction: PaneSplit["direction"], key: string | null = null): string | null {
    return this.splitPaneWithTab(this.activePane?.id ?? null, direction, key, "after");
  }

  /**
   * Splits a pane and optionally moves a tab from anywhere in the workbench
   * into the new half. With no tab, the new pane starts on its welcome view.
   */
  splitPaneWithTab(
    paneId: string | null,
    direction: PaneSplit["direction"],
    key: string | null,
    placement: "before" | "after" = "after",
  ): string | null {
    const workspace = this.workspace;
    if (workspace === null) return null;
    const targetPaneId = paneId ?? workspace.activePaneId;
    if (findLeaf(workspace.root, targetPaneId) === null) return null;
    const newPaneId = nextPaneId(workspace.root);
    const result =
      key === null
        ? splitLeaf(workspace.root, targetPaneId, direction, newPaneId)
        : splitTabToEdge(workspace.root, targetPaneId, direction, newPaneId, key, placement);
    if (result.root === workspace.root) return null;
    this.update((current) => ({
      ...current,
      root: result.root,
      activePaneId: result.activePaneId,
      maximizedPaneId: null,
      preset: null,
    }));
    return result.activePaneId;
  }

  /** Moves a pane's tabs into its sibling and removes the split. */
  joinPane(paneId?: string): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const root = joinLeaf(workspace.root, paneId ?? workspace.activePaneId);
    if (root === null) return;
    const activePaneId = findLeaf(root, workspace.activePaneId)?.id ?? firstLeaf(root).id;
    this.update((current) => ({
      ...current,
      root,
      activePaneId,
      maximizedPaneId: null,
      preset: null,
    }));
  }

  /** Opens a new workspace terminal tab and focuses it. */
  openNewTerminal(paneId?: string): string | null {
    const workspace = this.workspace;
    if (workspace === null) return null;
    if (
      collectTabs(workspace.root).filter((tab) => tab.kind === "terminal").length >= MAX_TERMINALS
    ) {
      return null;
    }
    const seq = workspace.terminalSeq;
    const id = `terminal-${seq}`;
    const target =
      findLeaf(workspace.root, paneId ?? "") ??
      findLeaf(workspace.root, workspace.activePaneId) ??
      firstLeaf(workspace.root);
    const tab: WorkbenchTab = {
      kind: "terminal",
      key: terminalTabKey(id),
      terminalId: id,
      seq,
    };
    const root = addTab(workspace.root, target.id, tab);
    this.update((current) => ({
      ...current,
      root,
      activePaneId: target.id,
      terminalSeq: seq + 1,
    }));
    return id;
  }

  /** Focuses an existing terminal tab or opens a new workspace terminal. */
  focusOrOpenTerminal(): string | null {
    const root = this.root;
    if (root !== null) {
      const existing = collectTabs(root).find((tab) => tab.kind === "terminal");
      if (existing !== undefined && this.focusTab(existing.key)) return existing.key;
    }
    return this.openNewTerminal();
  }

  /** Ensures a terminal tab exists for a server-side `terminal_id`. */
  ensureTerminal(terminalId: string): string | null {
    const workspace = this.workspace;
    if (workspace === null) return null;
    if (findTab(workspace.root, terminalTabKey(terminalId)) !== null) return terminalId;
    if (
      collectTabs(workspace.root).filter((tab) => tab.kind === "terminal").length >= MAX_TERMINALS
    ) {
      return null;
    }
    const match = /^terminal-(\d+)$/.exec(terminalId);
    const parsed = match === null ? NaN : Number(match[1]);
    const seq = Number.isSafeInteger(parsed) && parsed > 0 ? parsed : workspace.terminalSeq;
    const target = findLeaf(workspace.root, workspace.activePaneId) ?? firstLeaf(workspace.root);
    const tab: WorkbenchTab = {
      kind: "terminal",
      key: terminalTabKey(terminalId),
      terminalId,
      seq,
    };
    const root = addTab(workspace.root, target.id, tab);
    this.update((current) => ({
      ...current,
      root,
      activePaneId: target.id,
      terminalSeq: Math.max(current.terminalSeq, seq + 1),
    }));
    return terminalId;
  }

  setSplitRatio(splitId: string, ratio: number): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    const next = mapSplitRatio(workspace.root, splitId, clampRatio(ratio));
    if (next === workspace.root) return;
    this.update((current) => ({ ...current, root: next }));
  }

  /**
   * Prunes layouts for one node only, after its bindings are fully loaded.
   * Other nodes (possibly offline) keep their layouts untouched.
   */
  pruneNodeWorkspaces(nodeId: string, knownLocalPaths: Iterable<string>): void {
    const known = new Set(
      [...knownLocalPaths].map((localPath) => workspaceWorkbenchKey(nodeId, localPath)),
    );
    if (this.currentKey !== null && this.currentKey.startsWith(`${nodeId}\u0000`)) {
      known.add(this.currentKey);
    }
    const prefix = `${nodeId}\u0000`;
    const next: Record<string, WorkspaceWorkbench> = {};
    let changed = false;
    for (const [key, workspace] of Object.entries(this.workspaces)) {
      if (!key.startsWith(prefix) || known.has(key)) {
        next[key] = workspace;
      } else {
        changed = true;
      }
    }
    if (!changed) return;
    this.workspaces = next;
    this.pruneDrafts();
    this.persist();
  }

  /** Forgets buffers whose workspace layout was pruned. */
  private pruneDrafts(): void {
    for (const key of Object.keys(this.drafts)) {
      if (this.workspaces[key] === undefined) delete this.drafts[key];
    }
  }

  private openTab(tab: WorkbenchTab, options: OpenTabOptions): void {
    const workspace = this.workspace;
    if (workspace === null) return;
    this.tabOpenVersion += 1;

    const existing = findTab(workspace.root, tab.key);
    if (existing !== null) {
      const root = addTab(workspace.root, existing.leaf.id, tab);
      this.update((current) => ({
        ...current,
        root,
        activePaneId: existing.leaf.id,
        maximizedPaneId:
          current.maximizedPaneId === existing.leaf.id ? current.maximizedPaneId : null,
      }));
      return;
    }

    const target =
      findLeaf(workspace.root, options.paneId ?? "") ??
      findLeaf(workspace.root, workspace.activePaneId) ??
      firstLeaf(workspace.root);
    const root = addTab(workspace.root, target.id, tab, {
      keepPreview: (key) => this.isDirtyDraft(key),
    });
    this.update((current) => ({
      ...current,
      root,
      activePaneId: target.id,
      maximizedPaneId: current.maximizedPaneId === target.id ? current.maximizedPaneId : null,
    }));
  }

  private update(change: (workspace: WorkspaceWorkbench) => WorkspaceWorkbench): void {
    const key = this.currentKey;
    if (key === null) return;
    const current = this.workspaces[key];
    if (current === undefined) return;
    const next = { ...change(current), updatedAt: Date.now() };
    this.workspaces = pruneToLimit({ ...this.workspaces, [key]: next }, key);
    this.pruneDrafts();
    this.persist();
  }

  private persist(): void {
    if (this.storage === null) return;
    try {
      this.storage.setItem(STORAGE_KEY, serialize(this.workspaces, this.sidebarPanel));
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
