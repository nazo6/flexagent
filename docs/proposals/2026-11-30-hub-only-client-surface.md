# クライアント面のハブ一本化（ノードの UI・ローカル API 撤去）

- **日付**: 2026-11-30
- **状態**: Implemented（Phase 2〜5 完了。`PROTOCOL_VERSION` は 3）
- **対象パッケージ**: `fxg-protocol`, `fxg-runtime`, `fxg-pty`, `fxg-node`, `fxg-hub`, `fxg-cli`, `ui`（`fxg-api` は `fxg-hub` へ統合・削除）
- **対象スクリプト / 設定**: `mise run types`, `mise run fmt`, `mise run lint:errors`,
  `crates/fxg-node/src/daemon/control.rs`,
  `crates/fxg-cli/src/{client.rs,commands/}`, `docs/01`, `docs/02`, `docs/03`, `docs/04`, `docs/05`, `docs/07`

---

## 1. 背景と目的

「ハブでしか実装したくない機能」が増えてきた。直近の例は
[セッション管理の刷新](./2026-11-28-session-management-overhaul.md) における
整理メタデータ（Archive / Pin）で、これはハブ単一権威で持つべきものだが、
現状のノードにはローカル Web UI とローカル REST/WS があるため、
「ノード直結からの書き込みをどう扱うか」という分岐（`ErrorCode::HubManaged`、
読み取り専用表示、Hub → Node 片方向ミラー）を機能ごとに設計する必要が出ている。

問題の本質はアーキテクチャにある。ノードのローカル API
（`crates/fxg-node/src/daemon/http.rs` / `daemon/api.rs`）は
`ClientApiBackend` の実装としてはほぼ**ハブ実装の部分集合の二重実装**であり、
PTY すらハブがリレー済みである。つまりノードのクライアント面は、
「機能を足すたびに 2 箇所で権威を考える」コストを生み続けている。

本提案の目的は、**クライアント面（Web UI / REST / Client WS / Push）をハブに一本化し、
ノードを「イベントの生産者＋実行ランタイム」に縮退させること**で、
機能追加のたびに権威分岐を設計しなくてよい構造にする。

### 1.1 決定事項（サマリ）

| 項目               | 決定                                                                                                                                 |
| :----------------- | :----------------------------------------------------------------------------------------------------------------------------------- |
| スタンドアロン運用 | **廃止する**。クライアント面はハブのみ。単一マシンでも hub + node の 2 プロセス構成を取る                                            |
| ノードの待受       | 制御 API 5 ルートのみ（loopback 限定）。製品 API・Web UI・Client WS・Push・VAPID は持たない                                          |
| プロセス起動       | `fxg hub start` と `fxg node start` を別プロセスで起動する。統合コマンド（`fxg start`）は作らない                                    |
| クライアントの入口 | ハブの Web UI / PWA のみ。`fxg hub start` がトークン付き URL を表示する                                                              |
| CLI の範囲         | ライフサイクルのみ（`hub` / `node` / `service` / `logs` / `doctor` / `internal`）。`session` / `agents` / `tray` / `node web` は廃止 |
| ノードのデータ権威 | `sessions` / `session_events` / Outbox は従来どおりノードが権威。ここは変更しない                                                    |
| 単一スキーマ原則   | 維持する。DDL とマイグレーションセットは対称のまま、ノードで未使用のテーブルは「未使用」と明記する                                   |
| 既存データの移行   | 初回ペアリング時に `NodeHello` → `ResyncRequest`（未知セッションは `from_node_seq = 1`）で全履歴がハブへ流れる経路をそのまま使う     |

### 1.2 非目標

- `sessions` / `session_events` の権威をハブへ移すこと（イベントログはノードに残す）
- ノード DB のスキーマ分岐（`node.db` 専用 DDL の導入）
- ノード側 `session_events_fts` の書き込み最適化（トリガ停止は第二段階）
- ハブの高可用化・マルチハブ
- Web UI のデザイン変更（本提案は接続面の整理のみ）

---

## 2. 目標アーキテクチャ

```text
[ブラウザ / PWA] ──HTTP / WS──> [fxg hub :8080]  ← 唯一のクライアント面・唯一の Web UI
                                   │
                                   │ Outbound WS（Node ⇔ Hub）
                                   │   ハブ → ノード: コマンド / Node RPC / PTY 入力
                                   │   ノード → ハブ: イベント / LiveStreamDelta / PTY 出力
                                   v
                             [fxg node]  ← 待受は loopback の制御 API 5 ルートのみ
                                   │
                                   v
                            Agent / PTY / git / worktree
```

