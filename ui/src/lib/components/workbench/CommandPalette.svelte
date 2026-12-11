<script lang="ts">
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import type { WorkspaceFsMatch } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import type { WorkbenchContext } from "#lib/workbench/types.ts";
  import type { WorkbenchCommand } from "#lib/workbench/commands.svelte.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import SearchIcon from "@lucide/svelte/icons/search";

  interface Props {
    mode: "commands" | "files";
    ctx: WorkbenchContext | null;
    commands: WorkbenchCommand[];
    onClose: () => void;
    onOpenFile: (path: string) => void;
  }

  let { mode, ctx, commands, onClose, onOpenFile }: Props = $props();

  let query = $state("");
  let selected = $state(0);
  let input = $state<HTMLInputElement | null>(null);
  let list = $state<HTMLDivElement | null>(null);
  /** Unique ids for the combobox / listbox relationship. */
  const id = $props.id();

  let files = $state<WorkspaceFsMatch[]>([]);
  let searching = $state(false);
  let searchError = $state<string | null>(null);
  let generation = 0;

  const filteredCommands = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (needle === "") return commands;
    return commands.filter((command) =>
      `${command.title} ${command.keywords ?? ""}`.toLowerCase().includes(needle),
    );
  });

  const resultCount = $derived(mode === "commands" ? filteredCommands.length : files.length);

  $effect(() => {
    input?.focus();
  });

  $effect(() => {
    selected = 0;
    void resultCount;
  });

  // Keep the highlighted row visible while arrowing through a long list.
  $effect(() => {
    const index = selected;
    const element = list;
    if (element === null) return;
    const item = element.querySelector<HTMLElement>(`[data-palette-index="${index}"]`);
    item?.scrollIntoView?.({ block: "nearest" });
  });

  $effect(() => {
    const needle = query.trim();
    const context = ctx;
    if (mode !== "files" || context === null || needle === "") {
      generation += 1;
      files = [];
      searching = false;
      searchError = null;
      return;
    }
    const token = ++generation;
    const nodeId = context.nodeId;
    const workspace = context.localPath;
    const timer = setTimeout(() => {
      void (async () => {
        searching = true;
        searchError = null;
        try {
          const result = await sync.connection.client.workspaceFsSearch(
            nodeId,
            workspace,
            needle,
            50,
          );
          if (token !== generation) return;
          files = result.matches;
        } catch (cause) {
          if (token !== generation) return;
          files = [];
          searchError = errorMessage(cause);
        } finally {
          if (token === generation) searching = false;
        }
      })();
    }, 150);
    return () => clearTimeout(timer);
  });

  function move(delta: number): void {
    if (resultCount === 0) return;
    selected = (selected + delta + resultCount) % resultCount;
  }

  function runSelected(): void {
    if (mode === "commands") {
      const command = filteredCommands[selected];
      if (command === undefined) return;
      onClose();
      command.run();
      return;
    }
    const match = files[selected];
    if (match === undefined) return;
    onClose();
    onOpenFile(match.path);
  }

  function handleKeydown(event: KeyboardEvent): void {
    // An IME composition owns Enter/Escape until it commits or cancels.
    if (event.isComposing) return;
    switch (event.key) {
      case "Escape":
        event.preventDefault();
        onClose();
        break;
      case "ArrowDown":
        event.preventDefault();
        move(1);
        break;
      case "ArrowUp":
        event.preventDefault();
        move(-1);
        break;
      case "Enter":
        event.preventDefault();
        runSelected();
        break;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="fixed inset-0 z-50 flex justify-center bg-black/30 px-2 pt-[12svh] backdrop-blur-[1px]">
  <button
    type="button"
    class="absolute inset-0 cursor-default"
    aria-label={m.common_close()}
    onclick={onClose}
  ></button>
  <div
    class="border-border bg-popover text-popover-foreground relative z-10 flex max-h-[70svh] w-full max-w-xl flex-col overflow-hidden rounded-lg border shadow-2xl"
    role="dialog"
    aria-modal="true"
    aria-label={mode === "commands" ? m.workbench_command_palette() : m.workbench_quick_open()}
    tabindex="-1"
  >
    <div class="border-border flex shrink-0 items-center gap-2 border-b px-3 py-2">
      <SearchIcon class="text-muted-foreground size-4 shrink-0" />
      <input
        bind:this={input}
        bind:value={query}
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-controls={`${id}-listbox`}
        aria-autocomplete="list"
        aria-activedescendant={resultCount > 0 ? `${id}-item-${selected}` : undefined}
        class="min-w-0 flex-1 bg-transparent text-[13px] outline-none"
        placeholder={mode === "commands"
          ? m.workbench_command_placeholder()
          : m.workbench_quick_open_placeholder()}
        aria-label={mode === "commands"
          ? m.workbench_command_placeholder()
          : m.workbench_quick_open_placeholder()}
        autocomplete="off"
        spellcheck="false"
      />
      {#if searching}
        <LoaderCircleIcon class="text-muted-foreground size-3.5 shrink-0 animate-spin" />
      {:else}
        <span class="text-muted-foreground shrink-0 font-mono text-[10px]">esc</span>
      {/if}
    </div>

    <div
      bind:this={list}
      id={`${id}-listbox`}
      role="listbox"
      aria-label={mode === "commands" ? m.workbench_command_palette() : m.workbench_quick_open()}
      class="app-scroll min-h-0 flex-1 overflow-y-auto p-1"
    >
      {#if mode === "commands"}
        {#if filteredCommands.length === 0}
          <p class="text-muted-foreground p-3 text-center text-[12px]">
            {m.workbench_command_empty()}
          </p>
        {:else}
          {#each filteredCommands as command, index (command.id)}
            <button
              type="button"
              role="option"
              id={`${id}-item-${index}`}
              aria-selected={index === selected}
              data-palette-index={index}
              class={cn(
                "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[12px]",
                index === selected ? "bg-accent text-foreground" : "hover:bg-accent/60",
              )}
              onmouseenter={() => (selected = index)}
              onclick={() => {
                onClose();
                command.run();
              }}
            >
              <span class="min-w-0 flex-1 truncate">{command.title}</span>
              {#if command.hint}
                <span class="text-muted-foreground shrink-0 font-mono text-[10px]">
                  {command.hint}
                </span>
              {/if}
            </button>
          {/each}
        {/if}
      {:else}
        {#if searchError !== null}
          <p class="text-destructive p-3 text-center text-[12px]">{searchError}</p>
        {:else if query.trim() === ""}
          <p class="text-muted-foreground p-3 text-center text-[12px]">
            {m.workbench_quick_open_placeholder()}
          </p>
        {:else if files.length === 0 && !searching}
          <p class="text-muted-foreground p-3 text-center text-[12px]">
            {m.workbench_command_empty()}
          </p>
        {:else}
          {#each files as file, index (file.path)}
            <button
              type="button"
              role="option"
              id={`${id}-item-${index}`}
              aria-selected={index === selected}
              data-palette-index={index}
              class={cn(
                "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[12px]",
                index === selected ? "bg-accent text-foreground" : "hover:bg-accent/60",
              )}
              title={file.path}
              onmouseenter={() => (selected = index)}
              onclick={() => {
                onClose();
                onOpenFile(file.path);
              }}
            >
              <span class="min-w-0 flex-1 truncate font-mono">{file.relative_path}</span>
            </button>
          {/each}
        {/if}
      {/if}
    </div>
  </div>
</div>
