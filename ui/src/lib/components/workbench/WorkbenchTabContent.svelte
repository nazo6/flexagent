<script lang="ts">
  import ChatPaneView from "./ChatPaneView.svelte";
  import PaneWelcome from "./PaneWelcome.svelte";
  import FileView from "./FileView.svelte";
  import DiffView from "./DiffView.svelte";
  import TerminalTabView from "./TerminalTabView.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { WorkbenchTab } from "#lib/workbench/types.ts";

  interface Props {
    tab: WorkbenchTab | null;
    active: boolean;
    full: boolean;
    workspace: WorkspaceViewData;
  }

  let { tab, active, full, workspace }: Props = $props();

  const ctx = $derived({ nodeId: workspace.nodeId, localPath: workspace.localPath });
  const chatSessionId = $derived(workbench.chatSessionId);
</script>

{#if tab === null || tab.kind === "welcome"}
  <PaneWelcome
    projectName={workspace.projectName}
    projectId={workspace.projectId}
    nodeId={workspace.nodeId}
    localPath={workspace.localPath}
    branch={workspace.branch}
    node={workspace.node}
    sessions={workspace.sessions}
    {full}
    onNewSession={workspace.onNewSession}
    onOpenSession={workspace.onOpenSession}
  />
{:else if tab.kind === "chat"}
  <ChatPaneView
    sessionId={tab.sessionId}
    {active}
    showDock={false}
    showSidebarToggle={false}
    compact
  />
{:else if tab.kind === "file"}
  {#key tab.key}
    <FileView {ctx} {tab} />
  {/key}
{:else if tab.kind === "diff"}
  <DiffView {ctx} {tab} />
{:else if tab.kind === "terminal"}
  <div class="min-h-0 flex-1">
    <TerminalTabView {ctx} {tab} {active} sessionId={chatSessionId} />
  </div>
{/if}
