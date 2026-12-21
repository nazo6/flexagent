/**
 * Host-side permission check and RPC dispatch for plugin UI (panels and chat
 * blocks).
 *
 * Plugin code runs in a sandboxed iframe (opaque origin) and can only reach the
 * hub through this bridge. Every method checks the permissions the user
 * actually granted on the hub before calling the authenticated API client or
 * touching the host composer.
 */

import type { ApiClient } from "#lib/api/client.ts";
import type { JsonValue, PluginSummary } from "#lib/generated/bindings.ts";

export type PluginRpcOutcome =
  | { ok: true; result: unknown }
  | { ok: false; error: { code: string; message: string } };

export type PluginBridgeClient = Pick<
  ApiClient,
  "pluginKvGet" | "pluginKvSet" | "sessions" | "pluginRpc"
>;

export interface PluginRpcOptions {
  /** Queues reply text into the current session composer (`composer.queue`). */
  queueComposerReply?: (text: string) => void;
}

const STORAGE_KEY_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}$/;
const RPC_METHOD_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}$/;
const MAX_SESSIONS_LIMIT = 50;
const DEFAULT_SESSIONS_LIMIT = 20;
const MAX_COMPOSER_QUEUE_TEXT_LEN = 8000;

function failure(code: string, message: string): PluginRpcOutcome {
  return { ok: false, error: { code, message } };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Normalizes a bridge payload to a JSON value across the postMessage boundary. */
function normalizeJson(value: unknown): JsonValue {
  const encoded = JSON.stringify(value === undefined ? null : value);
  if (encoded === undefined) return null;
  return JSON.parse(encoded) as JsonValue;
}

/** Whether the user granted `permission` to this plugin. */
export function hasPluginPermission(plugin: PluginSummary, permission: string): boolean {
  return plugin.granted_permissions.includes(permission);
}

function requirePermission(plugin: PluginSummary, permission: string): PluginRpcOutcome | null {
  if (hasPluginPermission(plugin, permission)) return null;
  return failure("PERMISSION_DENIED", `permission ${permission} is not granted`);
}

/**
 * Dispatches one plugin RPC call.
 *
 * Methods:
 * - `storage.get { key }` / `storage.set { key, value }` require `storage`
 * - `sessions.list { limit? }` requires `sessions.read` and returns only
 *   summary fields (session id, title, status, agent id, update time)
 * - `worker.call { method, params? }` requires a declared worker and
 *   `background`; forwards to the hub RPC endpoint
 * - `composer.queue { text }` requires `composer.queue` and an active
 *   session composer in the host view
 */
export async function handlePluginRpc(
  plugin: PluginSummary,
  client: PluginBridgeClient,
  method: string,
  params: unknown,
  options: PluginRpcOptions = {},
): Promise<PluginRpcOutcome> {
  if (params !== undefined && !isRecord(params)) {
    return failure("INVALID_REQUEST", "params must be an object");
  }
  const input = isRecord(params) ? params : {};

  switch (method) {
    case "storage.get": {
      const denied = requirePermission(plugin, "storage");
      if (denied) return denied;
      const key = input.key;
      if (typeof key !== "string" || !STORAGE_KEY_PATTERN.test(key)) {
        return failure("INVALID_REQUEST", "invalid storage key");
      }
      const result = await client.pluginKvGet(plugin.manifest.id, key);
      return { ok: true, result: result.value ?? null };
    }
    case "storage.set": {
      const denied = requirePermission(plugin, "storage");
      if (denied) return denied;
      const key = input.key;
      if (typeof key !== "string" || !STORAGE_KEY_PATTERN.test(key)) {
        return failure("INVALID_REQUEST", "invalid storage key");
      }
      if (!("value" in input)) {
        return failure("INVALID_REQUEST", "value is required");
      }
      await client.pluginKvSet(plugin.manifest.id, key, input.value);
      return { ok: true, result: null };
    }
    case "sessions.list": {
      const denied = requirePermission(plugin, "sessions.read");
      if (denied) return denied;
      let limit = DEFAULT_SESSIONS_LIMIT;
      if (input.limit !== undefined) {
        if (typeof input.limit !== "number" || !Number.isFinite(input.limit)) {
          return failure("INVALID_REQUEST", "limit must be a number");
        }
        limit = Math.min(MAX_SESSIONS_LIMIT, Math.max(1, Math.trunc(input.limit)));
      }
      const result = await client.sessions({ limit, archiveState: "active" });
      return {
        ok: true,
        result: result.sessions.map((session) => ({
          session_id: session.session_id,
          title: session.title,
          status: session.status,
          agent_id: session.agent_id,
          updated_at: session.updated_at,
        })),
      };
    }
    case "worker.call": {
      if (plugin.manifest.worker == null) {
        return failure("METHOD_NOT_FOUND", "plugin has no worker");
      }
      const denied = requirePermission(plugin, "background");
      if (denied) return denied;
      const workerMethod = input.method;
      if (typeof workerMethod !== "string" || !RPC_METHOD_PATTERN.test(workerMethod)) {
        return failure("INVALID_REQUEST", "invalid worker method");
      }
      const response = await client.pluginRpc(plugin.manifest.id, {
        method: workerMethod,
        params: normalizeJson(input.params ?? null),
      });
      return { ok: true, result: response.result };
    }
    case "composer.queue": {
      const denied = requirePermission(plugin, "composer.queue");
      if (denied) return denied;
      const text = input.text;
      if (
        typeof text !== "string" ||
        text.trim() === "" ||
        text.length > MAX_COMPOSER_QUEUE_TEXT_LEN
      ) {
        return failure(
          "INVALID_REQUEST",
          `text must be a non-empty string within ${MAX_COMPOSER_QUEUE_TEXT_LEN} characters`,
        );
      }
      if (options.queueComposerReply === undefined) {
        return failure("INVALID_CONTEXT", "composer is not available in this view");
      }
      options.queueComposerReply(text);
      return { ok: true, result: null };
    }
    default:
      return failure("METHOD_NOT_FOUND", `unknown method: ${method}`);
  }
}

/**
 * Handles a raw RPC call and converts host errors into structured bridge errors.
 */
export async function dispatchPluginRpc(
  plugin: PluginSummary,
  client: PluginBridgeClient,
  method: string,
  params: unknown,
  options: PluginRpcOptions = {},
): Promise<PluginRpcOutcome> {
  try {
    return await handlePluginRpc(plugin, client, method, params, options);
  } catch (error) {
    return failure("HOST_ERROR", error instanceof Error ? error.message : String(error));
  }
}
