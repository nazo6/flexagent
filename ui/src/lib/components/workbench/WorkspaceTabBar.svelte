<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import ProblemBadge from "#lib/components/ProblemBadge.svelte";
  import WorkspaceSwitcher from "#lib/components/layout/WorkspaceSwitcher.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import { basename } from "#lib/dock/paths.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import { presetLabel } from "#lib/workbench/labels.ts";
  import { PRESET_ORDER } from "#lib/workbench/presets.ts";
  import type { PaneLeaf, WorkbenchPreset, WorkbenchTab } from "#lib/workbench/types.ts";
  import { isPreviewable } from "#lib/workbench/types.ts";
  import CheckIcon from "@lucide/svelte/icons/check";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import GitCompareIcon from "@lucide/svelte/icons/git-compare";
  import LayoutGridIcon from "@lucide/svelte/icons/layout-grid";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";
  import MessageSquarePlusIcon from "@lucide/svelte/icons/message-square-plus";
  import PanelLeftOpenIcon from "@lucide/svelte/icons/panel-left-open";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SquareTerminalIcon from "@lucide/svelte/icons/square-terminal";
  import LayoutPanelTopIcon from "@lucide/svelte/icons/layout-panel-top";
  import XIcon from "@lucide/svelte/icons/x";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import Columns2Icon from "@lucide/svelte/icons/columns-2";
  import Rows2Icon from "@lucide/svelte/icons/rows-2";
  import Maximize2Icon from "@lucide/svelte/icons/maximize-2";
  import Minimize2Icon from "@lucide/svelte/icons/minimize-2";
  import CombineIcon from "@lucide/svelte/icons/combine";

  interface Props {
    pane: PaneLeaf;
    sessions: SessionSummary[];
    workspace: WorkspaceViewData;
    active: boolean;
    maximized: boolean;
    topLeft?: boolean;
    topRight?: boolean;
    topRow?: boolean;
    preset?: WorkbenchPreset | null;
    attentionCount?: number;
    onactivate: (key: string) => void;
    onclose: (key: string) => void;
    onpin: (key: string) => void;
    onsplitafter: (key: string) => void;
    onsplitdown: (key: string) => void;
    onmaximize: () => void;
    onjoin: () => void;
    onnewterminal: () => void;
    onpreset?: (preset: WorkbenchPreset) => void;
    onopenpalette?: () => void;
    canJoin: boolean;
  }

  let {
    pane,
    sessions,
    workspace,
    active,
    maximized,
    topLeft = false,
    topRight = false,
    topRow = false,
    preset = null,
    attentionCount = 0,
    onactivate,
    onclose,
    onpin,
    onsplitafter,
    onsplitdown,
    onmaximize,
    onjoin,
    onnewterminal,
    onpreset,
    onopenpalette,
    canJoin,
  }: Props = $props();

  let presetOpen = $state(false);

  function labelOf(tab: WorkbenchTab): string {
    switch (tab.kind) {
      case "chat":
        return (
          sessions.find((session) => session.session_id === tab.sessionId)?.title ??
          m.workbench_open_session()
        );
      case "file":
        return basename(tab.path) || tab.path;
      case "diff":
        return tab.path === null ? m.dock_changes_title() : basename(tab.path);
      case "terminal":
        return `${m.dock_terminal_title()} ${tab.seq}`;
      case "welcome":
        return m.workbench_tab_welcome();
    }
  }

  function iconOf(tab: WorkbenchTab) {
    switch (tab.kind) {
      case "chat":
        return MessageSquareIcon;
      case "file":
        return FileCodeIcon;
      case "diff":
        return GitCompareIcon;
      case "terminal":
        return SquareTerminalIcon;
      case "welcome":
        return LayoutPanelTopIcon;
    }
  }

  function titleOf(tab: WorkbenchTab): string {
    const label = tab.kind === "file" ? tab.path : labelOf(tab);
    return isPreviewable(tab) && tab.preview ? `${label} — ${m.workbench_preview_hint()}` : label;
  }

  function handleKeydown(event: KeyboardEvent, index: number): void {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const offset = event.key === "ArrowRight" ? 1 : -1;
    const nextIndex = (index + offset + pane.tabs.length) % pane.tabs.length;
    const next = pane.tabs[nextIndex];
    if (next === undefined) return;
    onactivate(next.key);
    requestAnimationFrame(() => {
      document.getElementById(`workbench-tab-${pane.id}-${nextIndex}`)?.focus();
    });
  }

  function startDrag(event: DragEvent, tab: WorkbenchTab): void {
    if (tab.kind === "welcome" || event.dataTransfer === null) return;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData(
      "application/x-fxg-workbench-tab",
      JSON.stringify({ paneId: pane.id, key: tab.key }),
    );
    event.dataTransfer.setData("text/plain", labelOf(tab));
  }
