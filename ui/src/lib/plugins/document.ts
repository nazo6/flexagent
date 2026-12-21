/**
 * Builds the self-contained document handed to the sandboxed plugin iframe.
 *
 * The hub serves `index.html` with a restrictive CSP; a `srcdoc` iframe does
 * not receive response headers, so the same CSP is injected as a meta tag here
 * (blocking network accesses) and the host's semantic theme tokens are copied
 * in as CSS custom properties.
 */

export const PLUGIN_CSP =
  "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'";

/** Semantic CSS custom properties exposed to plugin panels. */
export const PLUGIN_THEME_TOKENS = [
  "--background",
  "--foreground",
  "--card",
  "--card-foreground",
  "--popover",
  "--popover-foreground",
  "--primary",
  "--primary-foreground",
  "--secondary",
  "--secondary-foreground",
  "--muted",
  "--muted-foreground",
  "--accent",
  "--accent-foreground",
  "--destructive",
  "--border",
  "--input",
  "--ring",
  "--radius",
  "--canvas",
  "--surface",
  "--ink",
  "--muted-ink",
  "--line",
  "--chip",
  "--signal",
  "--selection",
  "--ok",
  "--warn",
  "--danger",
] as const;

/** Reads the current semantic theme tokens from the host document. */
export function collectThemeVariables(): Record<string, string> {
  const variables: Record<string, string> = {};
  if (typeof document === "undefined") return variables;
  const computed = getComputedStyle(document.documentElement);
  for (const token of PLUGIN_THEME_TOKENS) {
    const value = computed.getPropertyValue(token).trim();
    if (value !== "") variables[token] = value;
  }
  return variables;
}

/** Serializes theme variables into a `:root` style rule. */
export function themeCss(variables: Record<string, string>): string {
  const declarations = Object.entries(variables)
    .filter(([name, value]) => /^--[a-z0-9-]+$/i.test(name) && !/[{};<>]/.test(value))
    .map(([name, value]) => `${name}:${value};`)
    .join("");
  return declarations === "" ? "" : `:root{${declarations}}`;
}

/** Injects the CSP meta tag and theme style into the plugin's HTML head. */
export function injectPluginDocument(html: string, variables: Record<string, string>): string {
  const css = themeCss(variables);
  const head = [
    `<meta http-equiv="Content-Security-Policy" content="${PLUGIN_CSP}">`,
    css === "" ? "" : `<style id="fxg-plugin-theme">${css}</style>`,
  ].join("");
  const headMatch = /<head(?:\s[^>]*)?>/i.exec(html);
  if (headMatch) {
    const index = headMatch.index + headMatch[0].length;
    return `${html.slice(0, index)}${head}${html.slice(index)}`;
  }
  const htmlMatch = /<html(?:\s[^>]*)?>/i.exec(html);
  if (htmlMatch) {
    const index = htmlMatch.index + htmlMatch[0].length;
    return `${html.slice(0, index)}<head>${head}</head>${html.slice(index)}`;
  }
  return `<!doctype html><html><head>${head}</head><body>${html}</body></html>`;
}
