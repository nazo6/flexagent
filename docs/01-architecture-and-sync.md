# 01. 全体アーキテクチャ・同期モデル・プロジェクト解決

本ドキュメントでは、FlexAgent (`fxg`)
の通信トポロジー、ハブ停止時にも機能するローカルファースト同期（Store-and-Forward）、および異なるPC・OS間で同じプロジェクトとして認識する仕組みを定義します。

---

## 1. システムトポロジーとコンポーネントの責務

```mermaid
flowchart TB
    subgraph Clients["クライアント群"]
        AndroidPWA["Android PWA<br/>(Web Push + WS)"]
        Browser["PC Browser / PWA"]
        CLI["fxg CLI<br/>(hub / node のライフサイクルのみ)"]
    end

    subgraph HubGroup["ハブ (`fxg hub`) - LAN / VPN限定"]
        HubAPI["Axum HTTP / WS Server (:8080)<br/>(Auth Token / Origin検証)"]
        Push["Web Push (VAPID) Sender"]
        HubDB[("hub.db (SQLite)<br/>node.db と同一スキーマ")]
        HubAPI --> HubDB
        HubAPI --> Push
    end

    subgraph Node["常駐ノード (`fxg node start` on Win / Mac / Linux / WSL)"]
        ControlAPI["Control API (:7860, loopback)<br/>healthz / info / pairing / shutdown"]
        SyncWorker["Outbox Sync Worker<br/>(Outbound WS Client)"]
        SessionMgr["Session & Agent Manager"]
        NodeDB[("node.db (SQLite)<br/>hub.db と同一スキーマ")]

        ControlAPI --> SessionMgr
        SessionMgr --> NodeDB
        NodeDB --> SyncWorker
    end

    CLI <-->|"1. Control API (loopback のみ)"| ControlAPI
    Browser <-->|"2. LAN / VPN (Tailscale 等) 経由 WS / Push"| HubAPI
    AndroidPWA <-->|"2. LAN / VPN (Tailscale 等) 経由 WS / Push"| HubAPI
    SyncWorker ===>|"3. 常時接続 Outbound WS"| HubAPI
```

> **クライアント面はハブのみ**。ノードは Web UI / REST / Client WS / Web Push を
> 提供せず、待受は loopback の制御 API（`healthz` / `info` / `pairing` /
> `shutdown`）だけである。
>
> 制御 API の待受は既定で `127.0.0.1:7860`。7860 が使用中で
> `--listen` / `node.toml` の `listen_addr` が明示されていない場合のみ、`127.0.0.1:0`
> （ephemeral port）へフォールバックし、実際のアドレスを
> `<state>/node/node.addr` に書き出す。`fxg node status` / `pair` / `unpair` /
> `stop` はこのファイルを優先する。

### 各モードの起動方法（単一バイナリ `fxg`）

- **ハブ**: 自宅LAN内の常時稼働マシンやミニPC等で
  `fxg hub start --port 8080`
  を起動（LANまたはプライベートVPN内のみ公開し、パブリック露出は行わない）。
- **常駐ノード**: 各開発マシン（Windows, Mac, Linux, WSL）で
  `fxg node start` を常駐（デフォルトで `127.0.0.1:7860` の制御 API のみバインド。
  ハブへはアウトバウンド WS で接続する）。
- **CLI**: 開発者がターミナルで `fxg node start` / `fxg hub start` / `fxg node pair`
  などのライフサイクル操作を実行する。セッション作成・整理・承認はハブ Web UI
  から行う。

### 運用トポロジー

クライアント面はハブのみなので、ノード単体運用（スタンドアロン）は存在しない。
単一マシンでも hub と node の 2 プロセスを起動する。

| パターン            | 構成                              | 主な用途・特徴                                                                             |
| :------------------ | :-------------------------------- | :----------------------------------------------------------------------------------------- |
| **Hub + 複数 Node** | `fxg hub` + 1 台以上の `fxg node` | 標準構成。全ノード横断検索、中央 Web Push。単一マシンでも hub + node の 2 プロセスで動かす |

---

## 2. ローカルファースト & Store-and-Forward 同期プロトコル

ハブが単一障害点（SPOF）になることを防ぐため、**すべてのセッション状態とイベントの一次ソース（Primary
Source of Truth）は実行中のノード (`node.db`)** に置きます。ハブ
(`hub.db`) は全ノードの複製兼ルーティングハブとして機能します。

