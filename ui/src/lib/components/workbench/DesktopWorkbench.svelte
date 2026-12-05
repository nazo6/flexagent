<script lang="ts">
  import WorkbenchNode from "./WorkbenchNode.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { countAttentionSessions } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { collectLeaves, findLeaf, topLeftLeafId, topRightLeafId } from "#lib/workbench/tree.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";

  interface Props {
    workspace: WorkspaceViewData;
    onOpenPalette?: () => void;
  }

  let { workspace, onOpenPalette }: Props = $props();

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
</script>

<div class="bg-background flex h-full min-h-0 w-full flex-col overflow-hidden">
  <div class="relative flex min-h-0 flex-1 overflow-hidden">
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
  </div>
</div>
