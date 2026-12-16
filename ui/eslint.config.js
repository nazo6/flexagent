import js from "@eslint/js";
import paraglide from "@inlang/paraglide-js/eslint";
import vitest from "@vitest/eslint-plugin";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import tseslint from "typescript-eslint";

export default [
  {
    ignores: [
      "build/**",
      ".svelte-kit/**",
      "node_modules/**",
      "src/lib/generated/**",
      "src/lib/paraglide/**",
    ],
  },

  // Base rules; Oxlint's categories used to supply these implicitly.
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...svelte.configs["flat/recommended"],

  // Svelte files need TypeScript inside `<script lang="ts">` and runes modules.
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
  },

  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
    rules: {
      // Plain collections are used where reactivity is deliberately unnecessary
      // (lookup caches, gesture state); SvelteMap/Set stays a per-case decision.
      "svelte/prefer-svelte-reactivity": "off",
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_", caughtErrorsIgnorePattern: "^_" },
      ],
      // Responsive behavior belongs to ui-traits / shared media helpers.
      "no-restricted-syntax": [
        "error",
        {
          selector: "MemberExpression[object.name='window'][property.name='innerWidth']",
          message: "Use uiTraits / viewport helpers instead of reading window.innerWidth directly.",
        },
        {
          selector: "MemberExpression[object.name='window'][property.name='innerHeight']",
          message:
            "Use uiTraits / viewport helpers instead of reading window.innerHeight directly.",
        },
        {
          selector: "MemberExpression[object.name='window'][property.name='matchMedia']",
          message: "Use MediaQueryStore or a uiTraits capability instead of window.matchMedia.",
        },
        {
          selector: "CallExpression[callee.name='matchMedia']",
          message: "Use MediaQueryStore or a uiTraits capability instead of matchMedia.",
        },
      ],
    },
  },

  {
    files: [
      "src/lib/media.svelte.ts",
      "src/lib/motion.svelte.ts",
      "src/lib/pointer.ts",
      "src/lib/ui-traits.svelte.ts",
      "src/lib/viewport.ts",
    ],
    rules: {
      "no-restricted-syntax": "off",
    },
  },

  {
    files: ["**/*.svelte"],
    rules: {
      "svelte/no-at-html-tags": "error",
      // Scroll, focus and terminal integration need direct DOM access.
      "svelte/no-dom-manipulating": "off",
      // Migrating every link/goto to SvelteKit's resolve() is tracked separately.
      "svelte/no-navigation-without-resolve": "off",
      // Fold compiler warnings into lint instead of leaving them to svelte-check.
      "svelte/valid-compile": "error",
    },
  },

  {
    // `{@html}` is limited to these explicitly reviewed renderers:
    // DOMPurify-sanitized Markdown, Shiki output, and bundled SVG glyphs.
    files: [
      "src/lib/components/MarkdownText.svelte",
      "src/lib/components/diff/ShikiDiff.svelte",
      "src/lib/components/dock/CodeView.svelte",
      "src/lib/components/agent/AgentIcon.svelte",
    ],
    rules: {
      "svelte/no-at-html-tags": "off",
    },
  },

  {
    files: ["src/**/*.{ts,svelte}"],
    plugins: { paraglide },
    rules: {
      "paraglide/no-dynamic-message-access": ["error", { messageModuleDirectories: ["paraglide"] }],
    },
  },

  {
    files: ["src/**/*.test.ts", "src/**/*.test.svelte.ts"],
    ...vitest.configs.recommended,
    languageOptions: { globals: vitest.environments.env.globals },
  },
];
