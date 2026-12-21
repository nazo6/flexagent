# AGENTS.md

**FlexAgent (`fxg`)**
は、ACP対応エージェントを任意の場所から操作・同期できる、セルフホスト型・ローカルファーストのエージェントマネージャです。

## 1. アーキテクチャ・実装の要点

- **単一バイナリ構成 (`fxg`)**: CLI、ノード (`fxg node start`)、ハブ (`fxg hub start`)、および Web UI / PWA
  (`rust-embed`) を単一の Rust バイナリに内包する。
- **ローカルファースト & Outbox 同期**:
  セッションとイベントの一次ソースは各ノードの `node.db` (SQLite
  WAL)。イベントIDには `UUID v7` とセッション内連番 `node_seq`
  を用い、ハブ (`hub.db`) へは Store-and-Forward (Outbox パターン)
  で非同期同期する。ストリーミング途中のチャンクはメモリで即時配信し、DBへは
  ストリーム境界またはターン完了時に完成イベント (`is_complete = true`) のみを保存する。
- **クライアント面はハブのみ**:
  - Web UI / PWA / REST / Client WS / Push はハブ (`:8080`) だけが提供する。
    ノードは待受としては loopback の制御 API
    (`/healthz` / `/readyz` / `/api/v1/control/*`) のみを持ち、製品 API を
    持たない（詳細は [`docs/01-architecture-and-sync.md`](docs/01-architecture-and-sync.md) §1・§6）。
  - Node ⇔ Hub 間通信は、常駐ノードの Outbound WS 上で同一の `NodeToHubMsg` /
    `HubToNodeMsg` を使用する。ノードはアウトバウンド接続しかしない。
- **CLI はライフサイクルとエージェント認証のみ**: CLI (`fxg`) は `up` / `hub` / `node` / `service` /
  `agents` / `logs` / `doctor` と隠し `internal` だけを提供する。ノード操作は制御 API
  (`node.addr`、既定 `127.0.0.1:7860`) の loopback HTTP を使い、Local IPC
  (Named Pipe / UDS) は持たない。セッション・Worktree の操作は
  ハブ Web UI で行う。
