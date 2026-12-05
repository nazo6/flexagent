<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import { copyText } from "#lib/clipboard.ts";
  import NodeStatusBadge from "#lib/components/NodeStatusBadge.svelte";
  import ProjectWorkspaceGroup from "./ProjectWorkspaceGroup.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import type { WorkbenchContext } from "#lib/workbench/types.ts";
  import { workspaceWorkbenchKey } from "#lib/workbench/types.ts";
  import { projectRoute } from "#lib/workbench/route.ts";
  import {
    buildWorkspaceEntries,
    groupWorkspaceEntries,
    projectSessionCounts,
    workspaceLabel,
  } from "#lib/workbench/workspaces.ts";
  import { toast } from "svelte-sonner";
  import ChevronsUpDownIcon from "@lucide/svelte/icons/chevrons-up-down";
  import CopyIcon from "@lucide/svelte/icons/copy";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";

  interface Props {
    current: WorkbenchContext;
    variant?: "sidebar" | "compact";
    class?: string;
    onNavigate?: () => void;
  }

  let { current, variant = "sidebar", class: className = "", onNavigate }: Props = $props();

  let open = $state(false);
  let query = $state("");
  let expandedProjects = $state<Record<string, boolean>>({});

  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const currentKey = $derived(workspaceWorkbenchKey(current.nodeId, current.localPath));
  const currentEntry = $derived(entries.find((entry) => entry.key === currentKey) ?? null);
  const currentProjectId = $derived(
    currentEntry?.projectId ??
      sync.sessions.find(
        (session) => session.node_id === current.nodeId && session.local_path === current.localPath,
      )?.project_id ??
      null,
  );
  const currentNode = $derived(sync.nodes.find((node) => node.node_id === current.nodeId) ?? null);
  const otherProjectEntries = $derived(
    currentProjectId === null
      ? entries.filter((entry) => entry.key !== currentKey)
      : entries.filter((entry) => entry.projectId !== currentProjectId),
  );
  const otherRunningCount = $derived(
    otherProjectEntries.reduce((total, entry) => total + entry.runningCount, 0),
  );
  const otherAttentionCount = $derived(
    otherProjectEntries.reduce((total, entry) => total + entry.waitingCount + entry.errorCount, 0),
  );
  const heading = $derived(currentEntry?.projectName ?? m.workbench_workspace());
  const subheading = $derived(
    currentEntry !== null ? workspaceLabel(currentEntry) : current.localPath,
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
  const groups = $derived(
    groupWorkspaceEntries(filteredEntries, projectSessionCounts(sync.projects)),
  );
  const alignToggle = $derived(groups.some((group) => group.entries.length > 1));

  function isGroupExpanded(projectId: string): boolean {
    if (query.trim() !== "") return true;
    return expandedProjects[projectId] ?? projectId === currentProjectId;
  }

  function toggleGroup(projectId: string): void {
    expandedProjects[projectId] = !isGroupExpanded(projectId);
  }

  function close(): void {
    open = false;
    onNavigate?.();
  }

  function newSession(): void {
    open = false;
    sessionLauncher.launch({
      project: currentProjectId ?? undefined,
      node: current.nodeId,
      path: current.localPath,
    });
  }

  async function copyPath(): Promise<void> {
    try {
      await copyText(current.localPath);
      toast.success(m.session_working_dir_copied());
    } catch {
      toast.error(m.settings_copy_failed());
    }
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
          {#if currentEntry?.branch}
            <span class="text-muted-foreground hidden shrink-0 font-mono text-[11px] sm:inline">
              / {currentEntry.branch}
            </span>
          {/if}
        {:else}
          <span class="flex min-w-0 flex-1 items-baseline gap-1.5">
            <span class="truncate text-[12px] font-semibold">{heading}</span>
            {#if currentEntry?.projectIsLocal}
              <span class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase">
                {m.projects_identity_local()}
              </span>
            {/if}
            <span class="text-muted-foreground min-w-0 truncate text-[10px]">
              {currentNode === null ? subheading : `${subheading} · ${currentNode.name}`}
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
          placeholder={m.shell_search_workspaces()}
          aria-label={m.shell_search_workspaces()}
          class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-7 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
        />
      </div>
    </div>

    <div class="scrollbar-thin max-h-[min(60vh,28rem)] overflow-y-auto p-1">
      {#if groups.length === 0}
        <p class="text-muted-foreground px-2 py-3 text-center text-[12px]">
          {query.trim() === "" ? m.shell_no_workspaces() : m.shell_no_matching_results()}
        </p>
      {:else}
        <div class="flex flex-col gap-0.5">
          {#each groups as group (group.projectId)}
            <ProjectWorkspaceGroup
              {group}
              {currentKey}
              {currentProjectId}
              {alignToggle}
              expanded={isGroupExpanded(group.projectId)}
              onToggle={() => toggleGroup(group.projectId)}
              onNavigate={close}
            />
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
        onclick={() => void copyPath()}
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
