# セッション管理システムの刷新（整理メタデータの単一権威化とサイドバー刷新）

- **日付**: 2026-11-28
- **状態**: Draft
- **対象パッケージ**: `fxg-protocol`, `fxg-db`, `fxg-api`, `fxg-hub`, `fxg-node`, `fxg-cli`, `ui`
- **対象スクリプト / 設定**: `crates/fxg-db/migrations/0007_session_organization.sql`（新規）,
  `ui/src/lib/generated/bindings.ts`（生成物）,
  `ui/src/lib/components/layout/AppSidebar.svelte`,
  `ui/src/lib/stores/sync.svelte.ts`,
  `docs/01`, `docs/02`, `docs/03`, `docs/05`, `docs/07`

> **依存する提案**:
> [クライアント面のハブ一本化](./2026-11-30-hub-only-client-surface.md) が先行すると、
> 本提案の「Hub → Node 片方向ミラー」「`ErrorCode::HubManaged`」「ペアリング済み
> ノードの読み取り専用 UI」は不要になり、単一権威は「ハブのみが書く」で完結する。
> 実装順は クライアント面の一本化 → 本提案 を推奨する（§3.2 / §5.1 / §6.3 / §7.4 が縮小される）。

---

## 1. 背景と目的

現在、1〜数個の活発なプロジェクトで多くのセッションを作成し続けると、サイドバーのセッション一覧が縦に際限なく長くなる問題がある。構造的な原因は次の 4 点にある。

1. **サイドバーが「進行中の作業台」と「過去履歴の一覧」を混在させている**:
   初期表示で `include_archived=true, limit=100` を一括取得し、未アーカイブのセッションをプロジェクト配下にすべて展開するため、活発な 1 プロジェクトで数十件溜まると他プロジェクトが画面外に押し出される。
2. **片付け（Archive）の摩擦が高く、オフラインノードや終了済み一時 VM で操作できない**:
   行からのアーカイブにメニュー経由の 2 クリックを要するうえ、`ArchiveSession` が実行ノードへの RPC（`SessionArchived` イベント発行）を経由するため、ノードがオフラインまたは破棄済みの一時 VM のセッションはハブからアーカイブできない。
3. **検索・フィルタ・Pin がクライアントの局所状態に閉じており破綻しやすい**:
   サイドバー検索は読み込み済み 100 件に対するクライアント側絞り込みに限られ、Pin は `localStorage`（`ui/src/lib/stores/pinned.svelte.ts`）に閉じているため端末間で同期されず、ページング境界を跨ぐと先頭ページからこぼれ落ちる。
4. **既存ドメイン構造が一覧表示に活かされていない**:
   DB には `git_branch` / `is_worktree` / `parent_session_id`（Fork 親子）が揃っているにもかかわらず、一覧はプロジェクト直下のフラットな時系列表示に固定されている。

本提案の目的は、**セッションの「整理メタデータ（Archive / Pin）」を会話イベントログから分離して単一権威で管理できるようにしたうえで、サイドバーを 3 タブ（`Active` / `Archived` / `All`）・ビュー切替・サーバー側検索・ワンクリック Archive 中心のセッション管理 UI へ刷新すること**である。

### 1.1 決定事項（サマリ）

| 項目                       | 決定                                                                                                                                                                                     |
| :------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 状態モデル                 | 2 状態（`Active` / `Archived`）の明示的ワークフロー。`Done` などの中間状態は増やさない                                                                                                   |
| 自動アーカイブ             | 導入しない（意図しない移動を避け、手動のワンクリック Archive ＋ Undo トーストで片付ける）                                                                                                |
| 一括操作                   | 導入しない（選択モードや条件一括アーカイブは作らず、行のワンクリック Archive に絞る）                                                                                                    |
| 境界ルール                 | Archived セッションへの再送信（`UserMessage`）で自動 Unarchive。Archive 時に自動 Unpin。Needs Attention の承認/質問待ちは現行どおり維持                                                  |
| サイドバー構成             | 専用 `/sessions` ページは作らず、サイドバー内を **`Active` / `Archived` / `All`** の 3 タブで切り替える                                                                                  |
| 表示形式とビュー切替       | 全タブ共通で既定は **Project 別**。ビュー切替で **`Project` / `Worktree` / `Time`** および **Fork 親子ネスト（ON/OFF）** を選択可能                                                      |
| ページングと表示上限       | `Active` タブは全件展開。`Archived` / `All` タブは Project 表示時に各プロジェクト初期 **5 件 ＋「もっと見る」**（Time 表示時は追加読込）                                                 |
| Pin の配置                 | 各グループ（Project / Worktree / Time）の先頭に固定する現行ルールを維持（サーバー側ソートにも対応）                                                                                      |
| 検索・フィルタ             | 選択中タブ内をサーバー側 API でメタデータ検索（`q`）。補助フィルタ（`Node` / `Agent` / `Status`）はポップオーバーに収める                                                                |
| 整理メタデータの権威と同期 | `session_events` から分離し専用テーブルで管理。**ハブ運用時は `hub.db` が単一権威**（ペアリング済みノードは読み取り専用＋片方向キャッシュ同期）。スタンドアロン時は `node.db` が単一権威 |

