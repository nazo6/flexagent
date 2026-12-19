<script lang="ts">
  import { untrack } from "svelte";
  import { errorMessage } from "#lib/api/error-messages.ts";
  import { copyText } from "#lib/clipboard.ts";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import { Card } from "#lib/components/ui/card/index.ts";
  import { Input } from "#lib/components/ui/input/index.ts";
  import { Label } from "#lib/components/ui/label/index.ts";
  import type {
    NodeSettingsSnapshot,
    SecretSummary,
    HubSettingsSnapshot,
  } from "#lib/generated/bindings.ts";
  import { LatestRequest } from "#lib/latest-request.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { toast } from "svelte-sonner";

  type Section = "bootstrap" | "machine" | "hub";

  let { section, nodeId = "" }: { section: Section; nodeId?: string } = $props();

  let nodeSnapshot = $state<NodeSettingsSnapshot | null>(null);
  let hubSnapshot = $state<HubSettingsSnapshot | null>(null);
  let secrets = $state<SecretSummary[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);
  /** Section and target whose snapshots are currently loaded (null = none). */
  let loadedKey = $state<string | null>(null);

  // Node settings form
  let nodeForm = $state({
    name: "",
    project_scan_dirs: "",
    terminal_idle_timeout_secs: "",
    terminal_scrollback_bytes: "",
    revision: 0,
  });

  // Hub settings form
  let hubForm = $state({ vapid_subject: "", revision: 0 });

  // Secret form
  let secretForm = $state({
    key: "",
    description: "",
    value: "",
  });

  const targetNode = $derived(nodeId);
  const showSecrets = $derived(section === "machine" || section === "hub");
  const currentLoadKey = $derived(`${section}:${targetNode}`);
  const isLoaded = $derived(loadedKey === currentLoadKey);
  const loadRequests = new LatestRequest();

  $effect(() => {
    const currentSection = section;
    const node = targetNode;
    void currentSection;
    void node;
    untrack(() => void load(currentSection, node));
    return () => loadRequests.cancel();
  });

  async function load(currentSection: Section = section, node: string = targetNode): Promise<void> {
    const key = `${currentSection}:${node}`;
    const token = loadRequests.begin();
    if (loadedKey !== key) {
      // Never keep a previous section / node's snapshot around: a failed load
      // must not let Save or Delete act on stale values.
      nodeSnapshot = null;
      hubSnapshot = null;
      secrets = [];
      loadedKey = null;
    }
    loading = true;
    error = null;
    try {
      if (currentSection === "bootstrap" || currentSection === "machine") {
        const snapshot = node !== "" ? await sync.connection.client.nodeSettings(node) : null;
        if (!token.isCurrent()) return;
        nodeSnapshot = snapshot;
        syncNodeForm();
      }
      if (
        currentSection === "bootstrap" ||
        currentSection === "machine" ||
        currentSection === "hub"
      ) {
        const snapshot = await sync.connection.client.hubSettings();
        if (!token.isCurrent()) return;
        hubSnapshot = snapshot;
        syncHubForm();
      }
      if (currentSection === "machine") {
        const response =
          node !== "" ? await sync.connection.client.nodeSecrets(node) : { secrets: [] };
        if (!token.isCurrent()) return;
        secrets = response.secrets;
      } else if (currentSection === "hub") {
        const response = await sync.connection.client.hubSecrets();
        if (!token.isCurrent()) return;
        secrets = response.secrets;
      }
      if (!token.isCurrent()) return;
      loadedKey = key;
    } catch (cause) {
      if (!token.isCurrent()) return;
      error = errorMessage(cause);
    } finally {
      if (token.isCurrent()) loading = false;
    }
  }

  function syncNodeForm(): void {
    if (!nodeSnapshot) return;
    nodeForm = {
      name: nodeSnapshot.node.name,
      project_scan_dirs: nodeSnapshot.node.project_scan_dirs.join("\n"),
      terminal_idle_timeout_secs:
        nodeSnapshot.node.terminal_idle_timeout_secs != null
          ? String(nodeSnapshot.node.terminal_idle_timeout_secs)
          : "",
      terminal_scrollback_bytes:
        nodeSnapshot.node.terminal_scrollback_bytes != null
          ? String(nodeSnapshot.node.terminal_scrollback_bytes)
          : "",
      revision: nodeSnapshot.node.revision,
    };
  }

  function syncHubForm(): void {
    if (!hubSnapshot) return;
    hubForm = {
      vapid_subject: hubSnapshot.hub.vapid_subject ?? "",
      revision: hubSnapshot.hub.revision,
    };
  }

  async function saveNode(): Promise<void> {
    if (targetNode === "" || !isLoaded || nodeSnapshot === null) {
      toast.error(m.settings_node_not_loaded());
      return;
    }
    const node = targetNode;
    const key = currentLoadKey;
    const parseOptional = (raw: string): number | null => {
      const trimmed = raw.trim();
      if (trimmed === "") return null;
      const value = Number(trimmed);
      return Number.isSafeInteger(value) && value > 0 ? value : null;
    };
    const request = {
      name: nodeForm.name.trim(),
      project_scan_dirs: nodeForm.project_scan_dirs
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line !== ""),
      terminal_idle_timeout_secs: parseOptional(nodeForm.terminal_idle_timeout_secs),
      terminal_scrollback_bytes: parseOptional(nodeForm.terminal_scrollback_bytes),
      expected_revision: nodeForm.revision,
    };
    try {
      const updated = await sync.connection.client.updateNodeSettings(node, request);
      if (targetNode !== node || currentLoadKey !== key) return;
      nodeSnapshot = updated;
      syncNodeForm();
      toast.success(m.settings_catalog_node_saved());
    } catch (cause) {
      toast.error(errorMessage(cause));
    }
  }

  async function saveHub(): Promise<void> {
    if (hubSnapshot === null || !isLoaded) {
      toast.error(m.settings_hub_not_loaded());
      return;
    }
    const key = currentLoadKey;
    try {
      const updated = await sync.connection.client.updateHubSettings({
        vapid_subject: hubForm.vapid_subject.trim() === "" ? null : hubForm.vapid_subject.trim(),
        expected_revision: hubForm.revision,
      });
      if (currentLoadKey !== key) return;
      hubSnapshot = updated;
      syncHubForm();
      toast.success(m.settings_catalog_hub_saved());
    } catch (cause) {
      toast.error(errorMessage(cause));
    }
  }

  async function saveSecret(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const key = secretForm.key.trim();
    if (secretForm.value === "" || key === "") return;
    if (!isLoaded) {
      toast.error(m.settings_node_not_loaded());
      return;
    }
    const currentSection = section;
    const node = targetNode;
    const loadKey = currentLoadKey;
    try {
      const request = {
        description: secretForm.description.trim() === "" ? null : secretForm.description.trim(),
        value: secretForm.value,
      };
      if (currentSection !== "hub" && node === "") {
        throw new Error(m.settings_node_not_loaded());
      }
      const response =
        currentSection === "hub"
          ? await sync.connection.client.upsertHubSecret(key, request)
          : await sync.connection.client.upsertNodeSecret(node, key, request);
      if (currentLoadKey !== loadKey) return;
      secrets = response.secrets;
      secretForm = { key: "", description: "", value: "" };
      toast.success(m.settings_catalog_secret_saved());
    } catch (cause) {
      toast.error(errorMessage(cause));
    }
  }

  async function deleteSecret(secret: SecretSummary): Promise<void> {
    if (!isLoaded) {
      toast.error(m.settings_node_not_loaded());
      return;
    }
    if (!window.confirm(m.settings_catalog_secret_delete_confirm({ id: secret.id }))) return;
    const currentSection = section;
    const node = targetNode;
    const loadKey = currentLoadKey;
    try {
      if (currentSection !== "hub" && node === "") {
        throw new Error(m.settings_node_not_loaded());
      }
      const response =
        currentSection === "hub"
          ? await sync.connection.client.deleteHubSecret(secret.id)
          : await sync.connection.client.deleteNodeSecret(node, secret.id);
      if (currentLoadKey !== loadKey) return;
      secrets = response.secrets;
      toast.success(m.settings_catalog_secret_deleted({ id: secret.id }));
    } catch (cause) {
      toast.error(errorMessage(cause));
    }
  }

  async function copySecretId(id: string): Promise<void> {
    try {
      await copyText(id);
      toast.success(m.settings_copied({ name: id }));
    } catch {
      toast.error(m.settings_copy_failed());
    }
  }

  function sourceBadge(source: string): string {
    return source.replaceAll("_", " ");
  }

  type Row = { label: string; value: string; source: string; detail?: string | null };

  // Bootstrap values describe a process: the hub's own when no node target is set,
  // otherwise the selected node's.
  const bootstrapRows = $derived<Row[]>(
    section === "bootstrap"
      ? targetNode === ""
        ? hubSnapshot
          ? [
              {
                label: m.settings_catalog_data_directory(),
                value: hubSnapshot.bootstrap.data_dir.value,
                source: hubSnapshot.bootstrap.data_dir.source,
              },
              {
                label: m.settings_catalog_listen_address(),
                value: hubSnapshot.bootstrap.listen_addr.value,
                source: hubSnapshot.bootstrap.listen_addr.source,
              },
              {
                label: m.settings_catalog_allowed_hosts(),
                value: hubSnapshot.bootstrap.allowed_hosts.value.join(", ") || "-",
                source: hubSnapshot.bootstrap.allowed_hosts.source,
              },
              {
                label: m.settings_catalog_allowed_origins(),
                value: hubSnapshot.bootstrap.allowed_origins.value.join(", ") || "-",
                source: hubSnapshot.bootstrap.allowed_origins.source,
              },
              {
                label: m.settings_catalog_log_level(),
                value: hubSnapshot.bootstrap.log_level.value,
                source: hubSnapshot.bootstrap.log_level.source,
              },
              {
                label: m.settings_catalog_log_file(),
                value: hubSnapshot.bootstrap.log_file.value ?? "-",
                source: hubSnapshot.bootstrap.log_file.source,
              },
              {
                label: m.settings_catalog_log_format(),
                value: hubSnapshot.bootstrap.log_format.value,
                source: hubSnapshot.bootstrap.log_format.source,
              },
              {
                label: m.settings_catalog_no_color(),
                value: String(hubSnapshot.bootstrap.log_no_color.value),
                source: hubSnapshot.bootstrap.log_no_color.source,
              },
            ]
          : []
        : nodeSnapshot
          ? [
              {
                label: m.settings_catalog_data_directory(),
                value: nodeSnapshot.bootstrap.data_dir.value,
                source: nodeSnapshot.bootstrap.data_dir.source,
              },
              {
                label: m.settings_node_id(),
                value: nodeSnapshot.bootstrap.node_id.value,
                source: nodeSnapshot.bootstrap.node_id.source,
              },
              {
                label: m.settings_catalog_listen_address(),
                value: nodeSnapshot.bootstrap.listen_addr.value,
                source: nodeSnapshot.bootstrap.listen_addr.source,
              },
              {
                label: m.settings_catalog_log_level(),
                value: nodeSnapshot.bootstrap.log_level.value,
                source: nodeSnapshot.bootstrap.log_level.source,
              },
              {
                label: m.settings_catalog_log_file(),
                value: nodeSnapshot.bootstrap.log_file.value ?? "-",
                source: nodeSnapshot.bootstrap.log_file.source,
              },
              {
                label: m.settings_catalog_log_format(),
                value: nodeSnapshot.bootstrap.log_format.value,
                source: nodeSnapshot.bootstrap.log_format.source,
              },
              {
                label: m.settings_catalog_no_color(),
                value: String(nodeSnapshot.bootstrap.log_no_color.value),
                source: nodeSnapshot.bootstrap.log_no_color.source,
              },
            ]
          : []
      : [],
  );

  const filteredBootstrap = $derived(bootstrapRows);

  /** Data directory shown by the bootstrap tab (hub or target node). */
  const dataDir = $derived(
    targetNode === ""
      ? (hubSnapshot?.bootstrap.data_dir.value ?? "")
      : (nodeSnapshot?.bootstrap.data_dir.value ?? ""),
  );

  /** Files and directories in the role data directory, with what each one is for. */
  const dataFiles = $derived<{ name: string; use: string }[]>(
    targetNode === ""
      ? [
          { name: "auth_token", use: m.settings_catalog_data_file_hub_auth_token() },
          { name: "hub.db", use: m.settings_catalog_data_file_hub_db() },
          { name: "vapid.json", use: m.settings_catalog_data_file_vapid_json() },
          { name: "secrets/", use: m.settings_catalog_data_file_secrets() },
        ]
      : [
          { name: "auth_token", use: m.settings_catalog_data_file_node_auth_token() },
          { name: "node_token", use: m.settings_catalog_data_file_node_token() },
          { name: "node.db", use: m.settings_catalog_data_file_node_db() },
          { name: "secrets/", use: m.settings_catalog_data_file_secrets() },
          { name: "worktrees/", use: m.settings_catalog_data_file_worktrees() },
        ],
  );
