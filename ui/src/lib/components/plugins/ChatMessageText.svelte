<script lang="ts">
  import MarkdownText from "#lib/components/MarkdownText.svelte";
  import PluginChatBlock from "#lib/components/plugins/PluginChatBlock.svelte";
  import { chatBlockHandlers, splitPluginChatBlocks } from "#lib/plugins/chat-blocks.ts";
  import { pluginStore } from "#lib/plugins/store.svelte.ts";

  let {
    text,
    streaming = false,
    sessionId,
    class: className = "",
  }: {
    text: string;
    streaming?: boolean;
    sessionId: string;
    class?: string;
  } = $props();

  const segments = $derived.by(() => {
    const handlers = chatBlockHandlers(pluginStore.plugins);
    return splitPluginChatBlocks(text, handlers);
  });
</script>

{#each segments as segment, index (segment.key)}
  {#if segment.kind === "markdown"}
    <MarkdownText
      text={segment.text}
      streaming={streaming && index === segments.length - 1}
      class={className}
    />
  {:else}
    <PluginChatBlock
      plugin={segment.plugin}
      {sessionId}
      language={segment.language}
      title={segment.title}
      source={segment.source}
    />
  {/if}
{/each}
