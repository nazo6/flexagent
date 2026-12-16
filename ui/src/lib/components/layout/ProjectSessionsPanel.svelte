<script lang="ts">
  import { untrack } from "svelte";
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import * as Select from "#lib/components/ui/select/index.ts";
  import SidebarArchiveMenu from "./SidebarArchiveMenu.svelte";
  import SidebarSessionRow from "./SidebarSessionRow.svelte";
  import SidebarToolsMenu from "./SidebarToolsMenu.svelte";
  import SidebarWorkspacePicker from "./SidebarWorkspacePicker.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sessionNeedsAttention, shortId } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import type { SidebarArchiveState } from "#lib/workbench/session-sections.ts";
  import { buildSessionRows, groupSessionSections } from "#lib/workbench/session-sections.ts";
  import {
    loadNestForks,
    loadSidebarArchive,
    saveNestForks,
    saveSidebarArchive,
  } from "#lib/workbench/sidebar-prefs.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { workspaceWorkbenchKey, type WorkbenchContext } from "#lib/workbench/types.ts";
  import type { WorkspaceEntry } from "#lib/workbench/workspaces.ts";
  import { cn } from "#lib/utils.ts";
  import FilterIcon from "@lucide/svelte/icons/filter";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SlidersHorizontalIcon from "@lucide/svelte/icons/sliders-horizontal";

  interface Props {
    projectId: string | null;
    projectName: string | null;
    entries: WorkspaceEntry[];
    current: WorkbenchContext | null;
    onNavigate?: () => void;
  }

  let { projectId, projectName, entries, current, onNavigate }: Props = $props();

  const SECTION_CLASS =
    "text-muted-foreground flex items-center gap-1.5 px-1.5 pt-2 pb-1 text-[10px] font-bold tracking-wide uppercase";
  const COUNT_CLASS = "text-muted-foreground/80 font-semibold tabular-nums";

  let searchQuery = $state("");
  let activeTab = $state<SidebarArchiveState>(loadSidebarArchive());
  let filterOpen = $state(false);
  let filterNodeId = $state<string | null>(null);
  let filterAgentId = $state<string | null>(null);
  let filterStatus = $state<string | null>(null);
  let workspaceOnly = $state(false);
  let nestForks = $state(loadNestForks());

  const projectEntries = $derived(
    projectId === null ? [] : entries.filter((entry) => entry.projectId === projectId),
  );

  /** The active canvas workspace, only when it belongs to the displayed project. */
  const currentKey = $derived.by(() => {
    const context = current;
    if (context === null || projectId === null) return null;
    const key = workspaceWorkbenchKey(context.nodeId, context.localPath);
    const entry = entries.find((candidate) => candidate.key === key);
    return entry?.projectId === projectId ? key : null;
  });

  const projectSessions = $derived.by(() => {
    if (projectId === null) return [];
    return sync.sessions
      .filter((session) => session.project_id === projectId)
      .toSorted(
        (a, b) =>
          (b.pinned_at !== null ? 1 : 0) - (a.pinned_at !== null ? 1 : 0) ||
          b.updated_at - a.updated_at,
      );
  });

  const nodeOptions = $derived.by(() => {
    const ids = new Set<string>();
    for (const entry of projectEntries) ids.add(entry.nodeId);
    for (const session of projectSessions) ids.add(session.node_id);
    return [...ids]
      .map((id) => ({
        id,
        name: sync.nodes.find((node) => node.node_id === id)?.name ?? shortId(id),
      }))
      .toSorted((a, b) => a.name.localeCompare(b.name));
  });

  const agentOptions = $derived(
    [...new Set(projectSessions.map((session) => session.agent_id))].toSorted(),
  );

  const filterCount = $derived(
    (filterNodeId !== null ? 1 : 0) +
      (filterAgentId !== null ? 1 : 0) +
      (filterStatus !== null ? 1 : 0),
  );

  const filtering = $derived(
    searchQuery.trim() !== "" ||
      filterNodeId !== null ||
      filterAgentId !== null ||
      filterStatus !== null ||
      workspaceOnly,
  );

  const filteredSessions = $derived.by(() => {
    const needle = searchQuery.trim().toLowerCase();
    return projectSessions.filter((session) => {
      if (workspaceOnly && currentKey !== null) {
        if (workspaceWorkbenchKey(session.node_id, session.local_path) !== currentKey) return false;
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

  const rows = $derived(buildSessionRows(filteredSessions, nestForks));
  const sections = $derived(
    groupSessionSections(rows, (session) =>
      sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id)),
    ),
  );
  const activeSessionId = $derived(workbench.chatSessionId);

  const canLoadOlder = $derived(
    projectId !== null && !filtering && sync.hasMoreSessions(projectId),
  );
  const loadingMore = $derived(projectId !== null && sync.sessionsLoadingMore(projectId));

  // Switching projects starts from a clean filter set for that project scope.
  let appliedProject: string | null | undefined;
  $effect(() => {
    const id = projectId;
    if (appliedProject === undefined) {
      appliedProject = id;
      return;
    }
    if (appliedProject === id) return;
    appliedProject = id;
    searchQuery = "";
    filterNodeId = null;
    filterAgentId = null;
    filterStatus = null;
    workspaceOnly = false;
  });

  $effect(() => {
    if (currentKey === null && workspaceOnly) workspaceOnly = false;
  });

  // A project chosen from the project menu may have no loaded page yet. Load
  // its first page once authenticated so its session list is not empty.
  let autoLoadedProject: string | null = null;
  $effect(() => {
    const id = projectId;
    const authenticated = sync.connection.authenticated;
    const loading = sync.sessionsLoading;
    const loadingMore = id === null ? false : sync.sessionsLoadingMore(id);
    if (id === null || !authenticated) return;
    untrack(() => {
      if (loading || loadingMore || autoLoadedProject === id) return;
      if (sync.hasLoadedProjectSessions(id)) {
        autoLoadedProject = id;
        return;
      }
      autoLoadedProject = id;
      void sync.loadMoreSessions(id);
    });
  });

  function resetFilters(): void {
    filterNodeId = null;
    filterAgentId = null;
    filterStatus = null;
  }

  function selectTab(tab: SidebarArchiveState): void {
    activeTab = tab;
    saveSidebarArchive(tab);
  }

  function startSession(): void {
    sessionLauncher.launch(
      currentKey !== null && current !== null
        ? { project: projectId ?? undefined, node: current.nodeId, path: current.localPath }
        : { project: projectId ?? undefined },
    );
    onNavigate?.();
  }

  function loadOlder(): void {
    if (projectId !== null) void sync.loadMoreSessions(projectId);
  }
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="flex shrink-0 items-center gap-1.5 px-2 pt-2 pb-1.5">
    <div class="relative flex min-w-0 flex-1 items-center">
      <SearchIcon class="text-muted-foreground pointer-events-none absolute left-2 size-3.5" />
      <input
        type="text"
        bind:value={searchQuery}
        placeholder={m.shell_search_project_sessions()}
        aria-label={m.shell_search_project_sessions()}
        class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-7 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
      />
    </div>

    {#if projectId !== null}
      <Popover.Root bind:open={filterOpen}>
        <Popover.Trigger>
          {#snippet child({ props })}
            <button
              {...props}
              type="button"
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
            </button>
          {/snippet}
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

    <button
      type="button"
      class="text-muted-foreground hover:bg-accent/50 hover:text-foreground border-border bg-chip/70 flex size-7 shrink-0 items-center justify-center rounded-md border transition-colors"
      title={m.shell_new_session()}
      aria-label={m.shell_new_session()}
      onclick={startSession}
    >
      <PlusIcon class="size-3.5" />
    </button>

    {#if currentKey !== null}
      <SidebarToolsMenu />
    {/if}
  </div>

  <div class="flex shrink-0 items-center gap-1.5 border-b border-border px-2 pb-2">
    <SidebarWorkspacePicker
      {projectId}
      {projectName}
      entries={projectEntries}
      {current}
      {onNavigate}
    />
    <button
      type="button"
      aria-pressed={workspaceOnly}
      aria-label={m.shell_workspace_only()}
      title={currentKey === null ? m.shell_only_unavailable() : m.shell_only_short_hint()}
      disabled={currentKey === null}
      class={cn(
        "border-border bg-chip/70 inline-flex h-7 shrink-0 items-center gap-1 rounded-md border px-1.5 text-[9.5px] font-semibold transition-colors disabled:cursor-default disabled:opacity-40",
        workspaceOnly
          ? "border-signal/40 bg-selection text-foreground"
          : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
      )}
      onclick={() => {
        if (currentKey !== null) workspaceOnly = !workspaceOnly;
      }}
    >
      <FilterIcon class={cn("size-3 shrink-0", workspaceOnly && "text-signal")} />
      <span>{m.shell_only_short()}</span>
    </button>
  </div>

  <div class="scrollbar-thin flex min-h-0 flex-1 flex-col overflow-y-auto p-1.5">
    {#if projectId === null}
      <div class="flex flex-col items-center gap-2 p-4 text-center">
        <p class="text-muted-foreground text-[12px]">{m.shell_no_projects_yet()}</p>
        <a
          href="/projects"
          onclick={onNavigate}
          class="text-primary/80 hover:text-primary text-[11px] hover:underline"
        >
          {m.shell_manage_projects()}
        </a>
      </div>
    {:else if (sync.sessionsLoading || loadingMore) && projectSessions.length === 0}
      <div class="text-muted-foreground flex items-center justify-center gap-2 p-3 text-[12px]">
        <LoaderCircleIcon class="size-3.5 animate-spin" />
        {m.common_loading()}
      </div>
    {:else}
      {#if sections.needsYou.length > 0}
        <div class={SECTION_CLASS}>
          <span>{m.shell_needs_you()}</span>
          <span class={COUNT_CLASS}>{sections.needsYou.length}</span>
        </div>
        <ul class="flex list-none flex-col gap-0.5 p-0">
          {#each sections.needsYou as row (row.session.session_id)}
            <li style={row.depth > 0 ? `margin-left: ${row.depth * 0.75}rem` : undefined}>
              <SidebarSessionRow
                session={row.session}
                active={activeSessionId === row.session.session_id}
                forked={row.depth > 0}
                showWorkspace
                {onNavigate}
              />
            </li>
          {/each}
        </ul>
      {/if}

      {#if sections.running.length > 0}
        <div class={SECTION_CLASS}>
          <span>{m.status_running()}</span>
          <span class={COUNT_CLASS}>{sections.running.length}</span>
        </div>
        <ul class="flex list-none flex-col gap-0.5 p-0">
          {#each sections.running as row (row.session.session_id)}
            <li style={row.depth > 0 ? `margin-left: ${row.depth * 0.75}rem` : undefined}>
              <SidebarSessionRow
                session={row.session}
                active={activeSessionId === row.session.session_id}
                forked={row.depth > 0}
                showWorkspace
                {onNavigate}
              />
            </li>
          {/each}
        </ul>
      {/if}

      <div class={cn(SECTION_CLASS, "justify-between")}>
        <span class="flex items-center gap-1.5">
          <span>{m.workbench_sessions()}</span>
          {#if sections.recent.length > 0}
            <span class={COUNT_CLASS}>{sections.recent.length}</span>
          {/if}
        </span>
        <SidebarArchiveMenu value={activeTab} onchange={selectTab} />
      </div>

      {#if rows.length === 0}
        <div class="flex flex-col items-center gap-2 p-3 text-center">
          <p class="text-muted-foreground text-[12px]">
            {filtering ? m.shell_no_matching_results() : m.shell_no_sessions()}
          </p>
          {#if !filtering}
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
      {:else}
        {#if sections.recent.length > 0}
          <ul class="flex list-none flex-col gap-0.5 p-0">
            {#each sections.recent as row (row.session.session_id)}
              <li style={row.depth > 0 ? `margin-left: ${row.depth * 0.75}rem` : undefined}>
                <SidebarSessionRow
                  session={row.session}
                  active={activeSessionId === row.session.session_id}
                  forked={row.depth > 0}
                  showWorkspace
                  {onNavigate}
                />
              </li>
            {/each}
          </ul>
        {/if}
        {#if canLoadOlder && projectId !== null}
          <button
            type="button"
            class="text-muted-foreground hover:text-foreground hover:bg-accent mt-1 flex items-center gap-1.5 self-start rounded-md px-2 py-1 text-[11px] select-none disabled:opacity-60"
            disabled={loadingMore}
            onclick={loadOlder}
          >
            {#if loadingMore}
              <LoaderCircleIcon class="size-3 animate-spin" />
            {/if}
            {m.shell_load_more()}
          </button>
        {/if}
      {/if}
    {/if}
  </div>
</div>
