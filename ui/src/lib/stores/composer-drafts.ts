import { ApiError } from "#lib/api/errors.ts";
import type { ApiClient } from "#lib/api/client.ts";
import type { AttachmentMeta, Draft } from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import { problems } from "#lib/stores/problems.svelte.ts";
import { randomUuid } from "#lib/uuid.ts";
import { SvelteMap } from "svelte/reactivity";
import { toast } from "svelte-sonner";

/**
 * Multiple composer drafts, persisted by the connected endpoint (hub / node).
 *
 * The server is the source of truth. This store keeps a per-scope cache for
 * synchronous rendering and debounces autosaves. Selection and offline edits
 * stay device-local; the body and title are shared. See
 * `docs/proposals/2026-11-27-composer-drafts-and-sync.md`.
 */

/** Delay before mirroring an edit to the server (coalesces keystrokes). */
const SAVE_DEBOUNCE_MS = 800;
/** Legacy single-draft key (migrated into the first server draft). */
const LEGACY_KEY_PREFIX = "fxg:composer_draft:";
/** Per-scope selected draft ID (device-local). */
const ACTIVE_KEY_PREFIX = "fxg:composer_draft_active:";
/** Device ID used for conflict diagnostics (device-local). */
const DEVICE_ID_KEY = "fxg:device_id";

/** Scope key for the new-session screen (not tied to a session ID). */
export const NEW_SESSION_SCOPE = "new";

/** Storage key for one composer scope. */
export function draftScope(sessionId: string | null): string {
  return sessionId === null || sessionId === "" ? NEW_SESSION_SCOPE : `session:${sessionId}`;
}

/** Title shown in the draft picker (explicit title, else the first non-empty line). */
export function draftTitle(draft: Pick<Draft, "title" | "body">): string {
  const title = draft.title.trim();
  if (title !== "") return title;
  const first = draft.body
    .split("\n")
    .map((line) => line.trim())
    .find((line) => line !== "");
  return first === undefined ? m.drafts_untitled() : first.slice(0, 80);
}

