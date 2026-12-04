<script lang="ts">
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { cn } from "#lib/utils.ts";
  import { workspaceRoute } from "#lib/workbench/route.ts";
  import { workspaceLabel, type WorkspaceEntry } from "#lib/workbench/workspaces.ts";
  import CheckIcon from "@lucide/svelte/icons/check";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";

  interface Props {
    entry: WorkspaceEntry;
    active?: boolean;
    /** Show the project name as a secondary line (flat overview rows). */
    showProject?: boolean;
    onNavigate?: () => void;
  }

  let { entry, active = false, showProject = true, onNavigate }: Props = $props();

  const node = $derived(sync.nodes.find((candidate) => candidate.node_id === entry.nodeId) ?? null);
  const availability = $derived(getNodeAvailability(node, sync.wsConnected, sync.wsReconnecting));
  const label = $derived(workspaceLabel(entry));
  const attentionCount = $derived(entry.waitingCount + entry.errorCount);
  const sessionCount = $derived(entry.sessions.length);
</script>

<a
  href={workspaceRoute(entry.projectId, entry.nodeId, entry.localPath)}
  onclick={onNavigate}
  aria-current={active ? "page" : undefined}
  title={entry.localPath}
  class={cn(
    "group flex min-w-0 items-center gap-1.5 rounded-md border px-2 py-1 text-left transition-colors",
    active
      ? "border-signal/40 bg-selection text-foreground"
      : "border-transparent text-foreground/85 hover:bg-accent/50 hover:text-foreground",
  )}
>
  <span class="text-muted-foreground shrink-0">
    {#if entry.isWorktree}
      <GitBranchIcon class="size-3" />
    {:else}
      <FolderGit2Icon class="size-3" />
    {/if}
  </span>

  <span class="flex min-w-0 flex-1 items-baseline gap-1.5">
    <span class="truncate text-[12px] font-medium">{label}</span>
    {#if entry.pathExists === false}
      <span class="text-danger shrink-0 text-[10px]">{m.projects_path_missing()}</span>
    {/if}
    {#if showProject}
      <span class="text-muted-foreground truncate text-[10px]">{entry.projectName}</span>
    {/if}
    <span class="text-muted-foreground flex min-w-0 items-center gap-1 truncate text-[10px]">
      {#if !availability.isAvailable}
        <span class={cn("size-1.5 shrink-0 rounded-full", availability.dotColorClass)}></span>
      {/if}
      <span class="truncate">{node?.name ?? entry.nodeId}</span>
    </span>
  </span>

  <span class="text-muted-foreground flex shrink-0 items-center gap-1.5 text-[10px]">
    {#if entry.runningCount > 0}
      <span
        class="text-signal flex items-center gap-0.5"
        title={m.shell_has_running_sessions()}
        aria-label={m.shell_has_running_sessions()}
      >
        <span class="bg-signal size-1.5 rounded-full"></span>
        {entry.runningCount}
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
