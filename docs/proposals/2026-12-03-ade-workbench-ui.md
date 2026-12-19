# 2026-12-03 ADE ワークベンチ UI 設計提案（Workspace 中心・柔軟ペイン構成）

- **日付**: 2026-12-03
- **ステータス**: `Implemented`（Phase 1・2 完了 / Phase 3 は未着手）
- **対象パッケージ**: `ui`, `fxg-protocol`, `fxg-node`, `fxg-hub`
- **対象スクリプト / 設定**: `mise run check` / `mise run fmt` / `mise run types` / `pnpm --dir ui test`
- **関連ドキュメント**:
  - [`docs/01-architecture-and-sync.md`](../01-architecture-and-sync.md)
  - [`docs/03-protocol-and-api.md`](../03-protocol-and-api.md)
  - [`docs/06-type-safety.md`](../06-type-safety.md)
  - [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md)
  - [`docs/backlog.md`](../backlog.md)（§5, §6）
  - [`docs/proposals/2026-11-14-workspace-dock.md`](./2026-11-14-workspace-dock.md)
  - [`docs/proposals/2026-11-14-terminal-workspace-scope.md`](./2026-11-14-terminal-workspace-scope.md)

> **更新（2026-12-04）**: URL と一覧の主単位は
> [Project をルートにした画面・URL 構成とマシン横断一覧](./2026-12-04-project-rooted-navigation.md)
> で改訂した。Workspace 中心のワークベンチ構成は維持し、URL・サイドバー・Project Home の
> ナビゲーションだけを Project ルートへ移す。本書の `/workspaces/...` / `/sessions/[id]` に
> 関する記述は、その提案が優先する。

---

## 0. 結論（エグゼクティブサマリー）

現行の「左: セッション一覧 / 中央: チャット / 右: 固定 3 ツールの Workspace Dock」から、**Workspace（`node_id + canonical local_path`）を基本単位とした柔軟な ADE（Agent Development Environment）ワークベンチ**へ進化させる。

1. **位置づけと拡張性**:
   - 日常開発の 8〜9 割（指示・並列進行・Diff レビュー・軽い手修正・テスト確認）を単一ウィンドウのブラウザ／PWA で完結させる。大規模な手書き編集は既存 IDE と棲み分ける。
   - 一方で、ビュー・サイドバーパネル・コマンドをレジストリ抽象に分離し、将来的に高機能エディタ（LSP 連携等）や新ツールが必要になった際にシェルを書き換えずに差し込める構造にする。
2. **Workspace 中心 & 1 ウィンドウ完結**:
   - 作業の基本単位を Session から **Workspace（Node + Worktree）** へ引き上げる。1 つの Workspace が自身のペイン分割構成・タブ群・ファイル・ターミナルを保持する。
   - 複数プロジェクト／Worktree を並行しても OS ウィンドウを増やさず、左サイドバー（またはクイック切替）から単一ウィンドウ内でワークベンチ状態を瞬時に切り替える。
3. **自由分割ペインツリー + プリセット + 折り畳み式左サイドバー（右は Phase 3）**:
   - 中央領域は水平・垂直の任意分割が可能なペインツリー（各ペインがタブグループを持つ）とし、**Chat / File / Diff / Terminal を対等なタブ**として自由に配置・並べ替えできる。
   - よく使う配置をワンクリックで呼び出せる **レイアウトプリセット（Perspectives）** を備える。
   - 外周は **左サイドバー（切替式：Workspaces / Files / Changes / Code Search）** に整理する。右サイドバーは Phase 1 では作らず、Phase 3 の Review Queue と同時に導入する。
4. **デスクトップとモバイルの単一実装（Shell 投影）**:
   - 各ビューコンポーネントに `isMobile` 分岐を持たせず、同一の `WorkbenchStore` を外殻（`DesktopWorkbench` vs `MobileWorkbench`）で投影する。
   - モバイル PWA は現行の「チャット主体 + スワイプドロワー + 全画面オーバーレイシート」の体験を維持しつつ、機能コードを二重化しない。
5. **AI ネイティブ双方向連携**:
   - **インラインコードレビュー**（Diff / File 上の行選択→コメント集約→一括指示）、**コンポーザー `@` メンション**、**ターミナル出力→エージェント送信**、**Follow モード（エージェント編集の自動追従）** をコア体験として組み込む。
6. **Desk デザインシステムの継承**:
   - 既存の Bone / Graphite / Moss パレット（light / dark）、1px ヘアライン、落ち着いた低ノイズなトーンをそのまま多ペイン ADE へ拡張する。

### 0.1 実装前の決定事項（2026-12-03）

