<script lang="ts">
  import NewSessionChat from "#lib/components/session/NewSessionChat.svelte";
  import ProblemBadge from "#lib/components/ProblemBadge.svelte";
  import WorkbenchNode from "./WorkbenchNode.svelte";
  import WorkspaceSwitcher from "#lib/components/layout/WorkspaceSwitcher.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { countAttentionSessions } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import type { NewSessionLaunchParams } from "#lib/workbench/new-session-draft.ts";
  import { createWorkspaceSwitchFlash } from "#lib/workbench/switch-flash.svelte.ts";
  import { collectLeaves, findLeaf, topLeftLeafId, topRightLeafId } from "#lib/workbench/tree.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import MessageSquarePlusIcon from "@lucide/svelte/icons/message-square-plus";
  import PanelLeftOpenIcon from "@lucide/svelte/icons/panel-left-open";
  import XIcon from "@lucide/svelte/icons/x";

  interface Props {
    workspace: WorkspaceViewData;
    onOpenPalette?: () => void;
    newSessionOpen?: boolean;
    newSessionParams?: NewSessionLaunchParams | null;
    onCloseNewSession?: () => void;
  }

  let {
    workspace,
    onOpenPalette,
    newSessionOpen = false,
    newSessionParams = null,
    onCloseNewSession = () => {},
  }: Props = $props();

  const root = $derived(workbench.root);
  const activePaneId = $derived(workbench.activePane?.id ?? "");
  const maximizedPaneId = $derived(workbench.maximizedPaneId);
  const maximizedLeaf = $derived(
    root !== null && maximizedPaneId !== null ? findLeaf(root, maximizedPaneId) : null,
  );
  const displayRoot = $derived(maximizedLeaf ?? root);
  const singlePane = $derived(root === null ? true : collectLeaves(root).length === 1);
  const topLeftId = $derived(displayRoot === null ? "" : topLeftLeafId(displayRoot));
  const topRightId = $derived(displayRoot === null ? "" : topRightLeafId(displayRoot));
  const attentionCount = $derived(
    countAttentionSessions(sync.sessions, (id) => sync.hasUnseenActivity(id)),
  );
  const contentSwitch = createWorkspaceSwitchFlash(220);
</script>

<div class="bg-background relative flex h-full min-h-0 w-full flex-col overflow-hidden">
  <div class="relative flex min-h-0 flex-1 overflow-hidden" inert={newSessionOpen}>
    {#if displayRoot !== null}
      <WorkbenchNode
        node={displayRoot}
        {displayRoot}
        {activePaneId}
        {maximizedPaneId}
        full={singlePane}
        {topLeftId}
        {topRightId}
        {attentionCount}
        {workspace}
        {onOpenPalette}
      />
    {/if}
    {#key contentSwitch.token}
      {#if contentSwitch.active}
        <div
          aria-hidden="true"
          class="workspace-content-switch pointer-events-none absolute inset-0 z-20"
        ></div>
      {/if}
    {/key}
  </div>

  {#if newSessionOpen}
    <div class="bg-background absolute inset-0 z-30 flex min-h-0 flex-col overflow-hidden">
      <header
        class="wco-titlebar wco-titlebar-bar bg-card/85 border-border flex h-11 shrink-0 items-center gap-1.5 border-b px-2 backdrop-blur"
      >
        {#if layoutState.sidebarCollapsed}
          <div class="border-border flex shrink-0 items-center gap-1 border-r pr-1.5">
            <button
              type="button"
              class="hover:bg-accent text-muted-foreground hover:text-foreground relative flex size-7 shrink-0 items-center justify-center rounded-md transition-colors"
              onclick={() => layoutState.toggleSidebar()}
              title={m.shell_show_sidebar()}
              aria-label={m.shell_show_sidebar()}
            >
              <PanelLeftOpenIcon class="size-4" />
              {#if attentionCount > 0}
                <span
                  class="bg-destructive text-destructive-foreground absolute -top-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full px-1 text-[10px] leading-none font-bold"
                >
                  {attentionCount > 99 ? "99+" : attentionCount}
                </span>
              {/if}
            </button>
            <WorkspaceSwitcher
              current={{ nodeId: workspace.nodeId, localPath: workspace.localPath }}
              variant="compact"
            />
          </div>
        {/if}
        <div class="flex min-w-0 flex-1 items-center gap-1.5 px-1.5 text-[12px] font-semibold">
          <MessageSquarePlusIcon class="text-signal size-3.5 shrink-0" />
          <span class="truncate">{m.shell_new_session()}</span>
        </div>
        {#if layoutState.sidebarCollapsed}
          <ProblemBadge class="h-7 min-w-7 px-1.5" />
        {/if}
        <button
          type="button"
          class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border border-border transition-colors"
          title={m.common_close()}
          aria-label={m.common_close()}
          onclick={onCloseNewSession}
        >
          <XIcon class="size-4" />
        </button>
      </header>
      <div class="min-h-0 flex-1 overflow-y-auto">
        {#key newSessionParams}
          <NewSessionChat initialParams={newSessionParams} />
        {/key}
      </div>
    </div>
  {/if}
</div>
