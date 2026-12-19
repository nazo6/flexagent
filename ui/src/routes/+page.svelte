<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { onMount } from "svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { openNewSession, parseNewSessionLaunchParams } from "#lib/workbench/new-session-draft.ts";

  /**
   * `/` is a launch-parameter deep-link entry. It resolves the target workspace
   * draft view (or the global `/new` host) and replaces the URL so Back does not
   * return to the redirect screen.
   */
  onMount(() => {
    const params = page.url.searchParams;
    const hasLaunchContext =
      ["project", "node", "path", "agent", "fork_session"].some(
        (key) => (params.get(key) ?? "") !== "",
      ) || params.get("fork_upto") !== null;
    if (hasLaunchContext) {
      openNewSession(parseNewSessionLaunchParams(params), {
        replace: true,
        returnTo: "/projects",
      });
      return;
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
