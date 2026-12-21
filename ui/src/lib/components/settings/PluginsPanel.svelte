<script lang="ts">
  import { errorMessage } from "#lib/api/error-messages.ts";
  import * as AlertDialog from "#lib/components/ui/alert-dialog/index.ts";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { Card } from "#lib/components/ui/card/index.ts";
  import { Input } from "#lib/components/ui/input/index.ts";
  import { Label } from "#lib/components/ui/label/index.ts";
  import type { PluginInspectResponse, PluginSummary } from "#lib/generated/bindings.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { pluginStore } from "#lib/plugins/store.svelte.ts";
  import { connection } from "#lib/stores/app.svelte.ts";
  import PuzzleIcon from "@lucide/svelte/icons/puzzle";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import Trash2Icon from "@lucide/svelte/icons/trash-2";
  import { toast } from "svelte-sonner";

  let installPath = $state("");
  let inspecting = $state(false);
  let installing = $state(false);
  let preview = $state<PluginInspectResponse | null>(null);
  let selectedPermissions = $state<string[]>([]);
  let busyPluginId = $state<string | null>(null);
  let deleteTarget = $state<PluginSummary | null>(null);
  let deleteBusy = $state(false);

  $effect(() => {
    if (!pluginStore.loaded && !pluginStore.loading) {
      void pluginStore.load();
    }
  });

  function permissionLabel(permission: string): string {
    switch (permission) {
      case "ui.panel":
        return m.plugin_permission_ui_panel();
      case "ui.chat_block":
        return m.plugin_permission_ui_chat_block();
      case "sessions.read":
        return m.plugin_permission_sessions_read();
      case "composer.queue":
        return m.plugin_permission_composer_queue();
      case "storage":
        return m.plugin_permission_storage();
      case "background":
        return m.plugin_permission_background();
      case "events.subscribe":
        return m.plugin_permission_events_subscribe();
      case "hooks.prompt.before_send":
        return m.plugin_permission_hooks_prompt_before_send();
      default:
        return permission;
    }
  }

  function permissionDescription(permission: string): string {
    switch (permission) {
      case "ui.panel":
        return m.plugin_permission_ui_panel_desc();
      case "ui.chat_block":
        return m.plugin_permission_ui_chat_block_desc();
      case "sessions.read":
        return m.plugin_permission_sessions_read_desc();
      case "composer.queue":
        return m.plugin_permission_composer_queue_desc();
      case "storage":
        return m.plugin_permission_storage_desc();
      case "background":
        return m.plugin_permission_background_desc();
      case "events.subscribe":
        return m.plugin_permission_events_subscribe_desc();
      case "hooks.prompt.before_send":
        return m.plugin_permission_hooks_prompt_before_send_desc();
      default:
        return m.plugin_permission_unknown_desc();
    }
  }

  function resetPreview(): void {
    preview = null;
    selectedPermissions = [];
  }

  function toggleSelected(permission: string, checked: boolean): void {
    selectedPermissions = checked
      ? [...selectedPermissions, permission]
      : selectedPermissions.filter((entry) => entry !== permission);
  }

  async function inspect(): Promise<void> {
    const path = installPath.trim();
    if (path === "" || inspecting) return;
    inspecting = true;
    try {
      const inspected = await connection.client.inspectPlugin(path);
      preview = inspected;
      selectedPermissions = [...inspected.requested_permissions];
    } catch (cause) {
      preview = null;
      selectedPermissions = [];
      toast.error(errorMessage(cause));
    } finally {
      inspecting = false;
    }
  }

  async function install(): Promise<void> {
    if (preview === null || installing) return;
    installing = true;
    try {
      await pluginStore.install({
        path: installPath.trim(),
        granted_permissions: selectedPermissions,
      });
      toast.success(m.plugins_installed({ name: preview.manifest.name }));
      installPath = "";
      resetPreview();
    } catch (cause) {
      toast.error(errorMessage(cause));
    } finally {
      installing = false;
    }
  }

  async function toggleEnabled(plugin: PluginSummary): Promise<void> {
    const pluginId = plugin.manifest.id;
    if (busyPluginId !== null) return;
    busyPluginId = pluginId;
    try {
      await pluginStore.update(pluginId, {
        enabled: !plugin.enabled,
        granted_permissions: null,
      });
    } catch (cause) {
      toast.error(errorMessage(cause));
    } finally {
      busyPluginId = null;
    }
  }

  async function togglePermission(
    plugin: PluginSummary,
    permission: string,
    checked: boolean,
  ): Promise<void> {
    const pluginId = plugin.manifest.id;
    if (busyPluginId !== null) return;
    busyPluginId = pluginId;
    const next = checked
      ? [...plugin.granted_permissions, permission]
      : plugin.granted_permissions.filter((entry) => entry !== permission);
    try {
      await pluginStore.update(pluginId, { enabled: null, granted_permissions: next });
    } catch (cause) {
      toast.error(errorMessage(cause));
    } finally {
      busyPluginId = null;
    }
  }

  async function confirmDelete(): Promise<void> {
    const target = deleteTarget;
    if (target === null || deleteBusy) return;
    deleteBusy = true;
    try {
      await pluginStore.remove(target.manifest.id);
      toast.success(m.plugins_removed({ name: target.manifest.name }));
      deleteTarget = null;
    } catch (cause) {
      toast.error(errorMessage(cause));
    } finally {
      deleteBusy = false;
    }
  }