この構造は「**スキーマ1本・ログ1本・権威1つ**」の3原則で運用します
（スキーマ詳細は [`docs/02-database-schema.md`](./02-database-schema.md)）：

1. **スキーマは1本**: `node.db` と `hub.db` は同一DDL・同一テーブル名・単一の
   マイグレーションセットを共有し、違いは「行のスコープ」と「実行ロール」のみ。
   スキーマ対称性は規約ではなく単一定義で保証する。
2. **同期はイベントログ1本**:
   セッションのメタデータ（作成・タイトル・ステータス・モード）も
   `session_events` 上のイベントとして記録し、ハブの `sessions` /
   `permission_requests` はイベントから適用される**投影（projection）** とする。
   `SessionUpsert` のような別系統のメタデータ同期は行わない。
3. **書き込み権威は1つ**: セッション状態を書き換えられるのは**実行ノードのみ**。
   ハブはコマンド転送とイベント追記・投影適用のみを行い、セッション状態を
   クライアント要求に応じて直接書き換えない。

### 2.1 イベントID・順序・カーソルの設計

各セッション内で発生するイベント（メッセージ、思考チャンク、ツール呼び出し、権限要求など）は以下の識別子を持ちます：

- `event_id`: **UUID
  v7**（タイムスタンプ順序付きUUID。重複排除・冪等性保証に使用）
- `session_id`: **UUID v7**（セッション識別子）
- `node_seq`: **セッション単位の単調増加整数
  (`1, 2, 3...`)**。**実行ノードのみが採番**し、欠番は生じない。セッション内の論理順序は常にこの値を正とする。
- `cursor`: `session_events.cursor` (AUTOINCREMENT)
  が持つ**そのDBへの取り込み順の連番**。 クライアント（CLI / Web
  UI）の差分再開カーソルとして使用する。`node.db` を購読していれば `node.db` の
  cursor、`hub.db` を購読していれば `hub.db` の cursor が基準となる
  （**接続先ストア以外の cursor は意味を持たない**）。
- `created_at`: ノード側のローカル時計（Unix epoch
  ms）で記録。複数ノード横断の並び（承認Inbox等）は NTP
  同期された時計を前提とする。

「送信済み」の管理は行単位フラグではなく、**セッション単位の水位
`sessions.synced_up_to_node_seq`**（ハブが ACK した最大
`node_seq`）で表現します。 `node_seq`
は実行ノードだけが採番する欠番のない連番のため水位による表現が成立し、 Outbox
の抽出は `node_seq > synced_up_to_node_seq` の単純な述語、ACK 時の更新も O(1)
になります。

### 2.2 書き込みと同期のフロー (Outbox パターン)

```mermaid
sequenceDiagram
    participant Agent as ACP Agent
    participant Node as fxg node
    participant NodeDB as node.db (SQLite)
    participant Hub as fxg hub
    participant RemotePWA as Android / Web PWA

    Agent->>Node: SessionUpdate (ストリーミング出力)
    Node->>NodeDB: INSERT session_events (node_seq=N) + sessions 更新

    alt ハブ接続中 (Online)
        Node->>Hub: WS: LiveStreamDelta (遅延ゼロのメモリ配信) / EventBatchPush (node_seq > synced_up_to_node_seq)
        Hub->>Hub: INSERT OR IGNORE into hub.db (cursor採番)<br/>+ sessions / permission_requests 投影を同一Txで更新
        Hub->>RemotePWA: WS Broadcast (または Web Push通知)
        Hub-->>Node: WS: EventBatchAck (session_id, acked_up_to_node_seq=N)
        Node->>NodeDB: UPDATE sessions SET synced_up_to_node_seq = N
    else ハブ停止・オフライン (Offline)
        Note over Node,NodeDB: 未ACK分は node.db に蓄積<br/>制御API (localhost:7860) は通常通り稼働
    end

    Note over Node,Hub: --- ハブ復旧・WebSocket再接続 ---
    Node->>Hub: WS: NodeHello (ノード情報とプロジェクト binding を報告)
    Hub-->>Node: WS: ListSessionSyncStates (セッション同期状態をページ単位で要求)
    Node-->>Hub: WS: SessionSyncStates (ページごとの SessionSyncState)
    Hub-->>Node: WS: ResyncRequest (ハブ側で欠落・遅延のあるセッションのみ)
    Node->>Hub: WS: EventBatchPush (synced_up_to_node_seq より後のイベントをページ単位で送信)
    Hub-->>Node: WS: EventBatchAck
    Node->>NodeDB: UPDATE sessions SET synced_up_to_node_seq = N
```

