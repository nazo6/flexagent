<script lang="ts">
  import type { WorkspaceSwitchFlash } from "#lib/workbench/switch-flash.svelte.ts";

  interface Props {
    flash: WorkspaceSwitchFlash;
  }

  let { flash }: Props = $props();
</script>

<!-- Keying by token recreates the element on every switch, which restarts the
     CSS animation even when the previous flash is still running. -->
{#key flash.token}
  {#if flash.active}
    <span
      aria-hidden="true"
      class="workspace-switch-flash pointer-events-none absolute inset-0 -z-10 rounded-[inherit]"
    ></span>
  {/if}
{/key}
