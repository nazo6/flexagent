<script lang="ts">
  import ChatPane from "#lib/components/chat/ChatPane.svelte";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import type { DockLauncherId } from "#lib/dock/registry.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { timelineItemsFor } from "#lib/sync/timeline-items.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { findTab } from "#lib/workbench/tree.ts";
  import { chatTabKey } from "#lib/workbench/types.ts";

  interface Props {
    sessionId: string;
    /** Only the focused pane claims WS delivery priority. */
    active?: boolean;
    showDock?: boolean;
    showSidebarToggle?: boolean;
    compact?: boolean;
    activeTool?: DockLauncherId | null;
    onToggleTool?: (id: DockLauncherId) => void;
  }

  let {
    sessionId,
    active = true,
    showDock = false,
    showSidebarToggle = false,
    compact = false,
    activeTool = null,
    onToggleTool = () => {},
  }: Props = $props();

  /**
   * A persisted tab can reference a session outside the loaded sidebar pages.
   * Fetch its aggregate once so the header and composer have context.
   */
  let fallbackSession = $state<{ id: string; session: SessionSummary } | null>(null);
  const session = $derived(
    sync.sessions.find((entry) => entry.session_id === sessionId) ??
      (fallbackSession?.id === sessionId ? fallbackSession.session : null),
  );
  const node = $derived(
    session
      ? (sync.nodes.find((candidate) => candidate.node_id === session.node_id) ?? null)
      : null,
  );
  const projectName = $derived(
    session
      ? (sync.projects.find((project) => project.project_id === session.project_id)?.name ?? null)
      : null,
  );

  const timeline = $derived(sync.timelineFor(sessionId));
  const items = $derived.by(() => timelineItemsFor(sessionId));
  const tab = $derived(
    workbench.root === null ? null : (findTab(workbench.root, chatTabKey(sessionId))?.tab ?? null),
  );
  const previewTab = $derived(tab?.kind === "chat" && tab.preview);

  function pinTab(): void {
    workbench.pinTab(chatTabKey(sessionId));
  }

  $effect(() => {
    const id = sessionId;
    if (sync.sessions.some((entry) => entry.session_id === id)) return;
    if (fallbackSession?.id === id) return;
    let cancelled = false;
    void sync.connection.client
      .sessionDetail(id)
      .then((detail) => {
        if (cancelled) return;
        fallbackSession = { id, session: detail.session };
        sync.rememberSession(detail.session);
      })
      .catch(() => {
        /* ChatPane shows the not-found state. */
      });
    return () => {
      cancelled = true;
    };
  });
</script>

<ChatPane
  {sessionId}
  {session}
  {node}
  {projectName}
  {timeline}
  {items}
  {active}
  {showDock}
  {showSidebarToggle}
  {compact}
  {activeTool}
  {onToggleTool}
  {previewTab}
  onPinTab={pinTab}
/>
