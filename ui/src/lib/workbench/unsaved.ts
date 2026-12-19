/**
 * Tracks editors with unsaved buffers so a tab close or navigation can ask
 * before the draft is thrown away. The callback is evaluated lazily because
 * the component owns the dirty flag.
 */
const dirtyByTab = new Map<string, () => boolean>();

/** Registers (or clears with `null`) the dirty check for a tab key. */
export function trackUnsaved(tabKey: string, isDirty: (() => boolean) | null): void {
  if (isDirty === null) {
    dirtyByTab.delete(tabKey);
  } else {
    dirtyByTab.set(tabKey, isDirty);
  }
}

/** Whether the tab currently holds an unsaved buffer. */
export function hasUnsaved(tabKey: string): boolean {
  return dirtyByTab.get(tabKey)?.() === true;
}

/** Whether any open editor holds an unsaved buffer. */
export function hasAnyUnsaved(): boolean {
  for (const isDirty of dirtyByTab.values()) {
    if (isDirty()) return true;
  }
  return false;
}
