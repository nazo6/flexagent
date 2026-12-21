# 03. プロトコル・API仕様 (`fxg-protocol`)

`crates/fxg-protocol` は、Node ⇔ Hub（WebSocket）と
Client ⇔ Hub（HTTP / WebSocket）、およびノードの制御 API で共有する型を定義します。
型・enum・フィールドの正はソースと生成済み bindings です。

- プロトコル型: [`crates/fxg-protocol/src/`](../crates/fxg-protocol/src/)
- UI 用の生成型: `ui/src/lib/generated/bindings.ts`（`mise run types` で生成）
- Node ⇔ Hub のメッセージ: `crates/fxg-protocol/src/node_hub.rs`
- Client API の型: `crates/fxg-protocol/src/client_api.rs`

このドキュメントでは、型の全文コピーではなく、境界・不変条件・利用者が
誤解しやすい契約を説明します。

---

## 1. セッションイベントモデル

### 1.1 エンベロープと順序

`SessionEventEnvelope` は次の情報を持ちます。

| フィールド   | 意味                                                                   |
| :----------- | :--------------------------------------------------------------------- |
| `event_id`   | UUID v7。冪等適用と重複排除のキー。                                    |
| `session_id` | セッション ID（UUID v7）。                                             |
| `node_seq`   | セッション内の連番（1, 2, 3...）。実行ノードだけが採番し、欠番はない。 |
| `created_at` | ノードのローカル時計（Unix epoch ms）。                                |
| `payload`    | `UnifiedEventPayload`。イベント本体。                                  |

`SessionEventBatch` はイベント列と `cursor` / `first_cursor` を持ちます。`cursor` は
**配信元ストア**（`node.db` / `hub.db`）への取り込み順で、クライアントの
差分再開にだけ使います。`first_cursor` はバッチ先頭イベントの cursor で、
履歴を古い方向へページングする際の次の `before_cursor` です。接続先を変えた場合、
別ストアの `cursor` は使えません。

### 1.2 永続化の境界

- ユーザーメッセージ、ツール呼び出し、承認 / 質問、状態変化などの離散イベントは
  発生時に永続化する。
- `AgentMessage` / `AgentThought` はストリーミング中に `LiveStreamDelta`（テキストのみ）として
  メモリ配信し、完成した `is_complete = true` のイベントだけを永続化する。非テキストの `Image` / `Audio` / `Resource(blob)` は 10 MiB を超える場合メタデータ（ファイル名・MIME・サイズ）のみを保持し、`Resource(text)` は本文にインライン展開する（そのため添付は完了イベント確定時にのみタイムラインに現れる）。
- `TerminalInput` はエフェメラルで、イベントログには永続化しない。
- `TerminalOutput` は 1 つのターミナルにつき複数回記録する。各イベントは
  **前回のイベント以降に増えたバイト列だけ**を持ち、UI は追記する。
  開始イベント（出力なし / `running = true`）、ターン終了時のスナップショット
  （実行中のコマンドのみ / `running = true`）、終了イベント（`running = false`、
  exit code）の順に流れる。ライブ配信は `LiveStreamDelta` で行い、DB には
  上記イベントだけを保存する。
- `LiveStreamDelta` は再接続時にリプレイしない。

### 1.3 イベント種別と投影

イベント種別の正は `UnifiedEventPayload::event_type()` と
`crates/fxg-protocol/src/common/audit.rs` の `EventType` です。主なイベントは
次のとおりです。

