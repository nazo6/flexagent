/**
 * Hub-installed plugin list shared by navigation, the plugin screen and the
 * settings management panel.
 */

import { errorMessage } from "#lib/api/error-messages.ts";
import type {
  PluginInstallRequest,
  PluginSummary,
  PluginUpdateRequest,
} from "#lib/generated/bindings.ts";
import { connection } from "#lib/stores/app.svelte.ts";

class PluginStore {
  plugins = $state<PluginSummary[]>([]);
  loaded = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);
  #request = 0;

  /** Fetches the installed plugin list (latest request wins). */
  async load(force = false): Promise<void> {
    if (this.loading && !force) return;
    const request = ++this.#request;
    this.loading = true;
    try {
      const plugins = await connection.client.plugins();
      if (request !== this.#request) return;
      this.plugins = plugins;
      this.loaded = true;
      this.error = null;
    } catch (cause) {
      if (request !== this.#request) return;
      this.error = errorMessage(cause);
    } finally {
      if (request === this.#request) this.loading = false;
    }
  }

  /** Removes cached state (for example on logout). */
  clear(): void {
    this.#request += 1;
    this.plugins = [];
    this.loaded = false;
    this.loading = false;
    this.error = null;
  }

  byId(pluginId: string): PluginSummary | undefined {
    return this.plugins.find((plugin) => plugin.manifest.id === pluginId);
  }

  /** Enabled plugins with a granted UI panel, in registry order. */
  get uiPanels(): PluginSummary[] {
    return this.plugins.filter(
      (plugin) =>
        plugin.enabled &&
        plugin.manifest.ui != null &&
        plugin.granted_permissions.includes("ui.panel"),
    );
  }

  async install(request: PluginInstallRequest): Promise<PluginSummary> {
    const created = await connection.client.installPlugin(request);
    this.upsert(created);
    return created;
  }

  async update(pluginId: string, request: PluginUpdateRequest): Promise<PluginSummary> {
    const updated = await connection.client.updatePlugin(pluginId, request);
    this.upsert(updated);
    return updated;
  }

  async remove(pluginId: string): Promise<void> {
    await connection.client.deletePlugin(pluginId);
    this.plugins = this.plugins.filter((plugin) => plugin.manifest.id !== pluginId);
  }

  upsert(plugin: PluginSummary): void {
    const index = this.plugins.findIndex((entry) => entry.manifest.id === plugin.manifest.id);
    if (index === -1) {
      this.plugins = [...this.plugins, plugin];
      return;
    }
    const next = [...this.plugins];
    next[index] = plugin;
    this.plugins = next;
  }
}

export const pluginStore = new PluginStore();
