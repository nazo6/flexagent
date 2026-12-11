<script lang="ts">
  import WorkbenchTabContent from "./WorkbenchTabContent.svelte";
  import WorkspaceTabBar from "./WorkspaceTabBar.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { cn } from "#lib/utils.ts";
  import { collectLeaves } from "#lib/workbench/tree.ts";
  import { killTerminal, terminalHookKey } from "#lib/workbench/terminal-hooks.ts";
  import { hasUnsaved } from "#lib/workbench/unsaved.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { PaneLeaf, WorkbenchTab } from "#lib/workbench/types.ts";

  interface Props {
    leaf: PaneLeaf;
    active: boolean;
    maximized: boolean;
    /** Only one pane exists, so the welcome view can be the full landing page. */
    full: boolean;
    topLeft: boolean;
    topRight: boolean;
    topRow: boolean;
    attentionCount: number;
    workspace: WorkspaceViewData;
    onOpenPalette?: () => void;
  }

  let {
    leaf,
    active,
    maximized,
    full,
    topLeft,
    topRight,
    topRow,
    attentionCount,
    workspace,
    onOpenPalette,
  }: Props = $props();

  type DropEdge = "left" | "right" | "top" | "bottom" | "center";

  let dropEdge = $state<DropEdge | null>(null);
  let content: HTMLDivElement | null = $state(null);

  const activeTab = $derived(
    leaf.tabs.find((tab) => tab.key === leaf.activeKey) ?? leaf.tabs.at(0) ?? null,
  );
  const canJoin = $derived(workbench.root !== null && collectLeaves(workbench.root).length > 1);
  const hiddenTerminals = $derived(
    leaf.tabs.filter(
      (tab): tab is Extract<WorkbenchTab, { kind: "terminal" }> =>
        tab.kind === "terminal" && tab.key !== leaf.activeKey,
    ),
  );

  function activateTab(key: string): void {
    workbench.activateTab(leaf.id, key);
  }

  function closeTab(key: string): void {
    const tab = leaf.tabs.find((candidate) => candidate.key === key);
    if (hasUnsaved(key) && !window.confirm(m.dock_file_unsaved_close())) return;
    if (tab?.kind === "terminal") {
      killTerminal(terminalHookKey(workspace.nodeId, workspace.localPath, tab.terminalId));
    }
    workbench.closeTab(leaf.id, key);
  }

  function edgeOf(event: DragEvent): DropEdge {
    const element = content;
    if (element === null) return "center";
    const rect = element.getBoundingClientRect();
    const x = (event.clientX - rect.left) / Math.max(1, rect.width);
    const y = (event.clientY - rect.top) / Math.max(1, rect.height);
    const threshold = 0.22;
    const distances: { edge: DropEdge; value: number }[] = [
      { edge: "left", value: x },
      { edge: "right", value: 1 - x },
      { edge: "top", value: y },
      { edge: "bottom", value: 1 - y },
    ];
    const nearest = distances.toSorted((a, b) => a.value - b.value)[0];
    return nearest !== undefined && nearest.value < threshold ? nearest.edge : "center";
  }

  function handleDragOver(event: DragEvent): void {
    if (event.dataTransfer === null) return;
    if (!Array.from(event.dataTransfer.types).includes("application/x-fxg-workbench-tab")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    dropEdge = edgeOf(event);
  }

  function handleDrop(event: DragEvent): void {
    const edge = dropEdge;
    dropEdge = null;
    const raw = event.dataTransfer?.getData("application/x-fxg-workbench-tab");
    if (raw === undefined || raw === "" || edge === null) return;
    event.preventDefault();
    let parsed: { paneId?: unknown; key?: unknown };
    try {
      parsed = JSON.parse(raw) as { paneId?: unknown; key?: unknown };
    } catch {
      return;
    }
    if (typeof parsed.paneId !== "string" || typeof parsed.key !== "string") return;

    workbench.activatePane(leaf.id);
    if (edge === "center") {
      workbench.moveTab(parsed.paneId, parsed.key, leaf.id, null);
      return;
    }
    const direction = edge === "left" || edge === "right" ? "horizontal" : "vertical";
    const placement = edge === "left" || edge === "top" ? "before" : "after";
    workbench.splitPaneWithTab(leaf.id, direction, parsed.key, placement);
  }
</script>

<div
  class={cn(
    "bg-background relative flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden",
    active && "z-[1]",
  )}
  role="group"
  aria-label={m.workbench_pane()}
  onpointerdown={() => workbench.activatePane(leaf.id)}
>
  <WorkspaceTabBar
    pane={leaf}
    sessions={workspace.sessions}
    {workspace}
    {active}
    {maximized}
    {topLeft}
    {topRight}
    {topRow}
    preset={workbench.preset}
    {attentionCount}
    onactivate={activateTab}
    onclose={closeTab}
    onpin={(key) => workbench.pinTab(key)}
    onsplitafter={() => workbench.splitPaneWithTab(leaf.id, "horizontal", null, "after")}
    onsplitdown={() => workbench.splitPaneWithTab(leaf.id, "vertical", null, "after")}
    onmaximize={() => workbench.toggleMaximize(leaf.id)}
    onjoin={() => workbench.joinPane(leaf.id)}
    onnewterminal={() => workbench.openNewTerminal(leaf.id)}
    onpreset={(preset) => workbench.applyPreset(preset)}
    onopenpalette={onOpenPalette}
    {canJoin}
  />

  <div
    bind:this={content}
    role="group"
    aria-label={m.workbench_pane_content()}
    class="relative flex min-h-0 flex-1 flex-col overflow-hidden"
    ondragover={handleDragOver}
    ondragleave={(event) => {
      if (event.currentTarget === event.target) dropEdge = null;
    }}
    ondrop={handleDrop}
  >
    <WorkbenchTabContent
      tab={activeTab}
      active={active && leaf.activeKey === activeTab?.key}
      {full}
      {workspace}
    />

    <!-- Keep other terminal tabs attached while the user looks at a file or
         chat in the same pane. Hidden views do not connect until first shown. -->
    {#each hiddenTerminals as tab (tab.key)}
      <div class="hidden">
        <WorkbenchTabContent {tab} active={false} {full} {workspace} />
      </div>
    {/each}

    {#if dropEdge !== null}
      <div class="pointer-events-none absolute inset-0 z-30">
        <div
          class={cn(
            "bg-signal/20 border-signal absolute border transition-all",
            dropEdge === "left" && "inset-y-0 left-0 w-1/2",
            dropEdge === "right" && "inset-y-0 right-0 w-1/2",
            dropEdge === "top" && "inset-x-0 top-0 h-1/2",
            dropEdge === "bottom" && "inset-x-0 bottom-0 h-1/2",
            dropEdge === "center" && "inset-0",
          )}
        ></div>
      </div>
    {/if}
  </div>
</div>