| イベント                                     | 用途 / ハブ側の投影                                                                                                                                  |
| :------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SessionCreated`                             | セッション生成（`node_seq = 1`）。`sessions` 行の生成源。                                                                                            |
| `SessionTitleChanged`                        | タイトル変更。`sessions.title`。                                                                                                                     |
| `SessionPermissionPolicyChanged`             | 承認ポリシー変更。`sessions.permission_policy`。                                                                                                     |
| `SessionAgentBound`                          | ACP セッション確立。`sessions.agent_session_id`。                                                                                                    |
| `UserMessage`                                | ユーザーのプロンプト（添付・`client_source` を含む）。                                                                                               |
| `AgentMessage` / `AgentThought`              | エージェントの返答 / 思考。完成イベントだけを永続化し、画像などの非 Text ブロックは添付として同梱する。                                              |
| `ToolCall`                                   | ツール呼び出しと Diff。同一 `tool_call_id` の追記で状態更新。                                                                                        |
| `PlanUpdate`                                 | 実行計画（ACP Plan）。                                                                                                                               |
| `PermissionRequest` / `PermissionResolved`   | 承認リクエストと解決。`permission_requests` の投影（同一セッションに複数の未解決承認/質問がある間は、1件解決しても他が残る限り待ち状態を維持する）。 |
| `ElicitationRequest` / `ElicitationResolved` | 構造化入力と解決。`elicitation_requests` の投影。                                                                                                    |
| `TerminalOutput`                             | ターミナル出力。FTS の `searchable_text` からは除外。                                                                                                |
| `CapabilitiesUpdated`                        | モード・コマンド・設定。`sessions.current_mode` などの投影。                                                                                         |
| `UsageUpdated`                               | コンテキスト使用量・コスト。`sessions.usage_json`（最新値）。                                                                                        |
| `SubagentUpdated`                            | 子セッションの作成・状態更新。`sessions` 行は作らない。                                                                                              |
| `SubagentMessage`                            | 親子間メッセージ。送信元 / 宛先で方向を保持する。                                                                                                    |
| `TurnEnded`                                  | 正常終了以外のターン終了理由。                                                                                                                       |
| `CompactionUpdated`                          | コンテキスト圧縮の進行状況。                                                                                                                         |
| `StatusChanged`                              | セッション状態。`sessions.status`。                                                                                                                  |
| `SessionReverted`                            | 会話を戻した境界（`up_to_node_seq` / `files`）。UI は境界以降を非表示にする。                                                                        |
| `SessionDeleted`                             | 削除 tombstone。本文イベントと承認 / 質問をパージする。                                                                                              |

### 1.4 制御アクション

`SessionControlAction` は `set_mode` / `set_config` / `set_permission_policy` /
`revert` / `compact` / `cancel` / `kill_terminal` / `kill` / `dispose` を持ちます。

- `set_mode` / `set_config` / `set_permission_policy`: モード・設定・承認ポリシーを
  変更する。停止中 (未レジューム) のセッションでも受け付け、モード・設定は次回の
  レジューム時にエージェントへ再適用される。
- `revert`: 指定した `up_to_node_seq` まで会話を戻す。native driver では
  `files = true` により workspace のファイルも復元でき、`SessionReverted` が
  記録される。
- `compact`: エージェントのコンテキストを手動で圧縮する。
- `cancel`: 実行中のターンだけを中断する。協調的な中断であり、エージェントが
  実行中のツールを止めるかはエージェント側の判断に委ねる。
- `kill_terminal`: エージェントが開始した 1 つのターミナル（ACP
  `terminal/*`）を終了する。ターンを跨いで動き続けるバックグラウンドコマンドを
  セッションを止めずに終わらせる唯一の経路で、終了時は通常の終了と同じ
  `TerminalOutput`（exit code 付き）が記録される。
- `kill`: セッションを終了し、エージェントプロセスを再利用プールへ返す。
- `dispose`: セッションとプロセスツリーを強制終了する。

### 1.5 エラー

`ErrorCode` の全 variant と UI 文言の対応は `ErrorCode::ALL` と
`ui/messages/en.json` の契約テストで検証します。
`ErrorInfo` は `code` / `message` / `params` / `details` / `retryable` /
`recovery` / `data_safety` / `request_id` / `docs` を運びます。REST のエラー本文は
`{ "error": { "code", "message", ... } }`、WS は
`{ "op": "error", "error": { ... } }` で、`error` の中身は同じ `ErrorInfo` です。
REST 応答には `x-request-id` ヘッダが付与され、ログ相関に使われます。
クライアント側のエラー分類は本文の `error.code` を使います。

### 1.6 サブエージェント (subagent) セッション

サブエージェントは fxg の独立セッションではありません。親セッションの
イベントストリームに、子セッション由来のイベントとしてタグ付きで混在させます。
ACP 標準の subagents RFD と OpenCode native の子セッションは
どちらも同じ正規化イベントへ変換し、UI は発生元を意識しません。

不変条件:

- `SubagentUpdated` は子セッションの作成・メタデータ更新・状態を表す。
  同じ `child_session_id` への追記で更新し、最初のイベントは必ず子の
  他のイベントより先に永続化される。
- 子に由来する `AgentMessage` / `AgentThought` / `ToolCall` /
  `PermissionRequest` / `ElicitationRequest` / `TerminalOutput` /
  `PlanUpdate` / `UsageUpdated` は `subagent_id` を持つ。`subagent_id` の
  ないイベントは親セッションのものとして扱う。
- 子のイベントは親の `sessions` 投影（`status` / `usage_json` /
  `current_mode` / `title`）を書き換えない。親の投影は `subagent_id` を
  持たないイベントだけで更新する。
- サブエージェントは `sessions` 行を持たず、`session/list` にも現れない。
  親セッションをアーカイブ・削除したときは、子のイベントも同じログとして
  扱う。
- `SubagentMessage` は親子間のメッセージを表し、送信元・宛先の
  `session_id` で方向を保持する。ストリーミング中は delta として配信し、
  完成したイベントだけを永続化する（`AgentMessage` と同じ境界）。
- 再接続・ハブ同期・リプレイは通常のイベント列と同じ経路を使う。UI は
  `SubagentUpdated` と `subagent_id` から子のツリーとタイムラインを
  再構築する。

正規化の発生源:

- ACP 標準の `subagents` RFD: 親セッション宛の `subagent_update`、
  子セッション宛の `session/update`、`session_message` /
  `session_message_chunk`。
- OpenCode native: `/api/event` の `session.created` / `session.renamed` /
  `session.execution.*` から子を登録・更新し、子セッションのイベントを
  `subagent_id` 付きで正規化する。

ACP は `crates/fxg-agent/src/acp/mapping/`、OpenCode native は
`crates/fxg-agent/src/opencode/mapping.rs` で同じイベントへ変換します。
型の正は `crates/fxg-protocol/src/events.rs`、UI の型は生成済み
`ui/src/lib/generated/bindings.ts` です。

---

## 2. Node ⇔ Hub 間プロトコル

常駐ノードはハブへ Outbound WebSocket で接続し、`NodeToHubMsg` /
`HubToNodeMsg` をやり取りします。メッセージ型の正は
`crates/fxg-protocol/src/node_hub.rs` です。

### 2.1 トランスポートとバージョン

- **WebSocket**: `wss://<hub-host>/api/v1/node/ws`。
  `Authorization: Bearer <NODE_TOKEN>` で認証し、`NodeHello.node_id` が
  トークン発行対象と一致することを検証する。
- `NodeHello.protocol_version` は `PROTOCOL_VERSION`。ハブはバージョンが一致しない
  ノードに対して `HelloRejected` を返して接続を拒否する。ノードとハブは同一 `fxg` リリースで同時に更新する。

### 2.2 メッセージの分類

- **同期・ストリーム**: `EventBatchPush` / `EventBatchAck`、`ResyncRequest`、
  `ListSessionSyncStates` / `SessionSyncStates`、`LiveStreamDelta`、`PtyOutput` /
  `PtyExit` / `PtyError`。
  `ResyncRequest` 由来の再送は `EventBatchPush.resync = true` とし、Web Push を
  抑止する。
- **Web ターミナル**: `PtySpawn` / `PtyOpened` / `PtyOpenFailed`、`PtyAttach` /
  `PtyDetach`、`PtyInput` / `PtyResize` / `PtyKill`。`PtySpawn` は workspace と
  `terminal_id` の組に対して冪等で、既存のターミナルがあれば
  `PtyOpened.attached = true` を返す。
- **セッションコマンド**: `StartSession`、`SendPrompt`、`RespondPermission`、
  `RespondElicitation`、`ControlSession`。結果は `CommandResult`。
- **汎用 Node RPC**: `NodeRpc` / `NodeRpcResult`。Git、Worktree、プロジェクト、
  エージェント、設定、秘密、セッションのライフサイクルを扱う。
- **ライフサイクル**: `KillAllSessions`。

`NodeHello` は `state_revision` と `projects_complete` を含む全量スナップショットです。
`projects_complete = true` のときだけ、今回のレポートに含まれないバインディングを
prune します。セッション同期状態は `NodeHello` に詰め込まず、ハブからの
`ListSessionSyncStates { after_session_id, limit }` にノードが
`SessionSyncStates { sessions, next }` で応答するページングで取得します。ハブは
`next = None` になるまで次ページを要求し、各ページで `ResyncRequest` の対象を計算します
（セッション数に固定上限はない）。

### 2.3 汎用 Node RPC

`NodeRpcRequest` は操作ごとの個別メソッドを増やさず、カテゴリごとにまとめています。
タイムアウトは `NodeRpcRequest::timeout()` が正です。

| カテゴリ       | 主な操作                                                                                                                                                                                                          |
| :------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Workspace      | `WorkspaceFsList` / `WorkspaceFsFile` / `WorkspaceFsWrite` / `WorkspaceFsGrep` / `WorkspaceFsSearch` / `WorkspaceGitStatus` / `WorkspaceGitDiff` / `WorkspaceGitCommit` / `WorkspaceGitPull` / `WorkspaceGitPush` |
| Git / Worktree | `GetGitDiff` / `ManageWorktree`（add / remove / prune）                                                                                                                                                           |
| プロジェクト   | `InspectProject` / `AddProject` / `ProjectScan` / `ProjectLink` / `UnlinkProject`                                                                                                                                 |
| エージェント   | `ListAgents` / `ProbeAgentConfig` / `ManageAgent` / `AgentManagement` / `AgentUsage` / `ImportSession` / `ListExternalSessions`                                                                                   |
| 設定           | `GetNodeSettings` / `UpdateNodeSettings` / `UpdateAgentSettings` / `UpdatePairing` / `ClearPairing` / `TestPairing`                                                                                               |
| 秘密           | `GetSecrets` / `UpsertSecret` / `DeleteSecret`                                                                                                                                                                    |
| セッション     | `ResumeSession` / `RenameSession` / `DeleteSession`                                                                                                                                                               |
| ターミナル     | `ListTerminals`                                                                                                                                                                                                   |
| 診断・管理     | `Diagnostics` / `ListAuditLogs` / `Shutdown`                                                                                                                                                                      |

`NodeRpcRequest::Shutdown` は RPC 応答をハブへ返した後に WS を閉じるため `request_shutdown()` を 500ms 遅延させる。`POST .../agents/:agent_id/login` は OAuth などの `authenticate` 完了を待つため最大 120 秒の同期ブロッキングとなる。

成功時は `NodeRpcOutcome::Ok { response }`、失敗時は
`NodeRpcOutcome::Err { error: ErrorInfo }` を返します。ハブは `ErrorCode` を
文字列に潰さず、HTTP 境界で status に変換します。

---

## 3. Client API

Client API はハブだけが実装します。ノードは loopback の制御 API（§4）だけを
待ち受け、製品 API のパスは 404 になります。型の正は
`crates/fxg-protocol/src/client_api.rs` です。

### 3.0 セキュリティ

クライアント面（REST / Client WS / PTY WS / Push）は**ハブのみ**が提供します。
ノードは loopback の制御 API だけを待ち受けます（[§4](#4-cli--node-制御-api)）。

- `Authorization: Bearer <auth_token>` または
  `Cookie: fxg_session_hub=<token>; HttpOnly; SameSite=Strict; Path=/; Max-Age=<30日>`。
  サーバー側にセッションの有効期限はなく、トークンを再生成するまで有効。ブラウザ側の
  セッション Cookie ではなく `Max-Age` 付きで永続化する。
- 認証不要: `GET /healthz`、`GET /readyz`。
- `Host` ヘッダ検証（DNS Rebinding 対策）と、WebSocket の `Origin` 検証
  （CSWSH 対策）。
- 監査ログは、セッション起動、承認 / 質問の解決、kill switch、ノード停止、
  Worktree 操作、プロジェクト紐付け、エージェント管理、ノードトークン、
  認証トークン再生成、設定更新、ペアリング、秘密管理、プラグインの
  インストール / 更新 / アンインストールを
  記録する。プロンプト送信は `UserMessage` イベントとして `session_events` に残す。

### 3.1 REST API

以下はリソースごとの概要です。パス・リクエスト / レスポンス型の正は
`crates/fxg-hub/src/api/` と `crates/fxg-protocol/src/client_api.rs` です。

#### システム / 認証

| Method / Path                        | 内容                                                                                   |
| :----------------------------------- | :------------------------------------------------------------------------------------- |
| `GET /api/v1/system/info`            | `version` / `vapid_public_key` / `latest_event_cursor`。                               |
| `GET /healthz` / `GET /readyz`       | 認証不要の liveness / readiness。                                                      |
| `GET /api/v1/diagnostics`            | エージェント stderr、ログパス、コンポーネントヘルス、配信カウンタ。                    |
| `POST /api/v1/auth/login` / `logout` | トークン入力と Cookie 発行 / 失効。                                                    |
| `POST /api/v1/auth/rotate-token`     | クライアント認証トークンを再生成。                                                     |
| `GET/PATCH /api/v1/hub/settings`     | ハブ設定（VAPID subject）。                                                            |
| `POST /api/v1/system/kill-switch`    | `{ reason }`。全ノードへ `KillAllSessions` を配信し、`{ notified_nodes }` を返す。     |
| `POST /api/v1/system/shutdown`       | ハブの graceful shutdown。ノードは制御 API の `POST /api/v1/control/shutdown` を使う。 |

#### プラグイン（ハブのみ）

型の正は `crates/fxg-protocol/src/plugin.rs` です。プラグインはハブにだけ
インストールされ、マニフェストは `plugin.json`（`ui.entry` / `worker.entry` として
宣言したファイルのみをサイズ上限付きでコピーする）。`ui` / `worker` /
`capabilities` の宣言から要求権限を導出し、付与権限はインストール時にその部分集合
として選び、後から `PATCH` で取り消せる。`permissions` を直接書く旧形式は受け付けない。

| Method / Path                                | 内容                                                                                                                                                                                |
| :------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/plugins`                        | インストール済みプラグインの一覧（マニフェスト・導出した要求権限・付与権限・有効状態）。                                                                                            |
| `POST /api/v1/plugins/inspect`               | `{ path }` のローカルディレクトリから `plugin.json` を読み検証（インストールしない）。`{ manifest, requested_permissions }` を返す。                                                |
| `POST /api/v1/plugins/install`               | `{ path, granted_permissions }`。宣言ファイルをコピーして登録（`201`）。未要求の権限や他プラグインと重複する chat block 言語は拒否。                                                |
| `PATCH /api/v1/plugins/:plugin_id`           | `{ enabled?, granted_permissions? }`。有効化 / 権限変更（要求権限の部分集合のみ）。                                                                                                 |
| `DELETE /api/v1/plugins/:plugin_id`          | 台帳・KV・プラグインディレクトリを削除（`204`）。                                                                                                                                   |
| `GET /api/v1/plugins/:plugin_id/ui`          | 有効かつ `ui.panel`、または `ui.chat_block`（chat block 宣言あり）付与済みのとき宣言 UI を `text/html` で返す。CSP は `default-src 'none'; connect-src 'none'` を含み、`no-store`。 |
| `GET/PUT /api/v1/plugins/:plugin_id/kv/:key` | プラグイン専用 KV（JSON 値、64 KiB 上限）。有効かつ `storage` 付与済みのときのみ。                                                                                                  |
| `POST /api/v1/plugins/:plugin_id/rpc`        | `{ method, params }`。有効・`background` 付与済みで worker が動いているとき、`fxg.rpc.handle` 登録済みの同期 handler を呼ぶ。引数 64 KiB / 結果 256 KiB / 1.5 秒タイムアウト。      |

ハブ API は他のエンドポイントと同じトークン認証・Host 検証の対象。KV・RPC・UI 配信は
サーバー側でも付与権限と有効状態を検査する。ホストブリッジ経由のセッション読み取りや
`composer.queue` は Web UI 側でも付与権限を検査する。

マニフェストは `ui`（`title`、`entry`、`chat_blocks`）、`worker`（`runtime`、
`entry`、`events`、`hooks`）、`capabilities`（`storage`、`sessions`、`composer`）で
構成する。PoC の `worker.runtime` は `quickjs` のみ、イベントは
`session.event_appended`、フックは `prompt.before_send` のみを扱う。UI は
`ui.panel`、chat block は `ui.chat_block`、worker は `background`、イベント購読は
`events.subscribe`、フックは `hooks.prompt.before_send`、KV は `storage`、
セッション読み取りは `sessions.read`、コンポーザー追記は `composer.queue` の
権限に対応する。イベント配信は fire-and-forget、`prompt.before_send` は
タイムアウト/失敗時に許可する。イベント適用の途中で履歴を書き換えるフックは持たない。

#### プロジェクト / Worktree / ノード

| Method / Path                                                      | 内容                                                                                                                                                   |
| :----------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/projects`                                             | 論理プロジェクトとノード / Worktree バインディング。`has_sessions` は非削除セッションの有無（アーカイブ済みも含む）。                                  |
| `GET /api/v1/projects/:project_id/overview`                        | Project Home 用の読み取りモデル。binding と session-only の workspace、status 別 session counts、最新セッション、node online、Needs attention を返す。 |
| `GET/POST/DELETE /api/v1/projects/:project_id/worktrees`           | 一覧 / 作成 / 削除。DELETE は body `{ node_id, path, force }`。                                                                                        |
| `POST /api/v1/projects/:project_id/worktrees/prune`                | `git worktree prune`。body `{ node_id }`。                                                                                                             |
| `POST /api/v1/nodes/:node_id/projects/inspect`                     | パスのプロジェクト同一性を読み取り専用で解決。                                                                                                         |
| `POST /api/v1/nodes/:node_id/projects/add`                         | パスを検出してバインディングを登録。                                                                                                                   |
| `POST /api/v1/nodes/:node_id/projects/scan`                        | ディレクトリ配下を一括スキャン。                                                                                                                       |
| `POST /api/v1/nodes/:node_id/projects/link`                        | 任意ディレクトリを論理プロジェクトへ手動紐付け。                                                                                                       |
| `POST /api/v1/nodes/:node_id/projects/unlink`                      | バインディングを削除。                                                                                                                                 |
| `GET /api/v1/nodes`                                                | ノード一覧、オンライン状態、利用可能エージェント。                                                                                                     |
| `GET /api/v1/nodes/:node_id/fs/browse`                             | ノードのファイルシステム閲覧（フォルダピッカー用）。                                                                                                   |
| `GET /api/v1/nodes/:node_id/workspace/fs/list`                     | 登録済み workspace 内のディレクトリ一覧。                                                                                                              |
| `GET /api/v1/nodes/:node_id/workspace/fs/file`                     | workspace 内のファイル内容（テキスト / 画像 / バイナリ / 大きすぎる）。                                                                                |
| `GET /api/v1/nodes/:node_id/workspace/fs/search`                   | workspace 内のファイル名クイックオープン（相対パスの部分一致、`q` / `limit`）。                                                                        |
| `POST /api/v1/nodes/:node_id/workspace/fs/write`                   | workspace 内のテキスト保存。`expected_content_hash` による楽観ロック、原子的置換。                                                                     |
| `GET /api/v1/nodes/:node_id/workspace/fs/grep`                     | workspace のテキスト検索（リテラル、`q` / `case_sensitive` / `limit`）。ignore 規則に従い上限で打ち切る。                                              |
| `GET /api/v1/nodes/:node_id/workspace/git/status`                  | workspace の `git status`（branch / HEAD commit / ahead / behind / 変更一覧）。                                                                        |
| `GET /api/v1/nodes/:node_id/workspace/git/diff`                    | workspace または 1 ファイルの diff（scope / base / file）。                                                                                            |
| `POST /api/v1/nodes/:node_id/workspace/git/commit`                 | worktree の全変更を stage して 1 コミット作成。                                                                                                        |
| `POST /api/v1/nodes/:node_id/workspace/git/pull`                   | upstream を fetch し fast-forward のみ。                                                                                                               |
| `POST /api/v1/nodes/:node_id/workspace/git/push`                   | 現在のブランチを push（force なし、初回は `origin` に upstream 設定）。                                                                                |
| `GET /api/v1/nodes/:node_id/settings`                              | ノード設定スナップショット（トークン値は返さない）。                                                                                                   |
| `PATCH /api/v1/nodes/:node_id/settings/node` / `.../agents`        | ノード所有設定の更新。                                                                                                                                 |
| `PUT/DELETE /api/v1/nodes/:node_id/settings/pairing`               | ハブ接続先の保存 / 解除。                                                                                                                              |
| `POST /api/v1/nodes/:node_id/settings/pairing/test`                | 保存せずに WebSocket ハンドシェイクを試す。                                                                                                            |
| `GET /api/v1/nodes/:node_id/secrets` / `PUT/DELETE .../:secret_id` | ノード所有の秘密メタデータ。値は返さない。                                                                                                             |
| `GET /api/v1/hub/secrets` / `PUT/DELETE .../:secret_id`            | ハブ所有の秘密メタデータ。                                                                                                                             |
| `GET /api/v1/nodes/tokens` / `POST` / `DELETE .../:node_id`        | ノード個別トークンの一覧 / 発行 / 失効（ハブのみ）。発行・失効はそのノードの接続中 WebSocket を即時切断する。                                          |
| `GET /api/v1/nodes/:node_id/diagnostics`                           | 指定ノードの診断（component health / counters / log path）。                                                                                           |
| `GET /api/v1/nodes/:node_id/audit/logs`                            | 指定ノードの監査ログ。                                                                                                                                 |
| `POST /api/v1/nodes/:node_id/shutdown`                             | 指定ノードの graceful shutdown。                                                                                                                       |

`ProjectSummary` はプロジェクト全体の表示用集計として `running_session_count` /
`waiting_session_count` / `error_session_count` を持つ。running / waiting はアーカイブ済みも
含み、error は未アーカイブの error のみを数える（Needs attention の件数）。
`GET /api/v1/projects/:project_id/overview` の `WorkspaceSessionCounts` は binding 単位で
同じ規則の集計と `total` / `archived` を返す。dirty / ahead / behind はノード固有のため
overview には含めず、必要時に worktree API で取得する。

`workspace/*` はハブ経由でも利用できます。ハブは要求を対象ノードへ中継し、
ノード側で同じ検証を行います。パスは登録済み workspace
（`project_node_bindings` / `project_path_links` / セッションの作業ディレクトリ）から
解決した access root（Git の worktree toplevel、非 Git ならそのディレクトリ）の
配下だけを許可し、`.git` とシンボリックリンク経由の脱出を拒否します。
読み取りは UTF-8 / 2 MiB までで、バイナリと超過は正常系の列挙として返します。
画像プレビューは拡張子判定のみで（MIME スニッフィングなし）、スクリプト実行 (XSS) を避けるため SVG は除外しテキストとして扱います。
`workspace/fs/list` は `.git` を除外しディレクトリ優先で最大 2,000 件、`workspace/fs/search` は 200 件（Git リポジトリは `git ls-files -z --cached --others --exclude-standard`、非 Git は `.git` / `node_modules` / `target` を除外し `..` を拒否）、`workspace/git/status` は最大 5,000 件で打ち切ります。
保存 (`workspace/fs/write`) は同じ 2 MiB までの UTF-8 テキスト（NUL バイト拒否）に限り、`expected_content_hash` が
最後に読んだ内容と一致するときだけ受理します（新規作成は `null`、既存パスなら
競合）。書き込みは同一ディレクトリの一時ファイル + rename で原子的に置換し（既存ファイルのパーミッションを引き継ぎ）、
シンボリックリンクのターゲットへは書き込みません。テキスト検索 (`workspace/fs/grep`) はリテラル一致で、
リポジトリの ignore 規則に従いつつバイナリと 2 MiB 超を除外し 1 行 400 バイト・200 行 / 20,000 ファイルで打ち切ります。
`workspace/git/commit` は空・NUL・64 KiB 超のメッセージと変更なし (`INVALID_STATE`) を拒否し（hook を考慮し 120 秒タイムアウト）、`pull` / `push` は `GIT_TERMINAL_PROMPT=0` + `kill_on_drop(true)`（120 秒タイムアウト）を強制し、監査ログにはコミット本文やリモート URL / 資格情報を残しません。
ハブの認証トークンは全ノードの workspace を読み書きできるため、ハブは
信頼できるネットワーク（LAN / Tailscale 等）に置いてください。

#### エージェント

| Method / Path                                                  | 内容                                               |
| :------------------------------------------------------------- | :------------------------------------------------- |
| `GET /api/v1/nodes/:node_id/agents`                            | 指定ノードのカタログと Registry。                  |
| `POST /api/v1/nodes/:node_id/agents/refresh`                   | Registry キャッシュを更新。                        |
| `POST /api/v1/nodes/:node_id/agents/:agent_id/probe`           | 一時 ACP セッションで能力を取得。                  |
| `GET /api/v1/nodes/:node_id/agents/:agent_id/auth-methods`     | エージェントが広告する認証方法を取得。             |
| `POST /api/v1/nodes/:node_id/agents/:agent_id/login`           | agent 型の認証方法を実行（terminal 型は拒否）。    |
| `PUT/DELETE /api/v1/nodes/:node_id/agents/custom/:agent_id`    | カスタム ACP エージェント定義の作成・更新 / 削除。 |
| `POST /api/v1/nodes/:node_id/agents/registry/:agent_id/import` | Registry エントリを custom 定義として保存。        |

#### エージェントネイティブ管理（ノード API / ハブ中継）

`AgentManagement` を実装するエージェント（現在は Tier 3 の `opencode`）は、
セッションプロトコル外の設定情報を共通 API で公開する。ハブは
`NodeRpcRequest::AgentManagement` 系で対象ノードへ中継し、credential の
値は決して返さない。

| Method / Path                                                               | 内容                                                    |
| :-------------------------------------------------------------------------- | :------------------------------------------------------ |
| `GET /api/v1/nodes/:node_id/agents/:agent_id/management`                    | agents / models / providers / MCP / skills / commands。 |
| `PUT/DELETE /api/v1/nodes/:node_id/agents/:agent_id/management/mcp/:name`   | MCP 定義の追加・更新 / 削除。                           |
| `POST /api/v1/nodes/:node_id/agents/:agent_id/management/mcp/:name/:action` | `connect` / `disconnect`。                              |

#### エージェント利用上限

`GET /api/v1/nodes/:node_id/agents/:agent_id/usage?local_path=<path>` は、
エージェントの契約・アカウントに紐づく利用上限を返す。`force=true` は
driver 側のキャッシュを無視する（UI の明示的な Refresh 用）。レスポンスは
`AgentUsageResponse { usage: AgentUsageLimits | null }` で、未対応・未ログイン・
取得失敗時は `usage: null` とする（UI はメーターを隠す）。

`AgentUsageLimits` は **source → group → window** の3層で、何の上限かを
常に識別できるようにする。

- `source`: 契約・プラン（例: `OpenCode Go`, `Antigravity`）。`id` / `label` /
  `plan` / `account` / `icon` を持ち、`plan` は取得できた場合だけ入れる。
- `group`: 対象範囲（例: `Go allowance`, `Gemini Models`）。`label` は
  エージェントが返す表示名をそのまま保持する。
- `window`: 期間。`UsageWindowKind` は `rolling_5h` / `5h` / `weekly` /
  `monthly` / `budget` と未知値を持つ。未知値は `label` で表示する。
  `used_fraction` は使用率（0.0–1.0）に正規化し、残量は UI 側で
  `1 - used_fraction` として導出する。

ハブ経由の場合は `NodeRpcRequest::AgentUsage` でノードに中継する。ローカル
ノードの API は同じ経路を in-process で実行する。

#### セッション

| Method / Path                                                    | 内容                                                                                                                                                                                                                                                                                                                                                                                             |
| :--------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/sessions`                                           | 一覧。`project_id` / `node_id` / `agent_id` / `status`（カンマ区切り可）/ `archive_state`（`active` / `archived` / `all`、既定 `active`）/ `q`（メタデータ検索）/ `per_project_limit` / `limit`（既定 100）/ `cursor`。応答の `next_cursor` を次の `cursor` に渡してページングする。`project_cursors` はページに含まれるプロジェクトごとの続きカーソルで、プロジェクト単位の追加読み込みに使う。 |
| `POST /api/v1/sessions`                                          | 新規セッション（常駐ノード / Worktree / Fork）。                                                                                                                                                                                                                                                                                                                                                 |
| `GET /api/v1/sessions/:id`                                       | 詳細。`recent_events`（既定 20、最大 500）。                                                                                                                                                                                                                                                                                                                                                     |
| `GET /api/v1/sessions/:id/events`                                | 履歴。`after_cursor` / `before_cursor` / `tail`（最新ページ）/ `limit`。                                                                                                                                                                                                                                                                                                                         |
| `POST /api/v1/sessions/:id/prompt`                               | `{ command_id, input, client_source }`。`CommandResult`。                                                                                                                                                                                                                                                                                                                                        |
| `POST /api/v1/sessions/:id/control`                              | `{ command_id, action }`。`CommandResult`。                                                                                                                                                                                                                                                                                                                                                      |
| `GET /api/v1/sessions/:id/diff`                                  | `scope=uncommitted` / `scope=branch_base`。                                                                                                                                                                                                                                                                                                                                                      |
| `POST /api/v1/sessions/import`                                   | 既存エージェントセッションの取り込み（`mirror_history` で履歴を複製）。                                                                                                                                                                                                                                                                                                                          |
| `GET /api/v1/sessions/external`                                  | エージェント側のセッション一覧（取り込み済みも含む。`node_id` / `agent` / `force`）。                                                                                                                                                                                                                                                                                                            |
| `POST /api/v1/sessions/:id/permissions/:request_id/respond`      | 承認応答。解決済みは `200 { already_resolved: true }`。                                                                                                                                                                                                                                                                                                                                          |
| `POST /api/v1/sessions/:id/elicitations/:elicitation_id/respond` | 質問応答。解決済みは `200 { already_resolved: true }`。                                                                                                                                                                                                                                                                                                                                          |
| `POST /api/v1/sessions/:id/resume`                               | 停止セッションの再開。                                                                                                                                                                                                                                                                                                                                                                           |
| `POST /api/v1/sessions/:id/title`                                | タイトル変更。                                                                                                                                                                                                                                                                                                                                                                                   |
| `PATCH /api/v1/sessions/:id/organization`                        | アーカイブ / Pin。`{ archived?, pinned? }`（省略したフィールドは変更しない）。Archive 時に自動 Unpin、Archive 済みへの Pin は `INVALID_STATE`。ハブのみが実装する（ノードは持たない）。                                                                                                                                                                                                          |
| `DELETE /api/v1/sessions/:id`                                    | 削除（tombstone）。                                                                                                                                                                                                                                                                                                                                                                              |

セッション一覧の並びは `archive_state` で変わる。`active` / `all` は
Pin 済み (`pinned_at IS NOT NULL`) を先頭に、`updated_at` 降順 → `session_id`
昇順。`archived` は `archived_at` 降順 → `session_id` 昇順。フィルタと `limit`
は DB 側で適用し、`has_more` は `limit + 1` 件取得で判定する。`per_project_limit`
指定時はウィンドウ関数で各プロジェクトの先頭 N 件を切り出す。`project_cursors` は
ページに含まれるプロジェクトだけを持ち、`next_cursor = null` はそのプロジェクト
が全件読み込み済み、エントリなしは「このページに含まれない（続きは不明）」を
意味する。

#### 下書き

| Method / Path                      | 内容                                                                                                               |
| :--------------------------------- | :----------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/drafts`               | 一覧。`session_id` / `sessionless=true` / `project_id` / `limit`（既定 200）。`updated_at` 降順。                  |
| `POST /api/v1/drafts`              | 作成。`draft_id` はサーバーが UUID v7 で採番する。                                                                 |
| `GET /api/v1/drafts/:id`           | 単体取得。                                                                                                         |
| `PATCH /api/v1/drafts/:id`         | 全置換。`expected_revision` が一致しない場合は `409 REVISION_MISMATCH`。                                           |
| `DELETE /api/v1/drafts/:id`        | 論理削除（冪等、`204`）。30 日後に物理削除される。                                                                 |
| `POST /api/v1/drafts/blobs`        | 共有添付（`image/*`、最大 10 MiB）を content-addressed blob としてアップロードし `{ sha256, size_bytes }` を返す。 |
| `GET /api/v1/drafts/blobs/:sha256` | 共有添付の実体をバイト列で取得する。                                                                               |

下書きはセッションのイベントログには載せない（[`docs/02`](./02-database-schema.md) §1.3）。
認証・`Host` / `Origin` 検証は他のエンドポイントと同じ。本文はクライアントが
デバウンスして保存し、変更は Client WS の `DraftChanged` で接続中の端末へ通知する
（詳細は §3.2）。添付の `attachments` はメタデータ（`file_name` / `mime_type` /
`size_bytes` / `sha256` など）で、共有画像の実体は blob API に置く。`data_b64` は
下書き行に保存しない。有効な下書きは最大 500 件、本文は UTF-8 で 1 MiB までで、
超過や保存時の制限違反は `400 INVALID_STATE` を返す。未参照 blob と期限切れ
tombstone はハブの定期メンテナンス（6 時間間隔）が回収する。未参照 blob は
アップロード直後にドラフトへ参照されるまで猶予（1 時間）を置いてから回収する。

#### 検索 / Push / 監査

| Method / Path                                       | 内容                                                             |
| :-------------------------------------------------- | :--------------------------------------------------------------- |
| `GET /api/v1/search?q=...&limit=...&session_id=...` | FTS5 全文検索。`session_id` を付けるとその会話内だけを検索する。 |
| `POST /api/v1/push/subscribe`                       | Web Push 購読（ハブのみ。ノードは提供しない）。                  |
| `GET /api/v1/audit/logs?limit=...`                  | 監査ログ。                                                       |

### 3.2 Client WebSocket (`/api/v1/client/ws`)

クライアントは接続時に `Subscribe { since_cursor, focused_session_id }` を送ります。
`since_cursor` は接続先ストアの `session_events.cursor` です。

- 上り: `Subscribe` / `SendPrompt` / `ControlSession` / `Ping`。
- 下り: `EventBatch` / `LiveStreamDelta` / `CommandResult` /
  `ProjectsUpdated` / `SessionOrganizationChanged` / `SessionsInvalidated` /
  `DraftChanged` / `Error` / `Pong`（正は `crates/fxg-protocol/src/client_api.rs` の `ServerWsMessage`）。

`DraftChanged` は下書きの作成・更新・削除を通知する。本文は含めず、
`revision` が手元より新しい場合にクライアントが `GET /api/v1/drafts/:id` で
再取得する。編集中（未保存の変更あり）の端末は再取得を保留し、自身の保存が
競合したときに複製として解決する。

- モバイルでページがバックグラウンドへ移動すると、ブラウザはタイマーを凍結し、
  `WebSocket` を `OPEN` のまま残したまま経路だけを失うことがある。UI は
  `visibilitychange`（visible）/ `online` / `pageshow`（bfcache 復元）で
  バックオフをリセットして即座に再接続し、`OPEN` のままの socket には `Ping`
  を送って `Pong`（または任意の受信メッセージ）が一定時間返らなければ
  破棄して張り直す。再接続中は「Disconnected」ではなく「Reconnecting…」と表示する。
- 承認 / 質問の回答、Resume / Archive / Delete は REST 専用。
- 受信イベントは `event_id` / `(session_id, node_seq)` で upsert し、
  `LiveStreamDelta` は `message_id` / `thought_id` でマージする。
- `since_cursor` がストア末尾より大きい場合は無効として 0 から再同期する。
  カーソルの巻き戻りを検知したら、保存済みタイムラインを破棄して REST 投影を
  再取得する。
- **初回接続と履歴**: 保存済みカーソルがないクライアントは、初回接続で
  `GET /api/v1/system/info` の `latest_event_cursor` から購読する。イベント
  ログの全履歴はリプレイせず、チャット履歴は `GET /api/v1/sessions/:id/events`
  の `before_cursor` ページングで必要な分だけ取得する。保存済みカーソルがある
  場合はそこから差分をリプレイし、タブを閉じている間に発生したイベントと未読
  状態を取りこぼさない。

### 3.3 Client PTY WebSocket (`/api/v1/pty/ws`)

`ghostty-web` などのターミナルを、workspace（`(node_id, path)`）と
クライアント側の terminal ID の組で識別する PTY に接続します。

- クライアント: `open` / `attach` / `set_read_only` / `input` / `resize` / `kill`。
- サーバー: `opened` / `output` / `clients` / `resized` / `read_only` / `exit` / `error`。
- `open` は冪等です。同じ workspace + `terminal_id` に既存のシェルがあれば
  attach し、`opened` の `attached = true` で返します。`terminal_id` が違えば
  同じ workspace でも別のシェルになります（`terminal_id` 省略時は既定の
  ワークスペースターミナル）。パスはノードに登録済みのプロジェクト binding（または
  既存セッションの `local_path`）と**完全一致**する必要があり、サブディレクトリは
  開けません。`new: true` は既存のシェル（終了済みの保留も含む）を破棄して
  新しいシェルを起動します（UI の「New shell」）。
- `set_read_only` は接続単位の入力抑止を切り替えます。サーバーは `read_only` で
  確認を返し、読み取り専用の接続からの `input` は破棄します。
- socket を閉じても PTY は kill されません（detach）。無操作 TTL（既定 30 分）の
  経過、明示 `kill`、プロセス終了、キルスイッチ、worktree 削除でのみ終了します。
  UI がタブを閉じたときは `kill` を送ります。worktree 削除時はノードがそのパス
  配下の実行中・終了済みターミナルを破棄し、ハブも該当ルートを閉じます。
- `output` はシーケンス番号を持ち、attach 直後に保持済み出力（リングバッファ）が
  先に届きます。購読が遅れて取りこぼした分はこの snapshot で補われます。
  リングバッファ容量と無操作 TTL は `node_settings` の
  `terminal_scrollback_bytes` / `terminal_idle_timeout_secs` で変更できます。
- シェルが自発的に終了した terminal は、直近 1 世代だけ終了コードと scrollback を
  保持します（`status = exited`）。同じ workspace + `terminal_id` への `open` は
  終了済みの出力を replay して `exit` を返し、`new: true` で新しいシェルに
  置き換わります。明示 `kill` や TTL 満了で終了した場合は保持しません。
- 複数クライアントが同じ terminal に attach できます。接続数は `opened` の
  `attached_clients` と `clients` で通知され、UI は共有中バッジを表示します。
  `resize` は「最後に送ったクライアント」のサイズを採用し、サーバーは
  `resized` を全購読者へ配信します（送信元も含む。UI は自身の resize で
  ループしないよう再通知を抑止します）。
- 実行中および終了済み（直近 1 世代）のターミナル一覧は
  `GET /api/v1/terminals?node_id=...` で取得します。ノードのメモリ上の
  レジストリが正で、ノード再起動後に空になるのは正常です。

---

## 4. CLI ⇔ Node 制御 API

CLI (`fxg`) がノードに対して行うのは**ライフサイクル操作だけ**です。ノードの
製品 API（セッション / 下書き / プロジェクト / エージェント / Client WS / PTY WS /
Push）は存在しません。クライアント面はハブのみです。

| Method / Path                    | 内容                                                                            |
| :------------------------------- | :------------------------------------------------------------------------------ |
| `GET /healthz` / `GET /readyz`   | 認証不要の liveness / readiness。                                               |
| `GET /api/v1/control/info`       | `node_id` / `version` / `hub_link` / 未同期件数 / 最終同期時刻 / セッション数。 |
| `GET /api/v1/control/pairing`    | ペアリング設定（`hub_url` / `token_configured` / `revision` / 接続状態）。      |
| `PUT /api/v1/control/pairing`    | `UpdatePairingRequest`。保存後ただちに再接続する（再起動不要）。                |
| `DELETE /api/v1/control/pairing` | `?expected_revision=N`。outbox は保持したまま解除する。                         |
| `POST /api/v1/control/shutdown`  | graceful shutdown（`fxg node stop`）。                                          |

- 待受は loopback のみ。`Host` ヘッダを loopback に対して検証し、
  `Authorization: Bearer <node.auth_token>` を要求します。
  Cookie と `Origin` 検証は不要（ブラウザは接続しない）。
- 接続先: `<state>/node/node.addr`（既定 `127.0.0.1:7860`）。7860 が
  使用中で明示指定がない場合は ephemeral port にフォールバックし、実際の
  アドレスを同じファイルに書き出す。`node.addr` が無い場合はノード停止として
  扱い、`node.toml` の `listen_addr` へは接続しない（`fxg node status` の
  表示にだけ使う）。
- 認証: `<data>/node/auth_token` を読み、`Authorization: Bearer` を付与する。
  `fxg hub ...` は `<state>/hub/hub.addr` と `<data>/hub/auth_token` だけを使い、
  **その PC のハブのみ**を対象にする。
- ノードへ接続できない場合、CLI は自動起動せずに `fxg node start --detach`
  を案内するエラーを返す。`node.addr` が stale な場合も `info` の疎通で
  判定し、接続失敗として扱う。

CLI のコマンド・引数の正は `fxg --help` / `fxg <noun> --help` と
`__usage_spec__` です。このドキュメントでは個別のコマンド一覧を複製しません。
