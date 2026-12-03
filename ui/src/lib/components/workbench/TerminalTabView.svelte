<script lang="ts">
  import TerminalView from "#lib/components/terminal/TerminalView.svelte";
  import type { TerminalTab, WorkbenchContext } from "#lib/workbench/types.ts";
  import { registerTerminalHook, terminalHookKey } from "#lib/workbench/terminal-hooks.ts";

  interface Props {
    ctx: WorkbenchContext;
    tab: TerminalTab;
    active: boolean;
    sessionId: string | null;
  }

  let { ctx, tab, active, sessionId }: Props = $props();
</script>

<TerminalView
  {sessionId}
  nodeId={ctx.nodeId}
  path={ctx.localPath}
  terminalId={tab.terminalId}
  fill
  {active}
  onregister={(kill) => {
    const key = terminalHookKey(ctx.nodeId, ctx.localPath, tab.terminalId);
    registerTerminalHook(key, kill);
  }}
/>
