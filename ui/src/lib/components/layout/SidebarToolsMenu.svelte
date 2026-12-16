<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { WORKSPACE_TOOLS, type WorkspaceToolPanelId } from "#lib/workbench/sidebar-tools.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import HammerIcon from "@lucide/svelte/icons/hammer";

  interface Props {
    disabled?: boolean;
  }

  let { disabled = false }: Props = $props();

  let open = $state(false);

  function openPanel(id: WorkspaceToolPanelId): void {
    workbench.setSidebarPanel(id);
    open = false;
  }
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}
      <button
        {...props}
        type="button"
        {disabled}
        class={cn(
          "border-border bg-chip/70 text-muted-foreground hover:bg-accent/50 hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border transition-colors disabled:opacity-40",
          open && "bg-accent/50 text-foreground",
        )}
        title={m.shell_workspace_tools()}
        aria-label={m.shell_workspace_tools()}
      >
        <HammerIcon class="size-3.5" />
      </button>
    {/snippet}
  </Popover.Trigger>
  <Popover.Content align="end" class="w-44 gap-0 p-1">
    <div
      class="text-muted-foreground px-2 pt-1 pb-1.5 text-[10px] font-semibold tracking-wide uppercase"
    >
      {m.shell_workspace_tools()}
    </div>
    {#each WORKSPACE_TOOLS as item (item.id)}
      {@const Icon = item.icon}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[12px] transition-colors"
        onclick={() => openPanel(item.id)}
      >
        <Icon class="size-3.5 shrink-0" />
        <span class="truncate">{item.label()}</span>
      </button>
    {/each}
  </Popover.Content>
</Popover.Root>
