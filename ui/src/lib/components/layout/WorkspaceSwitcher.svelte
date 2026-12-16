<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import WorkspaceSwitchFlash from "#lib/components/workbench/WorkspaceSwitchFlash.svelte";
  import NodeStatusBadge from "#lib/components/NodeStatusBadge.svelte";
  import { copyPathWithToast } from "#lib/clipboard.ts";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { openNewSession } from "#lib/workbench/new-session-draft.ts";
  import { createWorkspaceSwitchFlash } from "#lib/workbench/switch-flash.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import { buildProjectHome } from "#lib/workbench/project-home.ts";
  import { projectRoute, workspaceRoute } from "#lib/workbench/route.ts";
  import { workspaceWorkbenchKey, type WorkbenchContext } from "#lib/workbench/types.ts";
  import {
    buildWorkspaceEntries,
    resolveCurrentProjectId,
    workspaceLabel,
  } from "#lib/workbench/workspaces.ts";
  import CheckIcon from "@lucide/svelte/icons/check";
  import ChevronsUpDownIcon from "@lucide/svelte/icons/chevrons-up-down";
  import CopyIcon from "@lucide/svelte/icons/copy";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";

  interface Props {
    current: WorkbenchContext;
    variant?: "sidebar" | "compact";
    class?: string;
    onNavigate?: () => void;
  }

  let { current, variant = "sidebar", class: className = "", onNavigate }: Props = $props();

  let open = $state(false);
  let query = $state("");
  const switchFlash = createWorkspaceSwitchFlash();

  // A filter should not silently persist into the next open.
  $effect(() => {
    if (!open) query = "";
  });

  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const currentKey = $derived(workspaceWorkbenchKey(current.nodeId, current.localPath));
  const currentEntry = $derived(entries.find((entry) => entry.key === currentKey) ?? null);
  const currentProjectId = $derived(resolveCurrentProjectId(current, null, entries, sync.sessions));
  const project = $derived(
    sync.projects.find((candidate) => candidate.project_id === currentProjectId) ?? null,
  );
  const data = $derived(
    project === null ? null : buildProjectHome(project, sync.sessions, sync.nodes),
  );
  const currentNode = $derived(sync.nodes.find((node) => node.node_id === current.nodeId) ?? null);
  const heading = $derived(
    currentEntry === null ? current.localPath : workspaceLabel(currentEntry),
  );
  const subheading = $derived(currentNode?.name ?? current.nodeId);
  const triggerTitle = $derived(
    currentEntry === null
      ? `${m.shell_switch_workspace()} — ${current.localPath}`
      : `${m.shell_switch_workspace()} — ${currentEntry.projectName} · ${heading} @ ${subheading}`,
  );

  const filteredWorkstreams = $derived.by(() => {
    if (data === null) return [];
    const needle = query.trim().toLowerCase();
    if (needle === "") return data.workstreams;
    return data.workstreams
      .map((workstream) => ({
        ...workstream,
        entries: workstream.entries.filter((entry) =>
          [
            workstream.label,
            entry.node.name,
            entry.localPath,
            entry.latestSession?.title ?? "",
          ].some((value) => value.toLowerCase().includes(needle)),
        ),
      }))
      .filter((workstream) => workstream.entries.length > 0);
  });

  function close(): void {
    open = false;
    onNavigate?.();
  }

  function newSession(): void {
    open = false;
    openNewSession(
      currentProjectId === null
        ? { node: current.nodeId, path: current.localPath }
        : { project: currentProjectId, node: current.nodeId, path: current.localPath },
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
          "relative isolate",
          variant === "compact"
            ? "border-border bg-chip/70 hover:bg-accent/50 text-foreground flex h-6 min-w-0 max-w-[16rem] items-center gap-1 rounded-md border px-1.5 text-left transition-colors"
            : "border-border bg-chip/70 hover:bg-accent/50 flex w-full min-w-0 items-center gap-1.5 rounded-md border px-2 py-1 text-left transition-colors",
          open && "bg-accent/50",
          className,
        )}
        title={triggerTitle}
        aria-label={m.shell_switch_workspace()}
      >
        <WorkspaceSwitchFlash flash={switchFlash} />
        <GitBranchIcon class="text-muted-foreground size-3 shrink-0" />
        {#if variant === "compact"}
          <span class="truncate text-[11px] font-semibold">{heading}</span>
          <span class="text-muted-foreground min-w-0 truncate font-mono text-[10px]">
            @ {subheading}
          </span>
        {:else}
          <span class="truncate text-[11px] font-semibold">{heading}</span>
          <span class="text-muted-foreground min-w-0 truncate text-[10px]">@ {subheading}</span>
        {/if}
        <ChevronsUpDownIcon class="text-muted-foreground ml-auto size-3 shrink-0" />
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
          placeholder={m.shell_search_project_workspaces()}
          aria-label={m.shell_search_project_workspaces()}
          class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-7 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
        />
      </div>
    </div>

    <div class="scrollbar-thin max-h-[min(60vh,28rem)] overflow-y-auto p-1">
      {#if data === null}
        <p class="text-muted-foreground px-2 py-3 text-center text-[12px]">
          {m.shell_workspace_unlinked()}
        </p>
      {:else if filteredWorkstreams.length === 0}
        <p class="text-muted-foreground px-2 py-3 text-center text-[12px]">
          {query.trim() === "" ? m.shell_no_workspaces() : m.shell_no_matching_results()}
        </p>
      {:else}
        <div class="flex flex-col gap-1">
          {#each filteredWorkstreams as workstream (workstream.key)}
            <div class="flex flex-col gap-0.5">
              <div
                class="text-muted-foreground flex items-center gap-1 px-1.5 pt-1 text-[10px] font-semibold"
              >
                <GitBranchIcon class="size-3 shrink-0" />
                <span class="truncate">{workstream.label}</span>
                <span class="text-muted-foreground/70 ml-auto tabular-nums">
                  {workstream.entries.length}
                </span>
              </div>

              {#each workstream.entries as entry (entry.key)}
                {@const availability = getNodeAvailability(
                  sync.nodes.find((node) => node.node_id === entry.nodeId) ?? null,
                  sync.wsConnected,
                  sync.wsReconnecting,
                )}
                {@const active = entry.key === currentKey}
                {@const attentionCount = entry.waitingCount + entry.errorCount}
                <a
                  href={workspaceRoute(project?.project_id ?? "", entry.nodeId, entry.localPath)}
                  onclick={close}
                  aria-current={active ? "page" : undefined}
                  title={entry.localPath}
                  class={cn(
                    "flex min-w-0 items-center gap-1.5 rounded-md border px-1.5 py-1 text-left transition-colors",
                    active
                      ? "border-signal/40 bg-selection text-foreground"
                      : "border-transparent text-foreground/85 hover:bg-accent/50 hover:text-foreground",
                  )}
                >
                  <span class="text-muted-foreground flex w-3 shrink-0 items-center justify-center">
                    {#if entry.isWorktree}
                      <GitBranchIcon class="size-3" />
                    {:else}
                      <FolderGit2Icon class="size-3" />
                    {/if}
                  </span>

                  <span class="flex min-w-0 flex-1 flex-col">
                    <span class="flex min-w-0 items-center gap-1.5">
                      {#if !availability.isAvailable}
                        <span
                          class={cn("size-1.5 shrink-0 rounded-full", availability.dotColorClass)}
                        ></span>
                      {/if}
                      <span class="truncate text-[11px] font-medium">{entry.node.name}</span>
                      <span class="text-muted-foreground truncate font-mono text-[10px]">
                        {entry.localPath}
                      </span>
                    </span>
                  </span>

                  <span
                    class="text-muted-foreground flex shrink-0 items-center gap-1.5 text-[10px]"
                  >
                    {#if entry.runningCount > 0}
                      <span class="text-signal flex items-center gap-0.5">
                        <span class="bg-signal size-1.5 rounded-full"></span>
                        {entry.runningCount}
                      </span>
                    {/if}
                    {#if attentionCount > 0}
                      <span class="bg-warn/15 text-warn rounded px-1 font-semibold">
                        {attentionCount}
                      </span>
                    {:else if entry.sessionCount > 0}
                      <span class="tabular-nums">{entry.sessionCount}</span>
                    {/if}
                    {#if entry.latestUpdatedAt > 0}
                      <span class="tabular-nums">
                        {formatRelativeTimeCompact(entry.latestUpdatedAt)}
                      </span>
                    {/if}
                    {#if active}
                      <CheckIcon class="text-signal size-3" aria-hidden="true" />
                    {/if}
                  </span>
                </a>
              {/each}
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="border-border bg-card/40 flex flex-col gap-1 border-t px-2.5 py-1.5">
      <div class="flex items-center justify-between gap-2">
        <NodeStatusBadge node={currentNode} showNodeName />
        {#if currentEntry?.branch}
          <span class="text-muted-foreground flex min-w-0 items-center gap-1 font-mono text-[11px]">
            <GitBranchIcon class="size-3 shrink-0" />
            <span class="truncate">{currentEntry.branch}</span>
          </span>
        {/if}
      </div>
      <button
        type="button"
        class="text-muted-foreground hover:text-foreground flex min-w-0 items-center gap-1 text-left font-mono text-[11px] transition-colors"
        title={m.session_working_dir_copy_title({ path: current.localPath })}
        onclick={() => void copyPathWithToast(current.localPath)}
      >
        <span class="truncate">{current.localPath}</span>
        <CopyIcon class="size-3 shrink-0" />
      </button>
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
      {#if currentProjectId !== null}
        <a
          href={projectRoute(currentProjectId)}
          onclick={close}
          class="text-muted-foreground hover:bg-accent hover:text-foreground flex shrink-0 items-center gap-1.5 rounded-md px-2 py-1 text-[12px] transition-colors"
        >
          <FolderGit2Icon class="size-3.5" />
          {m.project_home_title()}
        </a>
      {/if}
    </div>
  </Popover.Content>
</Popover.Root>
