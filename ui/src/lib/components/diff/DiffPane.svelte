<script lang="ts">
  import DiffViewer from "./DiffViewer.svelte";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { cn } from "#lib/utils.ts";
  import type { FileDiff, WorkspaceDiffResponse } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { LatestRequest } from "#lib/latest-request.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import type { TimelineItem } from "#lib/sync/reducer.ts";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";

  let { sessionId, items }: { sessionId: string; items: TimelineItem[] } = $props();

  type Scope = "session" | "branch_base" | "uncommitted";

  let scope = $state<Scope>("session");
  let worktreeDiff = $state<WorkspaceDiffResponse | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let selectedPath = $state<string | null>(null);

  /** "Session changes": aggregate `tool_call` diffs by path (last write wins). */
  const sessionFiles = $derived.by(() => {
    const byPath = new Map<string, FileDiff>();
    for (const item of items) {
      if (item.kind === "tool" && item.diff !== null) {
        byPath.set(item.diff.path, item.diff);
      }
    }
    return [...byPath.values()];
  });

  const files = $derived(scope === "session" ? sessionFiles : (worktreeDiff?.files ?? []));
  const selected = $derived(
    files.find((file) => file.path === selectedPath) ?? files.at(0) ?? null,
  );
  const diffRequests = new LatestRequest();

  async function loadWorktreeDiff(): Promise<void> {
    const currentScope = scope;
    if (currentScope === "session") return;
    const token = diffRequests.begin();
    loading = true;
    error = null;
    try {
      const next = await sync.connection.client.sessionDiff(sessionId, currentScope);
      if (!token.isCurrent()) return;
      worktreeDiff = next;
      selectedPath = null;
    } catch (err) {
      if (!token.isCurrent()) return;
      worktreeDiff = null;
      error = err instanceof Error ? err.message : String(err);
    } finally {
      if (token.isCurrent()) loading = false;
    }
  }

  $effect(() => {
    const current = scope;
    if (current === "session") {
      diffRequests.cancel();
      loading = false;
      return;
    }
    void loadWorktreeDiff();
    return () => diffRequests.cancel();
  });

  const scopeOptions: { value: Scope; label: string }[] = [
    { value: "session", label: m.diff_scope_session() },
    { value: "branch_base", label: m.diff_scope_worktree_base() },
    { value: "uncommitted", label: m.diff_scope_worktree_head() },
  ];
</script>

<div class="flex flex-col gap-3">
  <div class="flex flex-wrap items-center gap-1.5">
    {#each scopeOptions as option (option.value)}
      <Button
        size="sm"
        variant={scope === option.value ? "default" : "outline"}
        onclick={() => (scope = option.value)}
      >
        {option.label}
      </Button>
    {/each}
    {#if scope !== "session"}
      <Button size="sm" variant="ghost" disabled={loading} onclick={() => void loadWorktreeDiff()}>
        <RefreshCwIcon />
        {m.diff_refetch()}
      </Button>
    {/if}
    {#if worktreeDiff !== null && scope !== "session"}
      <span class="text-muted-foreground ml-auto text-[13px]">
        {worktreeDiff.base_branch ?? worktreeDiff.scope}
        {#if worktreeDiff.head_commit !== ""}@ {worktreeDiff.head_commit.slice(0, 8)}{/if}
      </span>
    {/if}
  </div>

  {#if error !== null}
    <p class="text-destructive text-sm">{error}</p>
  {/if}
  {#if worktreeDiff?.truncated}
    <p class="text-warning text-sm">{m.diff_truncated()}</p>
  {/if}

  {#if scope === "session" && sessionFiles.length === 0}
    <p class="text-muted-foreground text-sm">
      {m.diff_session_empty()}
    </p>
  {:else if scope !== "session" && loading}
    <p class="text-muted-foreground text-sm">{m.diff_loading()}</p>
  {:else if files.length === 0 && error === null}
    <p class="text-muted-foreground text-sm">{m.diff_no_changes()}</p>
  {:else if files.length > 0}
    <div class="grid gap-3 lg:grid-cols-[minmax(0,20rem)_minmax(0,1fr)]">
      <ul class="flex max-h-[65svh] list-none flex-col gap-0.5 overflow-y-auto p-0">
        {#each files as file (file.path)}
          <li>
            <button
              type="button"
              class={cn(
                "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[13px]",
                selected?.path === file.path
                  ? "bg-accent text-accent-foreground"
                  : "hover:bg-muted",
              )}
              onclick={() => (selectedPath = file.path)}
            >
              <span class="truncate font-mono">{file.path}</span>
              <span class="ml-auto flex shrink-0 items-center gap-1">
                {#if file.additions > 0}
                  <Badge variant="secondary" class="text-ok">
                    +{file.additions}
                  </Badge>
                {/if}
                {#if file.deletions > 0}
                  <Badge variant="secondary" class="text-danger">
                    -{file.deletions}
                  </Badge>
                {/if}
              </span>
            </button>
          </li>
        {/each}
      </ul>
      <div class="min-w-0">
        <DiffViewer file={selected} />
      </div>
    </div>
  {/if}
</div>
