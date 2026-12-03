<script lang="ts">
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import NodeStatusBadge from "#lib/components/NodeStatusBadge.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import type { NodeSummary } from "#lib/generated/bindings.ts";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import MenuIcon from "@lucide/svelte/icons/menu";
  import PanelLeftOpenIcon from "@lucide/svelte/icons/panel-left-open";
  import PlusIcon from "@lucide/svelte/icons/plus";

  interface Props {
    projectName: string | null;
    localPath: string;
    branch: string | null;
    node: NodeSummary | null;
    onNewSession: () => void;
  }

  let { projectName, localPath, branch, node, onNewSession }: Props = $props();
</script>

<header
  class="wco-titlebar bg-card/85 border-border relative z-20 flex h-12 shrink-0 items-center gap-2 border-b px-3 backdrop-blur lg:px-4"
>
  <!-- The workbench route owns its chrome, so it carries the mobile drawer
       button and the collapsed-sidebar affordance instead of the shell bar. -->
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

  <NodeStatusBadge {node} showLabel={false} showNodeName class="hidden shrink-0 md:flex" />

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
