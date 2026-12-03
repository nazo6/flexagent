<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import WorkspaceWorkbench from "#lib/components/workbench/WorkspaceWorkbench.svelte";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { buildTimelineItems } from "#lib/sync/reducer.ts";
  import { connection, sync } from "#lib/stores/app.svelte.ts";
  import { decodeWorkspacePath } from "#lib/workbench/route.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";

  const nodeId = $derived(page.params.node_id ?? "");
  const encodedPath = $derived(page.params.path_key ?? "");
  const localPath = $derived(decodeWorkspacePath(encodedPath));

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
    return sync.sessions
      .filter((session) => session.node_id === nodeId && session.local_path === path)
      .toSorted((a, b) => b.updated_at - a.updated_at);
  });
  const projectId = $derived(
    bindingInfo?.project.project_id ?? workspaceSessions[0]?.project_id ?? null,
  );
  const projectName = $derived(
    bindingInfo?.project.name ??
      (projectId === null
        ? null
        : (sync.projects.find((project) => project.project_id === projectId)?.name ?? null)),
  );
  const branch = $derived(binding?.git_branch ?? workspaceSessions[0]?.git_branch ?? null);
  const node = $derived(sync.nodes.find((candidate) => candidate.node_id === nodeId) ?? null);

  /**
   * Deep links can arrive before the first list refresh finishes. Refresh once
   * after authentication so an existing workspace is not reported as missing
   * on a cold load.
   */
  let ready = $state(false);
  let refreshStarted = false;
  $effect(() => {
    if (refreshStarted) return;
    if (!connection.authenticated) {
      if (connection.ready) ready = true;
      return;
    }
    refreshStarted = true;
    void sync.refreshAll().finally(() => {
      ready = true;
    });
  });
  const loading = $derived(
    localPath !== null && !ready && sync.projects.length === 0 && sync.sessions.length === 0,
  );
  const notFound = $derived(
    localPath !== null && ready && !loading && binding === null && workspaceSessions.length === 0,
  );

  $effect(() => {
    if (localPath === null || nodeId === "") {
      workbench.setContext(null);
      return;
    }
    // Do not create a persisted layout for a path that is not a workspace.
    if (binding === null && workspaceSessions.length === 0) return;
    workbench.setContext({ nodeId, localPath });
  });

  const pane = $derived(workbench.activePane);
  const activeTab = $derived(workbench.activeTab);
  const chatSessionId = $derived(activeTab?.kind === "chat" ? activeTab.sessionId : null);

  /** A chat tab can outlive the loaded session page; fetch its aggregate once. */
  let fallbackChat = $state<{ id: string; session: SessionSummary } | null>(null);
  const chatSession = $derived(
    chatSessionId === null
      ? null
      : (sync.sessions.find((session) => session.session_id === chatSessionId) ??
          (fallbackChat?.id === chatSessionId ? fallbackChat.session : null)),
  );
  $effect(() => {
    const id = chatSessionId;
    if (id === null) return;
    if (sync.sessions.some((session) => session.session_id === id)) return;
    if (fallbackChat?.id === id) return;
    let cancelled = false;
    void sync.connection.client
      .sessionDetail(id)
      .then((detail) => {
        if (!cancelled) fallbackChat = { id, session: detail.session };
      })
      .catch(() => {
        /* The chat pane shows the not-found state. */
      });
    return () => {
      cancelled = true;
    };
  });

  const chatTimeline = $derived(chatSessionId === null ? null : sync.timelineFor(chatSessionId));
  const chatItems = $derived.by(() => {
    const timeline = chatTimeline;
    if (timeline === null || chatSessionId === null) return [];
    return buildTimelineItems({
      sessionId: chatSessionId,
      events: timeline.events,
      messageDeltas: timeline.messageDeltas,
      thoughtDeltas: timeline.thoughtDeltas,
      subagentByMessage: timeline.subagentByMessage,
      subagentByThought: timeline.subagentByThought,
      toolProgress: timeline.toolProgress,
      terminalDeltas: timeline.terminalDeltas,
      thoughtTimes: timeline.thoughtTimes,
      streamKeys: timeline.streamKeys,
      pendingPrompts: sync.pendingPrompts,
    });
  });
  const chatNode = $derived(
    chatSession === null
      ? node
      : (sync.nodes.find((candidate) => candidate.node_id === chatSession.node_id) ?? null),
  );

  const newSessionHref = $derived.by(() => {
    const params = new URLSearchParams();
    if (projectId !== null) params.set("project", projectId);
    if (nodeId !== "") params.set("node", nodeId);
    if (localPath !== null) params.set("path", localPath);
    return `/?${params.toString()}`;
  });

  function openSession(sessionId: string): void {
    workbench.openChat(sessionId);
  }

  function newSession(): void {
    void goto(newSessionHref);
  }

  function activateTab(key: string): void {
    const current = pane;
    if (current !== null) workbench.activateTab(current.id, key);
  }

  function closeTab(key: string): void {
    const current = pane;
    if (current !== null) workbench.closeTab(current.id, key);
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
      <Button href="/projects" variant="outline" size="sm">{m.shell_projects()}</Button>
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
    {pane}
    {activeTab}
    {chatSessionId}
    {chatSession}
    {chatNode}
    {chatTimeline}
    {chatItems}
    onNewSession={newSession}
    onOpenSession={openSession}
    onActivateTab={activateTab}
    onCloseTab={closeTab}
  />
{/if}
