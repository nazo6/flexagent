/**
 * Kill hooks for mounted terminal views.
 *
 * A terminal tab is closed from the tab bar, outside the component that owns
 * the PTY socket. Views register a hook keyed by workspace + terminal id so the
 * close path can send the kill message before the tab disappears.
 */

const hooks = new Map<string, () => void>();

export function terminalHookKey(nodeId: string, localPath: string, terminalId: string): string {
  return `${nodeId}\u0000${localPath}\u0000${terminalId}`;
}

export function registerTerminalHook(key: string, kill: () => void): () => void {
  hooks.set(key, kill);
  return () => {
    if (hooks.get(key) === kill) hooks.delete(key);
  };
}

export function killTerminal(key: string): void {
  const hook = hooks.get(key);
  hooks.delete(key);
  hook?.();
}