function resolveStorage(storage?: Storage | null): Storage | null {
  if (storage !== undefined) return storage;
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** Stable per-browser device ID (used only for conflict diagnostics). */
export function loadDeviceId(storage?: Storage | null): string {
  const store = resolveStorage(storage);
  if (store !== null) {
    try {
      const existing = store.getItem(DEVICE_ID_KEY);
      if (existing !== null && existing !== "") return existing;
    } catch {
      // Fall through to a fresh in-memory ID.
    }
  }
  const generated = randomUuid();
  if (store !== null) {
    try {
      store.setItem(DEVICE_ID_KEY, generated);
    } catch {
      // Storage may be disabled or full; the ID is best effort.
    }
  }
  return generated;
}

/** Selected draft for one scope (device-local). */
export function loadActiveDraftId(scope: string, storage?: Storage | null): string | null {
  const store = resolveStorage(storage);
  if (store === null) return null;
  try {
    return store.getItem(ACTIVE_KEY_PREFIX + scope);
  } catch {
    return null;
  }
}

/** Persists the selected draft for one scope (device-local). */
export function saveActiveDraftId(scope: string, draftId: string, storage?: Storage | null): void {
  const store = resolveStorage(storage);
  if (store === null) return;
  try {
    store.setItem(ACTIVE_KEY_PREFIX + scope, draftId);
  } catch {
    // Selection is a convenience; ignore quota / disabled storage.
  }
}

/** Forgets the selected draft for one scope (device-local). */
export function clearActiveDraftId(scope: string, storage?: Storage | null): void {
  const store = resolveStorage(storage);
  if (store === null) return;
  try {
    store.removeItem(ACTIVE_KEY_PREFIX + scope);
  } catch {
    // Selection is a convenience; ignore quota / disabled storage.
  }
}

function loadLegacyDraft(sessionId: string, storage?: Storage | null): string {
  const store = resolveStorage(storage);
  if (store === null) return "";
  try {
    return store.getItem(LEGACY_KEY_PREFIX + sessionId) ?? "";
  } catch {
    return "";
  }
}

function clearLegacyDraft(sessionId: string, storage?: Storage | null): void {
  const store = resolveStorage(storage);
  if (store === null) return;
  try {
    store.removeItem(LEGACY_KEY_PREFIX + sessionId);
  } catch {
    // Ignore quota / disabled storage.
  }
}

/** Whether two attachment lists hold the same values (order included). */
function sameAttachments(left: AttachmentMeta[], right: AttachmentMeta[]): boolean {
  if (left.length !== right.length) return false;
  return left.every((item, index) => {
    const other = right[index];
    return (
      item === other ||
      (item.file_name === other.file_name &&
        item.mime_type === other.mime_type &&
        item.size_bytes === other.size_bytes &&
        item.local_path === other.local_path &&
        item.data_b64 === other.data_b64 &&
        (item.sha256 ?? null) === (other.sha256 ?? null))
    );
  });
}

/** Compares the server-visible attachment metadata (ignores inline payload bytes). */
function sameAttachmentMetadata(left: AttachmentMeta[], right: AttachmentMeta[]): boolean {
  if (left.length !== right.length) return false;
  return left.every((item, index) => {
    const other = right[index];
    return (
      item.file_name === other.file_name &&
      item.mime_type === other.mime_type &&
      item.size_bytes === other.size_bytes &&
      (item.local_path ?? null) === (other.local_path ?? null) &&
      (item.sha256 ?? null) === (other.sha256 ?? null)
    );
  });
}

/** Drops inline Base64 payloads before sending attachment metadata to the server. */
function attachmentsForServer(attachments: AttachmentMeta[]): AttachmentMeta[] {
  return attachments.map((item) => ({ ...item, data_b64: null }));
}

/** Restores local inline payloads onto attachment metadata returned by the server. */
function withLocalPayloads(server: AttachmentMeta[], local: AttachmentMeta[]): AttachmentMeta[] {
  return server.map((item, index) => {
    const localItem =
      (item.sha256 != null
        ? local.find((candidate) => candidate.sha256 === item.sha256)
        : undefined) ?? local[index];
    if (localItem?.data_b64 != null) {
      return { ...item, data_b64: localItem.data_b64 };
    }
    return item;
  });
}

/** Optional context carried by a session-less draft. */
export interface DraftContext {
  projectId?: string | null;
  nodeId?: string | null;
}

/** Draft autosave status for the composer indicator. */
export type DraftSaveStatus = "pending" | "saving" | "saved" | "error";

/**
 * Server-backed draft cache and autosave controller.
 *
 * Lists are keyed by composer scope (`session:<id>` / `new`). Values are
 * replaced (not mutated) so SvelteMap subscribers re-render.
 */
export class ComposerDraftStore {
  #drafts = new SvelteMap<string, Draft[]>();
  #active = new SvelteMap<string, string>();
  #status = new SvelteMap<string, DraftSaveStatus>();
  #apis = new Map<string, ApiClient>();
  #scopeSession = new Map<string, string | null>();
  #contexts = new Map<string, DraftContext>();
  #loaded = new Set<string>();
  #timers = new Map<string, ReturnType<typeof setTimeout>>();
  /** Serialized save in flight per draft (overlapping autosaves must not race). */
  #saving = new Map<string, Promise<void>>();
  /** First-draft creation in flight per scope (coalesces early keystrokes). */
  #creating = new Map<string, Promise<void>>();
  /** Newest body typed while that first draft is being created. */
  #pendingBody = new Map<string, string>();
  /** Invalidates in-flight creations after the scope is cleared. */
  #epochs = new Map<string, number>();
  #deviceId: string;
  #storage: Storage | null | undefined;

  constructor(storage?: Storage | null) {
    this.#storage = storage;
    this.#deviceId = loadDeviceId(storage);
  }

  /** Current drafts for one scope (reactive when read inside `$derived`). */
  list(scope: string): Draft[] {
    return this.#drafts.get(scope) ?? [];
  }

  /** Autosave status of one draft (`null` before the first save attempt). */
  saveStatus(draftId: string): DraftSaveStatus | null {
    return this.#status.get(draftId) ?? null;
  }

  /** The selected draft, or `null` while the first load is in flight. */
  activeDraft(scope: string): Draft | null {
    const activeId = this.#active.get(scope);
    if (activeId === undefined) return null;
    return this.list(scope).find((draft) => draft.draft_id === activeId) ?? null;
  }

  /**
   * Loads the scope once. Empty scopes stay empty: the composer is just a
   * blank editor until the first edit creates a draft.
   */
  async ensure(
    scope: string,
    sessionId: string | null,
    api: ApiClient,
    context: DraftContext = {},
  ): Promise<Draft | null> {
    this.#apis.set(scope, api);
    this.#scopeSession.set(scope, sessionId);
    this.#contexts.set(scope, context);
    if (this.#loaded.has(scope)) return this.activeDraft(scope);
    this.#loaded.add(scope);

    try {
      let drafts = await this.#fetch(api, sessionId);
      // A draft created by typing while the list was loading is not in the
      // response; keep it instead of overwriting the local cache.
      const local = this.list(scope);
      if (drafts.length === 0 && local.length === 0) {
        // The pre-multi-draft store used `fxg:composer_draft:<id>`; the
        // new-session screen used the fixed id "new-session".
        const legacyId = sessionId ?? "new-session";
        const legacy = loadLegacyDraft(legacyId, this.#storage);
        clearLegacyDraft(legacyId, this.#storage);
        if (legacy.trim() !== "") {
          drafts = [await this.#createRemote(api, sessionId, legacy, context)];
        }
      }
      if (local.length > 0) {
        const fetchedIds = new Set(drafts.map((draft) => draft.draft_id));
        drafts = [...drafts, ...local.filter((draft) => !fetchedIds.has(draft.draft_id))];
      }
      // The legacy migration above awaited; include anything typed meanwhile.
      const current = this.list(scope);
      if (current.length > 0) {
        const ids = new Set(drafts.map((draft) => draft.draft_id));
        drafts = [...drafts, ...current.filter((draft) => !ids.has(draft.draft_id))];
      }
      this.#drafts.set(scope, drafts);
      this.#restoreActive(scope, drafts);
      return this.activeDraft(scope);
    } catch (error) {
      this.#loaded.delete(scope);
      throw error;
    }
  }

  /** Selects a draft in one scope (device-local). */
  select(scope: string, draftId: string): void {
    if (!this.list(scope).some((draft) => draft.draft_id === draftId)) return;
    this.#active.set(scope, draftId);
    saveActiveDraftId(scope, draftId, this.#storage);
  }

  /**
   * Leaves the current draft without deleting it, so the composer starts
   * blank; the next edit creates a new draft.
   */
  clearActive(scope: string): void {
    this.#active.delete(scope);
    clearActiveDraftId(scope, this.#storage);
  }

  /**
   * Updates the body locally and schedules a debounced save.
   *
   * Without a draft, the first non-empty body creates one; an empty composer
   * never leaves an empty draft behind.
   */
  setText(scope: string, draftId: string | null, body: string): void {
    if (draftId === null || draftId === "") {
      // The component may not have observed the draft created by an earlier
      // keystroke yet; write into it instead of starting a second one.
      const active = this.activeDraft(scope);
      if (active !== null) {
        this.setText(scope, active.draft_id, body);
        return;
      }
      if (body.trim() !== "") void this.#createFromBody(scope, body);
      return;
    }
    const drafts = this.list(scope);
    const index = drafts.findIndex((draft) => draft.draft_id === draftId);
    if (index < 0 || drafts[index].body === body) return;
    const next = drafts.slice();
    next[index] = { ...next[index], body };
    this.#drafts.set(scope, next);
    this.#status.set(draftId, "pending");
    this.#schedule(scope, draftId);
  }

  /**
   * Appends reply text to the active draft (creating the first draft when the
   * composer is empty). Used by plugin `composer.queue` bridge calls; the user
   * still reviews and sends the message from the composer.
   */
  queueText(scope: string, text: string): void {
    const active = this.activeDraft(scope);
    if (active === null) {
      this.setText(scope, null, text);
      return;
    }
    const body = active.body.trimEnd();
    this.setText(scope, active.draft_id, body === "" ? text : `${body}\n${text}`);
  }

  /** Updates the display title locally and schedules a debounced save. */
  rename(scope: string, draftId: string, title: string): void {
    const drafts = this.list(scope);
    const index = drafts.findIndex((draft) => draft.draft_id === draftId);
    if (index < 0 || drafts[index].title === title) return;
    const next = drafts.slice();
    next[index] = { ...next[index], title };
    this.#drafts.set(scope, next);
    this.#status.set(draftId, "pending");
    this.#schedule(scope, draftId);
  }

  /** Updates the attachments locally (v1 does not persist attachment payloads). */
  setAttachments(scope: string, draftId: string, attachments: AttachmentMeta[]): void {
    const drafts = this.list(scope);
    const index = drafts.findIndex((draft) => draft.draft_id === draftId);
    if (index < 0) return;
    const current = drafts[index];
    // Skip writes that change nothing so equal lists never invalidate readers
    // that compare the draft object by reference (for example a restored draft).
    if (sameAttachments(current.attachments ?? [], attachments)) return;
    const next = drafts.slice();
    next[index] = { ...current, attachments: [...attachments] };
    this.#drafts.set(scope, next);
    this.#status.set(draftId, "pending");
    this.#schedule(scope, draftId);
  }

  /** Deletes one draft and selects the next one (empty when none is left). */
  async remove(scope: string, draftId: string, api: ApiClient): Promise<void> {
    this.#cancelSave(draftId);
    this.#status.delete(draftId);
    await this.#deleteRemote(api, draftId);
    const remaining = this.list(scope).filter((draft) => draft.draft_id !== draftId);
    this.#drafts.set(scope, remaining);
    const next = remaining[0];
    if (next !== undefined) {
      this.select(scope, next.draft_id);
    } else {
      this.#active.delete(scope);
      clearActiveDraftId(scope, this.#storage);
    }
  }

  /** Deletes one draft without selecting or creating a replacement. */
  async discard(scope: string, draftId: string, api: ApiClient): Promise<void> {
    this.#cancelSave(draftId);
    this.#status.delete(draftId);
    await this.#deleteRemote(api, draftId);
    this.#drafts.set(
      scope,
      this.list(scope).filter((draft) => draft.draft_id !== draftId),
    );
  }

  /** Drops a sent draft (session and new-session composers). */
  async consume(scope: string, draftId: string, api: ApiClient): Promise<void> {
    await this.remove(scope, draftId, api);
  }

  /** Forgets a scope (the new-session screen after starting a session). */
  clearScope(scope: string): void {
    for (const draft of this.list(scope)) {
      this.#cancelSave(draft.draft_id);
      this.#status.delete(draft.draft_id);
    }
    this.#cancelCreation(scope);
    this.#drafts.delete(scope);
    this.#active.delete(scope);
    this.#apis.delete(scope);
    this.#scopeSession.delete(scope);
    this.#contexts.delete(scope);
    this.#loaded.delete(scope);
    clearActiveDraftId(scope, this.#storage);
  }

  /**
   * Abandons a first-draft creation still in flight because its text was sent
   * or discarded before the draft existed.
   */
  cancelPending(scope: string): void {
    this.#cancelCreation(scope);
  }

  /** Flushes a pending autosave immediately (e.g. before navigation). */
  async flush(scope: string, draftId: string): Promise<void> {
    const timer = this.#timers.get(draftId);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.#timers.delete(draftId);
    }
    await this.#save(scope, draftId);
  }

  /** Retries a failed autosave immediately. */
  async retry(scope: string, draftId: string): Promise<void> {
    this.#cancelSave(draftId);
    await this.#save(scope, draftId);
  }

  /**
   * Applies a `DraftChanged` notification from the server.
   *
   * Pending / failed local edits are never overwritten; their own save resolves
   * the conflict. Unknown drafts are added when their scope is already loaded
   * (another device created them).
   */
  async applyChange(draftId: string, revision: number, deleted: boolean): Promise<void> {
    let known = false;

    for (const [scope, drafts] of Array.from(this.#drafts.entries())) {
      const index = drafts.findIndex((draft) => draft.draft_id === draftId);
      if (index < 0) continue;
      known = true;
      const local = drafts[index];

      if (deleted) {
        if (this.#isDirty(draftId)) continue;
        this.#cancelSave(draftId);
        this.#status.delete(draftId);
        const remaining = drafts.filter((draft) => draft.draft_id !== draftId);
        this.#drafts.set(scope, remaining);
        if (this.#active.get(scope) === draftId) {
          const next = remaining[0];
          if (next !== undefined) {
            this.select(scope, next.draft_id);
          } else {
            this.#active.delete(scope);
            clearActiveDraftId(scope, this.#storage);
          }
        }
        continue;
      }

      if (revision <= local.revision || this.#isDirty(draftId)) continue;
      const api = this.#apis.get(scope);
      if (api === undefined) continue;
      try {
        const updated = await api.draft(draftId);
        this.#replace(scope, updated);
      } catch {
        // The draft may have been deleted between the notification and the fetch.
      }
    }

    if (known || deleted) return;

    // A draft created on another device: add it when its scope is loaded.
    const api = this.#apis.values().next().value;
    if (api === undefined) return;
    try {
      const draft = await api.draft(draftId);
      const scope = draft.session_id === null ? NEW_SESSION_SCOPE : `session:${draft.session_id}`;
      if (!this.#drafts.has(scope)) return;
      if (this.list(scope).some((item) => item.draft_id === draftId)) return;
      this.#drafts.set(scope, [...this.list(scope), draft]);
    } catch {
      // Ignore: the scope may have been cleared while the request was in flight.
    }
  }

  async #fetch(api: ApiClient, sessionId: string | null): Promise<Draft[]> {
    if (sessionId === null) return api.drafts({ sessionless: true });
    return api.drafts({ sessionId });
  }

  #createRemote(
    api: ApiClient,
    sessionId: string | null,
    body: string,
    context: DraftContext,
    attachments: AttachmentMeta[] = [],
  ): Promise<Draft> {
    return api.createDraft({
      title: "",
      body,
      session_id: sessionId,
      project_id: context.projectId ?? null,
      node_id: context.nodeId ?? null,
      attachments: attachmentsForServer(attachments),
      origin_device_id: this.#deviceId,
    });
  }

  #restoreActive(scope: string, drafts: Draft[]): void {
    const saved = loadActiveDraftId(scope, this.#storage);
    const active = drafts.find((draft) => draft.draft_id === saved) ?? drafts[0];
    if (active !== undefined) {
      this.#active.set(scope, active.draft_id);
      saveActiveDraftId(scope, active.draft_id, this.#storage);
    } else {
      this.#active.delete(scope);
      clearActiveDraftId(scope, this.#storage);
    }
  }

  /**
   * Creates the first draft for a scope from the text that triggered it.
   *
   * Keystrokes that arrive while the request is in flight are coalesced into
   * this one draft instead of creating several.
   */
  async #createFromBody(scope: string, body: string): Promise<void> {
    const api = this.#apis.get(scope);
    if (api === undefined) return;
    const sessionId = this.#scopeSession.get(scope) ?? null;
    const context = this.#contexts.get(scope) ?? {};
    const epoch = this.#epochs.get(scope) ?? 0;

    this.#pendingBody.set(scope, body);
    const pending = this.#creating.get(scope);
    if (pending !== undefined) {
      await pending;
      return;
    }

    const task = (async () => {
      try {
        const draft = await this.#createRemote(
          api,
          sessionId,
          this.#pendingBody.get(scope) ?? body,
          context,
        );
        // The screen was left (scope cleared) while the draft was being created.
        if ((this.#epochs.get(scope) ?? 0) !== epoch) {
          await this.#deleteRemote(api, draft.draft_id);
          this.#pendingBody.delete(scope);
          return;
        }
        const latest = this.#pendingBody.get(scope) ?? body;
        this.#pendingBody.delete(scope);
        this.#drafts.set(scope, [...this.list(scope), { ...draft, body: latest }]);
        this.select(scope, draft.draft_id);
        if (latest !== draft.body) {
          this.#status.set(draft.draft_id, "pending");
          this.#schedule(scope, draft.draft_id);
        }
      } catch (error) {
        this.#pendingBody.delete(scope);
        problems.report("create draft", error, "warning");
      }
    })();

    this.#creating.set(scope, task);
    await task;
    if (this.#creating.get(scope) === task) this.#creating.delete(scope);
  }

  #schedule(scope: string, draftId: string): void {
    const existing = this.#timers.get(draftId);
    if (existing !== undefined) clearTimeout(existing);
    this.#timers.set(
      draftId,
      setTimeout(() => {
        this.#timers.delete(draftId);
        void this.#save(scope, draftId);
      }, SAVE_DEBOUNCE_MS),
    );
  }

  #cancelSave(draftId: string): void {
    const timer = this.#timers.get(draftId);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.#timers.delete(draftId);
    }
  }

  /** Invalidates a first-draft creation in flight for one scope. */
  #cancelCreation(scope: string): void {
    this.#epochs.set(scope, (this.#epochs.get(scope) ?? 0) + 1);
    this.#pendingBody.delete(scope);
    this.#creating.delete(scope);
  }

  async #save(scope: string, draftId: string): Promise<void> {
    const api = this.#apis.get(scope);
    if (api === undefined) return;

    for (;;) {
      const inFlight = this.#saving.get(draftId);
      if (inFlight !== undefined) {
        await inFlight;
        continue;
      }
      const status = this.#status.get(draftId);
      if (status !== "pending" && status !== "error") return;
      const draft = this.list(scope).find((item) => item.draft_id === draftId);
      if (draft === undefined) return;

      const task = this.#saveOnce(scope, draftId, draft, api);
      this.#saving.set(draftId, task);
      try {
        await task;
      } finally {
        if (this.#saving.get(draftId) === task) this.#saving.delete(draftId);
      }

      // An edit arrived while the request was in flight. Save the latest body
      // immediately instead of waiting for the debounce timer.
      if (this.#status.get(draftId) === "pending") {
        this.#cancelSave(draftId);
        continue;
      }
      return;
    }
  }

  async #saveOnce(scope: string, draftId: string, snapshot: Draft, api: ApiClient): Promise<void> {
    this.#status.set(draftId, "saving");
    try {
      const updated = await api.updateDraft(draftId, {
        expected_revision: snapshot.revision,
        title: snapshot.title,
        body: snapshot.body,
        session_id: snapshot.session_id,
        project_id: snapshot.project_id,
        node_id: snapshot.node_id,
        // Payloads live in the content-addressed blob store; only metadata is saved here.
        attachments: attachmentsForServer(snapshot.attachments ?? []),
        origin_device_id: this.#deviceId,
      });
      const current = this.list(scope).find((item) => item.draft_id === draftId);
      if (current === undefined) return;

      const currentAttachments = current.attachments ?? [];
      const snapshotAttachments = snapshot.attachments ?? [];
      const localChanged =
        current.revision !== snapshot.revision ||
        current.body !== snapshot.body ||
        current.title !== snapshot.title ||
        !sameAttachmentMetadata(currentAttachments, snapshotAttachments);
      const serverAttachments = updated.attachments ?? [];
      const mergedAttachments = localChanged
        ? currentAttachments
        : withLocalPayloads(serverAttachments, currentAttachments);
      const merged: Draft = {
        ...updated,
        title: localChanged ? current.title : updated.title,
        body: localChanged ? current.body : updated.body,
        attachments: mergedAttachments,
      };
      this.#replace(scope, merged);
      const matchesServer =
        merged.body === updated.body &&
        merged.title === updated.title &&
        sameAttachmentMetadata(mergedAttachments, serverAttachments);
      this.#status.set(draftId, matchesServer ? "saved" : "pending");
    } catch (error) {
      if (error instanceof ApiError && error.code === "REVISION_MISMATCH") {
        const resolved = await this.#resolveConflict(scope, draftId, api);
        this.#status.set(draftId, resolved ? "saved" : "error");
      } else {
        // Keep the local text; the user can retry or the next edit retries.
        this.#status.set(draftId, "error");
      }
    }
  }

  /**
   * Keeps both sides of a concurrent edit: adopt the server copy and save the
   * local body as a separate draft, so no typed text is lost.
   */
  async #resolveConflict(scope: string, draftId: string, api: ApiClient): Promise<boolean> {
    const local = this.list(scope).find((draft) => draft.draft_id === draftId);
    if (local === undefined) return false;

    let server: Draft | undefined;
    try {
      const drafts = await this.#fetch(api, local.session_id);
      server = drafts.find((draft) => draft.draft_id === draftId);
    } catch {
      return false;
    }
    if (server === undefined) {
      // Deleted on another device: drop the local copy.
      this.#drafts.set(
        scope,
        this.list(scope).filter((draft) => draft.draft_id !== draftId),
      );
      return true;
    }
    if (server.body === local.body && server.title === local.title) {
      this.#replace(scope, server);
      return true;
    }

    let copy: Draft;
    try {
      copy = await this.#createRemote(
        api,
        local.session_id,
        local.body,
        {
          projectId: local.project_id,
          nodeId: local.node_id,
        },
        local.attachments ?? [],
      );
    } catch {
      return false;
    }
    this.#replace(scope, server);
    const copyAttachments = withLocalPayloads(copy.attachments ?? [], local.attachments ?? []);
    this.#drafts.set(scope, [...this.list(scope), { ...copy, attachments: copyAttachments }]);
    this.select(scope, copy.draft_id);
    toast.info(m.drafts_conflict_copy());
    return true;
  }

  #replace(scope: string, draft: Draft): void {
    const drafts = this.list(scope).map((item) =>
      item.draft_id === draft.draft_id ? draft : item,
    );
    this.#drafts.set(scope, drafts);
  }

  /** Whether the local copy has edits the server has not accepted yet. */
  #isDirty(draftId: string): boolean {
    const status = this.#status.get(draftId);
    return status === "pending" || status === "saving" || status === "error";
  }

  async #deleteRemote(api: ApiClient, draftId: string): Promise<void> {
    try {
      await api.deleteDraft(draftId);
    } catch {
      // Delete is idempotent and best effort; local state is still dropped.
    }
  }
}

export const composerDrafts = new ComposerDraftStore();
