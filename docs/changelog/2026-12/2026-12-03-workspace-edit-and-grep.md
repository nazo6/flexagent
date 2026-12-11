# ワークスペースの編集・テキスト検索（ADE ワークベンチ Phase 2 基盤）

- **日付**: 2026-12-03
- **対象パッケージ**: `fxg-protocol`, `fxg-db`, `fxg-node`, `fxg-hub`
- **対象スクリプト / 設定**: `mise run types`, `cargo test -p fxg-node`,
  `cargo clippy`, `pnpm --dir ui check`, `pnpm --dir ui test`
- **関連ドキュメント**:
  - [`docs/proposals/2026-12-03-ade-workbench-ui.md`](../../proposals/2026-12-03-ade-workbench-ui.md) §4.1 / §4.4 / §5
  - [`docs/03-protocol-and-api.md`](../../03-protocol-and-api.md) §3.1
  - [`docs/07-web-ui-and-pwa.md`](../../07-web-ui-and-pwa.md)

## 背景

Phase 1 のワークベンチはファイル閲覧までで、ちょっとした手修正とワークスペース
全体のコード検索ができなかった。Phase 2 のうち、UI から独立して先に進められる
ノード側の保存・検索 API を追加する。

## 変更

- **プロトコル（`fxg-protocol`）**:
  - `WorkspaceFsWriteRequest` / `WorkspaceFsWriteResponse`、
    `WorkspaceFsGrepQuery` / `WorkspaceFsGrepMatch` /
    `WorkspaceFsGrepResponse` を追加した。
  - `NodeRpcRequest` に `WorkspaceFsWrite` / `WorkspaceFsGrep`、`NodeRpcResponse` に
    `WorkspaceFileWritten` / `WorkspaceFsGrep` を追加した。
  - メッセージ集合が増えるため `PROTOCOL_VERSION` を 3 から 4 へ上げた。旧ノードは
    `NodeHello` で拒否される（ノードとハブは同一リリースで同時更新する）。
  - `AuditAction::WorkspaceFileWrite` を追加した。
- **ノード（`fxg-node/src/workspace.rs`）**:
  - `POST workspace/fs/write`: 楽観ロック（`expected_content_hash`）付きの保存。
    新規は `null` を要求し、既存パス・内容変更・削除済みはいずれも
    `RevisionMismatch`（HTTP 409）として返す。2 MiB 超と NUL を含む内容は拒否する。
  - 保存は同一ディレクトリの一時ファイル + rename。既存ファイルのパーミッションを
    引き継ぎ、シンボリックリンクのターゲットへは書き込まない。
  - `GET workspace/fs/grep`: `ignore` の walk（ignore 規則・隠しファイル除外）と
    `grep-searcher` による行単位のリテラル検索。大小文字は既定で無視し、
    200 行 / 20,000 ファイル / 1 行 400 バイトで打ち切る。バイナリと 2 MiB 超の
    ファイルは走査しない。
  - 保存成功時に監査ログ (`workspace_file_write`) を記録する。
- **ハブ（`fxg-hub`）**: 上記 2 エンドポイントをノードへ中継する。

## 不変条件

- パスの検証は読み取りと共通で、canonical path が登録済み workspace の access root
  配下にあること、`.git` を含まないことを要求する。
- 書き込みの競合はクライアントの編集内容を失わせない（`DataSafety::Preserved`）。
  UI は競合時にディスクの内容を再取得し、手動マージを促す。
- 検索はリポジトリの ignore 規則を尊重し、生成物や依存ディレクトリを返さない。
