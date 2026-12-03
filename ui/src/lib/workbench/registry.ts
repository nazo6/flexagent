/**
 * Registries that keep the workbench shell from knowing every view.
 *
 * A pane view says how its tabs are identified and whether it can be a
 * temporary preview. Sidebar panels say which side they belong to and when
 * they become available. Rendering is wired separately so this module stays
 * safe to import from stores and tests.
 */

import type { WorkbenchTabKind } from "./types.ts";

export type PaneDedupe = "session" | "path" | "terminal" | "none";

export interface PaneViewDefinition {
  kind: WorkbenchTabKind;
  /** Resource used to deduplicate tabs across the whole workbench. */
  dedupe: PaneDedupe;
  /** Whether the view can occupy a pane's temporary preview slot. */
  previewable: boolean;
  /** The empty-state view is a singleton and cannot be pinned. */
  singleton: boolean;
}

export const PANE_VIEWS: readonly PaneViewDefinition[] = [
  { kind: "chat", dedupe: "session", previewable: false, singleton: false },
  { kind: "file", dedupe: "path", previewable: true, singleton: false },
  { kind: "diff", dedupe: "path", previewable: true, singleton: false },
  { kind: "terminal", dedupe: "terminal", previewable: false, singleton: false },
  { kind: "welcome", dedupe: "none", previewable: false, singleton: true },
];

export function paneView(kind: WorkbenchTabKind): PaneViewDefinition {
  const definition = PANE_VIEWS.find((candidate) => candidate.kind === kind);
  if (definition === undefined) {
    throw new Error(`unknown pane view: ${kind}`);
  }
  return definition;
}

export type SidebarPanelId =
  | "workspaces"
  | "files"
  | "changes"
  | "code-search"
  | "review-queue"
  | "session-details";

export interface SidebarPanelDefinition {
  id: SidebarPanelId;
  side: "left" | "right";
  /** First phase that provides the panel; `3` panels are deferred. */
  phase: 1 | 3;
}

export const SIDEBAR_PANELS: readonly SidebarPanelDefinition[] = [
  { id: "workspaces", side: "left", phase: 1 },
  { id: "files", side: "left", phase: 1 },
  { id: "changes", side: "left", phase: 1 },
  { id: "code-search", side: "left", phase: 1 },
  { id: "review-queue", side: "right", phase: 3 },
  { id: "session-details", side: "right", phase: 3 },
];

export function sidebarPanels(side: SidebarPanelDefinition["side"]): SidebarPanelDefinition[] {
  return SIDEBAR_PANELS.filter((panel) => panel.side === side);
}

export function sidebarPanel(id: SidebarPanelId): SidebarPanelDefinition {
  const panel = SIDEBAR_PANELS.find((candidate) => candidate.id === id);
  if (panel === undefined) {
    throw new Error(`unknown sidebar panel: ${id}`);
  }
  return panel;
}