### 1.2 非目標

- ユーザー定義のフォルダ / タスク / タグ・ラベル機能（既存の Project / Worktree / Fork / Time 構造を活かし、手動分類の運用負荷を増やさない）
- 時間経過やイベントによる自動アーカイブ
- 複数選択モード・一括アーカイブ / 一括削除
- 専用の全画面 `/sessions` ページ
- サイドバー検索での会話本文 FTS5 全文検索（本文検索は既存の `/search` が担う）
- 未読 / 既読状態のサーバー同期（現行どおり端末ローカル `localStorage` に留める）
- `node ⇔ hub` 間の双方向マージ同期（単一権威＋片方向キャッシュで競合自体を発生させない）

---

## 2. 現状の確認

| 場所                                                        | 現状                                                                                                            |
| :---------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- |
| `crates/fxg-db/migrations/0001_initial.sql`                 | `sessions.archived_at` を持ち、`session_events` の `SessionArchived` から投影                                   |
| `crates/fxg-hub/src/state/sessions.rs` (`archive_session`)  | 実行ノードへ `NodeRpcRequest::ArchiveSession` を中継。ノードオフライン・破棄済み一時 VM では失敗                |
| `crates/fxg-api/src/handlers/sessions.rs` (`list_sessions`) | `project_id` / `node_id` / `status` / `include_archived` / `limit` / `cursor` のみ。`q` や `archived_only` なし |
| `ui/src/lib/stores/pinned.svelte.ts`                        | `localStorage["fxg:pinned_sessions"]` のみ。端末間同期なし・サーバー側ソートなし                                |
| `ui/src/lib/components/layout/AppSidebar.svelte`            | 未アーカイブ全件をプロジェクト別展開、下部に `Archived` 折りたたみ枠。検索は読み込み済み 100 件のみ             |
| `crates/fxg-cli/src/commands/session.rs`                    | `fxg session list --archived` / `archive` / `unarchive` をローカルノード API (`node.addr`) 経由で実行           |

関連する既存原則:

- `docs/02-database-schema.md` §0: `node.db` と `hub.db` は同一 DDL・単一マイグレーションセットを共有する
- `docs/02-database-schema.md` §1.3 / §2: `sessions.*` は `session_events` から完全再構築できる投影であり、`drafts` のように実行履歴ではないユーザー編集データはイベントログに載せない例外とする
- `AGENTS.md`: リファクタリングや仕様変更時に冗長な後方互換コードを残さず、呼び出し元も含めて一貫して変更する

---

## 3. 設計方針

### 3.1 整理メタデータを `session_events` から分離する

`archived_at` と `pinned_at` は「エージェントの実行履歴」ではなく「ユーザーがセッション一覧をどう整理しているか」というビュー状態である。これを `session_events` に載せると次の問題が起きる。

- 実行ノードがオフラインまたは破棄済み一時 VM のセッションをアーカイブ・ピン留めできない
- UI の整理操作のたびに `node_seq` が進み、Outbox 同期や既読判定の基準と干渉する
- `sessions` 投影を `session_events` から再構築する原則と、ハブ側での即時整理が両立しない

そのため、`drafts` と同様に **整理メタデータを `session_events` から切り離した専用テーブル（`session_organization`）** で管理する。

- `UnifiedEventPayload::SessionArchived`、`EventType::SessionArchived`、`NodeRpcRequest::ArchiveSession`、`NodeRpcResponse::Archive` は廃止する
- `sessions.archived_at` カラムを廃止し、`sessions` テーブルは純粋に「`session_events` の投影（＋ `synced_up_to_node_seq`）」という不変条件を維持する

### 3.2 単一権威と Hub → Node 片方向キャッシュ同期

双方向マージや LWW 競合解決を持ち込まず、**書き込み権威を常に 1 つに固定**する。

```text
[スタンドアロン運用（未ペアリング）]
  Local UI / CLI ──REST/WS──> Node (node.db: 権威)

[ハブ運用（ペアリング済み）]
  Web UI / PWA ───REST/WS──> Hub (hub.db: 権威)
                                │
                                │ 片方向ミラー (SyncSessionOrganization)
                                v
  Local UI / CLI ─READ ONLY─> Node (node.db: 読み取り専用キャッシュ)
```

