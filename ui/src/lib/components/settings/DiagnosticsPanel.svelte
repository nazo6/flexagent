<script lang="ts">
  import { untrack } from "svelte";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { Card } from "#lib/components/ui/card/index.ts";
  import type { DiagnosticsResponse } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { toast } from "svelte-sonner";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";

  /** Target node (`""` = the endpoint itself, i.e. the hub's own diagnostics). */
  let { nodeId = "" }: { nodeId?: string } = $props();

  let diagnostics = $state<DiagnosticsResponse | null>(null);
  let loading = $state(false);
  let generation = 0;

  async function load(target = nodeId): Promise<void> {
    const current = ++generation;
    loading = true;
    try {
      const next =
        target === ""
          ? await sync.connection.client.diagnostics()
          : await sync.connection.client.nodeDiagnostics(target);
      if (current !== generation) return;
      diagnostics = next;
    } catch (error) {
      if (current === generation) toast.error(errorMessage(error));
    } finally {
      if (current === generation) loading = false;
    }
  }

  $effect(() => {
    const target = nodeId;
    untrack(() => {
      diagnostics = null;
      void load(target);
    });
  });

  function stateLabel(state: string): string {
    switch (state) {
      case "ok":
        return m.settings_health_ok();
      case "degraded":
        return m.settings_health_degraded();
      case "error":
        return m.settings_health_error();
      default:
        return m.settings_health_unknown();
    }
  }

  function stateVariant(state: string): "outline" | "secondary" | "destructive" {
    switch (state) {
      case "error":
        return "destructive";
      case "degraded":
        return "secondary";
      default:
        return "outline";
    }
  }
</script>

<div class="flex flex-col gap-3">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <p class="text-muted-foreground text-[13px]">
      {m.settings_health_description()}
    </p>
    <Button variant="outline" size="sm" disabled={loading} onclick={() => void load()}>
      <RefreshCwIcon />
      {m.common_refresh()}
    </Button>
  </div>

  {#if diagnostics === null}
    <p class="text-muted-foreground text-sm">
      {loading ? m.common_loading() : m.common_load_failed()}
    </p>
  {:else}
    <Card class="gap-2 p-4">
      <h2 class="font-medium">{m.settings_health_title()}</h2>
      <ul class="flex list-none flex-col gap-1.5 p-0">
        {#each diagnostics.health.components as component (component.component)}
          <li class="flex flex-wrap items-center gap-2 text-[13px]">
            <Badge variant={stateVariant(component.state)}>{stateLabel(component.state)}</Badge>
            <code class="text-muted-foreground">{component.component}</code>
            {#if component.message}
              <span class="text-muted-foreground text-xs">{component.message}</span>
            {/if}
          </li>
        {/each}
      </ul>
      <div class="text-muted-foreground flex flex-wrap gap-x-4 gap-y-1 text-xs">
        <span
          >{m.settings_health_counter_dropped({
            count: diagnostics.health.counters.dropped_events,
          })}</span
        >
        <span
          >{m.settings_health_counter_lagged({
            count: diagnostics.health.counters.lagged_broadcasts,
          })}</span
        >
        <span
          >{m.settings_health_counter_replay_failures({
            count: diagnostics.health.counters.replay_failures,
          })}</span
        >
        <span
          >{m.settings_health_counter_outbox_retries({
            count: diagnostics.health.counters.outbox_retries,
          })}</span
        >
        <span
          >{m.settings_health_counter_push_failures({
            count: diagnostics.health.counters.push_failures,
          })}</span
        >
      </div>
    </Card>
  {/if}
</div>
