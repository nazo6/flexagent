import type {
  AgentAuthMethodsResponse,
  AgentCapabilitiesPreview,
  AgentLoginResponse,
  AgentOpResponse,
  AgentSummary,
  AgentUsageResponse,
  AgentsResponse,
  AuditLogEntry,
  AuditLogsResponse,
  CreateSessionRequest,
  CreateSessionResponse,
  CreateWorktreeRequest,
  CreateDraftRequest,
  CustomAgentConfig,
  DiffScope,
  Draft,
  DraftListResponse,
  ErrorInfo,
  ExternalSessionListResponse,
  FsBrowseResponse,
  InitialConfig,
  IssueNodeTokenRequest,
  IssueNodeTokenResponse,
  KillSwitchResponse,
  NodeSettingsSnapshot,
  NodeSummary,
  NodeTokenSummary,
  NodeTokensResponse,
  NodesResponse,
  AgentManagementSnapshot,
  AgentMcpAction,
  AgentMcpDefinition,
  ProjectLinkRequest,
  ProjectLinkResponse,
  ProjectOverview,
  ProjectPreview,
  ProjectPreviewRequest,
  ProjectScanRequest,
  ProjectScanResponse,
  ProjectUnlinkResponse,
  ProjectSummary,
  ProjectsResponse,
  PluginInstallRequest,
  PluginInspectRequest,
  PluginInspectResponse,
  PluginKvGetResponse,
  PluginListResponse,
  PluginRpcRequest,
  PluginRpcResponse,
  PluginSummary,
  PluginUpdateRequest,
  PruneWorktreesRequest,
  PushSubscribeRequest,
  PushSubscribeResponse,
  RemoveWorktreeRequest,
  RespondElicitationRequest,
  RespondElicitationResponse,
  RespondPermissionRequest,
  RespondPermissionResponse,
  ResumeSessionRequest,
  ResumeSessionResponse,
  RotateAuthTokenResponse,
  DiagnosticsResponse,
  SearchHit,
  SearchResponse,
  SessionOrganizationResponse,
  UpdateSessionOrganizationRequest,
  SessionImportRequest,
  SessionImportResponse,
  SessionRenameRequest,
  SessionRenameResponse,
  SessionEventBatch,
  SessionListResponse,
  SessionDetail,
  ShutdownResponse,
  SecretsResponse,
  HubLinkStatus,
  HubSettingsSnapshot,
  SystemInfoResponse,
  TerminalsResponse,
  WorkspaceDiffResponse,
  TestPairingRequest,
  UpdateAgentSettingsRequest,
  UpdateDraftRequest,
  UpdateNodeSettingsRequest,
  UploadDraftBlobRequest,
  UploadDraftBlobResponse,
  UpdateHubSettingsRequest,
  UpdatePairingRequest,
  UpsertSecretRequest,
  WorktreeInfo,
  WorktreesResponse,
  WorkspaceFileView,
  WorkspaceFsGrepResponse,
  WorkspaceFsListResponse,
  WorkspaceFsSearchResponse,
  WorkspaceFsWriteRequest,
  WorkspaceFsWriteResponse,
  WorkspaceGitCommitResponse,
  WorkspaceGitStatusResponse,
  WorkspaceGitSyncResponse,
} from "#lib/generated/bindings.ts";
import { errorCodeMessage } from "./error-messages";
import { ApiError } from "./errors";

/** Query parameters (undefined / null are omitted). */
export type QueryParams = Record<string, string | number | boolean | null | undefined>;

export interface ApiClientOptions {
  /** Base URL (`''` = current origin, no trailing slash). */
  baseUrl?: string;
  /** Bearer token (null when using Cookie auth only). */
  token?: string | null;
}

interface RequestOptions {
  query?: QueryParams;
  /** JSON body (adds `Content-Type: application/json` when set). */
  body?: unknown;
}

/**
 * Client REST API client shared by `fxg hub` / `fxg node`.
 *
 * Authentication prefers the Bearer header, while same-origin requests also
 * send the role-scoped session Cookie automatically (`credentials: 'same-origin'`).
 * Connection targets switch by origin-level navigation, so cross-origin
 * requests never occur.
 */
export class ApiClient {
  readonly baseUrl: string;
  #token: string | null;

  constructor(options: ApiClientOptions = {}) {
    this.baseUrl = (options.baseUrl ?? "").replace(/\/+$/, "");
    this.#token = options.token ?? null;
  }

  setToken(token: string | null): void {
    this.#token = token;
  }

  /** Build an absolute URL for a REST API path. */
  httpUrl(path: string, query?: QueryParams): string {
    const usp = new URLSearchParams();
    for (const [key, value] of Object.entries(query ?? {})) {
      if (value === undefined || value === null || value === "") continue;
      usp.set(key, String(value));
    }
    const suffix = usp.size > 0 ? `?${usp.toString()}` : "";
    return `${this.baseUrl}${path}${suffix}`;
  }

