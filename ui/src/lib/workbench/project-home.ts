/**
 * Project Home read model.
 *
 * Project Home groups workspaces by Workstream (project + branch, falling back
 * to the path) and lays them out as a Workstream × node matrix. The grouping is
 * purely presentational: sessions and status counts stay attached to their
 * `(node_id, local_path)` workspace.
 */

import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import { buildWorkspaceEntries, workspaceLabel, type WorkspaceEntry } from "./workspaces.ts";

export interface ProjectHomeNode {
  nodeId: string;
  name: string;
  online: boolean;
  lastSeenAt: number;
  isEphemeral: boolean;
}

export interface ProjectHomeWorkstream {
  key: string;
  label: string;
  branch: string | null;
  entries: WorkspaceEntry[];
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
  cells: Map<string, WorkspaceEntry[]>;
  sessions: SessionSummary[];
  attention: SessionSummary[];
  totals: ProjectHomeTotals;
}

/** A stable cell key. NUL cannot occur in a branch name or path segment. */
export function projectHomeCellKey(workstreamKey: string, nodeId: string): string {
  return `${workstreamKey}\u0000${nodeId}`;
}

function workstreamKey(entry: WorkspaceEntry): string {
  return entry.branch === null || entry.branch === ""
    ? `path\u0000${entry.localPath}`
    : `branch\u0000${entry.branch}`;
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

/**
 * Builds the Project Home data from the project bindings, loaded sessions and
 * the node inventory.
 */
export function buildProjectHome(
  project: ProjectSummary,
  sessions: SessionSummary[],
  nodes: NodeSummary[],
): ProjectHomeData {
  const projectSessions = sessions.filter((session) => session.project_id === project.project_id);
  const entries = buildWorkspaceEntries([project], projectSessions);

  const workstreams = new Map<string, ProjectHomeWorkstream>();
  for (const entry of entries) {
    const key = workstreamKey(entry);
    const existing = workstreams.get(key);
    if (existing !== undefined) {
      existing.entries.push(entry);
    } else {
      workstreams.set(key, {
        key,
        label: workspaceLabel(entry),
        branch: entry.branch,
        entries: [entry],
      });
    }
  }

  const nodeMap = new Map<string, ProjectHomeNode>();
  for (const entry of entries) {
    if (nodeMap.has(entry.nodeId)) continue;
    const node = nodes.find((candidate) => candidate.node_id === entry.nodeId) ?? null;
    nodeMap.set(entry.nodeId, {
      nodeId: entry.nodeId,
      name: node?.name ?? entry.nodeId,
      online: node?.is_online ?? false,
      lastSeenAt: node?.last_seen_at ?? 0,
      isEphemeral: node?.is_ephemeral ?? false,
    });
  }
  const nodeList = [...nodeMap.values()].toSorted(
    (a, b) =>
      Number(b.online) - Number(a.online) ||
      a.name.localeCompare(b.name) ||
      a.nodeId.localeCompare(b.nodeId),
  );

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
        Math.max(...b.entries.map((entry) => entry.latestUpdatedAt)) -
          Math.max(...a.entries.map((entry) => entry.latestUpdatedAt)) ||
        a.label.localeCompare(b.label),
    );

  const cells = new Map<string, WorkspaceEntry[]>();
  for (const workstream of sortedWorkstreams) {
    for (const entry of workstream.entries) {
      const key = projectHomeCellKey(workstream.key, entry.nodeId);
      const list = cells.get(key) ?? [];
      list.push(entry);
      cells.set(key, list);
    }
  }

  const sortedSessions = projectSessions.toSorted(compareSessionRows);

  return {
    workstreams: sortedWorkstreams,
    nodes: nodeList,
    cells,
    sessions: sortedSessions,
    attention: sortedSessions.filter(needsAttention),
    totals: entries.reduce(
      (totals, entry) => ({
        running: totals.running + entry.runningCount,
        waiting: totals.waiting + entry.waitingCount,
        error: totals.error + entry.errorCount,
        sessions: totals.sessions + entry.sessions.length,
        lastActivityAt: Math.max(totals.lastActivityAt, entry.latestUpdatedAt),
      }),
      { running: 0, waiting: 0, error: 0, sessions: 0, lastActivityAt: 0 },
    ),
  };
}
