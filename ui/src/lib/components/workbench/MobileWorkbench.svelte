<script lang="ts">
  import ChatPaneView from "./ChatPaneView.svelte";
  import NewSessionChat from "#lib/components/session/NewSessionChat.svelte";
  import PaneWelcome from "./PaneWelcome.svelte";
  import WorkbenchTabContent from "./WorkbenchTabContent.svelte";
  import SidebarPanelHost from "./SidebarPanelHost.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import ProblemBadge from "#lib/components/ProblemBadge.svelte";
  import WorkspaceSwitcher from "#lib/components/layout/WorkspaceSwitcher.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { registerOverlay } from "#lib/overlays.ts";
  import { countAttentionSessions } from "#lib/session-status.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import type { DockLauncherId } from "#lib/dock/registry.ts";
  import type { NewSessionLaunchParams } from "#lib/workbench/new-session-draft.ts";
  import { createWorkspaceSwitchFlash } from "#lib/workbench/switch-flash.svelte.ts";
  import { collectTabs, findTab, firstChatTab } from "#lib/workbench/tree.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { WorkbenchSidebarPanelId } from "#lib/workbench/types.ts";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
  import MenuIcon from "@lucide/svelte/icons/menu";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SquareTerminalIcon from "@lucide/svelte/icons/square-terminal";
  import XIcon from "@lucide/svelte/icons/x";

  interface Props {
    workspace: WorkspaceViewData;
    onOpenPalette?: () => void;
    newSessionOpen?: boolean;
    newSessionParams?: NewSessionLaunchParams | null;
    onCloseNewSession?: () => void;
  }

  let {
    workspace,
    onOpenPalette,
    newSessionOpen = false,
    newSessionParams = null,
    onCloseNewSession = () => {},
  }: Props = $props();

  const attentionCount = $derived(
    countAttentionSessions(sync.sessions, (id) => sync.hasUnseenActivity(id)),
  );
  const contentSwitch = createWorkspaceSwitchFlash(220);
  const root = $derived(workbench.root);
  const activeTab = $derived(workbench.activeTab);
  const chatTab = $derived(
    activeTab?.kind === "chat" ? activeTab : root === null ? null : firstChatTab(root),
  );
  const chatSessionId = $derived(chatTab?.kind === "chat" ? chatTab.sessionId : null);

  let panelSheet = $state<WorkbenchSidebarPanelId | null>(null);
  let tabSheetKey = $state<string | null>(null);
  let dismissedKey = $state<string | null>(null);
  let lastActiveTabKey: string | null = null;
  let lastOpenVersion = 0;

  const sheetTab = $derived(
    tabSheetKey === null || root === null ? null : (findTab(root, tabSheetKey)?.tab ?? null),
  );
  const sheetOpen = $derived(panelSheet !== null || sheetTab !== null);
  const activeTool = $derived<DockLauncherId | null>(
    panelSheet === "files" || panelSheet === "changes"
      ? panelSheet
      : sheetTab?.kind === "terminal"
        ? "terminal"
        : null,
  );

  // Opening a file, diff, or terminal anywhere in the workbench projects it as
  // a temporary full-screen sheet. The saved pane tree is untouched.
  $effect(() => {
    const tab = activeTab;
    const version = workbench.tabOpenVersion;
    const key = tab?.key ?? null;
    // Only a new active tab (or an explicit open of the same resource) projects
    // a sheet. Switching sheet panels must not bounce back to the tab.
    if (key === lastActiveTabKey && version === lastOpenVersion) return;
    lastActiveTabKey = key;
    lastOpenVersion = version;
    if (tab === null || tab.kind === "chat" || tab.kind === "welcome") {
      if (tabSheetKey !== null) tabSheetKey = null;
      return;
    }
    if (tab.key === dismissedKey) return;
    panelSheet = null;
    tabSheetKey = tab.key;
  });

  function openPanel(panel: WorkbenchSidebarPanelId): void {
    panelSheet = panel;
    tabSheetKey = null;
    dismissedKey = null;
  }

  function focusFirstTerminal(): void {
    if (root === null) return;
    const terminal = collectTabs(root).find((tab) => tab.kind === "terminal");
    if (terminal !== undefined && workbench.focusTab(terminal.key)) {
      panelSheet = null;
      dismissedKey = null;
      tabSheetKey = terminal.key;
      return;
    }
    const id = workbench.openNewTerminal();
    if (id === null) return;
    panelSheet = null;
    dismissedKey = null;
    tabSheetKey = `terminal:${id}`;
  }

  function openTool(id: DockLauncherId): void {
    if (activeTool === id && sheetOpen) {
      closeSheet();
      return;
    }
    if (id === "terminal") {
      focusFirstTerminal();
      return;
    }
    openPanel(id);
  }

  function closeSheet(): void {
    if (tabSheetKey !== null) dismissedKey = tabSheetKey;
    tabSheetKey = null;
    panelSheet = null;
  }

  // The draft view owns the content area; close any tool sheet first.
  $effect(() => {
    if (!newSessionOpen) return;
    panelSheet = null;
    tabSheetKey = null;
  });

  // The system back gesture closes the sheet, not the workspace or the tab.
  $effect(() => {
    if (!sheetOpen) return;
    return registerOverlay("workbench-sheet", closeSheet);
  });

  function sheetTitle(): string {
    if (panelSheet !== null) {
      switch (panelSheet) {
        case "files":
          return m.dock_files_title();
        case "changes":
          return m.dock_changes_title();
        case "code-search":
          return m.workbench_code_search_title();
      }
    }
    if (sheetTab !== null) {
      switch (sheetTab.kind) {
        case "file":
          return sheetTab.path;
        case "diff":
          return m.dock_changes_title();
        case "terminal":
          return `${m.dock_terminal_title()} ${sheetTab.seq}`;
        case "chat":
          return m.workbench_open_session();
        case "welcome":
          return m.workbench_tab_welcome();
      }
    }
    return m.workbench_workspace();
  }
