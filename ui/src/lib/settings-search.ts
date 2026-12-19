/**
 * Searchable index of the settings screen.
 *
 * Settings are grouped into three scopes — Hub (the server), Node (a machine
 * running sessions) and Browser (this device) — and each scope has its own
 * tabs. `current` resolves to the hub or the node depending on the role the UI
 * is connected to.
 *
 * Each entry points at a scope and a tab and the label a user would look for;
 * keywords cover common synonyms so "dark", "token" or "port" find the right
 * place. The index is navigation only: the value editors stay in their tab, so
 * there is a single place that renders the setting.
 */

import { m } from "#lib/paraglide/messages.js";
import type { SettingsScope, SettingsScopeRef, SettingsTabId } from "./settings-routes.ts";

export type { SettingsScope, SettingsScopeRef, SettingsTabId };

export type SettingsSearchEntry = {
  scope: SettingsScopeRef;
  tab: SettingsTabId;
  /** Text shown in the results list. */
  label: string;
  /** Extra terms that should match this entry. */
  keywords: string;
};

export function settingsScopeLabel(scope: SettingsScope): string {
  switch (scope) {
    case "hub":
      return m.settings_scope_hub();
    case "node":
      return m.settings_scope_node();
    case "browser":
      return m.settings_scope_browser();
  }
}

export function settingsTabLabel(tab: SettingsTabId): string {
  switch (tab) {
    case "general":
      return m.settings_tab_general();
    case "process":
      return m.settings_tab_process();
    case "pairing":
      return m.settings_tab_pairing();
    case "tokens":
      return m.settings_tab_tokens();
    case "provisioners":
      return m.settings_tab_provisioners();
    case "agents":
      return m.settings_tab_agents();
    case "audit":
      return m.settings_tab_audit();
    case "appearance":
      return m.settings_tab_appearance();
    case "notifications":
      return m.settings_tab_notifications();
  }
}

interface SettingsSearchEntryDef {
  scope: SettingsScopeRef;
  tab: SettingsTabId;
  label: () => string;
  keywords: string;
}

const SETTINGS_SEARCH_ENTRIES: readonly SettingsSearchEntryDef[] = [
  {
    scope: "current",
    tab: "process",
    label: m.settings_catalog_data_directory,
    keywords: "path home flexagent directory",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_node_id,
    keywords: "node identity id",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_catalog_listen_address,
    keywords: "port host bind address listen",
  },
  {
    scope: "node",
    tab: "pairing",
    label: m.settings_tab_pairing,
    keywords: "hub url token pairing connect central sync",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_catalog_log_level,
    keywords: "log level verbosity debug info trace",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_catalog_log_file,
    keywords: "log file path output",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_catalog_log_format,
    keywords: "log format json text",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_catalog_no_color,
    keywords: "color colour ansi terminal",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_health_title,
    keywords: "health status db http sync disk",
  },
  {
    scope: "current",
    tab: "process",
    label: m.settings_emergency_stop_title,
    keywords: "kill switch stop all sessions processes pty emergency",
  },
  {
    scope: "node",
    tab: "general",
    label: m.settings_search_display_name,
    keywords: "name label node title",
  },
  {
    scope: "node",
    tab: "general",
    label: m.settings_search_project_scan_dirs,
    keywords: "projects scan folders directories workspace",
  },
  {
    scope: "node",
    tab: "general",
    label: m.settings_catalog_terminal_idle_timeout,
    keywords: "terminal pty idle timeout ttl expire detach",
  },
  {
    scope: "node",
    tab: "general",
    label: m.settings_catalog_terminal_scrollback_bytes,
    keywords: "terminal pty scrollback ring buffer replay size",
  },
  {
    scope: "node",
    tab: "general",
    label: m.settings_catalog_secrets_title,
    keywords: "secret key value environment env",
  },
  {
    scope: "hub",
    tab: "general",
    label: m.settings_search_hub_settings,
    keywords: "hub settings central server",
  },
  {
    scope: "hub",
    tab: "general",
    label: m.settings_catalog_vapid_subject,
    keywords: "vapid push notification contact email mailto",
  },
  {
    scope: "hub",
    tab: "general",
    label: m.settings_client_token_title,
    keywords: "token auth login password regenerate",
  },
  {
    scope: "hub",
    tab: "tokens",
    label: m.settings_search_node_pairing,
    keywords: "pair node token connect hub",
  },
  {
    scope: "hub",
    tab: "tokens",
    label: m.settings_tab_tokens,
    keywords: "token issue revoke node pairing",
  },
  {
    scope: "hub",
    tab: "provisioners",
    label: m.settings_tab_provisioners,
    keywords: "provisioner docker incus colab vm sandbox ephemeral",
  },
  {
    scope: "node",
    tab: "agents",
    label: m.settings_search_acp_agents,
    keywords: "agent acp opencode install path",
  },
  {
    scope: "node",
    tab: "agents",
    label: m.settings_search_agent_catalog,
    keywords: "catalog update agents install",
  },
  {
    scope: "node",
    tab: "agents",
    label: m.settings_search_custom_agent,
    keywords: "custom agent definition",
  },
  {
    scope: "browser",
    tab: "appearance",
    label: m.settings_appearance_theme,
    keywords: "theme dark light mode appearance",
  },
  {
    scope: "browser",
    tab: "appearance",
    label: m.settings_appearance_motion,
    keywords: "motion animation reduced motion accessibility speed",
  },
  {
    scope: "browser",
    tab: "appearance",
    label: m.settings_appearance_palette,
    keywords: "palette colors colour bone graphite moss",
  },
  {
    scope: "browser",
    tab: "appearance",
    label: m.settings_browser_send_shortcut,
    keywords: "shortcut keyboard enter send newline",
  },
  {
    scope: "browser",
    tab: "appearance",
    label: m.settings_browser_pinned,
    keywords: "pin pinned sidebar sessions",
  },
  {
    scope: "browser",
    tab: "notifications",
    label: m.settings_notifications_title,
    keywords: "push notifications web push browser alert permission banner",
  },
  {
    scope: "current",
    tab: "audit",
    label: m.settings_tab_audit,
    keywords: "audit log history events",
  },
];

/** Returns the entries matching `query`, in index order. */
export function searchSettings(query: string): SettingsSearchEntry[] {
  const needle = query.trim().toLowerCase();
  if (needle === "") return [];
  return SETTINGS_SEARCH_ENTRIES.map((entry) => ({
    scope: entry.scope,
    tab: entry.tab,
    label: entry.label(),
    keywords: entry.keywords,
  })).filter((entry) => {
    const haystack = `${entry.label} ${entry.keywords} ${settingsTabLabel(entry.tab)} ${settingsScopeLabel(
      entry.scope === "current" ? "hub" : entry.scope,
    )}`;
    return haystack.toLowerCase().includes(needle);
  });
}
