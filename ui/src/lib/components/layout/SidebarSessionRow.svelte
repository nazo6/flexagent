<script lang="ts">
  import * as Tooltip from "#lib/components/ui/tooltip/index.ts";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import {
    isWaitingSessionStatus,
    sessionAttentionBadgeLabel,
    sessionNeedsAttention,
    sessionStatusLabel,
    shortId,
  } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { toast } from "svelte-sonner";
  import { cn } from "#lib/utils.ts";
  import { m } from "#lib/paraglide/messages.js";
  import SessionActionsMenu from "#lib/components/session/SessionActionsMenu.svelte";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import { sessionWorkspaceRoute } from "#lib/workbench/route.ts";
  import { formatWorkspaceLabel } from "#lib/workbench/workspaces.ts";
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import ArchiveIcon from "@lucide/svelte/icons/archive";
  import ArchiveRestoreIcon from "@lucide/svelte/icons/archive-restore";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import GitForkIcon from "@lucide/svelte/icons/git-fork";
  import FolderIcon from "@lucide/svelte/icons/folder";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PinIcon from "@lucide/svelte/icons/pin";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";

  interface Props {
    session: SessionSummary;
    /** The session is the active chat tab in the current workspace. */
    active?: boolean;
    forked?: boolean;
    /** Show the node name (when the project spans multiple machines). */
    showNode?: boolean;
    /** Show the git branch (when the project spans multiple worktrees/paths). */
    showBranch?: boolean;
    /** Show the project badge (cross-project lists). */
    showProject?: boolean;
    /** Show the workspace badge (`branch @ node` or folder @ node). */
    showWorkspace?: boolean;
    onNavigate?: () => void;
  }

  let {
    session,
    active = false,
    forked = false,
    showNode = false,
    showBranch = false,
    showProject = false,
    showWorkspace = false,
    onNavigate,
  }: Props = $props();

  const node = $derived(sync.nodes.find((candidate) => candidate.node_id === session.node_id));
  const nodeAvail = $derived(getNodeAvailability(node, sync.wsConnected, sync.wsReconnecting));
  const sublineParts = $derived.by(() => {
    const parts: string[] = [];
    if (showNode) parts.push(node?.name ?? shortId(session.node_id));
    if (showBranch && session.git_branch) parts.push(session.git_branch);
    return parts;
  });
  const projectLabel = $derived(
    sync.projects.find((project) => project.project_id === session.project_id)?.name ??
      session.project_id,
  );
  const workspaceBadge = $derived(
    showWorkspace
      ? formatWorkspaceLabel(session.git_branch, session.local_path, session.node_id, sync.nodes)
      : null,
  );
  const isArchived = $derived(session.archived_at !== null);
  const isWaiting = $derived(isWaitingSessionStatus(session.status));
  const isError = $derived(session.archived_at === null && session.status === "error");
  const isAttention = $derived(
    sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id)),
  );
  const attentionLabel = $derived(
    isWaiting || isError ? sessionAttentionBadgeLabel(session.status) : null,
  );
  const isPinned = $derived(session.pinned_at !== null);
  const isUnread = $derived(sync.hasUnread(session.session_id));
  const hasStatusIcon = $derived(session.status === "running" || isWaiting || isError);
  const hasSubline = $derived(
    showProject ||
      workspaceBadge !== null ||
      sublineParts.length > 0 ||
      attentionLabel !== null ||
      forked,
  );
  const href = $derived(sessionWorkspaceRoute(session));

  async function toggleArchive(wasArchived: boolean): Promise<void> {
    const wasPinned = session.pinned_at !== null;
    try {
      await sync.updateOrganization(session.session_id, { archived: !wasArchived });
      toast.success(wasArchived ? m.shell_unarchive_toast() : m.shell_archive_toast(), {
        action: {
          label: m.shell_undo(),
          onClick: () => {
            void sync
              .updateOrganization(session.session_id, {
                archived: wasArchived,
                pinned: wasArchived ? undefined : wasPinned,
              })
              .catch((error) =>
                toast.error(error instanceof Error ? error.message : String(error)),
              );
          },
        },
      });
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }
</script>

<Tooltip.Provider delayDuration={400}>
  <div
    class={cn(
      "session-row group relative flex items-center justify-between gap-2 rounded-md px-2 py-1 text-[12px] leading-snug transition-colors",
      active
        ? "bg-selection text-foreground font-semibold ring-1 ring-signal/40 ring-inset"
        : isWaiting
          ? "text-foreground font-semibold hover:bg-warn-soft/50"
          : isAttention
            ? "text-foreground font-semibold hover:bg-danger-soft/50"
            : "text-foreground/80 hover:bg-accent/40 hover:text-foreground",
      isArchived && !isWaiting && "opacity-70",
    )}
  >
    <!-- The link covers the row so the whole row navigates, while the actions
         stay as siblings instead of nested interactive content. -->
    <Tooltip.Root>
      <Tooltip.Trigger>
        {#snippet child({ props })}
          <a
            {...props}
            {href}
            onclick={onNavigate}
            aria-current={active ? "page" : undefined}
            aria-label={session.title}
            class="absolute inset-0 rounded-md focus-visible:outline-2 focus-visible:outline-offset-2"
          ></a>
        {/snippet}
      </Tooltip.Trigger>
      <Tooltip.Content
        side="right"
        align="start"
        class="max-w-[300px] flex-col items-stretch gap-1.5 px-2.5 py-2 text-left leading-snug"
      >
        <span class="font-medium break-words">
          {`${session.title}${isArchived ? ` (${m.shell_archived()})` : ""}`}
        </span>
        <span class="text-background/70 flex items-center gap-1.5">
          <FolderGit2Icon class="size-3 shrink-0" />
          <span class="truncate">{session.project_id}</span>
        </span>
        {#if session.git_branch}
          <span class="text-background/70 flex items-center gap-1.5">
            <GitBranchIcon class="size-3 shrink-0" />
            <span class="truncate font-mono">{session.git_branch}</span>
          </span>
        {/if}
        <span class="text-background/70 flex items-start gap-1.5">
          <FolderIcon class="mt-0.5 size-3 shrink-0" />
          <span class="font-mono text-[11px] break-all">{session.local_path}</span>
        </span>
        <span class="text-background/70 flex items-center gap-1.5">
          <span class={cn("size-1.5 shrink-0 rounded-full", nodeAvail.dotColorClass)}></span>
          <span class="truncate">
            {sessionStatusLabel(session.status)} · {session.agent_id} ·
            {m.shell_node_status({
              node: node?.name ?? session.node_id,
              status: nodeAvail.statusText,
            })}
          </span>
        </span>
      </Tooltip.Content>
    </Tooltip.Root>

    <!-- Single leading status slot keeps a stable title width. -->
    <span class="relative mt-px flex size-4 shrink-0 items-center justify-center self-start">
      {#if session.status === "running"}
        <span
          class="text-signal"
          role="img"
          title={m.status_running()}
          aria-label={m.status_running()}
        >
          <LoaderCircleIcon class="size-3.5 animate-spin" aria-hidden="true" />
        </span>
      {:else if isWaiting}
        <TriangleAlertIcon class="text-warn size-3.5 shrink-0" aria-hidden="true" />
      {:else if isError}
        <AlertCircleIcon
          class={cn("size-3.5 shrink-0", isAttention ? "text-danger" : "text-danger/60")}
          aria-hidden="true"
        />
      {:else if isUnread}
        <span
          class="bg-signal size-1.5 shrink-0 rounded-full"
          role="img"
          title={m.shell_unread()}
          aria-label={m.shell_unread()}
        ></span>
      {:else if !nodeAvail.isAvailable}
        <span
          class={cn("size-1.5 shrink-0 rounded-full", nodeAvail.dotColorClass)}
          title={nodeAvail.statusText}
          aria-label={nodeAvail.statusText}
        ></span>
      {/if}
      {#if hasStatusIcon && isUnread}
        <span
          class="bg-signal ring-sidebar absolute -top-0.5 -right-0.5 size-1.5 rounded-full ring-1"
          title={m.shell_unread()}
          aria-label={m.shell_unread()}
        ></span>
      {/if}
    </span>

    <span class="flex min-w-0 flex-1 flex-col gap-0.5">
      <!-- The title gets the full row width minus only the status slot and time. -->
      <span class="flex min-w-0 items-center gap-1.5">
        <span class="min-w-0 flex-1 truncate">{session.title}</span>
        <span
          class="session-row-meta text-muted-foreground flex shrink-0 items-center gap-1 text-[10px] leading-tight tabular-nums"
        >
          {#if isPinned}
            <PinIcon class="text-signal size-3 shrink-0" fill="currentColor" aria-hidden="true" />
          {/if}
          <span>{formatRelativeTimeCompact(session.updated_at)}</span>
        </span>
      </span>

      {#if hasSubline}
        <!-- Badges stay on one truncated line, so narrow rows never wrap or
             change height while hovering. -->
        <span
          class="text-muted-foreground flex min-w-0 items-center gap-1 overflow-hidden text-[10px] leading-tight font-normal whitespace-nowrap"
        >
          {#if attentionLabel}
            <span
              class={cn(
                "shrink-0 rounded px-1 py-px text-[9.5px] font-semibold leading-none",
                isWaiting
                  ? "bg-warn/15 text-warn"
                  : isAttention
                    ? "bg-danger/15 text-danger"
                    : "bg-danger-soft/50 text-danger/70",
              )}
            >
              {attentionLabel}
            </span>
          {/if}
          {#if forked}
            <span
              class="shrink-0"
              title={m.session_details_forked_from()}
              aria-label={m.session_details_forked_from()}
            >
              <GitForkIcon class="size-2.5" />
            </span>
          {/if}
          {#if showProject}
            <span
              class="border-warn/25 bg-warn-soft/50 text-warn inline-flex max-w-[45%] min-w-0 shrink rounded border px-1 py-px text-[9.5px] leading-tight font-semibold"
            >
              <span class="truncate">{projectLabel}</span>
            </span>
          {/if}
          {#if workspaceBadge !== null}
            <span
              class="border-border bg-chip text-muted-foreground inline-flex min-w-0 max-w-full shrink items-center gap-0.5 rounded border px-1 py-px font-mono text-[9.5px] leading-tight"
              title={session.local_path}
            >
              <GitBranchIcon class="size-2.5 shrink-0" aria-hidden="true" />
              <span class="min-w-0 truncate">{workspaceBadge}</span>
            </span>
          {/if}
          {#if sublineParts.length > 0}
            <span class="min-w-0 truncate">{sublineParts.join(" · ")}</span>
          {/if}
        </span>
      {/if}
    </span>

    <div
      class="session-row-actions bg-background/90 border-border text-muted-foreground relative z-10 flex shrink-0 items-center gap-0.5 rounded-md border px-1 py-0.5 text-[11px] shadow-sm backdrop-blur-sm"
    >
      <button
        type="button"
        class="hover:text-foreground flex size-[18px] items-center justify-center rounded-md transition-colors"
        title={isArchived ? m.shell_unarchive_action() : m.shell_archive_action()}
        aria-label={isArchived ? m.shell_unarchive_action() : m.shell_archive_action()}
        onclick={() => void toggleArchive(isArchived)}
      >
        {#if isArchived}
          <ArchiveRestoreIcon class="size-3" />
        {:else}
          <ArchiveIcon class="size-3" />
        {/if}
      </button>

      <SessionActionsMenu {session} align="end" buttonClass="size-[18px]" iconClass="size-3.5" />

      {#if !isArchived}
        <button
          type="button"
          class={cn(
            "hover:text-foreground flex size-[18px] items-center justify-center rounded-md transition-colors",
            isPinned && "text-signal",
          )}
          title={isPinned ? m.shell_unpin() : m.shell_pin()}
          aria-label={isPinned ? m.shell_unpin() : m.shell_pin()}
          onclick={() => void sync.pinSession(session.session_id, !isPinned)}
        >
          <PinIcon class="size-3" fill={isPinned ? "currentColor" : "none"} />
        </button>
      {/if}
    </div>
  </div>
</Tooltip.Provider>