</script>

<div
  class={cn(
    "border-border bg-card/30 flex h-9 shrink-0 items-stretch border-b transition-colors",
    active ? "border-t-signal border-t" : "border-t-transparent border-t",
    topRow && "wco-titlebar wco-workbench-top",
    topLeft && "wco-workbench-topleft",
    topRight && "wco-workbench-topright",
  )}
  role="tablist"
  aria-label={m.workbench_workspace()}
>
  {#if topLeft}
    <!-- Keep the workspace identity visible even while the sidebar is open;
         hiding it left the restored layout without an obvious cause. -->
    <div class="border-border flex min-w-0 shrink-0 items-center gap-1 border-r px-1.5">
      {#if layoutState.sidebarCollapsed}
        <button
          type="button"
          class="hover:bg-accent text-muted-foreground hover:text-foreground relative flex size-6 shrink-0 items-center justify-center rounded-sm transition-colors"
          onclick={() => layoutState.toggleSidebar()}
          title={m.shell_show_sidebar()}
          aria-label={m.shell_show_sidebar()}
        >
          <PanelLeftOpenIcon class="size-3.5" />
          {#if attentionCount > 0}
            <span
              class="bg-destructive text-destructive-foreground absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full px-1 text-[9px] leading-none font-bold"
            >
              {attentionCount > 99 ? "99+" : attentionCount}
            </span>
          {/if}
        </button>
      {/if}
      <WorkspaceSwitcher
        current={{ nodeId: workspace.nodeId, localPath: workspace.localPath }}
        variant="compact"
        class="max-w-[9rem] xl:max-w-[12rem]"
      />
    </div>
  {/if}

  <div class="scrollbar-thin flex min-w-0 flex-1 items-stretch overflow-x-auto">
    {#each pane.tabs as tab, index (tab.key)}
      {@const Icon = iconOf(tab)}
      {@const selected = pane.activeKey === tab.key}
      {@const preview = isPreviewable(tab) && tab.preview}
      <div
        role="presentation"
        class={cn(
          "group flex min-w-0 shrink-0 items-stretch border-b",
          selected ? "border-signal" : "border-transparent",
        )}
        draggable={tab.kind !== "welcome"}
        ondragstart={(event) => startDrag(event, tab)}
      >
        <button
          id={`workbench-tab-${pane.id}-${index}`}
          type="button"
          role="tab"
          aria-selected={selected}
          tabindex={selected ? 0 : -1}
          class={cn(
            "text-muted-foreground hover:text-foreground flex min-w-0 max-w-[18rem] items-center gap-1.5 px-2.5 text-[12px] transition-colors",
            selected ? "text-foreground font-semibold" : "hover:bg-accent/40",
          )}
          title={titleOf(tab)}
          onclick={() => onactivate(tab.key)}
          ondblclick={() => onpin(tab.key)}
          onkeydown={(event) => handleKeydown(event, index)}
          onmousedown={(event) => {
            if (event.button === 1) event.preventDefault();
          }}
          onauxclick={(event) => {
            if (event.button !== 1 || tab.kind === "welcome") return;
            event.preventDefault();
            event.stopPropagation();
            onclose(tab.key);
          }}
        >
          <Icon class="size-3.5 shrink-0" />
          <span class={cn("truncate", preview && "italic")}>
            {labelOf(tab)}
          </span>
        </button>
        {#if tab.kind !== "welcome"}
          <button
            type="button"
            class="text-muted-foreground hover:bg-accent hover:text-foreground flex w-6 shrink-0 items-center justify-center opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
            title={m.workbench_close_tab()}
            aria-label={m.workbench_close_tab()}
            onclick={() => onclose(tab.key)}
          >
            <XIcon class="size-3.5" />
          </button>
        {/if}
      </div>
    {/each}
  </div>

  <div class="border-border flex shrink-0 items-center gap-0.5 border-l px-1">
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 items-center justify-center rounded-sm transition-colors"
      title={m.workbench_new_terminal()}
      aria-label={m.workbench_new_terminal()}
      onclick={onnewterminal}
    >
      <PlusIcon class="size-3.5" />
    </button>
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground hidden size-6 items-center justify-center rounded-sm transition-colors sm:flex"
      title={m.workbench_split_right()}
      aria-label={m.workbench_split_right()}
      onclick={() => onsplitafter(pane.activeKey ?? "")}
    >
      <Columns2Icon class="size-3.5" />
    </button>
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground hidden size-6 items-center justify-center rounded-sm transition-colors sm:flex"
      title={m.workbench_split_down()}
      aria-label={m.workbench_split_down()}
      onclick={() => onsplitdown(pane.activeKey ?? "")}
    >
      <Rows2Icon class="size-3.5" />
    </button>
    {#if canJoin}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground hidden size-6 items-center justify-center rounded-sm transition-colors sm:flex"
        title={m.workbench_join_pane()}
        aria-label={m.workbench_join_pane()}
        onclick={onjoin}
      >
        <CombineIcon class="size-3.5" />
      </button>
    {/if}
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 items-center justify-center rounded-sm transition-colors"
      title={maximized ? m.workbench_restore_pane() : m.workbench_maximize_pane()}
      aria-label={maximized ? m.workbench_restore_pane() : m.workbench_maximize_pane()}
      aria-pressed={maximized}
      onclick={onmaximize}
    >
      {#if maximized}
        <Minimize2Icon class="size-3.5" />
      {:else}
        <Maximize2Icon class="size-3.5" />
      {/if}
    </button>
  </div>

  {#if topRight}
    <div class="border-border flex shrink-0 items-center gap-0.5 border-l px-1">
      {#if layoutState.sidebarCollapsed}
        <ProblemBadge class="h-6 min-w-6 px-1.5" />
      {/if}
      {#if onpreset}
        <Popover.Root bind:open={presetOpen}>
          <Popover.Trigger>
            {#snippet child({ props })}
              <button
                {...props}
                type="button"
                class={cn(
                  "text-muted-foreground hover:bg-accent hover:text-foreground flex h-6 items-center gap-1 rounded-sm px-1.5 text-[11px] font-medium transition-colors",
                  presetOpen && "bg-accent text-foreground",
                )}
                title={preset
                  ? `${m.workbench_presets()}: ${presetLabel(preset)}`
                  : m.workbench_presets()}
                aria-label={m.workbench_presets()}
              >
                <LayoutGridIcon class="size-3.5" />
                {#if preset}
                  <span class="hidden xl:inline">{presetLabel(preset)}</span>
                {/if}
              </button>
            {/snippet}
          </Popover.Trigger>
          <Popover.Content align="end" class="w-40 p-1">
            <div class="flex flex-col gap-0.5" role="menu" aria-label={m.workbench_presets()}>
              {#each PRESET_ORDER as candidate (candidate)}
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={preset === candidate}
                  class={cn(
                    "flex items-center justify-between gap-2 rounded-sm px-2 py-1.5 text-left text-[12px] transition-colors",
                    preset === candidate
                      ? "bg-selection text-foreground font-semibold"
                      : "text-muted-foreground hover:bg-accent hover:text-foreground",
                  )}
                  onclick={() => {
                    presetOpen = false;
                    onpreset(candidate);
                  }}
                >
                  <span>{presetLabel(candidate)}</span>
                  {#if preset === candidate}
                    <CheckIcon class="text-signal size-3.5 shrink-0" />
                  {/if}
                </button>
              {/each}
            </div>
          </Popover.Content>
        </Popover.Root>
      {/if}
      {#if onopenpalette}
        <button
          type="button"
          class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 items-center justify-center rounded-sm transition-colors"
          onclick={onopenpalette}
          title={m.workbench_command_palette()}
          aria-label={m.workbench_command_palette()}
        >
          <SearchIcon class="size-3.5" />
        </button>
      {/if}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 items-center justify-center rounded-sm transition-colors"
        onclick={workspace.onNewSession}
        title={m.shell_new_session()}
        aria-label={m.shell_new_session()}
      >
        <MessageSquarePlusIcon class="size-3.5" />
      </button>
    </div>
  {/if}
</div>
