<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { onMount } from "svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";

  /**
   * `/` is no longer a standalone new-session screen. Deep links that carry
   * launch parameters open the same dialog the workspace uses, then land on the
   * project overview.
   */
  onMount(() => {
    const params = page.url.searchParams;
    const hasLaunchContext =
      ["project", "node", "path", "agent", "fork_session"].some(
        (key) => (params.get(key) ?? "") !== "",
      ) || params.get("fork_upto") !== null;
    if (hasLaunchContext) {
      const forkUpToRaw = params.get("fork_upto");
      const forkUpTo = forkUpToRaw === null ? Number.NaN : Number(forkUpToRaw);
      sessionLauncher.launch({
        project: params.get("project") ?? undefined,
        node: params.get("node") ?? undefined,
        path: params.get("path") ?? undefined,
        agent: params.get("agent") ?? undefined,
        forkSession: params.get("fork_session") ?? undefined,
        forkUpTo: Number.isSafeInteger(forkUpTo) && forkUpTo >= 0 ? forkUpTo : null,
      });
    }
    void goto("/projects", { replace: true });
  });
</script>

<svelte:head>
  <title>{m.shell_new_session_page_title()}</title>
</svelte:head>

<div class="text-muted-foreground flex h-full items-center justify-center p-6 text-[13px]">
  {m.common_loading()}
</div>
