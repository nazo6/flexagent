import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  NodeSummary,
  ProjectSummary,
  SessionEventEnvelope,
  SessionListResponse,
  SessionSummary,
} from "#lib/generated/bindings.ts";
import type { ConnectionStore } from "./connection.svelte.ts";
import { SyncStore } from "./sync.svelte.ts";

class MockWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static instances: MockWebSocket[] = [];

  readyState = MockWebSocket.OPEN;
  sent: string[] = [];
  #listeners = new Map<string, Array<(event: { data?: string; persisted?: boolean }) => void>>();

  constructor(public readonly url: string) {
    MockWebSocket.instances.push(this);
  }

  addEventListener(type: string, listener: (event: { data?: string }) => void): void {
    const list = this.#listeners.get(type) ?? [];
    list.push(listener);
    this.#listeners.set(type, list);
  }

  send(data: string): void {
    this.sent.push(data);
  }

  close(): void {
    this.readyState = MockWebSocket.CLOSED;
  }

  emitOpen(): void {
    this.readyState = MockWebSocket.OPEN;
    for (const listener of this.#listeners.get("open") ?? []) {
      listener({});
    }
  }

  emitMessage(payload: unknown): void {
    const data = JSON.stringify(payload);
    for (const listener of this.#listeners.get("message") ?? []) {
      listener({ data });
    }
  }

  emitClose(): void {
    this.readyState = MockWebSocket.CLOSED;
    for (const listener of this.#listeners.get("close") ?? []) {
      listener({});
    }
  }
}

function makeProject(projectId: string, name: string): ProjectSummary {
  return {
    project_id: projectId,
    name,
    canonical_git_url: null,
    identity: { kind: "local", key: projectId },
    created_at: 1,
    updated_at: 1,
    has_sessions: true,
    bindings: [],
  };
}

function makeSessionCreatedEvent(sessionId: string, projectId: string): SessionEventEnvelope {
  return {
    event_id: "ev-1",
    session_id: sessionId,
    node_seq: 1,
    created_at: 10,
    payload: {
      type: "session_created",
      data: {
        node_id: "node-1",
        project_id: projectId,
        project_name: "demo-repo",
        local_path: "/tmp/demo-repo",
        git_branch: "main",
        is_worktree: false,
        agent_id: "opencode",
        parent_session_id: null,
        title: "Imported",
      },
    },
  };
}

function makeSessionSummary(
  sessionId: string,
  lastNodeSeq: number,
  projectId = "local:node-1:demo",
): SessionSummary {
  return {
    session_id: sessionId,
    project_id: projectId,
    node_id: "node-1",
    local_path: "/tmp/demo-repo",
    git_branch: "main",
    is_worktree: false,
    agent_id: "opencode",
    agent_session_id: null,
    parent_session_id: null,
    title: "Demo",
    status: "idle",
    current_mode: null,
    usage: null,
    last_node_seq: lastNodeSeq,
    created_at: 1,
    updated_at: 10,
    archived_at: null,
    pinned_at: null,
  };
}

function makeAgentMessageEvent(sessionId: string, nodeSeq: number): SessionEventEnvelope {
  return {
    event_id: `ev-${sessionId}-${nodeSeq}`,
    session_id: sessionId,
    node_seq: nodeSeq,
    created_at: 10 + nodeSeq,
    payload: {
      type: "agent_message",
      data: {
        message_id: `msg-${nodeSeq}`,
        text: "done",
        is_complete: true,
      },
    },
  };
}

