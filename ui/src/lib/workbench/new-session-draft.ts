/**
 * New session draft view navigation and URL query helpers.
 *
 * Starting a session is workspace view state (`?new=1`), not a persisted
 * workbench tab: opening the draft leaves the saved pane tree untouched and
 * closing it restores the previous layout. Launches that cannot resolve to a
 * workspace fall back to the `/new` host route.
 */
/* eslint-disable svelte/no-navigation-without-resolve -- Route helpers build encoded project/path segments that typed resolve() cannot express. */
import { goto } from "$app/navigation";
import { page } from "$app/state";
import type { NodeSummary, ProjectSummary, SessionSummary } from "#lib/generated/bindings.ts";
import { buildPathCandidates, pickDefaultCandidate, pickDefaultNode } from "#lib/new-session.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import { workspaceRoute } from "./route.ts";
import { buildWorkspaceEntries } from "./workspaces.ts";

export interface NewSessionLaunchParams {
  project?: string;
  node?: string;
  path?: string;
  agent?: string;
  forkSession?: string;
  forkUpTo?: number | null;
}

export interface NewSessionWorkspaceTarget {
  projectId: string;
  nodeId: string;
  localPath: string;
}

export interface OpenNewSessionOptions {
  /** Replace the current history entry instead of pushing a new one. */
  replace?: boolean;
  /** Where `/new` returns when it was opened without a pushed history entry. */
  returnTo?: string;
}

export const NEW_SESSION_QUERY = "new";
const LAUNCH_QUERY_KEYS = ["agent", "fork_session", "fork_upto"] as const;
const DRAFT_HISTORY_MARKER = "fxgNewSessionDraft";

/** Best-effort return path for `/new` when opened without a history entry. */
let globalReturnPath: string | null = null;

function parseForkUpTo(raw: string | null): number | null {
  if (raw === null) return null;
  const value = Number(raw);
  return Number.isSafeInteger(value) && value >= 0 ? value : null;
}

/**
 * Reads launch options from a URL. Workspace hosts pass the route's workspace
 * as defaults so the draft always starts with that context.
 */
export function parseNewSessionLaunchParams(
  search: Pick<URLSearchParams, "get">,
  defaults: { project?: string; node?: string; path?: string } = {},
): NewSessionLaunchParams {
  return {
    project:
      defaults.project !== undefined && defaults.project !== ""
        ? defaults.project
        : (search.get("project") ?? ""),
    node:
      defaults.node !== undefined && defaults.node !== ""
        ? defaults.node
        : (search.get("node") ?? ""),
    path:
      defaults.path !== undefined && defaults.path !== ""
        ? defaults.path
        : (search.get("path") ?? ""),
    agent: search.get("agent") ?? "",
    forkSession: search.get("fork_session") ?? "",
    forkUpTo: parseForkUpTo(search.get("fork_upto")),
  };
}

function applyLaunchQuery(params: NewSessionLaunchParams, base: URLSearchParams): URLSearchParams {
  const next = new URLSearchParams(base);
  next.delete(NEW_SESSION_QUERY);
  for (const key of LAUNCH_QUERY_KEYS) next.delete(key);
  if (params.agent !== undefined && params.agent !== "") next.set("agent", params.agent);
  if (params.forkSession !== undefined && params.forkSession !== "") {
    next.set("fork_session", params.forkSession);
  }
  if (params.forkUpTo !== undefined && params.forkUpTo !== null) {
    next.set("fork_upto", String(params.forkUpTo));
  }
  return next;
}

/** Removes the draft flag and launch-only query parameters from a workspace URL. */
export function clearNewSessionSearch(base: URLSearchParams): URLSearchParams {
  const next = new URLSearchParams(base);
  next.delete(NEW_SESSION_QUERY);
  for (const key of LAUNCH_QUERY_KEYS) next.delete(key);
  return next;
}

/**
 * Resolves launch parameters to an existing workspace.
 *
 * Explicit `project + node + path` values must name a real workspace (a
 * binding or a known session). Unknown custom paths stay on `/new` so the
 * deep link can still prefill them. Project-only launches follow the same
 * default node / working-directory rules as the new-session form.
 */
