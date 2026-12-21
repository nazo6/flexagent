<script lang="ts">
  import { page } from "$app/state";
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { cn } from "#lib/utils.ts";
  import EllipsisIcon from "@lucide/svelte/icons/ellipsis";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import HistoryIcon from "@lucide/svelte/icons/history";
  import PuzzleIcon from "@lucide/svelte/icons/puzzle";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import { pluginStore } from "#lib/plugins/store.svelte.ts";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  let open = $state(false);

  const path = $derived(page.url.pathname);

  const pluginItems = $derived(
    pluginStore.uiPanels.map((plugin) => {
      const href = `/plugins/${encodeURIComponent(plugin.manifest.id)}`;
      return {
        href,
        label: plugin.manifest.ui?.title ?? plugin.manifest.name,
        icon: PuzzleIcon,
        active: path === href,
      };
    }),
  );

  const items = $derived([
    {
      href: "/projects",
      label: m.shell_projects(),
      icon: FolderGit2Icon,
      active: path.startsWith("/projects"),
    },
    {
      href: "/external",
      label: m.shell_external_sessions(),
      icon: HistoryIcon,
      active: path === "/external",
    },
    {
      href: "/search",
      label: m.shell_session_search(),
      icon: SearchIcon,
      active: path.startsWith("/search"),
    },
    ...pluginItems,
    {
      href: "/settings",
      label: m.shell_settings(),
      icon: SettingsIcon,
      active: path.startsWith("/settings"),
    },
  ]);

  function close(): void {
    open = false;
    onNavigate?.();
  }
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}
      <button
        {...props}
        type="button"
        class={cn(
          "text-muted-foreground hover:bg-accent/50 hover:text-foreground flex w-auto shrink-0 items-center gap-1.5 rounded-md px-1.5 py-1 text-left text-[11px] font-medium transition-colors",
          open && "bg-accent/50 text-foreground",
        )}
        title={m.shell_app_menu()}
        aria-label={m.shell_app_menu()}
      >
        <EllipsisIcon class="size-3.5 shrink-0" />
        <span class="truncate">{m.shell_more()}</span>
      </button>
    {/snippet}
  </Popover.Trigger>
  <Popover.Content align="start" class="w-56 gap-0 p-1">
    {#each items as item (item.href)}
      {@const Icon = item.icon}
      <a
        href={item.href}
        onclick={close}
        aria-current={item.active ? "page" : undefined}
        class={cn(
          "flex items-center gap-2 rounded-md px-2 py-1.5 text-[12px] transition-colors",
          item.active
            ? "bg-selection text-foreground font-semibold"
            : "text-muted-foreground hover:bg-accent hover:text-foreground",
        )}
      >
        <Icon class="size-3.5 shrink-0" />
        <span class="truncate">{item.label}</span>
      </a>
    {/each}
  </Popover.Content>
</Popover.Root>
