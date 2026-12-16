<script lang="ts">
  import NewSessionChat from "#lib/components/session/NewSessionChat.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { uiTraits } from "#lib/ui-traits.svelte.ts";
  import {
    clearNewSessionReturnPath,
    closeNewSessionPage,
  } from "#lib/workbench/new-session-draft.ts";
  import MenuIcon from "@lucide/svelte/icons/menu";
  import PanelLeftOpenIcon from "@lucide/svelte/icons/panel-left-open";
  import XIcon from "@lucide/svelte/icons/x";
</script>

<svelte:head>
  <title>{m.shell_new_session_page_title()}</title>
</svelte:head>

<div class="bg-background flex h-full min-h-0 flex-col overflow-hidden">
  <header
    class="wco-titlebar wco-titlebar-bar bg-card/85 border-border flex h-11 shrink-0 items-center gap-1.5 border-b px-2 backdrop-blur"
  >
    {#if uiTraits.overlayNav}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border border-border transition-colors"
        title={m.shell_open_menu()}
        aria-label={m.shell_open_menu()}
        onclick={() => layoutState.setMobileDrawer(true)}
      >
        <MenuIcon class="size-4" />
      </button>
    {:else if layoutState.sidebarCollapsed}
      <button
        type="button"
        class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border border-border transition-colors"
        title={m.shell_show_sidebar()}
        aria-label={m.shell_show_sidebar()}
        onclick={() => layoutState.toggleSidebar()}
      >
        <PanelLeftOpenIcon class="size-4" />
      </button>
    {/if}
    <div class="min-w-0 flex-1 truncate px-1 text-[12px] font-semibold">
      {m.shell_new_session()}
    </div>
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border border-border transition-colors"
      title={m.common_close()}
      aria-label={m.common_close()}
      onclick={() => closeNewSessionPage()}
    >
      <XIcon class="size-4" />
    </button>
  </header>
  <div class="min-h-0 flex-1 overflow-y-auto">
    <NewSessionChat onCreated={() => clearNewSessionReturnPath()} />
  </div>
</div>
