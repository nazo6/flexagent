<script lang="ts">
  import * as AlertDialog from "#lib/components/ui/alert-dialog/index.ts";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import * as DropdownMenu from "#lib/components/ui/dropdown-menu/index.ts";
  import { copyText } from "#lib/clipboard.ts";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import type { NodeSummary, ProjectSummary, WorktreeInfo } from "#lib/generated/bindings.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import type { ResourceEntry } from "#lib/stores/resource.svelte.ts";
  import { projectRoute, workspaceRoute } from "#lib/workbench/route.ts";
  import {
    buildProjectWorkspaceTree,
    type ProjectMachineGroup,
    type ProjectWorkspaceRow,
  } from "#lib/workbench/workspaces.ts";
  import { cn } from "#lib/utils.ts";
  import { toast } from "svelte-sonner";
  import AlertTriangleIcon from "@lucide/svelte/icons/alert-triangle";
  import CopyIcon from "@lucide/svelte/icons/copy";
  import EraserIcon from "@lucide/svelte/icons/eraser";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import LinkIcon from "@lucide/svelte/icons/link";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import MoreHorizontalIcon from "@lucide/svelte/icons/more-horizontal";
  import PlayIcon from "@lucide/svelte/icons/play";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import Trash2Icon from "@lucide/svelte/icons/trash-2";

  interface Props {
    project: ProjectSummary;
    worktreeState: ResourceEntry<WorktreeInfo[]>;
    nodes: NodeSummary[];
    onRefreshWorktrees: (projectId: string) => void;
    onCreateWorktree: (projectId: string, nodeId?: string) => void;
    onPrune: (projectId: string, nodeId?: string) => void;
    onNewSession: (projectId: string, nodeId?: string, path?: string) => void;
    onRemoveWorktree: (projectId: string, worktree: WorktreeInfo) => void;
    onUnlinkBinding: (projectId: string, nodeId: string, path: string) => void;
  }

  let {
    project,
    worktreeState,
    nodes,
    onRefreshWorktrees,
    onCreateWorktree,
    onPrune,
    onNewSession,
    onRemoveWorktree,
    onUnlinkBinding,
  }: Props = $props();

  /** Binding awaiting removal confirmation. */
  let unlinkTarget = $state<{ nodeId: string; path: string } | null>(null);
  /** Worktrees are loaded on demand; the binding list is always available. */
  let showWorktrees = $state(false);

  const worktrees = $derived(showWorktrees ? (worktreeState.data ?? []) : []);
  const machineGroups = $derived(buildProjectWorkspaceTree(project, worktrees, nodes));
  const workspaceCount = $derived(
    machineGroups.reduce((total, group) => total + group.workspaces.length, 0),
  );
  const isLocal = $derived(project.identity.kind === "local");
  const identityLabel = $derived(
    project.identity.kind === "git_remote"
      ? m.projects_identity_git_remote()
      : project.identity.kind === "user_key"
        ? m.projects_identity_user_key()
        : project.identity.kind === "local"
          ? m.projects_identity_local()
          : m.projects_identity_unknown(),
  );
  const runningCount = $derived(project.running_session_count ?? 0);
  const attentionCount = $derived(
    (project.waiting_session_count ?? 0) + (project.error_session_count ?? 0),
  );

  function nodeName(nodeId: string): string {
    return nodes.find((node) => node.node_id === nodeId)?.name ?? nodeId;
  }

  function machineAvailability(group: ProjectMachineGroup) {
    return getNodeAvailability(
      nodes.find((node) => node.node_id === group.nodeId) ?? null,
      sync.wsConnected,
      sync.wsReconnecting,
    );
  }

  function pathBasename(path: string): string {
    return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  }

  function workspaceLabel(row: ProjectWorkspaceRow): string {
    return row.branch ?? pathBasename(row.localPath);
  }

  function toggleWorktrees(): void {
    if (!showWorktrees) onRefreshWorktrees(project.project_id);
    showWorktrees = !showWorktrees;
  }

  function removeWorktree(row: ProjectWorkspaceRow): void {
    if (row.worktree !== null) onRemoveWorktree(project.project_id, row.worktree);
  }

  async function copyPath(path: string): Promise<void> {
    try {
      await copyText(path);
      toast.success(m.session_working_dir_copied());
    } catch {
      toast.error(m.settings_copy_failed());
    }
  }
</script>

