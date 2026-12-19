<script lang="ts">
  import { goto } from "$app/navigation";
  import { settingsHomePath } from "#lib/settings-routes.ts";

  $effect(() => {
    void goto(settingsHomePath(), { replace: true });
  });
</script>
