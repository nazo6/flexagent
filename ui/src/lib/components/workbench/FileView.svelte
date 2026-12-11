<script lang="ts">
  import CodeView from "#lib/components/dock/CodeView.svelte";
  import GitStatusBadge from "#lib/components/dock/GitStatusBadge.svelte";
  import DiffViewer from "#lib/components/diff/DiffViewer.svelte";
  import MarkdownText from "#lib/components/MarkdownText.svelte";
  import MonacoEditor from "./MonacoEditor.svelte";
  import { ApiError } from "#lib/api/errors.ts";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { dirname } from "#lib/dock/paths.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import type {
    WorkspaceDiffResponse,
    WorkspaceFileView,
    WorkspaceGitFileStatus,
  } from "#lib/generated/bindings.ts";
  import { formatBytes } from "#lib/format.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import type { FileMode, FileTab, WorkbenchContext } from "#lib/workbench/types.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { trackUnsaved } from "#lib/workbench/unsaved.ts";
  import EyeIcon from "@lucide/svelte/icons/eye";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PencilIcon from "@lucide/svelte/icons/pencil";
  import PinIcon from "@lucide/svelte/icons/pin";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import SaveIcon from "@lucide/svelte/icons/save";
  import Undo2Icon from "@lucide/svelte/icons/undo-2";
  import XIcon from "@lucide/svelte/icons/x";

  interface Props {
    ctx: WorkbenchContext;
    tab: FileTab;
  }

  let { ctx, tab }: Props = $props();

  const path = $derived(tab.path);
  const mode = $derived<FileMode>(tab.mode);
  const scope = $derived(tab.scope);
  const isMarkdown = $derived(/\.(md|markdown|mdx)$/i.test(path));

  /**
   * A chat link with a line opens in source view; keep the toggle available.
   * The toggle is an explicit override keyed by the tab, so opening another
   * file falls back to the default without an effect copying the prop.
   */
  const previewKey = $derived(`${tab.path}\u0000${tab.line ?? ""}`);
  let previewOverride = $state<{ key: string; value: boolean } | null>(null);
  const markdownPreview = $derived(
    previewOverride !== null && previewOverride.key === previewKey
      ? previewOverride.value
      : tab.line === null,
  );

  function togglePreview(): void {
    previewOverride = { key: previewKey, value: !markdownPreview };
  }

  let view = $state<WorkspaceFileView | null>(null);
  let diff = $state<WorkspaceDiffResponse | null>(null);
  let viewLoading = $state(false);
  let diffLoading = $state(false);
  let viewError = $state<string | null>(null);
  let diffError = $state<string | null>(null);
  let fileStatus = $state<WorkspaceGitFileStatus | null>(null);
  let refreshToken = $state(0);
  let viewGeneration = 0;
  let diffGeneration = 0;
  let statusGeneration = 0;

  /** Editing state. `baseline` mirrors the bytes last read from the node. */
  const restored = initialDraft();
  let editing = $state(restored !== null);
  let draft = $state(restored?.text ?? "");
  let baselineText = $state(restored?.baselineText ?? "");
  let baselineHash = $state<string | null>(restored?.baselineHash ?? null);
  let saving = $state(false);
  let saveError = $state<string | null>(null);
  let conflict = $state(false);
  /** Bumped when the buffer must be replaced (discard / reload). */
  let resetVersion = $state(0);
  /**
   * A remount (pane move, preset) reuses the stored buffer instead of the text
   * just read, until the first load reconciles it with the disk revision.
   */
  let resumingDraft = restored !== null;
  const resumedBaselineHash = restored?.baselineHash ?? null;
  /** Whether this view completed its first load (later loads are refreshes). */
  let loadedOnce = false;

  /** The stored buffer for this tab at mount time (a remount restores it). */
  function initialDraft() {
    return workbench.getDraft(tab.key);
  }

  const isText = $derived(view?.content.kind === "text");
  // A restored draft has a baseline hash before the view loads, so dirty does
  // not depend on `view` being ready.
  const dirty = $derived(baselineHash !== null && draft !== baselineText);

  let editorRef = $state<MonacoEditor | null>(null);

  const selectedDiff = $derived(diff?.files.at(0) ?? null);

  // Keep the stored buffer in step with the editor so moving the tab to another
  // pane (which remounts this component) can restore it.
  $effect(() => {
    if (editing) {
      workbench.setDraft(tab.key, { text: draft, baselineText, baselineHash });
    } else {
      workbench.clearDraft(tab.key);
    }
  });

  $effect(() => {
    const currentPath = path;
    const currentMode = mode;
    const currentScope = scope;
    const token = refreshToken;
    void token;
    if (currentPath === "") return;
    void loadFileStatus(currentPath);
    if (currentMode === "view") {
      void loadView(currentPath);
    } else {
      void loadDiff(currentPath, currentScope);
    }
  });

  $effect(() => {
    const key = tab.key;
    trackUnsaved(key, () => dirty);
    return () => trackUnsaved(key, null);
  });

  // A jump to another line (chat link / code search) leaves the editor when
  // there is nothing to lose; a dirty draft keeps the user in place.
  let lastJump: string | null = null;
  $effect(() => {
    const jump = `${tab.path}\u0000${tab.line ?? ""}`;
    if (lastJump === null) {
      lastJump = jump;
      return;
    }
    if (jump === lastJump) return;
    lastJump = jump;
    if (editing && !dirty) editing = false;
  });

  // A reload or tab close is destructive while a buffer is dirty; let the
  // browser ask before it leaves the page.
  $effect(() => {
    if (!dirty) return;
    const handler = (event: BeforeUnloadEvent): void => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", handler);
    return () => window.removeEventListener("beforeunload", handler);
  });

  async function loadFileStatus(filePath: string): Promise<void> {
    const token = ++statusGeneration;
    try {
      const result = await sync.connection.client.workspaceGitStatus(ctx.nodeId, ctx.localPath);
      if (token !== statusGeneration) return;
      fileStatus = result.entries.find((entry) => entry.absolute_path === filePath)?.status ?? null;
    } catch {
      if (token === statusGeneration) fileStatus = null;
    }
  }

  async function loadView(filePath: string): Promise<void> {
    // A manual refresh must never replace a dirty buffer; the first load still
    // runs so a restored draft can reconcile its baseline.
    if (loadedOnce && editing && draft !== baselineText) return;
    const token = ++viewGeneration;
    viewLoading = true;
    viewError = null;
    try {
      const result = await sync.connection.client.workspaceFsFile(ctx.nodeId, filePath);
      if (token !== viewGeneration) return;
      applyView(result);
      loadedOnce = true;
    } catch (cause) {
      if (token !== viewGeneration) return;
      view = null;
      viewError = errorMessage(cause);
    } finally {
      if (token === viewGeneration) viewLoading = false;
    }
  }

  function applyView(result: WorkspaceFileView): void {
    view = result;
    if (result.content.kind !== "text") return;
    const nextBaseline = result.content.text;
    const nextHash = result.content.content_hash;
    if (editing && resumingDraft) {
      // Keep the restored draft visible; adopt the disk revision as baseline.
      resumingDraft = false;
      baselineText = nextBaseline;
      baselineHash = nextHash;
      conflict = nextHash !== resumedBaselineHash;
      return;
    }
    baselineText = nextBaseline;
    baselineHash = nextHash;
    draft = nextBaseline;
    resetVersion += 1;
  }

  async function loadDiff(
    filePath: string,
    diffScope: "uncommitted" | "branch_base",
  ): Promise<void> {
    const token = ++diffGeneration;
    diffLoading = true;
    diffError = null;
    try {
      const result = await sync.connection.client.workspaceGitDiff(ctx.nodeId, ctx.localPath, {
        scope: diffScope,
        file: filePath,
      });
      if (token !== diffGeneration) return;
      diff = result;
    } catch (cause) {
      if (token !== diffGeneration) return;
      diff = null;
      diffError = errorMessage(cause);
    } finally {
      if (token === diffGeneration) diffLoading = false;
    }
  }

  function refresh(): void {
    refreshToken += 1;
  }

  function setMode(next: FileMode): void {
    if (next === mode) return;
    if (dirty && !window.confirm(m.dock_file_unsaved_close())) return;
    editing = false;
    saveError = null;
    conflict = false;
    workbench.setFileMode(tab.path, next);
  }

  function startEditing(): void {
    if (!isText) return;
    draft = baselineText;
    saveError = null;
    conflict = false;
    editing = true;
    void Promise.resolve().then(() => editorRef?.focus());
  }

  function stopEditing(): void {
    if (dirty && !window.confirm(m.dock_file_unsaved_close())) return;
    draft = baselineText;
    resetVersion += 1;
    editing = false;
    saveError = null;
    conflict = false;
  }

  function discardChanges(): void {
    if (!dirty) return;
    if (!window.confirm(m.dock_file_unsaved_close())) return;
    draft = baselineText;
    resetVersion += 1;
    saveError = null;
    conflict = false;
  }

  async function save(): Promise<void> {
    if (!isText || baselineHash === null || saving || !dirty) return;
    // Send a snapshot: text typed while the request is in flight stays dirty
    // instead of being reverted to the saved revision.
    const snapshot = draft;
    saving = true;
    saveError = null;
    try {
      const result = await sync.connection.client.workspaceFsWrite(ctx.nodeId, {
        path,
        text: snapshot,
        expected_content_hash: baselineHash,
      });
      baselineHash = result.content_hash;
      baselineText = snapshot;
      conflict = false;
      const current = view;
      if (current !== null && current.content.kind === "text") {
        view = {
          ...current,
          size: result.size,
          modified_at: result.modified_at,
          content: { ...current.content, text: snapshot, content_hash: result.content_hash },
        };
      }
      workbench.notifyFileChanged();
      void loadFileStatus(path);
    } catch (cause) {
      if (cause instanceof ApiError && cause.code === "REVISION_MISMATCH") {
        conflict = true;
      } else {
        saveError = errorMessage(cause);
      }
    } finally {
      saving = false;
    }
  }

  async function reloadFromDisk(): Promise<void> {
    saving = true;
    saveError = null;
    try {
      const result = await sync.connection.client.workspaceFsFile(ctx.nodeId, path);
      applyView(result);
      conflict = false;
      void loadFileStatus(path);
    } catch (cause) {
      saveError = errorMessage(cause);
    } finally {
      saving = false;
    }
  }

  async function overwrite(): Promise<void> {
    saving = true;
    saveError = null;
    try {
      const latest = await sync.connection.client.workspaceFsFile(ctx.nodeId, path);
      if (latest.content.kind !== "text") {
        saveError = m.dock_file_binary();
        return;
      }
      // Adopt the on-disk revision as the baseline, then write the current draft.
      const snapshot = draft;
      baselineHash = latest.content.content_hash;
      const result = await sync.connection.client.workspaceFsWrite(ctx.nodeId, {
        path,
        text: snapshot,
        expected_content_hash: baselineHash,
      });
      baselineHash = result.content_hash;
      baselineText = snapshot;
      conflict = false;
      const current = view;
      if (current !== null && current.content.kind === "text") {
        view = {
          ...current,
          size: result.size,
          modified_at: result.modified_at,
          content: { ...current.content, text: snapshot, content_hash: result.content_hash },
        };
      }
      workbench.notifyFileChanged();
      void loadFileStatus(path);
    } catch (cause) {
      if (cause instanceof ApiError && cause.code === "REVISION_MISMATCH") {
        conflict = true;
      } else {
        saveError = errorMessage(cause);
      }
    } finally {
      saving = false;
    }
  }
