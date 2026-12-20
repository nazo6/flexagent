# Project をルートにした画面・URL 構成とマシン横断一覧（Project Home）

- **日付**: 2026-12-04
- **ステータス**: `Partially Implemented`（Phase 1〜3 完了 / 残項目は GitHub Issue #51、Phase 4 は将来）
- **対象パッケージ**: `ui`, `fxg-hub`, `fxg-protocol`, `fxg-db`（Phase 2 の集計クエリ）
- **対象スクリプト / 設定**: `mise run fmt` / `mise run check` /
  `mise run types` / `mise run sqlx:prepare`
- **関連ドキュメント**:
  - [`docs/01-architecture-and-sync.md`](../01-architecture-and-sync.md)
  - [`docs/02-database-schema.md`](../02-database-schema.md)
  - [`docs/03-protocol-and-api.md`](../03-protocol-and-api.md)
  - [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md)
  - [`docs/proposals/2026-12-03-ade-workbench-ui.md`](./2026-12-03-ade-workbench-ui.md)
  - [`docs/proposals/2026-11-28-session-management-overhaul.md`](./2026-11-28-session-management-overhaul.md)
  - [`docs/proposals/2026-11-09-settings-consolidation-and-project-identity.md`](./2026-11-09-settings-consolidation-and-project-identity.md)

