<script lang="ts">
  import DiffViewer from "#lib/components/diff/DiffViewer.svelte";
  import GitStatusBadge from "#lib/components/dock/GitStatusBadge.svelte";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { joinPath } from "#lib/dock/paths.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { buildTimelineItems } from "#lib/sync/reducer.ts";
  import type {
    FileDiff,
    WorkspaceDiffResponse,
    WorkspaceGitStatusResponse,
  } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import type { DiffTab, WorkbenchContext } from "#lib/workbench/types.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";

  interface Props {
    ctx: WorkbenchContext;
    tab: DiffTab;
  }

  let { ctx, tab }: Props = $props();

  const timeline = $derived(tab.sessionId === null ? null : sync.timelineFor(tab.sessionId));
  const items = $derived.by(() => {
    if (tab.sessionId === null || timeline === null) return [];
    return buildTimelineItems({
      sessionId: tab.sessionId,
      events: timeline.events,
      messageDeltas: timeline.messageDeltas,
      thoughtDeltas: timeline.thoughtDeltas,
      subagentByMessage: timeline.subagentByMessage,
      subagentByThought: timeline.subagentByThought,
      toolProgress: timeline.toolProgress,
      terminalDeltas: timeline.terminalDeltas,
      thoughtTimes: timeline.thoughtTimes,
      streamKeys: timeline.streamKeys,
      pendingPrompts: sync.pendingPrompts,
    });
  });

  $effect(() => {
    const id = tab.sessionId;
    if (id === null) return;
    void sync.loadSessionEvents(id).catch(() => {
      /* The sync store reports failures through the problem banner. */
    });
  });

  let worktreeDiff = $state<WorkspaceDiffResponse | null>(null);
  let status = $state<WorkspaceGitStatusResponse | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let selectedPath = $state<string | null>(null);
  let initializedFor = $state<string | null>(null);
  /** Drops responses from a superseded refresh or scope change. */
  let generation = 0;

  const sessionFiles = $derived.by(() => {
    const byPath = new Map<string, FileDiff>();
    for (const item of items) {
      if (item.kind === "tool" && item.diff !== null) {
        byPath.set(item.diff.path, item.diff);
      }
    }
    return [...byPath.values()];
  });

  const files = $derived(tab.scope === "session" ? sessionFiles : (worktreeDiff?.files ?? []));
  const selected = $derived(
    files.find((file) => file.path === selectedPath) ?? files.at(0) ?? null,
  );
  const statusByPath = $derived(
    new Map((status?.entries ?? []).map((entry) => [entry.absolute_path, entry.status])),
  );
  const scopeLabel = $derived(
    tab.scope === "session"
      ? m.dock_changes_scope_session()
      : tab.scope === "branch"
        ? m.dock_changes_scope_branch()
        : m.dock_changes_scope_worktree(),
  );

  async function load(): Promise<void> {
    if (tab.scope === "session") return;
    const token = ++generation;
    loading = true;
    error = null;
    try {
      const [diff, gitStatus] = await Promise.all([
        sync.connection.client.workspaceGitDiff(ctx.nodeId, ctx.localPath, {
          scope: tab.scope === "branch" ? "branch_base" : "uncommitted",
        }),
        sync.connection.client.workspaceGitStatus(ctx.nodeId, ctx.localPath),
      ]);
      if (token !== generation) return;
      worktreeDiff = diff;
      status = gitStatus;
      if (selectedPath !== null && !diff.files.some((file) => file.path === selectedPath)) {
        selectedPath = null;
      }
    } catch (cause) {
      if (token !== generation) return;
      worktreeDiff = null;
      status = null;
      error = errorMessage(cause);
    } finally {
      if (token === generation) loading = false;
    }
  }

  $effect(() => {
    const key = `${tab.scope}:${tab.path ?? ""}`;
    if (initializedFor === key) return;
    initializedFor = key;
    selectedPath = tab.path;
  });

  let refreshToken = $state(0);
  $effect(() => {
    const token = refreshToken;
    void token;
    void load();
  });

  function absolute(file: FileDiff): string {
    return joinPath(ctx.localPath, file.path);
  }

  function refresh(): void {
    refreshToken += 1;
  }
</script>

<div class="border-border bg-card/30 flex h-9 shrink-0 items-center gap-2 border-b px-2">
  <span class="text-[12px] font-semibold">{scopeLabel}</span>
  <span class="text-muted-foreground text-[11px]">{files.length}</span>
  <button
    type="button"
    class="text-muted-foreground hover:bg-accent hover:text-foreground ml-auto flex size-7 shrink-0 items-center justify-center rounded-md transition-colors disabled:opacity-50"
    title={m.dock_files_refresh()}
    aria-label={m.dock_files_refresh()}
    disabled={loading || tab.scope === "session"}
    onclick={refresh}
  >
    {#if loading}
      <LoaderCircleIcon class="size-3.5 animate-spin" />
    {:else}
      <RefreshCwIcon class="size-3.5" />
    {/if}
  </button>
</div>

{#if error !== null}
  <p class="text-destructive p-3 text-[12px]">{error}</p>
{:else if loading && worktreeDiff === null}
  <div class="text-muted-foreground flex flex-1 items-center justify-center gap-2 text-[12px]">
    <LoaderCircleIcon class="size-3.5 animate-spin" />
    {m.diff_loading()}
  </div>
{:else if files.length === 0}
  <p class="text-muted-foreground flex flex-1 items-center justify-center p-4 text-[12px]">
    {tab.scope === "session" ? m.diff_session_empty() : m.diff_no_changes()}
  </p>
{:else}
  <div
    class="grid min-h-0 flex-1 grid-cols-1 overflow-hidden lg:grid-cols-[minmax(12rem,18rem)_minmax(0,1fr)]"
  >
    <ul
      class="border-border scrollbar-thin min-h-0 list-none overflow-y-auto border-b p-1 lg:border-r lg:border-b-0"
    >
      {#each files as file (file.path)}
        {@const badge = statusByPath.get(absolute(file))}
        <li>
          <button
            type="button"
            class={cn(
              "flex w-full items-center gap-1.5 rounded-sm px-1.5 py-1 text-left text-[12px]",
              selected?.path === file.path
                ? "bg-selection text-foreground"
                : "hover:bg-accent/60 text-muted-foreground hover:text-foreground",
            )}
            title={file.path}
            onclick={() => (selectedPath = file.path)}
          >
            {#if badge !== undefined}
              <GitStatusBadge status={badge} />
            {/if}
            <span class="min-w-0 flex-1 truncate font-mono">{file.path}</span>
            <span class="text-ok shrink-0 text-[11px]">+{file.additions}</span>
            <span class="text-danger shrink-0 text-[11px]">-{file.deletions}</span>
          </button>
        </li>
      {/each}
    </ul>

    <div class="app-scroll min-h-0 overflow-y-auto p-2">
      {#if selected !== null}
        <DiffViewer file={selected} />
      {:else}
        <p class="text-muted-foreground p-4 text-center text-[12px]">{m.diff_select_file()}</p>
      {/if}
    </div>
  </div>
{/if}
