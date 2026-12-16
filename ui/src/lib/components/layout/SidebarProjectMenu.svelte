<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { projectRoute } from "#lib/workbench/route.ts";
  import { sessionCountLabel } from "#lib/workbench/labels.ts";
  import type { ProjectRowModel } from "#lib/workbench/workspaces.ts";
  import { cn } from "#lib/utils.ts";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import LayoutGridIcon from "@lucide/svelte/icons/layout-grid";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";

  interface Props {
    projectId: string | null;
    rows: ProjectRowModel[];
    onSelect: (projectId: string) => void;
    onNavigate?: () => void;
  }

  let { projectId, rows, onSelect, onNavigate }: Props = $props();

  let open = $state(false);
  let query = $state("");

  // A filter should not silently persist into the next open.
  $effect(() => {
    if (!open) query = "";
  });

  const currentRow = $derived(rows.find((row) => row.projectId === projectId) ?? null);
  const heading = $derived(currentRow?.projectName ?? m.shell_projects());
  const filteredRows = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (needle === "") return rows;
    return rows.filter((row) => row.projectName.toLowerCase().includes(needle));
  });

  function metaLine(row: ProjectRowModel): string {
    const base = m.shell_project_meta({
      machines: row.machineCount,
      workspaces: row.workspaceCount,
    });
    return `${base} · ${sessionCountLabel(row.sessionCount)}`;
  }

  function select(projectIdToSelect: string): void {
    onSelect(projectIdToSelect);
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
          "text-foreground hover:bg-accent/50 flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5 text-left transition-colors",
          open && "bg-accent/50",
        )}
        title={m.shell_switch_project()}
        aria-label={m.shell_switch_project()}
      >
        <FolderGit2Icon class="text-muted-foreground size-3.5 shrink-0" />
        <span class="max-w-[9.5rem] truncate text-[11.5px] font-semibold">{heading}</span>
        <ChevronDownIcon class="text-muted-foreground size-3 shrink-0" />
      </button>
    {/snippet}
  </Popover.Trigger>

  <Popover.Content
    align="start"
    class="w-[min(21rem,calc(100vw-1.5rem))] gap-0 overflow-hidden p-0"
  >
    <div class="border-b border-border p-1.5">
      <div class="relative flex items-center">
        <SearchIcon class="text-muted-foreground pointer-events-none absolute left-2 size-3.5" />
        <input
          type="search"
          bind:value={query}
          placeholder={m.shell_search_projects()}
          aria-label={m.shell_search_projects()}
          class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-7 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
        />
      </div>
    </div>

    <div class="scrollbar-thin max-h-[min(60vh,24rem)] overflow-y-auto p-1">
      {#if filteredRows.length === 0}
        <p class="text-muted-foreground px-2 py-3 text-center text-[12px]">
          {query.trim() === "" ? m.shell_no_projects_yet() : m.shell_no_matching_results()}
        </p>
      {:else}
        <div class="flex flex-col gap-0.5">
          {#each filteredRows as row (row.projectId)}
            {@const attentionCount = row.waitingCount + row.errorCount}
            {@const active = row.projectId === projectId}
            <button
              type="button"
              aria-current={active ? "true" : undefined}
              class={cn(
                "flex w-full min-w-0 items-start gap-2 rounded-md border px-2 py-1.5 text-left transition-colors",
                active ? "border-signal/40 bg-selection" : "border-transparent hover:bg-accent/50",
              )}
              onclick={() => select(row.projectId)}
            >
              <FolderGit2Icon class="text-muted-foreground mt-0.5 size-3.5 shrink-0" />
              <span class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="flex min-w-0 items-center gap-1.5">
                  <span class="truncate text-[12px] font-semibold">{row.projectName}</span>
                  {#if row.isLocal}
                    <span
                      class="text-warn shrink-0 text-[9px] font-semibold tracking-wide uppercase"
                    >
                      {m.projects_identity_local()}
                    </span>
                  {/if}
                </span>
                <span class="text-muted-foreground truncate text-[10px] leading-tight">
                  {metaLine(row)}
                </span>
              </span>
              <span class="text-muted-foreground flex shrink-0 flex-col items-end gap-1">
                <span class="flex items-center gap-1 text-[10px]">
                  {#if row.runningCount > 0}
                    <span
                      class="text-signal flex items-center gap-0.5 tabular-nums"
                      title={m.shell_has_running_sessions()}
                    >
                      <span class="bg-signal size-1.5 rounded-full"></span>
                      {row.runningCount}
                    </span>
                  {/if}
                  {#if attentionCount > 0}
                    <span
                      class="bg-warn/15 text-warn rounded px-1 font-semibold tabular-nums"
                      title={m.shell_needs_attention()}
                    >
                      {attentionCount}
                    </span>
                  {/if}
                </span>
                {#if row.latestUpdatedAt > 0}
                  <span class="text-[9.5px] tabular-nums">
                    {formatRelativeTimeCompact(row.latestUpdatedAt)}
                  </span>
                {/if}
              </span>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <div class="flex flex-col gap-0.5 border-t border-border p-1">
      {#if projectId !== null}
        <a
          href={projectRoute(projectId)}
          onclick={() => {
            open = false;
            onNavigate?.();
          }}
          class="text-muted-foreground hover:bg-accent hover:text-foreground flex items-center gap-2 rounded-md px-2 py-1.5 text-[11.5px] font-medium transition-colors"
        >
          <LayoutGridIcon class="size-3.5 shrink-0" />
          <span class="truncate">{m.shell_project_overview()}</span>
        </a>
      {/if}
      <a
        href="/projects"
        onclick={() => {
          open = false;
          onNavigate?.();
        }}
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex items-center gap-2 rounded-md px-2 py-1.5 text-[11.5px] font-medium transition-colors"
      >
        <SettingsIcon class="size-3.5 shrink-0" />
        <span class="truncate">{m.shell_manage_projects()}</span>
      </a>
    </div>
  </Popover.Content>
</Popover.Root>
