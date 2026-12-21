import { describe, expect, it, vi } from "vitest";
import type { PluginSummary } from "#lib/generated/bindings.ts";
import { dispatchPluginRpc, handlePluginRpc, type PluginBridgeClient } from "./bridge.ts";
import { injectPluginDocument, themeCss } from "./document.ts";

function plugin(granted: string[]): PluginSummary {
  return {
    manifest: {
      id: "hello",
      name: "Hello",
      version: "0.1.0",
      api_version: 1,
      description: "PoC",
      permissions: ["ui.panel", "sessions.read", "storage"],
      ui: { title: "Hello" },
    },
    granted_permissions: granted,
    enabled: true,
    installed_at: 1,
    updated_at: 1,
  };
}

function fakeClient() {
  const pluginKvGet = vi.fn(async () => ({ value: { count: 2 } }));
  const pluginKvSet = vi.fn(async () => {});
  const sessions = vi.fn(async () => ({
    sessions: [
      {
        session_id: "s1",
        title: "First session",
        status: "running",
        agent_id: "opencode",
        updated_at: 123,
        local_path: "/secret/path",
      },
    ],
    has_more: false,
    project_cursors: [],
  }));
  const client = { pluginKvGet, pluginKvSet, sessions } as unknown as PluginBridgeClient;
  return { client, pluginKvGet, pluginKvSet, sessions };
}

describe("plugin bridge", () => {
  it("denies storage and sessions calls when the permission was not granted", async () => {
    const { client, pluginKvGet, sessions } = fakeClient();
    const deniedStorage = await handlePluginRpc(plugin(["ui.panel"]), client, "storage.get", {
      key: "counter",
    });
    expect(deniedStorage).toEqual({
      ok: false,
      error: { code: "PERMISSION_DENIED", message: "permission storage is not granted" },
    });
    const deniedSessions = await handlePluginRpc(plugin([]), client, "sessions.list", {});
    expect(deniedSessions).toMatchObject({
      ok: false,
      error: { code: "PERMISSION_DENIED" },
    });
    expect(pluginKvGet).not.toHaveBeenCalled();
    expect(sessions).not.toHaveBeenCalled();
  });

  it("allows storage and sessions calls when granted, exposing only summary fields", async () => {
    const { client, pluginKvSet, sessions } = fakeClient();
    const granted = plugin(["ui.panel", "storage", "sessions.read"]);
    const storageGet = await handlePluginRpc(granted, client, "storage.get", { key: "counter" });
    expect(storageGet).toEqual({ ok: true, result: { count: 2 } });
    const storageSet = await handlePluginRpc(granted, client, "storage.set", {
      key: "counter",
      value: { count: 3 },
    });
    expect(storageSet).toEqual({ ok: true, result: null });
    expect(pluginKvSet).toHaveBeenCalledWith("hello", "counter", { count: 3 });
    const listed = await handlePluginRpc(granted, client, "sessions.list", { limit: 500 });
    expect(sessions).toHaveBeenCalledWith({ limit: 50, archiveState: "active" });
    expect(listed).toEqual({
      ok: true,
      result: [
        {
          session_id: "s1",
          title: "First session",
          status: "running",
          agent_id: "opencode",
          updated_at: 123,
        },
      ],
    });
  });

  it("rejects invalid keys and unknown methods", async () => {
    const { client } = fakeClient();
    const granted = plugin(["ui.panel", "storage"]);
    expect(
      await handlePluginRpc(granted, client, "storage.get", { key: "../escape" }),
    ).toMatchObject({ ok: false, error: { code: "INVALID_REQUEST" } });
    expect(await handlePluginRpc(granted, client, "bogus", {})).toMatchObject({
      ok: false,
      error: { code: "METHOD_NOT_FOUND" },
    });
    expect(await handlePluginRpc(granted, client, "storage.get", "nope")).toMatchObject({
      ok: false,
      error: { code: "INVALID_REQUEST" },
    });
  });

  it("converts host client errors into a bridge error", async () => {
    const { client, pluginKvGet } = fakeClient();
    pluginKvGet.mockRejectedValueOnce(new Error("hub unavailable"));
    const outcome = await dispatchPluginRpc(plugin(["storage"]), client, "storage.get", {
      key: "counter",
    });
    expect(outcome).toEqual({
      ok: false,
      error: { code: "HOST_ERROR", message: "hub unavailable" },
    });
  });
});

describe("plugin document injection", () => {
  it("injects the CSP meta and theme tokens into head", () => {
    const doc = injectPluginDocument(
      "<!doctype html><html><head><title>x</title></head><body></body></html>",
      { "--background": "white", "--signal": "red" },
    );
    expect(doc).toContain('http-equiv="Content-Security-Policy"');
    expect(doc).toContain("connect-src 'none'");
    expect(doc).toContain(
      '<style id="fxg-plugin-theme">:root{--background:white;--signal:red;}</style>',
    );
    expect(doc.indexOf("Content-Security-Policy")).toBeLessThan(doc.indexOf("<title>"));
  });

  it("creates a head when missing and drops unsafe token values", () => {
    expect(themeCss({ "--ok": "green", "--bad": "red;}</style><script>" })).toBe(
      ":root{--ok:green;}",
    );
    const doc = injectPluginDocument("<html><body>fragment</body></html>", {});
    expect(doc).toContain("<head><meta");
    expect(doc).not.toContain("fxg-plugin-theme");
  });
});
