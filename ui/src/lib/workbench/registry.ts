/**
 * Registries that keep the workbench shell from knowing every view.
 *
 * A pane view says whether its tabs can occupy a pane's temporary preview
 * slot. Sidebar panels say which side they belong to and when they become
 * available. Rendering is wired separately so this module stays safe to import
 * from stores and tests.
 */

import type { WorkbenchSidebarPanelId, WorkbenchTabKind } from "./types.ts";

export interface PaneViewDefinition {
  kind: WorkbenchTabKind;
  /** Whether the view can occupy a pane's temporary preview slot. */
  previewable: boolean;
}

export const PANE_VIEWS: readonly PaneViewDefinition[] = [
  { kind: "chat", previewable: false },
  { kind: "file", previewable: true },
  { kind: "diff", previewable: true },
  { kind: "terminal", previewable: false },
  { kind: "welcome", previewable: false },
];

export function paneView(kind: WorkbenchTabKind): PaneViewDefinition {
  const definition = PANE_VIEWS.find((candidate) => candidate.kind === kind);
  if (definition === undefined) {
    throw new Error(`unknown pane view: ${kind}`);
  }
  return definition;
}

export type SidebarPanelId = WorkbenchSidebarPanelId | "review-queue" | "session-details";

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

export function sidebarPanels(
  side: SidebarPanelDefinition["side"],
  phase: SidebarPanelDefinition["phase"] = 1,
): SidebarPanelDefinition[] {
  return SIDEBAR_PANELS.filter((panel) => panel.side === side && panel.phase === phase);
}
