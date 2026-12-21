import { describe, expect, it } from "vitest";
import type { PluginSummary } from "#lib/generated/bindings.ts";
import { chatBlockHandlers, splitPluginChatBlocks } from "./chat-blocks.ts";

function plugin(overrides: Partial<PluginSummary> = {}): PluginSummary {
  return {
    manifest: {
      id: "genui",
      name: "Generative UI",
      version: "0.1.0",
      api_version: 1,
      ui: {
        title: "Generative UI",
        entry: "index.html",
        chat_blocks: [{ language: "ui", title: "Generative UI card" }],
      },
    },
    requested_permissions: ["ui.panel", "ui.chat_block"],
    granted_permissions: ["ui.panel", "ui.chat_block"],
    enabled: true,
    installed_at: 1,
    updated_at: 1,
    ...overrides,
  };
}

describe("plugin chat blocks", () => {
  it("selects only enabled plugins granted ui.chat_block", () => {
    const enabled = plugin();
    const disabled = plugin({ enabled: false });
    const revoked = plugin({
      manifest: { ...plugin().manifest, id: "revoked" },
      granted_permissions: ["ui.panel"],
    });
    const handlers = chatBlockHandlers([disabled, revoked, enabled]);
    expect([...handlers.keys()]).toEqual(["ui"]);
    expect(handlers.get("ui")?.plugin.manifest.id).toBe("genui");
    expect(handlers.get("ui")?.title).toBe("Generative UI card");
  });

  it("splits a closed fenced block and keeps surrounding markdown", () => {
    const handlers = chatBlockHandlers([plugin()]);
    const source = '{\n  "title": "Pick"\n}';
    const segments = splitPluginChatBlocks(
      `Before.\n\n\`\`\`ui\n${source}\n\`\`\`\n\nAfter.`,
      handlers,
    );
    expect(segments.map((segment) => segment.kind)).toEqual(["markdown", "plugin", "markdown"]);
    expect(segments[0]).toMatchObject({ kind: "markdown", text: "Before.\n" });
    expect(segments[1]).toMatchObject({
      kind: "plugin",
      language: "ui",
      title: "Generative UI card",
      source,
    });
    expect(segments[2]).toMatchObject({ kind: "markdown", text: "\nAfter." });
  });

  it("leaves incomplete, unknown-language and nested fences as markdown", () => {
    const handlers = chatBlockHandlers([plugin()]);
    const incomplete = 'Intro\n```ui\n{"title":"Half';
    expect(splitPluginChatBlocks(incomplete, handlers)).toEqual([
      { kind: "markdown", key: "markdown-0", text: incomplete },
    ]);

    const unknown = "Intro\n```json\n{}\n```\nOutro";
    expect(splitPluginChatBlocks(unknown, handlers)).toEqual([
      { kind: "markdown", key: "markdown-0", text: unknown },
    ]);

    const longerFence = '```ui\n{"x":"```"}\n````\n';
    const segments = splitPluginChatBlocks(longerFence, handlers);
    expect(segments).toHaveLength(1);
    expect(segments[0]).toMatchObject({
      kind: "plugin",
      source: '{"x":"```"}',
    });
  });

  it("changes the plugin segment key when its source changes", () => {
    const handlers = chatBlockHandlers([plugin()]);
    const first = splitPluginChatBlocks('```ui\n{"a":1}\n```', handlers)[0];
    const second = splitPluginChatBlocks('```ui\n{"a":2}\n```', handlers)[0];
    expect(first?.kind).toBe("plugin");
    expect(second?.kind).toBe("plugin");
    expect(first?.key).not.toBe(second?.key);
  });
});
