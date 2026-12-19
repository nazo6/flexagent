/**
 * URL helpers for the project-rooted client routes.
 *
 * Canonical routes:
 * - `/projects/[project_key]`
 * - `/projects/[project_key]/workspaces/[node_id]/[path_key]`
 *
 * Project IDs and canonical workspace paths both contain separators (`/`, `:`,
 * backslashes, drive letters) that must survive as one URL segment, so they are
 * encoded as URL-safe Base64 without padding.
 */

const BASE64URL_PATTERN = /^[A-Za-z0-9_-]+$/;

function encodeBase64Url(value: string): string {
  const bytes = new TextEncoder().encode(value);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function decodeBase64Url(encoded: string): string | null {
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

/** Encodes a canonical workspace path into one URL-safe segment. */
export function encodeWorkspacePath(localPath: string): string {
  return encodeBase64Url(localPath);
}

/** Decodes a workspace path segment; `null` when it is not valid Base64url. */
export function decodeWorkspacePath(encoded: string): string | null {
  return decodeBase64Url(encoded);
}

/** Encodes a logical project ID into one URL-safe segment. */
export function encodeProjectId(projectId: string): string {
  return encodeBase64Url(projectId);
}

/** Decodes a project ID segment; `null` when it is not valid Base64url. */
export function decodeProjectId(encoded: string): string | null {
  return decodeBase64Url(encoded);
}

/** Builds the Project Home route. */
export function projectRoute(projectId: string): string {
  return `/projects/${encodeProjectId(projectId)}`;
}

/** Builds the canonical workspace route under its project. */
export function workspaceRoute(projectId: string, nodeId: string, localPath: string): string {
  return `${projectRoute(projectId)}/workspaces/${encodeURIComponent(nodeId)}/${encodeWorkspacePath(localPath)}`;
}

export const TERMINAL_QUERY = "terminal";

/** Builds a workspace URL that opens (or focuses) its terminal. */
export function workspaceTerminalRoute(
  projectId: string,
  nodeId: string,
  localPath: string,
): string {
  return `${workspaceRoute(projectId, nodeId, localPath)}?${TERMINAL_QUERY}=1`;
}

/** The fields needed to address a session's workspace tab. */
export interface SessionLocation {
  session_id: string;
  project_id: string;
  node_id: string;
  local_path: string;
}

/** Builds a workspace URL that focuses `session` and optionally jumps to `seq`. */
export function sessionWorkspaceRoute(session: SessionLocation, seq?: number): string {
  const params = new URLSearchParams({ session: session.session_id });
  if (seq !== undefined) params.set("seq", String(seq));
  return `${workspaceRoute(session.project_id, session.node_id, session.local_path)}?${params.toString()}`;
}
