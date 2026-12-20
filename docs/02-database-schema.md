# 02. データベーススキーマ設計（`node.db` / `hub.db` 単一スキーマ）

FlexAgentは外部DBミドルウェアを必要としない **SQLite (`sqlx`)**
を採用し、WALモード (`PRAGMA journal_mode = WAL;`) で動作します。
E2E暗号化を行わないため、ハブ側で会話履歴の構造化クエリおよび
**FTS5（全文検索）** がそのまま利用可能です。

`node.db`（各ノード: `<data>/node/node.db`）と `hub.db`（ハブ:
`<data>/hub/hub.db`）は、**同一のDDL・同一のテーブル名・単一のマイグレーションセット**
（`crates/fxg-db/migrations/`）から生成される「1つのスキーマ」を共有します。
両者の違いは **「行のスコープ」と「実行ロール」だけ**
であり、スキーマ対称性は「規約」ではなく 「単一定義」によって保証されます。

マイグレーションは `crates/fxg-db/migrations/` の連番セットで管理し、`0001_initial.sql` に加えて追加マイグレーション（インデックス、承認 / 質問 ID のスコープ、`warm_idle_secs` など）を適用します。最新スキーマを直接作成するのは初回の `0001_initial.sql` だけです。
プレリリース前の開発 DB は互換性を持たないため、**適用済みのマイグレーションを変更した場合**は `fxg internal wipe` で作り直します（sqlx のチェックサム検証により、旧 DB は起動時にマイグレーションエラーになります）。追加マイグレーションは既存 DB にも通常どおり適用されます。

---

## 0. 単一スキーマ原則

### 0.1 3つの原則

1. **スキーマは1本**: 役割専用のテーブル（`push_subscriptions` 等）やカラム
   （`synced_up_to_node_seq` 等）も両DBに作成し、使わない側では 空 /
   未使用のまま放置する。DDL・クエリ・マイグレーションを1本に保つことを優先する
   （空テーブル・未使用カラムの実害はない）。
2. **同期はイベントログ1本**:
   セッションのメタデータ（作成・タイトル・ステータス・モード）も
   `session_events` 上のイベントとして記録する。ハブの `sessions` /
   `permission_requests` はイベントから適用される**投影（projection）** であり、
   別系統のメタデータ同期は存在しない。
3. **書き込み権威は1つ**: セッション状態を書き換えられるのは**実行ノードのみ**。
   ハブは (a) クライアントコマンドの転送 (b)
   受信イベントの追記と投影適用
   だけを行い、クライアント要求に応じてセッション状態を直接書き換えない。

### 0.2 ロール差分（ノード / ハブ）

| 項目                                 | ノード (`node.db`)                                   | ハブ (`hub.db`)                                                    |
| :----------------------------------- | :--------------------------------------------------- | :----------------------------------------------------------------- |
| `nodes`                              | 自分自身の1行のみ（FK参照・実行状態用）              | 全ノード（`NodeHello` で更新。`token_hash` はハブのみ使用）        |
| `projects` / `project_node_bindings` | 自ノードが関与する分のみ                             | 全ノード分（ノード報告の集約。ハブが権威）                         |
| `sessions`                           | **権威**。自分のセッションのみ。直接書き込む         | **投影**。全ノード分。イベント適用でのみ更新                       |
| `session_events`                     | 自分のセッションのイベント。水位より後が Outbox 対象 | 全イベントの冪等追記。`cursor` はハブ配信用カーソル                |
| `session_events_fts`                 | 未使用（トリガは維持）                               | 全セッション横断検索用                                             |
| `drafts`                             | 未使用                                               | コンポーザー下書き（イベントログには載せない）                     |
| `permission_requests`                | 自分のセッション分の投影                             | 全会話分の投影（未解決の承認）                                     |
| `push_subscriptions`                 | 未使用                                               | PWA 購読管理（VAPID）                                              |
| `audit_logs`                         | ノードが受けた操作（ハブの RPC / コマンド）の記録    | ハブ経由操作の記録（同期対象外。各ストアが自分の観測事実のみ記録） |
| `sessions.synced_up_to_node_seq`     | 使用（ハブが ACK した水位）                          | 未使用（常に 0）                                                   |
| `sessions.last_node_seq`             | 永続化済み最新の `node_seq`（次はこの値 + 1 を採番） | 投影に適用済みの最大 `node_seq`                                    |

