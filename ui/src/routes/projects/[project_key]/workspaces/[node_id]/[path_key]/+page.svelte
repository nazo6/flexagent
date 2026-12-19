<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { untrack } from "svelte";
  import WorkspaceWorkbench from "#lib/components/workbench/WorkspaceWorkbench.svelte";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import { connection, sync } from "#lib/stores/app.svelte.ts";
  import {
    closeNewSessionDraft,
    NEW_SESSION_QUERY,
    openNewSession,
    parseNewSessionLaunchParams,
  } from "#lib/workbench/new-session-draft.ts";
  import {
    decodeProjectId,
    decodeWorkspacePath,
    projectRoute,
    workspaceRoute,
  } from "#lib/workbench/route.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { findTab } from "#lib/workbench/tree.ts";
  import { chatTabKey } from "#lib/workbench/types.ts";
  import { createFirstRefresh } from "#lib/stores/first-refresh.svelte.ts";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";

  const projectKey = $derived(page.params.project_key ?? "");
  const urlProjectId = $derived(decodeProjectId(projectKey));
  const nodeId = $derived(page.params.node_id ?? "");
  const encodedPath = $derived(page.params.path_key ?? "");
  const localPath = $derived(decodeWorkspacePath(encodedPath));
  const sessionParam = $derived(page.url.searchParams.get("session"));

  /** A session outside the loaded pages still identifies its workspace. */
  let fallbackSession = $state<{ id: string; session: SessionSummary } | null>(null);
  let requestedSessionParam: string | null = null;
  let missingSessionParam = $state<string | null>(null);
  let redirecting = $state(false);

  /** Project binding for this node + path, if the project list has it. */
  const bindingInfo = $derived.by(() => {
    const path = localPath;
    if (path === null || nodeId === "") return null;
    for (const project of sync.projects) {
      const binding = project.bindings.find(
        (candidate) => candidate.node_id === nodeId && candidate.local_path === path,
      );
      if (binding !== undefined) return { project, binding };
    }
    return null;
  });
  const binding = $derived(bindingInfo?.binding ?? null);

  const workspaceSessions = $derived.by(() => {
    const path = localPath;
    if (path === null || nodeId === "") return [];
    const rows = sync.sessions.filter(
      (session) => session.node_id === nodeId && session.local_path === path,
    );
    const fallback =
      fallbackSession !== null &&
      fallbackSession.session.node_id === nodeId &&
      fallbackSession.session.local_path === path
        ? fallbackSession.session
        : null;
    if (fallback !== null && !rows.some((row) => row.session_id === fallback.session_id)) {
      rows.push(fallback);
    }
    return rows.toSorted((a, b) => b.updated_at - a.updated_at);
  });
  const projectId = $derived(
    bindingInfo?.project.project_id ??
      workspaceSessions[0]?.project_id ??
      fallbackSession?.session.project_id ??
      null,
  );
  const projectName = $derived(
    bindingInfo?.project.name ??
      (projectId === null
        ? null
        : (sync.projects.find((project) => project.project_id === projectId)?.name ?? null)),
  );
  const branch = $derived(
    binding?.git_branch ??
      workspaceSessions[0]?.git_branch ??
      fallbackSession?.session.git_branch ??
      null,
  );
  const node = $derived(sync.nodes.find((candidate) => candidate.node_id === nodeId) ?? null);
  const newSessionOpen = $derived(page.url.searchParams.get(NEW_SESSION_QUERY) === "1");
  const newSessionParams = $derived(
    parseNewSessionLaunchParams(page.url.searchParams, {
      project: projectId ?? "",
      node: nodeId,
      path: localPath ?? "",
    }),
  );

  /**
   * Deep links can arrive before the first list refresh finishes. Refresh once
   * after authentication so an existing workspace is not reported as missing
   * on a cold load.
   */
  const firstRefresh = createFirstRefresh();
  const ready = $derived(firstRefresh.ready);
  const loading = $derived(
    localPath !== null &&
      urlProjectId !== null &&
      !ready &&
      sync.projects.length === 0 &&
      sync.sessions.length === 0,
  );
  const notFound = $derived(
    localPath !== null &&
      (urlProjectId === null ||
        (ready &&
          !loading &&
          binding === null &&
          workspaceSessions.length === 0 &&
          fallbackSession === null &&
          (sessionParam === null || missingSessionParam === sessionParam))),
  );

  /** The project segment is a breadcrumb; a re-linked workspace redirects to its current project. */
  $effect(() => {
    if (!ready || projectId === null || urlProjectId === null || localPath === null) return;
    if (projectId === urlProjectId) return;
    void goto(`${workspaceRoute(projectId, nodeId, localPath)}${page.url.search}`, {
      replace: true,
    });
  });

  // Deleted worktrees lose their saved layout only after the node is online and
  // its complete binding list is loaded. Sessions keep their path alive.
  let prunedForNode: string | null = null;
  $effect(() => {
    if (prunedForNode === nodeId || !ready || node === null || !node.is_online) return;
    if (sync.projects.length === 0) return;
    prunedForNode = nodeId;
    const paths = new Set<string>();
    for (const project of sync.projects) {
      for (const candidate of project.bindings) {
        if (candidate.node_id === nodeId) paths.add(candidate.local_path);
      }
    }
    for (const session of sync.sessions) {
      if (session.node_id === nodeId) paths.add(session.local_path);
    }
    if (fallbackSession !== null && fallbackSession.session.node_id === nodeId) {
      paths.add(fallbackSession.session.local_path);
    }
    untrack(() => workbench.pruneNodeWorkspaces(nodeId, paths));
  });

  $effect(() => {
    if (localPath === null || nodeId === "") {
      workbench.setContext(null);
      return;
    }
    // Do not create a persisted layout for a path that is not a workspace.
    // A valid `?session=` may identify a workspace whose binding is gone, so
    // wait for the fallback session before deciding.
    if (binding === null && workspaceSessions.length === 0 && fallbackSession === null) {
      if (ready) untrack(() => workbench.setContext(null));
      return;
    }
    untrack(() => workbench.setContext({ nodeId, localPath }));
  });

  /**
   * Resolve the `?session=` tab, including sessions outside the loaded pages.
   * A session that points at another workspace redirects there instead of
   * mixing two workspaces in one screen.
   */
  $effect(() => {
    const id = sessionParam;
    if (id === null || id === "") return;
    const loaded =
      sync.sessions.find((session) => session.session_id === id) ??
      (fallbackSession?.id === id ? fallbackSession.session : null);
    if (loaded !== null) {
      if (loaded.node_id !== nodeId || loaded.local_path !== localPath) {
        redirectToSessionWorkspace(loaded);
      }
      return;
    }
    if (!connection.authenticated) return;
    if (requestedSessionParam === id) return;
    requestedSessionParam = id;
    let cancelled = false;
    void sync.connection.client
      .sessionDetail(id)
      .then((detail) => {
        if (cancelled) return;
        fallbackSession = { id, session: detail.session };
        sync.rememberSession(detail.session);
        if (detail.session.node_id !== nodeId || detail.session.local_path !== localPath) {
          redirectToSessionWorkspace(detail.session);
        }
      })
      .catch(() => {
        // A binding keeps the workspace visible even when its tab is gone.
        missingSessionParam = id;
      });
    return () => {
      cancelled = true;
    };
  });

  function redirectToSessionWorkspace(session: SessionSummary): void {
    if (redirecting) return;
    redirecting = true;
    const params = new URLSearchParams(page.url.search);
    params.set("session", session.session_id);
    void goto(
      `${workspaceRoute(session.project_id, session.node_id, session.local_path)}?${params.toString()}`,
      { replace: true },
    );
  }

  /** Focuses the deep-linked chat tab once per session parameter. */
  let appliedSessionParam: string | null = null;
  $effect(() => {
    const id = sessionParam;
    if (id === null || id === "") {
      appliedSessionParam = null;
      return;
    }
    if (appliedSessionParam === id) return;
    if (!workspaceSessions.some((session) => session.session_id === id)) return;
    appliedSessionParam = id;
    untrack(() => workbench.openChat(id));
  });

  /**
   * A closed chat tab leaves `?session=` behind, which made the same link a
   * no-op. Drop the parameter once its tab is gone so the link opens it again.
   */
  $effect(() => {
    const id = sessionParam;
    if (id === null || id === "" || appliedSessionParam !== id) return;
    const root = workbench.root;
    if (root === null || findTab(root, chatTabKey(id)) !== null) return;
    const params = new URLSearchParams(page.url.search);
    params.delete("session");
    params.delete("seq");
    untrack(() => replaceWorkspaceUrl(params));
  });

  /** Updates the workspace URL without a navigation (no unsaved-buffer prompt). */
  function replaceWorkspaceUrl(params: URLSearchParams): void {
    if (localPath === null || projectId === null) return;
    const query = params.toString();
    const href = `${workspaceRoute(projectId, nodeId, localPath)}${query === "" ? "" : `?${query}`}`;
    if (`${page.url.pathname}${page.url.search}` === href) return;
    void goto(href, {
      state: page.state,
      shallow: true,
      replace: true,
      reset: false,
    });
  }

  function openSession(sessionId: string): void {
    workbench.openChat(sessionId);
    const params = new URLSearchParams(page.url.search);
    params.set("session", sessionId);
    params.delete("seq");
    replaceWorkspaceUrl(params);
  }

  function newSession(): void {
    openNewSession({
      project: projectId ?? undefined,
      node: nodeId === "" ? undefined : nodeId,
      path: localPath ?? undefined,
    });
  }