未送信イベントは `(session_id, node_seq)` のキーセットカーソルでページ単位
（既定 1000 件）に抽出し、1 ページずつ送信します。長期間オフラインだった
ノードが再接続したときに Outbox 全体をメモリへ載せないための境界で、
`ResyncRequest` による再送も同じカーソルでページングします。送信途中で
切断しても水位は ACK でのみ進むため、再送は重複を含み得ますが
`INSERT OR IGNORE` と水位の `MAX` 更新で吸収されます。

### 2.3 ストリーミングチャンクの配信と永続化方針

思考過程やメッセージ生成のトークン単位チャンク（`AgentMessage`,
`AgentThought`）を1トークンずつSQLiteへ `INSERT`
するとディスクI/OとDBサイズが増大するため、`fxg node`
は「配信」と「永続化」を分離して処理します：

1. **メモリ上のリアルタイム配信（全チャンク）**:
   チャンクが到着した瞬間、ノードからハブ WebSocket（`LiveStreamDelta`）および接続中クライアントのブロードキャストチャネルへ**リアルタイム（遅延なし）**でそのまま流します。この経路はDBを経由しません。
2. **SQLiteへの永続化（ストリーム境界またはターン完了時）**:
   ストリーミング途中（`is_complete = false`）の中間状態は永続化しません。
   思考からメッセージへの切り替えや `message_id` / `thought_id` の変更など、
   **ストリームの境界**、またはターン完了時に、完成したイベント
   （`is_complete = true`）を `node_seq`
   を1つ消費した単一イベントとしてSQLite (`node.db` / `hub.db`)
   へ書き込みます。
   - ユーザーメッセージ (`UserMessage`)、ツール呼び出し
     (`ToolCall`)、権限要求/解決 (`PermissionRequest` /
     `PermissionResolved`)、状態変化 (`StatusChanged`)
     などの離散イベントは発生時に即時永続化します。
   - **トレードオフ**:
     クライアントがターン途中で切断した場合、未完了のメッセージ・思考は履歴に残りません（再接続後の履歴には完成済みイベントのみが表示されます）。`LiveStreamDelta`
     は再接続時にリプレイされません。

### 2.4 メタデータのイベントソーシングと投影（権威の一元化）

セッションのメタデータ（作成情報・タイトル・ステータス・モード/コマンド/設定）は専用の同期チャネルを持たず、
`session_events` 上のイベントとして記録します：

- `SessionCreated`（生成直後、`node_seq = 1`。プロジェクト・パス・エージェント・Fork元などを含む）
- `SessionTitleChanged`（UI/CLI
  からのリネーム、および最初のプロンプトからの自動タイトル生成。コマンドとして実行ノードに到達してから発行）
- `SessionAgentBound`（ACP セッション確立後の `agent_session_id` 確定）
- `StatusChanged` / `CapabilitiesUpdated`（既存。ハブ側 `sessions.status` /
  モード・コマンド・設定投影の更新源）

ハブは受信イベントを `INSERT OR IGNORE`
で追記すると**同一トランザクション**で `sessions` / `permission_requests`
の投影を更新します（イベント→カラムの対応表は
[`docs/02-database-schema.md` §0.3](./02-database-schema.md)）。投影はイベントログから完全に再構築可能であり、
差分同期の ACK（水位 `synced_up_to_node_seq`）はイベントの ACK
だけで完結します。

**不変条件**: ハブはクライアント要求に応じてセッション状態（`sessions` /
`permission_requests`）を直接書き換えない。書き込みは常に「実行ノードへのコマンド転送
→ ノードが状態更新とイベント発行」を経由します（例外はイベント適用の結果としての
投影更新と、実行ノードの `NodeHello` が報告する `project_node_bindings` /
`SessionSyncState.project_id` に基づく `sessions.project_id` の再割当のみ）。
これにより「どちらの値が正か」という判定規則が1つになります。

またハブ起動時は、永続化された `nodes.is_online` をオフラインへ戻します
（ノードから再接続する常駐ノードは `NodeHello` で再登録されます）。