- ノードは**アウトバウンド接続しかしない**。ファイアウォール・ポート開放・VPN 設定の
  要件がノード側から消える。
- 常駐ノードと一時 VM（`fxg internal stdio --ephemeral`）が**同じ形**になる。
  違いはトランスポート（WS か stdio か）と寿命だけになる。
- 単一マシンの推奨構成は「同一ホストで hub と node を起動し、
  ブラウザは `127.0.0.1:8080` を開く」。`fxg service install hub` /
  `fxg service install node` で常駐させる。

### 2.1 変更しない不変条件

以下は本提案で**変えない**。ここを動かすと別の設計問題になるため、意図的に据え置く。

1. `sessions` / `session_events` の書き込み権威は実行ノード。
   ハブはイベント適用による投影更新のみを行う（`docs/01` §2.4 の不変条件を維持）。
2. Outbox と水位 `sessions.synced_up_to_node_seq` による Store-and-Forward 同期。
3. `NodeHello` → `ResyncRequest` → `EventBatchPush` → `EventBatchAck` の再接続経路。
4. ハブ DB を失ってもノードのイベントログから全履歴を復旧できること。

---

## 3. 責務の再定義（権威マトリクス）

ノードからクライアント面を外すと、テーブルごとの「書き手」が次のように整理される。
実装時はこの表を `docs/02` §0.2 へ昇格させる。

| データ                                         | 書き手                       | ノードでの扱い                                   |
| :--------------------------------------------- | :--------------------------- | :----------------------------------------------- |
| `sessions` / `session_events` / Outbox 水位    | 実行ノード                   | 権威。従来どおり                                 |
| `permission_requests` / `elicitation_requests` | 実行ノード（イベント適用）   | 権威。従来どおり                                 |
| `projects` / `project_node_bindings`           | ハブ（ノード報告の集約）     | 自分のバインディングのみ保持                     |
| `node_settings` / `agent_settings`             | ノード（`node.db`）          | 権威。編集はハブの Node RPC 経由（既存実装）     |
| `agent_aliases` / `custom_agents`              | ノード（`node.db`）          | 権威。編集はハブの Node RPC 経由                 |
| `project_path_links`                           | ノード（`node.db`）          | 権威。編集はハブの Node RPC 経由                 |
| `drafts`                                       | **ハブのみ**                 | テーブルは存在するが未使用                       |
| `session_organization`（新規）                 | **ハブのみ**                 | テーブルは存在するが未使用                       |
| `push_subscriptions` / VAPID                   | **ハブのみ**                 | テーブルは存在するが未使用                       |
| `session_events_fts`                           | 各ストア                     | 今回は維持（第二段階でノードのトリガ停止を検討） |
| `audit_logs`                                   | 各ストアが自分の観測事実のみ | 制御 API の操作のみ記録                          |

ポイントは、**「マシン固有の実行設定」はノード所有のままでよい**こと。
これらは PATH・実行パス・Git 設定など、そのマシンでしか意味を持たない値であり、
ハブへ移すと「ハブ → ノードへ設定をプッシュする」新チャネルが必要になる。
編集経路は既存の `GET/PATCH /api/v1/nodes/{node_id}/settings*`
→ `NodeRpcRequest::GetNodeSettings` / `UpdateNodeSettings` を使うため、
新規実装は不要である。

---

## 4. ノードに残す制御 API

ノードの待受を完全に消すと、CLI のライフサイクル操作が壊れる
（`fxg node pair` / `status` / `stop` は現在 `node.addr` の REST を使う）。
とくに `pair` は「再起動不要で即再接続」をローカル API 経由で実現しており、
`stop` は Windows で graceful shutdown に HTTP を必要とする。

そこで、**製品 API は全削除し、プロセス管理だけを残す**。

| ルート                                   | 用途                                                 |
| :--------------------------------------- | :--------------------------------------------------- |
| `GET /healthz`                           | 起動確認（認証免除）                                 |
| `GET /readyz`                            | 準備完了確認（認証免除）                             |
| `GET /api/v1/control/info`               | バージョン・ペアリング状態・未同期件数・最終同期時刻 |
| `GET/PUT/DELETE /api/v1/control/pairing` | ペアリングの参照・設定・解除（即時反映）             |
| `POST /api/v1/control/shutdown`          | graceful stop（`fxg_runtime::shutdown` を利用）      |

