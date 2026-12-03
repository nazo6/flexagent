<script lang="ts">
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import NodeStatusBadge from "#lib/components/NodeStatusBadge.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import { PRESET_ORDER } from "#lib/workbench/presets.ts";
  import { presetLabel } from "#lib/workbench/labels.ts";
  import type { NodeSummary } from "#lib/generated/bindings.ts";
  import type { WorkbenchPreset } from "#lib/workbench/types.ts";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import MenuIcon from "@lucide/svelte/icons/menu";
  import PanelLeftOpenIcon from "@lucide/svelte/icons/panel-left-open";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SquareTerminalIcon from "@lucide/svelte/icons/square-terminal";

  interface Props {
    projectName: string | null;
    localPath: string;
    branch: string | null;
    node: NodeSummary | null;
    preset: WorkbenchPreset | null;
    onPreset: (preset: WorkbenchPreset) => void;
    onNewTerminal: () => void;
    onNewSession: () => void;
    onOpenPalette?: () => void;
  }

  let {
    projectName,
    localPath,
    branch,
    node,
    preset,
    onPreset,
    onNewTerminal,
    onNewSession,
    onOpenPalette,
  }: Props = $props();
</script>

<header
  class="wco-titlebar bg-card/85 border-border relative z-20 flex h-12 shrink-0 items-center gap-2 border-b px-3 backdrop-blur lg:px-4"
>
  <button
    type="button"
    class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border lg:hidden"
    onclick={() => layoutState.setMobileDrawer(true)}
    title={m.shell_open_menu()}
    aria-label={m.shell_open_menu()}
  >
    <MenuIcon class="size-4" />
  </button>

  {#if layoutState.sidebarCollapsed}
    <button
      type="button"
      class="hover:bg-accent text-muted-foreground hover:text-foreground hidden size-7 shrink-0 items-center justify-center rounded-md border lg:flex"
      onclick={() => layoutState.toggleSidebar()}
      title={m.shell_show_sidebar()}
      aria-label={m.shell_show_sidebar()}
    >
      <PanelLeftOpenIcon class="size-4" />
    </button>
  {/if}

  <div class="flex min-w-0 flex-1 items-center gap-2">
    <FolderGit2Icon class="text-muted-foreground size-4 shrink-0" />
    <div class="min-w-0">
      <div class="truncate text-[14px] font-semibold tracking-tight">
        {projectName ?? m.workbench_workspace()}
      </div>
      <div class="text-muted-foreground truncate font-mono text-[11px]">{localPath}</div>
    </div>
    {#if branch}
      <Badge variant="outline" class="hidden shrink-0 gap-1 font-mono text-[11px] sm:flex">
        <GitBranchIcon class="size-3" />
        {branch}
      </Badge>
    {/if}
  </div>

  <div
    class="border-border hidden shrink-0 items-center rounded-md border p-0.5 md:flex"
    role="group"
    aria-label={m.workbench_presets()}
  >
    {#each PRESET_ORDER as candidate (candidate)}
      <button
        type="button"
        class={cn(
          "rounded-sm px-1.5 py-0.5 text-[11px] font-medium transition-colors",
          preset === candidate
            ? "bg-selection text-foreground"
            : "text-muted-foreground hover:bg-accent hover:text-foreground",
        )}
        aria-pressed={preset === candidate}
        title={presetLabel(candidate)}
        onclick={() => onPreset(candidate)}
      >
        {presetLabel(candidate)}
      </button>
    {/each}
  </div>

  <NodeStatusBadge {node} showLabel={false} showNodeName class="hidden shrink-0 lg:flex" />

  {#if onOpenPalette}
    <button
      type="button"
      class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border"
      onclick={onOpenPalette}
      title={m.workbench_command_palette()}
      aria-label={m.workbench_command_palette()}
    >
      <SearchIcon class="size-4" />
    </button>
  {/if}

  <button
    type="button"
    class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border"
    onclick={onNewTerminal}
    title={m.workbench_new_terminal()}
    aria-label={m.workbench_new_terminal()}
  >
    <SquareTerminalIcon class="size-4" />
  </button>

  <Button
    variant="outline"
    size="icon-sm"
    class="shrink-0 sm:hidden"
    onclick={onNewSession}
    title={m.shell_new_session()}
    aria-label={m.shell_new_session()}
  >
    <PlusIcon class="size-4" />
  </Button>
  <Button
    variant="outline"
    size="sm"
    class="hidden shrink-0 gap-1.5 sm:inline-flex"
    onclick={onNewSession}
  >
    <PlusIcon class="size-3.5" />
    {m.shell_new_session()}
  </Button>
</header>