なお、ハブの投影が何らかの理由で失われた場合（DB再構築等）に備え、再接続時の
`NodeHello` 後にハブは
セッションごとの同期状態（`SessionSyncState { session_id, project_id, last_node_seq }`）を
`ListSessionSyncStates` / `SessionSyncStates` でページ単位に取得し、
ハブは欠落・遅延を検出したセッションに対して `ResyncRequest` で `from_node_seq`
以降のイベント再送を要求します。

---

## 3. リモート操作コマンドのルーティング（双方向制御）

Android PWAやWeb UIから「プロンプト送信 (`prompt`)」「権限承認
(`respond_permission`)」「中断 (`cancel`)」を行った場合の経路です：

1. **経路はハブのみ**: `Android PWA` / `Web UI` ➔ `fxg hub` ➔ (Outbound
   WSの逆方向RPC) ➔ `fxg node` ➔ `Agent`。ノード直結の経路は持たない。
2. **承認リクエスト (`PermissionRequest`) の競合防止**:
   - エージェントが `session/request_permission` を発行すると、`request_id`
     が生成され `status = 'pending'` となります。
   - スマホ（Android PWA）とPCブラウザ（Web UI）の両方に承認プロンプトが表示されます。
   - **どちらか一方でユーザーが「Approve / Reject」を押した瞬間**、`fxg node`
     がエージェントへ応答を返すと同時に `PermissionResolved`
     イベントを発行し、もう一方の画面の承認ダイアログを自動的に閉じます。
   - 2番目以降の応答は `request_id` 単位で破棄され、API は
     `already_resolved = true` として扱います（エージェントへの応答は常に1回のみ）。

### 3.1 同期の鮮度と競合解決（マルチクライアント整合性）

複数のブラウザ / PWA がハブ経由 (`:8080`) で同一セッションを閲覧・操作しても、
**セッション状態の論理的な正解は常にノード (`node.db`) が一元管理**するため、
データの不整合は発生しません。表示タイムラグと操作競合は以下の原則で扱います：

1. **表示鮮度の原則**:
   - ハブ経由: ノード→ハブの同期 + 配信の分だけ遅延する（目安: LAN
     で十数ms、VPN 越しで数十〜数百ms）。この差は許容仕様とし、UI
     は未同期イベント件数（Outbox 残数）と最終同期時刻を表示して状態を可視化する。
     未ペアリングのノードは Outbox を保持したまま、`fxg node status` で
     未同期件数を確認できる（ハブが無いため UI は無い）。
2. **重複排除と順序付け**:
   - クライアントは受信イベントを `event_id` / `(session_id, node_seq)` をキーに
     upsert し、重複配信（`LiveStreamDelta`
     と永続イベント、再接続時のリプレイ）を無害化する。
   - ターン途中の `LiveStreamDelta` は `message_id` / `thought_id`
     でマージ表示し、永続イベント到着時に確定表示へ置き換える。
   - セッション内の表示順は `node_seq`
     を正とし、`cursor`（接続先ストアが採番する取り込み順）は
     最後に受信したバッチ位置の記録（`Subscribe { since_cursor }`
     による差分再開）にのみ使用する。
3. **コマンドの冪等性と競合解決**:
   - 全コマンドは `command_id` を持ち、ノードは直近の `command_id`
     を一定時間保持して重複送信（ダブルタップ・WS再送）を `COMMAND_DUPLICATE`
     として破棄する。
   - エージェント実行中（`running`）の `SendPrompt` は、ノード側で Pending Queue
     に蓄積しターン完了後に順次処理する（UI 上も Pending Queue として表示）。
   - ノードがハブから切断中のリモートコマンドは到達不能のため、ハブは即座に
     `NODE_OFFLINE` エラーを返却する（キューイングしない）。
4. **コマンド結果の相関**:
   - `HubToNodeMsg` の各コマンドに対する `CommandResult` (`command_id` 付き)
     は、要求元クライアントへそのまま返却する（成功/失敗・エラーコード）。

---

## 4. 論理プロジェクト (`Logical Project`) の同一性解決アルゴリズム

Windows (`D:\ghq\github.com\nazo6\flexagent`)、Linux VPS
(`/home/nazo/repos/flexagent`)、WSL (`/home/nazo/src/flexagent`)
など、異なるノード上の異なるパスを同一プロジェクトとして束ねるアルゴリズムです。