export function resolveNewSessionWorkspace(
  params: NewSessionLaunchParams,
  projects: readonly ProjectSummary[],
  nodes: readonly NodeSummary[],
  sessions: readonly SessionSummary[],
): NewSessionWorkspaceTarget | null {
  const entries = buildWorkspaceEntries([...projects], [...sessions]);
  const projectId = params.project ?? "";
  const nodeId = params.node ?? "";
  const path = params.path ?? "";

  if (projectId !== "") {
    if (nodeId !== "" && path !== "") {
      const exists = entries.some(
        (entry) =>
          entry.projectId === projectId && entry.nodeId === nodeId && entry.localPath === path,
      );
      return exists ? { projectId, nodeId, localPath: path } : null;
    }

    const project = projects.find((candidate) => candidate.project_id === projectId);
    if (project === undefined) return null;

    if (nodeId !== "") {
      const candidate = pickDefaultCandidate(buildPathCandidates(project, nodeId, sessions));
      if (candidate !== null) {
        return { projectId, nodeId, localPath: candidate.path };
      }
      const entry = entries.find(
        (candidate) => candidate.projectId === projectId && candidate.nodeId === nodeId,
      );
      return entry === undefined
        ? null
        : { projectId, nodeId: entry.nodeId, localPath: entry.localPath };
    }

    if (path !== "") {
      const entry = entries.find(
        (candidate) => candidate.projectId === projectId && candidate.localPath === path,
      );
      return entry === undefined
        ? null
        : { projectId, nodeId: entry.nodeId, localPath: entry.localPath };
    }

    const defaultNodeId = pickDefaultNode(nodes, project, sessions);
    if (defaultNodeId !== "") {
      const candidate = pickDefaultCandidate(buildPathCandidates(project, defaultNodeId, sessions));
      if (candidate !== null) {
        return { projectId, nodeId: defaultNodeId, localPath: candidate.path };
      }
      const entry = entries.find(
        (candidate) => candidate.projectId === projectId && candidate.nodeId === defaultNodeId,
      );
      if (entry !== undefined) {
        return { projectId, nodeId: entry.nodeId, localPath: entry.localPath };
      }
    }

    const entry = entries.find((candidate) => candidate.projectId === projectId);
    return entry === undefined
      ? null
      : { projectId, nodeId: entry.nodeId, localPath: entry.localPath };
  }

  if (nodeId !== "" && path !== "") {
    const entry = entries.find(
      (candidate) => candidate.nodeId === nodeId && candidate.localPath === path,
    );
    return entry === undefined
      ? null
      : { projectId: entry.projectId, nodeId: entry.nodeId, localPath: entry.localPath };
  }

  return null;
}

function currentPageState(): Record<string, unknown> {
  const state = page.state as unknown;
  return typeof state === "object" && state !== null
    ? { ...(state as Record<string, unknown>) }
    : {};
}

function markedPageState(): typeof page.state {
  return {
    ...currentPageState(),
    [DRAFT_HISTORY_MARKER]: true,
  } as typeof page.state;
}

/** Whether the draft entry was pushed from inside the app and can be closed with Back. */
export function hasNewSessionHistoryMarker(): boolean {
  return currentPageState()[DRAFT_HISTORY_MARKER] === true;
}

/**
 * Opens the new session draft for a workspace when one can be resolved, or the
 * global `/new` host otherwise.
 */
export function openNewSession(
  params: NewSessionLaunchParams = {},
  options: OpenNewSessionOptions = {},
): void {
  const target = resolveNewSessionWorkspace(params, sync.projects, sync.nodes, sync.sessions);
  if (target !== null) {
    const targetPath = workspaceRoute(target.projectId, target.nodeId, target.localPath);
    const sameRoute = page.url.pathname === targetPath;
    const search = applyLaunchQuery(
      params,
      sameRoute ? new URLSearchParams(page.url.search) : new URLSearchParams(),
    );
    search.set(NEW_SESSION_QUERY, "1");
    const href = `${targetPath}?${search.toString()}`;
    const replace =
      options.replace ?? (sameRoute && page.url.searchParams.get(NEW_SESSION_QUERY) === "1");
    if (sameRoute) {
      if (`${page.url.pathname}${page.url.search}` === href) return;
      void goto(href, {
        state: replace ? page.state : markedPageState(),
        shallow: true,
        replace,
        reset: false,
      });
    } else {
      void goto(href, {
        state: replace ? page.state : markedPageState(),
        replace,
      });
    }
    return;
  }

  const search = applyLaunchQuery(params, new URLSearchParams());
  if (params.project !== undefined && params.project !== "") search.set("project", params.project);
  if (params.node !== undefined && params.node !== "") search.set("node", params.node);
  if (params.path !== undefined && params.path !== "") search.set("path", params.path);
  const query = search.toString();
  const href = `/new${query === "" ? "" : `?${query}`}`;
  const currentPath = `${page.url.pathname}${page.url.search}`;
  if (page.url.pathname !== "/new") {
    globalReturnPath = options.returnTo ?? currentPath;
  } else if (options.returnTo !== undefined) {
    globalReturnPath = options.returnTo;
  }
  if (currentPath === href) return;
  const replace = options.replace ?? page.url.pathname === "/new";
  void goto(href, {
    state: replace ? page.state : markedPageState(),
    replace,
  });
}

/** Closes the workspace-owned draft view and restores the previous layout. */
export function closeNewSessionDraft(): void {
  if (hasNewSessionHistoryMarker() && typeof history !== "undefined") {
    history.back();
    return;
  }
  const search = clearNewSessionSearch(new URLSearchParams(page.url.search));
  const query = search.toString();
  const href = `${page.url.pathname}${query === "" ? "" : `?${query}`}`;
  void goto(href, {
    state: page.state,
    shallow: true,
    replace: true,
    reset: false,
  });
}

/** Closes the `/new` host route. */
export function closeNewSessionPage(): void {
  const returnPath = globalReturnPath;
  globalReturnPath = null;
  if (hasNewSessionHistoryMarker() && typeof history !== "undefined") {
    history.back();
    return;
  }
  void goto(returnPath ?? "/projects", { replace: true });
}

/** Clears the `/new` return path after a session was created. */
export function clearNewSessionReturnPath(): void {
  globalReturnPath = null;
}
