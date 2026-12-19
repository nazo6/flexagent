<script lang="ts">
  import { page } from "$app/state";
  import { untrack, type Snippet } from "svelte";
  import AppSidebar from "./AppSidebar.svelte";
  import CompactTopBar from "./CompactTopBar.svelte";
  import MobileDrawer from "./MobileDrawer.svelte";
  import SidebarReopen from "./SidebarReopen.svelte";
  import NewSessionDialog from "#lib/components/session/NewSessionDialog.svelte";
  import { countAttentionSessions } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { uiTraits } from "#lib/ui-traits.svelte.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";

  let { children }: { children: Snippet } = $props();

  /**
   * Routes that fill the viewport and scroll inside themselves. `<main>` never
   * scrolls on these routes, so reserving a scrollbar gutter for it would only
   * leave dead space on the right. Entries must match `page.route.id` exactly.
   */
  const SELF_SCROLLING_ROUTES = new Set([
    "/",
    "/projects/[project_key]/workspaces/[node_id]/[path_key]",
  ]);
  const mainScrolls = $derived(!SELF_SCROLLING_ROUTES.has(page.route.id ?? ""));
  /** Session and workbench pages render their own top chrome. */
  const SELF_CHROME_ROUTES = new Set(["/projects/[project_key]/workspaces/[node_id]/[path_key]"]);
  const isSelfChromeRoute = $derived(SELF_CHROME_ROUTES.has(page.route.id ?? ""));
  const attentionCount = $derived(
    countAttentionSessions(sync.sessions, (id) => sync.hasUnseenActivity(id)),
  );
  const drawerOpen = $derived(uiTraits.overlayNav && layoutState.mobileDrawerOpen);

  // Leaving a workspace-bearing route drops the workbench context so file
  // links on other screens do not target a hidden workbench.
  $effect(() => {
    if (!isSelfChromeRoute) untrack(() => workbench.setContext(null));
  });

  // The drawer is only meaningful in the overlay shell. Drop the flag when the
  // window grows so shrinking back does not reopen a stale drawer.
  $effect(() => {
    if (!uiTraits.overlayNav && layoutState.mobileDrawerOpen) {
      layoutState.setMobileDrawer(false);
    }
  });
</script>

<!-- The page subtree stays inside this single `<main>` while the chrome
     around it switches, so a resize never remounts the current route. -->
<div
  class="safe-area-shell app-viewport bg-background text-foreground flex w-full overflow-hidden"
  class:wco-sidebar-collapsed={!uiTraits.overlayNav && layoutState.sidebarCollapsed}
>
  {#if !uiTraits.overlayNav && !layoutState.sidebarCollapsed}
    <div class="flex h-full w-[264px] shrink-0 xl:w-[288px]">
      <AppSidebar />
    </div>
  {/if}

  <div class="relative flex h-full flex-1 flex-col overflow-hidden" inert={drawerOpen}>
    {#if uiTraits.overlayNav}
      {#if !isSelfChromeRoute}
        <CompactTopBar {attentionCount} />
      {/if}
    {:else}
      {#if layoutState.sidebarCollapsed && !isSelfChromeRoute}
        <SidebarReopen {attentionCount} />
      {/if}
      {#if !isSelfChromeRoute}
        <!-- Window Controls Overlay strip. Session pages use their own header
             as the title bar, so this only fills the strip for the shell routes
             and keeps the native controls off the content. -->
        <div
          class="wco-titlebar wco-main-titlebar hidden shrink-0 border-b border-border bg-background/85 backdrop-blur"
          aria-hidden="true"
        ></div>
      {/if}
    {/if}

    <main class="relative flex-1 overflow-y-auto" class:app-scroll={mainScrolls}>
      {@render children()}
    </main>
  </div>

  {#if uiTraits.overlayNav}
    <MobileDrawer
      open={layoutState.mobileDrawerOpen}
      onopen={() => layoutState.setMobileDrawer(true)}
      onclose={() => layoutState.setMobileDrawer(false)}
    />
  {/if}

  <NewSessionDialog />
</div>
