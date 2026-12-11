<script lang="ts">
  import { page } from "$app/state";
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import * as Select from "#lib/components/ui/select/index.ts";
  import ProjectRow from "./ProjectRow.svelte";
  import SidebarSessionRow from "./SidebarSessionRow.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import { sessionNeedsAttention, shortId } from "#lib/session-status.ts";
  import { cn } from "#lib/utils.ts";
  import { decodeProjectId } from "#lib/workbench/route.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { workspaceWorkbenchKey, type WorkbenchContext } from "#lib/workbench/types.ts";
  import {
    buildProjectRows,
    buildWorkspaceEntries,
    projectSessionCounts,
    resolveCurrentProjectId,
    workspaceLabel,
  } from "#lib/workbench/workspaces.ts";
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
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

  let searchQuery = $state("");
  let activeTab = $state<SidebarTab>(loadTab());
  let filterOpen = $state(false);
  let filterNodeId = $state<string | null>(null);
  let filterAgentId = $state<string | null>(null);
  let filterStatus = $state<string | null>(null);
  let attentionOnly = $state(false);
  let workspaceOnly = $state(false);
  let nestForks = $state(loadNestForks());

  const currentKey = $derived(
    current === null ? null : workspaceWorkbenchKey(current.nodeId, current.localPath),
  );
  const entries = $derived(buildWorkspaceEntries(sync.projects, sync.sessions));
  const currentEntry = $derived(entries.find((entry) => entry.key === currentKey) ?? null);
  const routeProjectId = $derived(
    page.route.id === "/projects/[project_key]"
      ? decodeProjectId(page.params.project_key ?? "")
      : null,
  );
  const currentProjectId = $derived(
    resolveCurrentProjectId(current, routeProjectId, entries, sync.sessions),
  );

  // Switching projects starts from a clean panel; moving between machines or
  // worktrees inside the same project keeps the active search and filters.
  let appliedScope: { projectId: string | null; key: string | null } | undefined;
  $effect(() => {
    const scope = { projectId: currentProjectId, key: currentKey };
    if (appliedScope === undefined) {
      appliedScope = scope;
      return;
    }
    const prev = appliedScope;
    appliedScope = scope;
    const modeChanged = (scope.key === null) !== (prev.key === null);
    const projectChanged =
      scope.projectId !== null && prev.projectId !== null && scope.projectId !== prev.projectId;
    const unlinkedWorkspaceChanged =
      scope.projectId === null && prev.projectId === null && scope.key !== prev.key;
    if (!modeChanged && !projectChanged && !unlinkedWorkspaceChanged) return;
    searchQuery = "";
    filterNodeId = null;
    filterAgentId = null;
    filterStatus = null;
    attentionOnly = false;
    workspaceOnly = false;
  });

  /** Sessions across the current project (all machines/worktrees), before panel filters. */
  const projectSessions = $derived.by(() => {
    if (currentProjectId === null) return [];
    return sync.sessions
      .filter((session) => session.project_id === currentProjectId)
      .toSorted(compareSessions);
  });

  const projectEntries = $derived(
    currentProjectId === null
      ? []
      : entries.filter((entry) => entry.projectId === currentProjectId),
  );
  const projectNodeIds = $derived([
    ...new Set([
      ...projectEntries.map((entry) => entry.nodeId),
      ...projectSessions.map((session) => session.node_id),
    ]),
  ]);
  const projectPaths = $derived([
    ...new Set([
      ...projectEntries.map((entry) => entry.localPath),
      ...projectSessions.map((session) => session.local_path),
    ]),
  ]);
  const showSessionNode = $derived(projectNodeIds.length > 1);
  const showSessionBranch = $derived(projectPaths.length > 1);
  const currentWorkspaceLabel = $derived(
    currentEntry === null ? (current?.localPath ?? "") : workspaceLabel(currentEntry),
  );
  const workspaceFilterAvailable = $derived(current !== null && projectEntries.length > 1);

  const attentionSessions = $derived(
    projectSessions.filter(
      (session) =>
        (!workspaceOnly ||
          current === null ||
          (session.node_id === current.nodeId && session.local_path === current.localPath)) &&
        sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id)),
    ),
  );
  const attentionFilterActive = $derived(
    attentionOnly && attentionSessions.length > 0 && searchQuery.trim() === "",
  );

  const nodeOptions = $derived(
    projectNodeIds
      .map((id) => ({
        id,
        name: sync.nodes.find((node) => node.node_id === id)?.name ?? shortId(id),
      }))
      .toSorted((a, b) => a.name.localeCompare(b.name)),
  );
  const agentOptions = $derived(
    [...new Set(projectSessions.map((session) => session.agent_id))].toSorted(),
  );
  const filterCount = $derived(
    (filterNodeId !== null ? 1 : 0) +
      (filterAgentId !== null ? 1 : 0) +
      (filterStatus !== null ? 1 : 0),
  );

  function resetFilters(): void {
    filterNodeId = null;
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
    return projectSessions.filter((session) => {
      if (attentionOnly && attentionSessions.length > 0 && needle === "") {
        return attentionSessions.some((entry) => entry.session_id === session.session_id);
      }
      if (
        workspaceOnly &&
        current !== null &&
        (session.node_id !== current.nodeId || session.local_path !== current.localPath)
      ) {
        return false;
      }
      if (activeTab === "active" && session.archived_at !== null) return false;
      if (activeTab === "archived" && session.archived_at === null) return false;
      if (filterNodeId !== null && session.node_id !== filterNodeId) return false;
      if (filterAgentId !== null && session.agent_id !== filterAgentId) return false;
      if (filterStatus !== null && session.status !== filterStatus) return false;
      if (needle !== "") {
        const nodeName =
          sync.nodes.find((node) => node.node_id === session.node_id)?.name ?? session.node_id;
        const haystack = [session.title, session.agent_id, session.git_branch ?? "", nodeName];
        if (!haystack.some((value) => value.toLowerCase().includes(needle))) return false;
      }
      return true;
    });
  });

  interface SidebarRow {
    session: (typeof projectSessions)[number];
    depth: number;
  }

  function buildRows(sessions: (typeof projectSessions)[number][]): SidebarRow[] {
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

  const projectCounts = $derived(projectSessionCounts(sync.projects));
  const projectRows = $derived(buildProjectRows(sync.projects, entries, projectCounts));
  const filteredProjectRows = $derived.by(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (needle === "") return projectRows;
    return projectRows.filter((row) => row.projectName.toLowerCase().includes(needle));
  });
  const otherProjectRows = $derived(
    currentProjectId === null
      ? []
      : projectRows.filter((row) => row.projectId !== currentProjectId),
  );
  const filtering = $derived(
    searchQuery.trim() !== "" ||
      filterNodeId !== null ||
      filterAgentId !== null ||
      filterStatus !== null ||
      attentionOnly ||
      workspaceOnly,
  );

  const canLoadOlder = $derived(
    currentProjectId !== null && !filtering && sync.hasMoreSessions(currentProjectId),
  );

  const activeSessionId = $derived(workbench.chatSessionId);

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
        ? { project: routeProjectId ?? undefined }
        : { project: currentProjectId ?? undefined, node: current.nodeId, path: current.localPath },
    );
    onNavigate?.();
  }
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="border-b px-2 py-1.5">
    {#if currentProjectId === null}
      <div class="flex items-center justify-between px-1 pb-1">
        <span class="text-muted-foreground text-[10px] font-semibold tracking-wide uppercase">
          {m.shell_projects()}
        </span>
        <span class="text-muted-foreground/70 text-[10px] tabular-nums">
          {filteredProjectRows.length}
        </span>
      </div>
    {/if}
    <div class="flex items-center gap-1">
      <div class="relative flex min-w-0 flex-1 items-center">
        <SearchIcon class="text-muted-foreground pointer-events-none absolute left-2 size-3.5" />
        <input
          type="text"
          bind:value={searchQuery}
          oninput={() => (attentionOnly = false)}
          placeholder={currentProjectId === null
            ? m.shell_search_projects()
            : m.shell_search_project_sessions()}
          aria-label={currentProjectId === null
            ? m.shell_search_projects()
            : m.shell_search_project_sessions()}
          class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-7 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
        />
      </div>

      <button
        type="button"
        class="text-muted-foreground hover:bg-accent/50 hover:text-foreground flex size-7 shrink-0 items-center justify-center rounded-md border border-border transition-colors"
        title={m.shell_new_session()}
        aria-label={m.shell_new_session()}
        onclick={startSession}
      >
        <PlusIcon class="size-3.5" />
      </button>

      {#if currentProjectId !== null}
        <Popover.Root bind:open={filterOpen}>
          <Popover.Trigger
            class={cn(
              "relative flex size-7 shrink-0 items-center justify-center rounded-md border border-border transition-colors",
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
              {#if nodeOptions.length > 1}
                <label class="flex flex-col gap-1 text-[11px] font-semibold">
                  {m.shell_filter_node()}
                  <Select.Root
                    type="single"
                    value={filterNodeId ?? "any"}
                    onValueChange={(value) => (filterNodeId = value === "any" ? null : value)}
                  >
                    <Select.Trigger size="sm" class="w-full text-[12px]">
                      <span>
                        {filterNodeId === null
                          ? m.shell_tab_all()
                          : (nodeOptions.find((option) => option.id === filterNodeId)?.name ??
                            filterNodeId)}
                      </span>
                    </Select.Trigger>
                    <Select.Content>
                      <Select.Item value="any" label={m.shell_tab_all()}>
                        {m.shell_tab_all()}
                      </Select.Item>
                      {#each nodeOptions as option (option.id)}
                        <Select.Item value={option.id} label={option.name}>
                          {option.name}
                        </Select.Item>
                      {/each}
                    </Select.Content>
                  </Select.Root>
                </label>
              {/if}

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

    {#if currentProjectId !== null}
      <div
        class="mt-1.5 flex items-center gap-0.5"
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
              "flex-1 rounded-md px-1.5 py-0.5 text-[11px] font-semibold transition-colors select-none",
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
    class="scrollbar-thin flex min-h-0 flex-1 flex-col overflow-y-auto p-1.5"
    role={currentProjectId === null ? undefined : "tabpanel"}
    aria-labelledby={currentProjectId === null ? undefined : `sidebar-tab-${activeTab}`}
  >
    {#if currentProjectId === null}
      {#if entries.length === 0 && sync.projectsLoading}
        <div class="text-muted-foreground flex items-center justify-center gap-2 p-3 text-[12px]">
          <LoaderCircleIcon class="size-3.5 animate-spin" />
          {m.common_loading()}
        </div>
      {:else if filteredProjectRows.length === 0}
        <div class="text-muted-foreground p-3 text-center text-[12px]">
          {searchQuery ? m.shell_no_matching_results() : m.shell_no_projects_yet()}
        </div>
      {:else}
        <div class="flex flex-col gap-0.5">
          {#each filteredProjectRows as row (row.projectId)}
            <ProjectRow {row} {onNavigate} />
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

      {#if workspaceFilterAvailable}
        <button
          type="button"
          class={cn(
            "mb-2 flex h-6 w-full items-center gap-1.5 rounded-md border px-2 text-[10px] font-semibold transition-colors select-none",
            workspaceOnly
              ? "border-signal/40 bg-selection text-foreground"
              : "border-border text-muted-foreground hover:bg-accent/50 hover:text-foreground",
          )}
          aria-pressed={workspaceOnly}
          aria-label={m.shell_workspace_only()}
          title={m.shell_workspace_only_hint()}
          onclick={() => (workspaceOnly = !workspaceOnly)}
        >
          <FolderGit2Icon class="size-3 shrink-0" />
          <span class="truncate">{m.shell_workspace_only()}</span>
          <span class="ml-auto min-w-0 truncate text-[9px] font-normal opacity-80">
            {currentWorkspaceLabel}
          </span>
        </button>
      {/if}

      {#if rows.length === 0}
        {#if sync.sessionsLoading && projectSessions.length === 0}
          <div class="text-muted-foreground flex items-center justify-center gap-2 p-3 text-[12px]">
            <LoaderCircleIcon class="size-3.5 animate-spin" />
            {m.common_loading()}
          </div>
        {:else}
          <div class="flex flex-col items-center gap-2 p-3 text-center">
            <p class="text-muted-foreground text-[12px]">
              {searchQuery || filterCount > 0 || workspaceOnly
                ? m.shell_no_matching_results()
                : m.workbench_no_sessions()}
            </p>
            {#if searchQuery === "" && filterCount === 0 && !workspaceOnly}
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
                showNode={showSessionNode}
                showBranch={showSessionBranch}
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

      {#if otherProjectRows.length > 0}
        <div class="border-border mt-2 border-t pt-2">
          <div
            class="text-muted-foreground px-1 pb-1 text-[10px] font-semibold tracking-wide uppercase"
          >
            {m.shell_other_projects()}
          </div>
          <div class="flex flex-col gap-0.5">
            {#each otherProjectRows as row (row.projectId)}
              <ProjectRow {row} {onNavigate} />
            {/each}
          </div>
        </div>
      {/if}
    {/if}
  </div>
</div>
