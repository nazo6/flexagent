<script lang="ts">
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import { projectRoute, workspaceRoute } from "#lib/workbench/route.ts";
  import type { ProjectRowModel } from "#lib/workbench/workspaces.ts";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";
  import PlayIcon from "@lucide/svelte/icons/play";

  interface Props {
    row: ProjectRowModel;
    active?: boolean;
    /** Show the machine / workspace summary under the project name. */
    showMeta?: boolean;
    onNavigate?: () => void;
  }

  let { row, active = false, showMeta = true, onNavigate }: Props = $props();

  const attentionCount = $derived(row.waitingCount + row.errorCount);
  const resume = $derived(row.lastWorkspace);
  const resumeHref = $derived(
    resume === null ? null : workspaceRoute(row.projectId, resume.nodeId, resume.localPath),
  );
  const meta = $derived(
    row.workspaceCount === 0
      ? m.shell_no_workspaces()
      : m.shell_project_meta({ machines: row.machineCount, workspaces: row.workspaceCount }),
  );
</script>

<div
  class={cn(
    "group flex items-center gap-0.5 rounded-md border transition-colors",
    active ? "border-signal/40 bg-selection" : "border-transparent hover:bg-accent/50",
  )}
>
  <a
    href={projectRoute(row.projectId)}
    onclick={onNavigate}
    aria-current={active ? "page" : undefined}
    class="flex min-w-0 flex-1 items-center gap-1.5 rounded-md px-1.5 py-1 text-left"
  >
    <FolderGit2Icon class="text-muted-foreground size-3.5 shrink-0" />

    <span class="flex min-w-0 flex-1 flex-col">
      <span class="flex min-w-0 items-center gap-1.5 leading-tight">
        <span class="truncate text-[12px] font-semibold">{row.projectName}</span>
        {#if row.isLocal}
          <span class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase">
            {m.projects_identity_local()}
          </span>
        {/if}
      </span>
      {#if showMeta}
        <span
          class="text-muted-foreground flex min-w-0 items-center gap-1 text-[10px] leading-tight"
        >
          <span class="truncate">{meta}</span>
        </span>
      {/if}
    </span>

    <span class="text-muted-foreground flex shrink-0 items-center gap-1.5 text-[10px]">
      {#if row.runningCount > 0}
        <span
          class="text-signal flex items-center gap-0.5"
          title={m.shell_has_running_sessions()}
          aria-label={m.shell_has_running_sessions()}
        >
          <span class="bg-signal size-1.5 rounded-full"></span>
          {row.runningCount}
        </span>
      {/if}
      {#if attentionCount > 0}
        <span
          class="bg-warn/15 text-warn rounded px-1 font-semibold"
          title={m.shell_needs_attention()}
          aria-label={m.shell_needs_attention()}
        >
          {attentionCount}
        </span>
      {:else if row.sessionCount > 0}
        <span class="flex items-center gap-0.5 tabular-nums" title={m.workbench_sessions()}>
          <MessageSquareIcon class="size-2.5 shrink-0" aria-hidden="true" />
          {row.sessionCount}
        </span>
      {/if}
      {#if row.latestUpdatedAt > 0}
        <span class="tabular-nums">
          {formatRelativeTimeCompact(row.latestUpdatedAt)}
        </span>
      {/if}
    </span>
  </a>

  {#if resumeHref !== null}
    <a
      href={resumeHref}
      onclick={onNavigate}
      class="text-muted-foreground hover:bg-accent hover:text-foreground mr-0.5 flex size-5 shrink-0 items-center justify-center rounded-md transition-colors"
      title={m.shell_resume_last_workspace()}
      aria-label={m.shell_resume_last_workspace()}
    >
      <PlayIcon class="size-3" />
    </a>
  {/if}
</div>