- **ハブ運用時（ペアリング済み）**:
  - `hub.db` が唯一の書き込み権威。ハブは `node_rpc` を呼ばずに `hub.db` の `session_organization` を直接更新する。これにより、オフラインノードや破棄済み一時 VM のセッションも即座に Archive / Pin できる。
  - 更新後、ハブは接続中の全クライアントへ Client WS で変更通知を配信し、対象セッションの所有ノード（常駐ノード）が接続中であれば `HubToNodeMsg::SyncSessionOrganization` で差分を片方向プッシュする。
  - 常駐ノードの再接続時（`NodeHello` 応答時）に、ハブはそのノード配下の整理メタデータをスナップショットとして片方向同期し、`node.db` の読み取りキャッシュを最新化する。
  - ペアリング済みノードのローカル API（`localhost:7860` / CLI）からの整理変更リクエストは **読み取り専用として拒否**（`ErrorCode::HubManaged`）する。これにより、ノード側に未同期のローカル整理変更が生まれず、マージ競合が構造的に発生しない。
- **スタンドアロン運用時（未ペアリング）**:
  - `node.db` が唯一の書き込み権威となり、ローカル Web UI / CLI から読み書きできる。
  - ペアリング解除（`ClearPairing`）時は、`node.db` にミラーされていた整理キャッシュをそのままスタンドアロン権威として引き継ぐ。

### 3.3 自動 Unarchive・自動 Unpin・Needs Attention の不変条件

1. **Archive 時に自動 Unpin**:
   `archived = true` の更新では同一トランザクションで `pinned_at = NULL` とする。アーカイブ済みセッションが `pinned_at IS NOT NULL` になる状態を作らない。
2. **Pin 時の整合**:
   アーカイブ済みセッションへの `pinned = true` は拒否（`ErrorCode::InvalidState`）するか、UI 上は Archived タブでは Pin ボタンを出さない。
3. **再送信時の自動 Unarchive**:
   アーカイブ済みセッションに対してプロンプトが送信されたら自動で `Active`（`archived_at = NULL`）に戻す。
   - スタンドアロンノード: `SendPrompt` 処理時に `node.db` の `archived_at` を解除し、Client WS で通知する。
   - ハブ運用時:
     - ハブ経由の `SendPrompt`: ハブがコマンド転送と同時に `hub.db` の `archived_at` を解除し、Client WS 通知＋ノードへ片方向ミラーする。
     - ペアリング済みノード直結（CLI / `localhost:7860`）からの `SendPrompt`: ノードは `UserMessage` イベントを発行して Outbox へ流す。ハブが `EventBatchPush` で `UserMessage` を取り込んだ際、**`event.created_at > session_organization.archived_at`** を満たす場合だけハブ側で `archived_at = NULL` を適用し、Client WS 通知＋ノードへ片方向ミラーする。
   - `event.created_at > archived_at` の条件により、`ResyncRequest` で過去の `UserMessage` が再送されてもアーカイブ済みセッションが誤って復帰することはない。
4. **Needs Attention の維持**:
   `waiting_permission` / `waiting_input` のセッションはアーカイブ中でも Needs Attention の対象に残す（現行仕様を維持）。`Active` タブ表示中であってもアーカイブ済みの承認/質問待ちを取りこぼさないよう、クライアントは要対応セッションを独立して追跡する（§7.5）。

---

## 4. データモデル

`crates/fxg-db/migrations/0007_session_organization.sql` で `session_organization` テーブルを `node.db` / `hub.db` の両方に追加する（単一スキーマ原則）。

### 4.1 テーブル構成

| カラム        | 型 / 制約                                                            | 責務                                               |
| :------------ | :------------------------------------------------------------------- | :------------------------------------------------- |
| `session_id`  | `TEXT PRIMARY KEY REFERENCES sessions(session_id) ON DELETE CASCADE` | 対象セッション ID                                  |
| `archived_at` | `INTEGER NULL`                                                       | アーカイブ時刻（Unix epoch ms）。`NULL` = Active   |
| `pinned_at`   | `INTEGER NULL`                                                       | ピン留め時刻（Unix epoch ms）。`NULL` = 未ピン留め |
| `updated_at`  | `INTEGER NOT NULL`                                                   | 最終更新時刻（Unix epoch ms）                      |

制約・インデックス:

- `CHECK (archived_at IS NULL OR pinned_at IS NULL)` — Archive 済みと Pin 済みの同時成立を DB レベルで禁止
- `idx_session_org_archived ON session_organization(archived_at DESC, session_id ASC) WHERE archived_at IS NOT NULL` — `Archived` タブのキーセット取得用
- `idx_session_org_pinned ON session_organization(pinned_at DESC, session_id ASC) WHERE pinned_at IS NOT NULL` — ピン留め優先ソート補助

