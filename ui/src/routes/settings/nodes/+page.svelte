<script lang="ts">
  import { goto } from "$app/navigation";
  import { nodeSettingsPath, resolveDefaultNodeId } from "#lib/settings-routes.ts";
  import { sync } from "#lib/stores/app.svelte.ts";

  const defaultNodeId = $derived(resolveDefaultNodeId(sync.nodes));

  $effect(() => {
    if (defaultNodeId !== null) {
      void goto(nodeSettingsPath("general", defaultNodeId), { replaceState: true });
    }
  });
</script>
