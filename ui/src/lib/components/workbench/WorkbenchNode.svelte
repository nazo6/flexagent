<script lang="ts">
  import Self from "./WorkbenchNode.svelte";
  import WorkbenchPane from "./WorkbenchPane.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { clampRatio, isTopRowLeaf } from "#lib/workbench/tree.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { PaneNode } from "#lib/workbench/types.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";

  interface Props {
    node: PaneNode;
    displayRoot: PaneNode;
    activePaneId: string;
    maximizedPaneId: string | null;
    full: boolean;
    topLeftId: string;
    topRightId: string;
    attentionCount: number;
    workspace: WorkspaceViewData;
    onOpenPalette?: () => void;
  }

  let {
    node,
    displayRoot,
    activePaneId,
    maximizedPaneId,
    full,
    topLeftId,
    topRightId,
    attentionCount,
    workspace,
    onOpenPalette,
  }: Props = $props();

  let container = $state<HTMLDivElement | null>(null);
  let dragRatio = $state<number | null>(null);
  let resizing = $state(false);

  const ratio = $derived(dragRatio ?? (node.type === "split" ? node.ratio : 50));
  const horizontal = $derived(node.type === "split" && node.direction === "horizontal");

  function ratioFromPointer(event: PointerEvent): number {
    const element = container;
    if (element === null || node.type !== "split") return 50;
    const rect = element.getBoundingClientRect();
    const size = horizontal ? rect.width : rect.height;
    if (size <= 0) return 50;
    const position = horizontal ? event.clientX - rect.left : event.clientY - rect.top;
    return clampRatio((position / size) * 100);
  }

  function startResize(event: PointerEvent): void {
    if (event.button !== 0 || node.type !== "split") return;
    event.preventDefault();
    resizing = true;
    dragRatio = node.ratio;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    document.body.style.userSelect = "none";
  }

  function moveResize(event: PointerEvent): void {
    if (!resizing) return;
    dragRatio = ratioFromPointer(event);
  }

  function endResize(event: PointerEvent): void {
    if (!resizing || node.type !== "split") return;
    resizing = false;
    const element = event.currentTarget as HTMLElement;
    if (element.hasPointerCapture(event.pointerId)) {
      element.releasePointerCapture(event.pointerId);
    }
    document.body.style.removeProperty("user-select");
    if (dragRatio !== null) workbench.setSplitRatio(node.id, dragRatio);
    dragRatio = null;
  }

  function resizeBy(delta: number): void {
    if (node.type !== "split") return;
    workbench.setSplitRatio(node.id, clampRatio(node.ratio + delta));
    dragRatio = null;
  }
</script>

{#if node.type === "split"}
  <div
    bind:this={container}
    class={cn("flex h-full min-h-0 w-full min-w-0 flex-1", horizontal ? "flex-row" : "flex-col")}
  >
    <div class="min-h-0 min-w-0" style={horizontal ? `width:${ratio}%;` : `height:${ratio}%;`}>
      <Self
        node={node.first}
        {displayRoot}
        {activePaneId}
        {maximizedPaneId}
        {full}
        {topLeftId}
        {topRightId}
        {attentionCount}
        {workspace}
        {onOpenPalette}
      />
    </div>

    <button
      type="button"
      aria-label={m.workbench_resize_pane()}
      class={cn(
        "group relative z-10 flex shrink-0 touch-none items-center justify-center border-border bg-transparent p-0 outline-none transition-colors",
        horizontal ? "w-1.5 cursor-col-resize border-x" : "h-1.5 cursor-row-resize border-y",
        resizing ? "bg-signal/40" : "hover:bg-accent",
      )}
      onpointerdown={startResize}
      onpointermove={moveResize}
      onpointerup={endResize}
      onpointercancel={endResize}
      onkeydown={(event) => {
        if (horizontal && event.key === "ArrowLeft") {
          event.preventDefault();
          resizeBy(-2);
        } else if (horizontal && event.key === "ArrowRight") {
          event.preventDefault();
          resizeBy(2);
        } else if (!horizontal && event.key === "ArrowUp") {
          event.preventDefault();
          resizeBy(-2);
        } else if (!horizontal && event.key === "ArrowDown") {
          event.preventDefault();
          resizeBy(2);
        }
      }}
    >
      <span
        class={cn(
          "pointer-events-none rounded-full bg-muted-foreground/30 group-hover:bg-signal",
          horizontal ? "h-8 w-px" : "h-px w-8",
        )}
      ></span>
    </button>

    <div class="min-h-0 min-w-0 flex-1">
      <Self
        node={node.second}
        {displayRoot}
        {activePaneId}
        {maximizedPaneId}
        {full}
        {topLeftId}
        {topRightId}
        {attentionCount}
        {workspace}
        {onOpenPalette}
      />
    </div>
  </div>
{:else}
  <WorkbenchPane
    leaf={node}
    active={node.id === activePaneId}
    maximized={maximizedPaneId === node.id}
    {full}
    topLeft={node.id === topLeftId}
    topRight={node.id === topRightId}
    topRow={isTopRowLeaf(displayRoot, node.id)}
    {attentionCount}
    {workspace}
    {onOpenPalette}
  />
{/if}
