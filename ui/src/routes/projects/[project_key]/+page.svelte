<script lang="ts">
  import { page } from "$app/state";
  import ProjectHome from "#lib/components/projects/ProjectHome.svelte";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { connection, sync } from "#lib/stores/app.svelte.ts";
  import { decodeProjectId } from "#lib/workbench/route.ts";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";

  const projectId = $derived(decodeProjectId(page.params.project_key ?? ""));
  const project = $derived(
    projectId === null
      ? null
      : (sync.projects.find((candidate) => candidate.project_id === projectId) ?? null),
  );

  /**
   * A cold deep link can arrive before the first project refresh finishes.
   * Refresh once after authentication before treating the project as missing.
   */
  let ready = $state(false);
  let refreshStarted = false;
  $effect(() => {
    if (refreshStarted) return;
    if (!connection.authenticated) {
      if (connection.ready) ready = true;
      return;
    }
    refreshStarted = true;
    void sync.refreshAll().finally(() => {
      ready = true;
    });
  });

  const loading = $derived(projectId !== null && !ready && sync.projects.length === 0);
  const notFound = $derived(projectId === null || (ready && !loading && project === null));
</script>

<svelte:head>
  <title>{project?.name ?? m.project_home_title()} - FlexAgent</title>
</svelte:head>

{#if loading}
  <div class="text-muted-foreground flex h-full items-center justify-center gap-2 p-6 text-[13px]">
    <LoaderCircleIcon class="size-4 animate-spin" />
    {m.workbench_loading()}
  </div>
{:else if notFound || project === null}
  <div class="flex h-full items-center justify-center p-6">
    <div class="flex max-w-md flex-col items-center gap-3 text-center">
      <FolderGit2Icon class="text-muted-foreground size-8" />
      <h1 class="text-[16px] font-semibold">{m.projects_not_found()}</h1>
      <p class="text-muted-foreground font-mono text-[11px] break-all">
        {projectId ?? page.params.project_key}
      </p>
      <Button href="/projects" variant="outline" size="sm">{m.shell_projects()}</Button>
    </div>
  </div>
{:else}
  <ProjectHome {project} />
{/if}
