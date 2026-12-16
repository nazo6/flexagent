<script lang="ts">
  import DiffText from "./DiffText.svelte";
  import { highlightUnifiedDiff } from "#lib/highlight.ts";
  import { theme } from "#lib/theme.svelte.ts";

  let { diff, maxHeight = "60svh" }: { diff: string; maxHeight?: string } = $props();

  let html = $state<string | null>(null);
  const dark = $derived(theme.isDark);

  $effect(() => {
    const text = diff;
    const darkTheme = dark;
    let disposed = false;
    html = null;
    void (async () => {
      try {
        const rendered = await highlightUnifiedDiff(text, darkTheme);
        if (!disposed) html = rendered;
      } catch {
        // Fall back to DiffText when highlighting fails
        if (!disposed) html = null;
      }
    })();
    return () => {
      disposed = true;
    };
  });
</script>

{#if html !== null}
  <div
    class="overflow-auto rounded-md border text-[13px] [&_code]:block [&_code]:min-w-max [&_pre]:min-w-full [&_pre]:w-max [&_pre]:p-2 [&_pre]:font-mono [&_pre]:leading-relaxed"
    style={`max-height:${maxHeight}`}
  >
    {@html html}
  </div>
{:else}
  <DiffText {diff} {maxHeight} />
{/if}