- 待受は loopback のみ。Bearer 認証（`<data>/node/auth_token`）と
  loopback 限定の `Host` 検証のみを強制する。`Origin` 検証と Cookie は不要。
- 実装は `fxg-api`（`ClientApiBackend`）自体を撤去してハブ側 (`fxg-hub/src/api/`)
  へ統合し、ノード側には**制御専用の小さなルータ** (`daemon/control.rs`) を持つ。
  共通の addr / auth / host / counters / logs / shutdown は `fxg-runtime`、
  PTY 中継チャネル型は `fxg-pty::channel` に切り出す。
- `node.addr` と `--listen` / `node.toml` の `listen_addr` はこの制御 API 用として残す。
  ノード側の `allowed_hosts` / `allowed_origins` はともに削除する。

---

## 5. 削除対象マップ

実測値（行数）付き。**削除が中心**であり、新規実装は制御ルータと穴埋めのみ。

| 対象                                                        | 規模     | 備考                                                               |
| :---------------------------------------------------------- | :------- | :----------------------------------------------------------------- |
| `crates/fxg-node/src/daemon/http.rs`                        | 1,513 行 | UI・Client WS・認証・VAPID・テストごと削除。制御ルータを別途追加   |
| `crates/fxg-node/src/daemon/api.rs`                         | 1,361 行 | `impl ClientApiBackend for DaemonState` 全削除                     |
| `crates/fxg-node/src/daemon/ops.rs`                         | 1,036 行 | ローカル API 専用ヘルパ。RPC から使うものだけ残す                  |
| `crates/fxg-cli/src/commands/session.rs` + `session_new.rs` | 1,047 行 | 全削除                                                             |
| `crates/fxg-cli/src/commands/agents.rs`                     | 216 行   | 全削除（エージェント管理は Web UI）                                |
| `crates/fxg-cli/src/tray/`                                  | 909 行   | 全削除（役割が「ローカル Web UI を開く」だけのため）               |
| `crates/fxg-cli/src/client.rs`                              | 752 行   | 制御 API 用の薄いクライアントへ縮小                                |
| `daemon/mod.rs` の `client_events` forwarder と Push 通知   | —        | ローカル Client WS への配信専用。購読・カウンタ・push 依存も消える |

特に最後の行が効く。`daemon/mod.rs` の forwarder は
「イベントバス → ローカル Client WS」と「Web Push 送出」を兼ねており、
ローカル WS と `fxg-api` 自体を整理すると、**ノードは `fxg-hub` / HTTP Client API
に一切依存せず、`fxg-runtime`（addr / shutdown / counters / auth / host / logs）と
`fxg-pty::channel` だけを使う**構成になる。

削除に伴い、以下も不要・撤去となる。

- `ConnectionRole`、`GET /api/v1/meta`、`GET /api/v1/agents`、
  `SystemInfoResponse` のノード専用フィールド、`ServerWsMessage::SystemStatus`
- `ClientApiBackend` トレイトおよび `crates/fxg-api/` クレート（`crates/fxg-hub/src/api/` へ直接統合）
- UI 側の `local_node` 分岐、`ConnectionStore.targets`（接続先切替ダイアログ）、
  「ハブ接続状態 / 未同期バッジ」、スタンドアロン抑止分岐
- ノード側 `VAPID`（`<data>/node/vapid.json`）と `node_settings.vapid_subject`
- `fxg node access-token`（CLI は `<data>/node/auth_token` を直接読めるため、
  トークンローテーションの口が不要になる）

---

## 6. 波及効果：他提案の簡素化

ノードが持たなくなるデータがあるため、進行中の提案から設計要素が消える。

### 6.1 セッション管理の刷新

`2026-11-28-session-management-overhaul.md` は本提案の前提で書き換え済み。
次の設計要素は同提案から削除され、実装対象から外れている。

- `HubToNodeMsg::SyncSessionOrganization`（増分プッシュ＋再接続スナップショット）: **不要**
- `ErrorCode::HubManaged` と、ペアリング済みノードの読み取り専用 UI: **不要**
- 「ペアリング済みノードのローカル API からの整理変更を拒否する」規則: **不要**

単一権威の説明は「ハブのみが書く」の一文で済み、
Phase 1 の実装対象は DB・プロトコル・ハブ API・UI に絞られた。

### 6.2 下書き（`2026-11-27-composer-drafts-and-sync.md`）

