/**
 * URL helpers for `/workspaces/[node_id]/[base64url(canonical local_path)]`.
 *
 * The path is encoded as one URL-safe Base64 segment so Windows drive letters,
 * UNC paths, backslashes and non-ASCII characters survive the URL unchanged.
 * `+` => `-`, `/` => `_`, and padding is omitted.
 */

const BASE64URL_PATTERN = /^[A-Za-z0-9_-]+$/;

/** Encodes a canonical workspace path into one URL-safe segment. */
export function encodeWorkspacePath(localPath: string): string {
  const bytes = new TextEncoder().encode(localPath);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Decodes a workspace path segment; `null` when it is not valid Base64url. */
export function decodeWorkspacePath(encoded: string): string | null {
  if (!BASE64URL_PATTERN.test(encoded)) return null;
  const base64 =
    encoded.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (encoded.length % 4)) % 4);
  try {
    const binary = atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index += 1) {
      bytes[index] = binary.charCodeAt(index);
    }
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** Builds the workspace route for a canonical path. */
export function workspaceRoute(nodeId: string, localPath: string): string {
  return `/workspaces/${encodeURIComponent(nodeId)}/${encodeWorkspacePath(localPath)}`;
}
