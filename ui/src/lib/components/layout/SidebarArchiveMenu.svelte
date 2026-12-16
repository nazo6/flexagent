<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import type { SidebarArchiveState } from "#lib/workbench/session-sections.ts";
  import { cn } from "#lib/utils.ts";
  import CheckIcon from "@lucide/svelte/icons/check";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";

  interface Props {
    value: SidebarArchiveState;
    onchange: (value: SidebarArchiveState) => void;
  }

  let { value, onchange }: Props = $props();

  let open = $state(false);

  const OPTIONS: { id: SidebarArchiveState; label: () => string }[] = [
    { id: "active", label: () => m.shell_tab_active() },
    { id: "archived", label: () => m.shell_tab_archived() },
    { id: "all", label: () => m.shell_tab_all() },
  ];

  const currentLabel = $derived(
    OPTIONS.find((option) => option.id === value)?.label() ?? m.shell_tab_active(),
  );

  function select(next: SidebarArchiveState): void {
    onchange(next);
    open = false;
  }
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}
      <button
        {...props}
        type="button"
        class={cn(
          "text-muted-foreground hover:bg-accent/50 hover:text-foreground inline-flex h-5 shrink-0 items-center gap-0.5 rounded px-1 text-[10px] font-semibold transition-colors",
          open && "bg-accent/50 text-foreground",
        )}
        title={m.shell_archive_filter()}
        aria-label={m.shell_archive_filter()}
      >
        <span>{currentLabel}</span>
        <ChevronDownIcon class="size-3 shrink-0" />
      </button>
    {/snippet}
  </Popover.Trigger>
  <Popover.Content align="end" class="w-36 gap-0 p-1">
    {#each OPTIONS as option (option.id)}
      <button
        type="button"
        role="menuitemradio"
        aria-checked={value === option.id}
        class={cn(
          "flex w-full items-center justify-between gap-2 rounded-sm px-2 py-1.5 text-left text-[12px] transition-colors",
          value === option.id
            ? "bg-selection text-foreground font-semibold"
            : "text-muted-foreground hover:bg-accent hover:text-foreground",
        )}
        onclick={() => select(option.id)}
      >
        <span>{option.label()}</span>
        {#if value === option.id}
          <CheckIcon class="text-signal size-3.5 shrink-0" />
        {/if}
      </button>
    {/each}
  </Popover.Content>
</Popover.Root>
