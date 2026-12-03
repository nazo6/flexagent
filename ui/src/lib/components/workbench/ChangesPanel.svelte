<script lang="ts">
  import GitStatusBadge from "#lib/components/dock/GitStatusBadge.svelte";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { ApiError } from "#lib/api/errors.ts";
  import { joinPath } from "#lib/dock/paths.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { buildTimelineItems } from "#lib/sync/reducer.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type {
    FileDiff,
    WorkspaceDiffResponse,
    WorkspaceGitFileStatus,
    WorkspaceGitStatusResponse,
  } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import { SvelteSet } from "svelte/reactivity";
  import { onDestroy } from "svelte";
  import ArrowDownToLineIcon from "@lucide/svelte/icons/arrow-down-to-line";
  import ArrowUpFromLineIcon from "@lucide/svelte/icons/arrow-up-from-line";
  import FileDiffIcon from "@lucide/svelte/icons/file-diff";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import { toast } from "svelte-sonner";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  type Scope = "session" | "uncommitted" | "branch_base";

  const ctx = $derived(workbench.context);
  const sessionId = $derived(workbench.chatSessionId);
  const timeline = $derived(sessionId === null ? null : sync.timelineFor(sessionId));
  const items = $derived.by(() => {
    if (sessionId === null || timeline === null) return [];
    return buildTimelineItems({
      sessionId,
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

  let scope = $state<Scope>("session");
  let status = $state<WorkspaceGitStatusResponse | null>(null);
  let branchDiff = $state<WorkspaceDiffResponse | null>(null);
  let statusLoading = $state(false);
  let branchLoading = $state(false);
  let statusError = $state<string | null>(null);
  let branchError = $state<string | null>(null);
  let refreshToken = $state(0);
  let statusGeneration = 0;
  let branchGeneration = 0;
  let commitMessage = $state("");
  let committing = $state(false);
  let syncAction = $state<"pull" | "push" | null>(null);

  const newRows = new SvelteSet<string>();
  const knownRows = new Set<string>();
  const rowTimers = new Map<string, ReturnType<typeof setTimeout>>();
  let rowsScope: Scope | null = null;
  let rowsInitialized = false;

  const sessionFiles = $derived.by(() => {
    const byPath = new Map<string, FileDiff>();
    for (const item of items) {
      if (item.kind === "tool" && item.diff !== null) {
        byPath.set(item.diff.path, item.diff);
      }
    }
    return [...byPath.values()];
  });

  $effect(() => {
    const currentScope = scope;
    const rows =
      currentScope === "session"
        ? sessionFiles.map((file) => `session:${file.path}`)
        : currentScope === "uncommitted"
          ? (status?.entries ?? []).map((entry) => `uncommitted:${entry.absolute_path}`)
          : (branchDiff?.files ?? []).map((file) => `branch:${file.path}`);

    if (currentScope !== rowsScope) {
      rowsScope = currentScope;
      knownRows.clear();
      newRows.clear();
      for (const timer of rowTimers.values()) clearTimeout(timer);
      rowTimers.clear();
      rowsInitialized = false;
    }
    if (rows.length === 0) return;
    if (!rowsInitialized) {
      for (const key of rows) knownRows.add(key);
      rowsInitialized = true;
      return;
    }
    for (const key of rows) {
      if (knownRows.has(key)) continue;
      knownRows.add(key);
      newRows.add(key);
      const timer = setTimeout(() => {
        newRows.delete(key);
        rowTimers.delete(key);
      }, 220);
      rowTimers.set(key, timer);
    }
  });

  onDestroy(() => {
    for (const timer of rowTimers.values()) clearTimeout(timer);
    rowTimers.clear();
  });

  const canCommit = $derived(
    scope === "uncommitted" &&
      status !== null &&
      status.is_repository &&
      status.entries.length > 0 &&
      commitMessage.trim() !== "" &&
      !committing,
  );

  const canSync = $derived(
    scope === "uncommitted" &&
      status !== null &&
      status.is_repository &&
      status.branch !== null &&
      syncAction === null,
  );

  const scopes: { value: Scope; label: string }[] = [
    { value: "session", label: m.dock_changes_scope_session() },
    { value: "uncommitted", label: m.dock_changes_scope_worktree() },
    { value: "branch_base", label: m.dock_changes_scope_branch() },
  ];

  const workspaceRoot = $derived(status?.root_path ?? ctx?.localPath ?? "");
  const statusByPath = $derived(
    new Map<string, WorkspaceGitFileStatus>(
      (status?.entries ?? []).map((entry) => [entry.absolute_path, entry.status]),
    ),
  );

  $effect(() => {
    const token = refreshToken;
    const changed = workbench.fileChangeVersion;
    void token;
    void changed;
    if (ctx !== null) void loadStatus();
  });

  $effect(() => {
    const current = scope;
    const token = refreshToken;
    void token;
    if (current !== "branch_base" || ctx === null) return;
    void loadBranchDiff();
  });

  async function loadStatus(): Promise<void> {
    const current = ctx;
    if (current === null) return;
    const token = ++statusGeneration;
    statusLoading = true;
    statusError = null;
    try {
      const next = await sync.connection.client.workspaceGitStatus(
        current.nodeId,
        current.localPath,
      );
      if (token !== statusGeneration) return;
      status = next;
    } catch (cause) {
      if (token !== statusGeneration) return;
      status = null;
      statusError = errorMessage(cause);
    } finally {
      if (token === statusGeneration) statusLoading = false;
    }
  }

  async function loadBranchDiff(): Promise<void> {
    const current = ctx;
    if (current === null) return;
    const token = ++branchGeneration;
    branchLoading = true;
    branchError = null;
    try {
      const next = await sync.connection.client.workspaceGitDiff(
        current.nodeId,
        current.localPath,
        { scope: "branch_base" },
      );
      if (token !== branchGeneration) return;
      branchDiff = next;
    } catch (cause) {
      if (token !== branchGeneration) return;
      branchDiff = null;
      branchError = errorMessage(cause);
    } finally {
      if (token === branchGeneration) branchLoading = false;
    }
  }

  function refresh(): void {
    refreshToken += 1;
  }

  function workspaceError(cause: unknown): string {
    if (cause instanceof ApiError && cause.info !== null) {
      if (cause.info.code === "GIT_FAILED" || cause.info.code === "INVALID_STATE") {
        return cause.info.message;
      }
    }
    return errorMessage(cause);
  }

  async function commit(): Promise<void> {
    if (!canCommit || ctx === null) return;
    committing = true;
    try {
      const result = await sync.connection.client.workspaceGitCommit(
        ctx.nodeId,
        ctx.localPath,
        commitMessage.trim(),
      );
      commitMessage = "";
      toast.success(m.dock_changes_commit_success({ commit: result.commit.slice(0, 8) }));
      refresh();
    } catch (cause) {
      toast.error(workspaceError(cause));
    } finally {
      committing = false;
    }
  }

  async function pull(): Promise<void> {
    if (!canSync || ctx === null) return;
    syncAction = "pull";
    try {
      const result = await sync.connection.client.workspaceGitPull(ctx.nodeId, ctx.localPath);
      toast.success(
        result.updated
          ? m.dock_changes_pull_updated({ commit: result.commit.slice(0, 8) })
          : m.dock_changes_pull_up_to_date(),
      );
    } catch (cause) {
      toast.error(workspaceError(cause));
    } finally {
      syncAction = null;
      refresh();
    }
  }

  async function push(): Promise<void> {
    if (!canSync || ctx === null) return;
    syncAction = "push";
    try {
      const result = await sync.connection.client.workspaceGitPush(ctx.nodeId, ctx.localPath);
      toast.success(
        result.upstream === null
          ? m.dock_changes_push_success_generic()
          : m.dock_changes_push_success({ upstream: result.upstream }),
      );
    } catch (cause) {
      toast.error(workspaceError(cause));
    } finally {
      syncAction = null;
      refresh();
    }
  }

  function openDiff(
    absolutePath: string,
    diffScope: "uncommitted" | "branch_base" = "uncommitted",
    preview = true,
  ): void {
    workbench.openFile(absolutePath, { mode: "diff", scope: diffScope, preview });
    onNavigate?.();
  }

  function sessionAbsolute(file: FileDiff): string {
    return joinPath(ctx?.localPath ?? "", file.path);
  }

  function branchAbsolute(file: FileDiff): string {
    return joinPath(workspaceRoot, file.path);
  }

  function openAll(): void {
    const diffScope =
      scope === "session" ? "session" : scope === "branch_base" ? "branch" : "worktree";
    workbench.openDiff(diffScope, { preview: false });
    onNavigate?.();
  }
</script>

<div class="flex h-full min-h-0 flex-col overflow-hidden">
  <div class="border-border flex h-9 shrink-0 items-center gap-1 border-b px-1.5">
    <div class="bg-muted flex min-w-0 items-center rounded-md p-0.5">
      {#each scopes as option (option.value)}
        <button
          type="button"
          class={cn(
            "truncate rounded-sm px-1.5 py-0.5 text-[11px] font-medium transition-colors",
            scope === option.value
              ? "bg-card text-foreground shadow-sm"
              : "text-muted-foreground hover:text-foreground",
          )}
          aria-pressed={scope === option.value}
          onclick={() => (scope = option.value)}
        >
          {option.label}
        </button>
      {/each}
    </div>
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 shrink-0 items-center justify-center rounded-sm transition-colors"
      title={m.workbench_open_diff_tab()}
      aria-label={m.workbench_open_diff_tab()}
      onclick={openAll}
    >
      <FileDiffIcon class="size-3.5" />
    </button>
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 shrink-0 items-center justify-center rounded-sm transition-colors"
      title={m.dock_files_refresh()}
      aria-label={m.dock_files_refresh()}
      onclick={refresh}
    >
      <RefreshCwIcon class="size-3.5" />
    </button>
  </div>

  {#if scope === "uncommitted" && status?.is_repository}
    <div
      class="border-border text-muted-foreground flex shrink-0 items-center gap-1 border-b px-2 py-1 font-mono text-[11px]"
    >
      {#if status.ahead > 0}
        <span title={m.dock_changes_ahead()}>↑{status.ahead}</span>
      {/if}
      {#if status.behind > 0}
        <span title={m.dock_changes_behind()}>↓{status.behind}</span>
      {/if}
      <button
        type="button"
        class="hover:bg-accent hover:text-foreground ml-auto flex size-6 items-center justify-center rounded-sm transition-colors disabled:opacity-50"
        title={m.dock_changes_pull_hint()}
        aria-label={m.dock_changes_pull()}
        disabled={!canSync}
        onclick={() => void pull()}
      >
        {#if syncAction === "pull"}
          <LoaderCircleIcon class="size-3.5 animate-spin" />
        {:else}
          <ArrowDownToLineIcon class="size-3.5" />
        {/if}
      </button>
      <button
        type="button"
        class="hover:bg-accent hover:text-foreground flex size-6 items-center justify-center rounded-sm transition-colors disabled:opacity-50"
        title={m.dock_changes_push_hint()}
        aria-label={m.dock_changes_push()}
        disabled={!canSync}
        onclick={() => void push()}
      >
        {#if syncAction === "push"}
          <LoaderCircleIcon class="size-3.5 animate-spin" />
        {:else}
          <ArrowUpFromLineIcon class="size-3.5" />
        {/if}
      </button>
    </div>
  {/if}

  <div class="app-scroll min-h-0 flex-1 overflow-y-auto p-1">
    {#if ctx === null}
      <p class="text-muted-foreground p-3 text-center text-[12px]">{m.workbench_no_workspace()}</p>
    {:else if scope === "session"}
      {#if sessionId === null}
        <p class="text-muted-foreground p-2 text-[12px]">{m.diff_session_empty()}</p>
      {:else if sessionFiles.length === 0}
        <p class="text-muted-foreground p-2 text-[12px]">{m.diff_session_empty()}</p>
      {:else}
        {#each sessionFiles as file (file.path)}
          {@const absolute = sessionAbsolute(file)}
          {@const badge = statusByPath.get(absolute)}
          <button
            type="button"
            class={cn(
              "hover:bg-accent/60 flex w-full items-center gap-1.5 rounded-sm px-1.5 py-1 text-left text-[12px]",
              newRows.has(`session:${file.path}`) && "motion-change-row",
            )}
            title={file.path}
            onclick={() => openDiff(absolute)}
            ondblclick={() => openDiff(absolute, "uncommitted", false)}
          >
            {#if badge !== undefined}
              <GitStatusBadge status={badge} />
            {:else}
              <span class="size-4 shrink-0"></span>
            {/if}
            <span class="min-w-0 flex-1 truncate font-mono">{file.path}</span>
            <span class="text-ok shrink-0 text-[11px]">+{file.additions}</span>
            <span class="text-danger shrink-0 text-[11px]">-{file.deletions}</span>
          </button>
        {/each}
      {/if}
    {:else if scope === "uncommitted"}
      {#if statusLoading && status === null}
        <div class="text-muted-foreground flex items-center justify-center gap-2 p-4 text-[12px]">
          <LoaderCircleIcon class="size-3.5 animate-spin" />
          {m.dock_changes_loading()}
        </div>
      {:else if statusError !== null}
        <p class="text-destructive p-2 text-[12px]">{statusError}</p>
      {:else if status === null}
        <p class="text-muted-foreground p-2 text-[12px]">{m.dock_changes_loading()}</p>
      {:else if !status.is_repository}
        <p class="text-muted-foreground p-2 text-[12px]">{m.dock_changes_not_repository()}</p>
      {:else if status.entries.length === 0}
        <p class="text-muted-foreground p-2 text-[12px]">{m.diff_no_changes()}</p>
      {:else}
        {#each status.entries as entry (entry.absolute_path)}
          <button
            type="button"
            class={cn(
              "hover:bg-accent/60 flex w-full items-center gap-1.5 rounded-sm px-1.5 py-1 text-left text-[12px]",
              newRows.has(`uncommitted:${entry.absolute_path}`) && "motion-change-row",
            )}
            title={entry.old_path === null ? entry.path : `${entry.old_path} → ${entry.path}`}
            onclick={() => openDiff(entry.absolute_path)}
            ondblclick={() => openDiff(entry.absolute_path, "uncommitted", false)}
          >
            <GitStatusBadge status={entry.status} />
            <span class="min-w-0 flex-1 truncate font-mono">{entry.path}</span>
          </button>
        {/each}
      {/if}
    {:else if branchLoading && branchDiff === null}
      <div class="text-muted-foreground flex items-center justify-center gap-2 p-4 text-[12px]">
        <LoaderCircleIcon class="size-3.5 animate-spin" />
        {m.dock_changes_loading()}
      </div>
    {:else if branchError !== null}
      <p class="text-destructive p-2 text-[12px]">{branchError}</p>
    {:else if branchDiff === null}
      <p class="text-muted-foreground p-2 text-[12px]">{m.dock_changes_loading()}</p>
    {:else if branchDiff.files.length === 0}
      <p class="text-muted-foreground p-2 text-[12px]">{m.diff_no_changes()}</p>
    {:else}
      {#each branchDiff.files as file (file.path)}
        {@const absolute = branchAbsolute(file)}
        <button
          type="button"
          class={cn(
            "hover:bg-accent/60 flex w-full items-center gap-1.5 rounded-sm px-1.5 py-1 text-left text-[12px]",
            newRows.has(`branch:${file.path}`) && "motion-change-row",
          )}
          title={file.path}
          onclick={() => openDiff(absolute, "branch_base")}
          ondblclick={() => openDiff(absolute, "branch_base", false)}
        >
          <span class="min-w-0 flex-1 truncate font-mono">{file.path}</span>
          <span class="text-ok shrink-0 text-[11px]">+{file.additions}</span>
          <span class="text-danger shrink-0 text-[11px]">-{file.deletions}</span>
        </button>
      {/each}
    {/if}
  </div>

  {#if scope === "uncommitted" && status?.is_repository && status.entries.length > 0}
    <form
      class="border-border flex shrink-0 items-center gap-1.5 border-t p-1.5"
      onsubmit={(event) => {
        event.preventDefault();
        void commit();
      }}
    >
      <input
        class="border-border bg-background focus-visible:ring-ring min-w-0 flex-1 rounded-md border px-2 py-1 text-[12px] outline-none focus-visible:ring-1"
        placeholder={m.dock_changes_commit_placeholder()}
        aria-label={m.dock_changes_commit_placeholder()}
        bind:value={commitMessage}
        disabled={committing}
      />
      <button
        type="submit"
        class="bg-primary text-primary-foreground hover:bg-primary/90 flex shrink-0 items-center gap-1 rounded-md px-2 py-1 text-[12px] font-medium transition-colors disabled:opacity-50"
        title={m.dock_changes_commit_hint()}
        disabled={!canCommit}
      >
        {#if committing}
          <LoaderCircleIcon class="size-3.5 animate-spin" />
        {/if}
        {m.dock_changes_commit_button()}
      </button>
    </form>
  {/if}
</div>
