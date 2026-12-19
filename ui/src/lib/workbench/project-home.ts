/**
 * Project Home read model.
 *
 * Project Home groups workspaces by Workstream (project + branch, falling back
 * to the path) and lays them out as a Workstream × node matrix. Counts and the
 * latest session come from the hub overview API once it is loaded; the local
 * workspace list remains the fallback while the request is in flight or when
 * the hub is unreachable.
 */

import type {
  NodeSummary,
  ProjectOverview,
  ProjectSummary,
  SessionSummary,
} from "#lib/generated/bindings.ts";
import { buildWorkspaceEntries } from "./workspaces.ts";
import { workspaceWorkbenchKey } from "./types.ts";

export interface ProjectHomeNode {
  nodeId: string;
  name: string;
  online: boolean;
  lastSeenAt: number;
  isEphemeral: boolean;
}

export interface ProjectHomeWorkspace {
  key: string;
  nodeId: string;
  localPath: string;
  branch: string | null;
  isWorktree: boolean;
  pathExists: boolean | null;
  runningCount: number;
  waitingCount: number;
  errorCount: number;
  sessionCount: number;
  latestUpdatedAt: number;
  latestSession: SessionSummary | null;
  node: ProjectHomeNode;
}

export interface ProjectHomeWorkstream {
  key: string;
  label: string;
  branch: string | null;
  entries: ProjectHomeWorkspace[];
}

export interface ProjectHomeTotals {
  running: number;
  waiting: number;
  error: number;
  sessions: number;
  lastActivityAt: number;
}

export interface ProjectHomeData {
  workstreams: ProjectHomeWorkstream[];
  nodes: ProjectHomeNode[];
  /** Cell key -> workspaces on that node for the workstream. */
  cells: Map<string, ProjectHomeWorkspace[]>;
  sessions: SessionSummary[];
  attention: SessionSummary[];
  totals: ProjectHomeTotals;
}

/** A stable cell key. NUL cannot occur in a branch name or path segment. */
export function projectHomeCellKey(workstreamKey: string, nodeId: string): string {
  return `${workstreamKey}\u0000${nodeId}`;
}

function pathBasename(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}

function workstreamKey(workspace: ProjectHomeWorkspace): string {
  return workspace.branch === null || workspace.branch === ""
    ? `path\u0000${workspace.localPath}`
    : `branch\u0000${workspace.branch}`;
}

function compareSessionRows(a: SessionSummary, b: SessionSummary): number {
  const aPinned = a.pinned_at !== null ? 1 : 0;
  const bPinned = b.pinned_at !== null ? 1 : 0;
  return bPinned - aPinned || b.updated_at - a.updated_at;
}

function needsAttention(session: SessionSummary): boolean {
  if (session.status === "waiting_permission" || session.status === "waiting_input") return true;
  return session.status === "error" && session.archived_at === null;
}

function nodeFromSummary(node: NodeSummary): ProjectHomeNode {
  return {
    nodeId: node.node_id,
    name: node.name,
    online: node.is_online,
    lastSeenAt: node.last_seen_at,
    isEphemeral: node.is_ephemeral,
  };
}

function fallbackNode(nodeId: string, nodes: NodeSummary[]): ProjectHomeNode {
  const node = nodes.find((candidate) => candidate.node_id === nodeId);
  return node === undefined
    ? { nodeId, name: nodeId, online: false, lastSeenAt: 0, isEphemeral: false }
    : nodeFromSummary(node);
}

function latestActiveSession(sessions: SessionSummary[]): SessionSummary | null {
  return sessions.find((session) => session.archived_at === null) ?? sessions[0] ?? null;
}

/**
 * Builds the Project Home data from local workspace entries. Used while the
 * overview API is loading and as an offline fallback.
 */
export function buildProjectHome(
  project: ProjectSummary,
  sessions: SessionSummary[],
  nodes: NodeSummary[],
): ProjectHomeData {
  const projectSessions = sessions.filter((session) => session.project_id === project.project_id);
  const workspaces = buildWorkspaceEntries([project], projectSessions).map((entry) => {
    const latest = latestActiveSession(entry.sessions);
    return {
      key: entry.key,
      nodeId: entry.nodeId,
      localPath: entry.localPath,
      branch: entry.branch,
      isWorktree: entry.isWorktree,
      pathExists: entry.pathExists,
      runningCount: entry.runningCount,
      waitingCount: entry.waitingCount,
      errorCount: entry.errorCount,
      sessionCount: entry.sessions.length,
      latestUpdatedAt: Math.max(entry.latestUpdatedAt, latest?.updated_at ?? 0),
      latestSession: latest,
      node: fallbackNode(entry.nodeId, nodes),
    } satisfies ProjectHomeWorkspace;
  });

  return buildData(workspaces, projectSessions, projectSessions.filter(needsAttention));
}

