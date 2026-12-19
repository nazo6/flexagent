/**
 * Short highlight after a direct workspace switch.
 *
 * Workspace indicators flash once when `WorkbenchStore.switchVersion` changes
 * so a restored layout has a visible cause. Reduced-motion users still get a
 * static highlight while the flag is set; the CSS handles that distinction.
 */
import { workbench } from "./store.svelte.ts";

/** Matches the `.workspace-switch-flash` animation duration in `app.css`. */
const DEFAULT_FLASH_MS = 1200;

export interface WorkspaceSwitchFlash {
  /** Whether the indicator should currently show the flash highlight. */
  readonly active: boolean;
  /** Increments for each flash so keyed animations can restart. */
  readonly token: number;
}

/** Creates one indicator's flash state during component initialization. */
export function createWorkspaceSwitchFlash(durationMs = DEFAULT_FLASH_MS): WorkspaceSwitchFlash {
  let active = $state(false);
  let token = $state(0);
  let seen = workbench.switchVersion;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function startRemaining(): void {
    const remaining = durationMs - (Date.now() - workbench.lastSwitchAt);
    if (remaining <= 0) {
      active = false;
      return;
    }
    active = true;
    token += 1;
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => {
      active = false;
      timer = null;
    }, remaining);
  }

  // A restored layout can remount the indicator (for example when the next
  // workspace switches between a single pane and a split); keep the cue.
  if (workbench.lastSwitchAt > 0) startRemaining();

  $effect(() => {
    const version = workbench.switchVersion;
    if (version !== seen) {
      seen = version;
      startRemaining();
    }
    return () => {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
    };
  });

  return {
    get active() {
      return active;
    },
    get token() {
      return token;
    },
  };
}
