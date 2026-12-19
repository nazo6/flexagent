<script lang="ts">
  import FilesPanel from "./FilesPanel.svelte";
  import ChangesPanel from "./ChangesPanel.svelte";
  import CodeSearchPanel from "./CodeSearchPanel.svelte";
  import type { WorkbenchSidebarPanelId } from "#lib/workbench/types.ts";

  interface Props {
    panel: WorkbenchSidebarPanelId;
    onNavigate?: () => void;
  }

  let { panel, onNavigate }: Props = $props();
</script>

{#if panel === "files"}
  <FilesPanel {onNavigate} />
{:else if panel === "changes"}
  <ChangesPanel {onNavigate} />
{:else if panel === "code-search"}
  <CodeSearchPanel {onNavigate} />
{/if}