</script>

<div class="bg-background relative flex h-full min-h-0 w-full flex-col overflow-hidden">
  {#if chatSessionId === null || newSessionOpen}
    <header
      class="wco-titlebar wco-titlebar-bar bg-card/85 border-border relative z-20 flex h-11 shrink-0 items-center gap-1.5 border-b px-3 backdrop-blur"
      inert={sheetOpen}
    >
      <button
        type="button"
        class="hover:bg-accent text-muted-foreground hover:text-foreground relative flex size-7 shrink-0 items-center justify-center rounded-md border"
        onclick={() => layoutState.setMobileDrawer(true)}
        title={m.shell_open_menu()}
        aria-label={m.shell_open_menu()}
      >
        <MenuIcon class="size-4" />
        {#if attentionCount > 0}
          <span
            class="bg-destructive text-destructive-foreground absolute -top-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full px-1 text-[10px] leading-none font-bold"
          >
            {attentionCount > 99 ? "99+" : attentionCount}
          </span>
        {/if}
      </button>

      <div class="flex min-w-0 flex-1 items-center">
        <WorkspaceSwitcher
          current={{ nodeId: workspace.nodeId, localPath: workspace.localPath }}
          variant="compact"
          class="max-w-full"
        />
      </div>

      <div class="flex shrink-0 items-center gap-1">
        <ProblemBadge class="h-7 min-w-7 px-1.5" />
        {#if newSessionOpen}
          <button
            type="button"
            class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border"
            onclick={onCloseNewSession}
            title={m.common_close()}
            aria-label={m.common_close()}
          >
            <XIcon class="size-4" />
          </button>
        {:else}
          {#if onOpenPalette}
            <button
              type="button"
              class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border"
              onclick={onOpenPalette}
              title={m.workbench_command_palette()}
              aria-label={m.workbench_command_palette()}
            >
              <SearchIcon class="size-4" />
            </button>
          {/if}
          <button
            type="button"
            class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border"
            onclick={() => workbench.openNewTerminal()}
            title={m.workbench_new_terminal()}
            aria-label={m.workbench_new_terminal()}
          >
            <SquareTerminalIcon class="size-4" />
          </button>
          <button
            type="button"
            class="hover:bg-accent text-muted-foreground hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border"
            onclick={workspace.onNewSession}
            title={m.shell_new_session()}
            aria-label={m.shell_new_session()}
          >
            <PlusIcon class="size-4" />
          </button>
        {/if}
      </div>
    </header>
  {/if}

  <div class="relative flex min-h-0 flex-1 flex-col overflow-hidden">
    <div
      class="relative flex min-h-0 flex-1 flex-col overflow-hidden"
      inert={sheetOpen || newSessionOpen}
    >
      {#key contentSwitch.token}
        {#if contentSwitch.active}
          <div
            aria-hidden="true"
            class="workspace-content-switch pointer-events-none absolute inset-0 z-20"
          ></div>
        {/if}
      {/key}
      {#if chatSessionId !== null}
        <ChatPaneView
          sessionId={chatSessionId}
          showDock
          showSidebarToggle={false}
          {activeTool}
          onToggleTool={openTool}
        />
      {:else}
        <PaneWelcome
          projectName={workspace.projectName}
          projectId={workspace.projectId}
          nodeId={workspace.nodeId}
          localPath={workspace.localPath}
          branch={workspace.branch}
          node={workspace.node}
          sessions={workspace.sessions}
          full
          onNewSession={workspace.onNewSession}
          onOpenSession={workspace.onOpenSession}
        />
      {/if}
    </div>

    {#if newSessionOpen}
      <div class="bg-background absolute inset-0 z-30 flex min-h-0 flex-col overflow-hidden">
        <div class="min-h-0 flex-1 overflow-y-auto">
          {#key newSessionParams}
            <NewSessionChat initialParams={newSessionParams} />
          {/key}
        </div>
      </div>
    {/if}
  </div>

  {#if sheetOpen}
    <div class="bg-background absolute inset-0 z-40 flex flex-col overflow-hidden">
      <header
        class="bg-card/85 border-border flex h-11 shrink-0 items-center gap-1 border-b px-2 backdrop-blur"
      >
        <button
          type="button"
          class="text-muted-foreground hover:bg-accent hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md transition-colors"
          title={m.common_close()}
          aria-label={m.common_close()}
          onclick={closeSheet}
        >
          <XIcon class="size-4" />
        </button>
        <h2 class="min-w-0 flex-1 truncate font-mono text-[12px]">{sheetTitle()}</h2>
        <div class="border-border flex shrink-0 items-center rounded-md border p-0.5">
          {#each [{ id: "files" as WorkbenchSidebarPanelId, label: m.dock_files_title(), icon: FolderTreeIcon }, { id: "changes" as WorkbenchSidebarPanelId, label: m.dock_changes_title(), icon: FileCodeIcon }, { id: "code-search" as WorkbenchSidebarPanelId, label: m.workbench_code_search_title(), icon: SearchIcon }] as tool (tool.id)}
            {@const Icon = tool.icon}
            <button
              type="button"
              class={cn(
                "flex size-6 items-center justify-center rounded-sm transition-colors",
                panelSheet === tool.id
                  ? "bg-signal-soft text-signal"
                  : "text-muted-foreground hover:bg-accent hover:text-foreground",
              )}
              title={tool.label}
              aria-label={tool.label}
              aria-pressed={panelSheet === tool.id}
              onclick={() => openPanel(tool.id)}
            >
              <Icon class="size-3.5" />
            </button>
          {/each}
          <button
            type="button"
            class={cn(
              "flex size-6 items-center justify-center rounded-sm transition-colors",
              sheetTab?.kind === "terminal"
                ? "bg-signal-soft text-signal"
                : "text-muted-foreground hover:bg-accent hover:text-foreground",
            )}
            title={m.workbench_new_terminal()}
            aria-label={m.workbench_new_terminal()}
            aria-pressed={sheetTab?.kind === "terminal"}
            onclick={focusFirstTerminal}
          >
            <SquareTerminalIcon class="size-3.5" />
          </button>
        </div>
      </header>

      <div class="relative flex min-h-0 flex-1 flex-col overflow-hidden">
        {#if panelSheet !== null}
          <SidebarPanelHost panel={panelSheet} onNavigate={closeSheet} />
        {:else if sheetTab !== null}
          <WorkbenchTabContent tab={sheetTab} active full={false} {workspace} />
        {/if}
      </div>
    </div>
  {/if}
</div>
