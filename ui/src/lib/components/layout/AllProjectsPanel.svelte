<script lang="ts">
  import { untrack } from "svelte";
  import SidebarArchiveMenu from "./SidebarArchiveMenu.svelte";
  import SidebarSessionRow from "./SidebarSessionRow.svelte";
  import { m } from "#lib/paraglide/messages.js";
  import { sessionNeedsAttention } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { sessionLauncher } from "#lib/stores/session-launcher.svelte.ts";
  import type { SidebarArchiveState } from "#lib/workbench/session-sections.ts";
  import { buildSessionRows, groupSessionSections } from "#lib/workbench/session-sections.ts";
  import { loadSidebarArchive, saveSidebarArchive } from "#lib/workbench/sidebar-prefs.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  const SECTION_CLASS =
    "text-muted-foreground flex items-center gap-1.5 px-1.5 pt-2 pb-1 text-[10px] font-bold tracking-wide uppercase";
  const COUNT_CLASS = "text-muted-foreground/80 font-semibold tabular-nums";

  let searchQuery = $state("");
  let debouncedQuery = $state("");
  let activeTab = $state<SidebarArchiveState>(loadSidebarArchive());
  let projectFilterId = $state<string | null>(null);

  $effect(() => {
    const next = searchQuery.trim();
    if (next === debouncedQuery) return;
    const timer = setTimeout(() => {
      debouncedQuery = next;
    }, 180);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (!sync.connection.authenticated) return;
    const archiveState = activeTab;
    const query = debouncedQuery;
    // Refresh when live membership / organization changes as well.
    const revision = sync.sidebarRevision;
    const organization = sync.organizationSeq;
    void revision;
    void organization;
    untrack(() => {
      void sync.refreshSidebar({
        archiveState,
        query: query === "" ? undefined : query,
      });
    });
  });

  const projectChips = $derived.by(() => {
    const byId = new Map<string, string>();
    for (const project of sync.projects) byId.set(project.project_id, project.name);
    for (const session of sync.sidebarSessions) {
      if (!byId.has(session.project_id)) byId.set(session.project_id, session.project_id);
    }
    return [...byId.entries()]
      .map(([id, name]) => ({ id, name }))
      .toSorted((a, b) => a.name.localeCompare(b.name));
  });

  $effect(() => {
    if (
      projectFilterId !== null &&
      sync.projects.length > 0 &&
      !projectChips.some((chip) => chip.id === projectFilterId)
    ) {
      projectFilterId = null;
    }
  });

  const visibleSessions = $derived(
    projectFilterId === null
      ? sync.sidebarSessions
      : sync.sidebarSessions.filter((session) => session.project_id === projectFilterId),
  );
  const rows = $derived(buildSessionRows(visibleSessions, false));
  const sections = $derived(
    groupSessionSections(rows, (session) =>
      sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id)),
    ),
  );
  const activeSessionId = $derived(workbench.chatSessionId);
  const loadingInitial = $derived(sync.sidebarLoading && sync.sidebarSessions.length === 0);
  const loadingMore = $derived(sync.sidebarLoading && sync.sidebarSessions.length > 0);

  function selectTab(tab: SidebarArchiveState): void {
    activeTab = tab;
    saveSidebarArchive(tab);
  }

  function startSession(): void {
    sessionLauncher.launch(projectFilterId === null ? {} : { project: projectFilterId });
    onNavigate?.();
  }

  function retry(): void {
    if (!sync.connection.authenticated) return;
    void sync.refreshSidebar({
      archiveState: activeTab,
      query: debouncedQuery === "" ? undefined : debouncedQuery,
    });
  }

  function loadMore(): void {
    void sync.loadMoreSidebarPage();
  }
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="flex shrink-0 items-center gap-1.5 px-2 pt-2 pb-1.5">
    <div class="relative flex min-w-0 flex-1 items-center">
      <SearchIcon class="text-muted-foreground pointer-events-none absolute left-2 size-3.5" />
      <input
        type="text"
        bind:value={searchQuery}
        placeholder={m.shell_all_sessions_search()}
        aria-label={m.shell_all_sessions_search()}
        class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-7 w-full rounded-md border border-border pr-2 pl-7 text-[12px] outline-none focus-visible:ring-2"
      />
    </div>
    <button
      type="button"
      class="text-muted-foreground hover:bg-accent/50 hover:text-foreground border-border bg-chip/70 flex size-7 shrink-0 items-center justify-center rounded-md border transition-colors"
      title={m.shell_new_session()}
      aria-label={m.shell_new_session()}
      onclick={startSession}
    >
      <PlusIcon class="size-3.5" />
    </button>
  </div>

  <div class="flex shrink-0 flex-wrap items-center gap-1 px-2 pb-2">
    <button
      type="button"
      aria-pressed={projectFilterId === null}
      class={cn(
        "rounded-md border px-1.5 py-0.5 text-[10px] font-semibold transition-colors",
        projectFilterId === null
          ? "border-foreground bg-foreground text-background"
          : "border-border bg-chip/70 text-muted-foreground hover:bg-accent/50 hover:text-foreground",
      )}
      onclick={() => (projectFilterId = null)}
    >
      {m.shell_tab_all()}
    </button>
    {#each projectChips as chip (chip.id)}
      <button
        type="button"
        aria-pressed={projectFilterId === chip.id}
        class={cn(
          "max-w-[9rem] truncate rounded-md border px-1.5 py-0.5 text-[10px] font-semibold transition-colors",
          projectFilterId === chip.id
            ? "border-foreground bg-foreground text-background"
            : "border-border bg-chip/70 text-muted-foreground hover:bg-accent/50 hover:text-foreground",
        )}
        title={chip.name}
        onclick={() => (projectFilterId = chip.id)}
      >
        {chip.name}
      </button>
    {/each}
  </div>

  <div class="scrollbar-thin flex min-h-0 flex-1 flex-col overflow-y-auto p-1.5">
    {#if sync.sidebarError !== null}
      <div
        class="border-danger/30 bg-danger-soft/40 text-danger mb-1.5 flex flex-wrap items-center gap-2 rounded-md border px-2 py-1.5 text-[11px]"
        role="alert"
      >
        <span class="min-w-0 flex-1">{m.common_load_failed()}</span>
        <button
          type="button"
          class="hover:bg-danger-soft rounded border border-danger/30 px-1.5 py-0.5 text-[10px] font-semibold"
          onclick={retry}
        >
          {m.common_retry()}
        </button>
      </div>
    {/if}

    {#if loadingInitial}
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
            <li>
              <SidebarSessionRow
                session={row.session}
                active={activeSessionId === row.session.session_id}
                showProject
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
            <li>
              <SidebarSessionRow
                session={row.session}
                active={activeSessionId === row.session.session_id}
                showProject
                showWorkspace
                {onNavigate}
              />
            </li>
          {/each}
        </ul>
      {/if}

      <div class={cn(SECTION_CLASS, "justify-between")}>
        <span class="flex items-center gap-1.5">
          <span>{m.shell_recent()}</span>
          {#if sections.recent.length > 0}
            <span class={COUNT_CLASS}>{sections.recent.length}</span>
          {/if}
        </span>
        <SidebarArchiveMenu value={activeTab} onchange={selectTab} />
      </div>

      {#if rows.length === 0}
        <div class="flex flex-col items-center gap-2 p-3 text-center">
          <p class="text-muted-foreground text-[12px]">
            {searchQuery.trim() !== "" || projectFilterId !== null
              ? m.shell_no_matching_results()
              : m.shell_no_sessions()}
          </p>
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
        </div>
      {:else}
        {#if sections.recent.length > 0}
          <ul class="flex list-none flex-col gap-0.5 p-0">
            {#each sections.recent as row (row.session.session_id)}
              <li>
                <SidebarSessionRow
                  session={row.session}
                  active={activeSessionId === row.session.session_id}
                  showProject
                  showWorkspace
                  {onNavigate}
                />
              </li>
            {/each}
          </ul>
        {/if}
        {#if sync.sidebarHasMorePage()}
          <button
            type="button"
            class="text-muted-foreground hover:text-foreground hover:bg-accent mt-1 flex items-center gap-1.5 self-start rounded-md px-2 py-1 text-[11px] select-none disabled:opacity-60"
            disabled={loadingMore}
            onclick={loadMore}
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