### 4.2 既存データ移行と掃除

`0007_session_organization.sql` で次を 1 回で適用する。

1. `sessions` に `archived_at IS NOT NULL` の行があれば `session_organization(session_id, archived_at, pinned_at, updated_at)` へコピーする
2. `sessions` から `archived_at` カラムを削除する（`ALTER TABLE sessions DROP COLUMN archived_at`）
3. `session_events` から旧 `event_type = 'session_archived'` 行を除外または再構築時に無視するよう整理する（`node_seq` の欠番を避けるため、既存 DB に残る旧行の扱いは Phase 1 実装時に確認する。`0007` で削除せず読み飛ばすか、プレリリース前提で `fxg internal wipe` を許容するかも §11 に記載）

### 4.3 不変条件

1. 行が存在しないセッションは `archived_at = NULL, pinned_at = NULL`（Active かつ未ピン留め）と同等とする。両方 `NULL` へ戻った行は削除してテーブルを疎（sparse）に保つ。
2. `SessionDeleted` 適用時（tombstone 化時）は `session_organization` の該当行を削除する。
3. 投影の全量再構築（`session_events` 再生）は `session_organization` を書き換えない。

---

## 5. 同期プロトコル（Hub → Node 片方向キャッシュ & Client WS）

### 5.1 Node ⇔ Hub（`crates/fxg-protocol/src/node_hub.rs`）

`HubToNodeMsg` に片方向同期メッセージを追加し、`NodeRpcRequest::ArchiveSession` / `NodeRpcResponse::Archive` を削除する。

```text
HubToNodeMsg::SyncSessionOrganization {
    entries: Vec<SessionOrganizationEntry>, // { session_id, archived_at, pinned_at, updated_at }
    full_snapshot: bool,
}
```

- **`full_snapshot = false`（増分プッシュ）**:
  ハブ上で整理メタデータが変更された直後、対象セッションの所有ノードがオンラインなら 1 件だけ送る。ノードは `archived_at` / `pinned_at` が両方 `None` なら該当行を削除、それ以外は upsert する。
- **`full_snapshot = true`（再接続スナップショット）**:
  `NodeHello` 受信時、ハブはその `node_id` に属する非空の `session_organization` 行を一覧にして送信する。ノードは 1 トランザクションでローカルの `session_organization` をスナップショットで置換する（`node.db` にまだ存在しない `session_id` は無視し、未知セッションによる FK エラーを起こさない）。
- 一時 VM ノード（`is_ephemeral = true`）は使い捨てでありローカル一覧 UI を持たないため、ハブから `SyncSessionOrganization` を送る必要はない。

### 5.2 Client WS（`crates/fxg-protocol/src/client_api.rs`）

`ServerWsMessage` に `DraftChanged` と同型の軽量通知を追加する。

```text
ServerWsMessage::SessionOrganizationChanged {
    session_id: SessionId,
    archived_at: Option<i64>,
    pinned_at: Option<i64>,
}
```

- ハブ上で整理状態が変わったとき（手動操作・自動 Unarchive）、ハブは接続中の全 Client WS へブロードキャストする。
- ノード上で整理状態が変わったとき（スタンドアロンでの操作、またはハブからの `SyncSessionOrganization` 反映時）、ノードはローカル接続中の Client WS へブロードキャストする。
- クライアントは受信した `archived_at` / `pinned_at` を即座にローカル一覧へ反映し、タブを跨ぐ移動や Pin ソート順の更新をリロードなしで追従させる。

---

## 6. REST API・プロトコル変更

型の正は `crates/fxg-protocol/` と生成済み `ui/src/lib/generated/bindings.ts` とする。

### 6.1 `SessionSummary` と `ProjectSummary` の拡張

- `SessionSummary`:
  - 既存の `archived_at: Option<i64>` に加え、**`pinned_at: Option<i64>`** を追加する（どちらも `session_organization` の `LEFT JOIN` から取得）。
- `ProjectSummary`:
  - 既存の `has_sessions: bool` に加え（または置き換えて）、**`active_session_count: u32`** と **`archived_session_count: u32`** を返す。
  - これにより、`Archived` / `All` タブで各プロジェクト初期 5 件だけ読み込んだ状態でも、プロジェクトヘッダーの件数表示と「他 N 件を表示」ボタンを正確に描画できる。

### 6.2 `GET /api/v1/sessions` の拡張