### 4.1 プロジェクトキー (`project_key`) 算出手順

ノード上でセッションを起動（またはプロジェクトスキャン）する際、`fxg node`
は対象ディレクトリ `cwd` に対して以下の優先順位で `project_key` を決定します：

1. **明示リンク (`project_path_links`, 最優先)**: `node.db` の
   `project_path_links` に `local_path = project_key` が登録されていれば、
   そのキーをプロジェクトIDとして解決します。`github.com/owner/repo`
   （モノレポは `github.com/owner/repo#packages/sub`）のように `/` を含む
   正規IDはそのままプロジェクトIDになります。`flexagent-local` のような
   単純キーは `user:<project_key>` 名前空間に保存します。完全一致がない場合は
   Git ルートまで親ディレクトリを遡り、Git Worktree の場合は
   `git worktree list --porcelain` のメイン Worktree からリンクも探します。
2. **Git Remote URL の正規化（デフォルト自動解決）**:
   `git rev-parse --show-toplevel`
   でGitルートを特定し、`git config --get remote.origin.url`
   を取得して以下の正規化関数を通します：
   ```rust
   /// 例:
   /// "git@github.com:nazo6/flexagent.git" -> "github.com/nazo6/flexagent"
   /// "https://github.com/nazo6/flexagent.git" -> "github.com/nazo6/flexagent"
   /// "ssh://git@gitlab.example.com:2222/team/app.git" -> "gitlab.example.com/team/app"
   pub fn normalize_git_url(raw_url: &str, subpath_from_root: &str) -> String
   ```
   モノレポ等でGitルートのサブディレクトリで起動された場合は、`github.com/nazo6/flexagent#packages/sub`
   のように相対パス（POSIXスラッシュ正規化）を付与します。
3. **フォールバック（明示リンクも Git Remote もない）**:
   `local:<node_id>:<hash>`
   としてノード固有プロジェクトを作成します。`hash` は正規化した絶対パスの
   FNV-1a です（後から Web UI で Git 由来と同じ正規IDを設定すれば、リモートを持つ他ノードの
   フォルダとマージ可能）。
4. **表示名の自動導出**: `GitRemote` はリポジトリ名、`UserKey` はキーそのもの、
   `Local` はディレクトリ名。表示名は設定項目として保存しません。

### 4.2 スマートフォンからの「パス入力不要」なセッション起動

ハブの `project_node_bindings` テーブルには、各ノードが報告した
`(project_id, node_id, local_path)` の組が記録されています。 これにより、Android
PWAから新規セッションを開始する際は：

1. プロジェクト一覧から **`nazo6/flexagent`** をタップ
2. 実行ノード（例: `Home-Windows` または `Home-WSL` または `Sakura-VPS`）および
   Worktree を選択
3. エージェント（`claude-code`, `antigravity-acp` 等）を選択して開始
   という3ステップだけで、対象ノード上の正しいローカルパス（`D:\ghq\...` や
   `/home/...`）でエージェントが起動します。

---

## 5. Git Worktree の解決とマルチセッション並行作業

近年のAIコーディングエージェントでは、「手元の作業ツリーを汚さずに別タスクを並行実行させる」ために
**Git Worktree**
を活用するパターンが急速に定着しています。FlexAgentはWorktreeを第一級オブジェクト（First-class）としてサポートします。

### 5.1 リポジトリ・Worktree・セッションの階層構造

```text
Logical Project (例: github.com/nazo6/flexagent)
 └── Node (例: Home-Win)
      ├── Main Worktree (D:\ghq\...\flexagent)                                    [branch: main]
      ├── Worktree A    (<data>/node/worktrees/github.com-nazo6-flexagent/feat-auth) [branch: feat/auth]  <-- Session #1
      └── Worktree B    (<data>/node/worktrees/github.com-nazo6-flexagent/fix-bug)   [branch: fix/bug]    <-- Session #2
```

- 各ノードの `fxg node` は、Worktree API の一覧・作成・削除・prune の
  タイミングで `git worktree list --porcelain` を実行し、対象リポジトリの
  Worktree（パス、ブランチ、HEAD）を返します。セッション起動・プロジェクト追加
  では、解決した `(node_id, local_path)` を binding として登録します。ハブの
  Worktree 一覧は `NodeHello` で報告された binding から構築されるため、fxg が
  まだ登録していない Worktree や HEAD は含みません（HEAD はノードの Worktree API で取得します）。