</script>

<div class="flex flex-col gap-4">
  <Card class="gap-3 p-4">
    <div class="flex items-start gap-2">
      <PuzzleIcon class="text-muted-foreground mt-0.5 size-4" />
      <div class="flex flex-1 flex-col gap-1">
        <h2 class="font-medium">{m.plugins_title()}</h2>
        <p class="text-muted-foreground text-[13px]">{m.plugins_description()}</p>
      </div>
      <Button
        variant="outline"
        size="sm"
        disabled={pluginStore.loading}
        onclick={() => void pluginStore.load(true)}
      >
        <RefreshCwIcon class={pluginStore.loading ? "animate-spin" : undefined} />
        {m.common_refresh()}
      </Button>
    </div>

    {#if pluginStore.error !== null}
      <p class="text-destructive text-[13px]">{pluginStore.error}</p>
    {/if}

    {#if pluginStore.plugins.length === 0}
      <p class="text-muted-foreground text-[13px]">
        {pluginStore.loading ? m.common_loading() : m.plugins_empty()}
      </p>
    {:else}
      <ul class="flex list-none flex-col gap-3 p-0">
        {#each pluginStore.plugins as plugin (plugin.manifest.id)}
          {@const requested = plugin.requested_permissions ?? []}
          {@const busy = busyPluginId === plugin.manifest.id}
          <li>
            <Card class="gap-3 p-3">
              <div class="flex flex-wrap items-start gap-2">
                <div class="flex min-w-0 flex-1 flex-col gap-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="text-[13px] font-semibold">{plugin.manifest.name}</span>
                    <span class="text-muted-foreground font-mono text-[11px]">
                      {plugin.manifest.id} v{plugin.manifest.version}
                    </span>
                    <Badge variant={plugin.enabled ? "secondary" : "outline"}>
                      {plugin.enabled ? m.plugins_enabled() : m.plugins_disabled()}
                    </Badge>
                  </div>
                  {#if (plugin.manifest.description ?? "") !== ""}
                    <p class="text-muted-foreground text-[12px]">{plugin.manifest.description}</p>
                  {/if}
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if plugin.enabled && plugin.manifest.ui && plugin.granted_permissions.includes("ui.panel")}
                    <Button
                      href={`/plugins/${encodeURIComponent(plugin.manifest.id)}`}
                      variant="outline"
                      size="sm"
                    >
                      {m.plugins_open()}
                    </Button>
                  {/if}
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={busy}
                    onclick={() => void toggleEnabled(plugin)}
                  >
                    {plugin.enabled ? m.plugins_disable() : m.plugins_enable()}
                  </Button>
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={busy}
                    onclick={() => (deleteTarget = plugin)}
                  >
                    <Trash2Icon />
                    {m.common_delete()}
                  </Button>
                </div>
              </div>
              {#if requested.length > 0}
                <div class="flex flex-col gap-1.5">
                  <span class="text-muted-foreground text-[11px] font-semibold uppercase">
                    {m.plugins_permissions_title()}
                  </span>
                  <ul class="flex list-none flex-wrap gap-x-4 gap-y-1 p-0">
                    {#each requested as permission (permission)}
                      <li>
                        <label class="flex cursor-pointer items-center gap-2 text-[13px]">
                          <input
                            type="checkbox"
                            class="size-3.5"
                            checked={plugin.granted_permissions.includes(permission)}
                            disabled={busy}
                            onchange={(event) =>
                              void togglePermission(
                                plugin,
                                permission,
                                event.currentTarget.checked,
                              )}
                          />
                          <span>{permissionLabel(permission)}</span>
                        </label>
                      </li>
                    {/each}
                  </ul>
                </div>
              {/if}
            </Card>
          </li>
        {/each}
      </ul>
    {/if}
  </Card>

  <Card class="gap-3 p-4">
    <div class="flex flex-col gap-1">
      <h2 class="font-medium">{m.plugins_install_title()}</h2>
      <p class="text-muted-foreground text-[13px]">{m.plugins_install_description()}</p>
    </div>
    <div class="flex flex-col gap-1.5">
      <Label for="plugin-install-path">{m.plugins_install_path()}</Label>
      <div class="flex flex-wrap gap-1.5">
        <Input
          id="plugin-install-path"
          class="min-w-0 flex-1 font-mono text-[12px]"
          bind:value={installPath}
          oninput={resetPreview}
          placeholder={m.plugins_install_path_placeholder()}
        />
        <Button
          variant="outline"
          disabled={inspecting || installPath.trim() === ""}
          onclick={() => void inspect()}
        >
          {inspecting ? m.plugins_inspecting() : m.plugins_inspect()}
        </Button>
      </div>
    </div>

    {#if preview !== null}
      {@const inspectedManifest = preview.manifest}
      {@const requested = preview.requested_permissions ?? []}
      {@const ui = inspectedManifest.ui ?? null}
      {@const worker = inspectedManifest.worker ?? null}
      <div class="border-border flex flex-col gap-2 rounded-md border p-3">
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-[13px] font-semibold">{inspectedManifest.name}</span>
          <span class="text-muted-foreground font-mono text-[11px]">
            {inspectedManifest.id} v{inspectedManifest.version}
          </span>
        </div>
        {#if (inspectedManifest.description ?? "") !== ""}
          <p class="text-muted-foreground text-[12px]">{inspectedManifest.description}</p>
        {/if}
        {#if ui}
          <p class="text-muted-foreground font-mono text-[11px]">
            {m.plugins_ui_summary({ entry: ui.entry ?? "index.html" })}
          </p>
          {#if (ui.chat_blocks ?? []).length > 0}
            <p class="text-muted-foreground font-mono text-[11px]">
              {m.plugins_chat_blocks_summary({
                languages: (ui.chat_blocks ?? []).map((block) => block.language).join(", "),
              })}
            </p>
          {/if}
        {/if}
        {#if worker}
          <p class="text-muted-foreground font-mono text-[11px]">
            {m.plugins_runtime_summary({
              kind: worker.runtime,
              entry: worker.entry,
            })}
          </p>
          {#if (worker.events ?? []).length > 0}
            <p class="text-muted-foreground font-mono text-[11px]">
              {m.plugins_events_summary({ events: (worker.events ?? []).join(", ") })}
            </p>
          {/if}
          {#if (worker.hooks ?? []).length > 0}
            <p class="text-muted-foreground font-mono text-[11px]">
              {m.plugins_hooks_summary({ hooks: (worker.hooks ?? []).join(", ") })}
            </p>
          {/if}
        {/if}
        <div class="flex flex-col gap-1.5">
          <span class="text-muted-foreground text-[11px] font-semibold uppercase">
            {m.plugins_permissions_requested()}
          </span>
          {#if requested.length === 0}
            <p class="text-muted-foreground text-[12px]">{m.plugins_permissions_none()}</p>
          {:else}
            <ul class="flex list-none flex-col gap-1.5 p-0">
              {#each requested as permission (permission)}
                <li>
                  <label class="flex cursor-pointer items-start gap-2 text-[13px]">
                    <input
                      type="checkbox"
                      class="mt-0.5 size-3.5"
                      checked={selectedPermissions.includes(permission)}
                      onchange={(event) => toggleSelected(permission, event.currentTarget.checked)}
                    />
                    <span class="flex flex-col gap-0.5">
                      <span>{permissionLabel(permission)}</span>
                      <span class="text-muted-foreground text-[11px]">
                        {permissionDescription(permission)}
                      </span>
                    </span>
                  </label>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <Button disabled={installing} onclick={() => void install()}>
            {installing ? m.plugins_installing() : m.plugins_install()}
          </Button>
          <Button variant="outline" disabled={installing} onclick={resetPreview}>
            {m.common_cancel()}
          </Button>
        </div>
        <p class="text-muted-foreground text-[11px]">{m.plugins_install_copies_hint()}</p>
      </div>
    {/if}
  </Card>
</div>

<AlertDialog.Root
  open={deleteTarget !== null}
  onOpenChange={(open) => {
    if (!open && !deleteBusy) deleteTarget = null;
  }}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{m.plugins_remove_title()}</AlertDialog.Title>
      <AlertDialog.Description class="text-sm">
        {m.plugins_remove_description({ name: deleteTarget?.manifest.name ?? "" })}
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={deleteBusy}>{m.common_cancel()}</AlertDialog.Cancel>
      <AlertDialog.Action disabled={deleteBusy} onclick={() => void confirmDelete()}>
        {deleteBusy ? m.plugins_removing() : m.common_delete()}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
