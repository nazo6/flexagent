import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FileDiff, WorkspaceDiffResponse } from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import { sync } from "#lib/stores/app.svelte.ts";
import DiffPane from "./DiffPane.svelte";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function diffResponse(path: string): WorkspaceDiffResponse {
  const file: FileDiff = {
    path,
    old_text: null,
    new_text: null,
    unified_diff: "",
    additions: 1,
    deletions: 0,
  };
  return {
    scope: "uncommitted",
    base_branch: "main",
    head_commit: "abc12345",
    files: [file],
    truncated: false,
  };
}

function scopeButton(target: HTMLElement, label: string): HTMLButtonElement | null {
  return (
    Array.from(target.querySelectorAll<HTMLButtonElement>("button")).find((button) =>
      button.textContent?.includes(label),
    ) ?? null
  );
}

describe("DiffPane", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("ignores an older worktree diff after switching scopes", async () => {
    const first = deferred<WorkspaceDiffResponse>();
    const second = deferred<WorkspaceDiffResponse>();
    const sessionDiff = vi.spyOn(sync.connection.client, "sessionDiff");
    sessionDiff.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const target = document.createElement("div");
    document.body.appendChild(target);
    const component = mount(DiffPane, {
      target,
      props: { sessionId: "session-1", items: [] },
    });
    try {
      flushSync();
      const base = scopeButton(target, m.diff_scope_worktree_base());
      const head = scopeButton(target, m.diff_scope_worktree_head());
      if (base === null || head === null) throw new Error("scope buttons missing");

      base.click();
      flushSync();
      await vi.waitFor(() => expect(sessionDiff).toHaveBeenCalledWith("session-1", "branch_base"));
      head.click();
      flushSync();
      await vi.waitFor(() => expect(sessionDiff).toHaveBeenCalledWith("session-1", "uncommitted"));

      second.resolve(diffResponse("new.ts"));
      await vi.waitFor(() => expect(target.textContent).toContain("new.ts"));

      first.resolve(diffResponse("old.ts"));
      await Promise.resolve();
      flushSync();
      expect(target.textContent).toContain("new.ts");
      expect(target.textContent).not.toContain("old.ts");
    } finally {
      unmount(component);
      target.remove();
    }
  });
});