</script>

<svelte:head>
  <title>{projectName ?? m.workbench_workspace()} - FlexAgent</title>
</svelte:head>

{#if localPath === null}
  <div class="flex h-full items-center justify-center p-6">
    <div class="flex max-w-md flex-col items-center gap-3 text-center">
      <FolderGit2Icon class="text-muted-foreground size-8" />
      <h1 class="text-[16px] font-semibold">{m.workbench_not_found()}</h1>
      <Button href="/projects" variant="outline" size="sm">{m.shell_projects()}</Button>
    </div>
  </div>
{:else if loading}
  <div class="text-muted-foreground flex h-full items-center justify-center gap-2 p-6 text-[13px]">
    <LoaderCircleIcon class="size-4 animate-spin" />
    {m.workbench_loading()}
  </div>
{:else if notFound}
  <div class="flex h-full items-center justify-center p-6">
    <div class="flex max-w-md flex-col items-center gap-3 text-center">
      <FolderGit2Icon class="text-muted-foreground size-8" />
      <h1 class="text-[16px] font-semibold">{m.workbench_not_found()}</h1>
      <p class="text-muted-foreground font-mono text-[11px] break-all">{localPath}</p>
      <Button
        href={projectId === null ? "/projects" : projectRoute(projectId)}
        variant="outline"
        size="sm"
      >
        {projectId === null ? m.shell_projects() : m.project_home_title()}
      </Button>
    </div>
  </div>
{:else}
  <WorkspaceWorkbench
    {projectName}
    {projectId}
    {nodeId}
    {localPath}
    {branch}
    {node}
    sessions={workspaceSessions}
    onNewSession={newSession}
    onOpenSession={openSession}
    {newSessionOpen}
    {newSessionParams}
    onCloseNewSession={closeNewSessionDraft}
  />
{/if}
