<script lang="ts">
  import * as Dialog from "#lib/components/ui/dialog/index.ts";
  import NewSessionChat from "#lib/components/session/NewSessionChat.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import XIcon from "@lucide/svelte/icons/x";
</script>

<Dialog.Root
  open={sessionLauncher.open}
  onOpenChange={(open) => {
    if (!open) sessionLauncher.close();
  }}
>
  <Dialog.Content
    class="flex h-[min(92dvh,900px)] w-[min(860px,calc(100vw-1rem))] max-w-none flex-col gap-0 overflow-hidden p-0"
    showCloseButton={false}
  >
    <Dialog.Title class="sr-only">{m.shell_new_session()}</Dialog.Title>
    <div class="relative flex min-h-0 flex-1 flex-col overflow-hidden">
      <button
        type="button"
        class="bg-background/80 text-muted-foreground hover:bg-accent hover:text-foreground absolute top-2 right-2 z-10 flex size-8 items-center justify-center rounded-md border border-border backdrop-blur transition-colors"
        title={m.common_close()}
        aria-label={m.common_close()}
        onclick={() => sessionLauncher.close()}
      >
        <XIcon class="size-4" />
      </button>
      <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
        <NewSessionChat
          initialParams={sessionLauncher.params}
          onCreated={() => sessionLauncher.close()}
        />
      </div>
    </div>
  </Dialog.Content>
</Dialog.Root>
