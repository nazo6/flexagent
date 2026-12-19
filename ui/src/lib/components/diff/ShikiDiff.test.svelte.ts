import { flushSync, mount, unmount } from "svelte";
import { resetMode, setMode } from "mode-watcher";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("#lib/highlight.ts", () => ({
  highlightUnifiedDiff: vi.fn(async (diff: string, dark: boolean) => {
    const theme = dark ? "github-dark" : "github-light";
    return `<pre class="shiki ${theme}">${diff}</pre>`;
  }),
}));

import ShikiDiff from "./ShikiDiff.svelte";

describe("ShikiDiff theme", () => {
  beforeEach(() => {
    localStorage.clear();
    setMode("light");
  });

  afterEach(() => {
    resetMode();
  });

  it("re-highlights the diff when the app theme changes", async () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(ShikiDiff, {
      target,
      props: { diff: "@@ -1 +1 @@\n-old\n+new\n" },
    });
    try {
      flushSync();
      await vi.waitFor(() => expect(target.querySelector(".shiki.github-light")).not.toBeNull());

      setMode("dark");
      flushSync();

      await vi.waitFor(() => expect(target.querySelector(".shiki.github-dark")).not.toBeNull());
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
