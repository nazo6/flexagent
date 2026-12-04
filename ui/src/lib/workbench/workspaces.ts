/**
 * Workspace overview rows shared by the sidebar switcher and the "Other
 * workspaces" section.
 *
 * A workspace is `(node_id, canonical local_path)`. A logical project can have
 * several workspaces (one per machine, and one per worktree), so the overview
 * groups by project but never merges two nodes into one row.
 */

import type { ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import { isWaitingSessionStatus } from "#lib/session-status.ts";
import { workspaceWorkbenchKey } from "./types.ts";

export interface WorkspaceEntry {
  key: string;
  nodeId: string;
  localPath: string;
  projectId: string;
  projectName: string;
  /** A local-only project cannot be merged across machines. */
  projectIsLocal: boolean;
  branch: string | null;
  isWorktree: boolean;
  /** `false` when the path is only kept alive by a session (binding removed). */
  bound: boolean;
  /** `null` when only sessions describe this workspace. */
  pathExists: boolean | null;
  sessions: SessionSummary[];
  runningCount: number;
  waitingCount: number;
  errorCount: number;
  latestUpdatedAt: number;
}

export interface ProjectSessionCounts {
  running: number;
  waiting: number;
  error: number;
}

export interface WorkspaceProjectGroup {
  projectId: string;
  projectName: string;
  /** A local-only project is shown with a badge instead of being merged. */
  isLocal: boolean;
  entries: WorkspaceEntry[];
  /** Project-wide counters (from `ProjectSummary`, falling back to loaded rows). */
  runningCount: number;
  waitingCount: number;
  errorCount: number;
}

/** Project-wide counters reported by the hub's ProjectSummary projection. */
export function projectSessionCounts(
  projects: ProjectSummary[],
): Map<string, ProjectSessionCounts> {
  const counts = new Map<string, ProjectSessionCounts>();
  for (const project of projects) {
    // Older servers / fixtures may omit the fields; those projects fall back to
    // counting the loaded workspace rows instead.
    if (project.running_session_count === undefined) continue;
    counts.set(project.project_id, {
      running: project.running_session_count,
      waiting: project.waiting_session_count ?? 0,
      error: project.error_session_count ?? 0,
    });
  }
  return counts;
}

interface WorkspaceSeed {
  nodeId: string;
  localPath: string;
  projectId: string;
  projectName: string;
  projectIsLocal: boolean;
  branch: string | null;
  isWorktree: boolean;
  bound: boolean;
  pathExists: boolean | null;
  /** Used to order empty workspaces by their most recent activity. */
  lastUsedAt: number;
}

function basename(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : path;
}

/** Label for a workspace row: the branch when known, otherwise the folder. */
export function workspaceLabel(entry: WorkspaceEntry): string {
  return entry.branch ?? basename(entry.localPath);
}

/**
 * Builds one row per `(node, path)` from project bindings and loaded sessions.
 *
 * Sessions are the fallback for a workspace whose binding was removed (the
 * session keeps the path addressable). Bindings without sessions stay in the
 * list so an empty worktree can be opened directly.
 */
export function buildWorkspaceEntries(
  projects: ProjectSummary[],
  sessions: SessionSummary[],
): WorkspaceEntry[] {
  const byKey = new Map<string, WorkspaceEntry & { seedOrder: number }>();
  let seedOrder = 0;

  const ensure = (seed: WorkspaceSeed): WorkspaceEntry & { seedOrder: number } => {
    const key = workspaceWorkbenchKey(seed.nodeId, seed.localPath);
    const existing = byKey.get(key);
    if (existing !== undefined) {
      // A binding is more authoritative than a session snapshot.
      if (seed.bound) {
        existing.branch = seed.branch ?? existing.branch;
        existing.isWorktree = seed.isWorktree;
        existing.bound = true;
        existing.pathExists = seed.pathExists;
        existing.projectIsLocal = seed.projectIsLocal;
      } else if (existing.branch === null && seed.branch !== null) {
        // A session snapshot can fill a branch the binding has not reported.
        existing.branch = seed.branch;
      }
      existing.latestUpdatedAt = Math.max(existing.latestUpdatedAt, seed.lastUsedAt);
      return existing;
    }
    const entry = {
      key,
      nodeId: seed.nodeId,
      localPath: seed.localPath,
      projectId: seed.projectId,
      projectName: seed.projectName,
      projectIsLocal: seed.projectIsLocal,
      branch: seed.branch,
      isWorktree: seed.isWorktree,
      bound: seed.bound,
      pathExists: seed.pathExists,
      sessions: [],
      runningCount: 0,
      waitingCount: 0,
      errorCount: 0,
      latestUpdatedAt: seed.lastUsedAt,
      seedOrder: seedOrder++,
    };
    byKey.set(key, entry);
    return entry;
  };

  for (const project of projects) {
    for (const binding of project.bindings) {
      ensure({
        nodeId: binding.node_id,
        localPath: binding.local_path,
        projectId: project.project_id,
        projectName: project.name,
        projectIsLocal: project.identity.kind === "local",
        branch: binding.git_branch,
        isWorktree: binding.is_worktree,
        bound: true,
        pathExists: binding.path_exists,
        lastUsedAt: binding.last_used_at,
      });
    }
  }

  const projectInfo = new Map(
    projects.map((project) => [
      project.project_id,
      { name: project.name, isLocal: project.identity.kind === "local" },
    ]),
  );
  for (const session of sessions) {
    const info = projectInfo.get(session.project_id);
    const entry = ensure({
      nodeId: session.node_id,
      localPath: session.local_path,
      projectId: session.project_id,
      projectName: info?.name ?? session.project_id,
      projectIsLocal: info?.isLocal ?? false,
      branch: session.git_branch,
      isWorktree: session.is_worktree,
      bound: false,
      pathExists: null,
      lastUsedAt: session.updated_at,
    });
    entry.sessions.push(session);
    if (session.status === "running") entry.runningCount += 1;
    if (isWaitingSessionStatus(session.status)) entry.waitingCount += 1;
    if (session.status === "error" && session.archived_at === null) entry.errorCount += 1;
    entry.latestUpdatedAt = Math.max(entry.latestUpdatedAt, session.updated_at);
  }

  return [...byKey.values()]
    .map((entry) => ({
      ...entry,
      sessions: entry.sessions.toSorted(
        (a, b) =>
          (b.pinned_at !== null ? 1 : 0) - (a.pinned_at !== null ? 1 : 0) ||
          b.updated_at - a.updated_at,
      ),
    }))
    .toSorted(
      (a, b) =>
        b.latestUpdatedAt - a.latestUpdatedAt ||
        a.projectName.localeCompare(b.projectName) ||
        workspaceLabel(a).localeCompare(workspaceLabel(b)) ||
        a.seedOrder - b.seedOrder,
    );
}

/** Groups entries by logical project, preserving the overview order. */
export function groupWorkspaceEntries(
  entries: WorkspaceEntry[],
  counts: ReadonlyMap<string, ProjectSessionCounts> = new Map(),
): WorkspaceProjectGroup[] {
  const groups = new Map<string, WorkspaceProjectGroup>();
  for (const entry of entries) {
    const projectCounts = counts.get(entry.projectId);
    let group = groups.get(entry.projectId);
    if (group === undefined) {
      group = {
        projectId: entry.projectId,
        projectName: entry.projectName,
        isLocal: entry.projectIsLocal,
        entries: [],
        runningCount: projectCounts?.running ?? 0,
        waitingCount: projectCounts?.waiting ?? 0,
        errorCount: projectCounts?.error ?? 0,
      };
      groups.set(entry.projectId, group);
    }
    if (projectCounts === undefined) {
      group.runningCount += entry.runningCount;
      group.waitingCount += entry.waitingCount;
      group.errorCount += entry.errorCount;
    }
    group.entries.push(entry);
  }
  for (const group of groups.values()) {
    group.entries.sort(
      (a, b) => b.latestUpdatedAt - a.latestUpdatedAt || a.nodeId.localeCompare(b.nodeId),
    );
  }
  return [...groups.values()];
}
