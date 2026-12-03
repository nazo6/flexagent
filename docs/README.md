# FlexAgent (`fxg`) 設計・実装ドキュメント

**FlexAgent (`fxg`)**
は、ACP（Agent Client
Protocol）対応コーディングエージェントを「好きな場所から好きな場所で動かせる」セルフホスト型・ローカルファーストのエージェントマネージャです。

---

## コアコンセプト

1. **単一バイナリ (`fxg`) による完結**:
   - Rust製の単一バイナリ `fxg` に、**CLI (ライフサイクル操作)**、**ノード
     (`fxg node`)**、**ハブ
     (`fxg hub`)**、および **Web UI / PWA (`rust-embed`)**
     をすべて内包します。クライアント面 (Web UI / REST / WS / Push) は
     ハブだけが提供し、ノードはループバックの制御 API のみを持ちます。
2. **ローカルファースト & 遅延同期 (Store-and-Forward)**:
   - 各ノード（PC / VPS / WSL）がローカルSQLite (`node.db`)
     とイベントログを持ち、セッションの実行と記録はハブが停止していても
     継続します。UI と操作はハブ経由に一本化され、ハブ復旧時に未送信イベントを
     自動同期します。
3. **UIの完全統一 (Web / Desktop / Android PWA)**:
   - PCブラウザもAndroid端末も、単一の **PWA (Progressive Web App) + Web Push
     (VAPID)** で操作します。ネイティブアプリのビルド環境（Android SDK /
     Tauri等）やAPK更新作業は不要です。
4. **セルフホスト特化（E2E暗号化・マルチテナント省略）**:
   - 個人・単一テナントのセルフホストに特化することで、ハブのSQLite
     (FTS5) による全セッション横断検索や、軽量な差分同期を実現します。
5. **ファーストクラスのWindowsサポート**:
   - ConPTY、Windows Job Object によるプロセスツリー確実終了、`PATHEXT`
     解決、`dunce::canonicalize` によるパス正規化を備えます（WSL環境はWSL内にLinux版 `fxg`
     ノードを配置して別ノードとして統合）。
6. **LAN/VPN限定運用とブラウザ攻撃防御 (Defense in Depth)**:
   - ハブはLAN/プライベートVPN（Tailscale等）限定公開を前提とし、ノードは
     `127.0.0.1:7860`（既定。衝突時はループバックの空きポート）の制御 API
     のみにバインド。
     暗号論的トークン認証、Host/Originヘッダ検証（DNS
     Rebinding/CSWSH対策）、リモートPTY制御、および緊急キルスイッチ（Panic
     Button）を標準装備します。
7. **ネットワーク非依存の一時VM・サンドボックスノード (`fxg internal stdio`)**:
   - 自前サーバー上の権限分離環境（Docker / Rootless Podman / Incus VM）や
     **Google Colab Pro (`google-colab-cli`)**
     などをオンデマンドにスポーンし、**標準入出力パイプ (`stdin/stdout`)
     上のJSON通信**で直結します。特定VPN（Tailscale等）へのロックインやポート開放を一切不要とし、環境セットアップはDockerfileやVM環境側で事前に用意することで高速・安全な完全ステートレス運用を実現します。

---

## ドキュメントの役割

`docs/` は設計意図・責務・不変条件を説明します。DDL は
`crates/fxg-db/migrations/`、CLI は `fxg --help` / `__usage_spec__`、
プロトコル型は `crates/fxg-protocol/` と `ui/src/lib/generated/bindings.ts` を
正とし、ここには詳細を複製しません。振る舞いを変えたときは、対応する
「責務」「不変条件」だけを更新してください。

## ドキュメント構成