- binding に変化（Worktree の追加・削除・ブランチ切替）があった場合、ノードは
  `NodeProjectReport` を含む `NodeHello` を再送し、`hub.db` の
  `project_node_bindings` を更新します。
- `fxg` が新規作成する Worktree は、親フォルダを散らかさないよう
  `<data>/node/worktrees/<project>/<branch>` に固定されます。
- 各セッションは特定の `(node_id, local_path)`（特定の
  Worktree）にバインドされます。これにより、同一マシン上で複数エージェントを走らせても作業ツリーやブランチの競合が発生しません。

### 5.2 Worktree のライフサイクル操作

GUI（Web UI / PWA）から以下のWorktree操作をシームレスに実行できます：

1. **新規Worktree作成とセッション同時起動**:
   - UI の「＋新規Worktreeで開始」から、`git worktree add -b feat/new-api <path> <base_branch>`
     を自動実行してそのパスでエージェントを立ち上げます。
2. **作業完了後の後片付け**:
   - マージ後またはセッション完了時に、GUIからワンクリックで
     Worktree
     ディレクトリを安全にクリーンアップ（`git worktree remove`）できます。

---

## 6. セキュリティアーキテクチャ（LAN限定運用とブラウザ攻撃対策）

FlexAgentのWeb UIは、エージェントを通じたファイル変更・コマンド実行やWeb
PTY（対話シェル）の操作を可能にするため、実質的に**リモートコード実行（RCE）権限**を持ちます。LAN内での運用であっても、ブラウザを経由したローカル攻撃（CSRF
/ DNS Rebinding / Cross-Site WebSocket
Hijacking）や不正アクセスを防ぐため、以下の多層防御モデルを標準仕様として組み込みます。

### 6.1 ネットワーク境界の原則（最小露出）

- **ハブ (`fxg hub`)**:
  - 家庭内LAN、社内プライベートLAN、または **Tailscale / WireGuard**
    などのプライベートVPNメッシュ内のみでの接続を前提とします。パブリックインターネットへの直接露出（ルータのポート開放・クラウドのセキュリティグループ全開放等）は行いません。`0.0.0.0`
    バインドはファイアウォール / VPN で隔離されたLAN内に限定して使用します。
- **ノード (`fxg node`)**:
  - 待受は **ループバックの制御 API だけ**です（既定 `127.0.0.1:7860`。
    7860 が使用中の場合はループバックの ephemeral port にフォールバックし、
    実際のアドレスは `<state>/node/node.addr` に記録します）。公開するのは
    `healthz` / `readyz` / `control/info` / `control/pairing` /
    `control/shutdown` の 5 ルートのみで、製品 API・Web UI・PTY WS は持ちません。
  - 製品面のリクエストはすべてハブが中継します。ノードへ直接ブラウザを
    接続する経路はないため、`node.toml` に `allowed_hosts` / `allowed_origins`
    はありません。

### 6.2 ブラウザ固有の攻撃防止（Localhost保護）

開発者が日常的にPCでWebサイトを閲覧する際、悪意あるWebサイト内のJavaScriptが
`http://localhost:7860` や `ws://localhost:7860`
を叩いてPCを侵害することを完全に防ぎます。

1. **Host ヘッダ検証 (DNS Rebinding 対策)**:
   - リクエストの `Host` ヘッダを検査し、実際に bind したループバック
     アドレス（既定は `localhost:7860` / `127.0.0.1:7860`、フォールバック時は
     動的ポート）、またはハブに明示設定された `allowed_hosts`（`hub.toml`）
     以外は `403 Forbidden` で即座に拒否します。ノードの制御 API は
     loopback のみを許可します。
2. **Origin ヘッダ検証 (Cross-Site WebSocket Hijacking 対策)**:
   - ハブの WebSocket ハンドシェイク（`/api/v1/client/ws`, `/api/v1/pty/ws`）時に
     `Origin` ヘッダを検証し、許可されていない外部ドメイン（例:
     `http://evil.com`）からの接続を拒否します。許可するのは同一オリジンと
     `allowed_origins`（`hub.toml`）だけです。
     `Origin` を持たない非ブラウザクライアントは許可します。

### 6.3 認証トークンモデルとCookie注入

