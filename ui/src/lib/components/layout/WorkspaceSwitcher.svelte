<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import WorkspaceRow from "./WorkspaceRow.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import type { WorkbenchContext } from "#lib/workbench/types.ts";
  import { workspaceWorkbenchKey } from "#lib/workbench/types.ts";
  import {
    buildWorkspaceEntries,
    groupWorkspaceEntries,
    workspaceLabel,
  } from "#lib/workbench/workspaces.ts";
  import ChevronsUpDownIcon from "@lucide/svelte/icons/chevrons-up-down";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";

  interface Props {
    current: WorkbenchContext | null;
    onNavigate?: () => void;
  }

  let { current, onNavigate }: Props = $props();

  let open = $state(false);
  let query = $state("");

  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const currentKey = $derived(
    current === null ? null : workspaceWorkbenchKey(current.nodeId, current.localPath),
  );
  const currentEntry = $derived(entries.find((entry) => entry.key === currentKey) ?? null);
  const currentNode = $derived(
    current === null ? null : (sync.nodes.find((node) => node.node_id === current.nodeId) ?? null),
  );
  const heading = $derived(
    currentEntry === null
      ? current === null
        ? m.shell_all_workspaces()
        : m.workbench_workspace()
      : currentEntry.projectName,
  );
  const subheading = $derived(
    currentEntry !== null
      ? workspaceLabel(currentEntry)
      : current === null
        ? m.shell_switch_workspace()
        : current.localPath,
  );

  const filteredEntries = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (needle === "") return entries;
    return entries.filter((entry) => {
      const nodeName =
        sync.nodes.find((node) => node.node_id === entry.nodeId)?.name ?? entry.nodeId;
      return [entry.projectName, entry.branch ?? "", entry.localPath, nodeName].some((value) =>
        value.toLowerCase().includes(needle),
      );
    });
  });
  const groups = $derived(groupWorkspaceEntries(filteredEntries));

  function close(): void {
    open = false;
    onNavigate?.();
  }

  function newSession(): void {
    open = false;
    sessionLauncher.launch(
      current === null
        ? {}
        : { project: currentEntry?.projectId, node: current.nodeId, path: current.localPath },
    );
  }
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}
      <button
        {...props}
        type="button"
        class={cn(
          "border-border bg-chip hover:bg-accent/50 flex w-full min-w-0 items-center gap-2 rounded-md border px-2 py-1.5 text-left transition-colors",
          open && "bg-accent/50",
        )}
        title={m.shell_switch_workspace()}
        aria-label={m.shell_switch_workspace()}
      >
        <span class="text-muted-foreground flex size-6 shrink-0 items-center justify-center">
          <FolderGit2Icon class="size-4" />
        </span>
        <span class="flex min-w-0 flex-1 flex-col">
          <span class="flex min-w-0 items-center gap-1">
            <span class="truncate text-[12px] font-semibold">{heading}</span>
            {#if currentEntry?.projectIsLocal}
              <span class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase">
                {m.projects_identity_local()}
              </span>
            {/if}
          </span>
          <span class="text-muted-foreground flex min-w-0 items-center gap-1 text-[10px]">
            <span class="truncate">{subheading}</span>
            {#if currentNode !== null}
              <span class="shrink-0">·</span>
              <span class="truncate">{currentNode.name}</span>
            {/if}
          </span>
        </span>
        <ChevronsUpDownIcon class="text-muted-foreground size-3.5 shrink-0" />
      </button>
    {/snippet}
  </Popover.Trigger>

  <Popover.Content
    align="start"
    class="w-[min(23rem,calc(100vw-1.5rem))] gap-0 overflow-hidden p-0"
  >
    <div class="border-b p-2">
      <div class="relative flex items-center">
        <SearchIcon class="text-muted-foreground pointer-events-none absolute left-2 size-3.5" />
        <input
          type="search"
          bind:value={query}
          placeholder={m.shell_search_workspaces()}
          aria-label={m.shell_search_workspaces()}
          class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-8 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
        />
      </div>
    </div>

    <div class="scrollbar-thin max-h-[min(60vh,28rem)] overflow-y-auto p-1.5">
      {#if groups.length === 0}
        <p class="text-muted-foreground px-2 py-4 text-center text-[12px]">
          {query.trim() === "" ? m.shell_no_workspaces() : m.shell_no_matching_results()}
        </p>
      {:else}
        {#each groups as group (group.projectId)}
          <div class="mb-1.5 flex flex-col">
            <div class="flex items-center gap-1.5 px-1.5 py-1">
              <span
                class="min-w-0 flex-1 truncate text-[10px] font-semibold tracking-wide text-muted-foreground uppercase"
              >
                {group.projectName}
              </span>
              {#if group.isLocal}
                <span
                  class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase"
                >
                  {m.projects_identity_local()}
                </span>
              {/if}
              {#if group.entries.reduce((total, entry) => total + entry.runningCount, 0) > 0}
                <span class="text-signal flex shrink-0 items-center gap-0.5 text-[10px]">
                  <span class="bg-signal size-1.5 rounded-full"></span>
                  {group.entries.reduce((total, entry) => total + entry.runningCount, 0)}
                </span>
              {/if}
              {#if group.entries.reduce((total, entry) => total + entry.waitingCount + entry.errorCount, 0) > 0}
                <span
                  class="bg-warn/15 text-warn shrink-0 rounded px-1 text-[9px] font-semibold tabular-nums"
                >
                  {group.entries.reduce(
                    (total, entry) => total + entry.waitingCount + entry.errorCount,
                    0,
                  )}
                </span>
              {/if}
              <span class="text-muted-foreground/70 shrink-0 text-[10px] tabular-nums">
                {group.entries.length}
              </span>
            </div>
            <div class="flex flex-col gap-0.5">
              {#each group.entries as entry (entry.key)}
                <WorkspaceRow
                  {entry}
                  active={entry.key === currentKey}
                  showProject={false}
                  onNavigate={close}
                />
              {/each}
            </div>
          </div>
        {/each}
      {/if}
    </div>

    <div class="border-border flex items-center gap-1 border-t p-1.5">
      <button
        type="button"
        class="hover:bg-accent hover:text-foreground text-foreground flex min-w-0 flex-1 items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-[12px] font-medium transition-colors"
        onclick={newSession}
      >
        <PlusIcon class="size-3.5 shrink-0" />
        <span class="truncate">{m.shell_new_session()}</span>
      </button>
      <a
        href="/projects"
        onclick={close}
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex shrink-0 items-center gap-1.5 rounded-md px-2 py-1.5 text-[12px] transition-colors"
      >
        <SettingsIcon class="size-3.5" />
        {m.shell_manage_projects()}
      </a>
    </div>
  </Popover.Content>
</Popover.Root>
