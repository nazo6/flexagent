import { ApiError } from "#lib/api/errors.ts";
import { ApiClient } from "#lib/api/client.ts";
import type { SystemInfoResponse } from "#lib/generated/bindings.ts";
import { m } from "#lib/paraglide/messages.js";

/**
 * Store that manages the connection to the hub and auth state.
 *
 * The hub serves the sole client surface; authentication uses a host-scoped
 * session cookie (`fxg_session_hub`) or an `Authorization: Bearer` token.
 */
export class ConnectionStore {
  /** Current origin ('' at build time). */
  readonly origin = typeof location !== "undefined" ? location.origin : "";

  /** Hub system info (null when not fetched). */
  systemInfo = $state<SystemInfoResponse | null>(null);
  /** Whether authenticated (Cookie / Bearer established). */
  authenticated = $state(false);
  /** Whether the token input dialog should be shown. */
  tokenRequired = $state(false);
  /** Whether the initial system/info check has completed. */
  ready = $state(false);
  /** Connection error such as network unreachability. */
  error = $state<string | null>(null);

  readonly client = new ApiClient({ baseUrl: "" });

  /**
   * Probe `GET /api/v1/system/info` to verify reachability and auth state.
   */
  async probe(): Promise<void> {
    try {
      this.systemInfo = await this.client.systemInfo();
      this.authenticated = true;
      this.tokenRequired = false;
      this.error = null;
    } catch (err) {
      this.systemInfo = null;
      this.authenticated = false;
      if (err instanceof ApiError && err.isUnauthorized) {
        this.tokenRequired = true;
        this.error = null;
      } else {
        this.tokenRequired = false;
        this.error = err instanceof Error ? err.message : String(err);
      }
    } finally {
      this.ready = true;
    }
  }

  /** Validate the token and establish the session Cookie. */
  async login(token: string): Promise<void> {
    const trimmed = token.trim();
    if (!trimmed) throw new Error(m.lib_token_required());
    await this.client.authLogin(trimmed);
    this.tokenRequired = false;
    await this.probe();
    if (!this.authenticated) {
      throw new Error(m.lib_token_accepted_probe_failed());
    }
  }

  /**
   * Apply a token that the server already accepted (e.g. the auth token rotate
   * response, which also sets the session cookie atomically).
   */
  async applyToken(token: string): Promise<void> {
    this.client.setToken(token);
    this.tokenRequired = false;
    await this.probe();
  }

  /** Invalidate the session Cookie. */
  async logout(): Promise<void> {
    try {
      await this.client.authLogout();
    } finally {
      this.client.setToken(null);
      await this.probe();
    }
  }
}
