<script lang="ts">
  import { page } from "$app/state";
  import { untrack } from "svelte";
  import AppMenu from "./AppMenu.svelte";
  import AllProjectsPanel from "./AllProjectsPanel.svelte";
  import ProjectSessionsPanel from "./ProjectSessionsPanel.svelte";
  import SidebarProjectMenu from "./SidebarProjectMenu.svelte";
  import SidebarWorkspacePicker from "./SidebarWorkspacePicker.svelte";
  import ConnectionMenu from "#lib/components/ConnectionMenu.svelte";
  import ProblemBadge from "#lib/components/ProblemBadge.svelte";
  import SidebarPanelHost from "#lib/components/workbench/SidebarPanelHost.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { decodeProjectId } from "#lib/workbench/route.ts";
  import {
    loadSidebarProject,
    loadSidebarScope,
    saveSidebarProject,
    saveSidebarScope,
    type SidebarScope,
  } from "#lib/workbench/sidebar-prefs.ts";
  import { WORKSPACE_TOOLS } from "#lib/workbench/sidebar-tools.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import {
    buildProjectRows,
    buildWorkspaceEntries,
    projectSessionCounts,
    resolveCurrentProjectId,
  } from "#lib/workbench/workspaces.ts";
  import { cn } from "#lib/utils.ts";
  import ChevronLeftIcon from "@lucide/svelte/icons/chevron-left";
  import PanelLeftCloseIcon from "@lucide/svelte/icons/panel-left-close";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  const WORKBENCH_ROUTE = "/projects/[project_key]/workspaces/[node_id]/[path_key]";
  const PROJECT_HOME_ROUTE = "/projects/[project_key]";

  let sidebarScope = $state<SidebarScope>(loadSidebarScope());
  let sidebarProjectId = $state<string | null>(loadSidebarProject());
  let syncedActiveProject: string | null | undefined = undefined;

  const workbenchRoute = $derived(page.route.id === WORKBENCH_ROUTE);
  const current = $derived(workbenchRoute ? workbench.context : null);
  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const routeProjectId = $derived(
    page.route.id === PROJECT_HOME_ROUTE ? decodeProjectId(page.params.project_key ?? "") : null,
  );
  const activeProjectId = $derived(
    resolveCurrentProjectId(current, routeProjectId, entries, sync.sessions),
  );
  const projectRows = $derived(
    buildProjectRows(sync.projects, entries, projectSessionCounts(sync.projects)),
  );
  const sidebarProject = $derived(
    sync.projects.find((project) => project.project_id === sidebarProjectId) ??
      sync.projects.find((project) => project.project_id === activeProjectId) ??
      sync.projects[0] ??
      null,
  );
  const sidebarProjectIdResolved = $derived(sidebarProject?.project_id ?? null);
  const sidebarProjectName = $derived(sidebarProject?.name ?? null);
  const sidebarProjectEntries = $derived(
    sidebarProjectIdResolved === null
      ? []
      : entries.filter((entry) => entry.projectId === sidebarProjectIdResolved),
  );
  const showToolPanel = $derived(
    workbenchRoute && current !== null && workbench.sidebarPanel !== "workspaces",
  );
  const sidebarPanel = $derived(showToolPanel ? workbench.sidebarPanel : "workspaces");

  // The project menu scopes this sidebar only. Follow the active workspace (or
  // Project Home) when it changes, but never navigate the canvas from here.
  $effect(() => {
    const active = activeProjectId;
    untrack(() => {
      if (active === null) {
        if (sidebarProjectId === null) {
          const stored = loadSidebarProject();
          if (stored !== null) sidebarProjectId = stored;
        }
        return;
      }
      if (syncedActiveProject === active) return;
      syncedActiveProject = active;
      if (sidebarProjectId !== active) {
        sidebarProjectId = active;
        saveSidebarProject(active);
      }
    });
  });

  function selectProject(projectId: string): void {
    sidebarProjectId = projectId;
    saveSidebarProject(projectId);
  }

  function selectScope(scope: SidebarScope): void {
    if (sidebarScope === scope) return;
    sidebarScope = scope;
    saveSidebarScope(scope);
  }
</script>