### 0.3 イベント適用と投影

ハブは `EventBatchPush` を受信すると、**同一トランザクション**で
イベントを `INSERT OR IGNORE`（`event_id` / `(session_id, node_seq)` の UNIQUE
制約で 冪等）し、続けて投影を更新します。投影の更新規則は以下で固定です：

```text
SessionCreated        → sessions 行の生成（project_id / node_id / local_path /
                        git_branch / is_worktree / agent_id /
                        parent_session_id / title / created_at）
                        ※ node_id は SessionCreated payload が保持する
                          (イベントログのみから投影を完全再構築可能にするため)
SessionTitleChanged   → sessions.title
SessionAgentBound     → sessions.agent_session_id
StatusChanged         → sessions.status
CapabilitiesUpdated   → sessions.current_mode / available_modes_json /
                        available_commands_json / config_options_json /
                        fork_scope
UsageUpdated          → sessions.usage_json (最新の used / size / cost。
                        累積ではなく最新の `usage_update` を上書き)
すべてのイベント      → sessions.last_node_seq = 適用済み最大 node_seq
                        sessions.updated_at = 最新イベントの created_at
PermissionRequest     → permission_requests 行を upsert (status = 'pending')
PermissionResolved    → permission_requests.status / resolved_by / resolved_at
                        (details_json に該当選択肢が無い場合は DbError::InvalidPayload で拒否。文字列フォールバックなし)
ElicitationRequest    → elicitation_requests 行を upsert (status = 'pending')
ElicitationResolved   → elicitation_requests.status / content_json / resolved_by /
                        resolved_at
SessionPermissionPolicyChanged → sessions.permission_policy
SessionDeleted        → sessions.deleted_at = tombstone イベントの created_at
                        + 本文イベントのパージ
                        + session_organization 行の削除
                        (本イベント (tombstone) と sessions 行は残す)
```

- `sessions.project_id` は例外で、イベント適用だけでなく実行ノードの `NodeHello`
  が報告する `project_node_bindings` / `SessionSyncState.project_id` でもハブが
  再割当します（`project_key` の変更を `SessionCreated` の再送で巻き戻さないため。
  `SessionCreated` の適用時も現在の binding を優先します）。
- `sessions.hub_deleted_at` は**ハブ所有の削除 tombstone**です。終了済みの一時VM
  セッションのように、ノードがもう `SessionDeleted` イベントを発行できない場合に
  ハブが設定します。イベント再生では消えず（`rebuild_projections` のリセット対象外）、
  一覧・取得・イベント追記から除外されます。設定時に本文イベント / 承認 / 質問 /
  整理メタデータをパージします。
- 投影はイベントログから**完全に再構築可能**です。`fxg-db` は再構築関数
  （イベント全量からの再生）を提供し、テストで「イベント適用後の状態 ==
  全量再構築後の状態」を 検証します。
- 未知のセッションのイベントは、バッチ内の `SessionCreated`（`node_seq = 1`）を
  先に適用することで FK 制約を満たします（イベントは `node_seq`
  昇順で送信される）。
- **削除済みセッションへの追記は破棄**します（tombstone 適用後の Resync
  再送や停止処理との競合で、パージ済みの会話内容が復活するのを防ぐ）。
  未知セッションへの `SessionDeleted`（Resync 由来）は FK 制約違反にせず
  no-op とします。
- **SQLite WAL の単一文 / `BEGIN IMMEDIATE` 原則**: deferred トランザクション内で `SELECT` の後に `INSERT` / `UPDATE` を行うと、読み取りスナップショットから書き込みロックへの昇格に失敗して `SQLITE_BUSY_SNAPSHOT` (517) を起こし、`busy_timeout` でも回復しない。イベント追記のガードは単一の `INSERT ... SELECT ... WHERE EXISTS (...)` に埋め込み、`session_organization` のような Read-then-Write 操作は必ず `BEGIN IMMEDIATE` で開始する。

