import { describe, expect, it } from "vitest";
import { decodeWorkspacePath, encodeWorkspacePath, workspaceRoute } from "./route.ts";

describe("workspace route encoding", () => {
  it("round-trips POSIX, Windows and non-ASCII paths", () => {
    const paths = [
      "/home/ubuntu/ghq/github.com/nazo6/flexagent",
      "C:\\Users\\nazo6\\repo",
      "\\\\server\\share\\repo",
      "/home/ユーザー/リポジトリ",
    ];
    for (const path of paths) {
      expect(decodeWorkspacePath(encodeWorkspacePath(path))).toBe(path);
    }
  });

  it("uses only URL-safe characters and omits padding", () => {
    const encoded = encodeWorkspacePath("/home/ubuntu/repo");
    expect(encoded).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(encoded.endsWith("=")).toBe(false);
  });

  it("rejects invalid segments", () => {
    expect(decodeWorkspacePath("")).toBeNull();
    expect(decodeWorkspacePath("not base64")).toBeNull();
    expect(decodeWorkspacePath("a/b")).toBeNull();
    expect(decodeWorkspacePath("====")).toBeNull();
  });

  it("builds a path route with an encoded node id", () => {
    expect(workspaceRoute("node 1", "/repo")).toBe(
      `/workspaces/node%201/${encodeWorkspacePath("/repo")}`,
    );
  });
});