<aside class="bg-sidebar border-border flex h-full w-full min-h-0 flex-col border-r">
  {#if showToolPanel}
    <!-- Workspace-local tools replace the sidebar body while selected. -->
    <div
      class="wco-titlebar wco-sidebar-header flex shrink-0 items-center gap-1 border-b border-border py-1.5 pr-10 pl-1.5 lg:pr-1.5"
    >
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent/50 hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md transition-colors"
        title={m.workbench_panel_sessions()}
        aria-label={m.workbench_panel_sessions()}
        onclick={() => workbench.setSidebarPanel("workspaces")}
      >
        <ChevronLeftIcon class="size-4 shrink-0" />
      </button>
      <SidebarWorkspacePicker
        projectId={sidebarProjectIdResolved}
        projectName={sidebarProjectName}
        entries={sidebarProjectEntries}
        {current}
        {onNavigate}
      />
      <div class="flex shrink-0 items-center gap-0.5">
        {#each WORKSPACE_TOOLS as tool (tool.id)}
          {@const Icon = tool.icon}
          <button
            type="button"
            class={cn(
              "flex size-6 items-center justify-center rounded-md transition-colors",
              workbench.sidebarPanel === tool.id
                ? "bg-selection text-foreground"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
            title={tool.label()}
            aria-label={tool.label()}
            aria-pressed={workbench.sidebarPanel === tool.id}
            onclick={() => workbench.setSidebarPanel(tool.id)}
          >
            <Icon class="size-3.5" />
          </button>
        {/each}
      </div>
    </div>

    <div class="min-h-0 flex-1 overflow-hidden">
      <SidebarPanelHost panel={sidebarPanel} {onNavigate} />
    </div>
  {:else}
    <!-- Project scope and session tabs share one compact top row. -->
    <div
      class="wco-titlebar wco-sidebar-header flex shrink-0 items-center gap-1.5 border-b border-border py-1.5 pr-10 pl-2 lg:pr-2"
    >
      <SidebarProjectMenu
        projectId={sidebarProjectIdResolved}
        rows={projectRows}
        onSelect={selectProject}
        {onNavigate}
      />
      <div
        class="border-border bg-background ml-auto inline-flex shrink-0 items-center gap-0.5 rounded-md border p-0.5"
        role="tablist"
        aria-label={m.shell_session_scope()}
      >
        <button
          type="button"
          role="tab"
          aria-selected={sidebarScope === "project"}
          class={cn(
            "rounded-sm px-1.5 py-0.5 text-[10px] font-semibold whitespace-nowrap transition-colors",
            sidebarScope === "project"
              ? "bg-selection text-foreground ring-signal/30 ring-1 ring-inset"
              : "text-muted-foreground hover:text-foreground",
          )}
          onclick={() => selectScope("project")}
        >
          {m.shell_scope_project()}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={sidebarScope === "all"}
          class={cn(
            "rounded-sm px-1.5 py-0.5 text-[10px] font-semibold whitespace-nowrap transition-colors",
            sidebarScope === "all"
              ? "bg-selection text-foreground ring-signal/30 ring-1 ring-inset"
              : "text-muted-foreground hover:text-foreground",
          )}
          onclick={() => selectScope("all")}
        >
          {m.shell_scope_all_projects()}
        </button>
      </div>
    </div>

    <div class="flex min-h-0 flex-1 flex-col">
      {#if sidebarScope === "project"}
        <ProjectSessionsPanel
          projectId={sidebarProjectIdResolved}
          projectName={sidebarProjectName}
          {entries}
          {current}
          {onNavigate}
        />
      {:else}
        <AllProjectsPanel {onNavigate} />
      {/if}
    </div>
  {/if}

  <div class="flex h-[30px] shrink-0 items-center gap-1 border-t border-border px-1.5">
    <AppMenu {onNavigate} />
    <span class="flex-1"></span>
    <ProblemBadge class="h-6 min-w-6 px-1.5 text-[10px]" />
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground hidden size-6 shrink-0 items-center justify-center rounded-md transition-colors lg:flex"
      title={m.shell_hide_sidebar()}
      aria-label={m.shell_hide_sidebar()}
      onclick={() => layoutState.toggleSidebar()}
    >
      <PanelLeftCloseIcon class="size-3.5" />
    </button>
    <ConnectionMenu variant="scope-compact" align="end" />
  </div>
</aside>