| クエリ引数          | 型 / 既定                                        | 内容                                                                                                                            |
| :------------------ | :----------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| `archive_state`     | `active` \| `archived` \| `all`（既定 `active`） | 旧 `include_archived: bool` を置換。3 タブに直接対応する                                                                        |
| `q`                 | `Option<String>`                                 | メタデータ部分一致検索（大文字小文字無視）。`title` / `project_id` / `projects.name` / `local_path` / `git_branch` / `agent_id` |
| `project_id`        | `Option<ProjectId>`                              | 既存。特定プロジェクトに絞り込み                                                                                                |
| `node_id`           | `Option<NodeId>`                                 | 既存。実行ノードで絞り込み                                                                                                      |
| `agent_id`          | `Option<String>`                                 | 新規。エージェント ID で絞り込み                                                                                                |
| `status`            | `Option<String>`                                 | 既存をカンマ区切り複数指定可へ拡張（例: `status=waiting_permission,waiting_input`）                                             |
| `per_project_limit` | `Option<u32>`（上限 50）                         | 新規。`project_id` 未指定時、SQLite ウィンドウ関数で各プロジェクト最大 N 件ずつ 1 リクエストで取得する                          |
| `limit`             | `Option<u32>`（既定 100、上限 200）              | 既存。グローバル取得または単一プロジェクト追加読み込み時の上限                                                                  |
| `cursor`            | `Option<String>`                                 | 既存（不透明カーソル）。並び順に合わせてエンコード形式を拡張                                                                    |

並び順とキーセットカーソル:

- **`archive_state = active` / `all`**:
  `(pinned_at IS NOT NULL) DESC, sessions.updated_at DESC, sessions.session_id ASC`
  - Pin 済みセッションが必ず先頭ページに含まれるため、件数が増えても Pin セッションがページ外に落ちない。
- **`archive_state = archived`**:
  `session_organization.archived_at DESC, sessions.session_id ASC`
  - 最近アーカイブしたセッションほど上に来る。
- **`per_project_limit` 指定時の `project_cursors`**:
  各プロジェクトごとに `per_project_limit + 1` 件をウィンドウ関数で切り出すため、追加の `EXISTS` プローブなしで各プロジェクトの正確な `next_cursor`（続きの有無）を返せる。1 つの活発なプロジェクトがグローバル上限 100 件を占有して他プロジェクトが初期表示から消える問題も同時に解消される。

### 6.3 整理メタデータ更新 API

既存の `POST /api/v1/sessions/:id/archive` を置き換え、Archive / Pin を 1 つの原子的なエンドポイントに統合する。

- **`PATCH /api/v1/sessions/:id/organization`**
  - Request: `{ archived?: bool, pinned?: bool }`（省略したフィールドは変更しない）
  - Response: `{ session_id, archived_at, pinned_at }`
  - 規則:
    - `archived: Some(true)` かつ `pinned: Some(true)` は `400 Bad Request`
    - `archived: Some(true)` は自動的に `pinned_at = None` とする
    - すでにアーカイブ済みのセッションに対する `pinned: Some(true)`（`archived: Some(false)` を伴わない場合）は `ErrorCode::InvalidState`
    - ペアリング済みノードのローカル API で呼ばれた場合は `403 Forbidden` + **`ErrorCode::HubManaged`**（新設、`ui/messages/en.json` にエラー文言を追加）
  - 監査ログ: `session_organization_update`（対象 `session_id` と変更後の `archived` / `pinned` を記録）

### 6.4 CLI（`crates/fxg-cli/`）

- `fxg session list`:
  - `--archived`（アーカイブ済みのみ）と `--all`（両方）を `archive_state` に対応させ、`--query` / `--agent` を必要に応じて利用可能にする。一覧出力に Pin マークを表示する。
- `fxg session archive` / `unarchive` / `pin` / `unpin`:
  - 新エンドポイント `PATCH /api/v1/sessions/:id/organization` を呼び出す。
  - ノードがハブとペアリング済みの場合、サーバーが返す `ErrorCode::HubManaged` を受け取り、「このノードはハブとペアリングされているため、アーカイブ・ピン操作はハブから実行してください」と英語メッセージで明示する。

---

## 7. Web UI / PWA 設計（`ui/`）

Desk デザインシステムとレスポンシブ原則（`docs/07-web-ui-and-pwa.md` §2）に従い、サイドバーの縦幅を圧迫しないコンパクトな構成にする。

### 7.1 サイドバー上部レイアウト

```text
[ Header: FlexAgent / Collapse ]
[ Nav strip: New | Projects | External | Search | Settings ]
[ Search input (q) ][ Filter button ][ View button ]
[ Tabs: Active (n) | Archived | All ]
[ (conditional) Needs attention strip ]
[ Session list ]
[ Footer: ProblemBadge / ConnectionMenu ]
```

