<script lang="ts">
  import WorkspaceWelcome from "./WorkspaceWelcome.svelte";
  import SessionStatusBadge from "#lib/components/SessionStatusBadge.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import type { NodeSummary, SessionSummary } from "#lib/generated/bindings.ts";
  import { formatRelativeTime } from "#lib/format.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SquareTerminalIcon from "@lucide/svelte/icons/square-terminal";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";

  interface Props {
    projectName: string | null;
    projectId: string | null;
    nodeId: string;
    localPath: string;
    branch: string | null;
    node: NodeSummary | null;
    sessions: SessionSummary[];
    /** The whole workbench is one empty pane: use the full landing view. */
    full: boolean;
    onNewSession: () => void;
    onOpenSession: (sessionId: string) => void;
  }

  let {
    projectName,
    projectId,
    nodeId,
    localPath,
    branch,
    node,
    sessions,
    full,
    onNewSession,
    onOpenSession,
  }: Props = $props();

  function showPanel(panel: "files" | "changes" | "code-search"): void {
    workbench.setSidebarPanel(panel);
    if (layoutState.sidebarCollapsed) layoutState.setSidebarCollapsed(false);
  }
</script>

{#if full}
  <WorkspaceWelcome
    {projectName}
    {projectId}
    {nodeId}
    {localPath}
    {branch}
    {node}
    {sessions}
    {onNewSession}
    {onOpenSession}
  />
{:else}
  <div class="app-scroll-centered flex h-full overflow-y-auto">
    <div class="mx-auto flex w-full max-w-md flex-col gap-4 px-5 py-8">
      <div class="flex flex-col gap-1">
        <p class="text-muted-foreground text-[11px] font-semibold tracking-[0.14em] uppercase">
          {m.workbench_empty_pane()}
        </p>
        <p class="text-muted-foreground text-[12px]">{m.workbench_empty_pane_hint()}</p>
      </div>

      <div class="flex flex-wrap gap-1.5">
        <button
          type="button"
          class="border-border hover:bg-accent flex items-center gap-1.5 rounded-md border px-2 py-1 text-[12px] transition-colors"
          onclick={onNewSession}
        >
          <PlusIcon class="size-3.5" />
          {m.shell_new_session()}
        </button>
        <button
          type="button"
          class="border-border hover:bg-accent flex items-center gap-1.5 rounded-md border px-2 py-1 text-[12px] transition-colors"
          onclick={() => showPanel("files")}
        >
          <FolderTreeIcon class="size-3.5" />
          {m.dock_files_title()}
        </button>
        <button
          type="button"
          class="border-border hover:bg-accent flex items-center gap-1.5 rounded-md border px-2 py-1 text-[12px] transition-colors"
          onclick={() => showPanel("changes")}
        >
          <FileCodeIcon class="size-3.5" />
          {m.dock_changes_title()}
        </button>
        <button
          type="button"
          class="border-border hover:bg-accent flex items-center gap-1.5 rounded-md border px-2 py-1 text-[12px] transition-colors"
          onclick={() => workbench.openNewTerminal()}
        >
          <SquareTerminalIcon class="size-3.5" />
          {m.workbench_new_terminal()}
        </button>
      </div>

      {#if sessions.length > 0}
        <section class="flex flex-col gap-1.5">
          <h2 class="text-[11px] font-semibold">{m.workbench_sessions()}</h2>
          <ul class="border-border overflow-hidden rounded-lg border">
            {#each sessions.slice(0, 6) as session, index (session.session_id)}
              <li class:border-b={index < Math.min(sessions.length, 6) - 1} class="border-border">
                <button
                  type="button"
                  class="hover:bg-accent/40 flex w-full items-center gap-2 px-2 py-1.5 text-left transition-colors"
                  onclick={() => onOpenSession(session.session_id)}
                >
                  <MessageSquareIcon class="text-muted-foreground size-3.5 shrink-0" />
                  <span class="min-w-0 flex-1 truncate text-[12px]">{session.title}</span>
                  <SessionStatusBadge status={session.status} />
                  <span class="text-muted-foreground shrink-0 text-[10px]">
                    {formatRelativeTime(session.updated_at)}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  </div>
{/if}
