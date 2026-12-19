/**
 * Shared ordering and status grouping for sidebar session lists.
 *
 * Both the project-scoped list and the cross-project list use the same
 * pinned-first ordering and split rows into Needs you / Running / Recent.
 */

import type { SessionSummary } from "#lib/generated/bindings.ts";

/** Archive scope selected in a sidebar session list. */
export type SidebarArchiveState = "active" | "archived" | "all";

export interface SessionRow {
  session: SessionSummary;
  depth: number;
}

export interface SessionSections {
  needsYou: SessionRow[];
  running: SessionRow[];
  recent: SessionRow[];
}

/** Pinned sessions first, then newest activity. */
export function compareSessions(
  a: Pick<SessionSummary, "pinned_at" | "updated_at">,
  b: Pick<SessionSummary, "pinned_at" | "updated_at">,
): number {
  const aPinned = a.pinned_at !== null ? 1 : 0;
  const bPinned = b.pinned_at !== null ? 1 : 0;
  if (aPinned !== bPinned) return bPinned - aPinned;
  return b.updated_at - a.updated_at;
}

/**
 * Builds display rows, optionally nesting forks under their loaded parent.
 *
 * A fork whose parent is not in the list stays at the root, and cycles or
 * unusually deep chains stop at depth 8 so corrupt data cannot loop forever.
 */
export function buildSessionRows(
  sessions: readonly SessionSummary[],
  nestForks: boolean,
): SessionRow[] {
  const ordered = [...sessions].toSorted(compareSessions);
  if (!nestForks) return ordered.map((session) => ({ session, depth: 0 }));

  const byId = new Map(ordered.map((session) => [session.session_id, session]));
  const children = new Map<string, SessionSummary[]>();
  const roots: SessionSummary[] = [];
  for (const session of ordered) {
    const parentId = session.parent_session_id;
    if (parentId !== null && byId.has(parentId) && parentId !== session.session_id) {
      const list = children.get(parentId) ?? [];
      list.push(session);
      children.set(parentId, list);
    } else {
      roots.push(session);
    }
  }

  const rows: SessionRow[] = [];
  const visited = new Set<string>();
  const walk = (session: SessionSummary, depth: number): void => {
    if (visited.has(session.session_id) || depth > 8) return;
    visited.add(session.session_id);
    rows.push({ session, depth });
    for (const child of children.get(session.session_id) ?? []) walk(child, depth + 1);
  };
  for (const root of roots) walk(root, 0);
  for (const session of ordered) {
    if (!visited.has(session.session_id)) walk(session, 0);
  }
  return rows;
}

/**
 * Splits rows into Needs you / Running / Recent sections without reordering.
 *
 * Attention rows are checked first so an error that is also stale still lands
 * in Needs you; a running session is never in Needs you.
 */
export function groupSessionSections(
  rows: readonly SessionRow[],
  needsAttention: (session: SessionSummary) => boolean,
): SessionSections {
  const sections: SessionSections = { needsYou: [], running: [], recent: [] };
  for (const row of rows) {
    if (needsAttention(row.session)) sections.needsYou.push(row);
    else if (row.session.status === "running") sections.running.push(row);
    else sections.recent.push(row);
  }
  return sections;
}
