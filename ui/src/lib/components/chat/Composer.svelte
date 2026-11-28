<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { Button } from "#lib/components/ui/button/index.ts";
  import * as DropdownMenu from "#lib/components/ui/dropdown-menu/index.ts";
  import ComposerCard from "#lib/components/composer/ComposerCard.svelte";
  import ComposerAttachments from "#lib/components/composer/ComposerAttachments.svelte";
  import ComposerAttachImageButton from "#lib/components/composer/ComposerAttachImageButton.svelte";
  import ComposerDraftPicker from "#lib/components/composer/ComposerDraftPicker.svelte";
  import ComposerSendButton from "#lib/components/composer/ComposerSendButton.svelte";
  import ComposerTextarea from "#lib/components/composer/ComposerTextarea.svelte";
  import ConfigOptionPicker from "#lib/components/composer/ConfigOptionPicker.svelte";
  import ModePicker from "#lib/components/composer/ModePicker.svelte";
  import FolderBrowserDialog from "#lib/components/fs/FolderBrowserDialog.svelte";
  import { createComposerAttachments } from "#lib/composer-attachments.svelte.ts";
  import { orderedConfigOptions } from "#lib/config-options.ts";
  import { saveSessionConfigOption, shouldSubmitOnEnter } from "#lib/session-prefs.ts";
  import { composerDrafts, draftScope } from "#lib/stores/composer-drafts.ts";
  import { prefs } from "#lib/stores/prefs.svelte.ts";
  import { onDocumentHidden } from "#lib/visibility.ts";
  import { m } from "#lib/paraglide/messages.js";
  import type {
    NodeSummary,
    SessionControlAction,
    SessionStatus,
  } from "#lib/generated/bindings.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { problems } from "#lib/stores/problems.svelte.ts";
  import type { SessionCapabilities } from "#lib/sync/reducer.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import { toast } from "svelte-sonner";
  import AlertTriangleIcon from "@lucide/svelte/icons/alert-triangle";
  import BanIcon from "@lucide/svelte/icons/ban";
  import FileIcon from "@lucide/svelte/icons/file";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import Minimize2Icon from "@lucide/svelte/icons/minimize-2";
  import MoreHorizontalIcon from "@lucide/svelte/icons/more-horizontal";
  import RotateCcwIcon from "@lucide/svelte/icons/rotate-ccw";
  import ShieldCheckIcon from "@lucide/svelte/icons/shield-check";
  import SlashIcon from "@lucide/svelte/icons/slash";

  let {
    sessionId,
    capabilities = null,
    node = null,
    status = null,
    permissionPolicy = null,
    projectId = "",
    agentId = "",
    /**
     * The last send failed because native restore is unsupported
     * (`RESUME_REQUIRED`). Normally false (sending resumes a stopped session
     * automatically); only when true do we suggest resuming via history replay.
     */
    resumeRequired = $bindable(false),
  }: {
    sessionId: string;
    capabilities?: SessionCapabilities | null;
    node?: NodeSummary | null;
    status?: SessionStatus | null;
    permissionPolicy?: string | null;
    projectId?: string;
    /** Agent ID used to scope favorite models and remembered configuration. */
    agentId?: string;
    resumeRequired?: boolean;
  } = $props();

  // Drafts are loaded from the connected endpoint and cached per scope. The
  // editor stays local until the first edit creates a draft (migrating the old
  // localStorage text on the first load).
  const scope = $derived(draftScope(sessionId));
  const activeDraft = $derived(composerDrafts.activeDraft(scope));
  let text = $state("");
  let editingDraftId = $state<string | null>(null);
  let loadedRevision = $state(0);

  /** Replace the composer text and mirror it into the active draft. */
  function setText(value: string): void {
    text = value;
    composerDrafts.setText(scope, editingDraftId, value);
  }

  /** Replace the composer text (e.g. restoring a reverted user turn). */
  export function restoreText(value: string): void {
    setText(value);
  }
  let sending = $state(false);
  let controlBusy = $state(false);
  let resuming = $state(false);
  let fileBrowserOpen = $state(false);
  /**
   * Policy choice made by this click, shown until the session projection
   * reports the new one. The derived value below drops it once the reported
   * policy changes, so no effect has to mirror the prop into local state.
   */
  let optimisticPolicy = $state<{ base: string | null; value: boolean } | null>(null);

  const autoApprove = $derived(
    optimisticPolicy !== null && optimisticPolicy.base === permissionPolicy
      ? optimisticPolicy.value
      : permissionPolicy === "auto_allow_all",
  );

  const composer = createComposerAttachments({
    onchange: (next) => {
      if (editingDraftId !== null) composerDrafts.setAttachments(scope, editingDraftId, next);
    },
  });
  const attachments = $derived(composer.attachments);

  $effect(() => {
    void composerDrafts
      .ensure(scope, sessionId, sync.connection.client, { projectId })
      .catch((error) => problems.report("load drafts", error));
  });

  // Load the selected draft into the textarea. Switching drafts (or a conflict
  // copy) replaces the editor contents; typing does not. A revision bump for
  // the same draft is a remote update (the store skips it while edits are
  // pending).
  $effect(() => {
    const draft = activeDraft;
    if (draft === null) {
      // The active draft was deleted elsewhere: keep the text, but let the
      // next edit create a fresh draft instead of writing into a ghost.
      if (editingDraftId !== null) {
        editingDraftId = null;
        loadedRevision = 0;
      }
      return;
    }
    if (draft.draft_id !== editingDraftId) {
      editingDraftId = draft.draft_id;
      loadedRevision = draft.revision;
      text = draft.body;
      // Restoring a draft is not a user edit; do not mirror it back.
      composer.replace(draft.attachments ?? [], false);
      return;
    }
    if (draft.revision !== loadedRevision) {
      loadedRevision = draft.revision;
      text = draft.body;
    }
  });

  const saveStatus = $derived(
    editingDraftId === null ? null : composerDrafts.saveStatus(editingDraftId),
  );

  function flushDraft(): void {
    composerDrafts.setText(scope, editingDraftId, text);
    if (editingDraftId !== null) void composerDrafts.flush(scope, editingDraftId);
  }

  /** Leaves the current draft and starts a blank editor. */
  function startNewDraft(): void {
    composerDrafts.clearActive(scope);
    editingDraftId = null;
    loadedRevision = 0;
    text = "";
    composer.clear(false);
  }

  onMount(() => {
    return onDocumentHidden(flushDraft);
  });

  onDestroy(flushDraft);

  async function retrySave(): Promise<void> {
    if (editingDraftId !== null) await composerDrafts.retry(scope, editingDraftId);
  }

  async function toggleAutoApprove() {
    const policy = autoApprove ? "ask" : "auto_allow_all";
    optimisticPolicy = { base: permissionPolicy, value: policy === "auto_allow_all" };
    const result = await sync.controlSession(sessionId, {
      action: "set_permission_policy",
      policy,
    });
    if (!result.success) {
      optimisticPolicy = null;
      if (result.error) problems.reportInfo("permission policy", result.error);
      return;
    }
    toast.info(autoApprove ? m.chat_auto_approve_enabled() : m.chat_auto_approve_disabled());
  }

  const isRunning = $derived(
    status === "running" || status === "waiting_permission" || status === "waiting_input",
  );
  const isStopped = $derived(status === "stopped" || status === "error");

  /**
   * With an empty prompt the send button cannot send anything, so while the
   * session is stopped it becomes the explicit Resume action instead. Typing
   * switches it back to Send (and sending resumes the session anyway).
   */
  const showResumeAction = $derived(isStopped && text.trim() === "" && attachments.length === 0);

  // Close the resume suggestion once the session becomes active. This clears a
  // transient send failure; a derived value would show it again the next time
  // the session stops without failing.
  $effect(() => {
    if (
      status === "idle" ||
      status === "running" ||
      status === "waiting_permission" ||
      status === "waiting_input"
    ) {
      resumeRequired = false;
    }
  });

  const nodeAvail = $derived(getNodeAvailability(node, sync.wsConnected, sync.wsReconnecting));

  /** Agent config options (model / thought level / agent-specific), newest first. */
  const configOptions = $derived(orderedConfigOptions(capabilities?.configOptions ?? []));

  const slashQuery = $derived(
    text.startsWith("/") && !text.includes(" ") ? text.slice(1).toLowerCase() : null,
  );

  const commandMatches = $derived(
    capabilities && slashQuery !== null
      ? capabilities.availableCommands
          .filter((command) => command.name.toLowerCase().startsWith(slashQuery))
          .slice(0, 8)
      : [],
  );

  /** Whether context compaction (`/compact`) is supported (detected via the synthetic entry). */
  const canCompact = $derived(
    capabilities?.availableCommands.some((command) => command.name === "compact") ?? false,
  );

  /** Keep the overflow menu visible only when it has at least one item. */
  const hasMoreActions = $derived(node !== null || (canCompact && !isStopped));

  function applyCommand(name: string) {
    setText(`/${name} `);
  }

  const placeholderText = $derived.by(() => {
    const isEnter = prefs.sendShortcut === "enter";
    if (isStopped) {
      return isEnter ? m.chat_placeholder_stopped_enter() : m.chat_placeholder_stopped();
    }
    if (isRunning) {
      return isEnter ? m.chat_placeholder_running_enter() : m.chat_placeholder_running();
    }
    return isEnter ? m.chat_placeholder_idle_enter() : m.chat_placeholder_idle();
  });

  async function send() {
    const value = text.trim();
    if ((value === "" && attachments.length === 0) || sending) return;
    // Capture before the request: the draft may be created by this send's text.
    const draftId = editingDraftId ?? composerDrafts.activeDraft(scope)?.draft_id ?? null;
    sending = true;
    try {
      const result = await sync.sendPrompt(sessionId, {
        text: value,
        attachments: [...attachments],
      });
      if (!result.success) {
        if (result.error?.code === "RESUME_REQUIRED") {
          // Automatic resume (native restore) is unsupported for stopped
          // sessions. Keep the input and suggest resuming via history replay.
          resumeRequired = true;
        } else if (result.error) {
          problems.reportInfo("send prompt", result.error);
        } else {
          problems.warn("send prompt", m.chat_send_failed());
        }
        return;
      }
      text = "";
      // The draft is consumed below, so there is nothing to mirror.
      composer.clear(false);
      // A first draft may have finished saving while the prompt was in flight.
      const sentDraft = draftId ?? composerDrafts.activeDraft(scope)?.draft_id ?? null;
      if (sentDraft !== null) {
        void composerDrafts.consume(scope, sentDraft, sync.connection.client);
      }
      // Abandon a first draft that is still being created.
      composerDrafts.cancelPending(scope);
      resumeRequired = false;
    } catch (error) {
      // Keep the composer text so the user can retry without retyping.
      problems.report("send prompt", error);
    } finally {
      sending = false;
    }
  }

  function onKeydown(event: KeyboardEvent) {
    if (shouldSubmitOnEnter(event, prefs.sendShortcut)) {
      event.preventDefault();
      void send();
    }
  }

  async function runControl(action: SessionControlAction) {
    if (controlBusy) return;
    controlBusy = true;
    try {
      const result = await sync.controlSession(sessionId, action);
      if (!result.success) {
        if (result.error) {
          problems.reportInfo("session control", result.error);
        } else {
          problems.warn("session control", m.chat_control_failed());
        }
      } else if (action.action === "cancel") {
        toast.info(m.chat_cancel_requested());
      } else if (action.action === "set_config" && projectId !== "" && agentId !== "") {
        saveSessionConfigOption(projectId, agentId, action.key, action.value);
      }
    } catch (error) {
      problems.report("session control", error);
    } finally {
      controlBusy = false;
    }
  }

  async function requestCompact() {
    if (sending || controlBusy) return;
    try {
      const result = await sync.sendPrompt(sessionId, {
        text: "/compact",
        attachments: [],
      });
      if (!result.success) {
        if (result.error) {
          problems.reportInfo("compact context", result.error);
        } else {
          problems.warn("compact context", m.chat_compact_failed());
        }
      } else {
        toast.info(m.chat_compact_sent());
      }
    } catch (error) {
      problems.report("compact context", error);
    }
  }

  /** Resume a stopped session (including the history replay fallback). */
  async function resumeSession(): Promise<boolean> {
    if (sending || resuming) return false;
    resuming = true;
    try {
      const result = await sync.resumeSession(sessionId);
      if (result.context_restored) {
        toast.success(m.chat_session_resumed_context());
      } else {
        toast.success(m.chat_session_resumed_replay());
      }
      return true;
    } catch (error) {
      problems.report("resume session", error);
      return false;
    } finally {
      resuming = false;
    }
  }

  /** Resume a stopped session without native restore via history replay, then send the input. */
  async function resumeAndSend() {
    if (sending || (text.trim() === "" && attachments.length === 0)) return;
    if (!(await resumeSession())) return;
    resumeRequired = false;
    await send();
  }
