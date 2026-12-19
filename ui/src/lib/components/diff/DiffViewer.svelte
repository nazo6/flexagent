<script lang="ts">
  import type { FileDiff } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { uiTraits } from "#lib/ui-traits.svelte.ts";
  import MonacoDiff from "./MonacoDiff.svelte";
  import ShikiDiff from "./ShikiDiff.svelte";

  let { file }: { file: FileDiff | null } = $props();

  /** Desktop viewports use the Monaco diff editor; mobile uses a shiki unified diff. */
  const canUseMonaco = $derived(
    uiTraits.richDiff && file !== null && file.old_text !== null && file.new_text !== null,
  );
</script>

{#if file === null}
  <p class="text-muted-foreground flex h-full items-center justify-center text-sm">
    {m.diff_select_file()}
  </p>
{:else}
  <div class="flex flex-col gap-2">
    <div class="flex flex-wrap items-center gap-2 text-[13px]">
      <span class="font-mono break-all">{file.path}</span>
      <span class="text-ok">+{file.additions}</span>
      <span class="text-danger">-{file.deletions}</span>
    </div>
    {#if canUseMonaco && file !== null}
      <MonacoDiff {file} />
    {:else if file.unified_diff !== ""}
      <ShikiDiff diff={file.unified_diff} />
    {:else}
      <p class="text-muted-foreground text-sm">
        {m.diff_binary_or_unsupported()}
      </p>
    {/if}
  </div>
{/if}