</script>

<div class="border-border bg-card/30 flex h-9 shrink-0 items-center gap-1 border-b px-1.5">
  <div class="bg-muted flex items-center rounded-md p-0.5">
    {#each ["view", "diff"] as candidate (candidate)}
      <button
        type="button"
        class={cn(
          "rounded-sm px-2 py-0.5 text-[11px] font-medium transition-colors",
          mode === candidate
            ? "bg-card text-foreground shadow-sm"
            : "text-muted-foreground hover:text-foreground",
        )}
        aria-pressed={mode === candidate}
        onclick={() => setMode(candidate as FileMode)}
      >
        {candidate === "view" ? m.dock_file_view() : m.dock_file_diff()}
      </button>
    {/each}
  </div>

  {#if mode === "diff"}
    <span class="text-muted-foreground shrink-0 text-[10px] font-medium tracking-wide uppercase">
      {scope === "branch_base" ? m.dock_changes_scope_branch() : m.dock_changes_scope_worktree()}
    </span>
  {:else if isMarkdown && !editing}
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md transition-colors"
      title={markdownPreview ? m.dock_file_source() : m.dock_file_preview()}
      aria-label={markdownPreview ? m.dock_file_source() : m.dock_file_preview()}
      onclick={togglePreview}
    >
      {#if markdownPreview}
        <FileCodeIcon class="size-3.5" />
      {:else}
        <EyeIcon class="size-3.5" />
      {/if}
    </button>
  {/if}

  {#if mode === "view" && isText}
    {#if editing}
      <button
        type="button"
        class={cn(
          "flex h-7 shrink-0 items-center gap-1 rounded-md px-1.5 text-[11px] font-medium transition-colors",
          dirty
            ? "bg-signal-soft text-signal hover:bg-signal-soft/80"
            : "text-muted-foreground opacity-60",
        )}
        title={saving ? m.dock_file_saving() : m.dock_file_save()}
        aria-label={m.dock_file_save()}
        disabled={!dirty || saving || conflict}
        onclick={() => void save()}
      >
        {#if saving}
          <LoaderCircleIcon class="size-3.5 animate-spin" />
        {:else}
          <SaveIcon class="size-3.5" />
        {/if}
        {m.dock_file_save()}
      </button>
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md transition-colors disabled:opacity-50"
        title={m.dock_file_discard()}
        aria-label={m.dock_file_discard()}
        disabled={!dirty || saving}
        onclick={discardChanges}
      >
        <Undo2Icon class="size-3.5" />
      </button>
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md transition-colors"
        title={m.dock_file_view()}
        aria-label={m.dock_file_view()}
        onclick={stopEditing}
      >
        <XIcon class="size-3.5" />
      </button>
    {:else}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex h-7 shrink-0 items-center gap-1 rounded-md px-1.5 text-[11px] font-medium transition-colors"
        title={m.dock_file_edit()}
        aria-label={m.dock_file_edit()}
        onclick={startEditing}
      >
        <PencilIcon class="size-3.5" />
        {m.dock_file_edit()}
      </button>
    {/if}
  {/if}

  {#if !editing}
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 items-center justify-center rounded-md transition-colors"
      title={m.dock_files_refresh()}
      aria-label={m.dock_files_refresh()}
      onclick={refresh}
    >
      <RefreshCwIcon class="size-3.5" />
    </button>
  {/if}

  {#if tab.preview && !editing}
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 items-center justify-center rounded-md transition-colors"
      title={m.dock_file_pin_tab()}
      aria-label={m.dock_file_pin_tab()}
      onclick={() => workbench.pinTab(tab.key)}
    >
      <PinIcon class="size-3.5" />
    </button>
  {/if}

  {#if dirty}
    <span
      class="bg-signal size-1.5 shrink-0 rounded-full"
      title={m.dock_file_dirty()}
      aria-label={m.dock_file_dirty()}
      role="status"
    ></span>
  {/if}

  <span
    class="text-muted-foreground ml-auto min-w-0 truncate pl-2 font-mono text-[11px]"
    title={path}
  >
    {path}
  </span>
  <span class="flex shrink-0 items-center">
    {#if fileStatus !== null}
      <GitStatusBadge status={fileStatus} />
    {/if}
  </span>
</div>

{#if editing}
  {#if conflict}
    <div
      class="border-warning/40 bg-warning/10 flex shrink-0 flex-wrap items-center gap-2 border-b px-2 py-1.5 text-[11px]"
      role="alert"
    >
      <span class="min-w-0 flex-1">{m.dock_file_conflict()}</span>
      <button
        type="button"
        class="hover:bg-accent rounded-sm border px-2 py-0.5 font-medium"
        disabled={saving}
        onclick={() => void reloadFromDisk()}
      >
        {m.dock_file_conflict_reload()}
      </button>
      <button
        type="button"
        class="hover:bg-accent rounded-sm border px-2 py-0.5 font-medium"
        disabled={saving}
        onclick={() => void overwrite()}
      >
        {m.dock_file_conflict_overwrite()}
      </button>
    </div>
  {:else if saveError !== null}
    <p class="text-destructive shrink-0 border-b px-2 py-1 text-[11px]" role="alert">
      {m.dock_file_save_failed({ message: saveError })}
    </p>
  {/if}
  <div class="min-h-0 flex-1 overflow-hidden">
    <MonacoEditor
      bind:this={editorRef}
      {path}
      text={baselineText}
      initialValue={editing ? draft : baselineText}
      {resetVersion}
      onchange={(text) => (draft = text)}
      onsave={() => void save()}
    />
  </div>
{:else if mode === "view"}
  {#if viewLoading}
    <div class="text-muted-foreground flex flex-1 items-center justify-center gap-2 text-[12px]">
      <LoaderCircleIcon class="size-3.5 animate-spin" />
      {m.dock_file_loading()}
    </div>
  {:else if viewError !== null}
    <p class="text-destructive flex flex-1 items-center justify-center p-4 text-center text-[12px]">
      {viewError}
    </p>
  {:else if view !== null}
    <div class="min-h-0 flex-1 overflow-hidden p-2">
      {#if view.content.kind === "text"}
        {#if isMarkdown && markdownPreview}
          <div class="app-scroll h-full overflow-y-auto rounded-md border p-4">
            <MarkdownText text={view.content.text} fileBaseDir={dirname(view.path)} />
          </div>
        {:else}
          <CodeView path={view.path} text={view.content.text} line={tab.line} />
        {/if}
      {:else if view.content.kind === "image"}
        <div class="flex h-full items-center justify-center overflow-auto rounded-md border p-2">
          <img
            src={`data:${view.content.mime};base64,${view.content.data_b64}`}
            alt={path}
            class="max-h-full max-w-full object-contain"
          />
        </div>
      {:else if view.content.kind === "binary"}
        <p
          class="text-muted-foreground flex h-full items-center justify-center p-4 text-center text-[12px]"
        >
          {m.dock_file_binary()}
        </p>
      {:else}
        <p
          class="text-muted-foreground flex h-full items-center justify-center p-4 text-center text-[12px]"
        >
          {m.dock_file_too_large({ size: formatBytes(view.content.size) })}
        </p>
      {/if}
    </div>
  {/if}
{:else}
  {#if diff?.truncated}
    <p class="text-warning px-2 pt-2 text-[12px]">{m.diff_truncated()}</p>
  {/if}
  {#if diffLoading}
    <div class="text-muted-foreground flex flex-1 items-center justify-center gap-2 text-[12px]">
      <LoaderCircleIcon class="size-3.5 animate-spin" />
      {m.diff_loading()}
    </div>
  {:else if diffError !== null}
    <p class="text-destructive flex flex-1 items-center justify-center p-4 text-center text-[12px]">
      {diffError}
    </p>
  {:else if selectedDiff === null}
    <p
      class="text-muted-foreground flex flex-1 items-center justify-center p-4 text-center text-[12px]"
    >
      {m.dock_file_no_changes()}
    </p>
  {:else}
    <div class="app-scroll min-h-0 flex-1 overflow-y-auto p-2">
      <DiffViewer file={selectedDiff} />
    </div>
  {/if}
{/if}
