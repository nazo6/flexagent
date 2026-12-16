// @vitest-environment jsdom
// DOMPurify needs a real DOM (see markdown.test.ts).
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import MarkdownText from "./MarkdownText.svelte";
import { workbench } from "#lib/workbench/store.svelte.ts";
import type { FileTab } from "#lib/workbench/types.ts";

let component: ReturnType<typeof mount> | null = null;

function render(text: string, baseDir: string | null = null): HTMLElement {
  const target = document.createElement("div");
  document.body.append(target);
  component = mount(MarkdownText, { target, props: { text, fileBaseDir: baseDir } });
  flushSync();
  return target;
}

function click(anchor: HTMLElement, button = 0): MouseEvent {
  const event = new MouseEvent(button === 0 ? "click" : "auxclick", {
    bubbles: true,
    cancelable: true,
    button,
  });
  anchor.dispatchEvent(event);
  return event;
}

function activeFile(): FileTab | null {
  const tab = workbench.activeTab;
  return tab?.kind === "file" ? tab : null;
}

beforeEach(() => {
  localStorage.clear();
  workbench.workspaces = {};
  workbench.currentKey = null;
  workbench.setContext({ nodeId: "node-1", localPath: "/repo" });
});

afterEach(() => {
  if (component !== null) unmount(component);
  component = null;
  document.body.replaceChildren();
  workbench.setContext(null);
});

describe("MarkdownText file links", () => {
  it("repaints at the throttle interval while streaming text keeps arriving", () => {
    vi.useFakeTimers();
    const target = document.createElement("div");
    document.body.append(target);
    const props = $state({ text: "start", streaming: true });
    const streamingComponent = mount(MarkdownText, { target, props });
    try {
      flushSync();
      expect(target.textContent).toContain("start");

      vi.advanceTimersByTime(10);
      props.text = "start one";
      flushSync();
      expect(target.textContent).toContain("start one");

      vi.advanceTimersByTime(10);
      props.text = "start one two";
      flushSync();
      // Still inside the interval: the intermediate delta is coalesced.
      expect(target.textContent).not.toContain("start one two");

      vi.advanceTimersByTime(70);
      flushSync();
      expect(target.textContent).toContain("start one two");
    } finally {
      unmount(streamingComponent);
      target.remove();
      vi.useRealTimers();
    }
  });

  it("opens a relative file link in the workbench", () => {
    const target = render("[main](src/main.ts#L12)");
    const anchor = target.querySelector("a");
    if (anchor === null) throw new Error("missing anchor");

    const event = click(anchor);

    expect(event.defaultPrevented).toBe(true);
    expect(activeFile()?.path).toBe("/repo/src/main.ts");
    expect(activeFile()?.line).toBe(12);
  });

  it("uses the base directory for links inside a Markdown preview", () => {
    const target = render("[main](../src/main.ts)", "/repo/docs");
    const anchor = target.querySelector("a");
    if (anchor === null) throw new Error("missing anchor");

    click(anchor);

    expect(activeFile()?.path).toBe("/repo/src/main.ts");
  });

  it("opens a file URI with a middle click", () => {
    const target = render("[main](file:///repo/src/main.ts)");
    const anchor = target.querySelector("a");
    if (anchor === null) throw new Error("missing anchor");

    const event = click(anchor, 1);

    expect(event.defaultPrevented).toBe(true);
    expect(activeFile()?.path).toBe("/repo/src/main.ts");
  });

  it("opens a Windows path link", () => {
    workbench.setContext({ nodeId: "node-1", localPath: "C:\\repo" });
    const target = render("[main](C:\\repo\\src\\main.ts)");
    const anchor = target.querySelector("a");
    if (anchor === null) throw new Error("missing anchor");

    click(anchor);

    expect(activeFile()?.path).toBe("C:\\repo\\src\\main.ts");
  });

  it("leaves web links to the browser", () => {
    const target = render("[site](https://example.com)");
    const anchor = target.querySelector("a");
    if (anchor === null) throw new Error("missing anchor");

    const event = click(anchor);

    expect(event.defaultPrevented).toBe(false);
    expect(activeFile()).toBeNull();
  });

  it("opens a relative link when the node is reached through the hub", () => {
    const target = render("[main](src/main.ts)");
    const anchor = target.querySelector("a");
    if (anchor === null) throw new Error("missing anchor");

    const event = click(anchor);

    expect(event.defaultPrevented).toBe(true);
    expect(activeFile()?.path).toBe("/repo/src/main.ts");
  });
});
