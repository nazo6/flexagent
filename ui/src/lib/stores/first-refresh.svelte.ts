/**
 * One initial list refresh per mounted route.
 *
 * Project and workspace pages serve deep links that can arrive before the first
 * `refreshAll` finishes. They must distinguish "still loading" from "does not
 * exist", so they wait for this refresh. `refreshAll` is shared across callers,
 * so several routes (and the sync start path) still make one round trip.
 */
import { connection, sync } from "./app.svelte.ts";

export interface FirstRefresh {
  /** Whether the initial refresh settled (or authentication is not required). */
  readonly ready: boolean;
}

/** Starts the first refresh on mount and reports when it settled. */
export function createFirstRefresh(): FirstRefresh {
  let ready = $state(false);
  let started = false;

  $effect(() => {
    if (started) return;
    if (!connection.authenticated) {
      if (connection.ready) ready = true;
      return;
    }
    started = true;
    void sync.refreshAll().finally(() => {
      ready = true;
    });
  });

  return {
    get ready() {
      return ready;
    },
  };
}
