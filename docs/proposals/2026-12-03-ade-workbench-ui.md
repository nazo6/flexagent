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
  - [`docs/proposals/2026-12-04-project-rooted-navigation.md`](./2026-12-04-project-rooted-navigation.md)

> **更新（2026-12-16）**: 実装後の変更を反映した。URL と一覧の主単位は
> [Project をルートにした画面・URL 構成とマシン横断一覧](./2026-12-04-project-rooted-navigation.md)
> で Project ルートへ移り、旧 `/workspaces/...` と `/sessions/[id]` は互換リダイレクトなしで
> 撤去された。サイドバーは `Project` / `All projects` タブ + プロジェクトメニュー + 1 行の
> ワークスペースピッカーへ再編され、Files / Changes / Code Search はアクティブな
> ワークスペースのツールとしてサイドバー本文を切り替える。独立したトップの
> ワークスペースバーは置かず、デスクトップでは最上段タブバーとサイドバーのメニューへ統合した。
> 新規セッションはダイアログではなく Workspace の一時的なドラフトビュー（`?new=1`）で開き、
> Workbench のタブ・保存レイアウト・プリセットには含めない。Chat タブも File / Diff と同様に
> プレビュータブとして開き、ダブルクリックまたはピン留めで固定できる。未保存ファイルバッファは
> `WorkbenchStore` のメモリ上に保持して保存・ペイン移動で失わない。現在の仕様は
> [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §3.1 / §3.2 を正とし、本書の古い URL・
> サイドバー・ヘッダー・新規セッションに関する記述はこれらで読み替える。

---

## 0. 結論（エグゼクティブサマリー）

現行の「左: セッション一覧 / 中央: チャット / 右: 固定 3 ツールの Workspace Dock」から、**Workspace（`node_id + canonical local_path`）を基本単位とした柔軟な ADE（Agent Development Environment）ワークベンチ**へ進化させる。

1. **位置づけと拡張性**:
   - 日常開発の 8〜9 割（指示・並列進行・Diff レビュー・軽い手修正・テスト確認）を単一ウィンドウのブラウザ／PWA で完結させる。大規模な手書き編集は既存 IDE と棲み分ける。
   - 一方で、ビュー・サイドバーパネル・コマンドをレジストリ抽象に分離し、将来的に高機能エディタ（LSP 連携等）や新ツールが必要になった際にシェルを書き換えずに差し込める構造にする。
2. **Workspace 中心 & 1 ウィンドウ完結**:
   - 作業の基本単位を Session から **Workspace（Node + Worktree）** へ引き上げる。1 つの Workspace が自身のペイン分割構成・タブ群・ファイル・ターミナルを保持する。
   - 複数プロジェクト／Worktree を並行しても OS ウィンドウを増やさず、左サイドバー（またはクイック切替）から単一ウィンドウ内でワークベンチ状態を瞬時に切り替える。
   - 新規セッションはダイアログや永続タブではなく、現在の Workspace の中央領域に開く一時的なドラフトビュー（`?new=1`）として扱う。保存済みレイアウトは変更せず、閉じると元のレイアウトへ戻る。
3. **自由分割ペインツリー + プリセット + 折り畳み式左サイドバー（右は Phase 3）**:
   - 中央領域は水平・垂直の任意分割が可能なペインツリー（各ペインがタブグループを持つ）とし、**Chat / File / Diff / Terminal を対等なタブ**として自由に配置・並べ替えできる。
   - よく使う配置をワンクリックで呼び出せる **レイアウトプリセット（Perspectives）** を備える。
   - 外周は **左サイドバー** に整理する。左サイドバーは Project / All projects のセッション一覧を持ち、Files / Changes / Code Search はアクティブな Workspace のツールとしてサイドバー本文を切り替える。右サイドバーは Phase 1 では作らず、Phase 3 の Review Queue と同時に導入する。
4. **デスクトップとモバイルの単一実装（Shell 投影）**:
   - 各ビューコンポーネントに `isMobile` 分岐を持たせず、同一の `WorkbenchStore` を外殻（`DesktopWorkbench` vs `MobileWorkbench`）で投影する。
   - モバイル PWA は現行の「チャット主体 + スワイプドロワー + 全画面オーバーレイシート」の体験を維持しつつ、機能コードを二重化しない。
5. **AI ネイティブ双方向連携**:
   - **インラインコードレビュー**（Diff / File 上の行選択→コメント集約→一括指示）、**コンポーザー `@` メンション**、**ターミナル出力→エージェント送信**、**Follow モード（エージェント編集の自動追従）** をコア体験として組み込む。
6. **Desk デザインシステムの継承**:
   - 既存の Bone / Graphite / Moss パレット（light / dark）、1px ヘアライン、落ち着いた低ノイズなトーンをそのまま多ペイン ADE へ拡張する。

### 0.1 実装前の決定事項（2026-12-03、2026-12-16 時点の実装を反映）

| 項目             | 決定（現在の実装）                                                                                                                                                                                                                                                                                                                                                                                                          |
| :--------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Workspace の URL | `/projects/[project_key]/workspaces/[node_id]/[base64url(canonical local_path)]`。`project_key` は `base64url(project_id)` で、文脈としてのみ使う。Workspace は `(node_id, local_path)` で解決し、古い `project_key` は現在の Project URL へ `replaceState` する。旧 `/workspaces/...` と `/sessions/[id]` は撤去済み。端末ローカルの保存キーは `node_id + NUL + local_path`。                                              |
| Workspace 一覧   | 左サイドバーのワークスペースピッカーは Project bindings と読み込み済みセッションをマージし、ゼロセッションの Worktree も表示する。Project Home の集計・最新セッション・node online・Needs attention は `GET /api/v1/projects/{project_id}/overview` を正とする。削除はノードがオンラインで binding が無い場合だけ反映する。                                                                                                 |
| 左サイドバー     | 上部 1 行はプロジェクトメニュー + `Project` / `All projects` タブ。Project は選択プロジェクトの全ワークスペース・全ノードのセッションを横断表示し、All projects はグローバルなセッション一覧。ワークスペースピッカーと `Only` フィルタを置く。Files / Changes / Code Search はワークスペースツールとしてサイドバー本文を切り替える。グローバル導線は下部 More メニュー。既存 `/search` は Session Search として区別する。   |
| ヘッダー         | 独立したトップのワークスペースバーは置かず、デスクトップでは最上段のタブバー（左端にサイドバー再表示・コンパクトスイッチャー、右端にプリセット・コマンドパレット・新規セッション）とサイドバーのプロジェクト / ワークスペースメニューへ統合する。各 Chat ペインはコンパクトヘッダー。Session details は現行のポップオーバーを維持する。モバイルはチャット外のみ 1 行のコンパクトバー。右サイドバーは Phase 1 では作らない。 |
| タブ             | Workbench 全体で resource（chat = `session_id` / file = path / terminal = `terminal_id`）を dedupe。プレビューはペイン単位で最大 1 枚、chat / file / diff はプレビュー可能でダブルクリック・ピン留めにより固定、terminal は常に固定。未保存バッファは resource ごとに 1 つ。未保存バッファを持つプレビュータブは次のプレビューオープンで置き換えない。                                                                      |
| Diff             | 単一ファイル diff は file タブの `view` / `diff` mode。複数ファイル diff だけ独立した `diff` タブにする。                                                                                                                                                                                                                                                                                                                   |
| プリセット       | 既存タブの再配置のみ。空スロットはクイックアクション付きの空ペイン、余りは同種の直近ペインへ。ユーザー定義プリセットは未実装（将来）。                                                                                                                                                                                                                                                                                      |
| モバイル         | 全画面シートは一時表示。保存済みの分割ツリーを変更せず、閉じてもタブは残す。新規セッションのドラフトビューも一時オーバーレイとして開き、保存ツリーを変更しない。                                                                                                                                                                                                                                                            |
| Phase 1          | 1a（基盤・単一ペイン・Chat）/ 1b（分割・プリセット・全 view 移行・旧 dock 撤去）/ 1c（仕上げ）に分割し、すべて完了。Phase 2 も完了。Phase 3（AI ネイティブ連携）は未着手。                                                                                                                                                                                                                                                  |
| キーボード       | ターミナル優先。パレットは `Cmd+K` / `Cmd/Ctrl+Shift+P`、クイックオープンは `Cmd/Ctrl+P` / `Ctrl+Shift+O`。`Ctrl+W/T/N` は ADE の既定キーにしない。                                                                                                                                                                                                                                                                         |

---

## 1. 背景と現行 UI の課題

> この節は提案時点（2026-12-03）の背景を残したもの。下記 1〜4 は Phase 1・2 の実装で解消済みで、現在の UI 仕様は [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §3.2 と本書 §3 を参照する。

提案時点の UI（[`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md)）では、Workspace Dock と Workspace スコープ PTY によってすでに次の重要な土台ができている。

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
- **Workspace キー**: `project_id` は Git remote の変更や `project_path_links` の付け替えで変わるため、Workspace の同一性・保存キーには含めない。URL は Project 文脈を先頭に持つ `/projects/[project_key]/workspaces/[node_id]/[base64url(canonical local_path)]` だが、Workspace の解決は `(node_id, local_path)` で行い、`project_key` が古ければ現在の Project URL へ `replaceState` する。端末ローカルの保存キーは従来どおり `node_id + NUL + local_path` とする。
- **ワークベンチ状態の所有**: 各 Workspace が独立したワークベンチ状態（ペイン分割ツリー、各ペインのタブ列、アクティブペイン、プレビュータブ位置、直近のプリセット）を持つ。
- **ウィンドウを増やさない**: 複数プロジェクトや複数 Worktree を並行稼働させるときも、単一のブラウザタブ／PWA ウィンドウ内で左サイドバーやコマンドパレットから Workspace を切り替える。切り替え時は旧 Workspace の状態を退避し、新 Workspace の状態を復元する。
- **セッションとワークスペースの関係**: セッションは Workspace 内で動く「対等なビュー（`chat` タブ）」の 1 つになる。同一 Workspace 内で複数セッションを別タブ・別ペインに同時に開くこともできる。

### 2.2 状態永続化と URL ルーティング契約

- **端末ローカル永続化（`localStorage`）**:
  - ペイン分割ツリー、分割比率、タブ一覧（メタデータのみ）、アクティブペイン、最大化ペイン、直近のプリセットは **端末ローカル** に Workspace 単位で保存する。左サイドバーの開閉状態は端末ローカルの別キーに保存し、右サイドバーは Phase 3 で追加する。
  - 選択中の左サイドバーパネル（`workspaces` = セッション一覧 / `files` / `changes` / `code-search`）は **端末全体の状態** として保存し、Workspace 切替でセッション一覧からワークスペースツールへ勝手に切り替わらないようにする。サイドバーの `Project` / `All projects` スコープ、選択プロジェクト、アーカイブ切替、Fork ネストも端末ローカルの別キーに保存する。
  - 理由: ワイドモニターのデスクトップ、ノート PC、スマートフォンでは最適な分割構成が根本的に異なるため、ハブ同期すると他端末のレイアウトを壊す。
  - ファイル本文の未保存バッファは `WorkbenchStore` のメモリ上に resource ごとに 1 つ保持し、保存中やペイン移動・プリセット適用で失わない。`localStorage` へは保存せず、タブを閉じる・ワークスペースを移る・ページを離れるときに確認する。スクロール位置も保存しない。
  - 保存件数は直近 N 件の Workspace（現在は 20 件）に上限を設ける。削除済み Worktree のエントリは、対象ノードがオンラインで、読み込み済みの Project bindings に該当パスが存在しないと確認できた場合だけ破棄する。ノードがオフライン、または Project 一覧が未読込のときは消さない。
- **Workspace 一覧**:
  - 左サイドバーのワークスペースピッカーとワークスペース一覧は、`GET /api/v1/projects` の `bindings` と読み込み済みのセッションをマージして作る。セッションが 0 件の Worktree も一覧に含め、その Workspace を直接開けるようにする。
  - binding が消えてもセッションが参照している `local_path` は、そのセッションを開くために残す（ノード側の `validate_terminal_path` と同じ扱い）。
  - Project Home の Workspace 集計・最新セッション・node online・Needs attention は、ハブの読み取り専用 API `GET /api/v1/projects/{project_id}/overview` を正とする（Phase 2 で実装済み）。サイドバーのワークスペース一覧は引き続き bindings + 読み込み済みセッションの軽量マージを使う。
- **URL ルーティング（Project ルート）**:
  - 正規の Workspace URL は `/projects/[project_key]/workspaces/[node_id]/[path_key]` とする。`project_key` は `base64url(UTF-8(project_id))`、`path_key` は `base64url(UTF-8(canonical local_path))`、`node_id` は `encodeURIComponent` で表現し、Windows のドライブレター / UNC / 日本語パスをそのまま扱えるようにする。
  - `project_key` は文脈であり、Workspace の解決には使わない。`(node_id, local_path)` を bindings / セッションの `local_path` と照合し、URL の Project が現在の Project と異なる場合は `workspaceRoute(currentProjectId, ...)` へ `replaceState` する（`?session=` / `?seq=` は保持）。
  - 旧 `/workspaces/...` と `/sessions/[id]` は互換リダイレクトなしで撤去した。Web Push 通知・検索結果・監査ログ・Fork 元リンクなどセッション ID だけを持つ導線は、読み込み済みセッションまたは `GET /api/v1/sessions/:id` から Workspace URL を解決して `?session=` を付ける。`?seq=` は該当イベント、`?new=1` は新規セッションのドラフトビューを開く。
  - `/` は起動パラメータ付きディープリンクの入口として扱い、対象 Workspace のドラフトビュー（解決できなければ `/new`）へ `replace` 遷移し、パラメータが無ければ `/projects` へ `replace` する。`/new` は Workspace を特定できない新規セッション起動用のドラフトビューホストで、サイドバーは維持し、作成後は対象セッションの Workspace URL へ置き換える。
  - `/projects/[project_key]` は Project Home としてマシン × Workstream のマトリクス、横断セッション、Needs attention を表示する。`/projects`, `/external`, `/search`, `/settings/...` も維持し、`/search` は引き続き FTS5 全文検索（Session Search）としてワークスペース内の Code Search と区別する。
  - Workspace ルートを開いたときは保存済みレイアウトを復元し、Chat タブが無ければ `welcome` を表示する。復元だけでは URL を書き換えない。解決できない Workspace は自動作成せず `workspace not found` と Project への導線を表示する。

### 2.3 単一実装のレスポンシブ不変条件（Shell Projection）

[`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §2.1 の原則をワークベンチ構造へそのまま適用する。

- **ビューコンポーネントはデバイスを知らない**: `ChatView`, `FileView`, `DiffView`, `TerminalView` 等は `isMobile` を分岐せず、自身のコンテナ幅と CSS（`@container` / Tailwind）だけでレイアウトを調整する。
- **外殻だけが `uiTraits` で分岐する**: `uiTraits.overlayPanels`（`width < 64rem`）の単一境界で `DesktopWorkbench` と `MobileWorkbench` を排他的にマウントする。
- **1 表示 1 PTY の維持**: デスクトップとモバイルの外殻が同時にマウントされることはなく、同一 `(workspace, terminal_id)` に 2 つの `TerminalView` が接続する事態を防ぐ。同一ワークベンチ内で同じ `terminal_id` のタブは重複作成せず既存タブへフォーカスする。
- **モバイルの役割と制約**:
  - モバイルは現行どおり「メイン面 = アクティブな Chat（または新規コンポーザー）」「左スワイプドロワー = Project / All projects のセッション一覧とワークスペースツール」「全画面オーバーレイシート = Files / Changes / Code Search / Terminal や選択した非チャットタブ」に投影する。
  - コード編集（Monaco 編集モード）とペイン分割操作はデスクトップに限定し、モバイルは閲覧・確認・指示・承認の軽快さを優先する。
- **新規セッションのドラフトビュー**: デスクトップとモバイルのどちらでも、`?new=1` に基づく一時的なビューを中央領域に重ねて表示する。ペインツリー・保存レイアウト・プリセットには追加せず、開いている間は背後のワークベンチを `inert` にし、閉じると元のレイアウトへ戻る。

### 2.4 拡張性（レジストリ分離）

将来の機能追加（Git 履歴、Mission Control、Web Preview、LSP 診断等）でシェル本体を肥大化させないため、UI を次の 3 つのレジストリで疎結合に保つ。

| レジストリ                 | 責務                                                                                                   | 初期登録項目                                                                                                          | 将来拡張の例                                     |
| :------------------------- | :----------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------- |
| **`PaneViewRegistry`**     | 中央分割ペインに配置できるタブ種別とプレビュー可否の定義（キー規則・描画は各 view / store が担当）     | `chat`, `file`, `diff`, `terminal`, `welcome`（chat / file / diff が preview 可）                                     | `mission-control`, `web-preview`, `git-history`  |
| **`SidebarPanelRegistry`** | 左右サイドバーにドッキングできるパネルの定義（配置可能サイドと提供フェーズ）                           | Left (Phase 1): `workspaces`, `files`, `changes`, `code-search`<br>Right (Phase 3): `review-queue`, `session-details` | `plan-tree`, `diagnostics`, `outline`            |
| **`CommandRegistry`**      | コマンドパレット・キーボードショートカット・コンテキストメニューの単一ソース（owner ごとに登録・解除） | ナビゲーション、ペイン分割／移動、プリセット切替、タブ操作、新規端末／セッション                                      | ツール固有コマンド（Git 操作、LSP アクション等） |

- `SidebarPanelRegistry` の左 `workspaces` はセッション一覧への復帰を指し、`files` / `changes` / `code-search` はアクティブな Workspace のツールとしてサイドバー本文を切り替える。Project / All projects のグローバルなセッション一覧はサイドバー本体が担う。

---

## 3. ワークベンチ・アーキテクチャ

### 3.1 画面構造（3 領域モデル）

```text
+------------------------------------------------------------------------------+
| Top Tab Bar (WCO対応: 左=サイドバー開閉・コンパクト切替 / 右=プリセット・Cmd+K・新規) |
+----------------+-------------------------------------------------------------+
| Left Sidebar   | Center Workbench (任意水平/垂直分割ペインツリー)             |
| (切替・折畳可) | +--------------------------+------------------------------+ |
| [Project|All]  | | [Chat A*] [Chat B] [file]| [app.ts] [Diff]               | |
| プロジェクト   | |                          |                              | |
| メニュー       | | Chat Timeline & Composer | Monaco / Diff View            | |
| ワークスペース | |                          +------------------------------+ | |
| ピッカー       | |                          | [zsh #1] [zsh #2]            | | |
| Sessions 一覧  | |                          | Terminal (ghostty)           | | |
| (or ツールパネル) | +--------------------------+------------------------------+ |
| More / 接続    |                                                             |
+----------------+-------------------------------------------------------------+
```

右サイドバーは Phase 3 で追加する（Phase 1・2 では作らない）。

- **デスクトップの最上段タブバーとセッションヘッダー**:
  - 画面全体の上端に独立したワークスペースバーは置かない。デスクトップではワークベンチ最上段のタブバー左端にサイドバー再表示ボタンとコンパクトな Workspace スイッチャー、右端にプリセット切替・コマンドパレット・新規セッションを統合する。Workspace / Project の文脈はサイドバーのプロジェクトメニューとワークスペースピッカーへ寄せる。右サイドバートグルは Phase 3 で追加する。
  - セッション固有のタイトル・status・usage・archive / fork / resume / kill などの操作は、各 `chat` ペインのコンパクトなヘッダーに置く。複数の Chat ペインがあっても操作対象が曖昧にならない。
  - モバイルではチャット表示中に独立した 2 段目のグローバルバーを作らず chat ヘッダーのコンテキスト行へ畳み、チャット外では 1 行のコンパクトバーを表示する。
  - Session details は現行どおりポップオーバーに集約する。
- **左サイドバー（セッションのスコープ切替 & ワークスペースツール）**:
  - 上部 1 行にプロジェクトメニューと `Project` / `All projects` タブを置き、検索・フィルタ・新規セッション・ワークスペースツールを次段、ワークスペースピッカーと `Only` フィルタをその次の 1 行に置く。プロジェクトメニューはサイドバーのスコープだけを変え、Project Home はそのメニューの `Project overview` から明示的に開く。
  - `Project` タブは選択プロジェクト配下の全ワークスペース・全ノードのセッションを横断表示する（検索、Node / Agent / Status フィルタ、`Active` / `Archived` / `All`、Fork ネスト、Workspace バッジ、Needs you → Running → Sessions セクション）。`All projects` タブは全プロジェクト横断のセッション一覧で、サーバー検索とプロジェクトチップ、グローバルカーソルを持つ。
  - ワークスペースピッカーは現在の `branch @ node` と状態ドットを 1 行で表示し、メニューに選択プロジェクトの全ワークスペースを状態・セッション数付きで並べる。行クリックでその Workspace URL へ遷移し、`New session here` と `Manage worktrees` も置く。`Only` は現在のワークスペースに属するセッションだけに絞る。
  - Workspace を切り替えるのは実行面（ペイン構成・タブ・ファイル・ターミナル・Diff・PTY）だけで、Project タブのセッション一覧のスコープは切り替えない。Project 切替・Project Home 表示もワークベンチを切り替えない。
  - Workspace ツール（Files / Changes / Code Search）はワークスペースローカルのパネルで、選択中はサイドバー本体をパネルに切り替え、上部に「Sessions へ戻る + ワークスペースピッカー + 3 ツールの切替」を置く。選択状態は端末全体の workbench 状態として保存し、Workspace 切替で Sessions に戻らないようにする。
  - グローバル導線（Projects / External / Session search / Settings）は下部の More メニューへ移す。Problems / 接続先 / サイドバーを畳む操作は同じフッターに置く。閉じているときは全高のレールを残さず、再表示ボタンだけを残す。既存 `/search` は Session Search、Code Search はワークスペース内検索として区別する。
  - 承認 Inbox は持たず、`SessionSummary.status` と端末ローカルの既読状態から Needs you を導出する。プロジェクト行のバッジは `ProjectSummary` の running / waiting / error 集計を正とする。未読・既読は端末ローカルで同期せず、承認・質問への回答は該当セッションのチャット内インラインカードで行う。
- **中央ワークベンチ（対等な作業面）**:
  - ペインツリーは二分木モデルで表現する：
    - `SplitNode`: `{ type: "split", id, direction: "horizontal" | "vertical", ratio: number, first: LayoutNode, second: LayoutNode }`
    - `LeafNode`: `{ type: "leaf", id, tabs: PaneTab[], activeTabId: string | null }`
  - 1 つのペインを空にした（最後のタブを閉じた）場合、兄弟ノードがあれば自動でツリーを折りたたんで昇格させ、ルート単一ペインのみ空状態（クイックアクション付きの `welcome` 画面）を残す。
  - **新規セッションのドラフトビュー**: ダイアログではなく Workspace の中央領域に開く一時的なビュー。Workspace URL の `?new=1` で表し、ペインツリー・保存レイアウト・プリセットには追加しない。開いている間は背後のワークベンチを `inert` にし、閉じると元のレイアウトへ戻る。入力内容は Composer Drafts に残る。ワークスペースを特定できない起動は `/new` にフォールバックする。
  - **タブの同一性と重複**: chat は `session_id`、file は絶対パス、terminal は `terminal_id` で Workbench 全体に 1 つだけタブを持つ。既に開いている resource を開いた場合は、そのタブがあるペインへフォーカスする（同じファイルの未保存バッファや同じセッションの Chat を二重に作らない）。
  - **プレビュー／固定タブ**: プレビュータブはペインごとに最大 1 枚。chat / file / diff はプレビューとして開くことができ、次のプレビューオープンで同じペインの既存プレビューを置き換える。ダブルクリック・ピン留めで固定に昇格し、固定タブは Workbench 全体で一意な resource を指す。未保存バッファを持つプレビュータブは置き換えず固定に昇格する。terminal は常に固定タブとして扱う。
  - **Diff タブ**: 単一ファイルの diff は file タブの `view` / `diff` mode として扱い、パスごとに 1 タブを維持する。Session / Worktree / Branch の複数ファイル diff だけを独立した `diff` タブにする。
  - **タブ移動と分割**: タブのドラッグ＆ドロップで「他ペインへの移動」および「ペイン上下左右エッジへのドロップによる新規分割」をサポート。キーボードショートカット（右に分割・下に分割・ペイン間フォーカス移動・ペイン最大化トグル）も同等に提供する。
- **右サイドバー（Phase 3・補助・既定は閉）**:
  - Phase 1・2 では導入しない。Phase 3 の Review Queue と同時に作り、Session details は現在もポップオーバーを維持する。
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
- ユーザー定義のプリセット（Perspectives の保存・名前変更）は未実装（将来）。Phase 1 は固定 4 種。
- ユーザーが手動で分割比率やペインを変更した状態も、そのまま Workspace の最新レイアウトとして自動保存される。

### 3.3 モバイル PWA への投影ルール（`MobileWorkbench`）

`uiTraits.overlayPanels === true`（`< 64rem`）のとき、`WorkbenchStore` の同一状態を以下のように投影する。

- **メイン領域**: アクティブな `chat` タブを全画面表示する（開いている `chat` タブがなければ、その Workspace の最新セッションまたは新規作成コンポーザーを表示）。
- **左スワイプドロワー**: 左サイドバー（Project / All projects のセッション一覧と Files / Changes / Code Search のワークスペースツール切替）。既存の `edge-drawer` ジェスチャーと `overlay stack`（戻るボタンで最上位シートを閉じる挙動）をそのまま維持する。
- **全画面オーバーレイシート**: ヘッダーのクイックアイコン（Files / Changes / Terminal / Code Search）や、チャット内ファイルリンク・サイドバーからのファイル選択時に全画面オーバーレイとして開く。背後のチャットは `inert` にする。
- **ペイン分割・編集の扱い**: モバイルの全画面シートは一時的な表示であり、デスクトップ側で保存されたペイン分割ツリーを変更しない。シートからタブを開く・フォーカスすることはできるが、シートを閉じても保存済みのタブは残る。デスクトップへ戻ったときは元の分割構成・タブ位置がそのまま復元される（端末ローカル保存のため他端末にも影響しない）。
- **新規セッション**: ドラフトビューはメイン領域を覆う一時的なオーバーレイとして開き、保存済みの分割ツリーを変更しない。開くときにツールシートを閉じ、閉じると元の表示へ戻る。
- **閉じる操作**: モバイルで「閉じる」は表示中のシートを閉じる操作とし、タブ自体を削除しない。タブの削除はデスクトップのワークベンチで行う。

### 3.4 Desk デザインシステムの多ペイン拡張

既存の [`docs/07-web-ui-and-pwa.md`](../07-web-ui-and-pwa.md) §2 のトークンと原則（Bone / Graphite / Moss、1px ヘアライン、色だけに頼らない状態表現、120〜240ms 上限の Motion）を壊さず、多ペイン向けに以下を定義する。

- **ペイン境界とアクティブ焦点**:
  - ペイン間の区切りは `--line` の 1px ヘアライン（ドラッグ用ヒット領域は透過で 6px 確保）。
  - 複数ペイン表示時、フォーカス中のペインはタブバー上端またはアクティブタブの 1px `--signal` ヘアラインと文字ウェイトで静かに識別する（強い枠線や影は使わない）。
- **タブバー密度**:
  - 高さ 32〜36px 程度のコンパクトな 1 行タブバー。ファイル種別／ビューアイコン、短いタイトル、プレビュータブはイタリックと小さなドット、未保存ドット（`--signal`）、閉じるボタン（ホバーまたはアクティブ時表示）、中クリック閉じ、右端に分割ボタン・最大化トグルを配置。
- **最上段タブバー**:
  - 独立したトップコンテキストバーを置かず、デスクトップではワークベンチ最上段のタブバー左端にサイドバー再表示・コンパクトな Workspace スイッチャー、右端にプリセット切替・コマンドパレット起動（`Search or run command… ⌘K`）・新規セッションを最小限の密度で収めて WCO（Window Controls Overlay）と整合させる。Workspace / Project の文脈はサイドバーのプロジェクトメニューとワークスペースピッカーが担う。

---

## 4. コア機能仕様

### 4.1 ファイル閲覧・軽量編集エディタ（Monaco + 原子的保存）

**実装済み（Phase 2、追補 2026-12-11）**。[`docs/backlog.md`](../backlog.md) §6 の要件を ADE ワークベンチの `FileView` へ統合する。

- **バックエンド API（`fxg-protocol` / `fxg-node` / `fxg-hub`）**:
  - `POST /api/v1/nodes/:node_id/workspace/fs/write`（ハブ経由で対象ノードへ中継）。
  - 既存の読み取り API と同一の **access root（git toplevel / workspace root）境界検証** を適用し、シンボリックリンク解決後のパス逸脱を拒否する。
  - **楽観ロック**: 読み込み時に返した `content_hash`（SHA-256）を保存リクエストの `expected_content_hash` に渡し、ディスク上の現在ハッシュと不一致なら `REVISION_MISMATCH`（HTTP 409）を返す。ノード内の書き込みは直列化し、rename 直前にも期待状態を再検証する。検証サイズには上限を設ける。
  - **原子的書き込み**: 同一ディレクトリ内の一時ファイル（`0600`）へ書き込み後 `rename` で置換し、途中クラッシュによるファイル破損を防ぐ。既存ファイルの更新に加え、`expected_content_hash: null` で新規作成できる（既存パスなら競合）。削除は対象外。すべての書き込みを監査ログ (`workspace_file_write`) へ記録する。
- **フロントエンド（`FileView`）**:
  - Monaco エディタで直接編集可能（閲覧と編集をシームレスに扱う）。バイナリ・上限超過・削除済みファイルは従来どおり読み取り専用。デスクトップとモバイルで同じ `FileView` を使う。
  - `Cmd/Ctrl+S` で保存、未保存変更はタブに未保存ドットを表示し、タブを閉じる前に確認する。未保存バッファは `WorkbenchStore` のメモリ上にファイルパスごとに 1 つ保持し、保存中・ペイン移動・プリセット適用で失わない（`localStorage` には保存しない）。
  - 保存競合（エージェントや外部コマンドが先に書き換えた場合）は、ペイン上部にインラインバナーを出し「ディスクから再読込」「自分の内容で上書き」を選べるようにする（Diff 比較は Phase 3 のレビュー機能と統合する）。
  - 保存成功後、対象 Workspace の `Changes` と `git status` を自動更新する（`WorkbenchStore.fileChangeVersion` を契機に再取得する）。

### 4.2 インラインコードレビュー（Review → Agent ループ）

**未着手（Phase 3）**。以下は設計仕様。ADE における「レビュー → 修正依頼」の中核ワークフロー。

- **コメント付与**:
  - `DiffView`（単一ファイル Diff / Session・Worktree・Branch Diff）および `FileView` のガターまたは行範囲ドラッグから「Add review comment」を起動し、対象ファイル・行範囲（`startLine..endLine`）・Diff サイド（`old` / `new`）・対象コード抜粋・コメント本文をインラインカードとして記録する。
- **コメントキュー管理**:
  - 蓄積したコメントは Workspace 単位のローカル状態として保持し、Phase 3 で右サイドバーと同時に導入する **Review Queue** パネル（またはコンポーザー上部のバッジ）から一覧・ジャンプ・編集・削除ができる。
- **エージェントへの一括送信**:
  - 「Send N comments to agent」操作で、選択中（またはアクティブペイン）のチャットセッションへ構造化されたレビュー指示（ファイルパス・行番号・該当コード・各指摘内容）を一括投入する。
  - 即時送信だけでなく「コンポーザーへ下書きとして挿入して追加入力してから送信」も選べるようにし、既存のコンポーザー下書き機構と自然に接続する。

### 4.3 コマンドパレット（ターミナル優先のキー割当）

**基本実装済み（Phase 2）**。MRU 表示などの拡張は未着手（Phase 3 以降）。キーボードだけで ADE 全体を自在に操るための統一パレット。

- **キーの所有権**: ターミナルにフォーカスがある間はシェル入力を優先する。ADE が奪うのは `Cmd`（macOS）または `Ctrl+Shift`（Windows / Linux）を含む組み合わせだけとし、`Ctrl+W` / `Ctrl+T` / `Ctrl+N` は ADE の既定キーにしない。
- **既定キー**: コマンドパレットは `Cmd/Ctrl+Shift+P`（`Cmd/Ctrl+K` も可）、クイックオープンは `Cmd/Ctrl+P`（`Ctrl+Shift+O` も可）。ターミナルにフォーカスがある間は plain な `Ctrl/Cmd` を端末へ残し、Shift 付きの形だけを受け付ける。
- **クイックオープン（`Cmd+P` / `Ctrl+Shift+O`）**:
  - 対象: 現在 Workspace のファイル（既存 `GET .../workspace/fs/search`）。`Enter` でアクティブペインに固定タブとして開く。開いているタブ・全 Project / Worktree・セッションの横断検索と、`Cmd/Ctrl+Enter` の分割オープンは Phase 3 以降。
- **コマンド実行（`Cmd+K` / `Ctrl+Shift+P`、またはパレット内で `>` 入力）**:
  - `CommandRegistry` から全アクションを検索して実行。Phase 2 で実装したコマンドはペイン分割・最大化・結合、レイアウトプリセット、新規ターミナル / セッション、サイドバーパネル切替、クイックオープン。
  - MRU 表示、`>` プレフィックス、テーマ切替、サイドバー開閉は Phase 3 以降。
- ブラウザが予約するショートカットはパレットの既定キーにせず、トップバー・コンテキストメニュー・パレット内の項目からも実行できるようにする。

### 4.4 ワークスペース全文検索（ripgrep 相当のコード検索）

**実装済み（Phase 2、追補 2026-12-11）**。

- **バックエンド API（`fxg-protocol` / `fxg-node` / `fxg-hub`）**:
  - `GET /api/v1/nodes/:node_id/workspace/fs/grep`（リテラル文字列・大文字小文字区別・件数上限）。正規表現 / glob フィルタは後続。
  - 単一バイナリ原則（Windows / Linux 両対応、外部 `rg` バイナリ非依存）を守るため、ノード側では Rust の **`ignore` + `grep-searcher` + `grep-regex`** クレート（ripgrep のコアライブラリ）を用いて実装する。探索は blocking thread で実行し、ノードのランタイムを塞がない。
  - `.gitignore` に従い `.git` を除外し、隠しファイルは検索対象にする（quick open と同様）。バイナリ自動スキップ、アクセス境界（workspace root）厳守、ノード RPC のタイムアウト・最大ヒット数 / 実検索ファイル数上限を備え、巨大なリポジトリでもノードを圧迫しない。明示的なキャンセルは後続。
- **フロントエンド（左サイドバーの Workspace ツール `Code Search` パネル）**:
  - 入力デバウンス付き検索、ファイルごとのグループ表示、一致行の表示。前後のコンテキスト行と折りたたみは後続。
  - 結果行クリックで中央ペインの `FileView` 該当行へジャンプ＆強調（プレビュー／固定タブ規則に従う）。
  - なお、既存の `/search`（ハブ SQLite FTS5 による**会話履歴の横断検索**）とは役割が異なるため、UI ラベル上も「Code Search（Workspace 内）」と「Session Search（全会話横断）」を明確に区別する。

### 4.5 AI ネイティブ双方向連携

**未着手（Phase 3）**。以下は設計仕様。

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

### Phase 1a: ワークベンチ基盤 & 単一ペイン Shell（UI 中心） — 実装済み

- **目的**: Workspace 中心の `WorkbenchStore` と Workspace ルートを導入し、まず Chat を 1 ペインとして動かす。既存の Files / Changes / Terminal ドックは残し、機能を止めずに土台だけを置き換える。
- **主な作業**:
  - `WorkbenchStore`（単一 Leaf から開始、分割ツリーの型・タブ移動・`localStorage` 永続化・Workspace 切替）とユニットテスト。
  - `PaneViewRegistry` / `SidebarPanelRegistry` の導入（`chat`, `welcome` を先行登録）。
  - Workspace ルートの追加と、セッション ID からの Workspace 解決（当時は `/workspaces/...` と `/sessions/[id]`。その後 project-rooted で `/projects/[project_key]/workspaces/...` に移行し旧ルートは撤去）。
  - 左サイドバーにワークスペース一覧（bindings + sessions のマージ）とパネル切替・グローバルナビを実装（サイドバーはその後 Project / All projects 中心へ再編）。
  - `DesktopWorkbench` と `MobileWorkbench` の外殻実装（`uiTraits.overlayPanels` 境界、1 表示 1 PTY の回帰テスト）。
  - `chat` ペイン用のコンパクトヘッダー（タイトル / status / usage / 操作）への `SessionHeader` 分割。Session details は現行ポップオーバーを維持。
- **完了条件**: デスクトップとモバイルで Workspace を開き、Chat タブを表示・切替でき、Workspace 切替で状態が独立復元されること。既存の Files / Changes / Terminal ドックとモバイルのテストがすべて維持されること。

### Phase 1b: 自由分割ペイン & ツール移行 — 実装済み

- **目的**: Chat 以外のビューをペインに移し、自由分割・プリセット・モバイル投影を完成させる。
- **主な作業**:
  - ペイン二分木の分割 / 結合 / リサイズ / 最大化、タブのドラッグ＆ドロップ（ペイン間移動・エッジドロップでの新規分割）、キーボード操作。
  - タブ同一性（chat = `session_id`、file = path、terminal = `terminal_id`）の Workbench 全体 dedupe、ペイン単位プレビュー、単一ファイル diff の mode 化。
  - `PaneViewRegistry` に `file`, `diff`, `terminal` を登録し、Files / Changes / Terminal を `PaneView` へ移行。
  - レイアウトプリセット（`Agent` / `Review` / `Develop` / `Terminal`）の再配置ロジック。空スロットはクイックアクション、余りは同種の直近ペインへ。
  - `MobileWorkbench` の全画面シート投影（保存ツリーを変更しない一時表示）。
  - Desk トークンの多ペイン対応（ペイン境界・アクティブ焦点・コンパクトタブバー）。
  - 旧 `DockRail` / `DockSplitPane` / `DockSurface` の撤去（`ui/src/lib/dock/registry.ts` はモバイルヘッダーの Files / Changes / Terminal ランチャー定義として残る）。
- **完了条件**: デスクトップで Chat / File / Diff / Terminal を自由に分割・タブ切替・プリセット切替でき、Worktree 切替で状態が独立復元され、モバイル PWA の既存体験とテストがすべて維持されること。旧ドックの UI コンポーネントが残っていないこと。

### Phase 1c: 仕上げ・回帰確認 — 実装済み

- **目的**: Phase 1 の操作感と品質を整え、Phase 2 の編集・検索・パレットに進める状態にする。
- **主な作業**:
  - ペインのフォーカス表現、タブバー密度、空ペインの `welcome`、未保存ドットなど Desk の詳細調整。
  - キーボードショートカットの整理（ターミナル優先、ペイン移動、プリセット切替、タブ操作）。
  - `localStorage` のバージョン・上限・削除済み Workspace の剪定、復元失敗時のフォールバック。
  - デスクトップ / モバイルの回帰テスト、スクリーンリーダー・キーボード操作の確認。
- **完了条件**: 日常の Chat / Diff / Terminal 操作がキーボードとポインタの両方で完結し、リロード・Workspace 切替・モバイル復帰で状態が壊れないこと。

#### Phase 1 完了後の主な更新（2026-12-04〜16）

- **Project ルート URL / Project Home**（2026-12-04）: URL は `/projects/[project_key]/workspaces/[node_id]/[path_key]` に移行し、旧 URL は撤去。Project Home と overview API、`ProjectSummary` の集計を追加（詳細は [project-rooted proposal](./2026-12-04-project-rooted-navigation.md)）。
- **サイドバー再編**（2026-12-16）: `Project` / `All projects` の 2 タブ + プロジェクトメニュー + 1 行のワークスペースピッカーへ変更。Project 選択はサイドバーのスコープだけを変え、Project Home は `Project overview` から開く。ワークスペースツール（Files / Changes / Code Search）はサイドバー本文を切り替える。
- **Chat タブのプレビュー / ピン留め**（2026-12-16）: chat も file / diff と同様にプレビュータブとして開き、ダブルクリックまたはピン留めで固定する。未保存バッファを持つプレビューは置き換えない。
- **新規セッションのドラフトビュー**（2026-12-16）: New session ダイアログを廃止し、Workspace URL の `?new=1` で表す一時的な中央領域ビューへ置換。`/new` はワークスペースを特定できない起動のフォールバック先で、`/` は起動パラメータ付きディープリンクの入口になった。
- **安定性・アクセシビリティ修正**（2026-12-11）: 未保存ファイルバッファの保存中・ペイン移動保持、`fs/write` の直列化と rename 直前再検証、`fs/grep` の blocking 実行、Diff 読み込みガード、コマンドパレット / サイドバーのアクセシビリティ改善。

### Phase 2: 開発コアツール整備（編集・コード全文検索・コマンドパレット）

**実装済み（2026-12-03、追補 2026-12-11）**。変更履歴は
[`docs/changelog/2026-12/2026-12-03-workspace-edit-and-grep.md`](../changelog/2026-12/2026-12-03-workspace-edit-and-grep.md)
を参照する。追補では `fs/write` の直列化・rename 直前再検証と `fs/grep` の blocking 実行・隠しファイル検索、
未保存バッファの保存・ペイン移動保持を反映した。

- **目的**: 閲覧専用ツールから「編集・検索・キーボード操作が完結する開発環境」へ引き上げる。
- **主な作業**:
  - Rust (`fxg-protocol` / `fxg-node` / `fxg-hub`): `fs/write`（楽観ロック・原子的保存・監査ログ・ハブ中継）と `fs/grep`（`ignore` + `grep-searcher`・境界検証・上限制御）の実装と `mise run types` 同期。
  - UI: `FileView` の Monaco 編集・保存・未保存保護・競合解決バナー。
  - UI: Workspace ツール `Code Search` パネルと該当行ジャンプ。
  - UI: `CommandRegistry` と統一コマンドパレット（`Cmd+K` / `Cmd/Ctrl+Shift+P`、クイックオープンは `Cmd/Ctrl+P` / `Ctrl+Shift+O`）。
- **完了条件**: ブラウザ内でコード検索 → ジャンプ → 軽い手修正 → 保存 → Changes 更新までが一貫してキーボード主導で行えること。

### Phase 3: AI ネイティブ連携ループ — 未着手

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

1. **Workspace URL とキー設計（決定・Project ルートへ改訂）**:
   - 正規 URL は `/projects/[project_key]/workspaces/[node_id]/[path_key]` とする。`project_key` は `base64url(UTF-8(project_id))`、`path_key` は `base64url(UTF-8(canonical local_path))`、`node_id` は `encodeURIComponent` で 1 セグメントにエンコードする。
   - `project_key` は文脈として扱い、Workspace の解決は `(node_id, local_path)` を bindings / sessions と照合して行う。URL の Project が古い場合は現在の Project URL へ `replaceState` する。`localStorage` のキーは従来どおり `node_id + NUL + local_path` とし、URL とは独立に保つ。
   - 旧 `/workspaces/...` と `/sessions/[id]` は互換リダイレクトなしで撤去した。解決できないパスは自動作成せず `workspace not found` と Project への導線を表示する。
2. **多ペイン時のレンダリング負荷（Monaco / `ghostty-web`）**:
   - 複数の Monaco インスタンスや PTY Canvas が同時マウントされた状態でドラッグリサイズするとフレーム落ちしやすい。スプリット境界ドラッグ中は `ResizeObserver` の通知を間引き（またはドロップ確定時に `fit()`）、非アクティブタブは PTY のみ `hidden` 維持・Monaco モデルは軽量保持とする設計を徹底する。
3. **キーボードショートカットの衝突回避（決定）**:
   - ターミナルフォーカス時はシェル入力を優先し、ADE が捕捉するのは `Cmd`（macOS）または `Ctrl+Shift`（Windows / Linux）を含む組み合わせだけとする。`Ctrl+W` / `Ctrl+T` / `Ctrl+N` は ADE の既定キーにしない。
   - コマンドパレットは `Cmd+K` / `Ctrl+Shift+P`、クイックオープンは `Cmd+P` / `Ctrl+Shift+O`。ターミナル以外では `Cmd/Ctrl+K` もパレットとして受け付ける。
   - ブラウザが予約するショートカットは既定キーにせず、トップバー・コンテキストメニュー・パレット内の項目からも実行できるようにする。
4. **ノードオフライン・一時 VM 終了時の振る舞い**:
   - ノードがオフラインでも Session 履歴や Session Diff は閲覧可能である一方、`fs/write` / `fs/grep` / `Terminal` はノード接続を要する。オフライン時はワークベンチ状態を破壊せず、対象ペインに明快なオフライン状態と復旧導線を表示する。
5. **未保存ファイルバッファとプレビュー置換（決定）**:
   - 未保存バッファは `WorkbenchStore` のメモリ上にファイルパスごとに 1 つ保持し、保存中やペイン移動・プリセット適用で失わない。`localStorage` には保存せず、タブを閉じる・ワークスペースを移る・ページを離れるときは確認する。
   - 未保存バッファを持つプレビュータブは次のプレビューオープンで置き換えず、固定タブへ昇格する。未保存の本文は保存時点のスナップショットを基準に管理し、保存中に追加入力した内容を巻き戻さない。