- **Windows ファーストクラス対応**:
  - PTY のプロセスツリーは **Windows Job Object (`win32job`)**
    にバインドし、親終了時にプロセスツリーごと確実に終了させる。ACP
    エージェントは `agent-client-protocol` が起動し、Unix はプロセスグループ、
    Windows は `CREATE_NO_WINDOW` で管理する。
  - コマンド解決には `which::which_in` (`PATHEXT` 対応) を使用し、パス正規化には
    UNC プレフィックス (`\\?\`) を回避するため必ず **`dunce::canonicalize`**
    を使用する。
- **設定の所有権と秘密ストア**:
  - 実行時に変更する設定は所有者の DB にのみ保存する (`node_settings` /
    `agent_settings` / `custom_agents` / `project_path_links` は `node.db`、
    `hub_settings` は `hub.db`)。ノード ⇔ ハブ間で設定を
    同期・マージしない。
  - `node.toml` / `hub.toml` は待受アドレス・ログ・セキュリティ境界（ハブの
    `allowed_hosts` / `allowed_origins` 等）のみを扱う。
  - 設定・データ・実行時状態・ログ・キャッシュは OS 標準ルート
    (`dirs`) 配下に置き、`node` / `hub` のロール別に分ける
    (詳細は [`docs/05-cli-and-config.md`](docs/05-cli-and-config.md) §2.1)。
  - 秘密の値は `<data>/{node,hub}/secrets/<id>` (`0600`) に置き、
    DB にはメタデータだけを保存する。API は書き込み専用で値を返さない。
  - プロジェクト同一性は `project_path_links` → Git リモート → `local:` の順で
    解決し、表示名は自動導出する。Worktree の作成先は
    `<data>/node/worktrees/{project}/{branch}` に固定。
- **プラグインはハブ専用**:
  - プラグインはハブだけにインストールし、ノードには配布・同期しない。
    台帳・付与権限・専用 KV は `hub.db`（`plugins` / `plugin_kv`）、実体は
    `<data>/hub/plugins/<id>/`（`plugin.json` + 宣言した `ui.entry` / `worker.entry`）。
    要求権限は `ui` / `worker` / `capabilities` 宣言から導出する。
  - UI は same-origin JS として読み込まず、`sandbox="allow-scripts"` の iframe
    （opaque origin）+ ホストの `MessageChannel` RPC で描画し、呼び出しごとに
    ハブが保存する付与権限をホスト側で検査する。アシスタント本文の
    `ui.chat_blocks` フェンスはホストが同じ iframe としてタイムラインに埋め込み、
    `worker.call` で QuickJS worker の `fxg.rpc.handle` を呼び、`composer.queue`
    で返信テキストをコンポーザーへ追記する。worker（`worker.runtime = "quickjs"`、
    `plugin_runtime`）は専用スレッドで動かし、イベント購読・`prompt.before_send`
    フック・同期 RPC を権限付きで提供する。詳細:
    [`docs/07-web-ui-and-pwa.md`](docs/07-web-ui-and-pwa.md) §3.3・
    [`docs/01-architecture-and-sync.md`](docs/01-architecture-and-sync.md) §6.6・
    [`docs/03-protocol-and-api.md`](docs/03-protocol-and-api.md) §3.1。
- **セキュリティ原則**:
  - `fxg node start` の制御 API は既定で `127.0.0.1:7860` にバインドする
    （`--listen` / `--port` / `node.toml` / `FXG_NODE_LISTEN_ADDR` で明示的に変更可能）。
  - ハブの全 HTTP/WS エンドポイントでトークン認証 (`Bearer` または
    `HttpOnly; SameSite=Strict` Cookie)、`Host` ヘッダ検証 (DNS
    Rebinding対策)、WS `Origin` ヘッダ検証 (CSWSH対策) を強制する。
    例外は `GET /healthz` / `GET /readyz` のみ。
  - ノードの制御 API は loopback バインド + loopback `Host` 検証 + `Bearer` 認証
    (`Origin` と Cookie は不要)。認証免除は `GET /healthz` / `GET /readyz` のみ。

## 2. ワークスペース・技術スタック

- **Rust (`crates/`)**:
  - `fxg-protocol`: 共通型・イベント・通信メッセージ定義 (`specta` で
    `ui/src/lib/generated/bindings.ts` へTS型を自動生成)
  - `fxg-db`: SQLite (`sqlx`, WAL, FTS5 `tokenize='trigram'`) による `hub.db`
    / `node.db` 管理
  - `fxg-pty`: ConPTY / Unix PTY (`portable-pty`)、Windows Job Object 管理、PTY 中継チャネル型
  - `fxg-runtime`: ハブ / ノード / CLI 共通ランタイム基盤 (listen addr 解決・Host/Origin 検証・認証トークン・診断カウンタ・ログ解決・shutdown)
  - `fxg-agent`: `AgentDriver` トレイト、`AcpDriver`（`agent-client-protocol`）、
    `OpenCodeNativeDriver` (Tier 3, OpenCode v2 HTTP/SSE)、`AgentCatalog` /
    `AgentExtension`（`acp::extensions`）、ACP Registry（custom 定義の import
    用）、ローカル PATH 実行
  - `fxg-node`: ノード (ループバック HTTP 制御 API、Outbox 同期、Git
    Worktree 管理、ACP ネイティブ Fork/Resume)
  - `fxg-hub`: ハブ (Axum Client REST/WS/PTY WS・静的UI配信・Node Hub・VAPID Web Push・監査ログ・プラグイン配信/権限)
  - `fxg-cli`: `fxg` バイナリエントリポイント (`fxg hub web` で Web UI
    をブラウザで自動オープン)
- **Frontend (`ui/`)**:
  - SvelteKit (Svelte 5 Runes + `@sveltejs/adapter-static` SPA) + TypeScript +
    Tailwind CSS v4 + `shadcn-svelte`
  - ターミナル: `ITerminalAdapter` 抽象化 + `ghostty-web` / Diff:
    `monaco-editor` (PC) & `shiki` (Mobile)
  - ツールチェイン: `pnpm`, `ESLint`, `oxfmt`, `svelte-check`, `Vitest`

## 3. 設計ドキュメント参照先

実装や仕様変更時は以下のドキュメントを参照すること：

- [`docs/README.md`](docs/README.md): コアコンセプト・クレート構成
- [`docs/01-architecture-and-sync.md`](docs/01-architecture-and-sync.md):
  通信トポロジー、Outbox同期、論理プロジェクト・Worktree解決、セキュリティ
- [`docs/02-database-schema.md`](docs/02-database-schema.md): `hub.db` /
  `node.db` のスキーマ原則・投影・ロール差分（DDL の正は
  `crates/fxg-db/migrations/`）
- [`docs/03-protocol-and-api.md`](docs/03-protocol-and-api.md): `fxg-protocol`
  のプロトコル設計、WS の意味、REST API の境界（型の正は
  `crates/fxg-protocol/` と生成済み bindings）
- [`docs/04-agent-drivers-and-windows.md`](docs/04-agent-drivers-and-windows.md):
  `AgentDriver`、ACP / 3層拡張モデル、ACP ネイティブ Fork/Resume、Windows
  固有実装
- [`docs/05-cli-and-config.md`](docs/05-cli-and-config.md): CLI の設計原則
  （コマンドの正は `fxg --help` / `__usage_spec__`）、設定の所有者
  (`node.toml` / `hub.toml` は起動設定のみ、実行時設定は `node.db` / `hub.db`)、
  秘密ストア、ディレクトリ構成
- [`docs/06-type-safety.md`](docs/06-type-safety.md): 型安全性ガイド
  (open enum / `RawJson` / 文字列判定の禁止 / clippy による境界検査)
- [`docs/07-web-ui-and-pwa.md`](docs/07-web-ui-and-pwa.md): Web UI / Desk
  デザインシステム、URL ルーティング、Web ターミナル、PWA / Web Push 設計
- [`docs/troubleshooting.md`](docs/troubleshooting.md): 診断・ヘルス基盤と
  `ErrorCode` ごとの対処リファレンス
- [`docs/development.md`](docs/development.md): 開発ワークフロー (`mise` タスク)・
  型/DB スキーマ同期・言語ポリシー・i18n

### 3.1 ドキュメントにコードを複製しない

`docs/` は設計意図・責務・不変条件を説明する場所とし、実装のコピーを置かない。

- **正となるソース**:
  - DDL・カラム: `crates/fxg-db/migrations/`
  - プロトコル型・enum・REST の型: `crates/fxg-protocol/` と
    `ui/src/lib/generated/bindings.ts`
  - CLI のコマンド・引数: `fxg --help` / `fxg <noun> --help` /
    `__usage_spec__`
  - 設定スキーマ: `crates/fxg-protocol/src/config.rs` / `settings.rs`
- **docs に書くこと**:
  - なぜその構造か、どの責務を持つか、どの不変条件を守るか
  - 利用者が誤解しやすい境界・制約・トレードオフ
  - ソースへのリンクと、必要な最小限の要約
- **docs に書かないこと**:
  - 全カラムの DDL、全コマンドの引数表、型定義の全文コピー
  - 実装の抜粋（更新時に古くなるもの）
- 振る舞いを変えたときは、対応する docs の「責務」「不変条件」だけを更新する。
  詳細はソースと生成物を正とする。

## 4. 開発ルール・ワークフロー

- **DRY 原則の徹底と過剰な後方互換の排除**:
  リファクタリングや仕様変更を行う際、楽だからと冗長な後方互換コード（ラッパー、別名引数、旧仕様のフォールバック等）を追加しないこと。関連する呼び出し元コードも含めて一貫して変更し、常に
  DRY (Don't Repeat Yourself) 原則を重視する。
- **言語ポリシー (コードは英語 / docs は日本語)**:
  - Rust / TypeScript / Svelte を問わず、**コメント・doc コメント・ログ・CLI
    出力・エラーメッセージ・UI 文言はすべて英語**で書く。
  - `fxg-protocol` の doc コメントは `specta` 経由で
    `ui/src/lib/generated/bindings.ts` に出力されるため、英語化の効果は UI
    側の型ドキュメントにも及ぶ (生成物は直接編集しない)。
  - `docs/` 配下全体（ステート docs）は**日本語のまま維持**する。
  - 多バイト境界のテストなど意図的に日本語を残す行には
    `// allow-japanese: <理由>` を付ける。
  - UI の多言語化は **`paraglide-js`** を前提とする。Rust 側の API エラーは
    `ErrorCode` を i18n キーとして扱い、`message` は英語のフォールバックとして残す
    (サーバーにロケール交渉を持ち込まない)。
- **ブランチ・コミット・PR の運用**:
  - 変更の規模で分岐する。**大きい変更**（複数クレートに跨がる機能追加・構造変更、
    破壊的変更、複数フェーズの作業など）はブランチを切って PR にする。
    **中位・小さい変更**（単一クレート内の修正、単発のバグ修正、UI 調整、
    docs のみの更新など）は `master` に直接コミットする。
  - 大きい変更でも、レビューしやすい単位にコミットを分割する。1 コミット =
    1 つの論理的な変更とし、無関係な変更を混ぜない。
  - **コミットメッセージと PR タイトルは英語**で書く (本文も英語)。
    docs や AGENTS.md 自体の記述は日本語のままでよい。
- **編集後チェック**: 必要に応じて TS (`svelte-check`, `ESLint`) や Rust
  (`cargo check`, `cargo clippy`) のチェック、lint
  を行う。ファイルを編集した際はかならず format (`mise run fmt`) を行う
  (Rust = rustfmt / TOML = tombi / それ以外 (Markdown・JSON・YAML・HTML・TS・Svelte)
  = oxfmt)。
  また、`fxg-protocol` の型を変更した際は `specta`
  の型出力 (`mise run types`) を同期すること。
- **型安全性 (stringly-typed / 生JSON の禁止)**:
  - ドメイン値 (`kind` / `status` / `role` / `mode` / `client_source` など) を
    `String` で持たず、外部境界で enum に変換する。未知値は
    `Unknown(String)` で保持し、既定値に丸めない。
  - `serde_json::Value` は境界専用。`RawJson` を使うか、境界である理由を
    コメントで明示する。
  - `kind.starts_with(...)` / `status == "..."` のような文字列判定を書かない。
    enum のメソッド (`is_always()` など) を使う。
  - `cargo clippy --workspace --all-targets -- -D warnings` (`mise run check:rust`) を通す。
  - 詳細: [`docs/06-type-safety.md`](docs/06-type-safety.md)
- **タスク・設計提案 (Proposal)・変更記録の運用**:
  - 残タスク・技術的負債・設計提案 (Proposal) はすべて **GitHub Issues** で管理し、リポジトリ内に `docs/backlog.md` / `docs/proposals/` / `docs/changelog/` を置かない。
  - **Issue / Proposal の命名・ラベル規約** (`.github/ISSUE_TEMPLATE/`):
    - タイトルは英語の Conventional Commits 形式 `<type>(<scope>): <簡潔な説明>` を使う（`scope` は `ui` / `hub` / `node` / `agent` / `db` / `protocol` / `cli` / `pty` / `types` / `docs` / `ci` 等）。
    - 通常タスク・バグは `feat` / `fix` / `refactor` / `chore` / `docs` / `ci` を使う。
    - 設計提案 (Proposal) は `proposal(<scope>): <説明>` とし、`proposal` ラベルと状態ラベル（`status:draft` → `status:accepted`）を付与する。
    - 設計確定・実装完了時は対応するステート docs（`docs/01`〜`07`, `development.md`, `troubleshooting.md`）へ仕様・不変条件を昇格させ、PR の `Closes #<issue>` で自動クローズする（別案で置き換えた場合は `status:superseded` を付けてクローズし、残る未実装フェーズは通常 Issue に切り出す）。
  - 変更サマリは Conventional Commits と GitHub PR / Releases (`.github/release.yml`) に委ね、設計上の不変条件・境界・トレードオフは対応するステート docs とコードのコメントに直接記載する。
