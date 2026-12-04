<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import { connection, sync } from "#lib/stores/app.svelte.ts";
  import { workspaceRoute } from "#lib/workbench/route.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";

  const sessionId = $derived(page.params.id ?? "");

  let requestedSessionId = $state<string | null>(null);
  let missingSessionId = $state<string | null>(null);
  let redirecting = $state(false);

  /**
   * The workspace is the addressable surface. Session links stay compatible for
   * notifications, search hits and fork links, then resolve to the workspace
   * URL with the session as a tab.
   */
  function openWorkspace(session: SessionSummary): void {
    if (redirecting) return;
    redirecting = true;
    const params = new URLSearchParams(page.url.search);
    params.set("session", session.session_id);
    const query = params.toString();
    void goto(
      `${workspaceRoute(session.node_id, session.local_path)}${query === "" ? "" : `?${query}`}`,
      { replace: true },
    );
  }

  $effect(() => {
    const id = sessionId;
    if (id === "") return;
    const loaded = sync.sessions.find((session) => session.session_id === id);
    if (loaded !== undefined) {
      openWorkspace(loaded);
      return;
    }
    // A cold deep link must wait for authentication before deciding that the
    // session does not exist.
    if (!connection.authenticated) return;
    if (requestedSessionId === id) return;
    requestedSessionId = id;
    missingSessionId = null;
    let cancelled = false;
    void sync.connection.client
      .sessionDetail(id)
      .then((detail) => {
        if (!cancelled) openWorkspace(detail.session);
      })
      .catch(() => {
        if (!cancelled) missingSessionId = id;
      });
    return () => {
      cancelled = true;
    };
  });
</script>

<svelte:head>
  <title>{m.session_title_fallback()} - FlexAgent</title>
</svelte:head>

{#if missingSessionId === sessionId}
  <div class="flex h-full items-center justify-center p-6">
    <div class="flex max-w-md flex-col items-center gap-3 text-center">
      <h1 class="text-[16px] font-semibold">{m.session_not_found()}</h1>
      <p class="text-muted-foreground font-mono text-[11px] break-all">{sessionId}</p>
      <Button href="/projects" variant="outline" size="sm">{m.shell_projects()}</Button>
    </div>
  </div>
{:else}
  <div class="text-muted-foreground flex h-full items-center justify-center gap-2 p-6 text-[13px]">
    <LoaderCircleIcon class="size-4 animate-spin" />
    {m.session_title_fallback()}
  </div>
{/if}
