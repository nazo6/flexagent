<script lang="ts">
  import { connection, sync } from "#lib/stores/app.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import { m } from "#lib/paraglide/messages.js";
  import ServerIcon from "@lucide/svelte/icons/server";

  interface Props {
    /** Small single-line chip for tight headers (mobile). */
    compact?: boolean;
    class?: string;
  }

  let { compact = false, class: className }: Props = $props();

  const label = m.shell_scope_hub();

  /** Host shown next to the scope label (`hub.example:8080`). */
  const host = $derived.by(() => {
    const origin = connection.origin;
    try {
      return origin === "" ? location.host : new URL(origin).host;
    } catch {
      return origin;
    }
  });

  const title = $derived(m.shell_scope_hub_tooltip({ target: host }));

  const healthText = $derived(
    sync.wsConnected
      ? m.shell_connected()
      : sync.wsReconnecting
        ? m.shell_reconnecting()
        : m.shell_disconnected(),
  );

  const healthDotClass = $derived(
    sync.wsConnected ? "bg-ok" : sync.wsReconnecting ? "bg-warn" : "bg-danger",
  );
</script>

{#if compact}
  <span
    class={cn(
      "border-signal/50 bg-signal-soft text-foreground inline-flex shrink-0 items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] font-semibold tracking-wider uppercase",
      className,
    )}
    {title}
  >
    <ServerIcon class="size-3 shrink-0" />
    {label}
  </span>
{:else}
  <span
    class={cn(
      "border-signal/50 bg-signal-soft/60 flex min-w-0 items-center gap-2 rounded-md border px-2 py-1.5",
      className,
    )}
    {title}
  >
    <ServerIcon class="text-muted-foreground size-3.5 shrink-0" />
    <span class="flex min-w-0 flex-col gap-0.5 leading-tight">
      <span class="flex min-w-0 items-baseline gap-1.5">
        <span class="shrink-0 text-[10px] font-semibold tracking-wider uppercase">{label}</span>
        <span class="text-muted-foreground truncate text-[11px]">{host}</span>
      </span>
      <span class="text-muted-foreground flex min-w-0 items-center gap-1.5 text-[11px]">
        <span class={cn("size-1.5 shrink-0 rounded-full", healthDotClass)}></span>
        <span class="truncate">{healthText}</span>
      </span>
    </span>
  </span>
{/if}
