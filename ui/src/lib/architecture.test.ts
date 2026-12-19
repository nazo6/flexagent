import { readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Guardrails for frontend architecture decisions that are easy to regress:
 * responsive breakpoints go through ui-traits, colors use semantic tokens, and
 * user-visible copy goes through paraglide messages.
 */
const ROOT = process.cwd();
const SRC = resolve(ROOT, "src");

function sourceFiles(extensions: readonly string[]): string[] {
  const files: string[] = [];
  const skip = new Set(["generated", "paraglide", "ui"]);
  const walk = (directory: string): void => {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      if (entry.isDirectory()) {
        if (skip.has(entry.name)) continue;
        walk(join(directory, entry.name));
      } else if (entry.isFile() && extensions.some((extension) => entry.name.endsWith(extension))) {
        if (entry.name.includes(".test.")) continue;
        files.push(join(directory, entry.name));
      }
    }
  };
  walk(SRC);
  return files.sort();
}

function relativePath(file: string): string {
  return relative(ROOT, file).replaceAll("\\", "/");
}

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/[^\n]*/g, "");
}

function lineOf(source: string, index: number): number {
  return source.slice(0, index).split("\n").length;
}

describe("frontend architecture guards", () => {
  it("reads viewport media queries only through the shared traits", () => {
    const allowed = new Set([
      "src/lib/media.svelte.ts",
      "src/lib/motion.svelte.ts",
      "src/lib/pointer.ts",
      "src/lib/ui-traits.svelte.ts",
      "src/lib/viewport.ts",
    ]);
    const pattern = /\bwindow\.(?:innerWidth|innerHeight|matchMedia)\b|\bmatchMedia\s*\(/g;
    const violations: string[] = [];
    for (const file of sourceFiles([".ts", ".svelte"])) {
      const path = relativePath(file);
      if (allowed.has(path)) continue;
      const source = stripComments(readFileSync(file, "utf8"));
      for (const match of source.matchAll(pattern)) {
        violations.push(`${path}:${lineOf(source, match.index ?? 0)} ${match[0]}`);
      }
    }
    expect(violations).toEqual([]);
  });

  it("uses semantic color tokens instead of raw palette values", () => {
    const allowed = new Set([
      "src/lib/brand-icon.ts",
      "src/lib/components/terminal/ghostty-adapter.ts",
      "src/lib/components/MarkdownText.svelte",
    ]);
    const palette =
      /\b(?:bg|text|border|ring|from|via|to|fill|stroke)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)(?:-\d{2,3})?\b/g;
    const hex = /#[0-9a-fA-F]{3,8}\b/g;
    const violations: string[] = [];
    for (const file of sourceFiles([".ts", ".svelte"])) {
      const path = relativePath(file);
      if (allowed.has(path)) continue;
      const source = stripComments(readFileSync(file, "utf8"));
      for (const pattern of [palette, hex]) {
        for (const match of source.matchAll(pattern)) {
          violations.push(`${path}:${lineOf(source, match.index ?? 0)} ${match[0]}`);
        }
      }
    }
    expect(violations).toEqual([]);
  });

  it("routes static user-visible copy through paraglide messages", () => {
    const allowedCopy = new Set(["FlexAgent", "- FlexAgent", "esc"]);
    const violations: string[] = [];
    for (const file of sourceFiles([".svelte"])) {
      const source = readFileSync(file, "utf8");
      const path = relativePath(file);
      const markup = source
        .replace(/<script\b[\s\S]*?<\/script>/g, "")
        .replace(/<style\b[\s\S]*?<\/style>/g, "")
        .replace(/<!--[\s\S]*?-->/g, "")
        .replace(/<(code|pre)\b[\s\S]*?<\/\1>/g, "");
      let cleaned = "";
      let depth = 0;
      for (const character of markup) {
        if (character === "{") {
          depth += 1;
          continue;
        }
        if (character === "}") {
          if (depth > 0) depth -= 1;
          continue;
        }
        if (depth === 0) cleaned += character;
      }
      for (const match of cleaned.matchAll(/>([^<>]+)</g)) {
        const text = match[1].trim().replace(/\s+/g, " ");
        if (!/[A-Za-z]{2,}/.test(text) || allowedCopy.has(text)) continue;
        violations.push(`${path}:${lineOf(source, source.indexOf(text))} ${JSON.stringify(text)}`);
      }
      for (const match of source.matchAll(
        /\b(title|aria-label|aria-description|alt)="([^"]*[A-Za-z]{2,}[^"]*)"/g,
      )) {
        violations.push(`${path}:${lineOf(source, match.index ?? 0)} ${match[1]}=${match[2]}`);
      }
    }
    expect(violations).toEqual([]);
  });
});
