/**
 * Resolves session IDs to their canonical workspace URL.
 *
 * Components such as the audit log and fork-origin badge only know a session
 * ID. With `/sessions/[id]` removed, they either use the loaded session
 * aggregate or fetch it once before navigating.
 */

import { goto } from "$app/navigation";
import type { SessionSummary } from "#lib/generated/bindings.ts";
import { sync } from "#lib/stores/app.svelte.ts";
import { problems } from "#lib/stores/problems.svelte.ts";
import { sessionWorkspaceRoute } from "./route.ts";

/** Returns the loaded session aggregate, or `null` when it is outside the loaded pages. */
function loadedSession(sessionId: string): SessionSummary | null {
  return sync.sessions.find((session) => session.session_id === sessionId) ?? null;
}

function navigateToSession(
  session: SessionSummary,
  seq: number | undefined,
  options: { replace?: boolean },
): Promise<void> {
  // The route helper is the single canonical URL builder (typed `resolve` cannot
  // express the Base64url project/path segments without duplicating it).
  // eslint-disable-next-line svelte/no-navigation-without-resolve
  return goto(sessionWorkspaceRoute(session, seq), options);
}

/**
 * Opens a session's workspace tab, fetching the aggregate when it is not loaded.
 *
 * Returns `false` when the aggregate could not be loaded or navigation failed,
 * so callers that consume form state can keep it for a retry.
 */
export async function openSessionById(
  sessionId: string,
  seq?: number,
  options: { replace?: boolean } = {},
): Promise<boolean> {
  const session = loadedSession(sessionId);
  try {
    if (session !== null) {
      await navigateToSession(session, seq, options);
      return true;
    }
    const detail = await sync.connection.client.sessionDetail(sessionId);
    sync.rememberSession(detail.session);
    await navigateToSession(detail.session, seq, options);
    return true;
  } catch (error) {
    problems.report("open session", error);
    return false;
  }
}
