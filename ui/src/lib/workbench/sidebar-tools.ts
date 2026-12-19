/**
 * Workspace-local left sidebar panels.
 *
 * The global sidebar owns the session lists; Files, Changes and Code Search
 * are tools of the active workspace and swap the sidebar body while selected.
 */

import { m } from "#lib/paraglide/messages.js";
import FileCodeIcon from "@lucide/svelte/icons/file-code";
import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
import SearchIcon from "@lucide/svelte/icons/search";
import type { WorkbenchSidebarPanelId } from "./types.ts";

export type WorkspaceToolPanelId = Exclude<WorkbenchSidebarPanelId, "workspaces">;

export interface WorkspaceToolDefinition {
  id: WorkspaceToolPanelId;
  label: () => string;
  icon: typeof FolderTreeIcon;
}

export const WORKSPACE_TOOLS: readonly WorkspaceToolDefinition[] = [
  { id: "files", label: () => m.workbench_panel_files(), icon: FolderTreeIcon },
  { id: "changes", label: () => m.workbench_panel_changes(), icon: FileCodeIcon },
  { id: "code-search", label: () => m.workbench_panel_search(), icon: SearchIcon },
];
