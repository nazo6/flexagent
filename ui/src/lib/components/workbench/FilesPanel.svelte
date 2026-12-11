<script lang="ts">
  import GitStatusBadge from "#lib/components/dock/GitStatusBadge.svelte";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { basename } from "#lib/dock/paths.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type {
    WorkspaceFsEntry,
    WorkspaceFsMatch,
    WorkspaceGitFileStatus,
    WorkspaceGitStatusResponse,
  } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import ChevronRightIcon from "@lucide/svelte/icons/chevron-right";
  import EyeIcon from "@lucide/svelte/icons/eye";
  import EyeOffIcon from "@lucide/svelte/icons/eye-off";
  import FileIcon from "@lucide/svelte/icons/file";
  import FileQuestionIcon from "@lucide/svelte/icons/file-question";
  import FolderIcon from "@lucide/svelte/icons/folder";
  import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
  import LinkIcon from "@lucide/svelte/icons/link";
  import ListFilterIcon from "@lucide/svelte/icons/list-filter";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import SearchIcon from "@lucide/svelte/icons/search";
  import XIcon from "@lucide/svelte/icons/x";

  interface Props {
    /** Close the mobile drawer when a file is chosen. */
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  interface DirState {
    entries: WorkspaceFsEntry[];
    loading: boolean;
    error: string | null;
    truncated: boolean;
  }

  interface TreeRow {
    entry: WorkspaceFsEntry;
    depth: number;
    expanded: boolean;
    loading: boolean;
    error: string | null;
  }

  const IGNORED_NAMES = new Set([
    "node_modules",
    "target",
    "dist",
    "build",
    "coverage",
    "vendor",
    "venv",
    ".venv",
    ".svelte-kit",
    ".next",
    ".nuxt",
  ]);

  const ctx = $derived(workbench.context);

  let rootPath = $state<string | null>(null);
  let dirs = $state<Record<string, DirState>>({});
  let expanded = $state<Record<string, boolean>>({});
  let status = $state<WorkspaceGitStatusResponse | null>(null);
  let showHidden = $state(false);
  let showIgnored = $state(false);
  let changedOnly = $state(false);

  let fileFilter = $state("");
  let fileMatches = $state<WorkspaceFsMatch[]>([]);
  let fileSearching = $state(false);
  let fileSearchError = $state<string | null>(null);
  let fileSearchTruncated = $state(false);
  let fileSearchToken = 0;

  $effect(() => {
    const needle = fileFilter.trim();
    if (needle === "" || ctx === null) {
      fileSearchToken += 1;
      fileMatches = [];
      fileSearchError = null;
      fileSearching = false;
      fileSearchTruncated = false;
      return;
    }
    const token = ++fileSearchToken;
    const nodeId = ctx.nodeId;
    const workspace = ctx.localPath;
    const timer = setTimeout(() => {
      void (async () => {
        fileSearching = true;
        fileSearchError = null;
        try {
          const result = await sync.connection.client.workspaceFsSearch(
            nodeId,
            workspace,
            needle,
            50,
          );
          if (token !== fileSearchToken) return;
          fileMatches = result.matches;
          fileSearchTruncated = result.truncated;
        } catch (cause) {
          if (token !== fileSearchToken) return;
          fileMatches = [];
          fileSearchTruncated = false;
          fileSearchError = errorMessage(cause);
        } finally {
          if (token === fileSearchToken) fileSearching = false;
        }
      })();
    }, 180);
    return () => clearTimeout(timer);
  });

  let loading = $state(false);
  let error = $state<string | null>(null);
  let statusError = $state<string | null>(null);
  let refreshToken = $state(0);
  let generation = 0;
  let statusGeneration = 0;

  const statusByPath = $derived(
    new Map<string, WorkspaceGitFileStatus>(
      (status?.entries ?? []).map((entry) => [entry.absolute_path, entry.status]),
    ),
  );
  const rootName = $derived(rootPath === null ? "" : basename(rootPath));
  const listingTruncated = $derived(Object.values(dirs).some((dir) => dir.truncated));

  const rows = $derived.by(() => {
    const result: TreeRow[] = [];
    if (rootPath === null) return result;
    const walk = (path: string, depth: number): void => {
      const dir = dirs[path];
      if (dir === undefined) return;
      for (const entry of visibleEntries(dir.entries)) {
        const isExpanded = entry.kind === "directory" && expanded[entry.path] === true;
        const child = dirs[entry.path];
        result.push({
          entry,
          depth,
          expanded: isExpanded,
          loading: child?.loading ?? false,
          error: child?.error ?? null,
        });
        if (isExpanded) walk(entry.path, depth + 1);
      }
    };
    walk(rootPath, 0);
    return result;
  });

  $effect(() => {
    const key = ctx === null ? "" : `${ctx.nodeId}\u0000${ctx.localPath}`;
    const token = refreshToken;
    void key;
    void token;
    if (ctx !== null) void reload();
  });

  // A saved file changes its Git badge; refresh the status without collapsing
  // the tree the user has expanded.
  let lastFileChange = 0;
  $effect(() => {
    const version = workbench.fileChangeVersion;
    if (version === lastFileChange) return;
    lastFileChange = version;
    if (ctx !== null) void loadStatus(generation);
  });

  function visibleEntries(entries: WorkspaceFsEntry[]): WorkspaceFsEntry[] {
    return entries.filter((entry) => {
      if (!showHidden && entry.is_hidden) return false;
      if (!showIgnored && IGNORED_NAMES.has(entry.name.toLowerCase())) return false;
      return true;
    });
  }

  async function reload(): Promise<void> {
    const current = ctx;
    if (current === null) return;
    const token = ++generation;
    loading = true;
    error = null;
    statusError = null;
    rootPath = null;
    dirs = {};
    expanded = {};
    status = null;
    try {
      const client = sync.connection.client;
      const first = await client.workspaceFsList(current.nodeId, current.localPath);
      if (token !== generation) return;
      const root = first.root_path;
      const rootListing =
        root === first.path ? first : await client.workspaceFsList(current.nodeId, root);
      if (token !== generation) return;
      rootPath = root;
      dirs = {
        [root]: {
          entries: rootListing.entries,
          loading: false,
          error: null,
          truncated: rootListing.truncated,
        },
      };
      loading = false;
      void loadStatus(token);
    } catch (cause) {
      if (token !== generation) return;
      error = errorMessage(cause);
      loading = false;
    }
  }

  async function loadStatus(treeToken: number): Promise<void> {
    const current = ctx;
    if (current === null) return;
    // Status loads can overlap (file save while reloading); keep the newest.
    const token = ++statusGeneration;
    try {
      const result = await sync.connection.client.workspaceGitStatus(
        current.nodeId,
        current.localPath,
      );
      if (token !== statusGeneration || treeToken !== generation) return;
      status = result;
    } catch (cause) {
      if (token !== statusGeneration || treeToken !== generation) return;
      statusError = errorMessage(cause);
    }
  }

  async function loadDir(path: string, token: number): Promise<void> {
    const current = ctx;
    if (current === null) return;
    const previous = dirs[path];
    dirs = {
      ...dirs,
      [path]: {
        entries: previous?.entries ?? [],
        loading: true,
        error: null,
        truncated: previous?.truncated ?? false,
      },
    };
    try {
      const result = await sync.connection.client.workspaceFsList(current.nodeId, path);
      if (token !== generation) return;
      dirs = {
        ...dirs,
        [path]: {
          entries: result.entries,
          loading: false,
          error: null,
          truncated: result.truncated,
        },
      };
    } catch (cause) {
      if (token !== generation) return;
      dirs = {
        ...dirs,
        [path]: {
          entries: previous?.entries ?? [],
          loading: false,
          error: errorMessage(cause),
          truncated: false,
        },
      };
    }
  }

  function toggleDir(entry: WorkspaceFsEntry): void {
    const open = expanded[entry.path] !== true;
    expanded = { ...expanded, [entry.path]: open };
    if (open && dirs[entry.path] === undefined) {
      void loadDir(entry.path, generation);
    }
  }

  function openPath(path: string, preview = true): void {
    workbench.openFile(path, { preview });
    onNavigate?.();
  }

  function openPathDiff(path: string, preview = true): void {
    workbench.openFile(path, { mode: "diff", preview });
    onNavigate?.();
  }

  function openEntry(entry: WorkspaceFsEntry, preview = true): void {
    if (entry.kind === "directory") {
      toggleDir(entry);
      return;
    }
    openPath(entry.path, preview);
  }

  function refresh(): void {
    refreshToken += 1;
  }

  function isDirectory(entry: WorkspaceFsEntry): boolean {
    return entry.kind === "directory";
  }
</script>

<div class="flex h-full min-h-0 flex-col overflow-hidden">
  <div class="border-border flex h-8 shrink-0 items-center gap-0.5 border-b px-1.5">
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-6 items-center justify-center rounded-sm transition-colors disabled:opacity-50"
      title={m.dock_files_refresh()}
      aria-label={m.dock_files_refresh()}
      disabled={loading}
      onclick={refresh}
    >
      <RefreshCwIcon class="size-3.5" />
    </button>
    <button
      type="button"
      class={cn(
        "flex size-6 items-center justify-center rounded-sm transition-colors",
        showHidden
          ? "bg-signal-soft text-signal"
          : "text-muted-foreground hover:bg-accent hover:text-foreground",
      )}
      title={showHidden ? m.dock_files_hide_hidden() : m.dock_files_show_hidden()}
      aria-label={showHidden ? m.dock_files_hide_hidden() : m.dock_files_show_hidden()}
      aria-pressed={showHidden}
      onclick={() => (showHidden = !showHidden)}
    >
      {#if showHidden}
        <EyeIcon class="size-3.5" />
      {:else}
        <EyeOffIcon class="size-3.5" />
      {/if}
    </button>
    <button
      type="button"
      class={cn(
        "flex size-6 items-center justify-center rounded-sm transition-colors",
        showIgnored
          ? "bg-signal-soft text-signal"
          : "text-muted-foreground hover:bg-accent hover:text-foreground",
      )}
      title={showIgnored ? m.dock_files_hide_ignored() : m.dock_files_show_ignored()}
      aria-label={showIgnored ? m.dock_files_hide_ignored() : m.dock_files_show_ignored()}
      aria-pressed={showIgnored}
      onclick={() => (showIgnored = !showIgnored)}
    >
      <FolderTreeIcon class="size-3.5" />
    </button>
    <button
      type="button"
      class={cn(
        "flex size-6 items-center justify-center rounded-sm transition-colors",
        changedOnly
          ? "bg-signal-soft text-signal"
          : "text-muted-foreground hover:bg-accent hover:text-foreground",
      )}
      title={m.dock_files_changed_only()}
      aria-label={m.dock_files_changed_only()}
      aria-pressed={changedOnly}
      onclick={() => (changedOnly = !changedOnly)}
    >
      <ListFilterIcon class="size-3.5" />
    </button>
    <span
      class="text-muted-foreground ml-auto min-w-0 truncate pl-2 font-mono text-[11px]"
      title={rootPath ?? ""}
    >
      {rootName}
    </span>
  </div>

  <div class="border-border flex shrink-0 items-center gap-1.5 border-b px-2 py-1.5">
    <SearchIcon class="text-muted-foreground size-3.5 shrink-0" />
    <input
      type="search"
      bind:value={fileFilter}
      placeholder={m.dock_files_filter_placeholder()}
      aria-label={m.dock_files_filter_placeholder()}
      class="placeholder:text-muted-foreground min-w-0 flex-1 bg-transparent text-[12px] outline-none"
    />
    {#if fileFilter !== ""}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-5 shrink-0 items-center justify-center rounded-sm"
        title={m.dock_files_filter_clear()}
        aria-label={m.dock_files_filter_clear()}
        onclick={() => (fileFilter = "")}
      >
        <XIcon class="size-3" />
      </button>
    {/if}
  </div>

  <div class="app-scroll min-h-0 flex-1 overflow-y-auto p-1">
    {#if ctx === null}
      <p class="text-muted-foreground p-3 text-center text-[12px]">{m.workbench_no_workspace()}</p>
    {:else if fileFilter.trim() !== ""}
      {#if fileSearching}
        <p class="text-muted-foreground flex items-center gap-2 p-2 text-[12px]">
          <LoaderCircleIcon class="size-3.5 animate-spin" />
          {m.dock_files_filter_loading()}
        </p>
      {:else if fileSearchError !== null}
        <p class="text-destructive p-2 text-[12px]">{fileSearchError}</p>
      {:else if fileMatches.length === 0}
        <p class="text-muted-foreground p-2 text-[12px]">{m.dock_files_filter_empty()}</p>
      {:else}
        {#each fileMatches as match (match.path)}
          <button
            type="button"
            data-quick-open={match.relative_path}
            class="hover:bg-accent/60 flex w-full items-center gap-1.5 rounded-sm px-1.5 py-1 text-left text-[12px]"
            title={match.path}
            onclick={() => openPath(match.path)}
          >
            <FileIcon class="text-muted-foreground size-3.5 shrink-0" />
            <span class="min-w-0 flex-1 truncate font-mono">{match.relative_path}</span>
          </button>
        {/each}
        {#if fileSearchTruncated}
          <p class="text-muted-foreground px-1.5 py-1 text-[11px]">
            {m.dock_files_filter_truncated()}
          </p>
        {/if}
      {/if}
    {:else if error !== null}
      <p class="text-destructive p-2 text-center text-[12px]">{error}</p>
    {:else if loading}
      <div class="text-muted-foreground flex items-center justify-center gap-2 p-4 text-[12px]">
        <LoaderCircleIcon class="size-3.5 animate-spin" />
        {m.dock_files_loading()}
      </div>
    {:else}
      {#if statusError !== null}
        <p class="text-muted-foreground px-1.5 py-1 text-[11px]">{statusError}</p>
      {/if}

      {#if changedOnly}
        {#if status === null}
          <p class="text-muted-foreground p-2 text-[12px]">{m.dock_changes_loading()}</p>
        {:else if !status.is_repository}
          <p class="text-muted-foreground p-2 text-[12px]">{m.dock_changes_not_repository()}</p>
        {:else if status.entries.length === 0}
          <p class="text-muted-foreground p-2 text-[12px]">{m.diff_no_changes()}</p>
        {:else}
          {#each status.entries as entry (entry.absolute_path)}
            <button
              type="button"
              class="hover:bg-accent/60 flex w-full items-center gap-1.5 rounded-sm px-1.5 py-1 text-left text-[12px]"
              title={entry.path}
              onclick={() => openPathDiff(entry.absolute_path)}
              ondblclick={() => openPathDiff(entry.absolute_path, false)}
            >
              <GitStatusBadge status={entry.status} />
              <span class="min-w-0 flex-1 truncate font-mono">{entry.path}</span>
            </button>
          {/each}
        {/if}
      {:else if rows.length === 0}
        <p class="text-muted-foreground p-2 text-[12px]">{m.dock_files_empty()}</p>
      {:else}
        {#each rows as row (row.entry.path)}
          {@const badge = statusByPath.get(row.entry.path)}
          <button
            type="button"
            class="hover:bg-accent/60 flex w-full items-center gap-1.5 rounded-sm py-1 pr-1.5 text-left text-[12px]"
            style={`padding-left: ${row.depth * 12 + 6}px`}
            title={row.entry.path}
            onclick={() => openEntry(row.entry)}
            ondblclick={() => openEntry(row.entry, false)}
          >
            {#if isDirectory(row.entry)}
              {#if row.loading}
                <LoaderCircleIcon class="text-muted-foreground size-3.5 shrink-0 animate-spin" />
              {:else if row.expanded}
                <ChevronDownIcon class="text-muted-foreground size-3.5 shrink-0" />
              {:else}
                <ChevronRightIcon class="text-muted-foreground size-3.5 shrink-0" />
              {/if}
            {:else}
              <span class="size-3.5 shrink-0"></span>
            {/if}

            {#if isDirectory(row.entry)}
              <FolderIcon class="text-muted-foreground size-3.5 shrink-0" />
            {:else if row.entry.kind === "symlink"}
              <LinkIcon class="text-muted-foreground size-3.5 shrink-0" />
            {:else if row.entry.kind === "file"}
              <FileIcon class="text-muted-foreground size-3.5 shrink-0" />
            {:else}
              <FileQuestionIcon class="text-muted-foreground size-3.5 shrink-0" />
            {/if}

            <span class="min-w-0 flex-1 truncate">{row.entry.name}</span>
            {#if badge !== undefined}
              <GitStatusBadge status={badge} />
            {/if}
          </button>
          {#if row.error !== null}
            <p
              class="text-destructive pb-1 text-[11px]"
              style={`padding-left: ${row.depth * 12 + 30}px`}
            >
              {row.error}
            </p>
          {/if}
        {/each}
      {/if}

      {#if listingTruncated}
        <p class="text-muted-foreground px-1.5 py-1 text-[11px]">{m.dock_files_truncated()}</p>
      {/if}
    {/if}
  </div>
</div>
