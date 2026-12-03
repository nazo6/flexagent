<script lang="ts">
  import { page } from "$app/state";
  import { onDestroy } from "svelte";
  import { Badge } from "#lib/components/ui/badge/index.ts";
  import * as Tooltip from "#lib/components/ui/tooltip/index.ts";
  import { formatRelativeTimeCompact } from "#lib/format.ts";
  import { getNodeAvailability } from "#lib/node-status.ts";
  import {
    isWaitingSessionStatus,
    sessionAttentionBadgeLabel,
    sessionNeedsAttention,
    sessionStatusLabel,
  } from "#lib/session-status.ts";
  import { sync } from "#lib/stores/app.svelte.ts";
  import { toast } from "svelte-sonner";
  import { motion } from "#lib/motion.svelte.ts";
  import { cn } from "#lib/utils.ts";
  import { m } from "#lib/paraglide/messages.js";
  import { flip } from "svelte/animate";
  import { slide } from "svelte/transition";
  import BrandIcon from "#lib/components/BrandIcon.svelte";
  import ConnectionMenu from "#lib/components/ConnectionMenu.svelte";
  import * as Popover from "#lib/components/ui/popover/index.ts";
  import * as Select from "#lib/components/ui/select/index.ts";
  import { Button } from "#lib/components/ui/button/index.ts";
  import ProblemBadge from "#lib/components/ProblemBadge.svelte";
  import SessionActionsMenu from "#lib/components/session/SessionActionsMenu.svelte";
  import type { SessionSummary } from "#lib/generated/bindings.ts";
  import { layoutState } from "#lib/stores/layout.svelte.ts";
  import { workspaceRoute } from "#lib/workbench/route.ts";
  import { workbench } from "#lib/workbench/store.svelte.ts";
  import type { WorkbenchSidebarPanelId } from "#lib/workbench/types.ts";
  import SidebarPanelHost from "#lib/components/workbench/SidebarPanelHost.svelte";
  import PanelLeftCloseIcon from "@lucide/svelte/icons/panel-left-close";
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import ArchiveIcon from "@lucide/svelte/icons/archive";
  import ArchiveRestoreIcon from "@lucide/svelte/icons/archive-restore";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import ExternalLinkIcon from "@lucide/svelte/icons/external-link";
  import ChevronRightIcon from "@lucide/svelte/icons/chevron-right";
  import FolderGit2Icon from "@lucide/svelte/icons/folder-git-2";
  import FolderIcon from "@lucide/svelte/icons/folder";
  import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
  import FileCodeIcon from "@lucide/svelte/icons/file-code";
  import GitBranchIcon from "@lucide/svelte/icons/git-branch";
  import GitForkIcon from "@lucide/svelte/icons/git-fork";
  import HistoryIcon from "@lucide/svelte/icons/history";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PinIcon from "@lucide/svelte/icons/pin";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import SlidersHorizontalIcon from "@lucide/svelte/icons/sliders-horizontal";
  import LayoutListIcon from "@lucide/svelte/icons/layout-list";
  import CheckIcon from "@lucide/svelte/icons/check";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";
  import XIcon from "@lucide/svelte/icons/x";

  interface Props {
    onNavigate?: () => void;
  }

  let { onNavigate }: Props = $props();

  type SidebarTab = "active" | "archived" | "all";

  /**
   * Projects the user collapsed are remembered per device. The sidebar is the
   * only place that knows about them, so the state stays local instead of
   * travelling to the node or the hub.
   */
  const COLLAPSED_PROJECTS_KEY = "fxg:sidebar_collapsed_projects";
  /** Selected tab is per device; a fresh session opens on `Active`. */
  const TAB_KEY = "fxg:sidebar_tab";
  /** Grouping mode and fork nesting are per device. */
  const VIEW_KEY = "fxg:sidebar_view";

  type ViewMode = "project" | "worktree" | "time";

  function loadView(): { mode: ViewMode; nestForks: boolean } {
    if (typeof localStorage === "undefined") return { mode: "project", nestForks: false };
    try {
      const raw: unknown = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "null");
      if (raw === null || typeof raw !== "object") return { mode: "project", nestForks: false };
      const value = raw as { mode?: unknown; nestForks?: unknown };
      const mode = value.mode === "worktree" || value.mode === "time" ? value.mode : "project";
      return { mode, nestForks: value.nestForks === true };
    } catch {
      return { mode: "project", nestForks: false };
    }
  }

  function saveView(mode: ViewMode, nestForksEnabled: boolean): void {
    if (typeof localStorage === "undefined") return;
    try {
      localStorage.setItem(VIEW_KEY, JSON.stringify({ mode, nestForks: nestForksEnabled }));
    } catch {
      /* storage may be full or disabled */
    }
  }
  /** Rows per project shown by the `Archived` / `All` tabs before "show more". */
  const PER_PROJECT_PREVIEW = 5;
  /** Upper bound of the `Active` tab (it expands every active session). */
  const ACTIVE_TAB_LIMIT = 200;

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

  const initialView = loadView();

  let searchQuery = $state("");
  let activeTab = $state<SidebarTab>(loadTab());
  let viewMode = $state<ViewMode>(initialView.mode);
  let nestForks = $state(initialView.nestForks);

  /** The workbench sidebar panels only apply on workspace-bearing routes. */
  const workbenchRoute = $derived(
    page.route.id === "/sessions/[id]" || page.route.id === "/workspaces/[node_id]/[path_key]",
  );
  const showWorkbenchPanels = $derived(workbenchRoute && workbench.context !== null);
  const sidebarPanel: WorkbenchSidebarPanelId = $derived(
    showWorkbenchPanels ? workbench.sidebarPanel : "workspaces",
  );
  const SIDEBAR_PANELS: {
    id: WorkbenchSidebarPanelId;
    label: () => string;
    icon: typeof FolderGit2Icon;
  }[] = [
    { id: "workspaces", label: () => m.workbench_panel_workspaces(), icon: FolderGit2Icon },
    { id: "files", label: () => m.workbench_panel_files(), icon: FolderTreeIcon },
    { id: "changes", label: () => m.workbench_panel_changes(), icon: FileCodeIcon },
    { id: "code-search", label: () => m.workbench_panel_search(), icon: SearchIcon },
  ];
  let viewOpen = $state(false);
  let filterOpen = $state(false);
  let filterNodeId = $state<string | null>(null);
  let filterAgentId = $state<string | null>(null);
  let filterStatus = $state<string | null>(null);
  let attentionOnly = $state(false);
  let brand = $state<ReturnType<typeof BrandIcon> | null>(null);

  function loadCollapsedProjects(): Record<string, boolean> {
    if (typeof localStorage === "undefined") return {};
    try {
      const stored: unknown = JSON.parse(localStorage.getItem(COLLAPSED_PROJECTS_KEY) ?? "[]");
      if (!Array.isArray(stored)) return {};
      const collapsed: Record<string, boolean> = {};
      for (const projectId of stored) {
        if (typeof projectId === "string") collapsed[projectId] = true;
      }
      return collapsed;
    } catch {
      // Storage may be disabled or hold an old shape; start expanded.
      return {};
    }
  }

  let collapsedProjects = $state<Record<string, boolean>>(loadCollapsedProjects());

  function saveCollapsedProjects(): void {
    if (typeof localStorage === "undefined") return;
    try {
      const collapsed = Object.keys(collapsedProjects).filter(
        (projectId) => collapsedProjects[projectId],
      );
      localStorage.setItem(COLLAPSED_PROJECTS_KEY, JSON.stringify(collapsed));
    } catch {
      // Ignore quota/storage errors; collapsing still works for this render.
    }
  }

  const currentPath = $derived(page.url.pathname);
  const activeSessionId = $derived(
    currentPath.startsWith("/sessions/") ? currentPath.replace("/sessions/", "") : null,
  );

  /** Collapse state is keyed by group (`project:` / `worktree:` / `time:`). */
  function toggleGroup(key: string) {
    collapsedProjects[key] = !collapsedProjects[key];
    saveCollapsedProjects();
  }

  /** The navigation strip stays compact, so every destination keeps a short label. */
  function navItemClass(active: boolean): string {
    return cn(
      "flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-md px-0 py-1 text-[11px] leading-tight font-medium transition-colors",
      active
        ? "bg-selection text-foreground ring-1 ring-signal/40 ring-inset"
        : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
    );
  }

  function isGroupCollapsed(key: string): boolean {
    // A search narrows the list to matches; hiding them behind a collapsed
    // group would look like no results.
    if (searchQuery.trim() !== "") return false;
    return collapsedProjects[key] ?? false;
  }

  /**
   * Loads the sidebar list for the current tab, search and filters.
   *
   * The hub applies them server-side, so results are not limited to the
   * sessions this browser happens to have loaded. `per_project_limit` keeps the
   * `Archived` / `All` tabs to a few rows per project.
   */
  function refreshSidebar(): void {
    // The per-project preview belongs to the Project view: Worktree / Time
    // re-bucket the rows, so a per-project cap would hide sessions behind a
    // "Show N more" affordance those views do not render.
    const perProjectLimit =
      viewMode === "project" && activeTab !== "active" ? PER_PROJECT_PREVIEW : null;
    void sync.refreshSidebar({
      archiveState: activeTab,
      query: searchQuery,
      nodeId: filterNodeId,
      agentId: filterAgentId,
      statuses: filterStatus ? [filterStatus] : [],
      perProjectLimit,
      limit: ACTIVE_TAB_LIMIT,
    });
  }

  // Debounce typing so a burst of keystrokes issues one request.
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    // Read the inputs so the effect re-runs on every change.
    const tab = activeTab;
    const query = searchQuery;
    const nodeId = filterNodeId;
    const agentId = filterAgentId;
    const status = filterStatus;
    // Archive / pin changes move rows between tabs and change the pinned order.
    const organizationRevision = sync.organizationSeq;
    // A new session can join the filtered list; projection-only changes are
    // patched in place instead (see the sync store).
    const sidebarRevision = sync.sidebarRevision;
    void tab;
    void query;
    void nodeId;
    void agentId;
    void status;
    void organizationRevision;
    void sidebarRevision;
    if (searchTimer !== null) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      searchTimer = null;
      refreshSidebar();
    }, 250);
    return () => {
      if (searchTimer !== null) clearTimeout(searchTimer);
    };
  });

  /**
   * Archive / restore with an Undo toast.
   *
   * Archiving unpins server-side, so Undo restores the pin too when the row was
   * pinned before the click.
   */
  async function toggleArchive(session: SessionSummary, wasArchived: boolean): Promise<void> {
    const wasPinned = session.pinned_at !== null;
    try {
      await sync.updateOrganization(session.session_id, {
        archived: !wasArchived,
      });
      toast.success(wasArchived ? m.shell_unarchive_toast() : m.shell_archive_toast(), {
        action: {
          label: m.shell_undo(),
          onClick: () => {
            void sync
              .updateOrganization(session.session_id, {
                archived: wasArchived,
                pinned: wasArchived ? undefined : wasPinned,
              })
              .catch((error) =>
                toast.error(error instanceof Error ? error.message : String(error)),
              );
          },
        },
      });
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }

  function selectTab(tab: SidebarTab): void {
    if (activeTab === tab) return;
    activeTab = tab;
    attentionOnly = false;
    saveTab(tab);
  }

  /** Arrow keys move between the archive tabs (roving tabindex). */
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

  /** Node / agent options come from the loaded projections. */
  const agentOptions = $derived(
    // Derive from the unfiltered list: deriving from `sidebarSessions` would
    // shrink the choices to the current filter, making the others unreachable.
    [...new Set(sync.sessions.map((session) => session.agent_id))].toSorted(),
  );

  const filteredSessions = $derived(sync.sidebarSessions);

  // Sessions needing attention across all projects (waiting sessions stay
  // visible even when archived; errors drop out once this device has seen them).
  // Derived from the unfiltered list so a tab change cannot hide an approval.
  const needsAttentionSessions = $derived(
    sync.sessions
      .filter((session) =>
        sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id)),
      )
      .toSorted((a, b) => b.updated_at - a.updated_at),
  );

  /** One-shot ring when the number of sessions needing attention grows. */
  let attentionPulse = $state(false);
  let lastAttentionCount: number | null = null;
  let attentionPulseTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    const count = needsAttentionSessions.length;
    if (lastAttentionCount === null) {
      lastAttentionCount = count;
      return;
    }
    if (count > lastAttentionCount) {
      attentionPulse = false;
      requestAnimationFrame(() => {
        attentionPulse = true;
      });
      if (attentionPulseTimer !== null) clearTimeout(attentionPulseTimer);
      attentionPulseTimer = setTimeout(() => {
        attentionPulse = false;
        attentionPulseTimer = null;
      }, 700);
    }
    lastAttentionCount = count;
  });

  onDestroy(() => {
    if (attentionPulseTimer !== null) clearTimeout(attentionPulseTimer);
  });

  /**
   * The attention strip is a filter over the session list, not a second copy
   * of it. Typing in the sidebar search leaves the filter so results stay
   * predictable.
   */
  const attentionFilterActive = $derived(
    attentionOnly && needsAttentionSessions.length > 0 && searchQuery.trim() === "",
  );

  /** One row of the sidebar: a session plus its fork nesting depth. */
  interface SidebarRow {
    session: SessionSummary;
    depth: number;
  }

  interface SessionGroup {
    key: string;
    title: string;
    /** Secondary line (branch / date bucket hint), if any */
    subtitle: string | null;
    /** Whether this group can show "N more" from a per-project cursor */
    projectId: string | null;
    /** Worktree groups can open a workspace workbench directly. */
    workspace: { nodeId: string; localPath: string } | null;
    rows: SidebarRow[];
    pendingCount: number;
    runningCount: number;
    /** Whether the group has any session server-side (loaded or not) */
    hasSessions: boolean;
    /** Sessions in this group that the server did not return */
    hiddenCount: number;
  }

  /** Server-side session count of one project in one archive state. */
  function projectTotal(projectId: string, state: "active" | "archived"): number {
    const project = sync.projects.find((p) => p.project_id === projectId);
    if (!project) return 0;
    return (
      (state === "active" ? project.active_session_count : project.archived_session_count) ?? 0
    );
  }

  /**
   * Orders sessions for display: pinned first, then most recently updated.
   *
   * The server already returns them in this order; sorting again keeps the
   * grouping helpers correct for the Worktree / Time views, which re-bucket.
   */
  function compareSessions(a: SessionSummary, b: SessionSummary): number {
    const aPinned = a.pinned_at !== null ? 1 : 0;
    const bPinned = b.pinned_at !== null ? 1 : 0;
    if (aPinned !== bPinned) return bPinned - aPinned;
    return b.updated_at - a.updated_at;
  }

  /**
   * Builds the display rows of one group.
   *
   * Fork nesting is opt-in. A forked session is only indented when its parent is
   * in the same group; otherwise it stays a normal row so it cannot disappear
   * from a filtered or paged list.
   */
  function buildRows(sessions: SessionSummary[], nest: boolean): SidebarRow[] {
    const ordered = sessions.toSorted(compareSessions);
    if (!nest) return ordered.map((session) => ({ session, depth: 0 }));

    const byId = new Map(ordered.map((session) => [session.session_id, session]));
    const children = new Map<string, SessionSummary[]>();
    const roots: SessionSummary[] = [];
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
    const walk = (session: SessionSummary, depth: number) => {
      if (visited.has(session.session_id) || depth > 8) return;
      visited.add(session.session_id);
      rows.push({ session, depth });
      for (const child of children.get(session.session_id) ?? []) walk(child, depth + 1);
    };
    for (const root of roots) walk(root, 0);
    // A cycle or an over-deep chain must not drop sessions.
    for (const session of ordered) {
      if (!visited.has(session.session_id)) walk(session, 0);
    }
    return rows;
  }

  function countsOf(sessions: SessionSummary[]) {
    return {
      pendingCount: sessions.filter((s) => isWaitingSessionStatus(s.status)).length,
      runningCount: sessions.filter((s) => s.status === "running").length,
    };
  }

  /**
   * Time buckets: Pinned, Today, Yesterday, Last 7 days, Older.
   *
   * Buckets are computed once per render from the current clock; a session
   * moves between them only when the list refreshes, which is enough for a
   * sidebar.
   */
  const DAY_MS = 86_400_000;

  type TimeBucket = "pinned" | "today" | "yesterday" | "last_7_days" | "older";

  function timeBucketOf(session: SessionSummary, now: number): TimeBucket {
    if (session.pinned_at !== null) return "pinned";
    const startOfToday = new Date(now).setHours(0, 0, 0, 0);
    if (session.updated_at >= startOfToday) return "today";
    if (session.updated_at >= startOfToday - DAY_MS) return "yesterday";
    if (session.updated_at >= now - 7 * DAY_MS) return "last_7_days";
    return "older";
  }

  const SESSION_GROUPS = $derived.by((): SessionGroup[] => {
    const sessions = filteredSessions;
    const projectName = (projectId: string) =>
      sync.projects.find((p) => p.project_id === projectId)?.name ?? projectId;
    const filtering = searchQuery.trim() !== "" || filterCount > 0;

    if (viewMode === "time") {
      const now = Date.now();
      const order: TimeBucket[] = ["pinned", "today", "yesterday", "last_7_days", "older"];
      const labels: Record<TimeBucket, string> = {
        pinned: m.shell_bucket_pinned(),
        today: m.shell_bucket_today(),
        yesterday: m.shell_bucket_yesterday(),
        last_7_days: m.shell_bucket_last_7_days(),
        older: m.shell_bucket_older(),
      };
      const buckets = new Map<TimeBucket, SessionSummary[]>();
      for (const session of sessions) {
        const bucket = timeBucketOf(session, now);
        const list = buckets.get(bucket) ?? [];
        list.push(session);
        buckets.set(bucket, list);
      }
      return order
        .filter((bucket) => (buckets.get(bucket)?.length ?? 0) > 0)
        .map((bucket) => {
          const list = buckets.get(bucket) ?? [];
          return {
            key: `time:${bucket}`,
            title: labels[bucket],
            subtitle: null,
            projectId: null,
            workspace: null,
            rows: buildRows(list, nestForks),
            ...countsOf(list),
            hasSessions: true,
            hiddenCount: 0,
          };
        });
    }

    // Project / Worktree: group by a key, then show a header per key.
    const groups = new Map<
      string,
      {
        title: string;
        subtitle: string | null;
        projectId: string;
        nodeId?: string;
        localPath?: string;
      }
    >();
    const members = new Map<string, SessionSummary[]>();

    if (viewMode === "project") {
      for (const project of sync.projects) {
        const key = `project:${project.project_id}`;
        groups.set(key, {
          title: project.name,
          subtitle: null,
          projectId: project.project_id,
        });
      }
      for (const session of sessions) {
        const key = `project:${session.project_id}`;
        if (!groups.has(key)) {
          groups.set(key, {
            title: projectName(session.project_id),
            subtitle: null,
            projectId: session.project_id,
          });
        }
      }
    } else {
      // Bindings first so a worktree with no sessions is still a workspace row.
      for (const project of sync.projects) {
        for (const binding of project.bindings) {
          const key = `worktree:${project.project_id}:${binding.node_id}:${binding.local_path}`;
          if (groups.has(key)) continue;
          const branch = binding.git_branch ?? binding.local_path;
          groups.set(key, {
            title: binding.is_worktree ? branch : project.name,
            subtitle: binding.is_worktree ? project.name : branch,
            projectId: project.project_id,
            nodeId: binding.node_id,
            localPath: binding.local_path,
          });
        }
      }
      for (const session of sessions) {
        const key = `worktree:${session.project_id}:${session.node_id}:${session.local_path}`;
        if (!groups.has(key)) {
          const project = projectName(session.project_id);
          const branch = session.git_branch ?? session.local_path;
          // A main checkout is named by its project; a worktree by its branch,
          // with the project as the secondary line.
          groups.set(key, {
            title: session.is_worktree ? branch : project,
            subtitle: session.is_worktree ? project : branch,
            projectId: session.project_id,
            nodeId: session.node_id,
            localPath: session.local_path,
          });
        }
      }
    }

    for (const [key, group] of groups) {
      const list = sessions.filter((session) => {
        const sessionKey =
          viewMode === "project"
            ? `project:${session.project_id}`
            : `worktree:${session.project_id}:${session.node_id}:${session.local_path}`;
        return sessionKey === key;
      });
      const total =
        viewMode === "project"
          ? activeTab === "all"
            ? projectTotal(group.projectId, "active") + projectTotal(group.projectId, "archived")
            : projectTotal(group.projectId, activeTab === "archived" ? "archived" : "active")
          : list.length;
      // A registered project without sessions stays visible on `Active` so it
      // can offer "Start a session". Narrowed lists drop empty groups, and
      // `Archived` hides projects with nothing archived.
      const dropEmpty = filtering && list.length === 0;
      const dropArchivedEmpty =
        activeTab === "archived" &&
        list.length === 0 &&
        (viewMode === "worktree" || (viewMode === "project" && total === 0));
      if (dropEmpty || dropArchivedEmpty) {
        groups.delete(key);
        continue;
      }
      members.set(key, list);
    }

    return [...groups.entries()]
      .map(([key, group]) => {
        const list = members.get(key) ?? [];
        const total =
          viewMode === "project"
            ? activeTab === "all"
              ? projectTotal(group.projectId, "active") + projectTotal(group.projectId, "archived")
              : projectTotal(group.projectId, activeTab === "archived" ? "archived" : "active")
            : list.length;
        const hasSessions =
          viewMode === "project"
            ? (sync.projects.find((p) => p.project_id === group.projectId)?.has_sessions ??
                false) ||
              list.length > 0
            : list.length > 0;
        return {
          key,
          title: group.title,
          subtitle: group.subtitle,
          projectId: group.projectId,
          workspace:
            viewMode === "worktree" && group.nodeId !== undefined && group.localPath !== undefined
              ? { nodeId: group.nodeId, localPath: group.localPath }
              : null,
          rows: buildRows(list, nestForks),
          ...countsOf(list),
          hasSessions,
          // Worktree groups have no per-worktree cursor, so "show more" only
          // applies to the project view.
          hiddenCount: viewMode === "project" ? Math.max(0, total - list.length) : 0,
        } satisfies SessionGroup;
      })
      .toSorted((a, b) => {
        const aLatest = a.rows[0]?.session.updated_at ?? 0;
        const bLatest = b.rows[0]?.session.updated_at ?? 0;
        return bLatest - aLatest;
      });
  });

  /**
   * Suppress the fold transition for the first batch of projects. Without this
   * gate, every expanded project would slide open together on initial load.
   * Later fold toggles animate normally.
   */
  let projectsReady = $state(false);
  let projectsSeen = false;

  $effect(() => {
    if (projectsSeen || SESSION_GROUPS.length === 0) return;
    projectsSeen = true;
    requestAnimationFrame(() => {
      projectsReady = true;
    });
  });

  function getNode(nodeId: string) {
    return sync.nodes.find((n) => n.node_id === nodeId);
  }

  function handleLinkClick() {
    onNavigate?.();
  }

  /**
   * Replay the brand reveal on a plain primary click. Modifier clicks open the
   * link elsewhere, so they leave the logo as a static mark.
   */
  function handleBrandClick(event: MouseEvent): void {
    if (
      event.button === 0 &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.shiftKey &&
      !event.altKey
    ) {
      brand?.replay();
    }
    handleLinkClick();
  }