- 従来のサイドバー最下部にあった折りたたみ式 `Archived` セクションは廃止し、3 タブへ統合する。
- タブ選択状態は端末ローカルに保持する（またはリロード時は既定 `Active`）。

### 7.2 3 タブの取得・表示挙動

| タブ       | API クエリ（Project 表示時）                                       | 展開・上限                                                        |
| :--------- | :----------------------------------------------------------------- | :---------------------------------------------------------------- |
| `Active`   | `archive_state=active&limit=200`（フィルタ・`q` 付与）             | **全件展開**（手動 Archive でアクティブ件数を保つ前提）           |
| `Archived` | `archive_state=archived&per_project_limit=5`（フィルタ・`q` 付与） | 各プロジェクト初期 **5 件** ＋「Show more (残り N 件)」で追加読込 |
| `All`      | `archive_state=all&per_project_limit=5`（フィルタ・`q` 付与）      | 各プロジェクト初期 **5 件** ＋「Show more (残り N 件)」で追加読込 |

- `Time`（時系列フラット）表示時は `per_project_limit` を外し、`limit=50` ＋末尾の「Load older sessions」（または自動追加読み込み）でグローバルページングする。
- `All` タブのアーカイブ済み行には、現行どおり控えめな `opacity-70` と小さなアーカイブアイコンを付けて `Active` 行と視覚的に区別する。

### 7.3 ビュー切替（Project / Worktree / Time ＋ Fork ネスト）

検索バー右端のコンパクトな View ポップオーバーから切り替えられ、設定は端末ローカル（`localStorage["fxg:sidebar_view"]`）に保存する。全タブ共通で既定は **`Project`** とする。

1. **Group by**:
   - **`Project`**（既定）: 論理プロジェクト別（現行と同じ折りたたみ状態を `localStorage` に保持）。
   - **`Worktree`**: `(project_id, local_path)`（ブランチ名 / Worktree ラベル付き）でグルーピング。同一 Worktree 上の複数セッションをまとめて俯瞰でき、メインリポジトリと Worktree を区別して表示する。
   - **`Time`**: プロジェクトを跨いだ時系列フラット表示。`Today` / `Yesterday` / `Last 7 days` / `Older` の日付バケット見出しで区切る（`Active` / `All` でピン留めがある場合は先頭に `Pinned` バケットを置くか、直近位置に固定）。
2. **Toggle: `Nest forked sessions`**（既定 `false`）:
   - ON のとき、`parent_session_id` を持ち、同じグループ内に親セッションが存在する Fork セッションを親の直下にインデントして入れ子表示する（親が別タブ・未読み込み・削除済みの場合は通常行として表示）。

### 7.4 行のワンクリック Archive（Undo トースト付き）と Pin

- **ワンクリック Archive / Unarchive**:
  - 各行のホバーアクション（タッチ端末では常時表示のコンパクトアクション）に、Pin ボタン・`...` メニューと並べて **Archive（Archived タブでは Unarchive）ボタン** を配置する。
  - クリックすると即座に `PATCH /api/v1/sessions/:id/organization` を呼び、リストから移動させると同時に Sonner トースト（`Session archived` ＋ **`Undo`** ボタン）を表示する。
  - Archive 前に Pin されていたセッションで **Undo** を押した場合は、`{ archived: false, pinned: true }` を送って Pin 状態も元に戻す。
- **サーバー同期 Pin**:
  - `ui/src/lib/stores/pinned.svelte.ts`（`localStorage`）を廃止し、`SessionSummary.pinned_at !== null` を正とする。
  - Pin の配置は現行どおり各グループ（Project / Worktree / Time）の先頭固定を維持する。
- **ペアリング済みローカルノードでの読み取り専用表示**:
  - `connection.role === "local_node"` かつ `sync.hubLink !== "standalone"` のとき、サイドバーおよび `SessionActionsMenu` の Archive / Pin 操作は非活性（またはツールチップ付きで「Managed on Hub」と明示）にし、誤操作を防ぐ。

### 7.5 サーバー側検索・フィルタと Needs Attention

- **検索 (`q`)**:
  - 入力から 250ms デバウンスして選択中タブの `GET /api/v1/sessions` を叩く（クライアント側の 100 件フィルタを撤廃）。
  - 検索文字列がある間はプロジェクト折りたたみを自動展開し、クリアすると元の折りたたみ状態へ戻す。
- **フィルタポップオーバー**:
  - `Node` / `Agent` / `Status` の 3 軸を選択可能にし、1 つ以上有効な間はフィルタボタンに件数バッジとリセット操作を表示する。
