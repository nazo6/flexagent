<script lang="ts">
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import * as Select from "#lib/components/ui/select/index.ts";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import SidebarSessionRow from "./SidebarSessionRow.svelte";
  import WorkspaceRow from "./WorkspaceRow.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import { sessionNeedsAttention } from "#lib/session-status.ts";
  import { cn } from "#lib/utils.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { workspaceWorkbenchKey, type WorkbenchContext } from "#lib/workbench/types.ts";
  import {
    buildWorkspaceEntries,
    groupWorkspaceEntries,
    type WorkspaceEntry,
  } from "#lib/workbench/workspaces.ts";
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import ChevronRightIcon from "@lucide/svelte/icons/chevron-right";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SlidersHorizontalIcon from "@lucide/svelte/icons/sliders-horizontal";
  import XIcon from "@lucide/svelte/icons/x";

  type SidebarTab = "active" | "archived" | "all";

  interface Props {
    current: WorkbenchContext | null;
    onNavigate?: () => void;
  }

  let { current, onNavigate }: Props = $props();

  const COLLAPSED_PROJECTS_KEY = "fxg:sidebar_collapsed_projects";
  const TAB_KEY = "fxg:sidebar_tab";
  const NEST_FORKS_KEY = "fxg:sidebar_nest_forks";

  function loadTab(): SidebarTab {
    if (typeof localStorage === "undefined") return "active";
    const stored = localStorage.getItem(TAB_KEY);
    return stored === "archived" || stored === "all" ? stored : "active";
  }

  function saveTab(tab: SidebarTab): void {
    if (typeof localStorage === "undefined") return;
    try {
      localStorage.setItem(TAB_KEY, tab);
    } catch {
      /* storage may be full or disabled */
    }
  }

  function loadNestForks(): boolean {
    if (typeof localStorage === "undefined") return false;
    return localStorage.getItem(NEST_FORKS_KEY) === "true";
  }

  function saveNestForks(enabled: boolean): void {
    if (typeof localStorage === "undefined") return;
    try {
      localStorage.setItem(NEST_FORKS_KEY, String(enabled));
    } catch {
      /* storage may be full or disabled */
    }
  }

  function loadCollapsedProjects(): Record<string, boolean> {
    if (typeof localStorage === "undefined") return {};
    try {
      const stored: unknown = JSON.parse(localStorage.getItem(COLLAPSED_PROJECTS_KEY) ?? "[]");
      if (!Array.isArray(stored)) return {};
      const collapsed: Record<string, boolean> = {};
      for (const key of stored) {
        if (typeof key === "string") collapsed[key] = true;
      }
      return collapsed;
    } catch {
      return {};
    }
  }

  function saveCollapsedProjects(): void {
    if (typeof localStorage === "undefined") return;
    try {
      const keys = Object.keys(collapsedProjects).filter((key) => collapsedProjects[key]);
      localStorage.setItem(COLLAPSED_PROJECTS_KEY, JSON.stringify(keys));
    } catch {
      /* ignore quota/storage errors */
    }
  }

  let searchQuery = $state("");
  let activeTab = $state<SidebarTab>(loadTab());
  let filterOpen = $state(false);
  let filterAgentId = $state<string | null>(null);
  let filterStatus = $state<string | null>(null);
  let attentionOnly = $state(false);
  let nestForks = $state(loadNestForks());
  let collapsedProjects = $state<Record<string, boolean>>(loadCollapsedProjects());

  const currentKey = $derived(
    current === null ? null : workspaceWorkbenchKey(current.nodeId, current.localPath),
  );
  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const currentEntry = $derived(entries.find((entry) => entry.key === currentKey) ?? null);

  // Switching workspaces starts from a clean panel; filters belong to the
  // workspace the user was looking at, not to the next one.
  let appliedCurrentKey: string | null | undefined;
  $effect(() => {
    const key = currentKey;
    if (appliedCurrentKey === undefined) {
      appliedCurrentKey = key;
      return;
    }
    if (key === appliedCurrentKey) return;
    appliedCurrentKey = key;
    searchQuery = "";
    filterAgentId = null;
    filterStatus = null;
    attentionOnly = false;
  });

  /** Sessions in the current workspace, before the panel filters. */
  const workspaceSessions = $derived.by(() => {
    if (current === null) return [];
    return sync.sessions
      .filter(
        (session) => session.node_id === current.nodeId && session.local_path === current.localPath,
      )
      .toSorted(compareSessions);
  });

  const attentionSessions = $derived(
    workspaceSessions.filter((session) =>
      sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id)),
    ),
  );
  const attentionFilterActive = $derived(
    attentionOnly && attentionSessions.length > 0 && searchQuery.trim() === "",
  );

  const agentOptions = $derived(
    [...new Set(workspaceSessions.map((session) => session.agent_id))].toSorted(),
  );
  const filterCount = $derived((filterAgentId !== null ? 1 : 0) + (filterStatus !== null ? 1 : 0));

  function resetFilters(): void {
    filterAgentId = null;
    filterStatus = null;
  }

  function compareSessions(
    a: { pinned_at: number | null; updated_at: number },
    b: { pinned_at: number | null; updated_at: number },
  ): number {
    const aPinned = a.pinned_at !== null ? 1 : 0;
    const bPinned = b.pinned_at !== null ? 1 : 0;
    if (aPinned !== bPinned) return bPinned - aPinned;
    return b.updated_at - a.updated_at;
  }

  const filteredSessions = $derived.by(() => {
    const needle = searchQuery.trim().toLowerCase();
    return workspaceSessions.filter((session) => {
      if (attentionOnly && attentionSessions.length > 0 && needle === "") {
        return attentionSessions.some((entry) => entry.session_id === session.session_id);
      }
      if (activeTab === "active" && session.archived_at !== null) return false;
      if (activeTab === "archived" && session.archived_at === null) return false;
      if (filterAgentId !== null && session.agent_id !== filterAgentId) return false;
      if (filterStatus !== null && session.status !== filterStatus) return false;
      if (needle !== "") {
        const haystack = [session.title, session.agent_id, session.git_branch ?? ""];
        if (!haystack.some((value) => value.toLowerCase().includes(needle))) return false;
      }
      return true;
    });
  });

  interface SidebarRow {
    session: (typeof workspaceSessions)[number];
    depth: number;
  }

  function buildRows(sessions: (typeof workspaceSessions)[number][]): SidebarRow[] {
    const ordered = sessions.toSorted(compareSessions);
    if (!nestForks) return ordered.map((session) => ({ session, depth: 0 }));

    const byId = new Map(ordered.map((session) => [session.session_id, session]));
    const children = new Map<string, (typeof ordered)[number][]>();
    const roots: (typeof ordered)[number][] = [];
    for (const session of ordered) {
      const parentId = session.parent_session_id;
      if (parentId !== null && byId.has(parentId) && parentId !== session.session_id) {
        const list = children.get(parentId) ?? [];
        list.push(session);
        children.set(parentId, list);
      } else {
        roots.push(session);
      }
    }

    const rows: SidebarRow[] = [];
    const visited = new Set<string>();
    const walk = (session: (typeof ordered)[number], depth: number) => {
      if (visited.has(session.session_id) || depth > 8) return;
      visited.add(session.session_id);
      rows.push({ session, depth });
      for (const child of children.get(session.session_id) ?? []) walk(child, depth + 1);
    };
    for (const root of roots) walk(root, 0);
    for (const session of ordered) {
      if (!visited.has(session.session_id)) walk(session, 0);
    }
    return rows;
  }

  const rows = $derived(buildRows(filteredSessions));

  const otherEntries = $derived(
    currentKey === null ? entries : entries.filter((entry) => entry.key !== currentKey),
  );
  const otherGroups = $derived(groupWorkspaceEntries(otherEntries));

  const overviewEntries = $derived.by(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (needle === "") return entries;
    return entries.filter((entry) => {
      const nodeName =
        sync.nodes.find((node) => node.node_id === entry.nodeId)?.name ?? entry.nodeId;
      return [entry.projectName, entry.branch ?? "", entry.localPath, nodeName].some((value) =>
        value.toLowerCase().includes(needle),
      );
    });
  });
  const overviewGroups = $derived(groupWorkspaceEntries(overviewEntries));
  const filtering = $derived(
    searchQuery.trim() !== "" || filterAgentId !== null || filterStatus !== null || attentionOnly,
  );

  const currentProjectId = $derived(
    currentEntry?.projectId ?? workspaceSessions[0]?.project_id ?? null,
  );
  const canLoadOlder = $derived(
    currentProjectId !== null && !filtering && sync.hasMoreSessions(currentProjectId),
  );

  const activeSessionId = $derived(workbench.chatSessionId);

  function toggleGroup(key: string, defaultCollapsed = false): void {
    const collapsed = collapsedProjects[key] ?? defaultCollapsed;
    collapsedProjects[key] = !collapsed;
    saveCollapsedProjects();
  }

  function isGroupCollapsed(key: string, defaultCollapsed = false): boolean {
    if (searchQuery.trim() !== "") return false;
    return collapsedProjects[key] ?? defaultCollapsed;
  }

  function groupAttentionCount(groupEntries: WorkspaceEntry[]): number {
    return groupEntries.reduce((total, entry) => total + entry.waitingCount + entry.errorCount, 0);
  }

  function groupRunningCount(groupEntries: WorkspaceEntry[]): number {
    return groupEntries.reduce((total, entry) => total + entry.runningCount, 0);
  }

  function selectTab(tab: SidebarTab): void {
    if (activeTab === tab) return;
    activeTab = tab;
    attentionOnly = false;
    saveTab(tab);
  }

  function onTablistKeydown(event: KeyboardEvent): void {
    const order: SidebarTab[] = ["active", "archived", "all"];
    const index = order.indexOf(activeTab);
    let next: number;
    switch (event.key) {
      case "ArrowRight":
        next = (index + 1) % order.length;
        break;
      case "ArrowLeft":
        next = (index - 1 + order.length) % order.length;
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = order.length - 1;
        break;
      default:
        return;
    }
    event.preventDefault();
    selectTab(order[next]);
    const buttons = (event.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>(
      '[role="tab"]',
    );
    buttons[next]?.focus();
  }

  function startSession(): void {
    sessionLauncher.launch(
      current === null
        ? {}
        : { project: currentEntry?.projectId, node: current.nodeId, path: current.localPath },
    );
    onNavigate?.();
  }
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="border-b px-2 py-2">
    <div class="flex items-center gap-1">
      <div class="relative flex min-w-0 flex-1 items-center">
        <SearchIcon class="text-muted-foreground pointer-events-none absolute left-2 size-3.5" />
        <input
          type="text"
          bind:value={searchQuery}
          oninput={() => (attentionOnly = false)}
          placeholder={current === null
            ? m.shell_search_workspaces()
            : m.shell_search_workspace_sessions()}
          aria-label={current === null
            ? m.shell_search_workspaces()
            : m.shell_search_workspace_sessions()}
          class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-8 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
        />
      </div>

      {#if current !== null}
        <button
          type="button"
          class="text-muted-foreground hover:bg-accent/50 hover:text-foreground flex size-8 shrink-0 items-center justify-center rounded-md border border-border transition-colors"
          title={m.shell_new_session()}
          aria-label={m.shell_new_session()}
          onclick={startSession}
        >
          <PlusIcon class="size-3.5" />
        </button>

        <Popover.Root bind:open={filterOpen}>
          <Popover.Trigger
            class={cn(
              "relative flex size-8 shrink-0 items-center justify-center rounded-md border border-border transition-colors",
              filterCount > 0
                ? "bg-selection text-foreground"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
            title={m.shell_filter_button()}
            aria-label={m.shell_filter_button()}
          >
            <SlidersHorizontalIcon class="size-3.5" />
            {#if filterCount > 0}
              <span
                class="bg-signal text-background absolute -top-1 -right-1 flex size-3.5 items-center justify-center rounded-full text-[9px] font-bold tabular-nums"
              >
                {filterCount}
              </span>
            {/if}
          </Popover.Trigger>
          <Popover.Content align="end" class="w-60 p-3">
            <div class="flex flex-col gap-2.5">
              <label class="flex flex-col gap-1 text-[11px] font-semibold">
                {m.shell_filter_agent()}
                <Select.Root
                  type="single"
                  value={filterAgentId ?? "any"}
                  onValueChange={(value) => (filterAgentId = value === "any" ? null : value)}
                >
                  <Select.Trigger size="sm" class="w-full text-[12px]">
                    <span>{filterAgentId ?? m.shell_tab_all()}</span>
                  </Select.Trigger>
                  <Select.Content>
                    <Select.Item value="any" label={m.shell_tab_all()}>
                      {m.shell_tab_all()}
                    </Select.Item>
                    {#each agentOptions as agentId (agentId)}
                      <Select.Item value={agentId} label={agentId}>{agentId}</Select.Item>
                    {/each}
                  </Select.Content>
                </Select.Root>
              </label>

              <label class="flex flex-col gap-1 text-[11px] font-semibold">
                {m.shell_filter_status()}
                <Select.Root
                  type="single"
                  value={filterStatus ?? "any"}
                  onValueChange={(value) => (filterStatus = value === "any" ? null : value)}
                >
                  <Select.Trigger size="sm" class="w-full text-[12px]">
                    <span>{filterStatus ?? m.shell_tab_all()}</span>
                  </Select.Trigger>
                  <Select.Content>
                    <Select.Item value="any" label={m.shell_tab_all()}>
                      {m.shell_tab_all()}
                    </Select.Item>
                    <Select.Item value="waiting_permission" label="waiting_permission">
                      {m.status_waiting_permission()}
                    </Select.Item>
                    <Select.Item value="waiting_input" label="waiting_input">
                      {m.status_waiting_input()}
                    </Select.Item>
                    <Select.Item value="running" label="running">{m.status_running()}</Select.Item>
                    <Select.Item value="error" label="error">{m.status_error()}</Select.Item>
                  </Select.Content>
                </Select.Root>
              </label>

              <label class="flex items-center justify-between gap-2 text-[12px]">
                <span>{m.shell_nest_forks()}</span>
                <input
                  type="checkbox"
                  class="accent-signal size-3.5"
                  checked={nestForks}
                  onchange={(event) => {
                    nestForks = event.currentTarget.checked;
                    saveNestForks(nestForks);
                  }}
                />
              </label>

              {#if filterCount > 0}
                <button
                  type="button"
                  class="text-muted-foreground hover:bg-accent hover:text-foreground justify-start rounded-md px-1.5 py-1 text-left text-[11px] transition-colors"
                  onclick={resetFilters}
                >
                  {m.shell_filter_reset({ count: filterCount })}
                </button>
              {/if}
            </div>
          </Popover.Content>
        </Popover.Root>
      {/if}
    </div>

    {#if current !== null}
      <div
        class="mt-2 flex items-center gap-0.5"
        role="tablist"
        aria-label={m.workbench_sessions()}
        tabindex="-1"
        onkeydown={onTablistKeydown}
      >
        {#each [{ id: "active" as SidebarTab, label: m.shell_tab_active() }, { id: "archived" as SidebarTab, label: m.shell_tab_archived() }, { id: "all" as SidebarTab, label: m.shell_tab_all() }] as tab (tab.id)}
          <button
            type="button"
            id={`sidebar-tab-${tab.id}`}
            role="tab"
            aria-selected={activeTab === tab.id}
            aria-controls="sidebar-sessions"
            tabindex={activeTab === tab.id ? 0 : -1}
            class={cn(
              "flex-1 rounded-md px-1.5 py-1 text-[11px] font-semibold transition-colors select-none",
              activeTab === tab.id
                ? "bg-selection text-foreground ring-1 ring-signal/40 ring-inset"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
            onclick={() => selectTab(tab.id)}
          >
            {tab.label}
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <div
    id="sidebar-sessions"
    class="scrollbar-thin flex min-h-0 flex-1 flex-col overflow-y-auto p-2"
    role={current === null ? undefined : "tabpanel"}
    aria-labelledby={current === null ? undefined : `sidebar-tab-${activeTab}`}
  >
    {#if current === null}
      {#if entries.length === 0 && sync.projectsLoading}
        <div class="text-muted-foreground flex items-center justify-center gap-2 p-3 text-[12px]">
          <LoaderCircleIcon class="size-3.5 animate-spin" />
          {m.common_loading()}
        </div>
      {:else if overviewGroups.length === 0}
        <div class="text-muted-foreground p-3 text-center text-[12px]">
          {searchQuery ? m.shell_no_matching_results() : m.shell_no_workspaces()}
        </div>
      {:else}
        <div class="flex flex-col gap-2">
          {#each overviewGroups as group (group.projectId)}
            {@const groupKey = `project:${group.projectId}`}
            {@const collapsed = isGroupCollapsed(groupKey)}
            <div class="flex flex-col">
              <button
                type="button"
                class="hover:bg-muted/40 flex items-center gap-1 rounded-md px-1.5 py-1 text-left transition-colors"
                onclick={() => toggleGroup(groupKey)}
              >
                <span class="text-muted-foreground shrink-0">
                  {#if collapsed}
                    <ChevronRightIcon class="size-3.5" />
                  {:else}
                    <ChevronDownIcon class="size-3.5" />
                  {/if}
                </span>
                <FolderGit2Icon class="text-muted-foreground size-3.5 shrink-0" />
                <span class="min-w-0 flex-1 truncate text-[12px] font-semibold">
                  {group.projectName}
                </span>
                {#if group.isLocal}
                  <span
                    class="text-warn/80 shrink-0 text-[9px] font-semibold tracking-wide uppercase"
                  >
                    {m.projects_identity_local()}
                  </span>
                {/if}
                {#if groupRunningCount(group.entries) > 0}
                  <span class="text-signal flex shrink-0 items-center gap-0.5 text-[10px]">
                    <span class="bg-signal size-1.5 rounded-full"></span>
                    {groupRunningCount(group.entries)}
                  </span>
                {/if}
                {#if groupAttentionCount(group.entries) > 0}
                  <Badge variant="destructive" class="px-1 py-0 text-[10px] leading-tight">
                    {groupAttentionCount(group.entries)}
                  </Badge>
                {/if}
                <span class="text-muted-foreground text-[10px]">{group.entries.length}</span>
              </button>
              {#if !collapsed}
                <div class="mt-0.5 flex flex-col gap-0.5 pl-2">
                  {#each group.entries as entry (entry.key)}
                    <WorkspaceRow {entry} showProject={false} {onNavigate} />
                  {/each}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    {:else}
      {#if attentionSessions.length > 0 && searchQuery.trim() === ""}
        <button
          type="button"
          class={cn(
            "mb-2 flex h-7 w-full items-center gap-1.5 rounded-md border px-2 text-[11px] font-semibold transition-colors select-none",
            attentionFilterActive
              ? "border-destructive/40 bg-destructive/15 text-destructive"
              : "border-destructive/25 bg-destructive/5 text-destructive hover:bg-destructive/10",
          )}
          aria-pressed={attentionFilterActive}
          title={attentionFilterActive ? m.shell_clear_filter() : m.shell_attention_filter_hint()}
          onclick={() => (attentionOnly = !attentionOnly)}
        >
          <AlertCircleIcon class="size-3 shrink-0" />
          <span class="truncate">{m.shell_needs_attention()}</span>
          <span
            class="rounded-full bg-destructive/15 px-1.5 text-[10px] leading-tight tabular-nums text-destructive"
          >
            {attentionSessions.length}
          </span>
          <span class="ml-auto flex shrink-0 items-center gap-1 text-[10px] font-medium">
            {#if attentionFilterActive}
              {m.shell_clear_filter()}
              <XIcon class="size-3" />
            {:else}
              <ChevronRightIcon class="size-3" />
            {/if}
          </span>
        </button>
      {/if}

      {#if rows.length === 0}
        {#if sync.sessionsLoading && workspaceSessions.length === 0}
          <div class="text-muted-foreground flex items-center justify-center gap-2 p-3 text-[12px]">
            <LoaderCircleIcon class="size-3.5 animate-spin" />
            {m.common_loading()}
          </div>
        {:else}
          <div class="flex flex-col items-center gap-2 p-3 text-center">
            <p class="text-muted-foreground text-[12px]">
              {searchQuery || filterCount > 0
                ? m.shell_no_matching_results()
                : m.workbench_no_sessions()}
            </p>
            {#if searchQuery === "" && filterCount === 0}
              <div class="flex flex-wrap items-center justify-center gap-2">
                <button
                  type="button"
                  class="text-primary/80 hover:text-primary flex items-center gap-1 text-[11px] hover:underline"
                  onclick={startSession}
                >
                  <PlusIcon class="size-3" />
                  {m.shell_start_session()}
                </button>
                <a
                  href="/search"
                  onclick={onNavigate}
                  class="text-muted-foreground hover:text-foreground text-[11px] hover:underline"
                >
                  {m.shell_session_search()}
                </a>
              </div>
            {/if}
          </div>
        {/if}
      {:else}
        <ul class="flex list-none flex-col gap-0.5 p-0">
          {#each rows as row (row.session.session_id)}
            <li style={row.depth > 0 ? `margin-left: ${row.depth * 0.75}rem` : undefined}>
              <SidebarSessionRow
                session={row.session}
                active={activeSessionId === row.session.session_id}
                forked={row.depth > 0}
                {onNavigate}
              />
            </li>
          {/each}
        </ul>
        {#if canLoadOlder && currentProjectId !== null}
          <button
            type="button"
            class="text-muted-foreground hover:text-foreground hover:bg-accent mt-1 flex items-center gap-1.5 rounded-md px-2 py-1 text-[11px] select-none disabled:opacity-60"
            disabled={sync.sessionsLoadingMore(currentProjectId)}
            onclick={() => void sync.loadMoreSessions(currentProjectId)}
          >
            {#if sync.sessionsLoadingMore(currentProjectId)}
              <LoaderCircleIcon class="size-3 animate-spin" />
            {/if}
            {m.shell_load_more()}
          </button>
        {/if}
      {/if}

      {#if !filtering && otherGroups.length > 0}
        <div class="border-border mt-3 flex flex-col gap-1 border-t pt-2">
          <div class="flex items-center justify-between px-1">
            <span class="text-muted-foreground text-[10px] font-semibold tracking-wide uppercase">
              {m.shell_other_workspaces()}
            </span>
            <span class="text-muted-foreground/70 text-[10px] tabular-nums">
              {otherGroups.reduce((total, group) => total + group.entries.length, 0)}
            </span>
          </div>
          {#each otherGroups as group (group.projectId)}
            {@const groupKey = `project:${group.projectId}`}
            {@const collapsed = isGroupCollapsed(groupKey)}
            <div class="flex flex-col">
              <button
                type="button"
                class="hover:bg-muted/40 flex items-center gap-1 rounded-md px-1.5 py-0.5 text-left transition-colors"
                onclick={() => toggleGroup(groupKey)}
              >
                <span class="text-muted-foreground shrink-0">
                  {#if collapsed}
                    <ChevronRightIcon class="size-3" />
                  {:else}
                    <ChevronDownIcon class="size-3" />
                  {/if}
                </span>
                <span class="min-w-0 flex-1 truncate text-[11px] font-medium">
                  {group.projectName}
                </span>
                {#if group.isLocal}
                  <span
                    class="text-warn/80 shrink-0 text-[8px] font-semibold tracking-wide uppercase"
                  >
                    {m.projects_identity_local()}
                  </span>
                {/if}
                {#if groupRunningCount(group.entries) > 0}
                  <span class="text-signal flex shrink-0 items-center gap-0.5 text-[9px]">
                    <span class="bg-signal size-1.5 rounded-full"></span>
                    {groupRunningCount(group.entries)}
                  </span>
                {/if}
                {#if groupAttentionCount(group.entries) > 0}
                  <Badge variant="destructive" class="px-1 py-0 text-[9px] leading-tight">
                    {groupAttentionCount(group.entries)}
                  </Badge>
                {/if}
              </button>
              {#if !collapsed}
                <div class="ml-2 flex flex-col gap-0.5">
                  {#each group.entries as entry (entry.key)}
                    <WorkspaceRow {entry} showProject={false} {onNavigate} />
                  {/each}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</div>
