/**
 * Splits assistant message text into Markdown and plugin-rendered chat blocks.
 *
 * A plugin contributes a chat block language through `manifest.ui.chat_blocks`
 * (for example `ui`). When the user granted `ui.chat_block`, matching fenced
 * code blocks are extracted from the message and handed to the plugin iframe;
 * everything else stays Markdown rendered by the host.
 */

import type { PluginSummary } from "#lib/generated/bindings.ts";

export interface PluginChatBlockHandler {
  plugin: PluginSummary;
  language: string;
  title: string;
}

export type PluginChatSegment =
  | { kind: "markdown"; key: string; text: string }
  | {
      kind: "plugin";
      key: string;
      plugin: PluginSummary;
      language: string;
      title: string;
      source: string;
    };

interface OpeningFence {
  char: "`" | "~";
  length: number;
  language: string;
}

function parseOpeningFence(line: string): OpeningFence | null {
  const match = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
  if (match === null) return null;
  const fence = match[1];
  const char = fence[0] === "`" ? "`" : "~";
  const info = match[2].trim();
  if (char === "`" && info.includes("`")) return null;
  const language = info.split(/\s+/)[0] ?? "";
  return { char, length: fence.length, language };
}

function isClosingFence(line: string, char: string, minLength: number): boolean {
  const match = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line);
  if (match === null) return false;
  return match[1][0] === char && match[1].length >= minLength;
}

function shortHash(value: string): string {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

/** Selects enabled plugins that may render each declared chat block language. */
export function chatBlockHandlers(
  plugins: readonly PluginSummary[],
): Map<string, PluginChatBlockHandler> {
  const handlers = new Map<string, PluginChatBlockHandler>();
  for (const plugin of plugins) {
    if (!plugin.enabled) continue;
    if (!plugin.granted_permissions.includes("ui.chat_block")) continue;
    const ui = plugin.manifest.ui;
    if (ui == null) continue;
    for (const block of ui.chat_blocks ?? []) {
      if (handlers.has(block.language)) continue;
      handlers.set(block.language, {
        plugin,
        language: block.language,
        title: block.title?.trim() ? block.title : (ui.title ?? plugin.manifest.name),
      });
    }
  }
  return handlers;
}

/**
 * Segments one message body into Markdown and plugin chat blocks.
 *
 * Only closed fences are extracted; an unterminated fence (for example while
 * the answer is still streaming) stays in the Markdown segment.
 */
export function splitPluginChatBlocks(
  text: string,
  handlers: ReadonlyMap<string, PluginChatBlockHandler>,
): PluginChatSegment[] {
  if (handlers.size === 0) {
    return [{ kind: "markdown", key: "markdown-0", text }];
  }
  const lines = text.split("\n");
  const segments: PluginChatSegment[] = [];
  let markdownStart = 0;
  let segmentIndex = 0;

  function pushMarkdown(endLine: number): void {
    if (endLine <= markdownStart) return;
    const value = lines.slice(markdownStart, endLine).join("\n");
    if (value.trim() === "" && segments.length > 0) return;
    segments.push({ kind: "markdown", key: `markdown-${segmentIndex}`, text: value });
    segmentIndex += 1;
  }

  let lineIndex = 0;
  while (lineIndex < lines.length) {
    const opening = parseOpeningFence(lines[lineIndex]);
    if (opening === null) {
      lineIndex += 1;
      continue;
    }
    let closingIndex = -1;
    for (let index = lineIndex + 1; index < lines.length; index += 1) {
      if (isClosingFence(lines[index], opening.char, opening.length)) {
        closingIndex = index;
        break;
      }
    }
    if (closingIndex === -1) {
      // Incomplete fence: leave the remainder to the Markdown renderer.
      break;
    }
    const handler = handlers.get(opening.language);
    if (handler !== undefined) {
      pushMarkdown(lineIndex);
      const source = lines.slice(lineIndex + 1, closingIndex).join("\n");
      segments.push({
        kind: "plugin",
        key: `plugin-${handler.plugin.manifest.id}-${opening.language}-${segmentIndex}-${shortHash(source)}`,
        plugin: handler.plugin,
        language: opening.language,
        title: handler.title,
        source,
      });
      segmentIndex += 1;
      markdownStart = closingIndex + 1;
    }
    lineIndex = closingIndex + 1;
  }

  if (markdownStart < lines.length) {
    const value = lines.slice(markdownStart).join("\n");
    if (value.trim() !== "" || segments.length === 0) {
      segments.push({ kind: "markdown", key: `markdown-${segmentIndex}`, text: value });
    }
  }
  if (segments.length === 0) {
    segments.push({ kind: "markdown", key: "markdown-0", text });
  }
  return segments;
}
