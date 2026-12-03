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
    持たない (設計: [`docs/proposals/2026-11-30-hub-only-client-surface.md`](docs/proposals/2026-11-30-hub-only-client-surface.md))。
  - Node ⇔ Hub 間通信は、常駐ノード (Outbound WS) も一時VMノード
    (`fxg internal stdio` の JSON Lines) も同一の `NodeToHubMsg` /
    `HubToNodeMsg` を使用する。ノードはアウトバウンド接続しかしない。
- **一時VM (`fxg internal stdio`) の出力分離**: 環境構築・プロビジョナー
  ログはすべて `stderr` (`>&2`) に出力し、`stdout`
  はプロトコル通信 (JSON Lines) 専用として保護する。
- **CLI はライフサイクルのみ**: CLI (`fxg`) は `up` / `hub` / `node` / `service` /
  `logs` / `doctor` と隠し `internal` だけを提供する。ノード操作は制御 API
  (`node.addr`、既定 `127.0.0.1:7860`) の loopback HTTP を使い、Local IPC
  (Named Pipe / UDS) は持たない。セッション・エージェント・Worktree の操作は
  ハブ Web UI で行う。
- **Windows ファーストクラス対応**:
  - PTY とプロビジョナーの子プロセスは **Windows Job Object (`win32job`)**
    にバインドし、親終了時にプロセスツリーごと確実に終了させる。ACP
    エージェントは `agent-client-protocol` が起動し、Unix はプロセスグループ、
    Windows は `CREATE_NO_WINDOW` で管理する。
  - コマンド解決には `which::which_in` (`PATHEXT` 対応) を使用し、パス正規化には
    UNC プレフィックス (`\\?\`) を回避するため必ず **`dunce::canonicalize`**
    を使用する。
- **設定の所有権と秘密ストア**:
  - 実行時に変更する設定は所有者の DB にのみ保存する (`node_settings` /
    `agent_settings` / `custom_agents` / `project_path_links` は `node.db`、
    `hub_settings` / `provisioners` は `hub.db`)。ノード ⇔ ハブ間で設定を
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
  - `fxg-hub`: ハブ (Axum Client REST/WS/PTY WS・静的UI配信・Node Hub・VAPID Web Push・Stdio
    Provisioner・監査ログ)
  - `fxg-cli`: `fxg` バイナリエントリポイント (セッション開始時に Web UI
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
  通信トポロジー、Outbox同期、論理プロジェクト・Worktree解決、一時VM
  (`fxg internal stdio`)、セキュリティ
- [`docs/02-database-schema.md`](docs/02-database-schema.md): `hub.db` /
  `node.db` のスキーマ原則・投影・ロール差分（DDL の正は
  `crates/fxg-db/migrations/`）
- [`docs/03-protocol-and-api.md`](docs/03-protocol-and-api.md): `fxg-protocol`
  のプロトコル設計、WS/Stdio の意味、REST API の境界（型の正は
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
- [`docs/troubleshooting.md`](docs/troubleshooting.md): 診断・インシデント基盤と
  `ErrorCode` ごとの対処リファレンス
- [`docs/development.md`](docs/development.md): 開発ワークフロー (`mise` タスク)・
  型/DB スキーマ同期・言語ポリシー・i18n
- [`docs/proposals/README.md`](docs/proposals/README.md): 設計提案・実装計画
- [`docs/changelog/README.md`](docs/changelog/README.md): 設計判断・移行の記録（記載基準）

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
  - `docs/` 配下全体（ステート docs・`proposals/`・`changelog/`）は**日本語のまま維持**する。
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
  - `serde_json::Value` は境界専用。`RawJson` または
    理由付きの file-level `#![allow(clippy::disallowed_types)]` を置いた
    ファイルでのみ使う。
  - `kind.starts_with(...)` / `status == "..."` のような文字列判定を書かない。
    enum のメソッド (`is_always()` など) を使う。
  - `cargo clippy --workspace --all-targets -- -D warnings` (`mise run check:rust`) を通す。残存する allow は型化完了時に削除する。
  - 詳細: [`docs/06-type-safety.md`](docs/06-type-safety.md)
- **変更履歴 (Changelog) と設計提案 (Proposal) の記録**:
  - 複数クレートに跨がる設計変更や複数フェーズの実装計画は `docs/proposals/YYYY-MM-DD-title.md`
    に記録し、完了時にステート docs へ仕様を昇格させてステータスを `Implemented` にする。
  - changelog (`docs/changelog/YYYY-MM/YYYY-MM-DD-title.md`) は、次のいずれかに該当する場合だけ作成する:
    - DB マイグレーション、またはプロトコル / API の型・互換性を変える変更
    - 複数クレートに跨がる構造変更、新しい抽象化・クレートの導入
    - 後から参照する設計判断・不変条件・トレードオフ（ステート docs に書くほどでないもの）
  - 次は作成しない（Git コミットメッセージで十分）: 単一画面・単一コンポーネントの UI 調整
    (レイアウト・配色・文言・i18n・コピー)、単発のバグ修正、リファクタ・リネーム、
    依存・ツールチェイン・CI の更新、既存挙動の小さな改善。
  - 1 機能 = 1 ファイル。コミットごとに増やさない。該当するか迷う場合は作成しない。
    作成する場合は冒頭に **日付・対象パッケージ・対象スクリプト** を明記すること。
