<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import type { PluginSummary } from "#lib/generated/bindings.ts";
  import { dispatchPluginRpc } from "#lib/plugins/bridge.ts";
  import { collectThemeVariables, injectPluginDocument } from "#lib/plugins/document.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { connection } from "#lib/stores/app.svelte.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";

  let { plugin }: { plugin: PluginSummary } = $props();

  let iframe = $state<HTMLIFrameElement | null>(null);
  let documentHtml = $state<string | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let port: MessagePort | null = null;
  let loadGeneration = 0;

  const title = $derived(plugin.manifest.ui?.title ?? plugin.manifest.name);

  function closePort(): void {
    port?.close();
    port = null;
  }

  async function load(generation: number): Promise<void> {
    loading = true;
    error = null;
    documentHtml = null;
    try {
      const html = await connection.client.pluginUi(plugin.manifest.id);
      if (generation !== loadGeneration) return;
      const doc = injectPluginDocument(html, collectThemeVariables());
      if (generation !== loadGeneration) return;
      documentHtml = doc;
    } catch (cause) {
      if (generation !== loadGeneration) return;
      error = errorMessage(cause);
    } finally {
      if (generation === loadGeneration) loading = false;
    }
  }

  $effect(() => {
    const pluginId = plugin.manifest.id;
    void pluginId;
    const generation = ++loadGeneration;
    closePort();
    untrack(() => void load(generation));
    return () => {
      if (loadGeneration === generation) loadGeneration += 1;
      closePort();
    };
  });

  function handleFrameLoad(): void {
    const target = iframe?.contentWindow;
    if (!target || documentHtml === null) return;
    closePort();
    const channel = new MessageChannel();
    const activePort = channel.port1;
    port = activePort;
    activePort.onmessage = (event: MessageEvent) => {
      void handleMessage(activePort, event.data);
    };
    activePort.start();
    target.postMessage(
      {
        type: "fxg-plugin:init",
        apiVersion: plugin.manifest.api_version,
        plugin: {
          id: plugin.manifest.id,
          name: plugin.manifest.name,
          version: plugin.manifest.version,
          title: String(title),
          permissions: [...plugin.granted_permissions],
        },
      },
      "*",
      [channel.port2],
    );
  }

  async function handleMessage(activePort: MessagePort, data: unknown): Promise<void> {
    if (!data || typeof data !== "object") return;
    const message = data as Record<string, unknown>;
    if (
      message.type !== "fxg-plugin:rpc" ||
      typeof message.id !== "string" ||
      typeof message.method !== "string"
    ) {
      return;
    }
    const outcome = await dispatchPluginRpc(
      plugin,
      connection.client,
      message.method,
      message.params,
    );
    if (port !== activePort) return;
    activePort.postMessage({
      type: "fxg-plugin:rpc-result",
      id: message.id,
      ...outcome,
    });
  }

  onDestroy(() => {
    loadGeneration += 1;
    closePort();
  });
</script>

<div class="flex h-full min-h-0 flex-col">
  {#if loading}
    <div
      class="text-muted-foreground flex flex-1 items-center justify-center gap-2 p-6 text-[13px]"
    >
      <LoaderCircleIcon class="size-4 animate-spin" />
      {m.plugin_loading()}
    </div>
  {:else if error !== null}
    <div class="flex flex-1 items-center justify-center p-6">
      <div class="flex max-w-md flex-col items-center gap-2 text-center">
        <TriangleAlertIcon class="text-destructive size-6" />
        <p class="text-[13px] font-semibold">{m.plugin_load_failed()}</p>
        <p class="text-muted-foreground text-[12px] break-words">{error}</p>
      </div>
    </div>
  {:else if documentHtml !== null}
    <iframe
      bind:this={iframe}
      title={m.plugin_panel_frame_title({ title })}
      sandbox="allow-scripts"
      referrerpolicy="no-referrer"
      class="bg-background h-full min-h-0 w-full flex-1 border-0"
      srcdoc={documentHtml}
      onload={handleFrameLoad}
    ></iframe>
  {/if}
</div>
