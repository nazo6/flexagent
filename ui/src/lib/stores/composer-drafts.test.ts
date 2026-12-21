import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "#lib/api/client.ts";
import { ApiError } from "#lib/api/errors.ts";
import type {
  AttachmentMeta,
  CreateDraftRequest,
  Draft,
  UpdateDraftRequest,
} from "#lib/generated/bindings.ts";
import {
  ComposerDraftStore,
  draftScope,
  draftTitle,
  loadActiveDraftId,
  loadDeviceId,
  NEW_SESSION_SCOPE,
  saveActiveDraftId,
} from "./composer-drafts.ts";

/** Minimal Storage implementation for tests (mimics localStorage in Node). */
function memoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => [...map.keys()][index] ?? null,
    removeItem: (key: string) => void map.delete(key),
    setItem: (key: string, value: string) => void map.set(key, value),
  };
}

function draft(overrides: Partial<Draft> = {}): Draft {
  const now = Date.now();
  return {
    draft_id: `draft-${Math.random().toString(36).slice(2)}`,
    title: "",
    body: "",
    session_id: null,
    project_id: null,
    node_id: null,
    attachments: [],
    revision: 1,
    origin_device_id: "device-test",
    created_at: now,
    updated_at: now,
    ...overrides,
  };
}

/** In-memory API that mirrors the revision checks of the real endpoints. */
function fakeApi(initial: Draft[] = []): ApiClient {
  const drafts = [...initial];
  const api = {
    async drafts(filter: { sessionId?: string | null; sessionless?: boolean }) {
      return drafts.filter((item) => {
        if (filter.sessionId !== undefined) return item.session_id === filter.sessionId;
        if (filter.sessionless === true) return item.session_id === null;
        return true;
      });
    },
    async draft(draftId: string) {
      const found = drafts.find((item) => item.draft_id === draftId);
      if (found === undefined) {
        throw new ApiError(404, { code: "NOT_FOUND", message: "missing" }, "missing");
      }
      return found;
    },
    async createDraft(request: CreateDraftRequest) {
      const created = draft({
        ...request,
        title: request.title ?? "",
        body: request.body ?? "",
        session_id: request.session_id ?? null,
        project_id: request.project_id ?? null,
        node_id: request.node_id ?? null,
        attachments: request.attachments ?? [],
      });
      drafts.push(created);
      return created;
    },
    async updateDraft(draftId: string, request: UpdateDraftRequest) {
      const index = drafts.findIndex((item) => item.draft_id === draftId);
      if (index < 0) throw new ApiError(404, { code: "NOT_FOUND", message: "missing" }, "missing");
      const current = drafts[index];
      if (current.revision !== request.expected_revision) {
        throw new ApiError(409, { code: "REVISION_MISMATCH", message: "conflict" }, "conflict");
      }
      const updated: Draft = {
        ...current,
        title: request.title ?? "",
        body: request.body ?? "",
        session_id: request.session_id ?? null,
        project_id: request.project_id ?? null,
        node_id: request.node_id ?? null,
        attachments: request.attachments ?? [],
        revision: current.revision + 1,
        updated_at: Date.now(),
      };
      drafts[index] = updated;
      return updated;
    },
    async deleteDraft(draftId: string) {
      const index = drafts.findIndex((item) => item.draft_id === draftId);
      if (index >= 0) drafts.splice(index, 1);
    },
  };
  return api as unknown as ApiClient;
}

/** Loads a scope and creates its first draft with a body edit. */
async function firstDraft(
  store: ComposerDraftStore,
  api: ApiClient,
  sessionId: string | null = "session-a",
  body = "seed",
): Promise<Draft> {
  const scope = draftScope(sessionId);
  await store.ensure(scope, sessionId, api);
  store.setText(scope, null, body);
  await vi.waitFor(() => expect(store.activeDraft(scope)).not.toBeNull());
  const draft = store.activeDraft(scope);
  if (draft === null) throw new Error("draft missing");
  return draft;
}

