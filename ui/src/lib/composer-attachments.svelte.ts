import { encodeBytesToBase64 } from "#lib/base64.ts";
import type {
  AttachmentMeta,
  UploadDraftBlobRequest,
  UploadDraftBlobResponse,
} from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";
import { toast } from "svelte-sonner";

/** Inline attachment upload limit (matches the node-side limit). */
const MAX_ATTACHMENT_BYTES = 10 * 1024 * 1024;

/** Best-effort MIME type from a file name (mirrors the CLI helper). */
function guessMime(fileName: string): string {
  const extension = fileName.split(".").pop()?.toLowerCase() ?? "";
  switch (extension) {
    case "png":
      return "image/png";
    case "jpg":
    case "jpeg":
      return "image/jpeg";
    case "gif":
      return "image/gif";
    case "webp":
      return "image/webp";
    case "svg":
      return "image/svg+xml";
    case "pdf":
      return "application/pdf";
    case "json":
      return "application/json";
    case "md":
      return "text/markdown";
    case "txt":
    case "log":
      return "text/plain";
    default:
      return "application/octet-stream";
  }
}

export interface ComposerAttachmentOptions {
  /** Restores a previously kept draft. */
  initial?: AttachmentMeta[];
  /**
   * Called after each user-driven mutation so the owner can mirror the list
   * (for example into the composer draft store). Restoring a draft passes
   * `notify = false` and does not call it.
   */
  onchange?: (attachments: AttachmentMeta[]) => void;
  /** Uploads an inline image to the connected store's content-addressed blob store. */
  uploadBlob?: (request: UploadDraftBlobRequest) => Promise<UploadDraftBlobResponse>;
  /** Downloads a shared blob as Base64 for restoring / sending another device's draft. */
  loadBlob?: (sha256: string) => Promise<string>;
}

/**
 * Attachment state shared by the new-session and session composers.
 *
 * Images are transported inline (`data_b64`); local files are referenced by
 * their absolute path on the node.
 */
export function createComposerAttachments(options: ComposerAttachmentOptions = {}) {
  let attachments = $state<AttachmentMeta[]>([...(options.initial ?? [])]);
  let hydrateGeneration = 0;
  const notify = (): void => options.onchange?.(attachments);

  async function loadSharedBlob(sha256: string): Promise<string | null> {
    if (options.loadBlob === undefined) return null;
    try {
      return await options.loadBlob(sha256);
    } catch (error) {
      console.error("[fxg] failed to load draft attachment blob", sha256, error);
      return null;
    }
  }

  /** Fetches missing payloads for attachments restored from a shared draft. */
  async function hydrate(list: AttachmentMeta[]): Promise<void> {
    if (options.loadBlob === undefined) return;
    if (!list.some((item) => item.data_b64 == null && item.sha256 != null)) return;
    const generation = ++hydrateGeneration;
    const resolved = await Promise.all(
      list.map(async (item) => {
        const sha256 = item.sha256;
        if (item.data_b64 != null || sha256 == null) return item;
        const data = await loadSharedBlob(sha256);
        return data === null ? item : { ...item, data_b64: data };
      }),
    );
    if (generation !== hydrateGeneration) return;
    attachments = resolved;
  }

  async function addImageFiles(files: FileList | File[]): Promise<void> {
    let changed = false;
    for (const file of Array.from(files)) {
      if (!file.type.startsWith("image/")) {
        toast.error(m.chat_attachment_image_only());
        continue;
      }
      if (file.size > MAX_ATTACHMENT_BYTES) {
        toast.error(m.chat_attachment_too_large({ limit: MAX_ATTACHMENT_BYTES / (1024 * 1024) }));
        continue;
      }
      const bytes = new Uint8Array(await file.arrayBuffer());
      const data_b64 = encodeBytesToBase64(bytes);
      const mime_type = file.type || guessMime(file.name);
      let sha256: string | null = null;
      if (options.uploadBlob !== undefined) {
        try {
          const uploaded = await options.uploadBlob({ data_b64, mime_type });
          sha256 = uploaded.sha256;
        } catch (error) {
          console.error("[fxg] failed to upload draft attachment", error);
          toast.error(m.chat_attachment_upload_failed());
          continue;
        }
      }
      attachments.push({
        file_name: file.name || "image",
        mime_type,
        size_bytes: file.size,
        local_path: null,
        data_b64,
        sha256,
      });
      changed = true;
    }
    if (changed) notify();
  }

  function addLocalFile(path: string): void {
    const fileName = path.split(/[\\/]/).pop() ?? "attachment";
    attachments.push({
      file_name: fileName,
      mime_type: guessMime(fileName),
      size_bytes: 0,
      local_path: path,
      data_b64: null,
      sha256: null,
    });
    notify();
  }

  function remove(index: number): void {
    attachments = attachments.filter((_, current) => current !== index);
    notify();
  }

  /** Clears the list. Pass `false` when the draft is being discarded anyway. */
  function clear(notifyChange = true): void {
    attachments = [];
    if (notifyChange) notify();
  }

  /** Replaces the attachments (restoring a different draft). */
  function replace(next: AttachmentMeta[], notifyChange = true): void {
    hydrateGeneration += 1;
    attachments = [...next];
    if (notifyChange) notify();
    void hydrate([...next]);
  }

  /** Resolves shared blob references to inline payloads before sending a prompt. */
  async function resolveForSend(): Promise<AttachmentMeta[]> {
    return await Promise.all(
      attachments.map(async (item) => {
        const sha256 = item.sha256;
        if (item.data_b64 != null || item.local_path != null || sha256 == null) {
          return item;
        }
        const data_b64 = await loadSharedBlob(sha256);
        if (data_b64 === null) {
          throw new Error(m.chat_attachment_download_failed({ name: item.file_name }));
        }
        return { ...item, data_b64 };
      }),
    );
  }

  function onPaste(event: ClipboardEvent): void {
    const files = event.clipboardData?.files;
    if (files && files.length > 0) {
      event.preventDefault();
      void addImageFiles(files);
    }
  }

  function onDrop(event: DragEvent): void {
    event.preventDefault();
    const files = event.dataTransfer?.files;
    if (files && files.length > 0) {
      void addImageFiles(files);
    }
  }

  if (options.initial !== undefined) void hydrate(options.initial);

  return {
    get attachments(): AttachmentMeta[] {
      return attachments;
    },
    addImageFiles,
    addLocalFile,
    remove,
    clear,
    replace,
    resolveForSend,
    onPaste,
    onDrop,
  };
}
