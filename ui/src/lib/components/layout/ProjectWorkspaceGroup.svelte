<script lang="ts">
  import WorkspaceRow from "./WorkspaceRow.svelte";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { shortId } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import { workspaceRoute } from "#lib/workbench/route.ts";
  import { workspaceLabel, type WorkspaceProjectGroup } from "#lib/workbench/workspaces.ts";
  import CheckIcon from "@lucide/svelte/icons/check";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import ChevronRightIcon from "@lucide/svelte/icons/chevron-right";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";

  interface Props {
    group: WorkspaceProjectGroup;
    currentKey?: string | null;
    currentProjectId?: string | null;
    expanded?: boolean;
    /** Reserve the toggle gutter so single-workspace projects align with expandable ones. */
    alignToggle?: boolean;
    onToggle?: () => void;
    onNavigate?: () => void;
  }

  let {
    group,
    currentKey = null,
    currentProjectId = null,
    expanded = false,
    alignToggle = false,
    onToggle,
    onNavigate,
  }: Props = $props();

  const entries = $derived(group.entries);
  const hasMultiple = $derived(entries.length > 1);
  const showGroupSummary = $derived(!hasMultiple || !expanded);
  const isActiveProject = $derived(
    currentProjectId !== null && group.projectId === currentProjectId,
  );
  const highlightGroup = $derived(isActiveProject && showGroupSummary);
  const primaryEntry = $derived(
    (isActiveProject ? entries.find((entry) => entry.key === currentKey) : undefined) ??
      entries[0] ??
      null,
  );

  const runningCount = $derived(entries.reduce((total, entry) => total + entry.runningCount, 0));
  const attentionCount = $derived(
    entries.reduce((total, entry) => total + entry.waitingCount + entry.errorCount, 0),
  );
  const sessionCount = $derived(entries.reduce((total, entry) => total + entry.sessions.length, 0));
  const latestUpdatedAt = $derived(
    entries.reduce((latest, entry) => Math.max(latest, entry.latestUpdatedAt), 0),
  );

  const nodeInfos = $derived.by(() => {
    const seen = new Set<string>();
    const list: { nodeId: string; name: string; available: boolean; dotColorClass: string }[] = [];
    for (const entry of entries) {
      if (seen.has(entry.nodeId)) continue;
      seen.add(entry.nodeId);
      const node = sync.nodes.find((candidate) => candidate.node_id === entry.nodeId) ?? null;
      const availability = getNodeAvailability(node, sync.wsConnected, sync.wsReconnecting);
      list.push({
        nodeId: entry.nodeId,
        name: node?.name ?? shortId(entry.nodeId),
        available: availability.isAvailable,
        dotColorClass: availability.dotColorClass,
      });
    }
    return list;
  });

  const unavailableNode = $derived(nodeInfos.find((info) => !info.available) ?? null);

  const subtitle = $derived.by(() => {
    if (entries.length === 0) return "";
    if (entries.length === 1) {
      const only = entries[0];
      return `${workspaceLabel(only)} · ${nodeInfos[0]?.name ?? shortId(only.nodeId)}`;
    }
    if (nodeInfos.length > 1) {
      const names = nodeInfos.map((info) => info.name).join(", ");
      return entries.length > nodeInfos.length ? `${names} (${entries.length})` : names;
    }
    return `${nodeInfos[0]?.name ?? ""} (${entries.length})`;
  });
</script>

{#if primaryEntry !== null}
  <div class="flex flex-col">
    <div class="flex items-center gap-0.5">
      {#if hasMultiple && onToggle}
        <button
          type="button"
          class="text-muted-foreground hover:bg-accent/50 hover:text-foreground flex size-5 shrink-0 items-center justify-center rounded-md transition-colors"
          aria-expanded={expanded}
          aria-label={m.shell_toggle_project_workspaces()}
          title={m.shell_toggle_project_workspaces()}
          onclick={onToggle}
        >
          {#if expanded}
            <ChevronDownIcon class="size-3.5" />
          {:else}
            <ChevronRightIcon class="size-3.5" />
          {/if}
        </button>
      {:else if alignToggle}
        <span class="w-5 shrink-0" aria-hidden="true"></span>
      {/if}

      <a
        href={workspaceRoute(primaryEntry.nodeId, primaryEntry.localPath)}
        onclick={onNavigate}
        aria-current={highlightGroup ? "page" : undefined}
        title={primaryEntry.localPath}
        class={cn(
          "group flex min-w-0 flex-1 items-center gap-1.5 rounded-md border px-1.5 py-1 text-left transition-colors",
          highlightGroup
            ? "border-signal/40 bg-selection text-foreground"
            : "border-transparent text-foreground/85 hover:bg-accent/50 hover:text-foreground",
        )}
      >
        <FolderGit2Icon class="text-muted-foreground size-3.5 shrink-0" />

        <span class="flex min-w-0 flex-1 flex-col">
          <span class="flex min-w-0 items-center gap-1.5 leading-tight">
            <span class="truncate text-[12px] font-semibold">{group.projectName}</span>
            {#if group.isLocal}
              <span class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase">
                {m.projects_identity_local()}
              </span>
            {/if}
          </span>
          {#if showGroupSummary}
            <span
              class="text-muted-foreground flex min-w-0 items-center gap-1 text-[10px] leading-tight"
            >
              {#if unavailableNode !== null}
                <span class={cn("size-1.5 shrink-0 rounded-full", unavailableNode.dotColorClass)}
                ></span>
              {/if}
              <span class="truncate">{subtitle}</span>
            </span>
          {/if}
        </span>

        {#if showGroupSummary}
          <span class="text-muted-foreground flex shrink-0 items-center gap-1.5 text-[10px]">
            {#if runningCount > 0}
              <span
                class="text-signal flex items-center gap-0.5"
                title={m.shell_has_running_sessions()}
                aria-label={m.shell_has_running_sessions()}
              >
                <span class="bg-signal size-1.5 rounded-full"></span>
                {runningCount}
              </span>
            {/if}
            {#if attentionCount > 0}
              <span
                class="bg-warn/15 text-warn flex items-center gap-0.5 rounded px-1 font-semibold"
                title={m.shell_needs_attention()}
                aria-label={m.shell_needs_attention()}
              >
                {attentionCount}
              </span>
            {:else if sessionCount > 0}
              <span class="flex items-center gap-0.5 tabular-nums" title={m.workbench_sessions()}>
                <MessageSquareIcon class="size-2.5 shrink-0" aria-hidden="true" />
                {sessionCount}
              </span>
            {/if}
            {#if latestUpdatedAt > 0}
              <span class="tabular-nums">
                {formatRelativeTimeCompact(latestUpdatedAt)}
              </span>
            {/if}
            {#if isActiveProject}
              <CheckIcon class="text-signal size-3" aria-hidden="true" />
            {/if}
          </span>
        {/if}
      </a>
    </div>

    {#if hasMultiple && expanded}
      <div class="border-border mt-0.5 ml-2.5 flex flex-col gap-0.5 border-l pl-2">
        {#each entries as entry (entry.key)}
          <WorkspaceRow
            {entry}
            active={entry.key === currentKey}
            showProject={false}
            {onNavigate}
          />
        {/each}
      </div>
    {/if}
  </div>
{/if}