function createStore() {
  let sessionsList: SessionSummary[] = [];
  let projectsList: ProjectSummary[] = [];
  const sessionsFn = vi.fn<() => Promise<SessionListResponse>>(async () => ({
    sessions: sessionsList,
    next_cursor: null,
  }));
  const nodesFn = vi.fn<() => Promise<NodeSummary[]>>(async () => []);
  const projectsFn = vi.fn<() => Promise<ProjectSummary[]>>(async () => projectsList);
  const sessionEventsFn = vi.fn<
    () => Promise<{
      events: SessionEventEnvelope[];
      cursor: number;
      first_cursor: number;
    }>
  >(async () => ({
    events: [] as SessionEventEnvelope[],
    cursor: 0,
    first_cursor: 0,
  }));
  const sessionEventsBeforeFn = vi.fn<
    () => Promise<{
      events: SessionEventEnvelope[];
      cursor: number;
      first_cursor: number;
    }>
  >(async () => ({
    events: [] as SessionEventEnvelope[],
    cursor: 0,
    first_cursor: 0,
  }));

  const connection = {
    tokenRequired: false,
    systemInfo: { latest_event_cursor: 0 },
    client: {
      wsUrl: (path: string) => `ws://localhost${path}`,
      sessions: sessionsFn,
      nodes: nodesFn,
      projects: projectsFn,
      sessionEvents: sessionEventsFn,
      sessionEventsBefore: sessionEventsBeforeFn,
    },
    probe: vi.fn<() => Promise<void>>(async () => {}),
  } as unknown as ConnectionStore;

  const store = new SyncStore(connection);
  return {
    store,
    sessionsFn,
    nodesFn,
    projectsFn,
    sessionEventsFn,
    sessionEventsBeforeFn,
    setSessions: (next: SessionSummary[]) => {
      sessionsList = next;
    },
    setProjects: (next: ProjectSummary[]) => {
      projectsList = next;
    },
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

describe("SyncStore refresh races", () => {
  it("keeps the newest session list response", async () => {
    const { store, sessionsFn } = createStore();
    const first = deferred<SessionListResponse>();
    const second = deferred<SessionListResponse>();
    sessionsFn.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const firstRun = store.refreshSessions();
    const secondRun = store.refreshSessions();
    expect(store.sessionsLoading).toBe(true);

    second.resolve({
      sessions: [makeSessionSummary("new", 1)],
      next_cursor: null,
      project_cursors: [],
    });
    await secondRun;
    expect(store.sessions.map((session) => session.session_id)).toEqual(["new"]);
    expect(store.sessionsLoading).toBe(false);

    first.resolve({
      sessions: [makeSessionSummary("old", 1)],
      next_cursor: null,
      project_cursors: [],
    });
    await firstRun;
    expect(store.sessions.map((session) => session.session_id)).toEqual(["new"]);
    expect(store.sessionsLoading).toBe(false);
  });

  it("keeps the newest nodes response", async () => {
    const { store, nodesFn } = createStore();
    const first = deferred<NodeSummary[]>();
    const second = deferred<NodeSummary[]>();
    nodesFn.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    const oldNode = {
      node_id: "old",
      name: "old-node",
    } as unknown as NodeSummary;
    const newNode = {
      node_id: "new",
      name: "new-node",
    } as unknown as NodeSummary;

    const firstRun = store.refreshNodes();
    const secondRun = store.refreshNodes();
    second.resolve([newNode]);
    await secondRun;
    expect(store.nodes.map((node) => node.node_id)).toEqual(["new"]);

    first.resolve([oldNode]);
    await firstRun;
    expect(store.nodes.map((node) => node.node_id)).toEqual(["new"]);
    expect(store.nodesLoading).toBe(false);
  });

  it("keeps the newest projects response", async () => {
    const { store, projectsFn } = createStore();
    const first = deferred<ProjectSummary[]>();
    const second = deferred<ProjectSummary[]>();
    projectsFn.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const firstRun = store.refreshProjects();
    const secondRun = store.refreshProjects();
    second.resolve([makeProject("new", "new-project")]);
    await secondRun;
    expect(store.projects.map((project) => project.project_id)).toEqual(["new"]);

    first.resolve([makeProject("old", "old-project")]);
    await firstRun;
    expect(store.projects.map((project) => project.project_id)).toEqual(["new"]);
    expect(store.projectsLoading).toBe(false);
  });
});

describe("SyncStore project refresh triggers", () => {
  const originalWebSocket = globalThis.WebSocket;

  beforeEach(() => {
    MockWebSocket.instances = [];
    vi.stubGlobal("WebSocket", MockWebSocket);
  });

  afterEach(() => {
    vi.stubGlobal("WebSocket", originalWebSocket);
  });

  it("refreshes projects when a session_created event batch arrives", async () => {
    const { store, sessionsFn, projectsFn, setProjects } = createStore();
    store.start();
    await vi.waitFor(() => expect(projectsFn).toHaveBeenCalledTimes(1));

    const ws = MockWebSocket.instances[0];
    expect(ws).toBeDefined();

    setProjects([makeProject("local:node-1:abc", "demo-repo")]);
    ws.emitMessage({
      op: "event_batch",
      cursor: 1,
      events: [makeSessionCreatedEvent("sess-1", "local:node-1:abc")],
    });

    await vi.waitFor(() => expect(projectsFn).toHaveBeenCalledTimes(2));
    expect(sessionsFn).toHaveBeenCalledTimes(2);
    expect(store.projects.map((p) => p.name)).toEqual(["demo-repo"]);
    store.stop();
  });

  it("does not reconnect from a socket replaced by restart", async () => {
    const { store } = createStore();
    store.start();
    await vi.waitFor(() => expect(MockWebSocket.instances).toHaveLength(1));
    const first = MockWebSocket.instances[0];

    store.restart();
    await vi.waitFor(() => expect(MockWebSocket.instances).toHaveLength(2));
    first.emitClose();

    // The reconnect delay is 1s; a stale close must not create a third socket.
    await new Promise((resolve) => setTimeout(resolve, 1_100));
    expect(MockWebSocket.instances).toHaveLength(2);
    store.stop();
  });

  it("refreshes projects when projects_updated arrives over WS", async () => {
    const { store, projectsFn, setProjects } = createStore();
    store.start();
    await vi.waitFor(() => expect(projectsFn).toHaveBeenCalledTimes(1));

    const ws = MockWebSocket.instances[0];
    setProjects([makeProject("local:node-1:xyz", "updated-repo")]);
    ws.emitMessage({ op: "projects_updated" });

    await vi.waitFor(() => expect(projectsFn).toHaveBeenCalledTimes(2));
    expect(store.projects.map((p) => p.name)).toEqual(["updated-repo"]);
    store.stop();
  });
});

describe("SyncStore unread tracking", () => {
  const originalWebSocket = globalThis.WebSocket;

  beforeEach(() => {
    localStorage.clear();
    MockWebSocket.instances = [];
    vi.stubGlobal("WebSocket", MockWebSocket);
  });

  afterEach(() => {
    vi.stubGlobal("WebSocket", originalWebSocket);
  });

  it("flags completed agent messages received while the session is not open", async () => {
    const { store, setSessions } = createStore();
    setSessions([makeSessionSummary("sess-1", 1)]);
    store.start();
    await vi.waitFor(() => expect(store.sessions.length).toBe(1));
    const ws = MockWebSocket.instances[0];

    ws.emitMessage({
      op: "event_batch",
      cursor: 2,
      events: [makeAgentMessageEvent("sess-1", 2)],
    });
    expect(store.hasUnread("sess-1")).toBe(true);

    store.setActiveSession("sess-1");
    expect(store.hasUnread("sess-1")).toBe(false);

    // Output received while the session is open is already being read.
    ws.emitMessage({
      op: "event_batch",
      cursor: 3,
      events: [makeAgentMessageEvent("sess-1", 3)],
    });
    expect(store.hasUnread("sess-1")).toBe(false);

    store.setActiveSession(null);
    ws.emitMessage({
      op: "event_batch",
      cursor: 4,
      events: [makeAgentMessageEvent("sess-1", 4)],
    });
    expect(store.hasUnread("sess-1")).toBe(true);
    store.stop();
  });

  it("ignores replayed messages at or below the read watermark", async () => {
    localStorage.setItem("fxg:session_read", JSON.stringify({ read: { "sess-1": 5 }, unread: [] }));
    const { store, setSessions } = createStore();
    setSessions([makeSessionSummary("sess-1", 5)]);
    store.start();
    await vi.waitFor(() => expect(store.sessions.length).toBe(1));
    const ws = MockWebSocket.instances[0];

    ws.emitMessage({
      op: "event_batch",
      cursor: 5,
      events: [makeAgentMessageEvent("sess-1", 5)],
    });
    expect(store.hasUnread("sess-1")).toBe(false);
    store.stop();
  });
});

describe("SyncStore attention read state", () => {
  const originalWebSocket = globalThis.WebSocket;

  beforeEach(() => {
    localStorage.clear();
    MockWebSocket.instances = [];
    vi.stubGlobal("WebSocket", MockWebSocket);
  });

  afterEach(() => {
    vi.stubGlobal("WebSocket", originalWebSocket);
  });

  it("keeps an unarchived error unseen until the reader acknowledges it", async () => {
    const { store, setSessions } = createStore();
    const errorSession: SessionSummary = {
      ...makeSessionSummary("sess-error", 3),
      status: "error",
    };
    setSessions([errorSession]);
    store.start();
    await vi.waitFor(() => expect(store.sessions.length).toBe(1));

    // A fresh device surfaces the error until it is opened or dismissed.
    expect(store.hasUnseenActivity("sess-error")).toBe(true);
    store.markSessionRead("sess-error");
    expect(store.hasUnseenActivity("sess-error")).toBe(false);

    // A newer error event makes the session unseen again.
    store.sessions = [{ ...errorSession, last_node_seq: 4 }];
    expect(store.hasUnseenActivity("sess-error")).toBe(true);
    store.stop();
  });

  it("marks normal sessions as read on the first listing", async () => {
    const { store, setSessions } = createStore();
    setSessions([makeSessionSummary("sess-1", 3)]);
    store.start();
    await vi.waitFor(() => expect(store.sessions.length).toBe(1));

    expect(store.hasUnseenActivity("sess-1")).toBe(false);
    store.stop();
  });
});

describe("SyncStore session list pagination", () => {
  const originalWebSocket = globalThis.WebSocket;

  beforeEach(() => {
    localStorage.clear();
    MockWebSocket.instances = [];
    vi.stubGlobal("WebSocket", MockWebSocket);
  });

  afterEach(() => {
    vi.stubGlobal("WebSocket", originalWebSocket);
  });

  it("appends the next page of one project with its own cursor", async () => {
    const { store, sessionsFn } = createStore();
    const projectId = "local:node-1:demo";
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-1", 1, projectId)],
      next_cursor: "global-cursor",
      project_cursors: [{ project_id: projectId, next_cursor: "project-cursor" }],
    });
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-2", 1, projectId)],
      next_cursor: null,
      project_cursors: [{ project_id: projectId, next_cursor: null }],
    });

    await store.refreshSessions();
    expect(store.sessions.map((session) => session.session_id)).toEqual(["sess-1"]);
    expect(store.hasMoreSessions(projectId)).toBe(true);

    await store.loadMoreSessions(projectId);
    expect(store.sessions.map((session) => session.session_id)).toEqual(["sess-1", "sess-2"]);
    expect(store.hasMoreSessions(projectId)).toBe(false);
    expect(sessionsFn).toHaveBeenLastCalledWith({
      archiveState: "all",
      limit: 100,
      projectId,
      cursor: "project-cursor",
    });
  });

  it("loads a project's first page when it has no cursor yet", async () => {
    const { store, sessionsFn } = createStore();
    const projectId = "local:node-1:empty";
    sessionsFn.mockResolvedValueOnce({
      sessions: [],
      next_cursor: null,
    });

    expect(store.hasLoadedProjectSessions(projectId)).toBe(false);
    expect(store.hasMoreSessions(projectId)).toBe(true);

    await store.loadMoreSessions(projectId);
    expect(store.hasLoadedProjectSessions(projectId)).toBe(true);
    expect(store.hasMoreSessions(projectId)).toBe(false);
    expect(sessionsFn).toHaveBeenLastCalledWith({
      archiveState: "all",
      limit: 100,
      projectId,
      cursor: null,
    });
  });

  it("does not roll back a loaded project cursor on refresh", async () => {
    const { store, sessionsFn } = createStore();
    const projectId = "local:node-1:demo";
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-1", 1, projectId)],
      project_cursors: [{ project_id: projectId, next_cursor: "project-cursor" }],
    });
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-2", 1, projectId)],
      next_cursor: null,
    });
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-1", 2, projectId)],
      project_cursors: [{ project_id: projectId, next_cursor: "project-cursor" }],
    });

    await store.refreshSessions();
    await store.loadMoreSessions(projectId);
    expect(store.hasMoreSessions(projectId)).toBe(false);

    await store.refreshSessions();
    expect(store.hasMoreSessions(projectId)).toBe(false);
  });
});

