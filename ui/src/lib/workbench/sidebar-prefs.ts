/**
 * Device-local sidebar preferences.
 *
 * Scope, selected archive tab and fork nesting are local to the device (they
 * are never synced through the hub), so they live in `localStorage` behind
 * small guarded helpers shared by the sidebar components.
 */

import type { SidebarArchiveState } from "#lib/workbench/session-sections.ts";

export const SIDEBAR_SCOPE_KEY = "fxg:sidebar_scope";
export const SIDEBAR_PROJECT_KEY = "fxg:sidebar_project";
export const SIDEBAR_ARCHIVE_KEY = "fxg:sidebar_tab";
export const SIDEBAR_NEST_FORKS_KEY = "fxg:sidebar_nest_forks";

export type SidebarScope = "project" | "all";

function readStorage(key: string): string | null {
  if (typeof localStorage === "undefined") return null;
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string): void {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(key, value);
  } catch {
    /* Storage may be full or disabled; preferences are best effort. */
  }
}

export function loadSidebarScope(): SidebarScope {
  return readStorage(SIDEBAR_SCOPE_KEY) === "all" ? "all" : "project";
}

export function saveSidebarScope(scope: SidebarScope): void {
  writeStorage(SIDEBAR_SCOPE_KEY, scope);
}

export function loadSidebarProject(): string | null {
  const value = readStorage(SIDEBAR_PROJECT_KEY);
  return value === null || value === "" ? null : value;
}

export function saveSidebarProject(projectId: string): void {
  writeStorage(SIDEBAR_PROJECT_KEY, projectId);
}

export function loadSidebarArchive(): SidebarArchiveState {
  const value = readStorage(SIDEBAR_ARCHIVE_KEY);
  return value === "archived" || value === "all" ? value : "active";
}

export function saveSidebarArchive(value: SidebarArchiveState): void {
  writeStorage(SIDEBAR_ARCHIVE_KEY, value);
}

export function loadNestForks(): boolean {
  return readStorage(SIDEBAR_NEST_FORKS_KEY) === "true";
}

export function saveNestForks(enabled: boolean): void {
  writeStorage(SIDEBAR_NEST_FORKS_KEY, String(enabled));
}