  /** Build an absolute WebSocket URL (`http` → `ws`). */
  wsUrl(path: string): string {
    const base = this.baseUrl || (typeof location !== "undefined" ? location.origin : "");
    const url = new URL(path, base || "http://localhost");
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    return url.toString();
  }

  async #send(method: string, path: string, options: RequestOptions = {}): Promise<Response> {
    const headers: Record<string, string> = { Accept: "application/json" };
    if (options.body !== undefined) headers["Content-Type"] = "application/json";
    if (this.#token) headers.Authorization = `Bearer ${this.#token}`;

    const response = await fetch(this.httpUrl(path, options.query), {
      method,
      headers,
      body: options.body === undefined ? undefined : JSON.stringify(options.body),
      credentials: "same-origin",
      cache: "no-store",
    });

    if (!response.ok) {
      const fallback = `${method} ${path} failed: ${response.status} ${response.statusText}`;
      let body: unknown = null;
      try {
        body = await response.json();
      } catch {
        /* Use the fallback message for non-JSON errors */
      }
      throw ApiError.fromBody(response.status, body, fallback);
    }
    return response;
  }

  async #request<T>(method: string, path: string, options: RequestOptions = {}): Promise<T> {
    const response = await this.#send(method, path, options);
    if (response.status === 204) return undefined as T;
    return (await response.json()) as T;
  }

  async #requestBytes(
    method: string,
    path: string,
    options: RequestOptions = {},
  ): Promise<Uint8Array> {
    const response = await this.#send(method, path, options);
    return new Uint8Array(await response.arrayBuffer());
  }

  // ------------------------------------------------------------------
  // Auth / system
  // ------------------------------------------------------------------

  /** `GET /api/v1/system/info` */
  systemInfo(): Promise<SystemInfoResponse> {
    return this.#request("GET", "/api/v1/system/info");
  }

  /** `POST /api/v1/auth/login` (issues the session Cookie on success). */
  async authLogin(token: string): Promise<void> {
    const previous = this.#token;
    this.#token = token;
    try {
      await this.#request<undefined>("POST", "/api/v1/auth/login", {
        body: { token },
      });
    } catch (error) {
      this.#token = previous;
      throw error;
    }
  }

  /** `POST /api/v1/auth/logout` (invalidates the session Cookie). */
  authLogout(): Promise<void> {
    return this.#request("POST", "/api/v1/auth/logout", { body: {} });
  }

  /** `POST /api/v1/system/kill-switch` (emergency stop). */
  killSwitch(reason: string): Promise<KillSwitchResponse> {
    return this.#request("POST", "/api/v1/system/kill-switch", {
      body: { reason },
    });
  }

  // ------------------------------------------------------------------
  // Projects / Worktrees / Nodes
  // ------------------------------------------------------------------

  /** `GET /api/v1/projects` */
  async projects(): Promise<ProjectSummary[]> {
    const response = await this.#request<ProjectsResponse>("GET", "/api/v1/projects");
    return response.projects;
  }

  /** `GET /api/v1/projects/:id/overview` */
  /** `GET /api/v1/terminals?node_id=...` (running + recently exited terminals). */
  terminals(nodeId: string): Promise<TerminalsResponse> {
    return this.#request("GET", "/api/v1/terminals", { query: { node_id: nodeId } });
  }

  projectOverview(projectId: string): Promise<ProjectOverview> {
    return this.#request("GET", `/api/v1/projects/${encodeURIComponent(projectId)}/overview`);
  }

  /** `GET /api/v1/projects/:id/worktrees` */
  async worktrees(projectId: string): Promise<WorktreeInfo[]> {
    const response = await this.#request<WorktreesResponse>(
      "GET",
      `/api/v1/projects/${encodeURIComponent(projectId)}/worktrees`,
    );
    return response.worktrees;
  }

  /** `POST /api/v1/projects/:id/worktrees` */
  createWorktree(projectId: string, request: CreateWorktreeRequest): Promise<WorktreeInfo> {
    return this.#request("POST", `/api/v1/projects/${encodeURIComponent(projectId)}/worktrees`, {
      body: request,
    });
  }

  /** `DELETE /api/v1/projects/:id/worktrees` */
  removeWorktree(projectId: string, request: RemoveWorktreeRequest): Promise<void> {
    return this.#request("DELETE", `/api/v1/projects/${encodeURIComponent(projectId)}/worktrees`, {
      body: request,
    });
  }

  /** `POST /api/v1/projects/:id/worktrees/prune` (clean up metadata for deleted worktrees). */
  async pruneWorktrees(projectId: string, request: PruneWorktreesRequest): Promise<void> {
    await this.#request(
      "POST",
      `/api/v1/projects/${encodeURIComponent(projectId)}/worktrees/prune`,
      { body: request },
    );
  }

  /** `GET /api/v1/nodes` */
  async nodes(): Promise<NodeSummary[]> {
    const response = await this.#request<NodesResponse>("GET", "/api/v1/nodes");
    return response.nodes;
  }

  /** `GET /api/v1/diagnostics` (agent stderr tails and component health). */
  diagnostics(): Promise<DiagnosticsResponse> {
    return this.#request("GET", "/api/v1/diagnostics");
  }

  /** `GET /api/v1/nodes/:nodeId/diagnostics` (component health, counters, log path). */
  nodeDiagnostics(nodeId: string): Promise<DiagnosticsResponse> {
    return this.#request("GET", `/api/v1/nodes/${encodeURIComponent(nodeId)}/diagnostics`);
  }

  /** `POST /api/v1/nodes/:nodeId/shutdown` (graceful stop of the node process). */
  nodeShutdown(nodeId: string): Promise<ShutdownResponse> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/shutdown`);
  }

  /** `GET /api/v1/nodes/:nodeId/agents/:agentId/auth-methods` (relayed by the hub). */
  agentAuthMethods(nodeId: string, agentId: string): Promise<AgentAuthMethodsResponse> {
    return this.#request(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/auth-methods`,
    );
  }

  /** `POST /api/v1/nodes/:nodeId/agents/:agentId/login` (agent-managed methods only). */
  agentLogin(nodeId: string, agentId: string, methodId: string): Promise<AgentLoginResponse> {
    return this.#request(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/login`,
      { body: { method_id: methodId } },
    );
  }

  /** `GET /api/v1/nodes/:nodeId/agents/:agentId/management` (relayed by the hub). */
  agentManagement(nodeId: string, agentId: string): Promise<AgentManagementSnapshot> {
    return this.#request(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/management`,
    );
  }

  /** `GET /api/v1/nodes/:nodeId/agents/:agentId/usage`. */
  agentUsage(
    nodeId: string,
    agentId: string,
    localPath?: string | null,
    force = false,
  ): Promise<AgentUsageResponse> {
    return this.#request(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/usage`,
      { query: { local_path: localPath ?? undefined, force: force ? true : undefined } },
    );
  }

  /** `POST .../agents/:agentId/management/mcp/:name/connect|disconnect`. */
  agentMcpAction(
    nodeId: string,
    agentId: string,
    name: string,
    action: AgentMcpAction,
  ): Promise<AgentManagementSnapshot> {
    return this.#request(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/management/mcp/${encodeURIComponent(name)}/${action}`,
      { body: {} },
    );
  }

  /** `PUT .../agents/:agentId/management/mcp/:name`. */
  upsertAgentMcp(
    nodeId: string,
    agentId: string,
    name: string,
    definition: AgentMcpDefinition,
  ): Promise<AgentManagementSnapshot> {
    return this.#request(
      "PUT",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/management/mcp/${encodeURIComponent(name)}`,
      { body: definition },
    );
  }

  /** `DELETE .../agents/:agentId/management/mcp/:name`. */
  removeAgentMcp(nodeId: string, agentId: string, name: string): Promise<AgentManagementSnapshot> {
    return this.#request(
      "DELETE",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/management/mcp/${encodeURIComponent(name)}`,
    );
  }

  /** `GET /api/v1/nodes/:id/fs/browse` */
  browseFs(nodeId: string, path?: string): Promise<FsBrowseResponse> {
    return this.#request<FsBrowseResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/fs/browse`,
      { query: { path } },
    );
  }

  /** `GET /api/v1/nodes/:id/workspace/fs/list` */
  workspaceFsList(nodeId: string, path: string): Promise<WorkspaceFsListResponse> {
    return this.#request<WorkspaceFsListResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/fs/list`,
      { query: { path } },
    );
  }

  /** `GET /api/v1/nodes/:id/workspace/fs/file` */
  workspaceFsFile(nodeId: string, path: string): Promise<WorkspaceFileView> {
    return this.#request<WorkspaceFileView>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/fs/file`,
      { query: { path } },
    );
  }

  /** `GET /api/v1/nodes/:id/workspace/fs/search` (quick open by path). */
  workspaceFsSearch(
    nodeId: string,
    path: string,
    query: string,
    limit?: number,
  ): Promise<WorkspaceFsSearchResponse> {
    return this.#request<WorkspaceFsSearchResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/fs/search`,
      { query: { path, q: query, limit } },
    );
  }

  /** `POST /api/v1/nodes/:id/workspace/fs/write` (optimistic, atomic save). */
  workspaceFsWrite(
    nodeId: string,
    body: WorkspaceFsWriteRequest,
  ): Promise<WorkspaceFsWriteResponse> {
    return this.#request<WorkspaceFsWriteResponse>(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/fs/write`,
      { body },
    );
  }

  /** `GET /api/v1/nodes/:id/workspace/fs/grep` (literal text search). */
  workspaceFsGrep(
    nodeId: string,
    path: string,
    query: string,
    options: { caseSensitive?: boolean; limit?: number } = {},
  ): Promise<WorkspaceFsGrepResponse> {
    return this.#request<WorkspaceFsGrepResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/fs/grep`,
      {
        query: {
          path,
          q: query,
          case_sensitive: options.caseSensitive,
          limit: options.limit,
        },
      },
    );
  }

  /** `GET /api/v1/nodes/:id/workspace/git/status` */
  workspaceGitStatus(nodeId: string, path: string): Promise<WorkspaceGitStatusResponse> {
    return this.#request<WorkspaceGitStatusResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/git/status`,
      { query: { path } },
    );
  }

  /** `GET /api/v1/nodes/:id/workspace/git/diff` */
  workspaceGitDiff(
    nodeId: string,
    path: string,
    options: { scope?: DiffScope; base?: string; file?: string } = {},
  ): Promise<WorkspaceDiffResponse> {
    return this.#request<WorkspaceDiffResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/git/diff`,
      {
        query: {
          path,
          scope: options.scope ?? "uncommitted",
          base: options.base,
          file: options.file,
        },
      },
    );
  }

  /** `POST /api/v1/nodes/:id/workspace/git/commit` (stage all changes and commit). */
  workspaceGitCommit(
    nodeId: string,
    path: string,
    message: string,
  ): Promise<WorkspaceGitCommitResponse> {
    return this.#request<WorkspaceGitCommitResponse>(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/git/commit`,
      { body: { path, message } },
    );
  }

  /** `POST /api/v1/nodes/:id/workspace/git/pull` (fetch and fast-forward only). */
  workspaceGitPull(nodeId: string, path: string): Promise<WorkspaceGitSyncResponse> {
    return this.#request<WorkspaceGitSyncResponse>(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/git/pull`,
      { body: { path } },
    );
  }

  /** `POST /api/v1/nodes/:id/workspace/git/push` (never force). */
  workspaceGitPush(nodeId: string, path: string): Promise<WorkspaceGitSyncResponse> {
    return this.#request<WorkspaceGitSyncResponse>(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/workspace/git/push`,
      { body: { path } },
    );
  }

  /** `POST /api/v1/nodes/:id/projects/scan` (bulk scan / register Git repositories). */
  scanProjects(nodeId: string, request: ProjectScanRequest): Promise<ProjectScanResponse> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/projects/scan`, {
      body: request,
    });
  }

  /** `POST /api/v1/nodes/:id/projects/link` (manually link an arbitrary directory). */
  linkProject(nodeId: string, request: ProjectLinkRequest): Promise<ProjectLinkResponse> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/projects/link`, {
      body: request,
    });
  }

  /** `POST /api/v1/nodes/:id/projects/unlink` (remove this node's folder binding). */
  unlinkProject(nodeId: string, localPath: string): Promise<ProjectUnlinkResponse> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/projects/unlink`, {
      body: { local_path: localPath },
    });
  }

  /** `POST /api/v1/nodes/:id/projects/inspect` (read-only identity preview). */
  inspectProject(nodeId: string, localPath: string): Promise<ProjectPreview> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/projects/inspect`, {
      body: { local_path: localPath } satisfies ProjectPreviewRequest,
    });
  }

  /** `POST /api/v1/nodes/:id/projects/add` (auto-detect and register). */
  addProject(nodeId: string, localPath: string): Promise<ProjectPreview> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/projects/add`, {
      body: { local_path: localPath } satisfies ProjectPreviewRequest,
    });
  }

  // ------------------------------------------------------------------
  // Composer drafts
  // ------------------------------------------------------------------

  /** `GET /api/v1/drafts` (newest first) */
  async drafts(
    filter: {
      sessionId?: string | null;
      /** Only drafts without a session (the new-session screen). */
      sessionless?: boolean;
      projectId?: string | null;
      limit?: number;
    } = {},
  ): Promise<Draft[]> {
    const response = await this.#request<DraftListResponse>("GET", "/api/v1/drafts", {
      query: {
        session_id: filter.sessionId,
        sessionless: filter.sessionless,
        project_id: filter.projectId,
        limit: filter.limit,
      },
    });
    return response.drafts;
  }

  /** `POST /api/v1/drafts` */
  createDraft(request: CreateDraftRequest): Promise<Draft> {
    return this.#request("POST", "/api/v1/drafts", { body: request });
  }

  /** `GET /api/v1/drafts/:id` */
  draft(draftId: string): Promise<Draft> {
    return this.#request("GET", `/api/v1/drafts/${encodeURIComponent(draftId)}`);
  }

  /** `PATCH /api/v1/drafts/:id` (optimistic lock via `expected_revision`) */
  updateDraft(draftId: string, request: UpdateDraftRequest): Promise<Draft> {
    return this.#request("PATCH", `/api/v1/drafts/${encodeURIComponent(draftId)}`, {
      body: request,
    });
  }

  /** `DELETE /api/v1/drafts/:id` (idempotent) */
  async deleteDraft(draftId: string): Promise<void> {
    await this.#request("DELETE", `/api/v1/drafts/${encodeURIComponent(draftId)}`);
  }

  /** `POST /api/v1/drafts/blobs` (content-addressed attachment upload). */
  uploadDraftBlob(request: UploadDraftBlobRequest): Promise<UploadDraftBlobResponse> {
    return this.#request("POST", "/api/v1/drafts/blobs", { body: request });
  }

  /** `GET /api/v1/drafts/blobs/:sha256` (shared attachment bytes). */
  draftBlob(sha256: string): Promise<Uint8Array> {
    return this.#requestBytes("GET", `/api/v1/drafts/blobs/${encodeURIComponent(sha256)}`);
  }

  // ------------------------------------------------------------------
  // Sessions / approvals / search / audit
  // ------------------------------------------------------------------

  /** `GET /api/v1/sessions` (one keyset-paginated page) */
  async sessions(
    filter: {
      projectId?: string | null;
      nodeId?: string | null;
      agentId?: string | null;
      /** Comma-separated statuses (`waiting_permission,waiting_input`). */
      status?: string | null;
      /** `active` (default) / `archived` / `all` */
      archiveState?: "active" | "archived" | "all" | null;
      /** Metadata search (title / project / path / branch / agent). */
      q?: string | null;
      /** Per-project cap for grouped sidebars (`projectId` unset only). */
      perProjectLimit?: number | null;
      limit?: number;
      /** Opaque `next_cursor` of the previous page. */
      cursor?: string | null;
    } = {},
  ): Promise<SessionListResponse> {
    return await this.#request<SessionListResponse>("GET", "/api/v1/sessions", {
      query: {
        project_id: filter.projectId,
        node_id: filter.nodeId,
        agent_id: filter.agentId,
        status: filter.status,
        archive_state: filter.archiveState,
        q: filter.q,
        per_project_limit: filter.perProjectLimit,
        limit: filter.limit,
        cursor: filter.cursor,
      },
    });
  }

  /** `GET /api/v1/sessions/:id` (single session aggregate). */
  sessionDetail(sessionId: string, recentEvents = 0): Promise<SessionDetail> {
    return this.#request("GET", `/api/v1/sessions/${encodeURIComponent(sessionId)}`, {
      query: { recent_events: recentEvents },
    });
  }

  /** `POST /api/v1/sessions` (start a new session). */
  createSession(request: CreateSessionRequest): Promise<CreateSessionResponse> {
    return this.#request("POST", "/api/v1/sessions", { body: request });
  }

  /** `POST /api/v1/sessions/import` (take over an existing agent session). */
  importSession(request: SessionImportRequest): Promise<SessionImportResponse> {
    return this.#request("POST", "/api/v1/sessions/import", { body: request });
  }

  /** `GET /api/v1/sessions/external` (sessions that already exist on the agent side). */
  listExternalSessions(
    options: { nodeId?: string; agents?: string[]; force?: boolean } = {},
  ): Promise<ExternalSessionListResponse> {
    const query: QueryParams = {
      node_id: options.nodeId,
      force: options.force ?? false,
    };
    if (options.agents && options.agents.length > 0) {
      query.agent = options.agents.join(",");
    }
    return this.#request("GET", "/api/v1/sessions/external", { query });
  }

  /** `GET /api/v1/sessions/:id/events?after_cursor=...` (ascending resume batches). */
  sessionEvents(sessionId: string, afterCursor = 0, limit?: number): Promise<SessionEventBatch> {
    return this.#request("GET", `/api/v1/sessions/${encodeURIComponent(sessionId)}/events`, {
      query: { after_cursor: afterCursor, limit },
    });
  }

  /**
   * `GET /api/v1/sessions/:id/events?before_cursor=...` (newest page first).
   *
   * Omitting `beforeCursor` returns the latest page of the session (`tail=true`).
   */
  sessionEventsBefore(
    sessionId: string,
    beforeCursor: number | null = null,
    limit?: number,
  ): Promise<SessionEventBatch> {
    return this.#request("GET", `/api/v1/sessions/${encodeURIComponent(sessionId)}/events`, {
      query: beforeCursor === null ? { tail: true, limit } : { before_cursor: beforeCursor, limit },
    });
  }

  /** `GET /api/v1/sessions/:id/diff` */
  sessionDiff(
    sessionId: string,
    scope: DiffScope = "uncommitted",
    base?: string | null,
  ): Promise<WorkspaceDiffResponse> {
    return this.#request("GET", `/api/v1/sessions/${encodeURIComponent(sessionId)}/diff`, {
      query: { scope, base },
    });
  }

  /** `POST /api/v1/sessions/:id/permissions/:req_id/respond` (idempotent). */
  respondPermission(
    sessionId: string,
    requestId: string,
    request: RespondPermissionRequest,
  ): Promise<RespondPermissionResponse> {
    return this.#request(
      "POST",
      `/api/v1/sessions/${encodeURIComponent(sessionId)}/permissions/${encodeURIComponent(requestId)}/respond`,
      { body: request },
    );
  }

  /** `POST /api/v1/sessions/:id/elicitations/:elicitation_id/respond` (idempotent). */
  respondElicitation(
    sessionId: string,
    elicitationId: string,
    request: RespondElicitationRequest,
  ): Promise<RespondElicitationResponse> {
    return this.#request(
      "POST",
      `/api/v1/sessions/${encodeURIComponent(sessionId)}/elicitations/${encodeURIComponent(elicitationId)}/respond`,
      { body: request },
    );
  }

  /** `POST /api/v1/sessions/:id/resume` (resume a stopped session). */
  resumeSession(sessionId: string, request: ResumeSessionRequest): Promise<ResumeSessionResponse> {
    return this.#request("POST", `/api/v1/sessions/${encodeURIComponent(sessionId)}/resume`, {
      body: request,
    });
  }

  /** `POST /api/v1/sessions/:id/title` (rename). */
  renameSession(sessionId: string, request: SessionRenameRequest): Promise<SessionRenameResponse> {
    return this.#request("POST", `/api/v1/sessions/${encodeURIComponent(sessionId)}/title`, {
      body: request,
    });
  }

  /** `PATCH /api/v1/sessions/:id/organization` (archive / pin). */
  updateSessionOrganization(
    sessionId: string,
    request: UpdateSessionOrganizationRequest,
  ): Promise<SessionOrganizationResponse> {
    return this.#request(
      "PATCH",
      `/api/v1/sessions/${encodeURIComponent(sessionId)}/organization`,
      { body: request },
    );
  }

  /** `DELETE /api/v1/sessions/:id` (delete; erases the conversation log irreversibly). */
  deleteSession(sessionId: string): Promise<void> {
    return this.#request("DELETE", `/api/v1/sessions/${encodeURIComponent(sessionId)}`);
  }

  /** `GET /api/v1/search` (FTS5 full-text search). */
  async search(query: string, limit?: number, sessionId?: string | null): Promise<SearchHit[]> {
    const response = await this.#request<SearchResponse>("GET", "/api/v1/search", {
      query: { q: query, limit, session_id: sessionId ?? undefined },
    });
    return response.hits;
  }

  /** `GET /api/v1/audit/logs` */
  async auditLogs(limit = 100): Promise<AuditLogEntry[]> {
    const response = await this.#request<AuditLogsResponse>("GET", "/api/v1/audit/logs", {
      query: { limit },
    });
    return response.logs;
  }

  /** `GET /api/v1/nodes/:nodeId/audit/logs` (this node's own audit log). */
  async nodeAuditLogs(nodeId: string, limit = 100): Promise<AuditLogEntry[]> {
    const response = await this.#request<AuditLogsResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/audit/logs`,
      { query: { limit } },
    );
    return response.logs;
  }

  /** `POST /api/v1/push/subscribe` (register a Web Push subscription; hub only). */
  pushSubscribe(request: PushSubscribeRequest): Promise<PushSubscribeResponse> {
    return this.#request("POST", "/api/v1/push/subscribe", { body: request });
  }

  // ------------------------------------------------------------------
  // Agent management / access tokens (Phase D)
  // ------------------------------------------------------------------

  /** `POST /api/v1/nodes/:id/agents/refresh` (force-refresh the catalog) */
  refreshAgentsCatalog(nodeId: string): Promise<AgentOpResponse> {
    return this.#request("POST", `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/refresh`);
  }

  /** `PUT /api/v1/nodes/:id/agents/custom/:agent_id` (create / update a custom definition) */
  upsertCustomAgent(
    nodeId: string,
    agentId: string,
    config: CustomAgentConfig,
  ): Promise<AgentOpResponse> {
    return this.#request(
      "PUT",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/custom/${encodeURIComponent(agentId)}`,
      { body: config },
    );
  }

  /** `DELETE /api/v1/nodes/:id/agents/custom/:agent_id` (delete a custom definition) */
  removeCustomAgent(nodeId: string, agentId: string): Promise<AgentOpResponse> {
    return this.#request(
      "DELETE",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/custom/${encodeURIComponent(agentId)}`,
    );
  }

  /** `POST /api/v1/nodes/:id/agents/registry/:agent_id/import` (create a custom agent). */
  importRegistryAgent(
    nodeId: string,
    agentId: string,
    extension: string | null = null,
  ): Promise<AgentOpResponse> {
    return this.#request(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/registry/${encodeURIComponent(agentId)}/import`,
      { body: { extension } },
    );
  }

  // ------------------------------------------------------------------
  // Settings / secrets
  // ------------------------------------------------------------------

  /** `GET /api/v1/hub/settings` (hub). */
  hubSettings(): Promise<HubSettingsSnapshot> {
    return this.#request("GET", "/api/v1/hub/settings");
  }

  /** `PATCH /api/v1/hub/settings` (hub). */
  updateHubSettings(request: UpdateHubSettingsRequest): Promise<HubSettingsSnapshot> {
    return this.#request("PATCH", "/api/v1/hub/settings", { body: request });
  }

  /** `GET /api/v1/nodes/:id/settings` (node-owned, local or relayed). */
  nodeSettings(nodeId: string): Promise<NodeSettingsSnapshot> {
    return this.#request("GET", `/api/v1/nodes/${encodeURIComponent(nodeId)}/settings`);
  }

  /** `PUT /api/v1/nodes/:id/settings/pairing` (applied immediately). */
  updatePairing(nodeId: string, request: UpdatePairingRequest): Promise<NodeSettingsSnapshot> {
    return this.#request("PUT", `/api/v1/nodes/${encodeURIComponent(nodeId)}/settings/pairing`, {
      body: request,
    });
  }

  /** `DELETE /api/v1/nodes/:id/settings/pairing` (requires the observed revision). */
  clearPairing(
    nodeId: string,
    request: { expected_revision: number },
  ): Promise<NodeSettingsSnapshot> {
    return this.#request("DELETE", `/api/v1/nodes/${encodeURIComponent(nodeId)}/settings/pairing`, {
      body: request,
    });
  }

  /** `POST /api/v1/nodes/:id/settings/pairing/test` (does not save). */
  testPairing(nodeId: string, request: TestPairingRequest): Promise<HubLinkStatus> {
    return this.#request(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/settings/pairing/test`,
      { body: request },
    );
  }

  /** `PATCH /api/v1/nodes/:id/settings/node` (requires the observed revision). */
  updateNodeSettings(
    nodeId: string,
    request: UpdateNodeSettingsRequest,
  ): Promise<NodeSettingsSnapshot> {
    return this.#request("PATCH", `/api/v1/nodes/${encodeURIComponent(nodeId)}/settings/node`, {
      body: request,
    });
  }

  /** `PATCH /api/v1/nodes/:id/settings/agents` (requires the observed revision). */
  updateAgentSettings(
    nodeId: string,
    request: UpdateAgentSettingsRequest,
  ): Promise<NodeSettingsSnapshot> {
    return this.#request("PATCH", `/api/v1/nodes/${encodeURIComponent(nodeId)}/settings/agents`, {
      body: request,
    });
  }

  /** `GET /api/v1/nodes/:id/secrets` (node-owned, local or relayed). */
  nodeSecrets(nodeId: string): Promise<SecretsResponse> {
    return this.#request("GET", `/api/v1/nodes/${encodeURIComponent(nodeId)}/secrets`);
  }

  /** `PUT /api/v1/nodes/:id/secrets/:secret_id` (write-only). */
  upsertNodeSecret(
    nodeId: string,
    secretId: string,
    request: UpsertSecretRequest,
  ): Promise<SecretsResponse> {
    return this.#request(
      "PUT",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/secrets/${encodeURIComponent(secretId)}`,
      { body: request },
    );
  }

  /** `DELETE /api/v1/nodes/:id/secrets/:secret_id`. */
  deleteNodeSecret(nodeId: string, secretId: string): Promise<SecretsResponse> {
    return this.#request(
      "DELETE",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/secrets/${encodeURIComponent(secretId)}`,
    );
  }

  /** `GET /api/v1/hub/secrets` (hub-owned). */
  hubSecrets(): Promise<SecretsResponse> {
    return this.#request("GET", "/api/v1/hub/secrets");
  }

  /** `PUT /api/v1/hub/secrets/:id` (write-only). */
  upsertHubSecret(secretId: string, request: UpsertSecretRequest): Promise<SecretsResponse> {
    return this.#request("PUT", `/api/v1/hub/secrets/${encodeURIComponent(secretId)}`, {
      body: request,
    });
  }

  /** `DELETE /api/v1/hub/secrets/:id`. */
  deleteHubSecret(secretId: string): Promise<SecretsResponse> {
    return this.#request("DELETE", `/api/v1/hub/secrets/${encodeURIComponent(secretId)}`);
  }

  /** `GET /api/v1/nodes/:id/agents` (available agents + registry import candidates). */
  nodeAgentCatalog(nodeId: string): Promise<AgentsResponse> {
    return this.#request<AgentsResponse>(
      "GET",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents`,
    );
  }

  /** `GET /api/v1/nodes/:id/agents` (available agents only). */
  async nodeAgents(nodeId: string): Promise<AgentSummary[]> {
    const response = await this.nodeAgentCatalog(nodeId);
    return response.agents;
  }

  /** `POST /api/v1/nodes/:id/agents/:agentId/probe` (temporary ACP session). */
  probeAgent(
    nodeId: string,
    agentId: string,
    localPath: string,
    force = false,
    initialConfig: InitialConfig[] = [],
  ): Promise<AgentCapabilitiesPreview> {
    return this.#request<AgentCapabilitiesPreview>(
      "POST",
      `/api/v1/nodes/${encodeURIComponent(nodeId)}/agents/${encodeURIComponent(agentId)}/probe`,
      { body: { local_path: localPath, force, initial_config: initialConfig } },
    );
  }

  /** `POST /api/v1/auth/rotate-token` (regenerate the Web access token). */
  rotateAuthToken(): Promise<RotateAuthTokenResponse> {
    return this.#request("POST", "/api/v1/auth/rotate-token");
  }

  /** `GET /api/v1/nodes/tokens` (hub only). */
  async nodeTokens(): Promise<NodeTokenSummary[]> {
    const response = await this.#request<NodeTokensResponse>("GET", "/api/v1/nodes/tokens");
    return response.tokens;
  }

  /** `POST /api/v1/nodes/tokens` (issue a node pairing token; hub only). */
  issueNodeToken(request: IssueNodeTokenRequest): Promise<IssueNodeTokenResponse> {
    return this.#request("POST", "/api/v1/nodes/tokens", { body: request });
  }

  /** `DELETE /api/v1/nodes/tokens/:node_id` (revoke a node pairing token; hub only). */
  async revokeNodeToken(nodeId: string): Promise<void> {
    await this.#request("DELETE", `/api/v1/nodes/tokens/${encodeURIComponent(nodeId)}`);
  }

  // ------------------------------------------------------------------
  // Plugins (hub-only; installed on the hub, rendered in a sandboxed iframe)
  // ------------------------------------------------------------------

  /** `GET /api/v1/plugins` */
  async plugins(): Promise<PluginSummary[]> {
    const response = await this.#request<PluginListResponse>("GET", "/api/v1/plugins");
    return response.plugins;
  }

  /** `POST /api/v1/plugins/inspect` (read manifest from a local directory, no install). */
  inspectPlugin(path: string): Promise<PluginInspectResponse> {
    const request: PluginInspectRequest = { path };
    return this.#request("POST", "/api/v1/plugins/inspect", { body: request });
  }

  /** `POST /api/v1/plugins/install` (copies the plugin into the hub data dir). */
  installPlugin(request: PluginInstallRequest): Promise<PluginSummary> {
    return this.#request("POST", "/api/v1/plugins/install", { body: request });
  }

  /** `PATCH /api/v1/plugins/:plugin_id` (enable/disable, grant/revoke permissions). */
  updatePlugin(pluginId: string, request: PluginUpdateRequest): Promise<PluginSummary> {
    return this.#request("PATCH", `/api/v1/plugins/${encodeURIComponent(pluginId)}`, {
      body: request,
    });
  }

  /** `DELETE /api/v1/plugins/:plugin_id` */
  async deletePlugin(pluginId: string): Promise<void> {
    await this.#request("DELETE", `/api/v1/plugins/${encodeURIComponent(pluginId)}`);
  }

  /** `GET /api/v1/plugins/:plugin_id/ui` (self-contained HTML panel). */
  async pluginUi(pluginId: string): Promise<string> {
    const response = await this.#send("GET", `/api/v1/plugins/${encodeURIComponent(pluginId)}/ui`);
    return await response.text();
  }

  /** `GET /api/v1/plugins/:plugin_id/kv/:key` (plugin-private storage). */
  pluginKvGet(pluginId: string, key: string): Promise<PluginKvGetResponse> {
    return this.#request(
      "GET",
      `/api/v1/plugins/${encodeURIComponent(pluginId)}/kv/${encodeURIComponent(key)}`,
    );
  }

  /** `PUT /api/v1/plugins/:plugin_id/kv/:key` (plugin-private storage). */
  async pluginKvSet(pluginId: string, key: string, value: unknown): Promise<void> {
    await this.#request(
      "PUT",
      `/api/v1/plugins/${encodeURIComponent(pluginId)}/kv/${encodeURIComponent(key)}`,
      { body: { value } },
    );
  }

  /** `POST /api/v1/plugins/:plugin_id/rpc` (call a worker-registered RPC handler). */
  pluginRpc(pluginId: string, request: PluginRpcRequest): Promise<PluginRpcResponse> {
    return this.#request("POST", `/api/v1/plugins/${encodeURIComponent(pluginId)}/rpc`, {
      body: request,
    });
  }
}

/** Format a structured `CommandResult` error for UI display (`null` when absent). */
export function commandErrorMessage(error: ErrorInfo | null | undefined): string | null {
  if (!error) return null;
  return errorCodeMessage(error.code) ?? error.message ?? null;
}