1. **暗号論的トークンの自動生成**:
   - 初回起動時（または `fxg hub access-token rotate`）、安全な64文字のランダム文字列（`auth_token`）を生成し、ハブは `<data>/hub/auth_token`
     にパーミッション `0600` で保存します。ノードも制御 API 用に `<data>/node/auth_token`
     を持つが、ブラウザ向けの Cookie は発行しません。
2. **Web UI 初回アクセスとCookieの安全な設定**:
   - `fxg hub web`（または `fxg hub start` のバナー）が提示するトークン付き URL
     `http://<hub のアドレス>/?token=<AUTH_TOKEN>` をブラウザで開きます。
     ノードの Web UI は存在しません。
   - Web UI は URL のトークンで `POST /api/v1/auth/login` を呼び、サーバーは
     トークンを検証後、`Set-Cookie: fxg_session_hub=<TOKEN>; HttpOnly; SameSite=Strict; Path=/; Max-Age=<30日>`
     を発行します。Cookie 名は `fxg_session_hub`（以前のロール別運用との後方互換のため名前を維持）。
     以降のリクエストはCookieまたは
     `Authorization: Bearer <AUTH_TOKEN>`
     ヘッダでのみ受け付け、未認証アクセスはローカルであっても `401 Unauthorized`
     で遮断します。
   - 認証不要のエンドポイントはハブ・ノード共通で
     `GET /healthz` / `GET /readyz` のみです (Host / Origin 検証は適用)。
     ノードの制御 API は `GET /healthz` / `GET /readyz` 以外は
     loopback + Bearer トークンを要求します。
3. **Node ⇔ Hub 間のペアリング認証（ノード個別トークン）**:
   - 常駐ノードがハブのWebSocketへ接続する際、`Authorization: Bearer <NODE_TOKEN>`
     で認証します。
   - トークンは**ノードごとに個別発行**します。ハブ上で
     `fxg hub pairing-token issue <node-id>`
     を実行するとトークンが生成・表示され、`hub.db` の `nodes` テーブルには
     ハッシュ (`token_hash`) のみを保存します。
   - ノード側では、表示されたトークンを使って次の 1 コマンドを実行します。

     ```sh
     fxg node pair --hub http://<hub>:8080 --token <NODE_TOKEN>
     # 既に起動中でも即時反映される (再起動は不要)
     ```

     `fxg node pair` は `<data>/node/node_token` (`0600`) と `node.db`
     (`node_pairing.hub_url`) をまとめて設定します。`hub_url` には
     HTTP(S) のアドレスを指定でき、Node Hub の WebSocket エンドポイント
     (`/api/v1/node/ws`) は自動で導出されます。同じ操作はノードの
     Web UI の **設定 > ハブ接続** からも行えます。

   - ハブは `NodeHello` の `node_id`
     がトークン発行対象ノードと一致することを検証し、なりすましを拒否します。
     漏洩時は `fxg hub pairing-token revoke <node-id>`
     で個別に失効・再発行できます。失効・再発行はそのノードの接続中 WebSocket を
     即時切断するため、旧トークンで認証済みの接続も継続利用できません。

### 6.4 Web PTY の制限

Web PTY（対話シェル起動）は権限が強い操作ですが、ハブ / ノードのトークンを持つ
クライアントはエージェント経由でも任意のコマンドを実行できるため、PTY の可否を
別のスイッチでは制限しません。以前の `allow_remote_pty` は、ハブ経由のクライアントが
設定自体を有効化でき、実効的な制限にならないため、セキュリティ境界として
機能していませんでした。アクセス制御はトークン認証とネットワーク境界 (§6.1) に
一本化します。

- **経路によらず、PTY の cwd はそのノードに登録済みのプロジェクトパス
  (`project_node_bindings` / `project_path_links`) または既存セッションの
  `local_path` に完全一致するものだけを許可します**（任意ディレクトリでのシェル起動を防ぐ）。
- ターミナルは `(node_id, local_path, terminal_id)` 単位で管理され、
  `terminal_id` ごとに独立したシェルを持ちます。socket 切断では停止しません。
  無操作 TTL の経過・明示 kill・プロセス終了・キルスイッチで終了します。

### 6.5 緊急キルスイッチ（Panic Button）と監査ログ

