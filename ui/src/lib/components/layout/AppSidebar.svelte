<script lang="ts">
  import { page } from "$app/state";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { decodeProjectId } from "#lib/workbench/route.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { WorkbenchSidebarPanelId } from "#lib/workbench/types.ts";
  import { buildWorkspaceEntries, resolveCurrentProjectId } from "#lib/workbench/workspaces.ts";
  import AppMenu from "./AppMenu.svelte";
  import ProjectSwitcher from "./ProjectSwitcher.svelte";
  import WorkspaceSwitcher from "./WorkspaceSwitcher.svelte";
  import WorkspacesPanel from "./WorkspacesPanel.svelte";
  import SidebarPanelHost from "#lib/components/workbench/SidebarPanelHost.svelte";
  import BrandIcon from "#lib/components/BrandIcon.svelte";
  import ConnectionMenu from "#lib/components/ConnectionMenu.svelte";
  import ProblemBadge from "#lib/components/ProblemBadge.svelte";
  import PanelLeftCloseIcon from "@lucide/svelte/icons/panel-left-close";
  import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import MessageSquareIcon from "@lucide/svelte/icons/message-square";
  import SearchIcon from "@lucide/svelte/icons/search";
  import { cn } from "#lib/utils.ts";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  let brand = $state<ReturnType<typeof BrandIcon> | null>(null);

  const workbenchRoute = $derived(
    page.route.id === "/projects/[project_key]/workspaces/[node_id]/[path_key]",
  );
  const current = $derived(workbenchRoute ? workbench.context : null);
  const showWorkbenchPanels = $derived(workbenchRoute && current !== null);
  const sidebarPanel: WorkbenchSidebarPanelId = $derived(
    showWorkbenchPanels ? workbench.sidebarPanel : "workspaces",
  );

  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const routeProjectId = $derived(
    page.route.id === "/projects/[project_key]"
      ? decodeProjectId(page.params.project_key ?? "")
      : null,
  );
  const currentProjectId = $derived(
    resolveCurrentProjectId(current, routeProjectId, entries, sync.sessions),
  );

  const SIDEBAR_PANELS: {
    id: WorkbenchSidebarPanelId;
    label: () => string;
    icon: typeof MessageSquareIcon;
  }[] = [
    { id: "workspaces", label: () => m.workbench_panel_sessions(), icon: MessageSquareIcon },
    { id: "files", label: () => m.workbench_panel_files(), icon: FolderTreeIcon },
    { id: "changes", label: () => m.workbench_panel_changes(), icon: FileCodeIcon },
    { id: "code-search", label: () => m.workbench_panel_search(), icon: SearchIcon },
  ];

  function handleLinkClick(): void {
    onNavigate?.();
  }

  /**
   * Replay the brand reveal on a plain primary click. Modifier clicks open the
   * link elsewhere, so they leave the logo as a static mark.
   */
  function handleBrandClick(event: MouseEvent): void {
    if (
      event.button === 0 &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.shiftKey &&
      !event.altKey
    ) {
      brand?.replay();
    }
    handleLinkClick();
  }
</script>

<aside class="bg-sidebar flex h-full w-full flex-col border-r border-border">
  <!-- Sidebar header. In a Window Controls Overlay window this is the left
       half of the title bar; see the `.wco-*` rules in app.css. -->
  <div
    class="wco-titlebar wco-sidebar-header flex items-center justify-between border-b border-border px-3 py-2"
  >
    <a
      href="/projects"
      class="flex items-center gap-2 font-semibold tracking-tight hover:opacity-80 transition-opacity"
      onclick={handleBrandClick}
    >
      <BrandIcon bind:this={brand} class="size-6" />
      <span class="text-sm">FlexAgent</span>
    </a>
    <button
      type="button"
      class="hover:bg-accent text-muted-foreground hover:text-foreground hidden size-7 items-center justify-center rounded-md border lg:flex"
      onclick={() => layoutState.toggleSidebar()}
      title={m.shell_hide_sidebar()}
      aria-label={m.shell_hide_sidebar()}
    >
      <PanelLeftCloseIcon class="size-4" />
    </button>
  </div>

  {#if currentProjectId !== null}
    <div class="border-b border-border p-1.5">
      <ProjectSwitcher {currentProjectId} {onNavigate} />
      {#if current !== null}
        <div class="mt-1">
          <WorkspaceSwitcher {current} {onNavigate} />
        </div>
      {/if}
    </div>
  {/if}

  {#if showWorkbenchPanels}
    <div class="border-b border-border p-1">
      <div class="flex items-stretch gap-0.5" role="tablist" aria-label={m.workbench_panels()}>
        {#each SIDEBAR_PANELS as panel (panel.id)}
          {@const Icon = panel.icon}
          <button
            type="button"
            role="tab"
            aria-selected={sidebarPanel === panel.id}
            class={cn(
              "flex min-w-0 flex-1 flex-col items-center gap-0 rounded-md px-0.5 py-0.5 text-[10px] font-semibold leading-tight transition-colors select-none",
              sidebarPanel === panel.id
                ? "bg-selection text-foreground ring-1 ring-signal/40 ring-inset"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
            title={panel.label()}
            onclick={() => workbench.setSidebarPanel(panel.id)}
          >
            <Icon class="size-3.5" />
            <span class="w-full truncate text-center">{panel.label()}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}

  {#if sidebarPanel === "workspaces"}
    <WorkspacesPanel {current} {onNavigate} />
  {:else}
    <div class="min-h-0 flex-1 overflow-hidden">
      <SidebarPanelHost panel={sidebarPanel} {onNavigate} />
    </div>
  {/if}

  <!-- Footer: app destinations, problems and the connection target selector. -->
  <div class="border-border flex flex-col gap-1.5 border-t p-2">
    <AppMenu {onNavigate} />
    {#if current === null}
      <div class="flex items-center gap-1.5">
        <ProblemBadge label class="min-w-0 flex-1 justify-start" />
        <ConnectionMenu variant="scope" class="min-w-0 flex-1" />
      </div>
    {:else}
      <ProblemBadge label class="w-full justify-start" />
      <ConnectionMenu variant="scope" />
    {/if}
  </div>
</aside>