describe("SyncStore chat history pagination", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("loads the newest page and exposes older pages through the cursor", async () => {
    const { store, sessionEventsBeforeFn } = createStore();
    const tail = [makeAgentMessageEvent("sess-1", 5), makeAgentMessageEvent("sess-1", 6)];
    sessionEventsBeforeFn.mockResolvedValueOnce({ events: tail, cursor: 60, first_cursor: 50 });

    await store.loadSessionEvents("sess-1");
    const timeline = store.timelineFor("sess-1");
    expect(timeline.events.map((event) => event.node_seq)).toEqual([5, 6]);
    expect(timeline.historyLoaded).toBe(true);
    // A short tail reaches the session start, so nothing older remains.
    expect(timeline.hasOlder).toBe(false);
    expect(sessionEventsBeforeFn).toHaveBeenCalledWith("sess-1", null, 200);

    // Simulate a long session whose tail page is followed by an older page.
    timeline.hasOlder = true;
    timeline.olderCursor = 50;
    sessionEventsBeforeFn.mockResolvedValueOnce({
      events: [makeAgentMessageEvent("sess-1", 3), makeAgentMessageEvent("sess-1", 4)],
      cursor: 40,
      first_cursor: 30,
    });
    await store.loadOlderSessionEvents("sess-1");
    expect(timeline.events.map((event) => event.node_seq)).toEqual([3, 4, 5, 6]);
    expect(sessionEventsBeforeFn).toHaveBeenLastCalledWith("sess-1", 50, 200);
    // Fewer events than a full page means the session start was reached.
    expect(timeline.hasOlder).toBe(false);
    expect(timeline.olderCursor).toBeNull();
  });
});

