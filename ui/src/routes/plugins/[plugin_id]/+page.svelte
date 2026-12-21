<script lang="ts">
  import { page } from "$app/state";
  import PluginFrame from "#lib/components/plugins/PluginFrame.svelte";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { pluginStore } from "#lib/plugins/store.svelte.ts";
  import { hubSettingsPath } from "#lib/settings-routes.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PuzzleIcon from "@lucide/svelte/icons/puzzle";

  const pluginId = $derived(page.params.plugin_id ?? "");
  const plugin = $derived(pluginStore.byId(pluginId) ?? null);
  const loading = $derived(!pluginStore.loaded && pluginStore.loading);
  const active = $derived(
    plugin !== null &&
      plugin.enabled &&
      plugin.manifest.ui != null &&
      plugin.granted_permissions.includes("ui.panel"),
  );

  $effect(() => {
    if (!pluginStore.loaded && !pluginStore.loading) {
      void pluginStore.load();
    }
  });
</script>

<svelte:head>
  <title>
    {plugin?.manifest.ui?.title ?? plugin?.manifest.name ?? m.plugins_title()} - FlexAgent
  </title>
</svelte:head>

{#if loading}
  <div class="text-muted-foreground flex h-full items-center justify-center gap-2 p-6 text-[13px]">
    <LoaderCircleIcon class="size-4 animate-spin" />
    {m.common_loading()}
  </div>
{:else if plugin === null || !active}
  <div class="flex h-full items-center justify-center p-6">
    <div class="flex max-w-md flex-col items-center gap-3 text-center">
      <PuzzleIcon class="text-muted-foreground size-8" />
      <h1 class="text-[16px] font-semibold">{m.plugin_not_available_title()}</h1>
      <p class="text-muted-foreground text-[13px]">{m.plugin_not_available_description()}</p>
      <p class="text-muted-foreground font-mono text-[11px] break-all">{pluginId}</p>
      <Button href={hubSettingsPath("plugins")} variant="outline" size="sm">
        {m.plugins_manage()}
      </Button>
    </div>
  </div>
{:else}
  <div class="flex h-full min-h-0 flex-col">
    <header class="border-border flex shrink-0 items-center gap-2 border-b px-4 py-2">
      <PuzzleIcon class="text-muted-foreground size-3.5 shrink-0" />
      <h1 class="truncate text-[13px] font-semibold">
        {plugin.manifest.ui?.title ?? plugin.manifest.name}
      </h1>
      <span class="text-muted-foreground truncate font-mono text-[11px]">
        {plugin.manifest.id} v{plugin.manifest.version}
      </span>
    </header>
    <div class="min-h-0 flex-1">
      {#key plugin.manifest.id}
        <PluginFrame {plugin} />
      {/key}
    </div>
  </div>
{/if}
