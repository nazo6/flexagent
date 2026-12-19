// @vitest-environment jsdom
import { flushSync, mount, unmount } from "svelte";
import { resetMode, setMode } from "mode-watcher";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const highlightCalls = vi.hoisted(() => [] as boolean[]);
vi.mock("#lib/highlight.ts", () => ({
  enhanceCodeBlocks: vi.fn(async (_root: ParentNode, dark: boolean) => {
    highlightCalls.push(dark);
  }),
}));

import MarkdownText from "./MarkdownText.svelte";

describe("MarkdownText highlight theme", () => {
  beforeEach(() => {
    localStorage.clear();
    highlightCalls.length = 0;
    setMode("light");
  });

  afterEach(() => {
    resetMode();
  });

  it("re-highlights code fences when the app theme changes", async () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(MarkdownText, {
      target,
      props: { text: "```\ncode\n```" },
    });
    try {
      flushSync();
      await vi.waitFor(() => expect(highlightCalls).toEqual([false]));

      setMode("dark");
      flushSync();

      await vi.waitFor(() => expect(highlightCalls).toEqual([false, true]));
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