describe("SyncStore long session history", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("keeps the session head aside and merges it when paging reaches it", async () => {
    const { store, sessionEventsFn, sessionEventsBeforeFn } = createStore();
    const tail = Array.from({ length: 200 }, (_, index) =>
      makeAgentMessageEvent("sess-1", 401 + index),
    );
    sessionEventsBeforeFn.mockResolvedValueOnce({ events: tail, cursor: 600, first_cursor: 401 });
    const head = Array.from({ length: 200 }, (_, index) =>
      makeAgentMessageEvent("sess-1", 1 + index),
    );
    sessionEventsFn.mockResolvedValueOnce({ events: head, cursor: 200, first_cursor: 1 });

    await store.loadSessionEvents("sess-1");
    const timeline = store.timelineFor("sess-1");
    // Only the newest page is rendered; the head supplies session metadata.
    expect(timeline.events).toHaveLength(200);
    expect(timeline.events[0].node_seq).toBe(401);
    expect(timeline.headEvents).toHaveLength(200);
    expect(timeline.metadataEvents()).toHaveLength(400);
    expect(timeline.hasOlder).toBe(true);
    expect(timeline.olderCursor).toBe(401);

    const middle = Array.from({ length: 200 }, (_, index) =>
      makeAgentMessageEvent("sess-1", 201 + index),
    );
    sessionEventsBeforeFn.mockResolvedValueOnce({ events: middle, cursor: 400, first_cursor: 201 });
    await store.loadOlderSessionEvents("sess-1");
    expect(timeline.events.map((event) => event.node_seq)[0]).toBe(1);
    expect(timeline.events).toHaveLength(600);
    expect(timeline.headEvents).toHaveLength(0);
    expect(timeline.hasOlder).toBe(false);
    expect(timeline.olderCursor).toBeNull();
  });
});

