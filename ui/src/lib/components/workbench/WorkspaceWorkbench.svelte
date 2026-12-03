<script lang="ts">
  import ChatPane from "#lib/components/chat/ChatPane.svelte";
  import WorkspaceBar from "./WorkspaceBar.svelte";
  import WorkspaceTabBar from "./WorkspaceTabBar.svelte";
  import WorkspaceWelcome from "./WorkspaceWelcome.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import type { NodeSummary, SessionSummary } from "#lib/generated/bindings.ts";
  import type { TimelineItem } from "#lib/sync/reducer.ts";
  import type { SessionTimeline } from "#lib/sync/timeline.svelte.ts";
  import type { PaneLeaf, WorkbenchTab } from "#lib/workbench/types.ts";

  interface Props {
    projectName: string | null;
    projectId: string | null;
    nodeId: string;
    localPath: string;
    branch: string | null;
    node: NodeSummary | null;
    sessions: SessionSummary[];
    pane: PaneLeaf | null;
    activeTab: WorkbenchTab | null;
    chatSessionId: string | null;
    chatSession: SessionSummary | null;
    chatNode: NodeSummary | null;
    chatTimeline: SessionTimeline | null;
    chatItems: TimelineItem[];
    onNewSession: () => void;
    onOpenSession: (sessionId: string) => void;
    onActivateTab: (key: string) => void;
    onCloseTab: (key: string) => void;
  }

  let {
    projectName,
    projectId,
    nodeId,
    localPath,
    branch,
    node,
    sessions,
    pane,
    activeTab,
    chatSessionId,
    chatSession,
    chatNode,
    chatTimeline,
    chatItems,
    onNewSession,
    onOpenSession,
    onActivateTab,
    onCloseTab,
  }: Props = $props();
</script>

<div class="bg-background flex h-full min-h-0 w-full flex-col overflow-hidden">
  <!-- The chat pane already owns the mobile header, so the workspace bar is
       only shown on desktop while a chat tab is active. -->
  <div class="lg:block" class:hidden={activeTab?.kind === "chat"}>
    <WorkspaceBar {projectName} {localPath} {branch} {node} {onNewSession} />
  </div>

  {#if pane !== null}
    <WorkspaceTabBar {pane} {sessions} onactivate={onActivateTab} onclose={onCloseTab} />
  {/if}

  <div class="relative flex min-h-0 flex-1 overflow-hidden">
    {#if activeTab?.kind === "chat" && chatSessionId !== null && chatTimeline !== null}
      <ChatPane
        sessionId={chatSessionId}
        session={chatSession}
        node={chatNode}
        {projectName}
        timeline={chatTimeline}
        items={chatItems}
        showDock={false}
        showSidebarToggle={false}
      />
    {:else if activeTab === null || activeTab.kind === "welcome"}
      <WorkspaceWelcome
        {projectName}
        {projectId}
        {nodeId}
        {localPath}
        {branch}
        {node}
        {sessions}
        {onOpenSession}
      />
    {:else}
      <div
        class="text-muted-foreground flex h-full flex-1 items-center justify-center p-6 text-center text-[13px]"
      >
        {m.workbench_unknown_view()}
      </div>
    {/if}
  </div>
</div>
