<script lang="ts">
  import { untrack } from "svelte";
  import { languageForPath } from "#lib/code-languages.ts";
  import { theme } from "#lib/theme.svelte.ts";
  import { m } from "#lib/paraglide/messages.js";

  interface Props {
    /** File path, used for the language and to recreate the model. */
    path: string;
    /** Last text loaded from the server (not the live draft). */
    text: string;
    /** Text the model starts from when it is created (defaults to `text`). */
    initialValue?: string;
    readOnly?: boolean;
    /** Bumping this discards the buffer and restores `text`. */
    resetVersion?: number;
    onchange?: (text: string) => void;
    onsave?: () => void;
  }

  let {
    path,
    text,
    initialValue,
    readOnly = false,
    resetVersion = 0,
    onchange,
    onsave,
  }: Props = $props();

  let container = $state<HTMLDivElement | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);

  type MonacoModule = typeof import("monaco-editor/editor/editor.api");
  let editor: import("monaco-editor").editor.IStandaloneCodeEditor | null = null;
  let model: import("monaco-editor").editor.ITextModel | null = null;
  let monacoRef: MonacoModule | null = null;
  let disposed = false;
  let applyingExternal = false;
  const dark = $derived(theme.isDark);
  const monacoTheme = $derived(dark ? "vs-dark" : "vs");

  $effect(() => {
    const element = container;
    // Read the content props untracked so a baseline or draft update never
    // recreates the editor (and loses the live buffer). Only the path and the
    // read-only flag decide whether the editor is rebuilt.
    const filePath = path;
    const initialText = untrack(() => initialValue ?? text);
    const isReadOnly = readOnly;
    if (element === null) return;
    disposed = false;
    loading = true;
    error = null;

    void (async () => {
      try {
        // Same minimal Monaco entry as the read-only diff viewer: no language
        // service workers are needed for plain editing.
        const monaco = await import("monaco-editor/editor/editor.api");
        await import("monaco-editor/basic-languages/monaco.contribution");
        const EditorWorker = (await import("monaco-editor/editor/editor.worker?worker")).default;
        (self as unknown as { MonacoEnvironment: { getWorker: () => Worker } }).MonacoEnvironment =
          {
            getWorker: () => new EditorWorker(),
          };
        if (disposed) return;

        monacoRef = monaco;
        model = monaco.editor.createModel(initialText, languageForPath(filePath));
        editor = monaco.editor.create(element, {
          model,
          automaticLayout: true,
          readOnly: isReadOnly,
          minimap: { enabled: false },
          scrollBeyondLastLine: false,
          fontSize: 12,
          renderWhitespace: "selection",
          theme: theme.isDark ? "vs-dark" : "vs",
        });
        editor.onDidChangeModelContent(() => {
          if (applyingExternal) return;
          onchange?.(editor?.getValue() ?? "");
        });
        if (!isReadOnly) {
          editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => onsave?.());
        }
        loading = false;
      } catch (cause) {
        if (disposed) return;
        error = cause instanceof Error ? cause.message : String(cause);
        loading = false;
      }
    })();

    return () => {
      disposed = true;
      editor?.dispose();
      editor = null;
      model?.dispose();
      model = null;
      monacoRef = null;
    };
  });

  $effect(() => {
    monacoRef?.editor.setTheme(monacoTheme);
  });

  // Replacing the buffer happens only on an explicit reset (`resetVersion`),
  // never because the baseline moved (save, external refresh). Typing writes
  // back through `onchange`, so this cannot fight the user's edits.
  $effect(() => {
    const version = resetVersion;
    void version;
    const next = untrack(() => text);
    const current = model;
    if (current === null) return;
    if (current.getValue() === next) return;
    applyingExternal = true;
    current.setValue(next);
    applyingExternal = false;
  });

  export function focus(): void {
    editor?.focus();
  }
</script>

<div class="relative h-full min-h-0 overflow-hidden">
  <div bind:this={container} class="h-full w-full"></div>
  {#if error !== null}
    <p
      class="text-destructive bg-background/80 absolute inset-0 flex items-center justify-center p-4 text-center text-[13px]"
    >
      {m.diff_load_failed()}
    </p>
  {:else if loading}
    <p
      class="text-muted-foreground bg-background/80 absolute inset-0 flex items-center justify-center text-[13px]"
    >
      {m.diff_loading_editor()}
    </p>
  {/if}
</div>