「接続先ストア（ハブ接続時は `hub.db`、ノード直結時は `node.db`）が権威」という
前提が消え、**`hub.db` 単一**になる。`docs/02` §1.3 の記述を更新する。

### 6.3 UI

- `connection.role` / `connection_role_local_node` を参照する分岐（17 ファイル / 29 箇所）
- `ConnectionMenu` / `ConnectionScopeBadge` / `NotificationsPanel` の
  ローカルノード分岐
- 「ハブ未接続（スタンドアロン）」状態の表示

接続先は常にハブなので、接続状態の表現は「ハブに繋がっているか」の 1 軸に縮退する。

---

## 7. CLI の最終形

| 残す                                                                 | 理由                                         |
| :------------------------------------------------------------------- | :------------------------------------------- |
| `fxg hub start` / `stop` / `restart` / `status` / `web`              | ハブの起動と UI 導線                         |
| `fxg node start` / `stop` / `restart` / `status` / `pair` / `unpair` | ノードの起動と参加（制御 API 経由）          |
| `fxg service install` / `uninstall`                                  | OS ログイン時の常駐                          |
| `fxg logs` / `fxg doctor`                                            | DB・ファイル直読みの診断。ハブ停止時にも動く |
| `fxg agents login` / `logout`                                        | `terminal` 方式の認証は端末対話が必要        |
| `fxg internal stdio`                                                 | プロビジョナの契約（変更しない）             |

| 落とす                       | 代替                              |
| :--------------------------- | :-------------------------------- |
| `fxg session ...`            | ハブ Web UI                       |
| `fxg agents` の `agent` 方式 | ハブ Web UI の認証ダイアログ      |
| `fxg node web`               | ブラウザでハブの URL を開く       |
| `fxg node access-token`      | 不要（制御 API は loopback 限定） |
| `tray`                       | 不要（常駐は `fxg service`）      |

ターミナルからのセッション起動が無くなるため、`fxg hub start` の URL 表示と
ブラウザのブックマーク / PWA インストールを導線として `docs/05` に明記する。

---

## 8. 実装フェーズ

### Phase 0: ADR と前提確認

1. 本 Proposal を `docs/proposals/` に置き、権威マトリクス（§3）と制御 API（§4）を確定する
2. 既存 DB 移行の確認: `compute_resync`（`crates/fxg-hub/src/hub.rs`）は
   ハブが未知のセッションを `from_node_seq = 1` で要求するため、
   **初回ペアリングでも全履歴が流れる**。実データで 1 度検証する
3. `session_events_fts` は今回維持する（トリガ分岐は第二段階）

### Phase 1: セッション管理提案を新前提で書き換え（パイロット）

`2026-11-28-session-management-overhaul.md` からミラー・`HubManaged`・
読み取り専用 UI を削除する。

ドキュメントの書き換えは完了（2026-11-30）。実装は Phase 2 の後に着手する。
ノードの製品 API が残っている間に整理メタデータの実装を進めると、
「ノードからも書けるのでは」という経路が再び生まれるため。

### Phase 2: ノードの製品 API 削除とハブ一本化整理

1. 制御 API ルータを実装（§4 の 5 ルート: `/healthz`, `/readyz`, `/api/v1/control/{info,pairing,shutdown}`）
2. `daemon/http.rs` / `daemon/api.rs` / `daemon/ops.rs` の製品面を削除
3. `client_events` forwarder とノード側 Web Push 送出を削除
4. `crates/fxg-api/` を `fxg-hub` へ統合し、`ClientApiBackend`・`ConnectionRole`・`GET /api/v1/meta`・`GET /api/v1/agents`・`ServerWsMessage::SystemStatus` を削除。共通ランタイム基盤を `fxg-runtime`、PTY 中継型を `fxg-pty::channel` へ分離
5. `node.toml` の `allowed_hosts` / `allowed_origins` と `node_settings.vapid_subject` を削除

### Phase 3: 穴埋め（Phase 2 と同一リリース）

1. ~~エージェントログイン（device code / URL）の表示をハブのイベント中継に載せる~~（別対応へ切り出し・本ブランチ対象外。`terminal` 方式は `fxg agents login` を維持、`agent` 方式は既存 RPC 応答を利用）
2. `fxg node status` の情報源を制御 API の `control/info` に切り替える
3. `fxg hub start` がトークン付き URL を表示する（既存の `local_web_url` を流用）
4. `fxg node pair` / `unpair` / `stop` を制御 API へ接続し直す

### Phase 4: CLI 縮小

