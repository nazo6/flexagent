/**
 * Workspace overview rows shared by the sidebar switcher and the "Other
 * workspaces" section.
 *
 * A workspace is `(node_id, canonical local_path)`. A logical project can have
 * several workspaces (one per machine, and one per worktree), so the overview
 * groups by project but never merges two nodes into one row.
 */

import type {
  NodeSummary,
  ProjectSummary,
  SessionSummary,
  WorktreeInfo,
} from "#lib/generated/bindings.ts";
import { isWaitingSessionStatus, shortId } from "#lib/session-status.ts";
import { workspaceWorkbenchKey, type WorkbenchContext } from "./types.ts";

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
 * A workspace context label used by sidebar rows and pickers.
 *
 * The machine name is always included so two nodes sharing a path remain
 * distinguishable while sessions are listed across workspaces.
 */
export function formatWorkspaceLabel(
  branch: string | null,
  localPath: string,
  nodeId: string,
  nodes: readonly Pick<NodeSummary, "node_id" | "name">[],
): string {
  const label = branch !== null && branch !== "" ? branch : basename(localPath);
  const nodeName = nodes.find((node) => node.node_id === nodeId)?.name ?? shortId(nodeId);
  return `${label} @ ${nodeName}`;
}

/**
 * Resolves the project for the current route context.
 *
 * A workspace resolves from its binding/session; Project Home resolves from
 * the URL. Machine selection never participates.
 */
