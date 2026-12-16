<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import WorkspaceSwitchFlash from "#lib/components/workbench/WorkspaceSwitchFlash.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { openNewSession } from "#lib/workbench/new-session-draft.ts";
  import { sessionCountLabel } from "#lib/workbench/labels.ts";
  import { workspaceRoute } from "#lib/workbench/route.ts";
  import { createWorkspaceSwitchFlash } from "#lib/workbench/switch-flash.svelte.ts";
  import {
    formatWorkspaceLabel,
    workspaceLabel,
    type WorkspaceEntry,
  } from "#lib/workbench/workspaces.ts";
  import { workspaceWorkbenchKey, type WorkbenchContext } from "#lib/workbench/types.ts";
  import { cn } from "#lib/utils.ts";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SettingsIcon from "@lucide/svelte/icons/settings";

  interface Props {
    projectId: string | null;
    projectName: string | null;
    entries: WorkspaceEntry[];
    current: WorkbenchContext | null;
    onNavigate?: () => void;
  }

  let { projectId, projectName, entries, current, onNavigate }: Props = $props();

  let open = $state(false);
  const switchFlash = createWorkspaceSwitchFlash();

  const currentKey = $derived(
    current === null ? null : workspaceWorkbenchKey(current.nodeId, current.localPath),
  );
  const currentEntry = $derived(
    currentKey === null ? null : (entries.find((entry) => entry.key === currentKey) ?? null),
  );
  const triggerLabel = $derived(
    currentEntry === null
      ? m.shell_choose_workspace()
      : formatWorkspaceLabel(
          currentEntry.branch,
          currentEntry.localPath,
          currentEntry.nodeId,
          sync.nodes,
        ),
  );
  const triggerStatus = $derived(currentEntry === null ? null : statusOf(currentEntry));

  function nodeName(nodeId: string): string {
    return sync.nodes.find((node) => node.node_id === nodeId)?.name ?? nodeId;
  }

  function statusOf(entry: WorkspaceEntry): { dotClass: string; label: string } | null {
    if (entry.errorCount > 0) {
      return { dotClass: "bg-danger", label: m.status_error() };
    }
    if (entry.waitingCount > 0) {
      return { dotClass: "bg-warn", label: m.shell_needs_attention() };
    }
    if (entry.runningCount > 0) {
      return { dotClass: "bg-signal", label: m.status_running() };
    }
    return null;
  }

  function close(): void {
    open = false;
    onNavigate?.();
  }

  function newSessionHere(): void {
    if (projectId === null || currentEntry === null) return;
    openNewSession({
      project: projectId,
      node: currentEntry.nodeId,
      path: currentEntry.localPath,
    });
    close();
  }
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}
      <button
        {...props}
        type="button"
        disabled={projectId === null}
        class={cn(
          "relative isolate border-border bg-chip/70 hover:bg-accent/50 flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-md border px-2 text-left transition-colors disabled:cursor-default disabled:opacity-50",
          open && "bg-accent/50",
        )}
        title={`${m.shell_switch_workspace()} — ${currentEntry?.localPath ?? projectName ?? ""}`}
        aria-label={m.shell_switch_workspace()}
      >
        <WorkspaceSwitchFlash flash={switchFlash} />
        <GitBranchIcon class="text-muted-foreground size-3 shrink-0" />
        <span
          class={cn(
            "min-w-0 flex-1 truncate",
            currentEntry === null
              ? "text-muted-foreground text-[11px] font-medium"
              : "font-mono text-[10.5px] font-semibold",
          )}
        >
          {triggerLabel}
        </span>
        {#if triggerStatus !== null}
          <span
            class={cn("size-1.5 shrink-0 rounded-full", triggerStatus.dotClass)}
            title={triggerStatus.label}
            aria-label={triggerStatus.label}
          ></span>
        {/if}
        <ChevronDownIcon class="text-muted-foreground size-3 shrink-0" />
      </button>
    {/snippet}
  </Popover.Trigger>

  <Popover.Content
    align="start"
    class="w-[min(21rem,calc(100vw-1.5rem))] gap-0 overflow-hidden p-0"
  >
    <div
      class="text-muted-foreground flex items-center gap-1.5 border-b border-border px-2.5 py-2 text-[10px] font-bold tracking-wide uppercase"
    >
      <GitBranchIcon class="size-3 shrink-0" />
      <span class="truncate">
        {m.shell_workspaces_in_project({
          project: projectName ?? projectId ?? m.shell_projects(),
        })}
      </span>
    </div>

    <div class="scrollbar-thin max-h-[min(60vh,24rem)] overflow-y-auto p-1">
      {#if entries.length === 0}
        <p class="text-muted-foreground px-2 py-3 text-center text-[12px]">
          {m.shell_no_workspaces()}
        </p>
      {:else}
        <div class="flex flex-col gap-0.5">
          {#each entries as entry (entry.key)}
            {@const status = statusOf(entry)}
            {@const active = entry.key === currentKey}
            <a
              href={projectId === null
                ? "/projects"
                : workspaceRoute(projectId, entry.nodeId, entry.localPath)}
              aria-current={active ? "page" : undefined}
              onclick={close}
              title={entry.localPath}
              class={cn(
                "flex min-w-0 items-start gap-2 rounded-md border px-2 py-1.5 transition-colors",
                active
                  ? "border-signal/40 bg-selection text-foreground"
                  : "hover:bg-accent/50 border-transparent",
              )}
            >
              <span
                class={cn(
                  "mt-1.5 size-1.5 shrink-0 rounded-full",
                  status?.dotClass ??
                    (entry.pathExists === false ? "bg-danger" : "bg-muted-foreground/30"),
                )}
              ></span>
              <span class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="flex min-w-0 items-baseline gap-1.5">
                  <span class="truncate font-mono text-[10.5px] font-semibold">
                    {workspaceLabel(entry)}
                  </span>
                  <span class="text-muted-foreground shrink-0 truncate text-[9.5px]">
                    @ {nodeName(entry.nodeId)}
                  </span>
                </span>
                <span
                  class="text-muted-foreground flex flex-wrap items-center gap-x-1.5 text-[9.5px] leading-tight"
                >
                  <span>{sessionCountLabel(entry.sessions.length)}</span>
                  {#if status !== null}
                    <span>· {status.label}</span>
                  {/if}
                  {#if entry.pathExists === false}
                    <span class="text-danger">· {m.projects_path_missing()}</span>
                  {/if}
                  {#if active}
                    <span class="text-signal ml-auto font-semibold"
                      >{m.shell_workspace_current()}</span
                    >
                  {/if}
                </span>
              </span>
            </a>
          {/each}
        </div>
      {/if}
    </div>

    <div class="flex items-center gap-1 border-t border-border p-1">
      {#if currentEntry !== null}
        <button
          type="button"
          class="text-muted-foreground hover:bg-accent hover:text-foreground flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] font-medium transition-colors"
          onclick={newSessionHere}
        >
          <PlusIcon class="size-3.5 shrink-0" />
          <span class="truncate">{m.projects_new_session_here()}</span>
        </button>
      {/if}
      <span class="flex-1"></span>
      <a
        href="/projects"
        onclick={close}
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] font-medium transition-colors"
      >
        <SettingsIcon class="size-3.5 shrink-0" />
        <span class="truncate">{m.shell_manage_worktrees()}</span>
      </a>
    </div>
  </Popover.Content>
</Popover.Root>
