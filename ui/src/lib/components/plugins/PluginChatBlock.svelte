<script lang="ts">
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import type { PluginSummary } from "#lib/generated/bindings.ts";
  import PluginFrame from "#lib/components/plugins/PluginFrame.svelte";
  import type { PluginFrameContext } from "#lib/plugins/context.ts";
  import PuzzleIcon from "@lucide/svelte/icons/puzzle";

  let {
    plugin,
    sessionId,
    language,
    title,
    source,
  }: {
    plugin: PluginSummary;
    sessionId: string;
    language: string;
    title: string;
    source: string;
  } = $props();

  const context = $derived<PluginFrameContext>({
    sessionId,
    chatBlock: { language, source, title },
  });
</script>

<div class="border-border bg-card overflow-hidden rounded-lg border">
  <div
    class="border-border bg-muted/40 text-muted-foreground flex flex-wrap items-center gap-1.5 border-b px-2.5 py-1.5 text-[11px]"
  >
    <PuzzleIcon class="size-3 shrink-0" />
    <span class="text-foreground font-medium">{title}</span>
    <Badge variant="outline" class="font-mono text-[10px]">{language}</Badge>
    <span class="ml-auto font-mono">{plugin.manifest.id}</span>
  </div>
  {#key `${language}:${source}`}
    <PluginFrame {plugin} {context} autoHeight />
  {/key}
</div>
