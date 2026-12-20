import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it } from "vitest";
import type { ToolItem } from "#lib/chat-groups.ts";
import { m } from "#lib/paraglide/messages.js";
import ToolCallGroup from "./ToolCallGroup.svelte";

function tool(overrides: Partial<ToolItem> = {}): ToolItem {
  return {
    kind: "tool",
    key: "tool:t1",
    seq: 1,
    createdAt: 0,
    toolCallId: "t1",
    title: "cargo test",
    toolKind: "execute",
    status: "in_progress",
    locations: [],
    diff: null,
    rawOutput: null,
    terminalId: null,
    subagentId: null,
    ...overrides,
  };
}

function renderStopUnavailable(tools: ToolItem[], sessionStopped = false): string | null {
  const target = document.createElement("div");
  document.body.appendChild(target);
  const component = mount(ToolCallGroup, {
    target,
    props: { tools, sessionStopped },
  });
  flushSync();
  try {
    return target.querySelector<HTMLElement>("[data-stop-unavailable]")?.textContent ?? null;
  } finally {
    unmount(component);
    target.remove();
  }
}

describe("ToolCallGroup stop availability", () => {
  it("marks active agent-managed commands as not individually stoppable", () => {
    const label = renderStopUnavailable([tool()]);
    expect(label).toContain(m.chat_tool_stop_unavailable());
  });

  it("shows the marker while the command is pending", () => {
    const label = renderStopUnavailable([tool({ status: "pending" })]);
    expect(label).toContain(m.chat_tool_stop_unavailable());
  });

  it("does not show the marker for fxg-owned ACP terminals", () => {
    expect(renderStopUnavailable([tool({ terminalId: "term-1" })])).toBeNull();
  });

  it("does not show the marker after the command finished", () => {
    expect(renderStopUnavailable([tool({ status: "completed" })])).toBeNull();
    expect(renderStopUnavailable([tool({ status: "failed" })])).toBeNull();
  });

  it("does not show the marker for non-command tools", () => {
    expect(renderStopUnavailable([tool({ toolKind: "read" })])).toBeNull();
  });

  it("does not show the marker when the session is stopped", () => {
    expect(renderStopUnavailable([tool()], true)).toBeNull();
  });
});
