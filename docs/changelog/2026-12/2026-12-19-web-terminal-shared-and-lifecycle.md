# Web ターミナルの共有・設定化・終了済み表示と一覧導線

- **日付**: 2026-12-19
- **対象パッケージ**: `fxg-protocol`, `fxg-pty`, `fxg-db`, `fxg-node`, `fxg-hub`, `ui`, `docs`
- **対象スクリプト / 設定**: `mise run types`, `mise run fmt`, `mise run check`,
  `cargo test -p fxg-pty`, `cargo test -p fxg-db`, `pnpm --dir ui check`
- **関連ドキュメント**:
  - [`docs/03-protocol-and-api.md`](../../03-protocol-and-api.md) §3.3 / §3.1
  - [`docs/07-web-ui-and-pwa.md`](../../07-web-ui-and-pwa.md) §4
  - [`docs/02-database-schema.md`](../../02-database-schema.md)
  - [`docs/proposals/2026-11-14-terminal-workspace-scope.md`](../../proposals/2026-11-14-terminal-workspace-scope.md)

## 決定

- **終了済みターミナルは workspace terminal ごとに直近 1 世代だけ保持する**。
  自発的な process exit のときだけ exit code とリングバッファを残し、明示 `kill`・
  置き換え・無操作 TTL・worktree 削除・kill switch では消す。保持中の terminal への
  `open { new: false }` は replay + `exit` を返し、`new: true` で新しいシェルに置き換える。
- **TTL とリングバッファ上限は `node_settings` に置く**。`terminal_idle_timeout_secs`
  （既定 1800 秒）と `terminal_scrollback_bytes`（既定 262144 バイト）を追加し、
  更新時は実行中の `PtySessionManager` と既存の出力ログにも即時反映する。ハブの
  リプレイルートもノードが返す容量に合わせる。
- **read-only は接続単位**の入力抑止。WebSocket のローカル状態で完結させ、ハブは
  read-only 接続の `input` を破棄する。共有状態は `clients`、resize は「最後の
  resize が勝つ」として `resized` を全購読者へ配信し、送信元の再通知ループは
  クライアント側で抑止する。
- **worktree 削除連動**: ノードがパス配下の実行中・終了済みターミナルを worktree
  削除前に kill し、ハブも該当ルートを閉じる。古い shell が worktree の cwd を
  掴んだままになるのを防ぐ。

## 変更

- `fxg-db`: migration `0010_node_terminal_settings.sql` で `node_settings` に 2 カラム追加。
- `fxg-protocol`: `TerminalStatus`、`TerminalSummary` の `terminal_id` / `status` /
  `exit_code`、PTY WS の `SetReadOnly` / `Clients` / `Resized` / `ReadOnly`、
  `PtyOpened` の `exited` / `exit_code` / `scrollback_bytes`、`NodeSettings` と
  `UpdateNodeSettingsRequest` の terminal 設定。bindings 生成物を同期。
- `fxg-pty`: `configure`、終了済み tombstone、`list_terminals`、`kill_workspace_path`、
  `PtySessionInfo` の `terminal_id` / `exited` / `exit_code`、`PtyOutputLog::set_capacity`。
- `fxg-node`: 起動時と設定更新時の PTY 再設定、一覧への終了済みターミナル含有、
  worktree 削除前のターミナル kill、終了済み terminal の open / replay。
- `fxg-hub`: 終了済みルートの保持、接続数・resize のブロードキャスト、read-only の
  input 破棄、worktree 削除時のルート掃除、ノード設定由来の replay 容量適用。
- `ui`: TerminalView の共有中バッジ・read-only 切替・`resized` 追従・New shell、
  Project Home のターミナル導線と件数（`GET /api/v1/terminals`）、Workspace での
  一覧復元と `?terminal=1`、Node 設定の terminal TTL / scrollback 入力。

## トレードオフ

- 終了済みターミナルはメモリ上にのみ保持され、ノード再起動で消える。
- resize は「最後のクライアントが勝つ」ため、サイズの異なる 2 端末では片方の
  表示が他方のサイズに引っ張られる。調停ポリシーの UI は持たない。
- read-only は接続単位の自己制限であり、同じ認証トークンを持つ別クライアントの
  操作権限は奪わない。
