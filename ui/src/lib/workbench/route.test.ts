import { describe, expect, it } from "vitest";
import {
  decodeProjectId,
  decodeWorkspacePath,
  encodeProjectId,
  encodeWorkspacePath,
  projectRoute,
  sessionWorkspaceRoute,
  workspaceRoute,
} from "./route.ts";

describe("workspace route encoding", () => {
  it("round-trips POSIX, Windows and non-ASCII paths", () => {
    const paths = [
      "/home/ubuntu/ghq/github.com/nazo6/flexagent",
      "C:\\Users\\nazo6\\repo",
      "\\\\server\\share\\repo",
      "/home/ユーザー/リポジトリ", // allow-japanese: non-ASCII path encoding test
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

  it("builds a path route with an encoded project and node id", () => {
    expect(workspaceRoute("github.com/nazo6/flexagent", "node 1", "/repo")).toBe(
      `/projects/${encodeProjectId("github.com/nazo6/flexagent")}/workspaces/node%201/${encodeWorkspacePath("/repo")}`,
    );
  });
});

describe("project route encoding", () => {
  it("round-trips Git remotes, user keys and local-only IDs", () => {
    const projectIds = [
      "github.com/nazo6/flexagent",
      "user:shared-project",
      "local:node-1:deadbeef",
      "例え/プロジェクト", // allow-japanese: non-ASCII project ID encoding test
    ];
    for (const projectId of projectIds) {
      expect(decodeProjectId(encodeProjectId(projectId))).toBe(projectId);
    }
  });

  it("keeps the project ID in one URL-safe segment", () => {
    const encoded = encodeProjectId("github.com/nazo6/flexagent");
    expect(encoded).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(encoded).not.toContain("/");
    expect(encoded.endsWith("=")).toBe(false);
  });

  it("builds a Project Home route", () => {
    expect(projectRoute("github.com/nazo6/flexagent")).toBe(
      `/projects/${encodeProjectId("github.com/nazo6/flexagent")}`,
    );
  });
});

describe("session workspace route", () => {
  it("focuses the session and optional sequence", () => {
    const route = sessionWorkspaceRoute(
      {
        session_id: "session-1",
        project_id: "github.com/nazo6/flexagent",
        node_id: "node-1",
        local_path: "/repo",
      },
      42,
    );
    expect(route).toBe(
      `${workspaceRoute("github.com/nazo6/flexagent", "node-1", "/repo")}?session=session-1&seq=42`,
    );
  });

  it("omits seq when it is not provided", () => {
    const route = sessionWorkspaceRoute({
      session_id: "session-1",
      project_id: "project-1",
      node_id: "node-1",
      local_path: "/repo",
    });
    expect(route).toBe(`${workspaceRoute("project-1", "node-1", "/repo")}?session=session-1`);
  });
});