export function resolveCurrentProjectId(
  current: WorkbenchContext | null,
  routeProjectId: string | null,
  entries: readonly WorkspaceEntry[],
  sessions: readonly SessionSummary[],
): string | null {
  if (current === null) return routeProjectId;
  const key = workspaceWorkbenchKey(current.nodeId, current.localPath);
  const entry = entries.find((candidate) => candidate.key === key);
  if (entry !== undefined) return entry.projectId;
  return (
    sessions.find(
      (session) => session.node_id === current.nodeId && session.local_path === current.localPath,
    )?.project_id ?? routeProjectId
  );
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

/** Adds an entry's counts to a project total when no aggregate is available. */
function addEntryCounts(
  totals: { runningCount: number; waitingCount: number; errorCount: number },
  entry: WorkspaceEntry,
): void {
  totals.runningCount += entry.runningCount;
  totals.waitingCount += entry.waitingCount;
  totals.errorCount += entry.errorCount;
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
      addEntryCounts(group, entry);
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

/**
 * Project-level row used by the project switcher and the sidebar overview.
 *
 * Machines are counted but never listed as a selectable dimension: the project
 * row is the navigation unit, and the workspace selector is where a machine is
 * chosen for execution.
 */
export interface ProjectRowModel {
  projectId: string;
  projectName: string;
  isLocal: boolean;
  machineCount: number;
  workspaceCount: number;
  sessionCount: number;
  runningCount: number;
  waitingCount: number;
  errorCount: number;
  latestUpdatedAt: number;
  /** Most recently used workspace, offered as a one-click resume action. */
  lastWorkspace: WorkspaceEntry | null;
}

export function buildProjectRows(
  projects: readonly ProjectSummary[],
  entries: readonly WorkspaceEntry[],
  counts: ReadonlyMap<string, ProjectSessionCounts> = new Map(),
): ProjectRowModel[] {
  const byProject = new Map<string, WorkspaceEntry[]>();
  for (const entry of entries) {
    const list = byProject.get(entry.projectId);
    if (list === undefined) byProject.set(entry.projectId, [entry]);
    else list.push(entry);
  }

  const rows = projects.map((project) => {
    const projectEntries = byProject.get(project.project_id) ?? [];
    const projectCounts = counts.get(project.project_id);
    const machines = new Set<string>();
    for (const binding of project.bindings) machines.add(binding.node_id);
    for (const entry of projectEntries) machines.add(entry.nodeId);

    let sessionCount = (project.active_session_count ?? 0) + (project.archived_session_count ?? 0);
    const totals = {
      runningCount: projectCounts?.running ?? 0,
      waitingCount: projectCounts?.waiting ?? 0,
      errorCount: projectCounts?.error ?? 0,
    };
    let latestUpdatedAt = project.updated_at;
    let lastWorkspace: WorkspaceEntry | null = null;
    if (project.active_session_count === undefined) {
      sessionCount = 0;
      for (const entry of projectEntries) sessionCount += entry.sessions.length;
    }
    for (const entry of projectEntries) {
      if (projectCounts === undefined) addEntryCounts(totals, entry);
      if (entry.latestUpdatedAt >= latestUpdatedAt) {
        latestUpdatedAt = entry.latestUpdatedAt;
        lastWorkspace = entry;
      }
    }

    return {
      projectId: project.project_id,
      projectName: project.name,
      isLocal: project.identity.kind === "local",
      machineCount: machines.size,
      workspaceCount: projectEntries.length,
      sessionCount,
      runningCount: totals.runningCount,
      waitingCount: totals.waitingCount,
      errorCount: totals.errorCount,
      latestUpdatedAt,
      lastWorkspace,
    } satisfies ProjectRowModel;
  });

  return rows.toSorted(
    (a, b) =>
      b.latestUpdatedAt - a.latestUpdatedAt ||
      a.projectName.localeCompare(b.projectName) ||
      a.projectId.localeCompare(b.projectId),
  );
}

/** One workspace row in the `/projects` machine tree. */
export interface ProjectWorkspaceRow {
  key: string;
  nodeId: string;
  localPath: string;
  branch: string | null;
  isWorktree: boolean;
  isMain: boolean;
  /** `false` for a worktree that exists on the node but is not a project binding. */
  bound: boolean;
  pathExists: boolean | null;
  lastUsedAt: number;
  headCommit: string | null;
  /** Live worktree info, when the worktree list has been loaded. */
  worktree: WorktreeInfo | null;
}

/** Machine group in the `/projects` card: project → machine → workspace. */
export interface ProjectMachineGroup {
  nodeId: string;
  name: string;
  online: boolean;
  isEphemeral: boolean;
  lastSeenAt: number;
  workspaces: ProjectWorkspaceRow[];
}

/**
 * Merges a project's bindings with the live worktree list by `(node, path)`.
 *
 * A path appears exactly once: a binding wins for `bound` / `path_exists`,
 * while the worktree list fills in `head_commit` and exposes worktrees that
 * were never registered as bindings.
 */
export function buildProjectWorkspaceTree(
  project: ProjectSummary,
  worktrees: readonly WorktreeInfo[],
  nodes: readonly NodeSummary[],
): ProjectMachineGroup[] {
  const nodeById = new Map(nodes.map((node) => [node.node_id, node]));
  const byKey = new Map<string, ProjectWorkspaceRow>();

  const ensure = (nodeId: string, localPath: string): ProjectWorkspaceRow => {
    const key = workspaceWorkbenchKey(nodeId, localPath);
    const existing = byKey.get(key);
    if (existing !== undefined) return existing;
    const row: ProjectWorkspaceRow = {
      key,
      nodeId,
      localPath,
      branch: null,
      isWorktree: false,
      isMain: false,
      bound: false,
      pathExists: null,
      lastUsedAt: 0,
      headCommit: null,
      worktree: null,
    };
    byKey.set(key, row);
    return row;
  };

  for (const binding of project.bindings) {
    const row = ensure(binding.node_id, binding.local_path);
    row.branch = binding.git_branch;
    row.isWorktree = binding.is_worktree;
    row.bound = true;
    row.pathExists = binding.path_exists;
    row.lastUsedAt = Math.max(row.lastUsedAt, binding.last_used_at);
  }

  for (const worktree of worktrees) {
    const row = ensure(worktree.node_id, worktree.path);
    row.branch = worktree.branch ?? row.branch;
    row.isMain = worktree.is_main;
    row.isWorktree = !worktree.is_main;
    row.headCommit = worktree.head_commit;
    row.pathExists = true;
    row.worktree = worktree;
  }

  const groups = new Map<string, ProjectMachineGroup>();
  for (const row of byKey.values()) {
    const node = nodeById.get(row.nodeId);
    let group = groups.get(row.nodeId);
    if (group === undefined) {
      group = {
        nodeId: row.nodeId,
        name: node?.name ?? row.nodeId,
        online: node?.is_online ?? false,
        isEphemeral: node?.is_ephemeral ?? false,
        lastSeenAt: node?.last_seen_at ?? 0,
        workspaces: [],
      };
      groups.set(row.nodeId, group);
    }
    group.workspaces.push(row);
  }

  for (const group of groups.values()) {
    group.workspaces.sort(
      (a, b) =>
        Number(b.isMain) - Number(a.isMain) ||
        b.lastUsedAt - a.lastUsedAt ||
        (a.branch ?? "").localeCompare(b.branch ?? "") ||
        a.localPath.localeCompare(b.localPath),
    );
  }

  return [...groups.values()].toSorted(
    (a, b) =>
      Number(b.online) - Number(a.online) ||
      a.name.localeCompare(b.name) ||
      a.nodeId.localeCompare(b.nodeId),
  );
}