| 項目             | 決定                                                                                                                                                                                                                                                                                                |
| :--------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Workspace の URL | `/workspaces/[node_id]/[base64url(canonical local_path)]`。`project_id` は含めない。端末ローカルの保存キーは `node_id + NUL + local_path`。`/sessions/[id]` は互換入口として Workspace URL + `?session=` へリダイレクトする。                                                                       |
| Workspace 一覧   | Project bindings と読み込み済みセッションをマージ。ゼロセッションの Worktree も表示。削除はノードがオンラインで binding が無い場合だけ反映する。                                                                                                                                                    |
| 左サイドバー     | 上部に Workspace スイッチャー、その下に Workspaces / Files / Changes / Code Search の切替。Workspaces は現在のワークスペースのセッションだけを表示し、他ワークスペースは状態のみのコンパクトな一覧に分離する。グローバル導線は下部 More メニュー。既存 `/search` は Session Search として区別する。 |
| ヘッダー         | Workspace バー + 各 Chat ペインのコンパクトヘッダー。Session details は現行のポップオーバーを維持する。右サイドバーは Phase 1 では作らない。                                                                                                                                                        |
| タブ             | Workbench 全体で resource（session / file / terminal）を dedupe。プレビューはペイン単位、未保存バッファは resource ごとに 1 つ。                                                                                                                                                                    |
| Diff             | 単一ファイル diff は file タブの `view` / `diff` mode。複数ファイル diff だけ独立した `diff` タブにする。                                                                                                                                                                                           |
| プリセット       | 既存タブの再配置のみ。空スロットはクイックアクション付きの空ペイン、余りは同種の直近ペインへ。ユーザー定義は Phase 2 以降。                                                                                                                                                                         |
| モバイル         | 全画面シートは一時表示。保存済みの分割ツリーを変更せず、閉じてもタブは残す。                                                                                                                                                                                                                        |
| Phase 1          | 1a（基盤・単一ペイン・Chat）/ 1b（分割・プリセット・全 view 移行・旧 dock 撤去）/ 1c（仕上げ）に分割する。                                                                                                                                                                                          |
| キーボード       | ターミナル優先。パレットは `Cmd+K` / `Cmd/Ctrl+Shift+P`、クイックオープンは `Cmd/Ctrl+P` / `Ctrl+Shift+O`。`Ctrl+W/T/N` は ADE の既定キーにしない。                                                                                                                                                 |

---

## 1. 背景と現行 UI の課題