</script>

<aside class="bg-sidebar flex h-full w-full flex-col border-r border-border">
  <!-- Sidebar header. In a Window Controls Overlay window this is the left
       half of the title bar; see the `.wco-*` rules in app.css. -->
  <div
    class="wco-titlebar wco-sidebar-header flex items-center justify-between border-b border-border px-3.5 py-3"
  >
    <a
      href="/"
      class="flex items-center gap-2.5 font-semibold tracking-tight hover:opacity-80 transition-opacity"
      onclick={handleBrandClick}
    >
      <BrandIcon bind:this={brand} class="size-7" />
      <span class="text-sm">FlexAgent</span>
    </a>
    <button
      type="button"
      class="hover:bg-accent text-muted-foreground hover:text-foreground hidden size-7 items-center justify-center rounded-md border lg:flex"
      onclick={() => layoutState.toggleSidebar()}
      title={m.shell_hide_sidebar()}
      aria-label={m.shell_hide_sidebar()}
    >
      <PanelLeftCloseIcon class="size-4" />
    </button>
  </div>

  <!-- Quick navigation. One compact strip keeps the session list the
       dominant part of the sidebar. -->
  <nav class="flex items-stretch gap-0.5 border-b border-border p-1">
    <a
      href="/"
      onclick={handleLinkClick}
      title={m.shell_new_session()}
      aria-current={currentPath === "/" ? "page" : undefined}
      class={navItemClass(currentPath === "/")}
    >
      <PlusIcon class="size-4" />
      <span class="w-full truncate text-center">{m.shell_nav_new()}</span>
    </a>

    <a
      href="/projects"
      onclick={handleLinkClick}
      title={m.shell_projects()}
      aria-current={currentPath.startsWith("/projects") ? "page" : undefined}
      class={navItemClass(currentPath.startsWith("/projects"))}
    >
      <FolderGit2Icon class="size-4" />
      <span class="w-full truncate text-center">{m.shell_projects()}</span>
    </a>

    <a
      href="/external"
      onclick={handleLinkClick}
      title={m.shell_external_sessions()}
      aria-current={currentPath === "/external" ? "page" : undefined}
      class={navItemClass(currentPath === "/external")}
    >
      <HistoryIcon class="size-4" />
      <span class="w-full truncate text-center">{m.shell_nav_external()}</span>
    </a>

    <a
      href="/search"
      onclick={handleLinkClick}
      title={m.shell_full_text_search()}
      aria-current={currentPath.startsWith("/search") ? "page" : undefined}
      class={navItemClass(currentPath.startsWith("/search"))}
    >
      <SearchIcon class="size-4" />
      <span class="w-full truncate text-center">{m.shell_nav_search()}</span>
    </a>

    <a
      href="/settings"
      onclick={handleLinkClick}
      title={m.shell_settings()}
      aria-current={currentPath.startsWith("/settings") ? "page" : undefined}
      class={navItemClass(currentPath.startsWith("/settings"))}
    >
      <SettingsIcon class="size-4" />
      <span class="w-full truncate text-center">{m.shell_settings()}</span>
    </a>
  </nav>

  {#if showWorkbenchPanels}
    <div class="border-b border-border p-1">
      <div class="flex items-stretch gap-0.5" role="tablist" aria-label={m.workbench_panels()}>
        {#each SIDEBAR_PANELS as panel (panel.id)}
          {@const Icon = panel.icon}
          <button
            type="button"
            role="tab"
            aria-selected={sidebarPanel === panel.id}
            class={cn(
              "flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-md px-0.5 py-1 text-[10px] font-semibold transition-colors select-none",
              sidebarPanel === panel.id
                ? "bg-selection text-foreground ring-1 ring-signal/40 ring-inset"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
            title={panel.label()}
            onclick={() => workbench.setSidebarPanel(panel.id)}
          >
            <Icon class="size-3.5" />
            <span class="w-full truncate text-center">{panel.label()}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}

  {#if sidebarPanel === "workspaces"}
    <!-- Search bar + filters -->
    <div class="border-b px-2 py-2">
      <div class="flex items-center gap-1">
        <div class="relative flex min-w-0 flex-1 items-center">
          <SearchIcon class="text-muted-foreground absolute left-2 size-4 pointer-events-none" />
          <input
            type="text"
            bind:value={searchQuery}
            oninput={() => (attentionOnly = false)}
            placeholder={m.shell_search_placeholder()}
            aria-label={m.shell_search_placeholder()}
            class="bg-chip placeholder:text-muted-foreground focus-visible:ring-ring/40 h-8 w-full rounded-md border border-border pr-2 pl-7 text-[13px] outline-none focus-visible:ring-2"
          />
        </div>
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
          <Popover.Content align="end" class="w-64 p-3">
            <div class="flex flex-col gap-2.5">
              <label class="flex flex-col gap-1 text-[11px] font-semibold">
                {m.shell_filter_node()}
                <Select.Root
                  type="single"
                  value={filterNodeId ?? "any"}
                  onValueChange={(value) => (filterNodeId = value === "any" ? null : value)}
                >
                  <Select.Trigger size="sm" class="w-full text-[12px]">
                    <span>
                      {filterNodeId
                        ? (sync.nodes.find((node) => node.node_id === filterNodeId)?.name ??
                          filterNodeId)
                        : m.shell_tab_all()}
                    </span>
                  </Select.Trigger>
                  <Select.Content>
                    <Select.Item value="any" label={m.shell_tab_all()}>
                      {m.shell_tab_all()}
                    </Select.Item>
                    {#each sync.nodes as node (node.node_id)}
                      <Select.Item value={node.node_id} label={node.name}>{node.name}</Select.Item>
                    {/each}
                  </Select.Content>
                </Select.Root>
              </label>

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

              {#if filterCount > 0}
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  class="justify-start text-[12px]"
                  onclick={resetFilters}
                >
                  {m.shell_filter_reset({ count: filterCount })}
                </Button>
              {/if}
            </div>
          </Popover.Content>
        </Popover.Root>

        <!-- View popover: grouping + fork nesting -->
        <Popover.Root bind:open={viewOpen}>
          <Popover.Trigger
            class={cn(
              "flex size-8 shrink-0 items-center justify-center rounded-md border border-border transition-colors",
              viewMode !== "project"
                ? "bg-selection text-foreground"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
            title={m.shell_view_button()}
            aria-label={m.shell_view_button()}
          >
            <LayoutListIcon class="size-3.5" />
          </Popover.Trigger>
          <Popover.Content align="end" class="w-56 p-3">
            <div class="flex flex-col gap-3">
              <div class="flex flex-col gap-1">
                <span class="text-[11px] font-semibold">{m.shell_view_button()}</span>
                <div class="flex flex-col gap-0.5">
                  {#each [{ id: "project" as ViewMode, label: m.shell_view_project() }, { id: "worktree" as ViewMode, label: m.shell_view_worktree() }, { id: "time" as ViewMode, label: m.shell_view_time() }] as option (option.id)}
                    <button
                      type="button"
                      class={cn(
                        "flex items-center justify-between rounded-md px-2 py-1 text-left text-[12px] transition-colors",
                        viewMode === option.id
                          ? "bg-selection text-foreground"
                          : "hover:bg-accent/50 text-muted-foreground hover:text-foreground",
                      )}
                      aria-pressed={viewMode === option.id}
                      onclick={() => {
                        viewMode = option.id;
                        saveView(viewMode, nestForks);
                        refreshSidebar();
                      }}
                    >
                      <span>{option.label}</span>
                      {#if viewMode === option.id}
                        <CheckIcon class="size-3" />
                      {/if}
                    </button>
                  {/each}
                </div>
              </div>

              <label class="flex items-center justify-between gap-2 text-[12px]">
                <span>{m.shell_nest_forks()}</span>
                <input
                  type="checkbox"
                  class="accent-signal size-3.5"
                  checked={nestForks}
                  onchange={(event) => {
                    nestForks = event.currentTarget.checked;
                    saveView(viewMode, nestForks);
                  }}
                />
              </label>
            </div>
          </Popover.Content>
        </Popover.Root>
      </div>

      <!-- Archive tabs: Active / Archived / All -->
      <div
        class="mt-2 flex items-center gap-0.5"
        role="tablist"
        aria-label={m.shell_projects()}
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
    </div>

    <!-- Session list (grouped by project) -->
    <div
      id="sidebar-sessions"
      class="scrollbar-thin flex-1 overflow-y-auto p-2"
      role="tabpanel"
      aria-labelledby={`sidebar-tab-${activeTab}`}
    >
      <!-- Attention is a filter over the list, not a second copy of it: the
         same session must not appear twice. -->
      {#if needsAttentionSessions.length > 0 && searchQuery.trim() === ""}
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
            class={cn(
              "rounded-full bg-destructive/15 px-1.5 text-[10px] leading-tight tabular-nums text-destructive",
              attentionPulse && "motion-attention-badge",
            )}
          >
            {needsAttentionSessions.length}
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

      {#if attentionFilterActive}
        <ul class="flex list-none flex-col gap-0.5 p-0">
          {#each needsAttentionSessions as session (session.session_id)}
            <li animate:flip={{ duration: motion.duration(180) }}>
              {@render sessionRow(session)}
            </li>
          {/each}
        </ul>
      {:else if SESSION_GROUPS.length === 0}
        <div class="text-muted-foreground p-3 text-center text-[13px]">
          {searchQuery ? m.shell_no_matching_results() : m.shell_no_projects_yet()}
        </div>
      {:else}
        <div class="flex flex-col gap-2.5">
          {#each SESSION_GROUPS as group (group.key)}
            {@const isCollapsed = isGroupCollapsed(group.key)}
            <div animate:flip={{ duration: motion.duration(180) }} class="flex flex-col">
              <!-- Group header (project / worktree / time bucket) -->
              <div
                class="group/proj flex items-center justify-between rounded-md px-1.5 py-1 text-[13px] hover:bg-muted/40 transition-colors"
              >
                <button
                  type="button"
                  class="flex min-w-0 flex-1 items-center gap-1.5 text-left font-semibold text-foreground/90 select-none"
                  onclick={() => toggleGroup(group.key)}
                >
                  <span class="text-muted-foreground shrink-0">
                    {#if isCollapsed}
                      <ChevronRightIcon class="size-4" />
                    {:else}
                      <ChevronDownIcon class="size-4" />
                    {/if}
                  </span>
                  {#if viewMode === "worktree"}
                    <GitBranchIcon class="size-4 text-muted-foreground shrink-0" />
                  {:else if viewMode === "time"}
                    <HistoryIcon class="size-4 text-muted-foreground shrink-0" />
                  {:else}
                    <FolderGit2Icon class="size-4 text-muted-foreground shrink-0" />
                  {/if}
                  <span class="truncate">{group.title}</span>
                  {#if group.pendingCount > 0}
                    <Badge
                      variant="destructive"
                      class="px-1 py-0 text-[11px] leading-tight shrink-0"
                    >
                      {group.pendingCount}
                    </Badge>
                  {/if}
                  {#if group.runningCount > 0}
                    <span
                      class="size-1.5 rounded-full bg-ok shrink-0"
                      title={m.shell_has_running_sessions()}
                    ></span>
                  {/if}
                </button>

                <div class="flex items-center gap-1 shrink-0 ml-1">
                  <span class="text-muted-foreground text-[11px]">
                    {group.rows.length}
                  </span>
                  {#if group.workspace !== null}
                    <a
                      href={workspaceRoute(group.workspace.nodeId, group.workspace.localPath)}
                      onclick={handleLinkClick}
                      class="hover:bg-accent text-muted-foreground/60 hover:text-foreground rounded p-0.5 transition-colors"
                      title={m.workbench_open_workspace()}
                      aria-label={m.workbench_open_workspace()}
                    >
                      <ExternalLinkIcon class="size-3" />
                    </a>
                  {/if}
                  {#if group.projectId !== null}
                    <a
                      href={`/?project=${encodeURIComponent(group.projectId)}`}
                      onclick={handleLinkClick}
                      class="hover:bg-accent text-muted-foreground/60 hover:text-foreground rounded p-0.5 transition-colors"
                      title={m.shell_start_new_session_in_project({ project: group.title })}
                    >
                      <PlusIcon class="size-3" />
                    </a>
                  {/if}
                </div>
              </div>

              {#if group.subtitle !== null}
                <div class="text-muted-foreground -mt-0.5 mb-0.5 truncate px-1.5 pl-8 text-[11px]">
                  {group.subtitle}
                </div>
              {/if}

              <!-- Sessions in the group -->
              {#if !isCollapsed}
                <ul
                  transition:slide|local={{ duration: projectsReady ? motion.duration(160) : 0 }}
                  class="ml-2.5 border-l border-border/60 pl-2 flex list-none flex-col gap-0.5 p-0 mt-0.5"
                >
                  {#each group.rows as row (row.session.session_id)}
                    <li
                      animate:flip={{ duration: motion.duration(180) }}
                      style={row.depth > 0 ? `margin-left: ${row.depth * 0.75}rem` : undefined}
                    >
                      {@render sessionRow(row.session, row.depth > 0)}
                    </li>
                  {/each}
                  {#if group.hiddenCount > 0 && group.projectId !== null}
                    <li class="py-1 px-1.5">
                      {@render showMoreButton(group.projectId, group.hiddenCount)}
                    </li>
                  {:else if group.rows.length === 0 && group.projectId !== null && !group.hasSessions}
                    <li class="py-1 px-1.5 text-[11px] text-muted-foreground">
                      {@render startSessionLink(group.projectId)}
                    </li>
                  {/if}
                </ul>
              {/if}
            </div>
          {/each}

          <!-- Global continuation for the Worktree / Time views -->
          {#if viewMode !== "project" && sync.sidebarHasMorePage()}
            <div class="pt-1">
              <button
                type="button"
                class="text-muted-foreground hover:text-foreground hover:bg-accent flex items-center gap-1.5 rounded-md px-2 py-1 text-[11px] select-none disabled:opacity-60"
                disabled={sync.sidebarLoading}
                onclick={() => void sync.loadMoreSidebarPage()}
              >
                {#if sync.sidebarLoading}
                  <LoaderCircleIcon class="size-3 animate-spin" />
                {/if}
                {m.shell_load_more()}
              </button>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <div class="min-h-0 flex-1 overflow-hidden">
      <SidebarPanelHost panel={sidebarPanel} {onNavigate} />
    </div>
  {/if}

  <!-- Footer: problems and the connection target selector -->
  <div class="border-border flex flex-col gap-2 border-t p-2">
    <ProblemBadge label class="w-full justify-start" />
    <ConnectionMenu variant="scope" />
  </div>
</aside>

{#snippet showMoreButton(projectId: string, remaining: number)}
  <button
    type="button"
    class="text-muted-foreground hover:text-foreground hover:bg-accent flex items-center gap-1.5 rounded-md px-1.5 py-0.5 text-[11px] select-none disabled:opacity-60"
    disabled={sync.sidebarLoadingMore(projectId)}
    onclick={() => void sync.loadMoreSidebar(projectId)}
  >
    {#if sync.sidebarLoadingMore(projectId)}
      <LoaderCircleIcon class="size-3 animate-spin" />
    {/if}
    {remaining > 0 ? m.shell_show_more({ count: remaining }) : m.shell_show_more_unknown()}
  </button>
{/snippet}

{#snippet startSessionLink(projectId: string)}
  <a
    href={`/?project=${encodeURIComponent(projectId)}`}
    onclick={handleLinkClick}
    class="hover:underline flex items-center gap-1 text-[11px] text-primary/80"
  >
    <PlusIcon class="size-3" />
    <span>{m.shell_start_session()}</span>
  </a>
{/snippet}

{#snippet sessionRow(session: SessionSummary, forked = false)}
  {@const isActive = activeSessionId === session.session_id}
  {@const isArchived = session.archived_at !== null}
  {@const isWaiting = isWaitingSessionStatus(session.status)}
  {@const isError = session.archived_at === null && session.status === "error"}
  {@const isAttention = sessionNeedsAttention(session, sync.hasUnseenActivity(session.session_id))}
  {@const attentionLabel = isWaiting || isError ? sessionAttentionBadgeLabel(session.status) : null}
  {@const node = getNode(session.node_id)}
  {@const nodeAvail = getNodeAvailability(node, sync.wsConnected, sync.wsReconnecting)}
  {@const isPinned = session.pinned_at !== null}
  {@const isUnread = sync.hasUnread(session.session_id)}
  <Tooltip.Provider delayDuration={400}>
    <Tooltip.Root>
      <Tooltip.Trigger>
        {#snippet child({ props })}
          <a
            {...props}
            href={`/sessions/${session.session_id}`}
            onclick={handleLinkClick}
            aria-current={isActive ? "page" : undefined}
            class={cn(
              "session-row group flex items-center justify-between gap-2 rounded-md px-2 py-1.5 text-[13px] transition-colors",
              isActive
                ? "bg-selection text-foreground font-semibold ring-1 ring-signal/40 ring-inset"
                : isWaiting
                  ? "text-foreground font-semibold hover:bg-warn-soft/50"
                  : isAttention
                    ? "text-foreground font-semibold hover:bg-danger-soft/50"
                    : "text-foreground/80 hover:bg-accent/40 hover:text-foreground",
              isArchived && !isWaiting && "opacity-70",
            )}
          >
            <!-- Node health is only worth a dot when the node cannot serve
                   the session; healthy rows stay visually quiet. -->
            {#if !nodeAvail.isAvailable}
              <span class={cn("size-1.5 shrink-0 rounded-full", nodeAvail.dotColorClass)}></span>
            {/if}

            <!-- Completed agent output the user has not opened yet -->
            {#if isUnread}
              <span
                class="bg-signal size-1.5 shrink-0 rounded-full"
                role="img"
                title={m.shell_unread()}
                aria-label={m.shell_unread()}
              ></span>
            {/if}

            <!-- The agent is answering / working right now -->
            {#if session.status === "running"}
              <span
                class="text-signal shrink-0"
                role="img"
                title={m.status_running()}
                aria-label={m.status_running()}
              >
                <LoaderCircleIcon class="size-3.5 animate-spin" aria-hidden="true" />
              </span>
            {/if}

            {#if isWaiting}
              <TriangleAlertIcon class="text-warn size-3.5 shrink-0" aria-hidden="true" />
            {:else if isError}
              <AlertCircleIcon
                class={cn("size-3.5 shrink-0", isAttention ? "text-danger" : "text-danger/60")}
                aria-hidden="true"
              />
            {/if}

            <!-- Title -->
            {#if forked}
              <span
                class="text-muted-foreground shrink-0"
                title={m.session_details_forked_from()}
                aria-label={m.session_details_forked_from()}
              >
                <GitForkIcon class="size-3" />
              </span>
            {/if}
            <span class="min-w-0 flex-1 truncate">{session.title}</span>

            {#if attentionLabel}
              <span
                class={cn(
                  "shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold leading-none",
                  isWaiting
                    ? "bg-warn/15 text-warn"
                    : isAttention
                      ? "bg-danger/15 text-danger"
                      : "bg-danger-soft/50 text-danger/70",
                )}
              >
                {attentionLabel}
              </span>
            {/if}

            <div class="flex shrink-0 items-center text-muted-foreground text-[11px]">
              <!-- Resting metadata. Hidden while the actions are open on
                     pointer devices so the two clusters never take horizontal
                     space at the same time; touch screens show both. -->
              <span class="session-row-meta flex items-center gap-1.5">
                {#if isPinned}
                  <PinIcon
                    class="text-signal size-3 shrink-0"
                    fill="currentColor"
                    aria-hidden="true"
                  />
                {/if}
                <span class="tabular-nums">
                  {formatRelativeTimeCompact(session.updated_at)}
                </span>
              </span>

              <!-- Actions. Collapsed until hover/focus on pointer devices so
                     they do not truncate the title at rest; always visible on
                     touch screens (see `.session-row-actions` in app.css). -->
              <div
                class="session-row-actions flex shrink-0 items-center gap-1 overflow-hidden transition-opacity"
              >
                <!-- One-click archive (archived rows restore) -->
                <button
                  type="button"
                  class="hover:text-foreground flex items-center justify-center rounded-md p-0.5 transition-colors"
                  title={isArchived ? m.shell_unarchive_action() : m.shell_archive_action()}
                  aria-label={isArchived ? m.shell_unarchive_action() : m.shell_archive_action()}
                  onclick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    void toggleArchive(session, isArchived);
                  }}
                >
                  {#if isArchived}
                    <ArchiveRestoreIcon class="size-3" />
                  {:else}
                    <ArchiveIcon class="size-3" />
                  {/if}
                </button>

                <!-- Delete / rename menu -->
                <SessionActionsMenu {session} align="end" iconClass="size-3.5" />

                <!-- Pin button. Archiving always unpins and pinning an archived
                     session is rejected, so archived rows do not offer it. -->
                {#if !isArchived}
                  <button
                    type="button"
                    class={cn(
                      "hover:text-foreground flex items-center justify-center rounded-md p-0.5 transition-colors",
                      isPinned && "text-signal",
                    )}
                    title={isPinned ? m.shell_unpin() : m.shell_pin()}
                    aria-label={isPinned ? m.shell_unpin() : m.shell_pin()}
                    onclick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      void sync.pinSession(session.session_id, !isPinned);
                    }}
                  >
                    <PinIcon class="size-3" fill={isPinned ? "currentColor" : "none"} />
                  </button>
                {/if}
              </div>
            </div>
          </a>
        {/snippet}
      </Tooltip.Trigger>
      <Tooltip.Content
        side="right"
        align="start"
        class="max-w-[300px] flex-col items-stretch gap-1.5 px-2.5 py-2 text-left leading-snug"
      >
        <span class="font-medium break-words">
          {`${session.title}${isArchived ? ` (${m.shell_archived()})` : ""}`}
        </span>
        <span class="text-background/70 flex items-center gap-1.5">
          <FolderGit2Icon class="size-3 shrink-0" />
          <span class="truncate">{session.project_id}</span>
        </span>
        {#if session.git_branch}
          <span class="text-background/70 flex items-center gap-1.5">
            <GitBranchIcon class="size-3 shrink-0" />
            <span class="truncate font-mono">{session.git_branch}</span>
          </span>
        {/if}
        <span class="text-background/70 flex items-start gap-1.5">
          <FolderIcon class="mt-0.5 size-3 shrink-0" />
          <span class="font-mono text-[11px] break-all">{session.local_path}</span>
        </span>
        <span class="text-background/70 flex items-center gap-1.5">
          <span class={cn("size-1.5 shrink-0 rounded-full", nodeAvail.dotColorClass)}></span>
          <span class="truncate">
            {sessionStatusLabel(session.status)} ·
            {m.shell_node_status({
              node: node?.name ?? session.node_id,
              status: nodeAvail.statusText,
            })}
          </span>
        </span>
      </Tooltip.Content>
    </Tooltip.Root>
  </Tooltip.Provider>
{/snippet}
