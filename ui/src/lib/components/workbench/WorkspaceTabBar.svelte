<script lang="ts">
  import { basename } from "#lib/dock/paths.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import type { PaneLeaf, WorkbenchTab } from "#lib/workbench/types.ts";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import GitCompareIcon from "@lucide/svelte/icons/git-compare";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";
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
    active: boolean;
    maximized: boolean;
    onactivate: (key: string) => void;
    onclose: (key: string) => void;
    onpin: (key: string) => void;
    onsplitafter: (key: string) => void;
    onsplitdown: (key: string) => void;
    onmaximize: () => void;
    onjoin: () => void;
    onnewterminal: () => void;
    canJoin: boolean;
  }

  let {
    pane,
    sessions,
    active,
    maximized,
    onactivate,
    onclose,
    onpin,
    onsplitafter,
    onsplitdown,
    onmaximize,
    onjoin,
    onnewterminal,
    canJoin,
  }: Props = $props();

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
  )}
  role="tablist"
  aria-label={m.workbench_workspace()}
>
  <div class="scrollbar-thin flex min-w-0 flex-1 items-stretch overflow-x-auto">
    {#each pane.tabs as tab, index (tab.key)}
      {@const Icon = iconOf(tab)}
      {@const selected = pane.activeKey === tab.key}
      <div
        role="presentation"
        class="group flex min-w-0 shrink-0 items-stretch"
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
            "text-muted-foreground hover:text-foreground flex min-w-0 max-w-[18rem] items-center gap-1.5 border-b px-2.5 text-[12px] transition-colors",
            selected
              ? "border-signal text-foreground font-semibold"
              : "border-transparent hover:bg-accent/40",
          )}
          title={tab.kind === "file" ? tab.path : labelOf(tab)}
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
          <span class={cn("truncate", tab.kind === "file" && tab.preview && "italic")}>
            {labelOf(tab)}
          </span>
          {#if (tab.kind === "file" || tab.kind === "diff") && tab.preview}
            <span class="bg-muted-foreground/50 size-1.5 shrink-0 rounded-full" aria-hidden="true"
            ></span>
          {/if}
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
</div>
