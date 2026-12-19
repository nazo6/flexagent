<script lang="ts">
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import type { WorkspaceFsGrepMatch } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import CaseSensitiveIcon from "@lucide/svelte/icons/case-sensitive";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import SearchIcon from "@lucide/svelte/icons/search";
  import XIcon from "@lucide/svelte/icons/x";

  interface Props {
    /** Close the mobile drawer when a hit is chosen. */
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  const ctx = $derived(workbench.context);

  let query = $state("");
  let caseSensitive = $state(false);
  let matches = $state<WorkspaceFsGrepMatch[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let truncated = $state(false);
  let filesScanned = $state(0);
  let generation = 0;

  $effect(() => {
    const needle = query.trim();
    const sensitive = caseSensitive;
    const context = ctx;
    if (needle === "" || context === null) {
      generation += 1;
      matches = [];
      error = null;
      loading = false;
      truncated = false;
      filesScanned = 0;
      return;
    }
    const token = ++generation;
    const nodeId = context.nodeId;
    const workspace = context.localPath;
    const timer = setTimeout(() => {
      void (async () => {
        loading = true;
        error = null;
        try {
          const result = await sync.connection.client.workspaceFsGrep(nodeId, workspace, needle, {
            caseSensitive: sensitive,
            limit: 200,
          });
          if (token !== generation) return;
          matches = result.matches;
          truncated = result.truncated;
          filesScanned = result.files_scanned;
        } catch (cause) {
          if (token !== generation) return;
          matches = [];
          truncated = false;
          filesScanned = 0;
          error = errorMessage(cause);
        } finally {
          if (token === generation) loading = false;
        }
      })();
    }, 250);
    return () => clearTimeout(timer);
  });

  interface HitGroup {
    path: string;
    relativePath: string;
    hits: WorkspaceFsGrepMatch[];
  }

  const groups = $derived.by(() => {
    const byPath = new Map<string, HitGroup>();
    for (const match of matches) {
      const existing = byPath.get(match.path);
      if (existing === undefined) {
        byPath.set(match.path, {
          path: match.path,
          relativePath: match.relative_path,
          hits: [match],
        });
      } else {
        existing.hits.push(match);
      }
    }
    return [...byPath.values()];
  });

  function openHit(match: WorkspaceFsGrepMatch): void {
    workbench.openFile(match.path, { line: match.line_number, preview: false });
    onNavigate?.();
  }

  function openFile(group: HitGroup): void {
    workbench.openFile(group.path, { preview: false });
    onNavigate?.();
  }
</script>

<div class="flex h-full min-h-0 flex-col overflow-hidden">
  <div class="border-border flex shrink-0 items-center gap-1.5 border-b px-2 py-1.5">
    <SearchIcon class="text-muted-foreground size-3.5 shrink-0" />
    <input
      type="text"
      bind:value={query}
      placeholder={m.workbench_code_search_placeholder()}
      aria-label={m.workbench_code_search_placeholder()}
      class="placeholder:text-muted-foreground min-w-0 flex-1 bg-transparent font-mono text-[12px] outline-none"
    />
    {#if query !== ""}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-5 shrink-0 items-center justify-center rounded-sm"
        title={m.dock_files_filter_clear()}
        aria-label={m.dock_files_filter_clear()}
        onclick={() => (query = "")}
      >
        <XIcon class="size-3" />
      </button>
    {/if}
    <button
      type="button"
      class={cn(
        "flex size-6 shrink-0 items-center justify-center rounded-sm transition-colors",
        caseSensitive
          ? "bg-signal-soft text-signal"
          : "text-muted-foreground hover:bg-accent hover:text-foreground",
      )}
      title={m.workbench_code_search_case()}
      aria-label={m.workbench_code_search_case()}
      aria-pressed={caseSensitive}
      onclick={() => (caseSensitive = !caseSensitive)}
    >
      <CaseSensitiveIcon class="size-3.5" />
    </button>
  </div>

  <div class="app-scroll min-h-0 flex-1 overflow-y-auto p-1">
    {#if ctx === null}
      <p class="text-muted-foreground p-3 text-center text-[12px]">{m.workbench_no_workspace()}</p>
    {:else if query.trim() === ""}
      <div class="flex flex-col items-center gap-2 p-5 text-center">
        <SearchIcon class="text-muted-foreground size-6" />
        <p class="text-muted-foreground text-[12px]">{m.workbench_code_search_hint()}</p>
      </div>
    {:else if loading && matches.length === 0}
      <p class="text-muted-foreground flex items-center gap-2 p-2 text-[12px]">
        <LoaderCircleIcon class="size-3.5 animate-spin" />
        {m.workbench_code_search_loading()}
      </p>
    {:else if error !== null}
      <p class="text-destructive p-2 text-[12px]">{error}</p>
    {:else if groups.length === 0}
      <p class="text-muted-foreground p-2 text-[12px]">{m.workbench_code_search_empty()}</p>
    {:else}
      {#each groups as group (group.path)}
        <div class="pb-1">
          <button
            type="button"
            class="hover:bg-accent/60 flex w-full items-center gap-1 rounded-sm px-1.5 py-1 text-left"
            title={group.path}
            onclick={() => openFile(group)}
          >
            <span class="min-w-0 flex-1 truncate font-mono text-[11px] font-semibold">
              {group.relativePath}
            </span>
            <span class="text-muted-foreground shrink-0 text-[10px]">{group.hits.length}</span>
          </button>
          {#each group.hits as hit (hit.line_number)}
            <button
              type="button"
              class="hover:bg-accent/60 flex w-full items-start gap-2 rounded-sm py-0.5 pr-1.5 pl-5 text-left"
              title={`${group.relativePath}:${hit.line_number}`}
              onclick={() => openHit(hit)}
            >
              <span
                class="text-muted-foreground shrink-0 text-right font-mono text-[10px] tabular-nums"
              >
                {hit.line_number}
              </span>
              <span class="min-w-0 flex-1 truncate font-mono text-[11px]">{hit.line}</span>
            </button>
          {/each}
        </div>
      {/each}
      {#if truncated}
        <p class="text-muted-foreground px-1.5 py-1 text-[11px]">
          {m.workbench_code_search_truncated()}
        </p>
      {/if}
      <p class="text-muted-foreground px-1.5 py-1 text-[10px]">
        {m.workbench_code_search_files({ count: filesScanned })}
      </p>
    {/if}
  </div>
</div>
