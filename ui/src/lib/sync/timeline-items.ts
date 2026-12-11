/**
 * Timeline items for one session.
 *
 * Chat, changes and diff surfaces all render the same session timeline (tool
 * diffs, messages, thoughts). Building the item list in one place keeps the
 * eleven sources in step when one of them changes.
 */

import { sync } from "#lib/stores/app.svelte.ts";
import { buildTimelineItems, type TimelineItem } from "./reducer.ts";

/** Builds the display items for `sessionId` (empty when it has no timeline). */
export function timelineItemsFor(sessionId: string): TimelineItem[] {
  const timeline = sync.timelineFor(sessionId);
  return buildTimelineItems({
    sessionId,
    events: timeline.events,
    messageDeltas: timeline.messageDeltas,
    thoughtDeltas: timeline.thoughtDeltas,
    subagentByMessage: timeline.subagentByMessage,
    subagentByThought: timeline.subagentByThought,
    toolProgress: timeline.toolProgress,
    terminalDeltas: timeline.terminalDeltas,
    thoughtTimes: timeline.thoughtTimes,
    streamKeys: timeline.streamKeys,
    pendingPrompts: sync.pendingPrompts,
  });
}
