<script lang="ts">
  import * as DropdownMenu from "#lib/components/ui/dropdown-menu/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { connection, logoutAndStop } from "#lib/stores/app.svelte.ts";
  import { toast } from "svelte-sonner";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import LogOutIcon from "@lucide/svelte/icons/log-out";
  import ServerIcon from "@lucide/svelte/icons/server";
  import { cn } from "#lib/utils.ts";
  import { m } from "#lib/paraglide/messages.js";
  import ConnectionScopeBadge from "#lib/components/ConnectionScopeBadge.svelte";

  interface Props {
    class?: string;
    align?: "start" | "center" | "end";
    /**
     * Trigger style. `button` is the plain outlined button, `scope` renders the
     * Hub identity badge as the dropdown trigger and `scope-compact` its
     * single-line variant.
     */
    variant?: "button" | "scope" | "scope-compact";
  }

  let { class: className, align = "start", variant = "button" }: Props = $props();

  const roleLabel = $derived(
    connection.authenticated ? m.connection_role_hub() : m.connection_role_disconnected(),
  );
  const originLabel = $derived(connection.origin || m.connection_same_origin());

  async function logout() {
    try {
      await logoutAndStop();
      toast(m.connection_logged_out());
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger>
    {#snippet child({ props })}
      {#if variant === "button"}
        <Button
          variant="outline"
          size="sm"
          {...props}
          class={cn("gap-1.5 text-[13px]", className)}
          title={m.connection_current_target_tooltip({ role: roleLabel, origin: originLabel })}
        >
          <div class="flex min-w-0 items-center gap-1.5">
            <ServerIcon class="text-muted-foreground size-3.5 shrink-0" />
            <span class="truncate">{roleLabel}</span>
          </div>
          <ChevronDownIcon class="text-muted-foreground/70 ml-auto size-3 shrink-0" />
        </Button>
      {:else}
        <button
          {...props}
          class={cn(
            variant === "scope-compact"
              ? "group relative inline-flex w-auto shrink-0 rounded-md text-left outline-none transition-opacity hover:opacity-85 focus-visible:ring-2 focus-visible:ring-ring/40"
              : "group relative block w-full rounded-md text-left outline-none transition-opacity hover:opacity-85 focus-visible:ring-2 focus-visible:ring-ring/40",
            className,
          )}
          title={m.connection_current_target_tooltip({ role: roleLabel, origin: originLabel })}
          aria-label={m.connection_current_target()}
        >
          <ConnectionScopeBadge
            compact={variant === "scope-compact"}
            class={variant === "scope" ? "w-full pr-6" : "w-full"}
          />
          {#if variant === "scope"}
            <ChevronDownIcon
              class="text-muted-foreground/70 pointer-events-none absolute top-1/2 right-2 size-3 -translate-y-1/2 transition-transform group-data-[state=open]:rotate-180"
            />
          {/if}
        </button>
      {/if}
    {/snippet}
  </DropdownMenu.Trigger>
  <DropdownMenu.Content {align} class="w-80">
    <DropdownMenu.Label>{m.connection_current_target()}</DropdownMenu.Label>
    <DropdownMenu.Item disabled>
      <span class="truncate">{originLabel}</span>
      <span class="text-muted-foreground ml-auto text-[13px]">{roleLabel}</span>
    </DropdownMenu.Item>
    <DropdownMenu.Separator />
    <DropdownMenu.Item onSelect={logout}>
      <LogOutIcon />
      {m.connection_logout()}
    </DropdownMenu.Item>
  </DropdownMenu.Content>
</DropdownMenu.Root>