現行の UI（[`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md)）では、Workspace Dock と Workspace スコープ PTY によってすでに次の重要な土台ができている。

- `workspace = (node_id, canonical local_path)` による状態保持と、セッション切替を跨ぐ PTY 生存。
- `uiTraits`（`overlayNav` / `overlayPanels` / `sheetPickers`）による責務分離されたレスポンシブ構造。
- `monaco-editor`、`shiki`、`ghostty-web`、Desk デザインシステム、クライアント WS 差分同期。

一方で、AI ネイティブな開発環境（ADE）として日常開発を完結させるうえでは、次の構造的な制約が残っている。

1. **Session 従属の固定レイアウト**: `/sessions/[id]` が主役で、Files / Changes / Terminal は常に右側の補助ドックに押し込められている。Diff を大きく開いて横にチャットを置く、2 つのチャットを並べる、ファイルとターミナルを上下に並べるといった構成が取れない。
2. **読み取り専用・探索力の不足**: Files は閲覧のみでちょっとした手修正ができず（[`docs/backlog.md`](../backlog.md) §6）、ワークスペース全体のコード全文検索（grep）やキーボード主導のコマンドパレットがない。
3. **チャット ⇔ ツール間のフィードバックループが弱い**: チャットのファイルリンクからプレビューを開く片道導線はあるが、Diff 上で複数箇所にレビューコメントを付けて一括で修正依頼する、ターミナルのエラーをそのままエージェントに渡す、エージェントの編集に横ペインを追従させるといった双方向連携が未整備。
4. **拡張境界が固定**: `DOCK_TOOLS`（`ui/src/lib/dock/registry.ts`）は外側 3 ツール固定の前提で組まれており、将来ツールやビューを追加する際の自然な受け皿になっていない。

---

## 2. 設計原則と不変条件

### 2.1 メンタルモデル：1 ウィンドウ・マルチ Workspace

- **Workspace 同一性**: 現行どおり `(node_id, dunce::canonicalize 済みの local_path)` を用いる。
- **Workspace キー**: `project_id` は Git remote の変更や `project_path_links` の付け替えで変わるため、Workspace の同一性・URL・保存キーには含めない。URL は `/workspaces/[node_id]/[base64url(canonical local_path)]`、端末ローカルの保存キーは従来どおり `node_id + NUL + local_path` とする。
- **ワークベンチ状態の所有**: 各 Workspace が独立したワークベンチ状態（ペイン分割ツリー、各ペインのタブ列、アクティブペイン、プレビュータブ位置、直近のプリセット）を持つ。
- **ウィンドウを増やさない**: 複数プロジェクトや複数 Worktree を並行稼働させるときも、単一のブラウザタブ／PWA ウィンドウ内で左サイドバーやコマンドパレットから Workspace を切り替える。切り替え時は旧 Workspace の状態を退避し、新 Workspace の状態を復元する。
- **セッションとワークスペースの関係**: セッションは Workspace 内で動く「対等なビュー（`chat` タブ）」の 1 つになる。同一 Workspace 内で複数セッションを別タブ・別ペインに同時に開くこともできる。

### 2.2 状態永続化と URL ルーティング契約

- **端末ローカル永続化（`localStorage`）**:
  - ペイン分割ツリー、分割比率、タブ一覧（メタデータのみ）、アクティブペイン、選択中サイドバーパネル、左サイドバー幅・開閉状態は **端末ローカル** に Workspace 単位で保存する。右サイドバーは Phase 3 で追加する。
  - 理由: ワイドモニターのデスクトップ、ノート PC、スマートフォンでは最適な分割構成が根本的に異なるため、ハブ同期すると他端末のレイアウトを壊す。
  - ファイル本文の未保存バッファやスクロール位置は `localStorage` へ保存しない（現行 Dock 方針を継承）。
  - 保存件数は直近 N 件の Workspace（例: 20 件）に上限を設ける。削除済み Worktree のエントリは、対象ノードがオンラインで、読み込み済みの Project bindings に該当パスが存在しないと確認できた場合だけ破棄する。ノードがオフライン、または Project 一覧が未読込のときは消さない。
- **Workspace 一覧**:
  - 左サイドバーの Workspaces パネルは、`GET /api/v1/projects` の `bindings` と読み込み済みのセッションをマージして作る。セッションが 0 件の Worktree も一覧に含め、その Workspace を直接開けるようにする。
  - binding が消えてもセッションが参照している `local_path` は、そのセッションを開くために残す（ノード側の `validate_terminal_path` と同じ扱い）。
  - 将来、`project_path_links` だけの Workspace や実行中ターミナル件数まで含めた単一の一覧が必要になったら、ハブに読み取り専用の Workspace 一覧 API を追加する（Phase 1 では追加しない）。
- **URL ルーティング**:
  - 既存の `/sessions/[id]` を互換入口として維持する（Web Push 通知、検索結果 `?seq=`、Fork 元リンクからのディープリンクを壊さない）。`/sessions/[id]` を開いたときは、対象セッションの `/workspaces/...?session=<id>` へ `replaceState` でリダイレクトし、そのセッションの `chat` タブをフォーカスする（未開放ならアクティブペインに開く）。
  - Workspace の直接ルートは `/workspaces/[node_id]/[base64url(canonical local_path)]` とする。パスは `TextEncoder` で UTF-8 にし、base64url（`-` / `_` を使う URL-safe Base64、padding なし）で 1 セグメントにエンコードする。これにより Windows のドライブレター / UNC / 日本語パスをそのまま扱え、`%2F` の正規化にも依存しない。
  - ルート解決は、デコードしたパスを `node_id` と組み合わせて Project bindings / セッションの `local_path` に完全一致で照合する。見つからない場合は Workspace を自動作成せず、`workspace not found` とプロジェクトへの導線を表示する。
  - `/workspaces/...` を開いたときは、保存済みレイアウトを復元し、Chat タブが無ければ `welcome` を表示する。Project / Worktree 一覧やコマンドパレットからの遷移先として使う。
  - `/`, `/projects`, `/external`, `/search`, `/settings/...` は既存どおり維持しつつ、ワークベンチ内の体験と整合するよう導線を整理する。

### 2.3 単一実装のレスポンシブ不変条件（Shell Projection）

[`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §2.1 の原則をワークベンチ構造へそのまま適用する。

- **ビューコンポーネントはデバイスを知らない**: `ChatView`, `FileView`, `DiffView`, `TerminalView` 等は `isMobile` を分岐せず、自身のコンテナ幅と CSS（`@container` / Tailwind）だけでレイアウトを調整する。
- **外殻だけが `uiTraits` で分岐する**: `uiTraits.overlayPanels`（`width < 64rem`）の単一境界で `DesktopWorkbench` と `MobileWorkbench` を排他的にマウントする。
- **1 表示 1 PTY の維持**: デスクトップとモバイルの外殻が同時にマウントされることはなく、同一 `(workspace, terminal_id)` に 2 つの `TerminalView` が接続する事態を防ぐ。同一ワークベンチ内で同じ `terminal_id` のタブは重複作成せず既存タブへフォーカスする。
- **モバイルの役割と制約**:
  - モバイルは現行どおり「メイン面 = アクティブな Chat（または新規コンポーザー）」「左スワイプドロワー = Workspaces ナビゲーション」「全画面オーバーレイシート = Files / Changes / Code Search / Terminal や選択した非チャットタブ」に投影する。
  - コード編集（Monaco 編集モード）とペイン分割操作はデスクトップに限定し、モバイルは閲覧・確認・指示・承認の軽快さを優先する。

### 2.4 拡張性（レジストリ分離）

将来の機能追加（Git 履歴、Mission Control、Web Preview、LSP 診断等）でシェル本体を肥大化させないため、UI を次の 3 つのレジストリで疎結合に保つ。

| レジストリ                 | 責務                                                                                                       | 初期登録項目                                                                                                | 将来拡張の例                                     |
| :------------------------- | :--------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------- | :----------------------------------------------- |
| **`PaneViewRegistry`**     | 中央分割ペインに配置できるタブ種別の定義（タイトル・アイコン・シリアライズ・コンポーネント・一意キー規則） | `chat`, `file`, `diff`, `terminal`, `welcome`                                                               | `mission-control`, `web-preview`, `git-history`  |
| **`SidebarPanelRegistry`** | 左右サイドバーにドッキングできるパネル定義（配置可能サイド・アイコン・ショートカット・コンポーネント）     | Left: `workspaces`, `files`, `changes`, `code-search`<br>Right (Phase 3): `review-queue`, `session-details` | `plan-tree`, `diagnostics`, `outline`            |
| **`CommandRegistry`**      | コマンドパレット・キーボードショートカット・コンテキストメニューの単一ソース                               | ナビゲーション、ペイン分割／移動、プリセット切替、タブ操作、新規端末／セッション                            | ツール固有コマンド（Git 操作、LSP アクション等） |

---

## 3. ワークベンチ・アーキテクチャ

### 3.1 画面構造（3 領域モデル）

```text
+------------------------------------------------------------------------------+
| Top Context Bar (WCO対応 / Active Workspace・Branch・Node・Preset切替・Cmd+K) |
+------------+----------------------------------------------------+------------+
| Left       | Center Workbench (任意水平/垂直分割ペインツリー)    | Right      |
| Sidebar    | +------------------------+-----------------------+ | Sidebar    |
| (切替式・   | | [Chat A*] [Chat B]   + | [app.ts] [Diff: foo]  | | (折り畳み・ |
|  折り畳み可)| |                        |                       | |  既定閉)   |
|            | |  Chat Timeline         |  Monaco / Diff View   | |            |
| - Worksp.  | |  & Composer            |  (Inline Comments)    | | - Review   |
| - Files    | |                        +-----------------------+ |   Queue    |
| - Changes  | |                        | [zsh #1] [zsh #2]   + | | - Session  |
| - Search   | |                        |  Terminal (ghostty)   | |   Details  |
+------------+--------------------------+-----------------------+--------------+
```

- **トップコンテキストバーとセッションヘッダー**:
  - 画面全体の上端は Workspace スコープのバー（Workspace / Branch / Node 状態、Preset 切替、コマンドパレット起動、左サイドバートグル）に限定する。右サイドバートグルは Phase 3 で追加する。
  - セッション固有のタイトル・status・usage・archive / fork / resume / kill などの操作は、各 `chat` ペインのコンパクトなヘッダーに置く。複数の Chat ペインがあっても操作対象が曖昧にならない。
  - モバイルではワークスペースバーを Chat ヘッダーのコンテキスト行へ畳み、独立した 2 段目のグローバルバーを作らない。
  - Session details は現行どおりポップオーバーに集約する。
- **左サイドバー（探索・切替の起点）**:
  - 上部に Workspace スイッチャー（Project / Branch / Node、プロジェクト別のワークスペース一覧）、その下にワークスペースパネル切替（`Workspaces` / `Files` / `Changes` / `Code Search`）を置く。グローバル導線（Projects / External / Session Search / Settings）は下部の More メニューへ移す。既存 `/search` は Session Search、新パネルは Code Search として区別する。
  - `Workspaces` パネルは現在のワークスペースのセッションだけを表示する（Active/Archived/All、Agent / Status フィルタ、Fork ネスト、Needs attention、未読・実行中表示）。他ワークスペースは内容を混ぜず、状態だけのコンパクトな一覧（Other workspaces）として分離し、行クリックでワークスペース全体を切り替える。セッションが 0 件の Worktree も一覧に表示し、その Workspace を直接開ける。同じプロジェクトの別マシンは Project 見出しの下に `branch + node` の行として並べ、ローカル専用プロジェクトは `Local` バッジで区別する。
  - 閉じているときは全高のレールを残さず、トップバー左の再表示ボタン（未対応バッジ付き）のみを置く（現行の設計原則を継承）。
- **中央ワークベンチ（対等な作業面）**:
  - ペインツリーは二分木モデルで表現する：
    - `SplitNode`: `{ type: "split", id, direction: "horizontal" | "vertical", ratio: number, first: LayoutNode, second: LayoutNode }`
    - `LeafNode`: `{ type: "leaf", id, tabs: PaneTab[], activeTabId: string | null }`
  - 1 つのペインを空にした（最後のタブを閉じた）場合、兄弟ノードがあれば自動でツリーを折りたたんで昇格させ、ルート単一ペインのみ空状態（クイックアクション付きの `welcome` 画面）を残す。
  - **タブの同一性と重複**: chat は `session_id`、file は絶対パス、terminal は `terminal_id` で Workbench 全体に 1 つだけタブを持つ。既に開いている resource を開いた場合は、そのタブがあるペインへフォーカスする（同じファイルの未保存バッファや同じセッションの Chat を二重に作らない）。
  - **プレビュー／固定タブ**: プレビュータブはペインごとに最大 1 枚。単クリックはアクティブペインのプレビュー枠を置換し、ダブルクリック・編集開始・ピン留めで固定に昇格する。固定タブは Workbench 全体で一意な resource を指す。
  - **Diff タブ**: 単一ファイルの diff は file タブの `view` / `diff` mode として扱い、パスごとに 1 タブを維持する。Session / Worktree / Branch の複数ファイル diff だけを独立した `diff` タブにする。
  - **タブ移動と分割**: タブのドラッグ＆ドロップで「他ペインへの移動」および「ペイン上下左右エッジへのドロップによる新規分割」をサポート。キーボードショートカット（右に分割・下に分割・ペイン間フォーカス移動・ペイン最大化トグル）も同等に提供する。
- **右サイドバー（Phase 3・補助・既定は閉）**:
  - Phase 1 では導入しない。Phase 3 の Review Queue と同時に作り、Session details は Phase 1 では現行のポップオーバーを維持する。
  - 普段は閉じて中央ワークベンチを広く保つ。インラインレビューコメントが溜まったときの **Review Queue** や **Session Details**、将来の **Plan / Subagent パネル** の受け皿とする。
  - 必要に応じて、チャットやツールを右サイドバーではなく中央ペインの分割として開く運用とも競合しないよう、右サイドバーはあくまで「インスペクタ／キュー／補助情報」に徹する。

### 3.2 レイアウトプリセット（Perspectives）

自由分割の柔軟性を保ちつつ日常操作の手間を減らすため、ワンクリックおよびコマンドパレットで切り替えられるプリセットを提供する。

| プリセット          | 構成イメージ                                      | 主な用途                                         |
| :------------------ | :------------------------------------------------ | :----------------------------------------------- |
| **`Agent`（既定）** | 中央 1 ペイン（Chat）または左 Chat + 右プレビュー | 指示・調査・対話中心の作業                       |
| **`Review`**        | 左に大きく Diff / File（65%）、右に Chat（35%）   | エージェント成果物のレビューとインライン修正指示 |
| **`Develop`**       | 左 Chat、右上 File / Diff、右下 Terminal          | 実装・手修正・テスト実行の高速ループ             |
| **`Terminal`**      | 上段 Chat / File、下段にワイドな Terminal 分割    | デバッグ・ビルド確認・複数シェル並行作業         |

- プリセット適用時は、現在その Workspace で開いている既存タブ（Chat / File / Diff / Terminal）を破棄せず、新しいペイン構造へ再配置する。
- プリセットはレイアウト変換に徹し、コンテンツを勝手に開かない。対象スロットに該当するタブが無い場合は、クイックアクション付きの空ペイン（`welcome`）を置く。
- 余ったタブは、同じ種別の直近アクティブペインへ残す。同種のペインが無ければ、現在のペインに残す。タブを破棄しない。
- ユーザー定義のプリセット（Perspectives の保存・名前変更）は Phase 2 以降とする。Phase 1 は固定 4 種。
- ユーザーが手動で分割比率やペインを変更した状態も、そのまま Workspace の最新レイアウトとして自動保存される。

### 3.3 モバイル PWA への投影ルール（`MobileWorkbench`）

`uiTraits.overlayPanels === true`（`< 64rem`）のとき、`WorkbenchStore` の同一状態を以下のように投影する。

- **メイン領域**: アクティブな `chat` タブを全画面表示する（開いている `chat` タブがなければ、その Workspace の最新セッションまたは新規作成コンポーザーを表示）。
- **左スワイプドロワー**: 左サイドバー（`Workspaces` / `Files` / `Changes` / `Code Search` 切替可）。既存の `edge-drawer` ジェスチャーと `overlay stack`（戻るボタンで最上位シートを閉じる挙動）をそのまま維持する。
- **全画面オーバーレイシート**: ヘッダーのクイックアイコン（Files / Changes / Terminal / Code Search）や、チャット内ファイルリンク・サイドバーからのファイル選択時に全画面オーバーレイとして開く。背後のチャットは `inert` にする。
- **ペイン分割・編集の扱い**: モバイルの全画面シートは一時的な表示であり、デスクトップ側で保存されたペイン分割ツリーを変更しない。シートからタブを開く・フォーカスすることはできるが、シートを閉じても保存済みのタブは残る。デスクトップへ戻ったときは元の分割構成・タブ位置がそのまま復元される（端末ローカル保存のため他端末にも影響しない）。
- **閉じる操作**: モバイルで「閉じる」は表示中のシートを閉じる操作とし、タブ自体を削除しない。タブの削除はデスクトップのワークベンチで行う。

### 3.4 Desk デザインシステムの多ペイン拡張

既存の [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §2 のトークンと原則（Bone / Graphite / Moss、1px ヘアライン、色だけに頼らない状態表現、120〜240ms 上限の Motion）を壊さず、多ペイン向けに以下を定義する。

- **ペイン境界とアクティブ焦点**:
  - ペイン間の区切りは `--line` の 1px ヘアライン（ドラッグ用ヒット領域は透過で 6px 確保）。
  - 複数ペイン表示時、フォーカス中のペインはタブバー上端またはアクティブタブの 1px `--signal` ヘアラインと文字ウェイトで静かに識別する（強い枠線や影は使わない）。
- **タブバー密度**:
  - 高さ 32〜36px 程度のコンパクトな 1 行タブバー。ファイル種別／ビューアイコン、短いタイトル、未保存ドット（`--signal`）、閉じるボタン（ホバーまたはアクティブ時表示）、中クリック閉じ、右端に分割ボタン・最大化トグルを配置。
- **トップコンテキストバー**:
  - 現在の Workspace（Project / Worktree ブランチ / Node 状態）、コマンドパレット起動トリガー（`Search or run command… ⌘K`）、レイアウトプリセット切替、左サイドバートグル（右は Phase 3）を最小限の密度で収め、WCO（Window Controls Overlay）とも整合させる。

---

## 4. コア機能仕様

### 4.1 ファイル閲覧・軽量編集エディタ（Monaco + 原子的保存）

[`docs/backlog.md`](../backlog.md) §6 の要件を ADE ワークベンチの `FileView` へ統合する。

- **バックエンド API（`fxg-protocol` / `fxg-node` / `fxg-hub`）**:
  - `POST /api/v1/nodes/:node_id/workspace/fs/write`（ハブ経由で対象ノードへ中継）。
  - 既存の読み取り API と同一の **access root（git toplevel / workspace root）境界検証** を適用し、シンボリックリンク解決後のパス逸脱を拒否する。
  - **楽観ロック**: 読み込み時に返した `content_hash`（SHA-256）を保存リクエストの `expected_content_hash` に渡し、ディスク上の現在ハッシュと不一致なら `REVISION_MISMATCH`（HTTP 409）を返す。
  - **原子的書き込み**: 同一ディレクトリ内の一時ファイルへ書き込み後 `rename` で置換し、途中クラッシュによるファイル破損を防ぐ。既存ファイルの更新に加え、`expected_content_hash: null` で新規作成できる（既存パスなら競合）。削除は対象外。すべての書き込みを監査ログ (`workspace_file_write`) へ記録する。
- **フロントエンド（`FileView`）**:
  - Monaco エディタで直接編集可能（閲覧と編集をシームレスに扱う）。バイナリ・上限超過・削除済みファイルは従来どおり読み取り専用。デスクトップとモバイルで同じ `FileView` を使う。
  - `Cmd/Ctrl+S` で保存、未保存変更はタブに未保存ドットを表示し、タブを閉じる前に確認する。
  - 保存競合（エージェントや外部コマンドが先に書き換えた場合）は、ペイン上部にインラインバナーを出し「ディスクから再読込」「自分の内容で上書き」を選べるようにする（Diff 比較は Phase 3 のレビュー機能と統合する）。
  - 保存成功後、対象 Workspace の `Changes` と `git status` を自動更新する（`WorkbenchStore.fileChangeVersion` を契機に再取得する）。

### 4.2 インラインコードレビュー（Review → Agent ループ）

ADE における「レビュー → 修正依頼」の中核ワークフロー。

- **コメント付与**:
  - `DiffView`（単一ファイル Diff / Session・Worktree・Branch Diff）および `FileView` のガターまたは行範囲ドラッグから「Add review comment」を起動し、対象ファイル・行範囲（`startLine..endLine`）・Diff サイド（`old` / `new`）・対象コード抜粋・コメント本文をインラインカードとして記録する。
- **コメントキュー管理**:
  - 蓄積したコメントは Workspace 単位のローカル状態として保持し、Phase 3 で右サイドバーと同時に導入する **Review Queue** パネル（またはコンポーザー上部のバッジ）から一覧・ジャンプ・編集・削除ができる。
- **エージェントへの一括送信**:
  - 「Send N comments to agent」操作で、選択中（またはアクティブペイン）のチャットセッションへ構造化されたレビュー指示（ファイルパス・行番号・該当コード・各指摘内容）を一括投入する。
  - 即時送信だけでなく「コンポーザーへ下書きとして挿入して追加入力してから送信」も選べるようにし、既存のコンポーザー下書き機構と自然に接続する。

### 4.3 コマンドパレット（ターミナル優先のキー割当）

キーボードだけで ADE 全体を自在に操るための統一パレット。

- **キーの所有権**: ターミナルにフォーカスがある間はシェル入力を優先する。ADE が奪うのは `Cmd`（macOS）または `Ctrl+Shift`（Windows / Linux）を含む組み合わせだけとし、`Ctrl+W` / `Ctrl+T` / `Ctrl+N` は ADE の既定キーにしない。
- **既定キー**: コマンドパレットは `Cmd/Ctrl+Shift+P`（`Cmd/Ctrl+K` も可）、クイックオープンは `Cmd/Ctrl+P`（`Cmd/Ctrl+Shift+O` も可）。ターミナルにフォーカスがある間は plain な `Ctrl/Cmd` を端末へ残し、Shift 付きの形だけを受け付ける。
- **クイックオープン（`Cmd+P` / `Ctrl+Shift+O`）**:
  - 対象: 現在 Workspace のファイル（既存 `GET .../workspace/fs/search`）。`Enter` でアクティブペインに固定タブとして開く。開いているタブ・全 Project / Worktree・セッションの横断検索と、`Cmd/Ctrl+Enter` の分割オープンは Phase 3 以降。
- **コマンド実行（`Cmd+K` / `Ctrl+Shift+P`、またはパレット内で `>` 入力）**:
  - `CommandRegistry` から全アクションを検索して実行。Phase 2 ではペイン分割・最大化・結合、レイアウトプリセット、新規ターミナル / セッション、サイドバーパネル切替、クイックオープンを登録する。
  - MRU 表示、`>` プレフィックス、テーマ切替、サイドバー開閉は Phase 3 以降。
- ブラウザが予約するショートカットはパレットの既定キーにせず、トップバー・コンテキストメニュー・パレット内の項目からも実行できるようにする。

### 4.4 ワークスペース全文検索（ripgrep 相当のコード検索）

- **バックエンド API（`fxg-protocol` / `fxg-node` / `fxg-hub`）**:
  - `GET /api/v1/nodes/:node_id/workspace/fs/grep`（リテラル文字列・大文字小文字区別・件数上限）。正規表現 / glob フィルタは後続。
  - 単一バイナリ原則（Windows / Linux 両対応、外部 `rg` バイナリ非依存）を守るため、ノード側では Rust の **`ignore` + `grep-searcher` + `grep-regex`** クレート（ripgrep のコアライブラリ）を用いて実装する。
  - `.gitignore` と隠しファイル既定除外、バイナリ自動スキップ、アクセス境界（workspace root）厳守、ノード RPC のタイムアウト・最大ヒット数 / ファイル数上限を備え、巨大なリポジトリでもノードを圧迫しない。明示的なキャンセルは後続。
- **フロントエンド（左サイドバー `Code Search` パネル）**:
  - 入力デバウンス付き検索、ファイルごとのグループ表示、一致行の表示。前後のコンテキスト行と折りたたみは後続。
  - 結果行クリックで中央ペインの `FileView` 該当行へジャンプ＆強調（プレビュー／固定タブ規則に従う）。
  - なお、既存の `/search`（ハブ SQLite FTS5 による**会話履歴の横断検索**）とは役割が異なるため、UI ラベル上も「Code Search（Workspace 内）」と「Session Search（全会話横断）」を明確に区別する。

### 4.5 AI ネイティブ双方向連携

1. **コンポーザー `@` メンション**:
   - コンポーザーで `@` を入力すると、ポップオーバーに「現在の選択範囲（`@selection`）」「開いているタブのファイル」「ワークスペース内ファイル（`fs/search`）」を候補表示する。
   - 選択すると入力欄にチップ（または相対パス＋行範囲参照 `@src/foo.rs#L12-L34`）として挿入し、エージェントが正確な箇所を参照できるようにする。
2. **ターミナル → エージェント送信**:
   - `TerminalView` 上でテキストを選択した際のフローティングアクション（またはツールバーの「Send to Agent」ボタン）により、選択テキストや直近出力をコードブロック＋実行元 workspace/terminal 情報付きでアクティブセッションのコンポーザーへ送る。
   - 将来的にエージェント端末管理（[`docs/backlog.md`](../backlog.md) §7）と連携し、非ゼロ終了コードのコマンド出力をワンクリックで送れるようにする。
3. **Follow モード（エージェント編集追従）**:
   - ワークベンチ単位のトグル（トップバー／コマンドパレットから切替、既定 OFF またはプリセット連動）。
   - ON の間、アクティブセッションが `ToolCall` 等でファイル編集・Diff を生成したタイミングで、対象ファイルを**現在のチャットとは別のペイン**（なければ自動分割、既存ペインがあればそのプレビュータブ枠）へ Diff または View で自動表示する。
   - ユーザーが明示的にピン留めしたタブや未保存編集中のタブは決して上書きしない。

---

## 5. 段階的実装計画（Phased Rollout）

一度に全機能を作り替えず、各フェーズ単体で動作・テスト・マージ可能な単位に分割する。移行時は旧コードを残さず DRY に置き換える。

### Phase 1a: ワークベンチ基盤 & 単一ペイン Shell（UI 中心）

- **目的**: Workspace 中心の `WorkbenchStore` と `/workspaces/...` ルートを導入し、まず Chat を 1 ペインとして動かす。既存の Files / Changes / Terminal ドックは残し、機能を止めずに土台だけを置き換える。
- **主な作業**:
  - `WorkbenchStore`（単一 Leaf から開始、分割ツリーの型・タブ移動・`localStorage` 永続化・Workspace 切替）とユニットテスト。
  - `PaneViewRegistry` / `SidebarPanelRegistry` の導入（`chat`, `welcome` を先行登録）。
  - `/workspaces/[node_id]/[base64url(path)]` の追加と、`/sessions/[id]` からの Workspace 解決。
  - 左サイドバーに Workspaces パネル（bindings + sessions のマージ）とパネル切替・グローバルナビを実装。
  - `DesktopWorkbench` と `MobileWorkbench` の外殻実装（`uiTraits.overlayPanels` 境界、1 表示 1 PTY の回帰テスト）。
  - `chat` ペイン用のコンパクトヘッダー（タイトル / status / usage / 操作）への `SessionHeader` 分割。Session details は現行ポップオーバーを維持。
- **完了条件**: デスクトップとモバイルで Workspace を開き、Chat タブを表示・切替でき、Workspace 切替で状態が独立復元されること。既存の Files / Changes / Terminal ドックとモバイルのテストがすべて維持されること。

### Phase 1b: 自由分割ペイン & ツール移行

- **目的**: Chat 以外のビューをペインに移し、自由分割・プリセット・モバイル投影を完成させる。
- **主な作業**:
  - ペイン二分木の分割 / 結合 / リサイズ / 最大化、タブのドラッグ＆ドロップ（ペイン間移動・エッジドロップでの新規分割）、キーボード操作。
  - タブ同一性（chat = `session_id`、file = path、terminal = `terminal_id`）の Workbench 全体 dedupe、ペイン単位プレビュー、単一ファイル diff の mode 化。
  - `PaneViewRegistry` に `file`, `diff`, `terminal` を登録し、Files / Changes / Terminal を `PaneView` へ移行。
  - レイアウトプリセット（`Agent` / `Review` / `Develop` / `Terminal`）の再配置ロジック。空スロットはクイックアクション、余りは同種の直近ペインへ。
  - `MobileWorkbench` の全画面シート投影（保存ツリーを変更しない一時表示）。
  - Desk トークンの多ペイン対応（ペイン境界・アクティブ焦点・コンパクトタブバー）。
  - 旧 `DockRail` / `DockSplitPane` / `DockSurface` の撤去。
- **完了条件**: デスクトップで Chat / File / Diff / Terminal を自由に分割・タブ切替・プリセット切替でき、Worktree 切替で状態が独立復元され、モバイル PWA の既存体験とテストがすべて維持されること。旧ドックのコードパスが残っていないこと。

### Phase 1c: 仕上げ・回帰確認

- **目的**: Phase 1 の操作感と品質を整え、Phase 2 の編集・検索・パレットに進める状態にする。
- **主な作業**:
  - ペインのフォーカス表現、タブバー密度、空ペインの `welcome`、未保存ドットなど Desk の詳細調整。
  - キーボードショートカットの整理（ターミナル優先、ペイン移動、プリセット切替、タブ操作）。
  - `localStorage` のバージョン・上限・削除済み Workspace の剪定、復元失敗時のフォールバック。
  - デスクトップ / モバイルの回帰テスト、スクリーンリーダー・キーボード操作の確認。
- **完了条件**: 日常の Chat / Diff / Terminal 操作がキーボードとポインタの両方で完結し、リロード・Workspace 切替・モバイル復帰で状態が壊れないこと。

### Phase 2: 開発コアツール整備（編集・コード全文検索・コマンドパレット）

**実装済み（2026-12-03）**。変更履歴は
[`docs/changelog/2026-12/2026-12-03-workspace-edit-and-grep.md`](../changelog/2026-12/2026-12-03-workspace-edit-and-grep.md)
を参照する。

- **目的**: 閲覧専用ツールから「編集・検索・キーボード操作が完結する開発環境」へ引き上げる。
- **主な作業**:
  - Rust (`fxg-protocol` / `fxg-node` / `fxg-hub`): `fs/write`（楽観ロック・原子的保存・監査ログ・ハブ中継）と `fs/grep`（`ignore` + `grep-searcher`・境界検証・上限制御）の実装と `mise run types` 同期。
  - UI: `FileView` の Monaco 編集・保存・未保存保護・競合解決バナー。
  - UI: 左サイドバー `Code Search` パネルと該当行ジャンプ。
  - UI: `CommandRegistry` と統一コマンドパレット（`Cmd+K` / `Cmd/Ctrl+Shift+P`、クイックオープンは `Cmd/Ctrl+P` / `Ctrl+Shift+O`）。
- **完了条件**: ブラウザ内でコード検索 → ジャンプ → 軽い手修正 → 保存 → Changes 更新までが一貫してキーボード主導で行えること。

### Phase 3: AI ネイティブ連携ループ

- **目的**: チャットと開発ツールを双方向に接続し、ADE 固有の体験を完成させる。
- **主な作業**:
  - `DiffView` / `FileView` のインラインコードレビュー（行選択コメント・右サイドバー `Review Queue`・エージェント一括送信）。
  - コンポーザー `@` メンション（`@selection`・開いているタブ・ファイルパス補完）。
  - `TerminalView` からの選択テキスト／出力 → エージェント送信アクション。
  - Follow モード（エージェント編集イベントに連動した隣ペイン自動追従）。
- **完了条件**: 「エージェントに実装させる → Follow モードで経過を眺め → Diff に複数コメントを付けて一括修正依頼 → 端末でテスト失敗したらワンクリックで原因調査依頼」のサイクルが 1 画面で完結すること。

---

## 6. 将来ロードマップ（構想・拡張予定案）

Phase 1〜3 で確立するレジストリ基盤の上に、今後のニーズに応じて段階的に追加できるよう計画として保持する項目。

1. **Git ワークフロー強化**
   - ハンク単位の stage / unstage / discard、ファイル単位の discard、コミット履歴・グラフ閲覧（`GitHistoryView`）、任意ブランチ／Worktree 間の Diff 比較。
2. **Mission Control（マルチノード・マルチ Worktree 並列監視）**
   - 複数ノード・複数 Worktree で同時稼働する全エージェントの状態（実行中・承認待ち・入力待ち・レビュー待ち Diff 件数・エラー）をカード／ボード形式で俯瞰し、その場で承認や該当 Workspace へのジャンプができるトップレベルビュー（`PaneViewRegistry` に `mission-control` として追加）。
3. **Live Web Preview（ハブ経由ポートプロキシ）**
   - ノード（ローカル PC / VPS / 一時 VM）上で起動している dev server（例: `localhost:5173`）を、ハブ経由の認証付き HTTP/WS プロキシで中継し、ADE 内の `WebPreviewView` ペインに埋め込み表示する。
   - **前提となるセキュリティ検討**: 公開対象ポートの明示許可、Cookie/Origin 隔離（同一オリジン XSS を防ぐためのサブドメインまたは sandboxed iframe 設計）、ハブ認証の貫通防止。
4. **エージェント Plan / Subagent 構造化パネル**
   - ACP の `Plan` や `SubagentUpdated` イベントをチャット本文から抽出し、右サイドバー（`plan-tree`）または専用ペインにタスク進捗・サブエージェント実行ツリーとして常時表示する。
5. **高機能エディタ・LSP プラグイン拡張**
   - 将来的にローカル IDE に近い編集支援が必要になった場合、ノード側でプロジェクトの言語サーバー（`rust-analyzer` / `typescript-language-server` 等）をラップする JSON-RPC ブリッジを提供し、`FileView`（Monaco）へ定義ジャンプ・ホバー型情報・補完、およびサイドバーへの `Diagnostics` パネルをプラグイン的に接続する。

---

## 7. リスクと着手順の検討事項

決定済みの項目は決定として記し、未確定のリスクだけを残す。

1. **`/workspaces/[node_id]/[base64url(path)]` のキー設計（決定）**:
   - URL は `/workspaces/[node_id]/[base64url(canonical local_path)]` とする。UTF-8 のパスを URL-safe Base64（padding なし）で 1 セグメントにし、デコード結果を bindings / sessions の `local_path` と完全一致で照合する。
   - `project_id` はキーに含めない（Git remote や path link の変更で変わるため）。localStorage のキーは従来どおり `node_id + NUL + local_path` とし、URL とは独立に保つ。
   - 解決できないパスは自動作成せず `workspace not found` とする。
2. **多ペイン時のレンダリング負荷（Monaco / `ghostty-web`）**:
   - 複数の Monaco インスタンスや PTY Canvas が同時マウントされた状態でドラッグリサイズするとフレーム落ちしやすい。スプリット境界ドラッグ中は `ResizeObserver` の通知を間引き（またはドロップ確定時に `fit()`）、非アクティブタブは PTY のみ `hidden` 維持・Monaco モデルは軽量保持とする設計を徹底する。
3. **キーボードショートカットの衝突回避（決定）**:
   - ターミナルフォーカス時はシェル入力を優先し、ADE が捕捉するのは `Cmd`（macOS）または `Ctrl+Shift`（Windows / Linux）を含む組み合わせだけとする。`Ctrl+W` / `Ctrl+T` / `Ctrl+N` は ADE の既定キーにしない。
   - コマンドパレットは `Cmd+K` / `Ctrl+Shift+P`、クイックオープンは `Cmd+P` / `Ctrl+Shift+O`。ターミナル以外では `Cmd/Ctrl+K` もパレットとして受け付ける。
   - ブラウザが予約するショートカットは既定キーにせず、トップバー・コンテキストメニュー・パレット内の項目からも実行できるようにする。
4. **ノードオフライン・一時 VM 終了時の振る舞い**:
   - ノードがオフラインでも Session 履歴や Session Diff は閲覧可能である一方、`fs/write` / `fs/grep` / `Terminal` はノード接続を要する。オフライン時はワークベンチ状態を破壊せず、対象ペインに明快なオフライン状態と復旧導線を表示する。
