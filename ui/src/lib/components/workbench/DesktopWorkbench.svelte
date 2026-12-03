<script lang="ts">
  import WorkspaceBar from "./WorkspaceBar.svelte";
  import WorkbenchNode from "./WorkbenchNode.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { collectLeaves, findLeaf } from "#lib/workbench/tree.ts";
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
  const singlePane = $derived(root === null ? true : collectLeaves(root).length === 1);
</script>

<div class="bg-background flex h-full min-h-0 w-full flex-col overflow-hidden">
  <WorkspaceBar
    projectName={workspace.projectName}
    localPath={workspace.localPath}
    branch={workspace.branch}
    node={workspace.node}
    preset={workbench.preset}
    onPreset={(preset) => workbench.applyPreset(preset)}
    onNewTerminal={() => workbench.openNewTerminal()}
    onNewSession={workspace.onNewSession}
    {onOpenPalette}
  />

  <div class="relative flex min-h-0 flex-1 overflow-hidden">
    {#if root !== null}
      {#if maximizedLeaf !== null}
        <WorkbenchNode
          node={maximizedLeaf}
          {activePaneId}
          {maximizedPaneId}
          full={singlePane}
          {workspace}
        />
      {:else}
        <WorkbenchNode node={root} {activePaneId} {maximizedPaneId} full={singlePane} {workspace} />
      {/if}
    {/if}
  </div>
</div>
