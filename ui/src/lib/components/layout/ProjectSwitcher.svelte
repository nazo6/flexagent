<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import ProjectRow from "./ProjectRow.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import {
    buildProjectRows,
    buildWorkspaceEntries,
    projectSessionCounts,
  } from "#lib/workbench/workspaces.ts";
  import ChevronsUpDownIcon from "@lucide/svelte/icons/chevrons-up-down";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";

  interface Props {
    currentProjectId: string | null;
    variant?: "sidebar" | "compact";
    class?: string;
    onNavigate?: () => void;
  }

  let {
    currentProjectId,
    variant = "sidebar",
    class: className = "",
    onNavigate,
  }: Props = $props();

  let open = $state(false);
  let query = $state("");

  // A filter should not silently persist into the next open.
  $effect(() => {
    if (!open) query = "";
  });

  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const rows = $derived(
    buildProjectRows(sync.projects, entries, projectSessionCounts(sync.projects)),
  );
  const currentRow = $derived(rows.find((row) => row.projectId === currentProjectId) ?? null);
  const otherRows = $derived(rows.filter((row) => row.projectId !== currentProjectId));
  const otherRunningCount = $derived(otherRows.reduce((total, row) => total + row.runningCount, 0));
  const otherAttentionCount = $derived(
    otherRows.reduce((total, row) => total + row.waitingCount + row.errorCount, 0),
  );

  const filteredRows = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (needle === "") return rows;
    return rows.filter((row) => row.projectName.toLowerCase().includes(needle));
  });

  const heading = $derived(currentRow?.projectName ?? m.shell_projects());
  const subheading = $derived(
    currentRow === null
      ? m.shell_project_count({ count: rows.length })
      : currentRow.workspaceCount === 0
        ? m.shell_no_workspaces()
        : m.shell_project_meta({
            machines: currentRow.machineCount,
            workspaces: currentRow.workspaceCount,
          }),
  );

  function close(): void {
    open = false;
    onNavigate?.();
  }

  function newSession(): void {
    open = false;
    sessionLauncher.launch(currentProjectId === null ? {} : { project: currentProjectId });
  }
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}
      <button
        {...props}
        type="button"
        class={cn(
          variant === "compact"
            ? "hover:bg-accent text-foreground flex h-6 min-w-0 max-w-[14rem] items-center gap-1 rounded-sm px-1.5 text-left transition-colors"
            : "border-border bg-chip hover:bg-accent/50 flex w-full min-w-0 items-center gap-1.5 rounded-md border px-2 py-1 text-left transition-colors",
          open && "bg-accent/50",
          className,
        )}
        title={m.shell_switch_project()}
        aria-label={m.shell_switch_project()}
      >
        <FolderGit2Icon class="text-muted-foreground size-3.5 shrink-0" />
        {#if variant === "compact"}
          <span class="truncate text-[12px] font-medium">{heading}</span>
        {:else}
          <span class="flex min-w-0 flex-1 flex-col">
            <span class="flex min-w-0 items-baseline gap-1.5">
              <span class="truncate text-[12px] font-semibold">{heading}</span>
              {#if currentRow?.isLocal}
                <span
                  class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase"
                >
                  {m.projects_identity_local()}
                </span>
              {/if}
            </span>
            <span class="text-muted-foreground min-w-0 truncate text-[10px]">
              {subheading}
            </span>
          </span>
        {/if}
        {#if otherRunningCount > 0}
          <span
            class="text-signal flex shrink-0 items-center gap-0.5 text-[10px] font-medium tabular-nums"
            title={m.shell_other_projects_running({ count: otherRunningCount })}
            aria-label={m.shell_other_projects_running({ count: otherRunningCount })}
          >
            <span class="bg-signal size-1.5 rounded-full"></span>
            {otherRunningCount}
          </span>
        {/if}
        {#if otherAttentionCount > 0}
          <span
            class="bg-warn/15 text-warn shrink-0 rounded px-1 py-0.5 text-[10px] leading-none font-semibold tabular-nums"
            title={m.shell_other_projects_attention({ count: otherAttentionCount })}
            aria-label={m.shell_other_projects_attention({ count: otherAttentionCount })}
          >
            {otherAttentionCount}
          </span>
        {/if}
        <ChevronsUpDownIcon class="text-muted-foreground size-3 shrink-0" />
      </button>
    {/snippet}
  </Popover.Trigger>

  <Popover.Content
    align="start"
    class="w-[min(23rem,calc(100vw-1.5rem))] gap-0 overflow-hidden p-0"
  >
    <div class="border-b p-1.5">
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

    <div class="scrollbar-thin max-h-[min(60vh,28rem)] overflow-y-auto p-1">
      {#if filteredRows.length === 0}
        <p class="text-muted-foreground px-2 py-3 text-center text-[12px]">
          {query.trim() === "" ? m.shell_no_projects_yet() : m.shell_no_matching_results()}
        </p>
      {:else}
        <div class="flex flex-col gap-0.5">
          {#each filteredRows as row (row.projectId)}
            <ProjectRow {row} active={row.projectId === currentProjectId} onNavigate={close} />
          {/each}
        </div>
      {/if}
    </div>

    <div class="border-border flex items-center gap-1 border-t p-1">
      <button
        type="button"
        class="hover:bg-accent hover:text-foreground text-foreground flex min-w-0 flex-1 items-center gap-1.5 rounded-md px-2 py-1 text-left text-[12px] font-medium transition-colors"
        onclick={newSession}
      >
        <PlusIcon class="size-3.5 shrink-0" />
        <span class="truncate">{m.shell_new_session()}</span>
      </button>
      <a
        href="/projects"
        onclick={close}
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex shrink-0 items-center gap-1.5 rounded-md px-2 py-1 text-[12px] transition-colors"
      >
        <SettingsIcon class="size-3.5" />
        {m.shell_manage_projects()}
      </a>
    </div>
  </Popover.Content>
</Popover.Root>
