import { describe, expect, it } from "vitest";
import {
  browserSettingsPath,
  hubSettingsPath,
  isNodeTabAvailable,
  nodeSettingsPath,
  resolveDefaultNodeId,
  settingsHomePath,
  settingsPathForTarget,
} from "./settings-routes.ts";

describe("settings-routes", () => {
  it("offers every node tab", () => {
    expect(isNodeTabAvailable("process")).toBe(true);
    expect(isNodeTabAvailable("audit")).toBe(true);
    expect(isNodeTabAvailable("agents")).toBe(true);
  });

  it("builds settings paths and encodes node ids", () => {
    expect(hubSettingsPath()).toBe("/settings/hub/general");
    expect(hubSettingsPath("tokens")).toBe("/settings/hub/tokens");
    expect(hubSettingsPath("plugins")).toBe("/settings/hub/plugins");
    expect(browserSettingsPath()).toBe("/settings/browser/appearance");
    expect(nodeSettingsPath("agents", "node/1")).toBe("/settings/nodes/node%2F1/agents");
    expect(nodeSettingsPath("agents", null)).toBe("/settings/nodes");
    expect(settingsHomePath()).toBe("/settings/hub/general");
  });

  it("resolves the first online node id", () => {
    const nodes = [
      { node_id: "off", is_online: false },
      { node_id: "on-1", is_online: true },
      { node_id: "on-2", is_online: true },
    ];
    expect(resolveDefaultNodeId(nodes)).toBe("on-1");
    expect(resolveDefaultNodeId([{ node_id: "off", is_online: false }])).toBeNull();
  });

  it("resolves search entry targets across current/hub/node/browser", () => {
    expect(settingsPathForTarget("current", "process", { nodeId: "n1" })).toBe(
      "/settings/hub/process",
    );
    expect(settingsPathForTarget("node", "process", { nodeId: "n1" })).toBe(
      "/settings/nodes/n1/process",
    );
    expect(settingsPathForTarget("node", "agents", { nodeId: null })).toBe("/settings/nodes");
    expect(settingsPathForTarget("browser", "notifications", { nodeId: "n1" })).toBe(
      "/settings/browser/notifications",
    );
  });
});