- **Needs Attention の取りこぼし防止**:
  - `Active` タブ表示中でもアーカイブ済みの `waiting_permission` / `waiting_input` セッションを検知できるよう、ストアは `GET /api/v1/sessions?archive_state=all&status=waiting_permission,waiting_input&limit=50`（または `refreshSessions` と並列の軽量取得）で要対応セッションを常に最新保持し、サイドバー上部の Needs Attention バーを駆動する。

---

## 8. 実装フェーズ

### Phase 1: DB・プロトコル・単一権威バックエンド

1. `crates/fxg-db/migrations/0007_session_organization.sql` を追加（`session_organization` 作成・データ移行・`sessions.archived_at` 削除）
2. `crates/fxg-protocol`:
   - `SessionSummary.pinned_at`、`ProjectSummary` の件数フィールド、`ArchiveState`、`UpdateSessionOrganizationRequest/Response`、`ServerWsMessage::SessionOrganizationChanged`、`HubToNodeMsg::SyncSessionOrganization`、`ErrorCode::HubManaged` を追加
   - `UnifiedEventPayload::SessionArchived`、`EventType::SessionArchived`、`NodeRpcRequest::ArchiveSession`、`NodeRpcResponse::Archive`、`SessionArchiveRequest/Response` を削除
3. `crates/fxg-db`:
   - `session_organization` の CRUD とスナップショット置換クエリを実装
   - `SessionFilter` / `list_session_page` を `archive_state` / `q` / `agent_id` / 複数 `status` / `per_project_limit` / `pinned` 優先キーセット対応へ拡張
   - `list_projects` に `active_session_count` / `archived_session_count` を追加
4. `fxg-api` / `fxg-hub` / `fxg-node`:
   - `PATCH /api/v1/sessions/:id/organization` を実装（ハブ単一権威、ペアリング済みノードの `HubManaged` 拒否、スタンドアロン書き込み許可）
   - ハブからの片方向同期（変更時の増分プッシュ＋`NodeHello` 時のフルスナップショット）と Client WS ブロードキャストを実装
   - `SendPrompt` / `UserMessage` 取り込み時の自動 Unarchive を実装
5. `fxg-cli`: 新 API・エラーコード対応（`session list` / `archive` / `unarchive` / `pin` / `unpin`）
6. `mise run types` で `ui/src/lib/generated/bindings.ts` を更新し、`ui/messages/en.json` に `ErrorCode::HubManaged` 文言を追加

### Phase 2: サイドバー 3 タブ・サーバー側検索・ワンクリック Archive・Pin 同期

1. `ui/src/lib/stores/pinned.svelte.ts` を廃止し、`sync.svelte.ts` で `SessionSummary.pinned_at` と `SessionOrganizationChanged` WS 通知を扱う
2. `sync.svelte.ts` にタブ別取得（`Active` 全件 / `Archived`・`All` の `per_project_limit=5`）・サーバー側検索/フィルタ・要対応セッションの独立取得を実装
3. `AppSidebar.svelte` と `SessionActionsMenu.svelte` を更新:
   - 3 タブ（`Active` / `Archived` / `All`）導入、下部 `Archived` 枠を廃止
   - 行のワンクリック Archive / Unarchive（Undo トースト付き）
   - フィルタポップオーバー（`Node` / `Agent` / `Status`）
   - ペアリング済みローカルノード時の読み取り専用 UI

### Phase 3: ビュー切替（Worktree / Time / Fork ネスト）とドキュメント昇格

1. `AppSidebar.svelte` に View ポップオーバー（`Project` / `Worktree` / `Time` ＋ `Nest forked sessions`）を実装
2. 日付バケット表示・Worktree グルーピング・Fork 親子インデント表示を実装（モバイル幅でのレイアウト・操作性確認を含む）
3. ステート docs（`docs/01`, `docs/02`, `docs/03`, `docs/05`, `docs/07`）と changelog を更新し、本 Proposal を `Implemented` へ昇格

---

## 9. 代替案と却下理由

| 案                                                               | 却下理由                                                                                          |
| :--------------------------------------------------------------- | :------------------------------------------------------------------------------------------------ |
| 専用 `/sessions` ページを新設してサイドバーと分離                | サイドバー内でタブ切替した方が遷移コストが低く、日常のセッション切替と過去確認が 1 箇所で完結する |
| 3 状態（`Active` / `Done` / `Archived`）の導入                   | `Done` と `Archived` の境界が曖昧になり運用コストが増える。2 状態で十分                           |
| 時間経過・Worktree 削除による自動アーカイブ                      | ユーザーの知らないうちにセッションが移動すると予測可能性が下がる。明示操作＋Undo を優先           |
| 手動フォルダ / タスク / タグの導入                               | 作成・分類の維持コストが高い。既存の Project / Worktree / Fork 構造で十分に整理できる             |
| `SessionArchived` イベントを維持しオフライン時だけフォールバック | 書き込み権威が 2 つに分裂し、再接続時の整合・イベント再構築が複雑化する                           |
| 整理メタデータを LWW で `node ⇔ hub` 双方向同期                  | 単一ユーザー運用ではハブ単一権威＋片方向キャッシュで十分であり、競合解決の複雑さを排除できる      |