describe("SyncStore resume handling", () => {
  const originalWebSocket = globalThis.WebSocket;

  beforeEach(() => {
    MockWebSocket.instances = [];
    vi.stubGlobal("WebSocket", MockWebSocket);
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "visible",
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.stubGlobal("WebSocket", originalWebSocket);
  });

  it("reconnects immediately when the page becomes visible again", () => {
    const { store } = createStore();
    store.start();
    const first = MockWebSocket.instances[0];
    first.emitOpen();
    expect(store.wsConnected).toBe(true);
    expect(store.wsReconnecting).toBe(false);

    first.emitClose();
    expect(store.wsConnected).toBe(false);
    expect(store.wsReconnecting).toBe(true);
    // The normal backoff would wait 1s before creating a second socket.
    expect(MockWebSocket.instances).toHaveLength(1);

    document.dispatchEvent(new Event("visibilitychange"));
    expect(MockWebSocket.instances).toHaveLength(2);

    store.stop();
  });

  it("reconnects immediately when the browser comes back online", () => {
    const { store } = createStore();
    store.start();
    MockWebSocket.instances[0].emitClose();

    window.dispatchEvent(new Event("online"));
    expect(MockWebSocket.instances).toHaveLength(2);

    store.stop();
  });

  it("pings a socket that still looks open and reconnects when no pong arrives", () => {
    vi.useFakeTimers();
    const { store } = createStore();
    store.start();
    const first = MockWebSocket.instances[0];
    first.emitOpen();

    document.dispatchEvent(new Event("visibilitychange"));
    expect(first.sent.map((data) => JSON.parse(data))).toContainEqual({ op: "ping" });

    vi.advanceTimersByTime(4_000);
    expect(MockWebSocket.instances).toHaveLength(2);

    store.stop();
  });

  it("keeps the socket when it answers the resume ping", () => {
    vi.useFakeTimers();
    const { store } = createStore();
    store.start();
    const first = MockWebSocket.instances[0];
    first.emitOpen();

    document.dispatchEvent(new Event("visibilitychange"));
    first.emitMessage({ op: "pong" });

    vi.advanceTimersByTime(10_000);
    expect(MockWebSocket.instances).toHaveLength(1);
    expect(store.wsConnected).toBe(true);

    store.stop();
  });

  it("replaces a handshake that never completes", () => {
    vi.useFakeTimers();
    const { store } = createStore();
    store.start();
    const first = MockWebSocket.instances[0];
    first.readyState = MockWebSocket.CONNECTING;

    vi.advanceTimersByTime(10_000);
    expect(MockWebSocket.instances).toHaveLength(2);

    store.stop();
  });
});

