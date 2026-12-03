<script lang="ts">
  import { m } from "#lib/paraglide/messages.js";
  import SearchIcon from "@lucide/svelte/icons/search";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();
</script>

<div class="flex h-full flex-col items-center justify-center gap-3 p-5 text-center">
  <SearchIcon class="text-muted-foreground size-7" />
  <div class="space-y-1">
    <p class="text-[13px] font-semibold">{m.workbench_code_search_title()}</p>
    <p class="text-muted-foreground text-[12px]">{m.workbench_code_search_phase2()}</p>
  </div>
  <a
    href="/search"
    onclick={onNavigate}
    class="text-signal text-[12px] font-medium underline-offset-2 hover:underline"
  >
    {m.workbench_session_search()}
  </a>
</div>