/** Builds the Project Home data from the hub overview API response. */
export function buildProjectHomeFromOverview(
  overview: ProjectOverview,
  sessions: SessionSummary[],
  nodes: NodeSummary[] = [],
): ProjectHomeData {
  const projectSessions = sessions.filter(
    (session) => session.project_id === overview.project.project_id,
  );
  const workspaces = overview.workspaces.map((workspace) => {
    const latest = workspace.latest_session;
    return {
      key: workspaceWorkbenchKey(workspace.node_id, workspace.local_path),
      nodeId: workspace.node_id,
      localPath: workspace.local_path,
      branch: workspace.git_branch ?? latest?.git_branch ?? null,
      isWorktree: workspace.is_worktree,
      pathExists: workspace.path_exists,
      runningCount: workspace.session_counts.running,
      waitingCount:
        workspace.session_counts.waiting_permission + workspace.session_counts.waiting_input,
      errorCount: workspace.session_counts.error,
      sessionCount: workspace.session_counts.total,
      latestUpdatedAt: Math.max(workspace.last_used_at, latest?.updated_at ?? 0),
      latestSession: latest,
      node:
        workspace.node === null
          ? fallbackNode(workspace.node_id, nodes)
          : nodeFromSummary(workspace.node),
    } satisfies ProjectHomeWorkspace;
  });

  return buildData(workspaces, projectSessions, overview.attention_sessions ?? []);
}

function buildData(
  workspaces: ProjectHomeWorkspace[],
  projectSessions: SessionSummary[],
  attention: SessionSummary[],
): ProjectHomeData {
  const workstreams = new Map<string, ProjectHomeWorkstream>();
  for (const workspace of workspaces) {
    const key = workstreamKey(workspace);
    const existing = workstreams.get(key);
    if (existing !== undefined) {
      existing.entries.push(workspace);
    } else {
      workstreams.set(key, {
        key,
        label: workspace.branch ?? pathBasename(workspace.localPath),
        branch: workspace.branch,
        entries: [workspace],
      });
    }
  }

  const nodeMap = new Map<string, ProjectHomeNode>();
  for (const workspace of workspaces) {
    nodeMap.set(workspace.nodeId, workspace.node);
  }
  const nodes = [...nodeMap.values()].toSorted(
    (a, b) =>
      Number(b.online) - Number(a.online) ||
      a.name.localeCompare(b.name) ||
      a.nodeId.localeCompare(b.nodeId),
  );

  const latestByWorkstream = new Map<string, number>();
  for (const workstream of workstreams.values()) {
    latestByWorkstream.set(
      workstream.key,
      workstream.entries.reduce((latest, entry) => Math.max(latest, entry.latestUpdatedAt), 0),
    );
  }
  const sortedWorkstreams = [...workstreams.values()]
    .map((workstream) => ({
      ...workstream,
      entries: workstream.entries.toSorted(
        (a, b) =>
          b.latestUpdatedAt - a.latestUpdatedAt ||
          a.nodeId.localeCompare(b.nodeId) ||
          a.localPath.localeCompare(b.localPath),
      ),
    }))
    .toSorted(
      (a, b) =>
        (latestByWorkstream.get(b.key) ?? 0) - (latestByWorkstream.get(a.key) ?? 0) ||
        a.label.localeCompare(b.label),
    );

  const cells = new Map<string, ProjectHomeWorkspace[]>();
  for (const workstream of sortedWorkstreams) {
    for (const workspace of workstream.entries) {
      const key = projectHomeCellKey(workstream.key, workspace.nodeId);
      const list = cells.get(key) ?? [];
      list.push(workspace);
      cells.set(key, list);
    }
  }

  const sortedSessions = projectSessions.toSorted(compareSessionRows);

  return {
    workstreams: sortedWorkstreams,
    nodes,
    cells,
    sessions: sortedSessions,
    attention: attention.toSorted(compareSessionRows),
    totals: workspaces.reduce(
      (totals, workspace) => ({
        running: totals.running + workspace.runningCount,
        waiting: totals.waiting + workspace.waitingCount,
        error: totals.error + workspace.errorCount,
        sessions: totals.sessions + workspace.sessionCount,
        lastActivityAt: Math.max(totals.lastActivityAt, workspace.latestUpdatedAt),
      }),
      { running: 0, waiting: 0, error: 0, sessions: 0, lastActivityAt: 0 },
    ),
  };
}