### 0.4 同期の水位（ACK）とカーソル

- **水位（Watermark）**:
  「送信済み」は行単位フラグではなく、セッション単位の水位
  `sessions.synced_up_to_node_seq` で表現します。`node_seq`
  は実行ノードだけが採番する
  欠番のない連番のため、水位による表現が成立します。Outbox 抽出は
  `node_seq > synced_up_to_node_seq` の単純な述語になり、ACK 時の更新も O(1)
  です。
- **カーソル (`session_events.cursor`)**: そのDB（`node.db` / `hub.db`）が
  イベントを取り込んだ順の AUTOINCREMENT 連番です。クライアント（Web UI /
  PWA）の 差分再開カーソルとして使用します。クライアントは常にハブへ接続する
  ため、**常にハブの cursor を使います** （ノードの cursor は
  クライアントには見えません）。
  - 重複イベントは IGNORE されるため cursor には欠番が生じ得ますが、再開は
    `cursor > 最後に受信した cursor` で行うため欠番は問題になりません。

---

## 1. テーブル構成と責務

DDL・カラム・インデックスの正は `crates/fxg-db/migrations/` です。ここでは
テーブル間の責務と、ノード / ハブのロール差分だけを扱います。

| テーブル                                                                                      | 責務                                                                                                                  |
| :-------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| `nodes`                                                                                       | ノード登録簿。ハブは全ノード、ノードは自分自身の1行。`token_hash` はハブのみ使用。                                    |
| `projects` / `project_node_bindings`                                                          | 論理プロジェクトと、ノード上のローカルパス / Worktree の紐付け。                                                      |
| `sessions`                                                                                    | セッション状態。ノードが権威、ハブはイベントからの投影。承認ポリシー・使用量・アーカイブ / 削除状態もここに投影する。 |
| `session_events`                                                                              | Append-only のイベントログ。`cursor` はストアへの取り込み順、`node_seq` はセッション内の論理順。                      |
| `session_events_fts`                                                                          | `session_events` の FTS5 (trigram) 検索インデックス。                                                                 |
| `drafts`                                                                                      | コンポーザーの下書き。セッションに従属せず、イベントログには載せない。ハブのみが読み書きする。                        |
| `permission_requests` / `elicitation_requests`                                                | 未解決の承認 / 質問を引くための投影テーブル。                                                                         |
| `push_subscriptions`                                                                          | ハブの Web Push (VAPID) 購読（ノードは未使用）。                                                                      |
| `audit_logs`                                                                                  | 各ストアが自分の観測した操作を記録する監査ログ。同期対象外。                                                          |
| `node_settings` / `agent_settings` / `agent_aliases` / `custom_agents` / `project_path_links` | ノード所有の実行時設定。                                                                                              |
| `hub_settings` / `provisioners`                                                               | ハブ所有の実行時設定。                                                                                                |
| `secrets`                                                                                     | 秘密のメタデータ。値は `<data>/{node,hub}/secrets/<id>` に置く。                                                      |
| `node_pairing`                                                                                | ノードのハブ接続先。トークンは `<data>/node/node_token` に置く。                                                      |

### 1.1 重要な不変条件

