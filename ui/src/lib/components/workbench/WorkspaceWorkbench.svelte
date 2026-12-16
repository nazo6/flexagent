<script lang="ts">
  import CommandPalette from "./CommandPalette.svelte";
  import DesktopWorkbench from "./DesktopWorkbench.svelte";
  import MobileWorkbench from "./MobileWorkbench.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import type { NodeSummary, SessionSummary } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { uiTraits } from "#lib/ui-traits.svelte.ts";
  import { commandRegistry, type WorkbenchCommand } from "#lib/workbench/commands.svelte.ts";
  import { presetLabel, sidebarPanelLabel } from "#lib/workbench/labels.ts";
  import type { NewSessionLaunchParams } from "#lib/workbench/new-session-draft.ts";
  import { PRESET_ORDER } from "#lib/workbench/presets.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { WorkbenchSidebarPanelId } from "#lib/workbench/types.ts";
  import { hasAnyUnsaved } from "#lib/workbench/unsaved.ts";
  import { beforeNavigate } from "$app/navigation";

  interface Props {
    projectName: string | null;
    projectId: string | null;
    nodeId: string;
    localPath: string;
    branch: string | null;
    node: NodeSummary | null;
    sessions: SessionSummary[];
    onNewSession: () => void;
    onOpenSession: (sessionId: string) => void;
    newSessionOpen?: boolean;
    newSessionParams?: NewSessionLaunchParams | null;
    onCloseNewSession?: () => void;
  }

  let {
    projectName,
    projectId,
    nodeId,
    localPath,
    branch,
    node,
    sessions,
    onNewSession,
    onOpenSession,
    newSessionOpen = false,
    newSessionParams = null,
    onCloseNewSession = () => {},
  }: Props = $props();

  const workspace = $derived<WorkspaceViewData>({
    projectName,
    projectId,
    nodeId,
    localPath,
    branch,
    node,
    sessions,
    onNewSession,
    onOpenSession,
  });

  const ctx = $derived({ nodeId, localPath });

  let paletteMode = $state<"commands" | "files" | null>(null);

  // The draft view owns the main area; do not leave a palette over it when it
  // opens and do not let workbench shortcuts rearrange the hidden layout.
  $effect(() => {
    if (newSessionOpen) paletteMode = null;
  });

  const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad|iPod/.test(navigator.platform);
  const mod = isMac ? "⌘" : "Ctrl+";
  const shift = isMac ? "⇧" : "Shift+";

  function shortcut(key: string): string {
    return `${mod}${shift}${key}`;
  }

  $effect(() => {
    commandRegistry.register("workbench", buildCommands());
    return () => commandRegistry.unregister("workbench");
  });

  function buildCommands(): WorkbenchCommand[] {
    const activePane = workbench.activePane;
    const maximized = workbench.maximizedPaneId !== null;
    const commands: WorkbenchCommand[] = [
      {
        id: "quick-open",
        title: m.workbench_quick_open(),
        hint: `${mod}P`,
        keywords: "file open jump goto",
        run: () => (paletteMode = "files"),
      },
      {
        id: "new-terminal",
        title: m.workbench_new_terminal(),
        keywords: "shell pty",
        run: () => workbench.openNewTerminal(),
      },
      {
        id: "new-session",
        title: m.shell_new_session(),
        keywords: "agent chat",
        run: onNewSession,
      },
      {
        id: "split-right",
        title: m.workbench_split_right(),
        hint: shortcut("→"),
        keywords: "pane vertical",
        run: () => workbench.splitPane("horizontal"),
      },
      {
        id: "split-down",
        title: m.workbench_split_down(),
        hint: shortcut("↓"),
        keywords: "pane horizontal",
        run: () => workbench.splitPane("vertical"),
      },
      {
        id: "maximize",
        title: maximized ? m.workbench_restore_pane() : m.workbench_maximize_pane(),
        hint: shortcut("M"),
        keywords: "pane zoom focus",
        run: () => {
          if (activePane !== null) workbench.toggleMaximize(activePane.id);
        },
      },
      {
        id: "join",
        title: m.workbench_join_pane(),
        keywords: "pane merge collapse",
        run: () => workbench.joinPane(),
      },
    ];

    PRESET_ORDER.forEach((preset, index) => {
      commands.push({
        id: `preset-${preset}`,
        title: `${m.workbench_presets()}: ${presetLabel(preset)}`,
        hint: shortcut(String(index + 1)),
        keywords: `layout perspective ${preset}`,
        run: () => workbench.applyPreset(preset),
      });
    });

    (["workspaces", "files", "changes", "code-search"] as WorkbenchSidebarPanelId[]).forEach(
      (panel) => {
        commands.push({
          id: `panel-${panel}`,
          title: sidebarPanelLabel(panel),
          keywords: "sidebar panel show",
          run: () => workbench.setSidebarPanel(panel),
        });
      },
    );

    return commands;
  }

  function openPalette(mode: "commands" | "files"): void {
    // Pressing the same shortcut again closes the palette.
    paletteMode = paletteMode === mode ? null : mode;
  }

  /**
   * Unsaved editor buffers survive a cancelled navigation; the confirm runs
   * for any in-app route change, not only a page unload.
   */
  beforeNavigate(({ cancel, shallow }) => {
    // Shallow updates only rewrite the URL (for example `?session=`); they do
    // not leave the workspace, so unsaved buffers are safe.
    if (shallow) return;
    if (hasAnyUnsaved() && !window.confirm(m.dock_file_unsaved_close())) cancel();
  });

  function isTypingTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    // The terminal owns plain keys; only the Ctrl/Cmd+Shift guard below runs.
    if (target.closest("[data-terminal]") !== null) return false;
    return (
      target.isContentEditable ||
      target.tagName === "INPUT" ||
      target.tagName === "TEXTAREA" ||
      target.tagName === "SELECT"
    );
  }

  /**
   * Terminal-first shortcuts: the workbench only captures Ctrl/Cmd+Shift
   * combinations, so shell editing keys (Ctrl+W / Ctrl+T / Ctrl+N and plain
   * Alt+Arrow word motion) stay with the terminal. The command palette and
   * quick open are the exception: they also work while an editor has focus.
   */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (newSessionOpen) return;
    if (uiTraits.overlayPanels) return;
    if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
    const key = event.key.toLowerCase();
    const inTerminal =
      event.target instanceof HTMLElement && event.target.closest("[data-terminal]") !== null;

    if (!inTerminal) {
      if ((event.shiftKey && key === "p") || (!event.shiftKey && key === "k")) {
        event.preventDefault();
        openPalette("commands");
        return;
      }
      if ((event.shiftKey && key === "o") || (!event.shiftKey && key === "p")) {
        event.preventDefault();
        openPalette("files");
        return;
      }
    } else if (event.shiftKey && (key === "p" || key === "o")) {
      // Plain Ctrl/Cmd+P and Ctrl/Cmd+K belong to the shell; the Shift forms
      // are explicit workbench shortcuts and also work from a terminal.
      event.preventDefault();
      openPalette(key === "p" ? "commands" : "files");
      return;
    }

    if (!event.shiftKey || isTypingTarget(event.target)) return;

    if (event.key === "ArrowRight") {
      event.preventDefault();
      workbench.splitPane("horizontal");
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      workbench.splitPane("vertical");
      return;
    }
    if (event.key.toLowerCase() === "m") {
      event.preventDefault();
      const pane = workbench.activePane;
      if (pane !== null) workbench.toggleMaximize(pane.id);
      return;
    }

    const digit = /^Digit([1-4])$/.exec(event.code);
    const index = digit?.[1] === undefined ? -1 : Number(digit[1]) - 1;
    const preset = PRESET_ORDER[index];
    if (preset !== undefined) {
      event.preventDefault();
      workbench.applyPreset(preset);
    }
  }
</script>

<svelte:window onkeydowncapture={handleKeydown} />

{#if uiTraits.overlayPanels}
  <MobileWorkbench
    {workspace}
    onOpenPalette={() => openPalette("commands")}
    {newSessionOpen}
    {newSessionParams}
    {onCloseNewSession}
  />
{:else}
  <DesktopWorkbench
    {workspace}
    onOpenPalette={() => openPalette("commands")}
    {newSessionOpen}
    {newSessionParams}
    {onCloseNewSession}
  />
{/if}

{#if paletteMode !== null}
  <CommandPalette
    mode={paletteMode}
    {ctx}
    commands={commandRegistry.commands}
    onClose={() => (paletteMode = null)}
    onOpenFile={(path) => workbench.openFile(path, { preview: false })}
  />
{/if}
