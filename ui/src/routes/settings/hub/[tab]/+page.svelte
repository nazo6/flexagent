<script lang="ts">
  import AuditLog from "#lib/components/settings/AuditLog.svelte";
  import ClientTokenCard from "#lib/components/settings/ClientTokenCard.svelte";
  import NodeTokensPanel from "#lib/components/settings/NodeTokensPanel.svelte";
  import PluginsPanel from "#lib/components/settings/PluginsPanel.svelte";
  import ProcessSettingsPanel from "#lib/components/settings/ProcessSettingsPanel.svelte";
  import SettingsCatalog from "#lib/components/settings/SettingsCatalog.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
</script>

{#if data.tab === "general"}
  <SettingsCatalog section="hub" />
  <ClientTokenCard />
{:else if data.tab === "process"}
  <ProcessSettingsPanel />
{:else if data.tab === "tokens"}
  <NodeTokensPanel />
{:else if data.tab === "plugins"}
  <PluginsPanel />
{:else if data.tab === "audit"}
  <AuditLog />
{/if}