describe("composer draft helpers", () => {
  it("maps session IDs to scopes", () => {
    expect(draftScope(null)).toBe(NEW_SESSION_SCOPE);
    expect(draftScope("")).toBe(NEW_SESSION_SCOPE);
    expect(draftScope("session-a")).toBe("session:session-a");
  });

  it("derives the title from the first non-empty line", () => {
    expect(draftTitle({ title: "", body: "\n  first line  \nsecond" })).toBe("first line");
    expect(draftTitle({ title: "Custom", body: "body" })).toBe("Custom");
    expect(draftTitle({ title: "", body: "" })).not.toBe("");
  });

  it("persists the device ID and the selected draft per scope", () => {
    const storage = memoryStorage();
    const first = loadDeviceId(storage);
    expect(loadDeviceId(storage)).toBe(first);
    expect(first).not.toBe("");

    saveActiveDraftId("session:a", "draft-1", storage);
    expect(loadActiveDraftId("session:a", storage)).toBe("draft-1");
    expect(loadActiveDraftId("session:b", storage)).toBeNull();
  });
});

describe("ComposerDraftStore", () => {
  it("creates the first draft and migrates the legacy localStorage text", async () => {
    const storage = memoryStorage();
    storage.setItem("fxg:composer_draft:session-a", "legacy prompt");
    const store = new ComposerDraftStore(storage);
    const api = fakeApi();

    const active = await store.ensure("session:session-a", "session-a", api);

    expect(active?.body).toBe("legacy prompt");
    expect(store.list("session:session-a")).toHaveLength(1);
    expect(storage.getItem("fxg:composer_draft:session-a")).toBeNull();
    expect(loadActiveDraftId("session:session-a", storage)).toBe(active?.draft_id);
  });

  it("keeps multiple drafts per scope and switches between them", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const scope = "session:session-a";
    const first = await firstDraft(store, api);

    store.clearActive(scope);
    store.setText(scope, null, "second prompt");
    await vi.waitFor(() => expect(store.list(scope)).toHaveLength(2));
    const second = store.activeDraft(scope);
    if (second === null) throw new Error("draft missing");

    expect(second.draft_id).not.toBe(first.draft_id);
    expect(store.list(scope)).toHaveLength(2);

    store.select(scope, first.draft_id);
    expect(store.activeDraft(scope)?.draft_id).toBe(first.draft_id);
  });

  it("appends plugin-queued reply text to the active draft", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const scope = "session:session-a";
    const active = await firstDraft(store, api, "session-a", "Existing text");

    store.queueText(scope, "Queued reply");
    expect(store.activeDraft(scope)?.body).toBe("Existing text\nQueued reply");
    expect(store.activeDraft(scope)?.draft_id).toBe(active.draft_id);

    store.clearActive(scope);
    store.queueText(scope, "Fresh reply");
    await vi.waitFor(() => expect(store.list(scope)).toHaveLength(2));
    expect(store.activeDraft(scope)?.body).toBe("Fresh reply");
  });

  it("autosaves the body with the observed revision", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const active = await firstDraft(store, api);

    store.setText("session:session-a", active.draft_id, "updated body");
    await store.flush("session:session-a", active.draft_id);

    expect(store.activeDraft("session:session-a")?.body).toBe("updated body");
    expect(store.activeDraft("session:session-a")?.revision).toBe(2);
  });

  it("keeps edits typed while an autosave is in flight", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const active = await firstDraft(store, api);
    const scope = "session:session-a";

    const update = api.updateDraft.bind(api);
    let calls = 0;
    let releaseFirst = () => {};
    let markStarted = () => {};
    const firstStarted = new Promise<void>((resolve) => {
      markStarted = resolve;
    });
    api.updateDraft = async (draftId, request) => {
      calls += 1;
      if (calls === 1) {
        markStarted();
        await new Promise<void>((resolve) => {
          releaseFirst = resolve;
        });
      }
      return update(draftId, request);
    };

    store.setText(scope, active.draft_id, "first");
    const flushing = store.flush(scope, active.draft_id);
    await firstStarted;
    store.setText(scope, active.draft_id, "second");
    releaseFirst();
    await flushing;

    expect(calls).toBe(2);
    expect(store.activeDraft(scope)?.body).toBe("second");
    expect(store.list(scope)).toHaveLength(1);
    expect(store.saveStatus(active.draft_id)).toBe("saved");
    expect((await api.draft(active.draft_id)).body).toBe("second");
  });

  it("keeps local attachments while an autosave completes", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const active = await firstDraft(store, api);
    const scope = "session:session-a";
    const attachment: AttachmentMeta = {
      file_name: "note.txt",
      mime_type: "text/plain",
      size_bytes: 4,
      local_path: "/tmp/note.txt",
      data_b64: null,
    };

    store.setText(scope, active.draft_id, "with attachment");
    store.setAttachments(scope, active.draft_id, [attachment]);
    await store.flush(scope, active.draft_id);

    expect(store.activeDraft(scope)?.attachments).toEqual([attachment]);
    expect(store.saveStatus(active.draft_id)).toBe("saved");
  });

  it("persists shared attachment metadata while keeping inline payloads local", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const active = await firstDraft(store, api);
    const scope = "session:session-a";
    const attachment: AttachmentMeta = {
      file_name: "shot.png",
      mime_type: "image/png",
      size_bytes: 3,
      local_path: null,
      data_b64: "YWJj",
      sha256: "a".repeat(64),
    };

    store.setText(scope, active.draft_id, "with image");
    store.setAttachments(scope, active.draft_id, [attachment]);
    await store.flush(scope, active.draft_id);

    const local = store.activeDraft(scope)?.attachments ?? [];
    expect(local).toEqual([attachment]);
    const remote = await api.draft(active.draft_id);
    expect(remote.attachments).toEqual([{ ...attachment, data_b64: null }]);
    expect(store.saveStatus(active.draft_id)).toBe("saved");
  });

  it("renames a draft and reports the save status", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const active = await firstDraft(store, api);

    store.rename("session:session-a", active.draft_id, "Plan B");
    await store.flush("session:session-a", active.draft_id);

    expect(store.activeDraft("session:session-a")?.title).toBe("Plan B");
    expect(store.saveStatus(active.draft_id)).toBe("saved");
  });

  it("removes a draft and selects the remaining one", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const scope = "session:session-a";
    const first = await firstDraft(store, api);

    store.clearActive(scope);
    store.setText(scope, null, "second prompt");
    await vi.waitFor(() => expect(store.list(scope)).toHaveLength(2));
    const second = store.activeDraft(scope);
    if (second === null) throw new Error("draft missing");

    await store.remove(scope, second.draft_id, api);

    expect(store.list(scope)).toHaveLength(1);
    expect(store.activeDraft(scope)?.draft_id).toBe(first.draft_id);
  });

  it("leaves an empty scope after removing the last draft", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const scope = "session:session-a";
    const active = await firstDraft(store, api);

    await store.remove(scope, active.draft_id, api);

    expect(store.list(scope)).toHaveLength(0);
    expect(store.activeDraft(scope)).toBeNull();
  });

  it("never creates a draft for an empty composer", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const scope = "session:session-a";

    const active = await store.ensure(scope, "session-a", api);
    store.setText(scope, null, "   \n");

    expect(active).toBeNull();
    expect(store.list(scope)).toHaveLength(0);
    expect(store.activeDraft(scope)).toBeNull();
  });

  it("creates one draft for the first non-empty body", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const scope = "session:session-a";
    await store.ensure(scope, "session-a", api);

    store.setText(scope, null, "a");
    store.setText(scope, null, "ab");
    store.setText(scope, null, "abc");

    await vi.waitFor(() => expect(store.list(scope)).toHaveLength(1));
    expect(store.activeDraft(scope)?.body).toBe("abc");
  });

  it("does not recreate a draft cleared before the first save finished", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const scope = "session:session-a";
    const created: Draft[] = [];
    const api = fakeApi();
    api.createDraft = async (request: CreateDraftRequest) => {
      const item = draft({ ...request, body: request.body ?? "" });
      created.push(item);
      return item;
    };
    await store.ensure(scope, "session-a", api);

    store.setText(scope, null, "sent prompt");
    store.clearScope(scope);

    await vi.waitFor(() => expect(created).toHaveLength(1));
    expect(store.list(scope)).toHaveLength(0);
  });

  it("keeps the draft object when attachments are unchanged", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const api = fakeApi();
    const active = await firstDraft(store, api);
    const scope = "session:session-a";

    // Replacing the draft with an equal copy would invalidate readers that
    // compare by reference, even though nothing changed.
    const before = store.activeDraft(scope);
    store.setAttachments(scope, active.draft_id, []);
    expect(store.activeDraft(scope)).toBe(before);

    const attachment: AttachmentMeta = {
      file_name: "note.txt",
      mime_type: "text/plain",
      size_bytes: 4,
      local_path: "/tmp/note.txt",
      data_b64: null,
    };
    store.setAttachments(scope, active.draft_id, [attachment]);
    expect(store.activeDraft(scope)?.attachments).toEqual([attachment]);
  });

  it("keeps the local edit as a copy on a revision conflict", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const remote = draft({ draft_id: "draft-1", session_id: "session-a", body: "remote" });
    const api = fakeApi([remote]);
    const active = await store.ensure("session:session-a", "session-a", api);
    if (active === null) throw new Error("draft missing");

    // Simulate another device saving first.
    await api.updateDraft("draft-1", {
      expected_revision: 1,
      title: "",
      body: "remote edit",
      session_id: "session-a",
      project_id: null,
      node_id: null,
      attachments: [],
      origin_device_id: "other-device",
    });

    const attachment: AttachmentMeta = {
      file_name: "note.txt",
      mime_type: "text/plain",
      size_bytes: 4,
      local_path: "/tmp/note.txt",
      data_b64: null,
    };
    store.setText("session:session-a", "draft-1", "local edit");
    store.setAttachments("session:session-a", "draft-1", [attachment]);
    await store.flush("session:session-a", "draft-1");

    expect(store.list("session:session-a")).toHaveLength(2);
    const activeAfter = store.activeDraft("session:session-a");
    expect(activeAfter?.body).toBe("local edit");
    expect(activeAfter?.draft_id).not.toBe("draft-1");
    expect(activeAfter?.attachments).toEqual([attachment]);
  });

  it("applies a remote update when the local copy is clean", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const remote = draft({ draft_id: "draft-1", session_id: "session-a", body: "remote" });
    const api = fakeApi([remote]);
    await store.ensure("session:session-a", "session-a", api);

    await api.updateDraft("draft-1", {
      expected_revision: 1,
      title: "",
      body: "remote edit",
      session_id: "session-a",
      project_id: null,
      node_id: null,
      attachments: [],
      origin_device_id: "other-device",
    });
    await store.applyChange("draft-1", 2, false);

    expect(store.activeDraft("session:session-a")?.body).toBe("remote edit");
    expect(store.activeDraft("session:session-a")?.revision).toBe(2);
  });

  it("does not overwrite pending local edits with a remote update", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const remote = draft({ draft_id: "draft-1", session_id: "session-a", body: "remote" });
    const api = fakeApi([remote]);
    await store.ensure("session:session-a", "session-a", api);

    store.setText("session:session-a", "draft-1", "local edit");
    await api.updateDraft("draft-1", {
      expected_revision: 1,
      title: "",
      body: "remote edit",
      session_id: "session-a",
      project_id: null,
      node_id: null,
      attachments: [],
      origin_device_id: "other-device",
    });
    await store.applyChange("draft-1", 2, false);

    expect(store.activeDraft("session:session-a")?.body).toBe("local edit");
  });

  it("leaves the scope empty when the draft is deleted on another device", async () => {
    const store = new ComposerDraftStore(memoryStorage());
    const remote = draft({ draft_id: "draft-1", session_id: "session-a", body: "remote" });
    const api = fakeApi([remote]);
    await store.ensure("session:session-a", "session-a", api);

    await api.deleteDraft("draft-1");
    await store.applyChange("draft-1", 2, true);

    expect(store.list("session:session-a")).toHaveLength(0);
    expect(store.activeDraft("session:session-a")).toBeNull();
  });
});
