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

  interface Props {
    pane: PaneLeaf;
    sessions: SessionSummary[];
    onactivate: (key: string) => void;
    onclose: (key: string) => void;
  }

  let { pane, sessions, onactivate, onclose }: Props = $props();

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
</script>

<div
  class="border-border bg-card/30 flex h-9 shrink-0 items-stretch overflow-x-auto border-b px-1"
  role="tablist"
  aria-label={m.workbench_workspace()}
>
  {#each pane.tabs as tab (tab.key)}
    {@const Icon = iconOf(tab)}
    {@const active = pane.activeKey === tab.key}
    <div class="group flex min-w-0 shrink-0 items-stretch">
      <button
        type="button"
        role="tab"
        aria-selected={active}
        class={cn(
          "text-muted-foreground hover:text-foreground flex min-w-0 max-w-[18rem] items-center gap-1.5 border-b px-2.5 text-[12px] transition-colors",
          active
            ? "border-signal text-foreground font-semibold"
            : "border-transparent hover:bg-accent/40",
        )}
        onclick={() => onactivate(tab.key)}
      >
        <Icon class="size-3.5 shrink-0" />
        <span class="truncate">{labelOf(tab)}</span>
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
