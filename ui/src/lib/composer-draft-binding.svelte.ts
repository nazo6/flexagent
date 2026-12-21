import { untrack } from "svelte";
import type { ApiClient } from "#lib/api/client.ts";
import type { AttachmentMeta, Draft } from "#lib/generated/bindings.ts";
import { composerDrafts } from "#lib/stores/composer-drafts.ts";

/**
 * Shared composer draft binding for the session composer and the new-session
 * screen.
 *
 * It owns the local editor text, the active draft's identity / revision, and
 * the ensure request so both screens restore, mirror, flush, and replace
 * drafts the same way. Call it during component initialization.
 */
export interface ComposerDraftBindingOptions {
  /** Composer scope (`session:<id>` or `new`). */
  scope: () => string;
  /** Session ID, or `null` for the session-less new-session scope. */
  sessionId: () => string | null;
  api: () => ApiClient;
  /** Project context for drafts created before the first session exists. */
  projectId?: () => string;
  /** Restores draft-local attachments when the active draft changes. */
  onAttachmentsRestored?: (attachments: AttachmentMeta[]) => void;
  onError: (error: unknown) => void;
}

export interface ComposerDraftBinding {
  /** Current editor text (restored from the active draft or edited locally). */
  text: string;
  /** Active draft ID, or `null` while the editor has no saved draft yet. */
  readonly draftId: string | null;
  /** Replace text programmatically and mirror it into the active draft. */
  setText(value: string): void;
  /** Flush pending text into the store and start its save timer. */
  flush(): void;
  /** Leave the current draft and start with a blank editor. */
  startNew(): void;
}

export function createComposerDraftBinding(
  options: ComposerDraftBindingOptions,
): ComposerDraftBinding {
  let text = $state("");
  let editingDraftId = $state<string | null>(null);
  let loadedRevision = 0;

  function setText(value: string): void {
    text = value;
    const scope = options.scope();
    composerDrafts.setText(scope, editingDraftId, value);
  }

  function flush(): void {
    const scope = options.scope();
    composerDrafts.setText(scope, editingDraftId, text);
    if (editingDraftId !== null) void composerDrafts.flush(scope, editingDraftId);
  }

  function startNew(): void {
    composerDrafts.clearActive(options.scope());
    editingDraftId = null;
    loadedRevision = 0;
    text = "";
  }

  function applyDraft(draft: Draft | null): void {
    if (draft === null) {
      // The active draft was deleted elsewhere: keep the text, but let the
      // next edit create a fresh draft instead of writing into a ghost.
      if (editingDraftId !== null) {
        editingDraftId = null;
        loadedRevision = 0;
      }
      return;
    }
    if (draft.draft_id !== editingDraftId) {
      editingDraftId = draft.draft_id;
      loadedRevision = draft.revision;
      text = draft.body;
      // Restoring a draft is not a user edit; do not mirror it back.
      options.onAttachmentsRestored?.(draft.attachments ?? []);
      return;
    }
    if (draft.revision !== loadedRevision) {
      loadedRevision = draft.revision;
    }
    // External local-store edits (for example plugin `composer.queue`) update
    // the active draft body without changing its revision.
    if (draft.body !== text) {
      text = draft.body;
    }
  }

  $effect(() => {
    const scope = options.scope();
    const sessionId = options.sessionId();
    const api = options.api();
    const context = options.projectId === undefined ? {} : { projectId: options.projectId() };
    void composerDrafts.ensure(scope, sessionId, api, context).catch(options.onError);
  });

  $effect(() => {
    const draft = composerDrafts.activeDraft(options.scope());
    untrack(() => applyDraft(draft));
  });

  return {
    get text() {
      return text;
    },
    set text(value: string) {
      text = value;
    },
    get draftId() {
      return editingDraftId;
    },
    setText,
    flush,
    startNew,
  };
}
