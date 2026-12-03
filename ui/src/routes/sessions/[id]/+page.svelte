<script lang="ts">
  import { page } from "$app/state";
  import ChatPane from "#lib/components/chat/ChatPane.svelte";
  import DockSplitPane from "#lib/components/dock/DockSplitPane.svelte";
  import DockSheet from "#lib/components/dock/DockSheet.svelte";
  import DockRail from "#lib/components/dock/DockRail.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import type { DockLauncherId } from "#lib/dock/registry.ts";
  import { dock } from "#lib/stores/dock.svelte.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { buildTimelineItems } from "#lib/sync/reducer.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { uiTraits } from "#lib/ui-traits.svelte.ts";
  import { registerOverlay } from "#lib/overlays.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";

  const sessionId = $derived(page.params.id ?? "");
  /**
   * Session aggregate for the header.
   *
   * Deep links can point at a session outside the loaded sidebar pages (the
   * list is paginated), so fall back to `GET /api/v1/sessions/:id`.
   */
  let fallbackSession = $state<{ id: string; session: SessionSummary } | null>(null);
  const session = $derived(
    sync.sessions.find((entry) => entry.session_id === sessionId) ??
      (fallbackSession?.id === sessionId ? fallbackSession.session : null),
  );
  const sessionNode = $derived(
    session ? (sync.nodes.find((n) => n.node_id === session.node_id) ?? null) : null,
  );
  const projectName = $derived(
    session
      ? (sync.projects.find((project) => project.project_id === session.project_id)?.name ?? null)
      : null,
  );
  /** Current session as dock context; the workspace key is derived from node + path. */
  const dockContext = $derived(
    session === null
      ? null
      : { sessionId: session.session_id, nodeId: session.node_id, localPath: session.local_path },
  );
  const isDockOpen = $derived(dock.isOpen && dockContext !== null);
  /** Compact layouts show the dock as a full-screen layer; wide ones split the pane. */
  const dockAsOverlay = $derived(isDockOpen && uiTraits.overlayPanels);
  /** Highlight the active launcher only while the dock is visible. */
  const visibleLauncher = $derived(dock.isOpen ? dock.activeTool : null);

  const timeline = $derived(sync.timelineFor(sessionId));
  const items = $derived(
    buildTimelineItems({
      sessionId,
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
    }),
  );

  /** Guards workbench writes while the session projection updates in place. */
  let workbenchContextKey: string | null = null;

  // The workspace owns the dock state; the session only supplies tool context.
  // Switching sessions inside one workspace must not reset the active tool or
  // open file previews.
  $effect(() => {
    dock.setContext(dockContext);
  });

  // Keep the workbench layout pointed at this session's workspace and make its
  // chat tab the active one while the session page is the chat shell.
  $effect(() => {
    const current = session;
    const nextKey =
      current === null
        ? null
        : `${current.node_id}\u0000${current.local_path}\u0000${current.session_id}`;
    if (nextKey === workbenchContextKey) return;
    workbenchContextKey = nextKey;
    workbench.setContext(
      current === null ? null : { nodeId: current.node_id, localPath: current.local_path },
    );
    if (current !== null) workbench.openChat(current.session_id);
  });

  // Mobile layers close on the system back gesture instead of leaving the
  // session. The desktop dock is a split pane, so it is not in this stack.
  $effect(() => {
    if (!dockAsOverlay) return;
    return registerOverlay("session-dock", () => dock.collapse());
  });

  // Deep links may point at a session outside the loaded sidebar pages.
  $effect(() => {
    const id = sessionId;
    if (!id) return;
    if (sync.sessions.some((entry) => entry.session_id === id)) return;
    if (fallbackSession?.id === id) return;
    let cancelled = false;
    void sync.connection.client
      .sessionDetail(id)
      .then((detail) => {
        if (!cancelled) fallbackSession = { id, session: detail.session };
      })
      .catch(() => {
        /* Keep the "not found" state of the header. */
      });
    return () => {
      cancelled = true;
    };
  });

  /** Mobile header: open the tool, or close the dock when it is already active. */
  function handleToggleTool(tool: DockLauncherId): void {
    dock.toggleTool(tool);
  }
</script>

<svelte:head>
  <title>{session?.title ?? m.session_title_fallback()} - FlexAgent</title>
</svelte:head>

<div class="flex h-full w-full flex-col overflow-hidden bg-background">
  <div class="relative flex flex-1 overflow-hidden">
    <!-- Chat column. In the compact shell the dock is an overlay, so the chat
         stays rendered (and dimmed) behind it; `inert` keeps it out of the tab
         order. -->
    <div class="flex h-full min-w-0 flex-1 flex-col overflow-hidden" inert={dockAsOverlay}>
      <ChatPane
        {sessionId}
        {session}
        node={sessionNode}
        {projectName}
        {timeline}
        {items}
        activeTool={visibleLauncher}
        onToggleTool={handleToggleTool}
      />
    </div>

    <!-- Wide workspace dock -->
    {#if isDockOpen && dockContext !== null && !uiTraits.overlayPanels}
      {@const ctx = dockContext}
      <DockSplitPane {ctx} {items} onclose={() => dock.collapse()} />
    {/if}

    <!-- Wide tool rail -->
    {#if !uiTraits.overlayPanels && !layoutState.rightRailCollapsed && session !== null}
      <div class="flex h-full">
        <DockRail
          active={visibleLauncher}
          onselect={(id) => dock.toggleTool(id)}
          oncollapse={() => layoutState.setRightRailCollapsed(true)}
        />
      </div>
    {/if}

    <!-- Compact dock overlay -->
    {#if isDockOpen && dockContext !== null && uiTraits.overlayPanels}
      {@const ctx = dockContext}
      <DockSheet {ctx} {items} onclose={() => dock.collapse()} />
    {/if}
  </div>
</div>