- **キルスイッチ (Panic Button)**:
  - ハブの Web UI ヘッダーからワンタップで、現在稼働中の全ノード・全セッションを停止し、
    PTY のプロセスツリー（Windows Job Object / POSIX Process Group）を即時停止します。API は
    `POST /api/v1/system/kill-switch` で、接続中の全ノードへ `HubToNodeMsg::KillAllSessions`
    を配信します。
  - ローカルのノードだけを止めたい場合は `fxg node stop`（ノード本体も停止）を使います。CLI に
    `kill-all` は置きません（全ノード一斉の緊急停止はハブの kill switch に一本化）。
- **監査ログ (Audit Log)**:
  - ツール承認（`PermissionResolved`）、Worktree操作、セッション起動の送信元（IP、クライアント種別、認証主体）を `audit_logs` に永続記録します。プロンプト送信は会話履歴の `UserMessage` イベント（`client_source` 付き）として `session_events` に記録します。
  - ハブ経由の操作は `hub.db`、ノードが受けた操作（ハブからリレーされた
    RPC・コマンド）は実行ノードの `node.db` にも記録します。参照はハブの
    `/api/v1/audit/logs` と `/api/v1/nodes/{node_id}/audit/logs` から行います。

### 6.6 プラグインの権限境界（ハブ専用）

- プラグインはハブだけにインストールし、ノードには配布・同期しない。台帳と
  付与権限は `hub.db`、実体は `<data>/hub/plugins/<id>/` にある。
- プラグイン UI はホストの DOM / JS コンテキストに読み込まず、
  `sandbox="allow-scripts"`（same-origin なし）の iframe で実行する。これにより
  opaque origin となり、ハブの認証 Cookie・トークン・same-origin API に直接
  アクセスできない。
- ハブ API へ到達できるのはホスト側の認証済みクライアントだけであり、プラグインは
  `MessageChannel` 上の RPC でホストに依頼する。ホストは呼び出しごとに、ハブが
  保存している付与権限（マニフェスト要求権限の部分集合）を検査する。UI 配信と
  KV はサーバー側でも付与権限と有効状態を検査し、iframe には CSP
  （`connect-src 'none'` 等）を適用する。
- マニフェストは「提供するもの」と「要求するハブ機能」を分けて宣言する。
  `ui` はサンドボックス UI（`entry`、`chat_blocks`）、`worker` は QuickJS の
  `runtime` / `entry` と購読 `events`（`session.event_appended`）/ 同期フック
  `hooks`（`prompt.before_send`）、`capabilities` は `storage` / `sessions` /
  `composer` を表す。要求権限は宣言からハブが導出し（例: `ui` → `ui.panel`、
  `ui.chat_blocks` → `ui.chat_block`、`worker` → `background`）、ユーザーは
  その部分集合だけを付与できる。有効化・権限更新・削除時はハブが該当 worker を
  停止し、有効かつ `background` 付与済みなら新しい設定で起動し直す。
- チャット内の Generative UI は、アシスタント本文のフェンス
  （`ui.chat_blocks` に宣言した言語）をホストが切り出し、同じプラグイン UI を
  埋め込み iframe として描画する。iframe は初期化メッセージでセッション ID と
  フェンス本文を受け取り、`worker.call` はハブの RPC エンドポイントへ転送され、
  worker の `fxg.rpc.handle` handler が応答する。カード操作の結果は
  `composer.queue` でコンポーザー本文へ追記されるだけで、送信は常にユーザーが行う。
  worker から UI への自発 push は PoC では持たず、データは RPC で取得する。
- バックグラウンド実行（PoC: `worker.runtime = "quickjs"`）は、プラグインごとに
  専用スレッド上の埋め込み QuickJS で `worker.entry` を実行する。ファイル・
  ネットワーク・環境変数へのアクセスは与えず、注入したホスト関数
  （`fxg.log` / `fxg.storage.*` / `fxg.sessions.list` / `fxg.rpc.handle`）だけを
  公開し、呼び出しごとに付与権限を検査する。ヒープ上限・スタック上限・呼び出しごとの
  割り込み期限を設定し、イベント配信は fire-and-forget、`prompt.before_send` フックは
  タイムアウト/失敗時に許可（fail-open）とする。RPC は同期 handler のみで、
  タイムアウト・引数/結果サイズ上限・メソッド名検証を設ける。エンジン異常は
  ハブと同一プロセスに影響しうるため、信頼できないプラグインを扱う段階では
  WASM など別 runtime アダプタへ切り替える前提とする。