</script>

<div class="flex flex-col gap-3">
  {#if section === "machine" && targetNode === ""}
    <p class="text-muted-foreground text-[13px]">
      {m.common_no_node_online()}
    </p>
  {/if}

  {#if error}
    <p class="text-destructive text-sm">{error}</p>
  {/if}

  {#if section === "bootstrap"}
    <Card class="gap-2 p-4">
      <h2 class="font-medium">{m.settings_catalog_bootstrap_title()}</h2>
      <p class="text-muted-foreground text-[13px]">
        {m.settings_catalog_bootstrap_description()}
      </p>
      {#each filteredBootstrap as row (row.label)}
        <div class="flex flex-wrap items-center gap-2 border-b py-1.5 last:border-b-0">
          <span class="w-40 text-[13px] font-medium">{row.label}</span>
          <code class="min-w-0 flex-1 truncate text-[13px]">{row.value}</code>
          <Badge variant="outline" class="text-[11px]">{sourceBadge(row.source)}</Badge>
        </div>
      {/each}
      {#if filteredBootstrap.length === 0}
        <p class="text-muted-foreground text-[13px]">
          {loading ? m.common_loading() : m.settings_catalog_bootstrap_empty()}
        </p>
      {/if}
      <details class="border-t pt-2 text-[13px]">
        <summary class="hover:text-foreground cursor-pointer font-medium">
          {m.settings_catalog_data_contents_title()}
        </summary>
        <p class="text-muted-foreground mt-1 text-[12px]">
          {m.settings_catalog_files_under()}
          <code>{dataDir || m.settings_catalog_the_data_directory()}</code
          >{m.settings_catalog_files_under_suffix()}
          <code>fxg doctor</code>
          {m.settings_catalog_doctor_lists()}
        </p>
        <ul class="mt-2 flex list-none flex-col gap-1 p-0">
          {#each dataFiles as file (file.name)}
            <li class="flex flex-wrap gap-x-2">
              <code class="min-w-40 font-mono">{file.name}</code>
              <span class="text-muted-foreground">{file.use}</span>
            </li>
          {/each}
        </ul>
      </details>
    </Card>
  {:else if section === "machine"}
    <Card class="gap-3 p-4">
      <h2 class="font-medium">{m.settings_catalog_node_settings_title()}</h2>
      <p class="text-muted-foreground text-[13px]">
        {m.settings_catalog_owned_by()}
        <code>node.db</code>
        {m.settings_catalog_node_settings_description_after()}
      </p>
      {#if nodeSnapshot}
        <div class="grid gap-3 sm:grid-cols-2">
          <div class="grid gap-1.5">
            <Label for="node-name">{m.settings_search_display_name()}</Label>
            <Input id="node-name" bind:value={nodeForm.name} />
          </div>
          <div class="grid gap-1.5 sm:col-span-2">
            <Label for="node-scan">{m.settings_catalog_project_scan_dirs()}</Label>
            <textarea
              id="node-scan"
              class="border-input bg-surface-raised min-h-24 rounded-md border p-2 font-mono text-[13px]"
              bind:value={nodeForm.project_scan_dirs}></textarea>
          </div>
          <div class="grid gap-1.5">
            <Label for="node-terminal-idle">{m.settings_catalog_terminal_idle_timeout()}</Label>
            <Input
              id="node-terminal-idle"
              type="number"
              min="1"
              placeholder="1800"
              bind:value={nodeForm.terminal_idle_timeout_secs}
            />
            <p class="text-muted-foreground text-[12px]">
              {m.settings_catalog_terminal_idle_timeout_hint()}
            </p>
          </div>
          <div class="grid gap-1.5">
            <Label for="node-terminal-scrollback"
              >{m.settings_catalog_terminal_scrollback_bytes()}</Label
            >
            <Input
              id="node-terminal-scrollback"
              type="number"
              min="1"
              placeholder="262144"
              bind:value={nodeForm.terminal_scrollback_bytes}
            />
            <p class="text-muted-foreground text-[12px]">
              {m.settings_catalog_terminal_scrollback_bytes_hint()}
            </p>
          </div>
        </div>
        <div class="flex items-center gap-2">
          <Button
            size="sm"
            disabled={targetNode === "" || !isLoaded}
            onclick={() => void saveNode()}
          >
            {m.common_save()}
          </Button>
          <span class="text-muted-foreground text-[13px]">
            {m.settings_catalog_revision({ revision: nodeForm.revision })}
          </span>
        </div>
      {:else}
        <p class="text-muted-foreground text-[13px]">
          {loading ? m.common_loading() : m.settings_catalog_node_unavailable()}
        </p>
      {/if}
    </Card>
  {:else if section === "hub"}
    <Card class="gap-3 p-4">
      <h2 class="font-medium">{m.settings_catalog_hub_title()}</h2>
      <p class="text-muted-foreground text-[13px]">
        {m.settings_catalog_owned_by()}
        <code>hub.db</code>
        {m.settings_catalog_hub_description_after()}
      </p>
      <div class="grid gap-1.5">
        <Label for="vapid-subject">{m.settings_catalog_vapid_subject()}</Label>
        <Input
          id="vapid-subject"
          placeholder={m.settings_catalog_vapid_subject_placeholder()}
          bind:value={hubForm.vapid_subject}
        />
      </div>
      <div class="flex items-center gap-2">
        <Button size="sm" disabled={hubSnapshot === null} onclick={() => void saveHub()}>
          {m.common_save()}
        </Button>
        <span class="text-muted-foreground text-[13px]">
          {m.settings_catalog_revision({ revision: hubForm.revision })}
        </span>
      </div>
    </Card>
  {/if}

  {#if showSecrets}
    <Card class="gap-3 p-4">
      <h2 class="font-medium">{m.settings_catalog_secrets_title()}</h2>
      <p class="text-muted-foreground text-[13px]">
        {m.settings_catalog_secrets_description_before()}
        <code>secrets/</code>{m.settings_catalog_secrets_description_middle()}
        <code>@KEY</code>
        {m.settings_catalog_secrets_description_after()}
        <code>KEY</code>.
      </p>
      {#if secrets.length > 0}
        <ul class="flex list-none flex-col gap-1 p-0 text-[13px]">
          {#each secrets as secret (secret.id)}
            <li class="flex flex-wrap items-center gap-2 rounded-md border px-2 py-1.5">
              <span class="font-mono font-medium">{secret.id}</span>
              <Button
                variant="ghost"
                size="sm"
                class="h-6 px-1.5 text-[11px]"
                onclick={() => void copySecretId(secret.id)}
              >
                {m.settings_catalog_copy_key()}
              </Button>
              {#if secret.description}
                <span class="text-muted-foreground">{secret.description}</span>
              {/if}
              <Badge variant={secret.configured ? "secondary" : "outline"} class="text-[11px]">
                {secret.configured ? m.settings_catalog_configured() : m.settings_catalog_missing()}
              </Badge>
              {#if secret.used_by.length > 0}
                <span class="text-muted-foreground">
                  {m.settings_catalog_used_by({ names: secret.used_by.join(", ") })}
                </span>
              {/if}
              <div class="ml-auto flex gap-1">
                <Button
                  variant="ghost"
                  size="sm"
                  class="text-destructive"
                  onclick={() => void deleteSecret(secret)}
                  disabled={secret.used_by.length > 0}
                >
                  {m.common_delete()}
                </Button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
      <form class="grid gap-2 sm:grid-cols-4" onsubmit={saveSecret}>
        <Input
          placeholder={m.settings_catalog_secret_key_placeholder()}
          aria-label={m.settings_secret_key_label()}
          bind:value={secretForm.key}
        />
        <Input
          placeholder={m.settings_catalog_secret_description_placeholder()}
          aria-label={m.settings_secret_description_label()}
          bind:value={secretForm.description}
        />
        <Input
          type="password"
          placeholder={m.settings_catalog_secret_value_placeholder()}
          aria-label={m.settings_secret_value_label()}
          autocomplete="new-password"
          bind:value={secretForm.value}
        />
        <Button type="submit" disabled={secretForm.key.trim() === "" || secretForm.value === ""}>
          {m.settings_catalog_store_secret()}
        </Button>
      </form>
    </Card>
  {/if}
</div>
