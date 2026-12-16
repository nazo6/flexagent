/**
 * Workspace workbench layout model.
 *
 * A workspace owns one layout tree. Leaves hold tabs; splits are a binary tree
 * with a percentage ratio. The model is intentionally independent of Svelte so
 * tree operations can be unit tested as pure functions.
 */

import { paneView, sidebarPanels } from "./registry.ts";

/** File preview mode inside a file tab. */
export type FileMode = "view" | "diff";

/** Diff scope remembered by a file tab. */
export type FileDiffScope = "uncommitted" | "branch_base";

/** Scope of a multi-file diff tab. */
export type DiffTabScope = "session" | "worktree" | "branch";

/** A chat session opened as a workbench tab. */
export interface ChatTab {
  kind: "chat";
  key: string;
  sessionId: string;
  /** Temporary tab that the next preview open replaces in the same pane. */
  preview: boolean;
}

/** A file (or a single-file diff) opened as a workbench tab. */
export interface FileTab {
  kind: "file";
  key: string;
  path: string;
  mode: FileMode;
  scope: FileDiffScope;
  /** 1-based line to focus, or `null`. */
  line: number | null;
  /** Temporary tab that the next preview open replaces in the same pane. */
  preview: boolean;
}

/** A Session / Worktree / Branch diff over multiple files. */
export interface DiffTab {
  kind: "diff";
  key: string;
  scope: DiffTabScope;
  /** Chat that supplies the session scope, or `null` for workspace scopes. */
  sessionId: string | null;
  /** File inside the diff, or `null` for the whole workspace. */
  path: string | null;
  preview: boolean;
}

/** A workspace PTY opened as a workbench tab. */
export interface TerminalTab {
  kind: "terminal";
  key: string;
  terminalId: string;
  /** Creation ordinal shown in the tab label. */
  seq: number;
}

/** The empty-state tab of a pane. */
export interface WelcomeTab {
  kind: "welcome";
  key: "welcome";
}

export type WorkbenchTab = ChatTab | FileTab | DiffTab | TerminalTab | WelcomeTab;

export type WorkbenchTabKind = WorkbenchTab["kind"];

/** Built-in perspective; user-defined presets are a later phase. */
export type WorkbenchPreset = "agent" | "review" | "develop" | "terminal";

/** Left sidebar panel selected in a workspace. */
export type WorkbenchSidebarPanelId = "workspaces" | "files" | "changes" | "code-search";

export function isWorkbenchPreset(value: unknown): value is WorkbenchPreset {
  return value === "agent" || value === "review" || value === "develop" || value === "terminal";
}

export function isWorkbenchSidebarPanelId(value: unknown): value is WorkbenchSidebarPanelId {
  return typeof value === "string" && sidebarPanels("left").some((panel) => panel.id === value);
}

/** A leaf pane with its tab strip. */
export interface PaneLeaf {
  type: "leaf";
  id: string;
  tabs: WorkbenchTab[];
  activeKey: string | null;
}

/** A horizontal or vertical split. `ratio` is the first child's percentage. */
export interface PaneSplit {
  type: "split";
  id: string;
  direction: "horizontal" | "vertical";
  ratio: number;
  first: PaneNode;
  second: PaneNode;
}

export type PaneNode = PaneLeaf | PaneSplit;

/** Persisted, workspace-scoped workbench state. */
export interface WorkspaceWorkbench {
  root: PaneNode;
  activePaneId: string;
  /** A pane that temporarily fills the workbench, or `null` for the full tree. */
  maximizedPaneId: string | null;
  /** Next terminal ordinal, kept stable when a tab closes. */
  terminalSeq: number;
  /** Last applied perspective, or `null` after manual restructuring. */
  preset: WorkbenchPreset | null;
  updatedAt: number;
}

/** The workspace a workbench is showing. */
export interface WorkbenchContext {
  nodeId: string;
  localPath: string;
}

/** Stable key for a workspace; the same identity the PTY registry uses. */
export function workspaceWorkbenchKey(nodeId: string, localPath: string): string {
  return `${nodeId}\u0000${localPath}`;
}

export function chatTabKey(sessionId: string): string {
  return `chat:${sessionId}`;
}

export function fileTabKey(path: string): string {
  return `file:${path}`;
}

export function diffTabKey(
  scope: DiffTabScope,
  path: string | null,
  sessionId: string | null = null,
): string {
  return scope === "session"
    ? `diff:session:${sessionId ?? ""}:${path ?? ""}`
    : `diff:${scope}:${path ?? ""}`;
}

export function terminalTabKey(terminalId: string): string {
  return `terminal:${terminalId}`;
}

/** A stable key that identifies a resource across the whole workbench. */
export function tabKey(tab: WorkbenchTab): string {
  return tab.key;
}

/** A tab that can occupy a pane's temporary preview slot. */
export type PreviewableTab = ChatTab | FileTab | DiffTab;

/** Whether a tab can be a temporary preview tab. */
export function isPreviewable(tab: WorkbenchTab): tab is PreviewableTab {
  if (tab.kind === "terminal" || tab.kind === "welcome") return false;
  return paneView(tab.kind).previewable;
}
