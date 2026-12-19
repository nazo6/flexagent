/** Localized labels shared by the workbench chrome and the command palette. */

import { m } from "#lib/paraglide/messages.js";
import type { WorkbenchPreset, WorkbenchSidebarPanelId } from "./types.ts";

export function presetLabel(preset: WorkbenchPreset): string {
  switch (preset) {
    case "agent":
      return m.workbench_preset_agent();
    case "review":
      return m.workbench_preset_review();
    case "develop":
      return m.workbench_preset_develop();
    case "terminal":
      return m.workbench_preset_terminal();
  }
}

export function sidebarPanelLabel(panel: WorkbenchSidebarPanelId): string {
  switch (panel) {
    case "workspaces":
      return m.workbench_panel_sessions();
    case "files":
      return m.workbench_panel_files();
    case "changes":
      return m.workbench_panel_changes();
    case "code-search":
      return m.workbench_panel_search();
  }
}

/** Singular / plural session count label shared by sidebar lists. */
export function sessionCountLabel(count: number): string {
  return count === 1
    ? m.project_home_session_count({ count })
    : m.project_home_sessions_count({ count });
}