describe("SyncStore sidebar browsing", () => {
  const originalWebSocket = globalThis.WebSocket;

  beforeEach(() => {
    localStorage.clear();
    MockWebSocket.instances = [];
    vi.stubGlobal("WebSocket", MockWebSocket);
  });

  afterEach(() => {
    vi.stubGlobal("WebSocket", originalWebSocket);
  });

  it("passes the tab, search and filters to the server", async () => {
    const { store, sessionsFn } = createStore();
    sessionsFn.mockResolvedValueOnce({ sessions: [], next_cursor: null });

    await store.refreshSidebar({
      archiveState: "archived",
      query: "  auth  ",
      nodeId: "node-1",
      agentId: "opencode",
      statuses: ["waiting_permission", "waiting_input"],
      perProjectLimit: 5,
      limit: 200,
    });

    expect(sessionsFn).toHaveBeenLastCalledWith({
      archiveState: "archived",
      q: "auth",
      nodeId: "node-1",
      agentId: "opencode",
      status: "waiting_permission,waiting_input",
      perProjectLimit: 5,
      limit: 200,
    });
    store.stop();
  });

  it("discards a stale response when a newer search is issued", async () => {
    const { store, sessionsFn } = createStore();
    let resolveFirst: (value: SessionListResponse) => void = () => {};
    sessionsFn.mockReturnValueOnce(
      new Promise<SessionListResponse>((resolve) => {
        resolveFirst = resolve;
      }),
    );
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("newer", 1)],
      next_cursor: null,
    });

    const first = store.refreshSidebar({ archiveState: "active", query: "old" });
    await store.refreshSidebar({ archiveState: "active", query: "new" });
    // The first request resolves last; it must not overwrite the newer result.
    resolveFirst({ sessions: [makeSessionSummary("stale", 1)], next_cursor: null });
    await first;

    expect(store.sidebarSessions.map((session) => session.session_id)).toEqual(["newer"]);
    store.stop();
  });

  it("tracks per-project continuation for show-more", async () => {
    const { store, sessionsFn } = createStore();
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-1", 1)],
      next_cursor: "global",
      project_cursors: [{ project_id: "local:node-1:demo", next_cursor: "project-cursor" }],
    });
    await store.refreshSidebar({ archiveState: "archived", perProjectLimit: 5 });
    expect(store.sidebarHasMore("local:node-1:demo")).toBe(true);

    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-2", 1)],
      next_cursor: null,
    });
    await store.loadMoreSidebar("local:node-1:demo");
    expect(store.sidebarSessions.map((session) => session.session_id)).toEqual([
      "sess-1",
      "sess-2",
    ]);
    expect(store.sidebarHasMore("local:node-1:demo")).toBe(false);
    store.stop();
  });

  it("replays the filters on continuation and drops a stale page", async () => {
    const { store, sessionsFn } = createStore();
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-1", 1)],
      next_cursor: "global-1",
      project_cursors: [],
    });
    await store.refreshSidebar({
      archiveState: "archived",
      query: "auth",
      nodeId: "node-1",
      perProjectLimit: 5,
      limit: 200,
    });

    // A continuation must repeat the filter set the cursor was built with,
    // otherwise it appends rows that do not match and skips matching ones.
    let resolveOld: (value: SessionListResponse) => void = () => {};
    sessionsFn.mockReturnValueOnce(
      new Promise<SessionListResponse>((resolve) => {
        resolveOld = resolve;
      }),
    );
    const stale = store.loadMoreSidebarPage();
    expect(sessionsFn).toHaveBeenLastCalledWith({
      archiveState: "archived",
      q: "auth",
      nodeId: "node-1",
      agentId: null,
      status: null,
      perProjectLimit: 5,
      limit: 200,
      cursor: "global-1",
    });

    // A new tab / search wins while the old page is in flight.
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("fresh", 1)],
      next_cursor: null,
    });
    await store.refreshSidebar({ archiveState: "active" });
    resolveOld({
      sessions: [makeSessionSummary("stale", 1)],
      next_cursor: null,
    });
    await stale;

    expect(store.sidebarSessions.map((session) => session.session_id)).toEqual(["fresh"]);
    store.stop();
  });

  it("patches a sidebar row when a status change arrives over WS", async () => {
    const { store, sessionsFn } = createStore();
    sessionsFn.mockResolvedValueOnce({
      sessions: [makeSessionSummary("sess-1", 1)],
      next_cursor: null,
    });
    await store.refreshSidebar({ archiveState: "active" });

    store.start();
    await vi.waitFor(() => expect(MockWebSocket.instances).toHaveLength(1));
    MockWebSocket.instances[0].emitMessage({
      op: "event_batch",
      cursor: 2,
      events: [
        {
          event_id: "ev-2",
          session_id: "sess-1",
          node_seq: 2,
          created_at: 500,
          payload: { type: "status_changed", data: { status: "running", error_message: null } },
        },
      ],
    });

    await vi.waitFor(() => expect(store.sidebarSessions[0]?.status).toBe("running"));
    expect(store.sidebarSessions[0]?.updated_at).toBe(500);
    store.stop();
  });
});