---

## 10. テスト計画

- **`fxg-db`**:
  - `0007` マイグレーションで既存の `sessions.archived_at` が `session_organization` へ移行されること
  - `CHECK (archived_at IS NULL OR pinned_at IS NULL)` と自動 Unpin の保証
  - `archive_state`（`active` / `archived` / `all`）、`q`、`agent_id`、複数 `status`、`per_project_limit`＋`project_cursors`、`pinned` 優先キーセットページングの正確性
  - `session_events` からの全量再構築が `session_organization` を破壊しないこと
- **`fxg-protocol`**:
  - `specta` バインディング生成と新規型・`SessionOrganizationChanged`・`SyncSessionOrganization` の JSON 往復
  - `ErrorCode::ALL` と `ui/messages/en.json` の契約テスト
- **`fxg-hub` / `fxg-node` / `fxg-api`**:
  - ハブでオフラインノードおよび終了済み一時 VM のセッションを即座に Archive / Pin できること
  - ペアリング済みノードのローカル API が `ErrorCode::HubManaged` を返し、スタンドアロンノードでは書き込めること
  - ハブでの変更がオンラインノードへ増分同期され、オフラインだったノードの再接続時（`NodeHello`）にフルスナップショットで一致すること
  - ハブ経由およびペアリング済みノード直結からの `SendPrompt`（`UserMessage` 受信）で自動 Unarchive され、過去イベントの `ResyncRequest` では誤って Unarchive されないこと
  - Client WS の `SessionOrganizationChanged` が同一ストアの全接続クライアントへ届くこと
- **`ui`**:
  - `AppSidebar` の 3 タブ切替、`Archived` / `All` の初期 5 件＋「もっと見る」、サーバー側検索デバウンス、フィルタポップオーバー
  - ワンクリック Archive と Undo トースト（Pin 復元を含む）
  - ビュー切替（`Project` / `Worktree` / `Time`）および Fork 親子ネスト描画
  - ペアリング済みローカルノード接続時の読み取り専用表示
  - `Active` タブ表示中でもアーカイブ済みの `waiting_permission` が Needs Attention に表示されること

---

## 11. 実装前の確認事項

1. **既存 DB の `session_events` に残る旧 `session_archived` 行の扱い**:
   `0007_session_organization.sql` で移行する際、過去の `session_archived` 行は `node_seq` 連番の整合（欠番なし）を保つため物理削除せず「未知の旧イベントとしてデコード時に無視」するか、あるいはプレリリース方針（`docs/02` 冒頭）に従い既存 DB のマイグレーション時に削除＋再構築非対象とするかを Phase 1 着手時に最終確認する。
2. **旧 `localStorage["fxg:pinned_sessions"]` からの初回移行**:
   既存のローカル Pin 状態を引き継ぐ初回ワンショット移行（ログイン後にサーバーへ `pinned: true` を送って `localStorage` キーを削除）を入れるか、クリーンに破棄するかを Phase 2 着手時に判断する。

---

## 12. ドキュメント更新

実装完了時に以下を更新し、本 Proposal を `Implemented` へ昇格する。

- `docs/01-architecture-and-sync.md` §2: 整理メタデータの単一権威と Hub → Node 片方向キャッシュ同期
- `docs/02-database-schema.md`: `session_organization` テーブルの責務、ロール差分、`sessions.archived_at` 廃止
- `docs/03-protocol-and-api.md` §1.3 / §2.2 / §3.1 / §3.2: `SessionArchived` 廃止、`SyncSessionOrganization`、`GET /api/v1/sessions` 拡張、`PATCH /api/v1/sessions/:id/organization`、`SessionOrganizationChanged`
- `docs/05-cli-and-config.md`: `fxg session` の整理コマンドとペアリング時の読み取り専用境界
- `docs/07-web-ui-and-pwa.md` §3.2: サイドバーの 3 タブ・ビュー切替・サーバー側検索・ワンクリック Archive・Pin 同期
- `docs/proposals/README.md`: ステータス更新
- `docs/changelog/`: DB マイグレーション・プロトコル変更・複数クレート構造変更のため完了時に 1 件作成