- `session_events` は `event_id` と `(session_id, node_seq)` で一意。
- `sessions.last_node_seq` はノードでは永続化済み最新、ハブでは投影に適用済み最大。
- `sessions.synced_up_to_node_seq` はノード専用の ACK 水位。ハブでは未使用。
- `sessions.deleted_at` はノード由来の tombstone。行は残し、本文イベントと承認 / 質問をパージする。
- `sessions.hub_deleted_at` はハブ所有の削除 tombstone（終了済み一時VMセッション用）。投影再構築でも保持され、設定時に本文イベント・承認 / 質問・整理メタデータをパージする。
- 終了した一時VMノードの `project_node_bindings` は破棄し、プロジェクトにはセッションのみの Workspace として残す。
- ハブの定期メンテナンスは終了済み一時VMの binding、30 日を過ぎた `hub_deleted_at` セッション（子 Fork がないもの）、セッションも binding も持たない終了済み一時VMノード行を回収する。
- `sessions.permission_policy` は `ask` / `auto_allow_all`。
- 整理メタデータ（Archive / Pin）は `session_organization` にあり、
  `session_events` の投影ではない（イベント再生で変化しない）。自動アンアーカイブは
  (1) ハブが受理した `SendPrompt`、(2) ノードから受信した `UserMessage` のうち
  `created_at > archived_at` を満たすもの、の 2 経路のみで発生し、`ResyncRequest`
  による過去イベント再送では発動しない。

### 1.2 設定の所有者

実行時に変更する設定は所有者の DB にのみ保存し、ノード ⇔ ハブ間で同期・マージしない。

| 設定                                                                                                           | 所有者 / 保存場所                         |
| :------------------------------------------------------------------------------------------------------------- | :---------------------------------------- |
| `node_settings` / `node_pairing` / `agent_settings` / `agent_aliases` / `custom_agents` / `project_path_links` | `node.db`                                 |
| `hub_settings` / `provisioners`                                                                                | `hub.db`                                  |
| 秘密のメタデータ                                                                                               | `node.db` / `hub.db` の `secrets`         |
| 秘密の値                                                                                                       | `<data>/{node,hub}/secrets/<id>` (`0600`) |

単一行テーブルは `revision` による楽観的ロックを行い、競合は
`REVISION_MISMATCH` として返します。

### 1.3 下書き（イベントログの例外）

`drafts` はユーザーが書く可変データであり、セッションの実行履歴ではないため、
`session_events` / Outbox には載せません。

- クライアント面はハブのみなので、`hub.db` が唯一の権威。`node.db` のテーブルは単一スキーマ原則のために
  存在するが未使用。
- 更新は `revision` + `expected_revision` の楽観ロック。競合は `REVISION_MISMATCH`。
- 削除は `deleted_at` の tombstone。ハブの定期メンテナンスが 30 日より古い tombstone を物理削除する。
- 変更は Client WS の `DraftChanged { draft_id, revision, deleted }` で接続中のクライアントへ通知する。本文は通知に載せず、`GET /api/v1/drafts/:id` で再取得する。
- `session_id` に外部キーは張らない。下書きはセッションより長生きし、セッションなし下書きも持つため。
- 添付はメタデータ（`AttachmentMeta`）を `attachments_json` に保存し、共有する画像の実体は
  `<data>/hub/drafts/blobs/<sha256>` に置く。行には `sha256` / ファイル名 / MIME / サイズだけを残し、
  Base64 本文は保存しない。ローカルパス参照の添付は端末ローカル扱いのまま。
- 有効な下書きは最大 500 件、本文は 1 MiB まで。超過は `INVALID_STATE` として拒否する。
- 未参照の blob はハブの定期メンテナンスが削除する（tombstone が参照している間は保持）。
  アップロード直後でドラフトにまだ参照されていない blob を誤って消さないよう、1 時間の猶予期間を置く。
- クライアント面はハブのみのため node ⇔ hub の下書き複製は行わない。`node.db` の `drafts` は単一スキーマ原則のための未使用テーブル。

## 2. 正データと派生カラム

イベントログを唯一の正（Single Source of
Truth）とするため、テーブル上の以下のカラムは
すべて**派生データ**として扱います。派生カラムはクエリ性能のためにのみ存在し、
常にイベントログから再構築できることが要件です（再構築関数 + テストで保証）。