> **実装状況（2026-12-16）**: Phase 1〜3 は実装済み。あわせてサイドバーは
> `Project` / `All projects` の 2 タブ + プロジェクトメニュー + 1 行のワークスペース
> ピッカーへ再編し、固定 UI を削減してセッション一覧の表示領域を広げた。Project
> 選択はサイドバーのスコープだけを変え、Project Home はプロジェクトメニューの
> `Project overview` から明示的に開く。詳細は
> [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §3.2 を正とする。
> 本文の「Project セレクタが常に Project Home へ遷移する」「Workspace セレクタを
> 2 段で置く」「Other projects 一覧を下部に出す」という記述は上記の再編で置き換わった。
> サイドバーに関する記述は [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §3.2 を正とする。

---

## 0. 結論（エグゼクティブサマリー）

Workspace（`node_id + canonical local_path`）は PTY・ファイル・Git 状態・ペイン構成・
セッションの所有者であり、実行単位としては正しい。問題は、その実行単位をそのまま
**画面と URL の主単位**にしてしまっていることにある。本書では、次の 3 点を変える。

1. **情報設計の主単位を Project に上げる**:
   日常の入口を Project Home にし、Workspace はその配下の実行コンテキストとして扱う。
   複数マシンの同じプロジェクトは 1 つの Project Home に集約し、Workspace を開かなくても
   実行中・承認待ち・エラー・最終活動を比較できるようにする。
2. **URL を Project ルートの単一階層にする**:
   `/projects/[project_key]/workspaces/[node_id]/[path_key]` を唯一の Workspace URL とし、
   トップレベルの `/workspaces/...` と `/sessions/[id]` は互換リダイレクトなしで撤去する。
3. **マシン横断の集計をハブで行う**:
   読み込み済みセッションのクライアント merge ではなく、ハブの overview API を正とする。
   同じブランチの複数マシンは Workstream として 1 行にまとめるが、セッション状態は
   マシンごとに独立したまま表示する。

### 0.1 決定事項（サマリ）

| 項目               | 決定                                                                                                                                         |
| :----------------- | :------------------------------------------------------------------------------------------------------------------------------------------- |
| 画面の主単位       | Project。Workspace は Project 配下の実行単位                                                                                                 |
| URL の主単位       | Project。`/projects/[project_key]/workspaces/[node_id]/[path_key]` の単一階層                                                                |
| 旧 URL             | `/workspaces/...` と `/sessions/[id]` は削除する。互換リダイレクトは作らない                                                                 |
| Workspace の同一性 | 従来どおり `(node_id, canonical local_path)`。URL の project セグメントは文脈であり、stale なら現在の Project URL へ `replaceState` する     |
| Project Home       | `/projects/[project_key]`。マシン × Workstream のマトリクス、横断セッション、Needs attention、クイックアクションを持つ                       |
| サイドバー         | project-first。現在プロジェクトは Workstream → ノード → セッション。他プロジェクトは running / attention バッジ付きのコンパクト一覧          |
| Workstream         | `(project_id, git_branch)` の派生グループ。git 以外 / detached は `(project_id, local_path)`。URL 階層にはせず `?branch=` のフィルタに留める |
| 集計の権威         | ハブの `GET /api/v1/projects/{project_id}/overview`。`ProjectSummary` に running / waiting / error の集計を追加する                          |
| ペイン             | 従来どおり Workspace スコープ。複数ノードのファイル / PTY を 1 ペインに混ぜない                                                              |
| 状態保存           | `workspaceWorkbenchKey(node_id, local_path)` を維持。URL 変更の影響を受けない                                                                |
| モバイル           | Project Home は Workstream カード + ノードチップに転置。ワークベンチの投影は現行を維持                                                       |

### 0.2 非目標

- Project スコープのワークベンチ（node-aware なタブ / ペイン）。複数ノードのファイルや
  PTY を 1 画面に混在させることはしない。
- セッションをマシン横断で 1 本にマージすること。実行状態の Single Source of Truth は
  ノードごとのセッションに残す。
- 旧 URL の互換リダイレクト、ブックマーク移行、履歴移行。
- Workstream の first-class エンティティ化（DB テーブル・プロトコル型・URL）:
  まずは派生グルーピングとして始める。
- local-only プロジェクトの自動名寄せ。`project_key` が未設定なら別プロジェクトとして扱う。
- マルチユーザー / マルチテナントの権限分離。
- 新しいデザインシステムの導入。Desk の既存トークンと密度を維持する。

---

## 1. 背景と現状の課題

### 1.1 実行単位と情報設計の単位が一致している

現行は Workspace を画面の主単位にしている。Workspace 自体は正しい実行境界だが、
「複数マシンで同じプロジェクトを扱う」という比較・一覧の目的には粒度が細かすぎる。

- `ui/src/lib/workbench/workspaces.ts` の `buildWorkspaceEntries` は
  `(node_id, local_path)` ごとに 1 行を作り、`groupWorkspaceEntries` で Project に束ねる。
  データとしては Project 別に見えるが、画面は Workspace への入口のまま。
- `ui/src/lib/components/layout/WorkspacesPanel.svelte` は、Workspace を開いている間
  `currentProjectId` のセッションだけを描画する。他プロジェクトの状況は
  `WorkspaceSwitcher.svelte` のポップオーバーを開かないと見えない。
- `ui/src/lib/workbench/route.ts` の `workspaceRoute` は
  `/workspaces/[node_id]/[path_key]` を返す。この URL には Project の文脈がない。
- `ui/src/lib/components/layout/ProjectWorkspaceGroup.svelte` は Project 見出しの下に
  ノード名を出すが、あくまで Workspace を選ぶための折りたたみであり、横断的な状態比較の
  画面ではない。

結果として、同じプロジェクトの別マシンの状況を見るには Workspace を開く / 切り替える
必要があり、一覧性が悪い。

### 1.2 集計がクライアントの読み込み済みページに依存している

現在の Workspace 一覧は `GET /api/v1/projects` の `bindings` と、読み込み済みの
`sync.sessions` をマージして running / waiting / error を数えている。セッション一覧は
プロジェクト単位でページングされるため、読み込みページ外のセッションはカウントから抜ける。
`ProjectSummary` もプロジェクト単位の `active_session_count` /
`archived_session_count` しか持たない。

マシン横断の一覧を正しく出すには、ハブが binding 単位で集計した read model が必要になる。
これは ADE 提案 §2.2 で「将来、単一の Workspace 一覧 API が必要になったら追加する」と
されていたタイミングに当たる。

### 1.3 直近の workspace-first との関係

直近の変更は、Workspace を実行コンテキストとして明確にするもので、PTY の寿命・
ファイル境界・ペイン状態の所有を考えるうえで正しい。本提案はその実行モデルを維持し、
**ナビゲーションと一覧の主単位だけを Project に上げる**。Workspace を廃止するものではない。

---

## 2. ドメインモデル

### 2.1 3 層

| 層                 | 定義                                                              | 役割                                                              |
| :----------------- | :---------------------------------------------------------------- | :---------------------------------------------------------------- |
| Project            | `project_id`（Git remote / `user:<key>` / `local:<node>:<hash>`） | マシン横断の論理単位。画面・URL・集計の主単位                     |
| Workstream（派生） | `(project_id, git_branch)`。branch 不明時は `(project_id, path)`  | 同じ作業線をマシン横断で並べるための表示グループ                  |
| Workspace          | `(node_id, canonical local_path)`                                 | 実行単位。PTY・ファイル・Git 状態・ペイン構成・セッションの所有者 |

### 2.2 不変条件

- **Workspace の同一性**は従来どおり `(node_id, canonical local_path)`。
  `project_id` は Workspace のキーにも保存キーにも含めない。
- URL の project セグメントは**文脈**であり、Workspace の解決には使わない。
  `(node_id, path)` で Workspace を解決し、現在の Project と URL の project が
  異なる場合だけ現在の Project URL へ `replaceState` する。
- **セッションはマシン横断でマージしない**。Workstream は行のグルーピングであり、
  実行状態・イベント・未読はノードごとに独立して表示する。
- **ペインは Workspace スコープ**を維持する。タブの resource key に node を足して
  複数ノードを混在させる設計にはしない。
- `local:` プロジェクトは自動で名寄せしない。同一プロジェクトとして束ねるには
  各ノードで同じ `project_key` を設定する。
- ブランチは安定した同一性ではない。Workstream の表示にのみ使い、URL・保存キー・
  セッションの同一性には使わない。

---

## 3. URL 契約

### 3.1 ルート

| URL                                                                    | 役割                                                            |
| :--------------------------------------------------------------------- | :-------------------------------------------------------------- |
| `/`                                                                    | 既存どおり起動パラメータを読んで `/projects` へ置換する入口     |
| `/projects`                                                            | プロジェクト索引。各カードから Project Home へ                  |
| `/projects/[project_key]`                                              | Project Home。マシン横断の概要・横断セッション・Needs attention |
| `/projects/[project_key]/workspaces/[node_id]/[path_key]`              | 唯一の Workspace ワークベンチ URL                               |
| `/projects/[project_key]/workspaces/[node_id]/[path_key]?session=<id>` | 対象 chat タブを開く                                            |
| `/projects/[project_key]/workspaces/[node_id]/[path_key]?seq=<seq>`    | 対象イベントへ移動する                                          |
| `/projects/[project_key]?branch=<branch>`                              | Project Home の Workstream フィルタ                             |
| `/search`                                                              | FTS5 全文検索。ヒットは Workspace URL + `?session=&seq=` へ     |
| `/external`, `/settings/...`                                           | 既存どおり                                                      |

**撤去するルート**:

- `/workspaces/[node_id]/[path_key]`
- `/sessions/[id]`

互換リダイレクトは作らない。旧 URL は 404（SPA の not-found）になる。本番未デプロイの
前提と、互換レイヤの維持コストを避ける判断による。

### 3.2 エンコード

- `project_key` は `base64url(UTF-8(project_id))`（padding なし）。
  `project_id` は `github.com/nazo6/flexagent` や `local:<node>:<hash>` のように
  `/` と `:` を含むため、`%2F` の正規化に依存しない 1 セグメント表現にする。
- `path_key` は既存どおり `base64url(UTF-8(canonical local_path))`。
- `node_id` は `encodeURIComponent`。
- ヘルパーは `ui/src/lib/workbench/route.ts` に集約する:
  - `encodeProjectId` / `decodeProjectId`
  - `projectRoute(projectId)`
  - `workspaceRoute(projectId, nodeId, localPath)`
- `workspaceWorkbenchKey(nodeId, localPath)` は変更しない。URL が変わっても
  `localStorage` のペイン構成・タブ・比率はそのまま復元される。

### 3.3 解決と stale project

1. Project Home は `project_key` をデコードし、`sync.projects` から `project_id` を探す。
   見つからない場合は `sync.refreshAll()` 後に再判定し、それでも無ければ not-found を出す。
2. Workspace は `path_key` をデコードし、binding またはセッションから
   `(node_id, path)` の現在の `project_id` を導出する。
3. URL の `project_key` が現在の `project_id` と異なる場合、
   `workspaceRoute(currentProjectId, nodeId, path)` へ `replaceState` する。
   `?session=` / `?seq=` は保持する。
4. `?session=` のセッションが別の Workspace に属する場合は、その Workspace の URL へ
   移動する（現行挙動を新 URL で維持）。
5. Workspace が見つからない場合は、対象 Project Home への導線付き not-found を出す。

これにより、Git remote の変更や `project_path_links` の付け替えで `project_id` が
変わっても、Workspace の直リンクは `(node_id, path)` で解決され、現在の Project URL に
着地する。

### 3.4 内部リンクの更新

旧 URL を組み立てている箇所をすべて新 URL に置き換える。

- `ui/src/lib/workbench/route.ts`（ヘルパー本体）
- `ui/src/lib/components/chat/ChatPane.svelte`
- `ui/src/lib/components/chat/ForkOrigin.svelte`
- `ui/src/lib/components/layout/WorkspaceRow.svelte`
- `ui/src/lib/components/layout/ProjectWorkspaceGroup.svelte`
- `ui/src/lib/components/layout/SidebarSessionRow.svelte`
- `ui/src/lib/components/settings/AuditLog.svelte`
- `ui/src/lib/components/session/NewSessionChat.svelte`
- `ui/src/lib/components/session/SessionInfo.svelte`
- `ui/src/service-worker/index.ts`
- `ui/src/lib/components/layout/AppShell.svelte` / `AppSidebar.svelte` の route id
- `crates/fxg-ui-assets/src/lib.rs` の SPA fallback コメント
- テスト: `route.test.ts`, `app-sidebar.test.svelte.ts`,
  `desktop-workbench.test.svelte.ts`, `mobile-workbench.test.svelte.ts`

**セッション ID だけを持つ箇所**（Fork 元、監査ログ、通知）は、
`openSessionById(sessionId)` のような共通ヘルパーに寄せる。

- 読み込み済みなら `session.project_id` / `node_id` / `local_path` から URL を即時構築する。
- 未読み込みなら `GET /api/v1/sessions/:id` を取得してから遷移する。
- Service Worker の通知クリックも同じ解決を行う。取得に失敗した場合は `/projects` を開く。

---

## 4. Project Home

### 4.1 画面構成

`/projects/[project_key]` は、Project の全 Workspace を 1 画面で俯瞰する。

- **ヘッダー**: Project 名、canonical Git URL、参加ノード数、running / waiting / error の
  合計、最終活動、New session / Refresh / Manage project。
- **Worktree × Machine マトリクス**:
  - 行 = Workstream（branch。branch 不明時はフォルダ名）。
  - 列 = その Project に参加しているノード（online 優先、名前順）。
  - セル = `(node_id, path)` の Workspace レプリカ。running / waiting / error /
    path missing / offline / 最終活動 / セッション数を表示する。
  - セルクリックで Workspace を開く。最新セッションがあれば `?session=` を付け、
    無ければ Welcome を表示する。
  - 空セルには New session（Project / Node / Path を初期値にしたランチャー）と
    Add worktree の導線を置く。
- **横断セッション**: 全ノードのセッションを更新順に並べる。node / branch バッジで
  出自を明示し、フィルタ（Node / Agent / Status）とページングを持つ。
- **Needs attention**: `waiting_permission` / `waiting_input` / `error` を
  マシン横断でまとめる。行から該当 Workspace の chat タブへ飛ぶ。

### 4.2 データ

- Phase 1 は `sync.projects` / `sync.sessions` / `sync.nodes` で骨格を作る。
  セッション数はプロジェクトの読み込みページに依存するため、Phase 2 で API に置き換える。
- Phase 2 以降は `GET /api/v1/projects/{project_id}/overview` を正とする（§7）。
- セッションだけが参照している Workspace（binding が消えた path）も一覧に含める。
  Project Home からそのセッションを開けることを優先する。
- オフラインノードは隠さず、`last_seen_at` 付きで stale 表示にする。一時 VM は
  `is_ephemeral` バッジを付け、オフライン時は折りたためるようにする。

### 4.3 モバイル

`< 64rem` ではマトリクスを転置し、Workstream ごとのカード + ノードチップにする。
チップのタップで Workspace を開く。Project Home 自体は読み取りとジャンプに徹し、
ペイン分割やファイル編集は行わない。

---

## 5. サイドバーとワークベンチ

### 5.1 サイドバーを project-first にする

- Project セレクタはプロジェクトだけを並べ、行クリックは常に Project Home。
  他 Project の running / attention バッジはトリガーに出す。
- 現在の Project 内の Workspace 切替は別の Workspace セレクタが担い、
  `Workstream(branch) → ノード` の2段で並べる。Project セレクタにマシンを混ぜない。
- Sessions パネルはプロジェクト横断のまま。Workspace 切替ではリセットせず、
  複数 Workspace を持つ Project では `This workspace only` フィルタで絞れる。
- サイドバーのパネル選択（Sessions / Files / …）は端末全体の状態として保存し、
  Workspace 切替でパネル自体が入れ替わらないようにする。
- 他 Project は Project 行だけのコンパクトな一覧にし、行クリックは Project Home へ。
- Session 行のリンクは `workspaceRoute(projectId, nodeId, localPath)?session=<id>`。

### 5.2 ワークベンチヘッダーのレプリカ切替

Workspace バーに、同じ Project の他 Workspace を開くメニューを追加する。

- 同じ `(project_id, branch)` の他ノードを先頭に出す。
- 次に同じ Project の別 branch / 別 path を出す。
- 各項目に online / running / waiting / last seen を表示する。
- これは「セッションを引き継ぐ」機能ではない。別レプリカを開くだけであり、
  実行状態はノードごとに独立していることを UI 文言でも明示する。

### 5.3 ペインとの関係

Project Home はナビゲーションと一覧の画面であり、ペインを持たない。Workspace を開いた
後のワークベンチ（ペインツリー、Chat / File / Diff / Terminal）は現行のまま
Workspace スコープで動作する。将来の Mission Control は Project Home の横断ボードを
発展させた位置づけにする。

---

## 6. Workstream

### 6.1 グルーピング

- Git の Workspace: `(project_id, git_branch)`。
- branch が `null`（detached HEAD / 非 Git）: `(project_id, local_path)`。
- 表示ラベルは branch、無ければフォルダ名。同じ branch の複数ノードを 1 行にまとめる。
- セッション・カウント・状態はマージしない。セル / レプリカ単位で表示する。

### 6.2 ブランチの揺れ

同じ branch 名でも HEAD が異なる場合がある。 Project Home では次を区別する。

- branch 名は同じでも、ノードごとの HEAD は独立していることを示す。
- HEAD SHA はハブの `ProjectBindingSummary` には含まれない。ハブの
  `GET /api/v1/projects/:id/worktrees` も `head_commit: None` を返すため、
  必要時にノードの Worktree API / Node RPC で lazy に取得する。
- ahead / behind も同様に lazy に取得し、取得できるまで「未取得」と表示する。
- 取得に失敗しても Project Home 全体は表示を継続する（オフラインノードを許容する）。

### 6.3 URL との関係

Workstream は派生グループなので URL の階層にしない。Project Home の `?branch=` は
表示フィルタであり、Workspace の同一性には影響しない。branch 名の変更や
detached HEAD への移動で Workspace URL が変わらないことを保証する。

---

## 7. 集計 API

### 7.1 `GET /api/v1/projects/{project_id}/overview`（実装済み）

Project Home 用の読み取り専用 API を追加する。既存の worktrees API と同じく、
パスパラメータは `encodeURIComponent(project_id)` で渡す。

返す read model の概要:

```text
ProjectOverview
  project: ProjectSummary
  workspaces: WorkspaceOverview[]
  attention_sessions: SessionSummary[]
  generated_at: i64

WorkspaceOverview
  node_id
  local_path
  git_branch: Option<String>
  is_worktree: bool
  path_exists: bool
  node_online: bool
  node_last_seen_at: i64
  node_is_ephemeral: bool
  session_counts: SessionStatusCounts
  latest_session: Option<SessionSummary>

SessionStatusCounts
  running
  waiting_permission
  waiting_input
  error
  idle
  archived
```

- bindings だけでなく、セッションだけが参照している `(node_id, local_path)` も含める。
- `attention_sessions` は waiting（permission / input）と未アーカイブ error を更新順に
  最大 50 件返す。Needs attention の一覧を、読み込み済みセッションに依存させない。
- 1 プロジェクト分のセッションを `(node_id, local_path)` で集計し、最新セッションを
  同時に取得する。既存の `idx_sessions_project_updated` を起点にし、必要なら
  マイグレーションでインデックスを追加する（DDL の正は `crates/fxg-db/migrations/`）。
- 汎用 Key-Value や生 JSON は使わず、上記のような型付き構造体を `fxg-protocol` に置く。
- worktree の dirty / ahead-behind はハブ DB にないため、この API には含めない。
  UI が必要時にノードへ問い合わせる。

### 7.2 `ProjectSummary` の集計（実装済み）

サイドバーの Project バッジのために、`ProjectSummary` に次を追加する。

- `running_session_count: u32`
- `waiting_session_count: u32`（`waiting_permission` + `waiting_input`）
- `error_session_count: u32`（未アーカイブの error）

`list_projects` のクエリで同時に集計し、クライアントが全セッションを読み込まなくても
Project 行のバッジを出せるようにする。未読の完了通知は従来どおり端末ローカルの
`localStorage` に残し、サーバー集計には含めない。

### 7.3 既存 API との関係

- `GET /api/v1/sessions` は横断セッション一覧・Needs attention のページングに使い続ける。
- `GET /api/v1/projects` は Project 索引と ProjectSummary の集計に使う。
- `GET /api/v1/projects/{project_id}/worktrees` は既存の Worktree 管理画面で使い続ける。
- 新しい API は読み取り専用で、書き込み・同期の権威は増やさない。

---

## 8. 実装フェーズ

### Phase 1: URL 階層と Project Home の骨格（UI 中心）— 実装済み

- `workspaceRoute` に `projectId` を追加し、`projectRoute` を新設する。
- `ui/src/routes/workspaces/...` を
  `ui/src/routes/projects/[project_key]/workspaces/...` へ移動する。
- `ui/src/routes/projects/[project_key]/+page.svelte` を追加する。
- 旧 `/workspaces/...` と `/sessions/[id]` を削除し、内部リンク・Service Worker を更新する。
- Project Home の骨格（マトリクス、横断セッション、attention、クイックアクション）を
  既存データで実装する。
- サイドバーを project-first に再編する。

**受け入れ**: 旧 URL を組み立てるクライアントコードが残っていない。Project Home が
全 binding（0 セッション・オフライン含む）を表示する。Workspace のペイン復元と PTY が
従来どおり動く。

### Phase 2: 集計 API と ProjectSummary の拡張 — 実装済み

- `ProjectOverview` / `WorkspaceOverview` / `SessionStatusCounts` を `fxg-protocol` に追加する。
- ハブに `GET /api/v1/projects/{project_id}/overview` を追加する。
- `ProjectSummary` に running / waiting / error の集計を追加する。
- クライアントの Workspace 一覧・サイドバー・Project Home を API ベースに切り替える。
- `mise run types` で `ui/src/lib/generated/bindings.ts` を同期する。

**受け入れ**: ページング外のセッションも Project / Workspace のカウントに含まれる。
オフラインノードがあっても overview は返る。集計値と `GET /api/v1/sessions` の
ステータス別件数が一致する。

### Phase 3: Workstream とレプリカ切替

- `buildWorkstreamGroups`（純関数）を追加し、Project Home とサイドバーで共有する。
- ワークベンチヘッダーに同じ Project のレプリカメニューを追加する。
- HEAD SHA / ahead-behind を lazy に取得する UI を追加する（取得失敗は許容）。

**受け入れ**: 同じ branch の 2 ノードが 1 行にまとまり、セッションはマージされない。
branch 不明の Workspace は path 単位で表示される。Workspace URL は branch に依存しない。

### Phase 4（将来）: Mission Control / 横断ボード

Project Home を複数 Project に広げた Mission Control は、本提案の完了後に
`PaneViewRegistry` の `mission-control` として検討する。本提案では実装しない。

---

## 9. 互換性と移行

- 旧 `/workspaces/...` と `/sessions/[id]` は削除する。リダイレクトは作らない。
- 旧 URL のブックマーク・履歴は 404 になる。本番未デプロイのため許容する。
- 既存の Web Push 通知は session ID のみを持ち、URL を持たない。Service Worker を
  更新すれば、既存通知のクリックも新 URL に解決できる。
- `localStorage` の Workspace 状態キー（`node_id + NUL + local_path`）は変更しない。
  サイドバーの展開状態など、`project_id` をキーにしている端末ローカル状態も変更しない。
- 旧 URL を前提にしたテスト・fixture は同時に更新する。

---

## 10. リスクとトレードオフ

| リスク                                  | 対応                                                                                                |
| :-------------------------------------- | :-------------------------------------------------------------------------------------------------- |
| `project_id` は Git remote 変更で変わる | URL の project は文脈とし、Workspace を `(node_id, path)` で解決して stale なら `replaceState` する |
| URL が長くなる                          | 階層とパンくずの分かりやすさを優先する。短縮形（`/p/.../w/...`）は可読性を落とすため採用しない      |
| 旧 URL が壊れる                         | 本番未デプロイ前提で許容する。内部リンク・通知・検索を同時に更新する                                |
| 同じ branch でも HEAD が違う            | セッションをマージせず、HEAD SHA / ahead-behind を lazy に表示して差分を示す                        |
| local-only Project を束ねられない       | `project_key` 未設定時は `Local` バッジを出し、自動名寄せしない                                     |
| オフラインノードで一覧が止まる          | overview はハブ DB の投影だけで返し、live Git 状態は lazy に取得する。オフラインは stale 表示にする |
| セッションだけの Workspace が漏れる     | overview で bindings と sessions の `(node_id, path)` を union する                                 |
| Project Home が重くなる                 | マトリクスは Project 単位でページングし、横断セッションは既存 API のカーソルページングを使う        |

---

## 11. テストと受け入れ条件

### 11.1 テスト

- `ui/src/lib/workbench/route.test.ts`: project / workspace の encode / decode、
  stale project の URL 構築。
- `ui/src/lib/workbench/workspaces.test.ts`: Workstream グルーピング、session-only
  Workspace、オフラインノード、空 Project。
- `ui/src/lib/components/layout/app-sidebar.test.svelte.ts`: project-first の並び、
  Project Home / Workspace の href、旧 `/workspaces` href が無いこと。
- Project Home の component test: マトリクス、0 セッション、offline、attention。
- `desktop-workbench.test.svelte.ts` / `mobile-workbench.test.svelte.ts`: 新しい route id。
- `crates/fxg-hub`: overview の集計、session-only Workspace、オフラインノード、
  ProjectSummary のカウント。
- Service Worker の URL 解決は純関数に切り出してテストする。

### 11.2 受け入れ条件

- トップレベルに `/workspaces` / `/sessions` のクライアントルートが存在しない。
- サイドバーから Project を選ぶと Project Home が開く。
- Project Home に同じ Project の全ノードが並び、Workspace を開かずに running /
  waiting / error / 最終活動を比較できる。
- 同じ branch の複数ノードが 1 つの Workstream 行にまとまり、セッションはノード別に
  表示される。
- 古い project セグメント付き Workspace URL を開いても、現在の Project URL に着地する。
- Workspace のペイン構成・タブ・PTY の復元に回帰がない。
- `mise run check` が通る。

---

## 12. 未決事項

- Project Home の「New session」は既存のセッションランチャーを再利用するか、
  Project Home 内のインライン composer にするか。まずは既存ランチャーを再利用する。
- Project Home の横断セッションを初期何件表示するか。既存のセッション一覧と同じ
  カーソルページングに合わせ、初期 20〜50 件 + Load more を目安にする。
- ワークベンチヘッダーのレプリカメニューに、別 Project の Workspace まで含めるか。
  まずは同一 Project のみとし、全体切替は既存のスイッチャー / Project Home に任せる。
- ProjectSummary の集計フィールドを必須にするか `Option<u32>` にするか。
  ハブが常に返せるため必須を基本とし、fixture は同時に更新する。
- HEAD SHA / ahead-behind を overview に含めるか、完全に lazy にするか。
  オフラインノードを考慮し、まずは lazy とする。

---

## 13. ステート docs への昇格

実装完了時に次を更新する。

- [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §3.1 のルート表、
  §3.2 のサイドバー / Workspace 画面仕様。
- [`docs/03-protocol-and-api.md`](../03-protocol-and-api.md) の Project overview API。
- [`docs/01-architecture-and-sync.md`](../01-architecture-and-sync.md) の
  Project / Workstream / Workspace の責務と同一性。
- [`docs/02-database-schema.md`](../02-database-schema.md) はスキーマ変更がある場合のみ。
- [`docs/proposals/2026-12-03-ade-workbench-ui.md`](./2026-12-03-ade-workbench-ui.md) の
  URL / Workspace 一覧に関する記述との差分を明記する。
