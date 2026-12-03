<script lang="ts">
  import NodeStatusBadge from "#lib/components/NodeStatusBadge.svelte";
  import SessionStatusBadge from "#lib/components/SessionStatusBadge.svelte";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { formatRelativeTime } from "#lib/format.ts";
  import { m } from "#lib/paraglide/messages.js";
  import type { NodeSummary, SessionSummary } from "#lib/generated/bindings.ts";
  import ChevronRightIcon from "@lucide/svelte/icons/chevron-right";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import PlusIcon from "@lucide/svelte/icons/plus";

  interface Props {
    projectName: string | null;
    projectId: string | null;
    nodeId: string;
    localPath: string;
    branch: string | null;
    node: NodeSummary | null;
    sessions: SessionSummary[];
    onOpenSession: (sessionId: string) => void;
  }

  let { projectName, projectId, nodeId, localPath, branch, node, sessions, onOpenSession }: Props =
    $props();

  const newSessionHref = $derived.by(() => {
    const params = new URLSearchParams();
    if (projectId !== null) params.set("project", projectId);
    params.set("node", nodeId);
    params.set("path", localPath);
    return `/?${params.toString()}`;
  });
</script>

<div class="app-scroll-centered h-full overflow-y-auto">
  <div class="mx-auto flex w-full max-w-[900px] flex-col gap-6 px-5 py-8 lg:px-8 lg:py-12">
    <div class="flex flex-col gap-2">
      <p class="text-muted-foreground text-[11px] font-semibold tracking-[0.14em] uppercase">
        {m.workbench_workspace()}
      </p>
      <h1 class="text-[24px] font-semibold tracking-tight">
        {projectName ?? localPath}
      </h1>
      <div class="text-muted-foreground flex flex-wrap items-center gap-2 text-[12px]">
        <span class="font-mono break-all">{localPath}</span>
        {#if branch}
          <Badge variant="outline" class="gap-1 font-mono text-[11px]">
            <GitBranchIcon class="size-3" />
            {branch}
          </Badge>
        {/if}
        <NodeStatusBadge {node} />
      </div>
    </div>

    <div class="flex flex-wrap gap-2">
      <Button href={newSessionHref}>
        <PlusIcon class="size-4" />
        {m.shell_start_session()}
      </Button>
      <Button variant="outline" href="/projects">
        <FolderGit2Icon class="size-4" />
        {m.shell_projects()}
      </Button>
    </div>

    <section class="flex flex-col gap-3">
      <div class="flex items-center justify-between">
        <h2 class="text-[13px] font-semibold">{m.workbench_sessions()}</h2>
        <span class="text-muted-foreground text-[11px]">{sessions.length}</span>
      </div>

      {#if sessions.length === 0}
        <div
          class="border-border bg-card/40 flex flex-col items-center gap-3 rounded-xl border px-6 py-10 text-center"
        >
          <FolderGit2Icon class="text-muted-foreground size-6" />
          <p class="text-muted-foreground text-[13px]">{m.workbench_no_sessions()}</p>
          <Button href={newSessionHref} size="sm">
            <PlusIcon class="size-3.5" />
            {m.shell_start_session()}
          </Button>
        </div>
      {:else}
        <ul class="border-border overflow-hidden rounded-xl border">
          {#each sessions as session, index (session.session_id)}
            <li class:border-b={index < sessions.length - 1} class="border-border">
              <button
                type="button"
                class="hover:bg-accent/40 flex w-full items-center gap-3 px-3 py-2.5 text-left transition-colors"
                onclick={() => onOpenSession(session.session_id)}
              >
                <div class="min-w-0 flex-1">
                  <div class="truncate text-[13px] font-medium">{session.title}</div>
                  <div class="text-muted-foreground mt-0.5 flex items-center gap-2 text-[11px]">
                    <span>{formatRelativeTime(session.updated_at)}</span>
                    {#if session.archived_at !== null}
                      <span>{m.shell_archived()}</span>
                    {/if}
                  </div>
                </div>
                <SessionStatusBadge status={session.status} />
                <ChevronRightIcon class="text-muted-foreground size-4 shrink-0" />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </div>
</div>
