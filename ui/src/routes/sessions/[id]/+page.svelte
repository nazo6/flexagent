<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { untrack } from "svelte";
  import WorkspaceWorkbench from "#lib/components/workbench/WorkspaceWorkbench.svelte";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";

  const sessionId = $derived(page.params.id ?? "");
  /**
   * Session aggregate for the workspace.
   *
   * Deep links can point at a session outside the loaded sidebar pages (the
   * list is paginated), so fall back to `GET /api/v1/sessions/:id`.
   */
  let fallbackSession = $state<{ id: string; session: SessionSummary } | null>(null);
  let missingSessionId = $state<string | null>(null);
  const sessionMissing = $derived(missingSessionId === sessionId);
  const session = $derived(
    sync.sessions.find((entry) => entry.session_id === sessionId) ??
      (fallbackSession?.id === sessionId ? fallbackSession.session : null),
  );
  const node = $derived(
    session ? (sync.nodes.find((n) => n.node_id === session.node_id) ?? null) : null,
  );
  const projectName = $derived(
    session
      ? (sync.projects.find((project) => project.project_id === session.project_id)?.name ?? null)
      : null,
  );
  const workspaceSessions = $derived.by(() => {
    if (session === null) return [];
    const rows = sync.sessions.filter(
      (entry) => entry.node_id === session.node_id && entry.local_path === session.local_path,
    );
    if (!rows.some((entry) => entry.session_id === session.session_id)) {
      rows.push(session);
    }
    return rows.toSorted((a, b) => b.updated_at - a.updated_at);
  });

  const newSessionHref = $derived.by(() => {
    if (session === null) return "/";
    const params = new URLSearchParams();
    params.set("project", session.project_id);
    params.set("node", session.node_id);
    params.set("path", session.local_path);
    if (session.agent_id) params.set("agent", session.agent_id);
    return `/?${params.toString()}`;
  });

  // Keep the workbench pointed at this session's workspace and focus its chat
  // tab. The session route stays the deep-link entry point for notifications,
  // search hits, and fork links.
  let appliedSessionKey: string | null = null;
  $effect(() => {
    const current = session;
    const key =
      current === null
        ? null
        : `${current.node_id}\u0000${current.local_path}\u0000${current.session_id}`;
    if (key === appliedSessionKey) return;
    appliedSessionKey = key;
    // The workbench store is written here; do not subscribe this effect to it.
    untrack(() => {
      if (current === null) {
        workbench.setContext(null);
        return;
      }
      workbench.setContext({ nodeId: current.node_id, localPath: current.local_path });
      workbench.openChat(current.session_id);
    });
  });

  // Deep links may point at a session outside the loaded sidebar pages.
  $effect(() => {
    const id = sessionId;
    if (!id) return;
    if (sync.sessions.some((entry) => entry.session_id === id)) return;
    if (fallbackSession?.id === id) return;
    if (sessionMissing) return;
    let cancelled = false;
    void sync.connection.client
      .sessionDetail(id)
      .then((detail) => {
        if (!cancelled) fallbackSession = { id, session: detail.session };
      })
      .catch(() => {
        if (!cancelled) missingSessionId = id;
      });
    return () => {
      cancelled = true;
    };
  });

  function openSession(nextId: string): void {
    if (nextId === sessionId) {
      workbench.openChat(nextId);
      return;
    }
    void goto(`/sessions/${nextId}`);
  }

  function newSession(): void {
    void goto(newSessionHref);
  }
</script>

<svelte:head>
  <title>{session?.title ?? m.session_title_fallback()} - FlexAgent</title>
</svelte:head>

{#if session === null}
  {#if sessionMissing}
    <div class="flex h-full items-center justify-center p-6">
      <div class="flex max-w-md flex-col items-center gap-3 text-center">
        <h1 class="text-[16px] font-semibold">{m.session_not_found()}</h1>
        <p class="text-muted-foreground font-mono text-[11px] break-all">{sessionId}</p>
        <Button href="/projects" variant="outline" size="sm">{m.shell_projects()}</Button>
      </div>
    </div>
  {:else}
    <div
      class="text-muted-foreground flex h-full items-center justify-center gap-2 p-6 text-[13px]"
    >
      <LoaderCircleIcon class="size-4 animate-spin" />
      {m.session_title_fallback()}
    </div>
  {/if}
{:else}
  <WorkspaceWorkbench
    {projectName}
    projectId={session.project_id}
    nodeId={session.node_id}
    localPath={session.local_path}
    branch={session.git_branch}
    {node}
    sessions={workspaceSessions}
    onNewSession={newSession}
    onOpenSession={openSession}
  />
{/if}
