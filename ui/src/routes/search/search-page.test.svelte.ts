import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { connection, sync } from "#lib/stores/app.svelte.ts";
import type { SearchHit } from "#lib/generated/bindings.ts";
import SearchPage from "./+page.svelte";

function hit(nodeSeq: number, snippet: string): SearchHit {
  return {
    session_id: `session-${nodeSeq}`,
    event_id: `event-${nodeSeq}`,
    node_seq: nodeSeq,
    event_type: "user_message",
    snippet,
    created_at: 0,
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function submitForm(target: HTMLElement, query: string): void {
  const input = target.querySelector<HTMLInputElement>("input");
  const form = target.querySelector<HTMLFormElement>("form");
  if (input === null || form === null) throw new Error("search form missing");
  input.value = query;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  flushSync();
}

describe("search page", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    sync.sessions = [];
  });

  it("keeps the newest query when an earlier search resolves later", async () => {
    const first = deferred<SearchHit[]>();
    const second = deferred<SearchHit[]>();
    const search = vi.spyOn(connection.client, "search");
    search.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(SearchPage, { target });
    try {
      flushSync();
      submitForm(target, "first");
      await vi.waitFor(() => expect(search).toHaveBeenCalledTimes(1));
      submitForm(target, "second");
      await vi.waitFor(() => expect(search).toHaveBeenCalledTimes(2));

      second.resolve([hit(2, "second result")]);
      await vi.waitFor(() => expect(target.textContent).toContain("second result"));

      first.resolve([hit(1, "first result")]);
      await Promise.resolve();
      flushSync();
      expect(target.textContent).toContain("second result");
      expect(target.textContent).not.toContain("first result");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
