# ワークスペース中心のナビゲーションと URL 契約

- **日付**: 2026-12-04
- **対象パッケージ**: `ui`
- **対象スクリプト / 設定**: `pnpm --dir ui check`, `pnpm --dir ui test`,
  `mise run fmt`
- **関連ドキュメント**:
  - [`docs/07-web-ui-and-pwa.md`](../../07-web-ui-and-pwa.md) §3.1 / §3.2
  - [`docs/proposals/2026-12-03-ade-workbench-ui.md`](../../proposals/2026-12-03-ade-workbench-ui.md)

> **更新（2026-12-04）**: URL と一覧の主単位は
> [Project ルートの URL と Project Home](./2026-12-04-project-rooted-navigation.md)
> で置き換えた。Workspace 中心のワークベンチは維持し、URL・サイドバー・Project Home の
> ナビゲーションだけを Project ルートへ移している。本書の `/workspaces/...` /
> `/sessions/[id]` / Other workspaces に関する記述は現在の仕様ではない。

## 背景

ADE ワークベンチへ移行したあとも、左サイドバーには旧グローバルナビ
（New / Projects / External / Search / Settings）が残っていた。New session は
単独画面のままで、`/sessions/[id]` と `/workspaces/...` のどちらが正しい URL か
分かりづらく、同じプロジェクトの別マシンもサイドバー上では区別できなかった。

## 変更

- **サイドバー**:
  - 上部を Workspace スイッチャーにした。現在の Project / Branch / Node を常時表示し、
    プロジェクト別にグループ化したワークスペース一覧を開ける。同じプロジェクトの
    別マシン・別 Worktree は `branch + node` の別行として並べ、Project 見出しに
    running / 承認待ち件数を集計する。ローカル専用プロジェクトは `Local` バッジで
    区別し、Git remote 由来のものだけをマシン横断でまとめる。
  - Workspaces パネルは現在のワークスペースのセッションだけを表示する。
    `Active` / `Archived` / `All`、Agent / Status フィルタ、Fork ネスト、
    Needs attention、プロジェクト単位の「Load older sessions」を持つ。
  - 他ワークスペースは内容を混ぜず、**Other workspaces** として状態
    （running / waiting / error / 最終更新）だけをコンパクトに表示する。
  - グローバル導線は下部の **More** メニューへ移した。
- **新規セッション**: 単独画面を廃止し、現在のワークスペースを初期値にした
  ダイアログにした。`/` は起動パラメータ付きディープリンクの入口として
  `/projects` に `replaceState` し、必要ならダイアログを開く。
- **URL**: `/workspaces/[node_id]/[path_key]?session=<id>` をセッションの
  ディープリンクとした。`/sessions/[id]` は通知・検索・Fork 元リンクの互換入口
  として残し、対象ワークスペースへリダイレクトする。セッション行を明示的に
  選んだときだけ `?session=` を shallow 更新する。保存済みレイアウトの復元では
  URL を書き換えない（初回復元時の自動同期は再帰的な更新になるため行わない）。

## 不変条件

- 画面の主コンテンツ（セッション本文・ファイル・変更・端末）は常に現在の
  ワークスペースだけを表示する。他ワークスペースは状態だけを表示する。
- ワークスペース同一性は `(node_id, canonical local_path)` のまま。Project は
  表示上のグルーピングであり、別マシンの行を1つに統合しない。
- `/sessions/[id]` は互換入口であり、表示後の正規 URL は Workspace + `?session=`。
- New session はダイアログから開始し、作成後は対象セッションの Workspace URL へ遷移する。