</script>

<ComposerCard>
  {#snippet above()}
    <div class="flex flex-col gap-2 px-1">
      {#if node && !nodeAvail.isAvailable}
        <div
          class="border-danger/25 bg-danger-soft/50 text-danger flex items-center gap-2 rounded-md border px-3 py-1.5 text-[13px]"
        >
          <AlertTriangleIcon class="size-3.5 shrink-0" />
          <span>
            {m.chat_node_unavailable({ name: node.name, status: nodeAvail.statusText })}
          </span>
        </div>
      {/if}

      {#if resumeRequired}
        <div
          class="border-warn/25 bg-warn-soft/40 text-warn flex flex-wrap items-center gap-2 rounded-md border px-3 py-1.5 text-[13px]"
        >
          <AlertTriangleIcon class="size-3.5 shrink-0" />
          <span>
            {m.chat_resume_required_notice()}
          </span>
          <Button
            variant="outline"
            size="sm"
            class="ml-auto h-6 text-[11px]"
            disabled={sending || resuming}
            onclick={resumeAndSend}
          >
            {#if resuming}
              <LoaderCircleIcon class="size-3.5 animate-spin" />
            {/if}
            {resuming ? m.chat_resuming() : m.chat_resume_and_send()}
          </Button>
        </div>
      {/if}

      {#if commandMatches.length > 0}
        <div class="flex flex-wrap gap-1">
          {#each commandMatches as command (command.name)}
            <button
              type="button"
              class="bg-chip hover:bg-chip-hover border-border flex items-center gap-1 rounded-md border px-2 py-1 text-[13px]"
              onclick={() => applyCommand(command.name)}
            >
              <SlashIcon class="size-3" />
              <span class="font-mono">{command.name}</span>
              <span class="text-muted-foreground">{command.description}</span>
            </button>
          {/each}
        </div>
      {/if}

      <ComposerAttachments {attachments} onremove={(index) => composer.remove(index)} />
    </div>
  {/snippet}

  {#snippet selectors()}
    {#if capabilities && capabilities.availableModes.length > 0}
      <ModePicker
        modes={capabilities.availableModes}
        value={capabilities.currentMode}
        class="shrink-0"
        onchange={(modeId) => {
          if (modeId !== null) void runControl({ action: "set_mode", mode_id: modeId });
        }}
      />
    {/if}

    {#each configOptions as option (option.key)}
      <ConfigOptionPicker
        {option}
        class="shrink-0"
        favoriteScope={agentId}
        onchange={(value) =>
          void runControl({
            action: "set_config",
            key: option.key,
            value,
          })}
      />
    {/each}
  {/snippet}

  {#snippet actions()}
    <ComposerAttachImageButton
      label={m.chat_attach_image()}
      onfiles={(files) => void composer.addImageFiles(files)}
    />
    <ComposerDraftPicker {scope} onnew={startNewDraft} />
    {#if saveStatus === "pending" || saveStatus === "saving"}
      <span class="text-muted-foreground shrink-0 text-[11px]">{m.drafts_saving()}</span>
    {:else if saveStatus === "error"}
      <button
        type="button"
        class="text-danger shrink-0 text-[11px] underline-offset-2 hover:underline"
        title={m.drafts_retry()}
        onclick={() => void retrySave()}
      >
        {m.drafts_save_failed()}
      </button>
    {/if}
    {#if !sync.wsConnected}
      <span class="text-danger text-[11px]">
        {sync.wsReconnecting ? m.chat_reconnecting() : m.chat_connection_lost()}
      </span>
    {/if}
    <Button
      variant="outline"
      size="sm"
      class={`h-7 rounded-full px-2 text-xs gap-1 ${
        autoApprove ? "border-signal/40 bg-signal-soft text-signal hover:bg-signal-soft" : ""
      }`}
      disabled={controlBusy || sending}
      title={m.chat_auto_approve_title()}
      aria-label={m.chat_auto_approve_title()}
      onclick={() => void toggleAutoApprove()}
    >
      <ShieldCheckIcon class="size-3.5" />
      <span class="hidden sm:inline">{m.chat_auto_approve()}</span>
    </Button>
    {#if hasMoreActions}
      <DropdownMenu.Root>
        <DropdownMenu.Trigger
          class="text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:ring-ring/40 inline-flex size-7 shrink-0 items-center justify-center rounded-full outline-none motion-press focus-visible:ring-2"
          title={m.composer_more_options()}
          aria-label={m.composer_more_options()}
        >
          <MoreHorizontalIcon class="size-4" />
        </DropdownMenu.Trigger>
        <DropdownMenu.Content align="end" class="w-52">
          {#if node}
            <DropdownMenu.Item onSelect={() => (fileBrowserOpen = true)}>
              <FileIcon />
              {m.chat_attach_file()}
            </DropdownMenu.Item>
          {/if}
          {#if canCompact && !isStopped}
            <DropdownMenu.Item
              disabled={controlBusy || sending}
              title={m.chat_compact_title()}
              onSelect={() => void requestCompact()}
            >
              <Minimize2Icon />
              {m.chat_compact()}
            </DropdownMenu.Item>
          {/if}
        </DropdownMenu.Content>
      </DropdownMenu.Root>
    {/if}
    {#if isRunning}
      <Button
        variant="destructive"
        size="icon-sm"
        class="rounded-full"
        disabled={controlBusy}
        title={m.chat_stop_title()}
        aria-label={controlBusy ? m.chat_stopping() : m.chat_stop()}
        onclick={() => void runControl({ action: "cancel" })}
      >
        {#if controlBusy}
          <LoaderCircleIcon class="size-4 animate-spin" />
        {:else}
          <BanIcon class="size-4" />
        {/if}
      </Button>
    {/if}
    {#if showResumeAction}
      <Button
        variant="outline"
        size="icon-sm"
        class="rounded-full border-signal/40 bg-signal-soft text-signal hover:border-signal/60 hover:bg-signal-soft hover:text-signal"
        disabled={sending || resuming}
        title={m.chat_resume_title()}
        aria-label={resuming ? m.chat_resuming() : m.chat_resume()}
        onclick={() => void resumeSession()}
      >
        {#if resuming}
          <LoaderCircleIcon class="size-4 animate-spin" />
        {:else}
          <RotateCcwIcon class="size-4" />
        {/if}
      </Button>
    {:else}
      <ComposerSendButton
        busy={sending}
        disabled={sending || (text.trim() === "" && attachments.length === 0)}
        title={sending ? m.chat_sending() : isRunning ? m.chat_queue() : m.chat_send()}
        onclick={() => void send()}
      />
    {/if}
  {/snippet}

  <ComposerTextarea
    bind:value={text}
    onvaluechange={(value) => composerDrafts.setText(scope, editingDraftId, value)}
    onkeydown={onKeydown}
    onpaste={composer.onPaste}
    ondrop={composer.onDrop}
    rows={1}
    minHeight={38}
    maxHeight={160}
    placeholder={placeholderText}
    ariaLabel={m.chat_input_label()}
    disabled={sending}
  />
</ComposerCard>

<FolderBrowserDialog
  bind:open={fileBrowserOpen}
  nodeId={node?.node_id ?? ""}
  files={true}
  title={m.chat_attach_file()}
  onSelect={composer.addLocalFile}
/>