| 派生カラム / テーブル                                             | 生成源                                                                                   |
| :---------------------------------------------------------------- | :--------------------------------------------------------------------------------------- |
| `sessions.*`（`synced_up_to_node_seq` / `hub_deleted_at` を除く） | `session_events` の適用（§0.3 の投影規則）。`project_id` は現在の binding 報告でも再割当 |
| `permission_requests`                                             | `PermissionRequest` / `PermissionResolved` イベント                                      |
| `elicitation_requests`                                            | `ElicitationRequest` / `ElicitationResolved` イベント                                    |
| `session_events.searchable_text`                                  | `payload_json` からのテキスト抽出（`TerminalOutput` 等のバイナリ系は除外）               |

- `searchable_text` の生成責務はイベントを永続化する側（ノード /
  ハブ双方の受信ハンドラ）にあります。
- **削除は行を消さない (tombstone)**: `SessionDeleted` の適用時も `sessions`
  行は削除せず `deleted_at` を立て、本文イベントと `permission_requests` /
  `elicitation_requests`
  を物理削除します。行を残すのは Outbox / Resync
  で削除を伝播し、Fork 元参照 (`parent_session_id`)
  の FK 整合を保つためです（保存量は数百バイト）。削除済みセッションは
  一覧・取得の双方から除外され (`deleted_at IS NULL AND hub_deleted_at IS NULL`)、イベント追記は
  破棄されます（再送 tombstone 自体は冪等）。ハブ所有の `hub_deleted_at` は
  `rebuild_projections` 後も保持され、終了済み一時VMのセッションが復活しません。
- **アーカイブは可逆な整理メタデータ**: `session_organization` の
  `archived_at` が非 NULL のセッションは `archive_state=active` から除外されます。
  イベントログは保持され、`archived_at = NULL` に戻せば復元できます。
  `session_events` には載らないため、ハブはノードがオフラインでも整理できます。
- **一時VMの仮セッション行**: 一時VMプロビジョニング中（`NodeHello` 前）は、
  ハブが `sessions` 行を `status = 'provisioning'`
  で先行挿入します（`upsert_provisional_session`。イベントではなく投影行）。
  ノードの `SessionCreated` が upsert で派生カラムを上書きし、以降は通常の
  イベント投影に合流します（全量再構築時には失われ得るベストエフォートの表示用状態）。

---

## 3. クエリ・同期・運用のポイント

- **共通クレート `fxg-db`**:
  単一スキーマ・単一マイグレーションセット・単一のクエリ層を持ち、
  実行ロール（`Node` / `Hub`）パラメータで挙動（Outbox 送信 / 中継 / Push
  等）だけを分岐させます。ハブ Web UI が `hub.db` を読む場合も、CLI と
  ノードの制御 API が `node.db` を読む場合も、同じ JSON レスポンス型
  (`SessionDetail`, `SessionEvent`) を返却できます。
- **ノードの自己登録**: ノードは起動時に `nodes` テーブルへ自分自身の行を upsert
  し、 プロジェクト解決結果を `projects` / `project_node_bindings` へ upsert
  します （ハブへの `NodeHello` 報告と同一の情報源）。
- **水位ベース Outbox**: Outbox Sync Worker は
  `SELECT ... FROM session_events e JOIN sessions s USING (session_id)
  WHERE e.node_seq > s.synced_up_to_node_seq ORDER BY e.node_seq`
  で未送信イベントを抽出し、 `EventBatchAck` 受信時に
  `sessions.synced_up_to_node_seq` を更新します。
- **ハンドシェイク再同期**: `NodeHello`（`SessionSyncState` 一覧）とハブの
  `last_node_seq` を比較し、 欠落・遅延のあるセッションは
  `ResyncRequest { sessions: [{ session_id, from_node_seq }] }` で
  再送を要求します（ハブDBを再構築した場合の自動復元）。
- **日本語・ソースコード検索に強い `trigram` トークナイザ**: SQLite FTS5の
  `tokenize='trigram'`
  を使うことで、形態素解析器なしで日本語の会話（「認証エラー」「データベース」）も関数名・識別子（`AgentDriver`）も高速に全文検索できます。
  - 制約: trigram は 3 文字未満の検索語ではヒットしないため、検索 UI では 3
    文字以上を要求するか、LIKE 検索へフォールバックします。
