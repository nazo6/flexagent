# Project ルートの URL と Project Home によるマシン横断一覧

- **日付**: 2026-12-04
- **対象パッケージ**: `ui`
- **対象スクリプト / 設定**: `mise run check`, `mise run fmt`, `mise run types`,
  `pnpm --dir ui test`
- **関連ドキュメント**:
  - [`docs/07-web-ui-and-pwa.md`](../../07-web-ui-and-pwa.md) §3.1 / §3.2
  - [`docs/proposals/2026-12-04-project-rooted-navigation.md`](../../proposals/2026-12-04-project-rooted-navigation.md)
  - [`docs/changelog/2026-12/2026-12-04-workspace-first-navigation.md`](./2026-12-04-workspace-first-navigation.md)

## 背景

Workspace（`node_id + canonical local_path`）を画面の主単位にすると、同じプロジェクトの
別マシンを見るために Workspace を開く／切り替える必要があり、一覧性が悪かった。
URL も `/projects` と `/workspaces/...` がトップレベルで並列し、どちらが主か分かりにくかった。

## 変更

- **URL**: Project をルートにした単一階層にした。
  - `/projects/[project_key]`（Project Home）
  - `/projects/[project_key]/workspaces/[node_id]/[path_key]`（Workspace）
  - `project_key` / `path_key` は Base64url 1 セグメント。
  - 旧 `/workspaces/...` と `/sessions/[id]` は互換リダイレクトなしで撤去した。
- **Project Home**: マシン × Workstream のマトリクス、全ノードの横断セッション、
  Needs attention、New session / Refresh / Manage project を持つ。
  Workstream は `(project_id, git_branch)`（branch 不明時は path）の派生グループで、
  同じ branch の複数ノードを 1 行にまとめる。セッション・状態はマージしない。
- **サイドバー**: ワークスペース滞在中もプロジェクト一覧を第一級にし、他プロジェクトを
  **Other projects** として表示する。Project 見出しは Project Home へ、展開した
  Workspace 行はワークベンチへ遷移する。単一ワークスペースのプロジェクトは一覧に
  1 行を常時表示する。
- **セッション ID だけのリンク**: 通知・検索・監査ログ・Fork 元リンクは、読み込み済み
  セッションまたは `GET /api/v1/sessions/:id` から Workspace URL + `?session=` を解決する。
  Service Worker の通知クリックも同じ解決を行う。
- **プロジェクト索引**: Project カードのプロジェクト名を Project Home へのリンクにした。

## 不変条件

- Workspace の同一性は引き続き `(node_id, canonical local_path)`。URL の project セグメントは
  文脈であり、解決には使わない。古い project セグメントは現在の Project URL へ
  `replaceState` する。
- セッション・実行状態・カウントはマシン横断でマージしない。Workstream は表示上の
  グルーピングに限る。
- ペイン、PTY、ファイル、Git 状態は Workspace スコープのまま。複数ノードのファイル /
  PTY を 1 ペインに混ぜない。
- `localStorage` の Workspace 状態キー（`node_id + NUL + local_path`）は変更しない。
- 旧 URL のブックマーク・履歴は 404 になる。本番未デプロイのため許容する。

## 範囲

本変更は
[Project をルートにした画面・URL 構成とマシン横断一覧](../../proposals/2026-12-04-project-rooted-navigation.md)
の Phase 1（UI 中心）に対応する。ハブの集計 API（Phase 2）と、共有 Workstream
グルーピング / レプリカ切替（Phase 3）は未着手。