| ドキュメント                                                             | 内容                                                                                                                   |
| :----------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| **[01-architecture-and-sync.md](./01-architecture-and-sync.md)**         | 全体トポロジー、ローカルファースト同期、一時VMノード (`fxg internal stdio`)、論理プロジェクト解決、セキュリティ        |
| **[02-database-schema.md](./02-database-schema.md)**                     | `node.db` / `hub.db` のスキーマ原則・ロール差分・イベント投影・FTS5検索（DDL の正は `crates/fxg-db/migrations/`）      |
| **[03-protocol-and-api.md](./03-protocol-and-api.md)**                   | プロトコルの境界・不変条件、Node⇔Hub間通信 (WS & Stdio)、Client API（型の正は `crates/fxg-protocol/`）                 |
| **[04-agent-drivers-and-windows.md](./04-agent-drivers-and-windows.md)** | `AgentDriver` トレイト、エージェント実装の3層モデル、ACP Registry・PATH探索、ACPネイティブFork/Resume、Windows固有実装 |
| **[05-cli-and-config.md](./05-cli-and-config.md)**                       | `fxg` CLI の設計原則（コマンドの正は `fxg --help`）、設定所有権、ディレクトリ構成、`node.toml` / `hub.toml`            |
| **[06-type-safety.md](./06-type-safety.md)**                             | 型安全性ガイド (`open_string_enum!` / `RawJson` / 文字列判定の禁止 / `lint:errors`)                                    |
| **[07-web-ui-and-pwa.md](./07-web-ui-and-pwa.md)**                       | Web UI / Desk デザインシステム・URL ルーティング・統一コンポーザー・Web ターミナル・Android PWA & Web Push             |
| **[troubleshooting.md](./troubleshooting.md)**                           | 診断・ヘルス基盤および `ErrorCode` ごとの対処リファレンス                                                              |
| **[development.md](./development.md)**                                   | 開発ワークフロー（`mise` タスク）・型/DB スキーマ同期・言語ポリシー・i18n (`paraglide-js`)                             |
| **[backlog.md](./backlog.md)**                                           | 過去の計画から抽出した未完了タスク・技術的負債の一覧                                                                   |
| **[proposals/](./proposals/README.md)**                                  | 複数クレートに跨がる設計提案・計画・ADR・調査メモ                                                                      |
| **[changelog/](./changelog/README.md)**                                  | 月別（`YYYY-MM/`）の設計判断・移行の記録（記載基準は README）                                                          |

---

## リポジトリ・クレート構成 (Cargo Workspace)

```text
flexagent/
├── Cargo.toml                  # Rust Workspace定義
├── mise.toml                   # ツール固定 (rust, node, pnpm) & 統合ビルド・チェックタスク定義
├── Dockerfile                  # コンテナイメージ (`mise run build:docker`)
├── compose.yaml                # ハブ (`hub`) / ノード (`node`) の compose 定義
├── docs/                       # 設計・実装ドキュメント
├── crates/
│   ├── fxg-protocol/           # 共通型定義・ACP正規化イベント・WS/Stdioメッセージ (specta対応)
│   ├── fxg-db/                 # SQLiteスキーマ管理・クエリレイヤー (hub.db / node.db 共用・分離)
│   ├── fxg-pty/                # ConPTY/Unix PTY・Windows Job Object・プロセスツリー管理・PTY 中継チャネル型
│   ├── fxg-runtime/            # 共通ランタイム基盤 (listen addr 解決・Host/Origin 検証・認証トークン・カウンタ・ログ解決・shutdown)
│   ├── fxg-agent/              # ACP Driver（extension 込） / ACP Registry / OpenCodeNativeDriver・AgentCatalog・ローカル PATH コマンド解決
│   ├── fxg-node/               # ノード実装 (loopback 制御 API・Outbox同期・Project解決)
│   ├── fxg-hub/                # ハブ実装 (Axum Client REST/WS/PTY WS/Push・静的UI配信・ノード管理・イベント集約・プロビジョナー)
│   ├── fxg-ui-assets/          # `ui/build` を rust-embed でバイナリに同梱
│   └── fxg-cli/                # `fxg` バイナリエントリポイント (CLI / node / hub サブコマンド・Web UI自動オープン)
└── ui/                         # 共通フロントエンド (SvelteKit / Svelte 5 SPA + TypeScript + Tailwind v4 + shadcn-svelte)
    ├── package.json            # パッケージ管理: pnpm / 品質管理: ESLint, oxfmt, svelte-check, Vitest
    ├── pnpm-lock.yaml
    ├── static/
    │   └── manifest.webmanifest
    └── src/
        ├── service-worker/
        │   └── index.ts        # Web Push & オフラインApp Shellキャッシュ ($app/manifest)
        ├── lib/
        └── routes/
```