`session` / `agents` / `tray` / `node web` / `node access-token` を削除し、
`fxg --help` / `__usage_spec__` を更新する。

### Phase 5: docs 昇格（反映済み）

`docs/01` §1〜§3・§7、`docs/02` §0.2 / §1.3、`docs/03` §3 / §4、
`docs/04` §5、`docs/05` §1 / §2、`docs/07` を更新し、changelog を 1 件作成する。

---

## 9. 移行

- **既存スタンドアロン利用者**: アップグレード後はノードの Web UI が無くなるため、
  同一マシンにハブを起動してペアリングするまで UI が見えない。
  手順（`fxg hub start` → `fxg hub pairing-token issue` → `fxg node pair --hub ... --token ...`）
  を `docs/05` に記載する。
- **データ**: ペアリング前のデータは `node.db` に完全に残る。
  ペアリング後に `NodeHello` → `ResyncRequest` で全履歴がハブへ流れる。
  ハブ DB を失ってもノードに再同期できるため、移行は非破壊である。
- **プロトコル版**: `PROTOCOL_VERSION` を上げ、旧ノードは明示エラーにする
  （`docs/03` §2.1 の既存の版チェックに従う）。
- **Web Push**: ノード直結 PWA の購読は失効する。ハブへ再購読する必要がある旨を
  リリースノートに記載する。

---

## 10. リスクと受容

| リスク                                                       | 受容 / 対策                                                                                    |
| :----------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| ハブ停止中は操作・承認ができない（制御の SPOF）              | 受容する。実行中のターンは止まらず、権限要求でブロックするだけ。復旧はハブ再起動＋自動再接続   |
| ハブの LAN 内単一障害点化                                    | 受容する。`docs/01` の「ローカルファースト」は「イベントログはノードに残る」の意味に再定義する |
| Windows で graceful stop できない                            | 制御 API を残すことで回避済み                                                                  |
| ターミナルからの起動導線が消える                             | `fxg hub start` の URL 表示＋PWA で代替。docs に明記                                           |
| Phase 2 のテスト書き換えが重い（約 1,400 行 + `cli_e2e.rs`） | Phase 0 で影響範囲を確定してから着手する                                                       |
| 進行中の drafts / terminal / refactoring-program との衝突    | 順序を固定する: ADR → セッション管理の書き換え → ノード面削除 → CLI                            |

---

## 11. テスト計画

- **`fxg-node`**:
  - 制御 API 5 ルートのみが公開され、`/api/v1/sessions` 等が 404 になること
  - 制御 API の Bearer 認証・`Host` 検証、`allowed_origins` 削除後も
    CLI からの呼び出しが通ること
  - `client_events` forwarder 削除後もイベントが Outbox / Hub WS へ流れること
    （`tests/sync_e2e.rs` を維持）
- **`fxg-hub`**:
  - 初回ペアリング（`synced_up_to_node_seq = 0` の既存 DB）で
    全履歴が `ResyncRequest` → `EventBatchPush` で取り込まれること
  - ノード側 `session_events` からの再同期でハブを復旧できること
- **`fxg-cli`**:
  - `node pair` / `unpair` / `status` / `stop` が制御 API 経由で成功すること
  - `session` / `agents` / `node web` がヘルプから消えていること
- **`ui`**:
  - `ConnectionRole` 分岐削除後、ハブ接続のみで全画面が動作すること
  - PWA の Web Push 購読がハブ経由で成立すること

---

## 12. ドキュメント更新

- `docs/01` §1〜§3: トポロジーを 2 パターン（Hub + Node / 一時 VM）に整理。
  「ローカルファースト」の定義を「イベントログはノードに残る／制御はハブ」へ再定義
- `docs/01` §7: セキュリティ境界をハブ中心に整理（ノードは loopback 制御 API のみ）
- `docs/02` §0.2 / §1.1 / §1.3: 権威マトリクス、未使用テーブルの明記、下書きのハブ単一化
- `docs/03` §3 / §4: Client API はハブ専用、CLI ⇔ Node は制御 API 5 ルート
- `docs/04` §5: tray とローカル UI の記述を削除
- `docs/05` §1 / §2: CLI コマンド群の縮小、`allowed_origins` / VAPID の削除、移行手順
- `docs/07`: サイドバー・接続メニューからローカルノード分岐を削除
- `AGENTS.md`: アーキテクチャ要点の「クライアント面」記述を更新
- `docs/changelog/`: 複数クレートに跨る構造変更のため 1 件作成
