<script lang="ts">
  import DesktopWorkbench from "./DesktopWorkbench.svelte";
  import MobileWorkbench from "./MobileWorkbench.svelte";
  import type { WorkspaceViewData } from "./context.ts";
  import type { NodeSummary, SessionSummary } from "#lib/generated/bindings.ts";
  import { uiTraits } from "#lib/ui-traits.svelte.ts";
  import { PRESET_ORDER } from "#lib/workbench/presets.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";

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
   * Alt+Arrow word motion) stay with the terminal.
   */
  function handleKeydown(event: KeyboardEvent): void {
    if (uiTraits.overlayPanels || isTypingTarget(event.target)) return;
    if (!(event.metaKey || event.ctrlKey) || !event.shiftKey) return;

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

<svelte:window onkeydown={handleKeydown} />

{#if uiTraits.overlayPanels}
  <MobileWorkbench {workspace} />
{:else}
  <DesktopWorkbench {workspace} />
{/if}