{#snippet workspaceRow(row: ProjectWorkspaceRow)}
  <span class="text-muted-foreground flex w-3 shrink-0 justify-center">
    {#if row.isWorktree}
      <GitBranchIcon class="size-3" />
    {:else}
      <FolderGit2Icon class="size-3" />
    {/if}
  </span>
  <span class="truncate text-[11px] font-medium">{workspaceLabel(row)}</span>
  {#if row.isMain}
    <Badge variant="secondary" class="hidden sm:inline-flex">main</Badge>
  {/if}
  {#if row.isWorktree}
    <Badge variant="outline" class="hidden sm:inline-flex">worktree</Badge>
  {/if}
  {#if !row.bound}
    <Badge class="border-warn/35 bg-warn-soft text-warn gap-1">
      <AlertTriangleIcon class="size-2.5" />
      {m.projects_worktree_unlinked()}
    </Badge>
  {/if}
  {#if row.pathExists === false}
    <Badge class="border-danger/35 bg-danger-soft text-danger gap-1">
      <AlertTriangleIcon class="size-2.5" />
      {m.projects_path_missing()}
    </Badge>
  {/if}
  <span class="text-muted-foreground min-w-0 truncate font-mono text-[9px]">{row.localPath}</span>
  <span class="ml-auto"></span>
  {#if row.headCommit}
    <span class="text-muted-foreground desk-mono hidden text-[9px] lg:inline">
      {row.headCommit.slice(0, 8)}
    </span>
  {/if}
  {#if row.lastUsedAt > 0}
    <span class="text-muted-foreground shrink-0 text-[9px] tabular-nums">
      {formatRelativeTimeCompact(row.lastUsedAt)}
    </span>
  {/if}
{/snippet}

<section class="bg-card border-line-strong flex flex-col gap-3 rounded-lg border p-4">
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="flex min-w-0 flex-col gap-1">
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="truncate text-sm font-semibold tracking-tight">
          <a href={projectRoute(project.project_id)} class="hover:underline">{project.name}</a>
        </h2>
        {#if isLocal}
          <Badge
            class="border-warn/35 bg-warn-soft text-warn gap-1"
            title={m.projects_local_only_hint()}
          >
            <AlertTriangleIcon class="size-3" />
            {identityLabel}
          </Badge>
        {:else}
          <Badge variant="outline">{identityLabel}</Badge>
        {/if}
      </div>
      {#if project.canonical_git_url}
        <p class="text-muted-foreground flex min-w-0 items-center gap-1.5 text-xs">
          <LinkIcon class="size-3.5 shrink-0" />
          <span class="truncate">{project.canonical_git_url}</span>
        </p>
      {:else}
        <p
          class="text-muted-foreground desk-mono min-w-0 truncate text-xs"
          title={project.project_id}
        >
          {project.project_id}
        </p>
      {/if}
      <p class="text-muted-foreground flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px]">
        <span
          >{m.shell_project_meta({
            machines: machineGroups.length,
            workspaces: workspaceCount,
          })}</span
        >
        {#if runningCount > 0}
          <span class="text-signal flex items-center gap-1 tabular-nums">
            <span class="bg-signal size-1.5 rounded-full"></span>
            {runningCount}
          </span>
        {/if}
        {#if attentionCount > 0}
          <span class="bg-warn/15 text-warn rounded px-1 font-semibold tabular-nums">
            {attentionCount}
          </span>
        {/if}
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-1.5">
      <Button variant="outline" size="sm" onclick={toggleWorktrees}>
        {#if showWorktrees && worktreeState.loading}
          <LoaderCircleIcon class="size-3.5 animate-spin" />
        {:else}
          <GitBranchIcon class="size-3.5" />
        {/if}
        {showWorktrees ? m.projects_hide_worktrees() : m.projects_show_worktrees()}
      </Button>
      <Button variant="outline" size="sm" href={projectRoute(project.project_id)}>
        <FolderGit2Icon class="size-3.5" />
        {m.projects_open_project()}
      </Button>
      <Button size="sm" onclick={() => onNewSession(project.project_id)}>
        <PlayIcon class="size-3.5" />
        {m.projects_new_session()}
      </Button>
    </div>
  </div>

  {#if showWorktrees && worktreeState.error !== null && (worktreeState.data?.length ?? 0) === 0}
    <div class="flex items-center gap-2 text-xs">
      <p class="text-danger">
        {m.common_load_failed()}
        {worktreeState.error}
      </p>
      <Button variant="ghost" size="xs" onclick={() => onRefreshWorktrees(project.project_id)}>
        <RefreshCwIcon class="size-3.5" />
        {m.common_retry()}
      </Button>
    </div>
  {/if}

  {#if machineGroups.length === 0}
    <p class="text-muted-foreground text-xs">{m.project_home_no_workspaces()}</p>
  {:else}
    <div class="flex flex-col gap-2">
      {#each machineGroups as group (group.nodeId)}
        {@const availability = machineAvailability(group)}
        <div class="border-border rounded-md border">
          <div class="bg-chip/60 flex flex-wrap items-center gap-2 rounded-t-md px-2 py-1.5">
            <span
              class={cn("size-1.5 shrink-0 rounded-full", availability.dotColorClass)}
              title={availability.statusText}
            ></span>
            <span class="text-[11px] font-semibold">{group.name}</span>
            {#if group.isEphemeral}
              <span class="text-muted-foreground text-[9px] uppercase">VM</span>
            {/if}
            <span class="text-muted-foreground text-[10px] tabular-nums">
              {m.projects_workspaces_count({ count: group.workspaces.length })}
            </span>
            {#if !availability.isAvailable}
              <span class="text-muted-foreground text-[10px]" title={availability.statusText}>
                {availability.statusText}
                {#if group.lastSeenAt > 0}
                  · {formatRelativeTimeCompact(group.lastSeenAt)}
                {/if}
              </span>
            {/if}

            <span class="ml-auto flex items-center gap-1">
              <button
                type="button"
                class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-5 items-center justify-center rounded-md transition-colors disabled:pointer-events-none disabled:opacity-40"
                title={m.projects_new_session_here()}
                aria-label={m.projects_new_session_here()}
                disabled={!availability.isAvailable}
                onclick={() => onNewSession(project.project_id, group.nodeId)}
              >
                <PlusIcon class="size-3.5" />
              </button>
              <DropdownMenu.Root>
                <DropdownMenu.Trigger
                  class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-5 items-center justify-center rounded-md transition-colors disabled:pointer-events-none disabled:opacity-40"
                  title={m.projects_more_actions()}
                  aria-label={m.projects_more_actions()}
                  disabled={!availability.isAvailable}
                >
                  <MoreHorizontalIcon class="size-3.5" />
                </DropdownMenu.Trigger>
                <DropdownMenu.Content align="end" class="w-52">
                  <DropdownMenu.Item
                    onSelect={() => onCreateWorktree(project.project_id, group.nodeId)}
                  >
                    <PlusIcon />
                    {m.projects_worktree_add()}
                  </DropdownMenu.Item>
                  <DropdownMenu.Item onSelect={() => onPrune(project.project_id, group.nodeId)}>
                    <EraserIcon />
                    {m.projects_prune()}
                  </DropdownMenu.Item>
                </DropdownMenu.Content>
              </DropdownMenu.Root>
            </span>
          </div>

          <ul class="m-0 flex list-none flex-col gap-0.5 p-1">
            {#each group.workspaces as row (row.key)}
              {@const rowHref = row.bound
                ? workspaceRoute(project.project_id, row.nodeId, row.localPath)
                : null}
              <li class="hover:bg-accent/40 flex min-w-0 items-center gap-1 rounded-md px-1 py-0.5">
                {#if rowHref !== null}
                  <a
                    href={rowHref}
                    class="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                    title={row.localPath}
                  >
                    {@render workspaceRow(row)}
                  </a>
                {:else}
                  <div class="flex min-w-0 flex-1 items-center gap-1.5" title={row.localPath}>
                    {@render workspaceRow(row)}
                  </div>
                {/if}

                <DropdownMenu.Root>
                  <DropdownMenu.Trigger
                    class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-5 shrink-0 items-center justify-center rounded-md transition-colors"
                    title={m.projects_more_actions()}
                    aria-label={m.projects_more_actions()}
                  >
                    <MoreHorizontalIcon class="size-3.5" />
                  </DropdownMenu.Trigger>
                  <DropdownMenu.Content align="end" class="w-52">
                    <DropdownMenu.Item
                      disabled={!availability.isAvailable}
                      onSelect={() => onNewSession(project.project_id, row.nodeId, row.localPath)}
                    >
                      <PlayIcon />
                      {m.projects_new_session_here()}
                    </DropdownMenu.Item>
                    <DropdownMenu.Item onSelect={() => void copyPath(row.localPath)}>
                      <CopyIcon />
                      {m.settings_copy()}
                    </DropdownMenu.Item>
                    {#if row.bound}
                      <DropdownMenu.Separator />
                      <DropdownMenu.Item
                        onSelect={() =>
                          (unlinkTarget = { nodeId: row.nodeId, path: row.localPath })}
                      >
                        <Trash2Icon />
                        {m.projects_unlink_action()}
                      </DropdownMenu.Item>
                    {/if}
                    {#if row.worktree !== null && !row.isMain}
                      <DropdownMenu.Item onSelect={() => removeWorktree(row)}>
                        <Trash2Icon />
                        {m.projects_worktree_delete()}
                      </DropdownMenu.Item>
                    {/if}
                  </DropdownMenu.Content>
                </DropdownMenu.Root>
              </li>
            {/each}
          </ul>
        </div>
      {/each}
    </div>
  {/if}
</section>

<AlertDialog.Root
  open={unlinkTarget !== null}
  onOpenChange={(open) => !open && (unlinkTarget = null)}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{m.projects_unlink_title()}</AlertDialog.Title>
      <AlertDialog.Description>
        {m.projects_unlink_description({
          path: unlinkTarget?.path ?? "",
          node: nodeName(unlinkTarget?.nodeId ?? ""),
        })}
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>{m.common_cancel()}</AlertDialog.Cancel>
      <AlertDialog.Action
        variant="destructive"
        onclick={() => {
          if (unlinkTarget !== null) {
            onUnlinkBinding(project.project_id, unlinkTarget.nodeId, unlinkTarget.path);
          }
          unlinkTarget = null;
        }}
      >
        {m.projects_unlink_action()}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
