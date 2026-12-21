# 07. Web UI / Android PWA (`ui/`) 設計

PC ブラウザと Android スマートフォン（ホーム画面追加 PWA）の両方を、ハブが配信する単一のレスポンシブ SPA で提供します。ノードは Web UI を配信しません。

---

## 1. フロントエンド技術スタック & 状態管理

- **フレームワーク & ルーティング**: SvelteKit (`Svelte 5` Runes + `@sveltejs/adapter-static` による SPA モード) + Vite + TypeScript
- **パッケージマネージャ & タスクランナー**: `pnpm` + `mise`（`mise.toml` による `specta` 型生成 → UI ビルド → Cargo ビルドの一貫管理）
- **Lint / Format / Test**: `ESLint` / `oxfmt` / `svelte-check` / `Vitest` (+ `happy-dom`)
- **スタイリング & コンポーネント**: Tailwind CSS v4 (`@tailwindcss/vite`) + `shadcn-svelte` (`bits-ui` + モバイルシート用 `vaul-svelte`) + `@lucide/svelte`
- **型安全性**: Rust の `fxg-protocol` から `specta` で自動生成された型定義 (`ui/src/lib/generated/bindings.ts`) をインポートする。
- **状態管理 & 同期**:
  - Svelte 5 Runes (`$state`, `$derived`) を用いた `*.svelte.ts` クラスベースの WebSocket 差分同期ストア。
  - ハブの `cursor` を保存し、再接続時に `Subscribe { since_cursor }` で差分再開する。DB 再作成・リセット時はカーソルの巻き戻りを検知してタイムラインを破棄し、0 から全量を再同期する。
  - イベントは `event_id` / `(session_id, node_seq)` で upsert し、`LiveStreamDelta` と永続イベントを `message_id` でマージする。
- **Runes のリアクティブ境界 (`Map` / `Set`)**:
  - `$state` が深く Proxy 化するのは plain object と配列だけのため、時間とともに書き換わるコレクション（`messageDeltas` / `thoughtDeltas` / `toolProgress` / `terminalDeltas` / `pendingPrompts` 等）は `svelte/reactivity` の `SvelteMap` / `SvelteSet` を使うか、更新のたびに値ごと再代入する（`ui/src/lib/sync/timeline-reactivity.test.svelte.ts` で回帰防止）。
- **`$effect` の使い分け**:
  - `$effect` は DOM・タイマー・ネットワーク・`localStorage` など外部系への副作用に限定する。
  - prop をローカル state に写す、既定値を選ぶ、URL パラメータを反映するといった「値から値を作る」処理は `$derived` と明示的な上書き状態で表す。effect で「適用済みフラグ」を立てる初期化も行わない。
  - effect が読んだ state を同じ effect で書かない。避けられない場合は `untrack` で読み取り依存を切る。ストアのアクション（`setActiveSession` など）は内部で `untrack` し、呼び出し元の effect に意図しない依存を作らない。
  - ESLint の `svelte/prefer-writable-derived` が「`$state` + 単一代入の `$effect`」を検出する。prop のリセットやストアへのミラーのようにルールで表せない形は、上の原則とレビューで防ぐ（lint は [`docs/development.md`](development.md) を参照）。
- **非同期リクエストの latest-wins**:
  - 再トリガーされ得る読み込み（検索、対象ノード・Agent・section の切替、diff スコープ、一覧更新）は `LatestRequest` で世代を持ち、古い応答を捨てる。表示用の `loading` boolean を新要求のガードに使わない。
  - 保存中に追加編集が来た下書きは、送信時のスナップショットと応答時のローカル状態を比較して新しい本文・タイトル・添付を保持し、draft ごとに保存を直列化する（`composer-drafts.ts`）。
- **テーマ追従のコードハイライト**:
  - Shiki / Monaco の light / dark は OS の `prefers-color-scheme` ではなくアプリの解決済みテーマ（`theme.isDark`）から選び、テーマ切替時に再描画する。
- **UI 文言・色・ブレークポイントの単一ソース**:
  - 静的文言は `messages/en.json` + `m.*`（paraglide）のみを使う。ソースに UI 文言を直書きしない。
  - 色は `app.css` のセマンティックトークン経由で指定する。ターミナル固定パレット・ブランド SVG・CSS mask の `#000` など限定された例外のみ許可する。
  - ビューポート幅・ポインタの分岐は `ui-traits.svelte.ts` / `media.svelte.ts` / `pointer.ts` / `viewport.ts` に閉じ込め、コンポーネント内で `window.innerWidth` / `window.matchMedia` を直接読まない。
  - `ui/src/lib/architecture.test.ts` と ESLint が上記の再混入を検出する。

---

## 2. Desk デザインシステムとテーマ

配色を「デザインの一部」ではなく「差し替え可能なテーマ」として分離し、レイアウト・タイポグラフィ・角丸・コンポーネント構造を固定したままパレットを切り替えられる **Desk デザインシステム** を採用しています（正: `ui/src/app.css`）。

- **3 層トークン構成**:
  1. **Design constants**: type scale（11px 大文字ラベル / 12px メタデータ / 13px UI / 14px 本文）、spacing、radius（pill = full / control = 8px / surface = 12px / dialog = 14px）、border（1px ヘアライン主体）、layout、motion。
  2. **Semantic roles**: `--canvas` / `--surface` / `--sidebar-bg` / `--ink` / `--muted-ink` / `--line` / `--chip` / `--signal`（フォーカスリングやアクセント用）/ `--selection`（選択行の面）/ `--ok` / `--warn` / `--danger`。
  3. **shadcn mapping**: `--background` / `--card` / `--border` / `--ring` / `--primary` 等を semantic role へ写像。
- **プリセット**: **Bone**（暖色ニュートラル + 琥珀、既定）、**Graphite**（冷色ニュートラル + コバルト）、**Moss**（緑寄りニュートラル + モス）の 3 種（各 light / dark）。端末ごとの `localStorage["fxg:palette"]` に保存し、サーバーへは同期しない。
- **表示規則**: 機械的文字列（branch / path / ID / model / 時刻）のみ mono フォント。ステータスは色だけでなくラベル・アイコンを併記する。ターミナルと Shiki コードテーマは可読性優先で固定テーマを維持する。
- **選択・状態の表現**: 選択行は `--selection` の面・1px の signal ヘアライン・文字ウェイトで示す（色だけに頼らない）。`--signal-soft` はアイコンチップや `mark` 用の淡い tint であり、選択面には使わない（明色パレットでは `--sidebar-bg` とほぼ同明度になり判別できない）。要対応はインラインのステータスアイコンとピル、カードや折りたたみは 1px の全面ボーダーで示す。左端のアクセントバーは使わない。選択中の項目は `aria-current="page"` を持つ。
- **Motion**: 状態変化は 120ms（hover / press）/ 160ms（開閉・状態クロスフェード）/ 240ms（強調）を上限とし、`transform` と `opacity` を優先する。高さアニメは折りたたみパネルだけに限定し、履歴の初期描画・セッション切替・ページング・スクロールは動かさない。新着メッセージの入場とサイドバーの並べ替えは、ライブな変化に限って動かす。実行中スイープは `running` の間だけ、承認リングはカードがライブで現れたときの一度だけ、ロゴ描画は起動後の初回ホーム表示で一度だけ再生する（ルート遷移では繰り返さない。ロゴを明示的に操作したときだけリプレイできる）。`prefers-reduced-motion` を尊重し、Browser > Appearance の `Motion: System / Full / Reduced`（`localStorage["fxg:motion"]`）で端末ごとに上書きできる。Reduced は装飾的なループと移動を止めるが、実行中を示すスピナーは残す。ターミナル / Monaco は対象外。
- **モバイル密度**: 本文・コントロール・リスト行の大きさはデスクトップと同じ密度を保つ。`pointer: coarse` で変えるのは入力欄の 16px（iOS のフォーカスズーム回避）だけにし、UI 全体を拡大しない。

### 2.1 レスポンシブ分岐の置き場所

PC ブラウザと PWA を単一 SPA で提供するため、レイアウトの分岐は「何を変えるか」で置き場所を固定します。画面コンポーネントごとに `isMobile` を判定しないことが不変条件です。

- **見た目（余白・密度・表示/非表示）**: Tailwind の `lg:` / `max-lg:` と `pointer: coarse` の CSS だけで表す。JS 分岐にしない。
- **構造（何をどこにマウントするか）**: `AppShell` が `uiTraits.overlayNav` で chrome だけを切り替え、ページ本文は単一の `<main>` に残す（再マウントさせない）。ワークベンチも `WorkbenchTabContent`（中身）と `DesktopWorkbench` / `MobileWorkbench`（外枠）に分け、`mobile` boolean を渡さない。PTY のようにマウント自体が副作用を持つものだけが JS 分岐の対象。
- **操作モデル（ドロワー / シート / ジェスチャー）**: 能力名の trait（`overlayNav` / `overlayPanels` / `sheetPickers`）で選び、プリミティブ（`AppShell`、`ResponsivePicker`、`Workbench*`）の内側に閉じ込める。`FilesPanel` / `ChangesPanel` はサイドバー幅でも全画面シート幅でも同じツリー・一覧を使う。ドロワーのドラッグ判定は `edge-drawer.ts` の純関数と `edge-drawer.svelte.ts` の controller に分離する。
- **状態（開閉・折りたたみ）**: 描画に使う値は trait との論理積で派生させる。モードが変わったときのフラグ正規化は `AppShell` の 1 箇所だけ。
- **ブレークポイントの正**: `ui/src/lib/ui-traits.svelte.ts`。`64rem` は Tailwind の `lg` と一致させ、JS 側は `(width < 64rem)` の完全な補集合を使う。画面やヘッダーで `window.innerWidth` / `matchMedia` を直接読まない（Diff エディタの切替も `uiTraits.richDiff` を使う）。
- **テスト環境の解決**: Svelte 5 のリアクティビティ（`$effect` / `flushSync`）をブラウザモードで動かすため、`ui/vitest.config.ts` の `resolve.conditions` に `"browser"` を含める。

---

## 3. URL ルーティングと主要画面構成

### 3.1 URL ルーティング契約

| パス                                                      | 用途                                                                                                                                                                                                              |
| :-------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/`                                                       | セッション作成のディープリンク入口。起動パラメータを読んで対象 Workspace のドラフトビュー（解決できなければ `/new`）へ `replace` 遷移し、パラメータが無ければ `/projects` へ `replace` する（単独画面は持たない） |
| `/new`                                                    | Workspace を特定できない新規セッション起動用のドラフトビューのホスト。サイドバーは維持し、作成後は対象セッションの Workspace URL へ `replace` 遷移する                                                            |
| `/projects`                                               | 論理プロジェクト一覧。Project → Machine → Workspace の階層で binding と Worktree を統合表示し、Worktree の追加・prune・削除を行う。各カードから Project Home へ                                                   |
| `/projects/[project_key]`                                 | Project Home。マシン × Workstream のマトリクス、横断セッション、Needs attention                                                                                                                                   |
| `/external`                                               | エージェント側の既存セッション一覧と取り込み                                                                                                                                                                      |
| `/search`                                                 | FTS5 全文検索（3 文字以上または LIKE フォールバック、`?seq=` で該当イベントへ）                                                                                                                                   |
| `/projects/[project_key]/workspaces/[node_id]/[path_key]` | 正規の Workspace ワークベンチ。`?session=` で対象 chat タブ、`?seq=` で該当イベントを開き、`?new=1` で新規セッションのドラフトビューを開く（保存済みのペイン構成を復元。復元だけでは URL を書き換えない）         |
| `/settings/hub/[tab]`                                     | Hub スコープ設定（`general`, `process`, `tokens`, `plugins`, `audit`）                                                                                                                                            |
| `/plugins/[plugin_id]`                                    | ハブにインストールされ有効なプラグインの UI パネル（サンドボックス iframe）。                                                                                                                                     |
| `/settings/nodes/[node_id]/[tab]`                         | Node スコープ設定（`general`, `process`, `pairing`, `agents`, `audit`）                                                                                                                                           |
| `/settings/browser/[tab]`                                 | Browser スコープ設定（`appearance`, `notifications`）                                                                                                                                                             |

`project_key` と `path_key` は Base64url の 1 セグメント、`node_id` は `encodeURIComponent` で表現する。Project の同一性変更で URL の project セグメントが古くなった場合は、Workspace を `(node_id, local_path)` で解決し、現在の Project URL へ `replaceState` する。旧 `/sessions/[id]` と `/workspaces/...` は互換リダイレクトなしで撤去している。

Settings 画面の中間パス（`/settings`, `/settings/hub`, `/settings/nodes`, `/settings/nodes/[node_id]`, `/settings/browser`）のみデフォルト先へ `replace: true` で補完リダイレクトし、タブ・スコープ切替は通常のブラウザ履歴に積む。利用不可なスコープやオフラインノードは画面内に案内を表示する。

### 3.2 主要画面仕様

1. **サイドバー（セッションのスコープ切替 & ワークスペースツール）**:
   - サイドバー上部の固定領域は「プロジェクトメニュー + `Project` / `All projects` タブ」の 1 行だけにし、縦の表示領域をセッション一覧へ優先配分する。検索・フィルタ・新規セッション・ワークスペースツールは次段、ワークスペース選択と `Only` フィルタはその次の 1 行に置く。
   - **プロジェクトメニュー** はプロジェクト一覧（マシン数・ワークスペース数・セッション数・running / 要対応バッジ付き）と `Project overview`（`/projects/[project_key]`）・`Manage projects`（`/projects`）を持つ。行クリックは**サイドバーのスコープを変えるだけ**でメインのワークベンチや URL を遷移させない。メインのワークスペースが属するプロジェクトが変わったときはスコープを追従する。Project Home はプロジェクトメニューの `Project overview` から明示的に開く。
   - **Project タブ** は選択プロジェクト配下の全ワークスペース・全ノードのセッションを横断表示する。行には `branch（不明時はフォルダ名）@ ノード名` の Workspace バッジを常時付け、セッションの出自を明確にする。検索、Node / Agent / Status フィルタ、`Active` / `Archived` / `All`（`Sessions` 見出しのメニュー）、Fork 親子ネスト（既定 OFF、`localStorage["fxg:sidebar_nest_forks"]`）を持つ。
   - Project タブのセッションは **Needs you → Running → Sessions** の順にセクション分けする。Needs you は `waiting_permission` / `waiting_input` と未確認の `error`、Running は `running`、Sessions はそれ以外。アーカイブ済みセッションは選択中の `Active` / `Archived` / `All` に従う。
   - **All projects タブ** は全プロジェクト横断のセッション一覧。検索とアーカイブ切替はサーバー側の `GET /api/v1/sessions`（`q` / `archive_state`）を使い、プロジェクトチップでクライアント側に絞り込める。**Needs you → Running → Recent** のセクションに分け、行にはプロジェクトバッジと Workspace バッジを付ける。グローバルカーソルで追加ページを読み込む。
   - **ワークスペースピッカー** は Project タブに置く 1 行のボタンで、現在のワークスペース（`branch @ node`）と状態ドットを表示する。メニューは選択プロジェクトの全ワークスペースを状態・ノード・セッション数付きで並べ、クリックでそのワークスペース URL へ遷移する。`New session here` と `Manage worktrees`（`/projects`）もここに置く。サイドバーの表示プロジェクトとアクティブなワークスペースが異なる場合、またはワークスペースを開いていない場合は `Choose workspace…` を表示する。
   - ワークスペースを切り替えるのは実行面（ペイン構成・タブ・ファイル・ターミナル・Diff・PTY）だけであり、各ワークスペースの保存済みレイアウトを復元する。同じワークスペース内の別セッションを開くときは chat タブのフォーカスだけが変わる。Project 切替・Overview 表示はワークベンチを切り替えない。ワークスペース切替時はタブバー左上のワークスペースチップとサイドバーのワークスペースピッカーを信号色で短くハイライトし、復元された中央のペイン構成を短くフェードインさせる（初回表示、同じワークスペース内のセッション切替、Project Home などからの遷移では行わない。reduced motion ではアニメーションを止め、インジケーターの静的なハイライトだけ残す）。
   - **`Only`** ボタンは現在のワークスペースに属するセッションだけに絞る。表示中プロジェクトとアクティブなワークスペースが一致しないときは無効化し、ワークスペースが変わると選択状態のまま対象だけが追従する（ワークスペースを開いていないときは解除）。
   - **ワークスペースツール（Files / Changes / Code Search）** は Workspace ローカルのパネルであり、グローバルなセッション一覧とは分離する。Project タブのツールメニュー、Welcome のクイックアクション、コマンドパレットから開く。選択中はサイドバー本体をパネルに切り替え、上部に「Sessions へ戻る + ワークスペースピッカー + 3 ツールの切替」だけを置く（ワークスペース切替は維持）。選択状態は従来どおり端末ローカルの workbench 状態として保存し、Workspace 切替で Sessions に戻らないようにする。
   - **永続化（端末ローカル）**: サイドバーのスコープ `fxg:sidebar_scope`（`project` / `all`）、選択プロジェクト `fxg:sidebar_project`、アーカイブ切替 `fxg:sidebar_tab`、Fork ネスト `fxg:sidebar_nest_forks` は端末ローカルで、ハブへ同期しない。`Project` / `All projects` のアーカイブ切替は同じ設定を共有する。
   - グローバル導線（Projects / External / Session search / Settings）はサイドバー下部の **More** メニューに集約する。Problems と接続先・サイドバーを畳む操作は同じフッターに置く。デスクトップでサイドバーを閉じても左端に全高のレールは残さない（再表示は既存どおりタブバー / メイン左上のボタン）。
   - 承認 Inbox は持たず、`SessionSummary.status`（`waiting_permission` / `waiting_input` / `error`）を単一ソースとして Needs you セクションに示す。プロジェクト行の running / 要対応バッジは `ProjectSummary` の `running_session_count` / `waiting_session_count` / `error_session_count` を正とする。`error` は端末ローカルの既読状態で「未確認」の間だけ対象とする（セッションを開くか Dismiss で解除）。`running` は signal 色で示し、`idle` と区別する。完了したエージェントメッセージを未読のまま別画面にいるセッションは signal 色のドットで示す。
   - 未読・既読は端末ローカル（`localStorage`）の状態で、ノード / ハブへは同期しない。ノードのオンライン状態は通常行では緑ドットを出さず、ノード停止・切断など利用できない場合のみ表示する。承認・質問への回答は該当セッションのチャット内インラインカードで行う。
   - セッション一覧は `Active`（既定）で最新ページを表示し、Project タブは `GET /api/v1/sessions` のプロジェクト単位カーソルで、All projects タブはグローバルカーソルで古いページを追記する。Project タブの検索・Node / Agent / Status フィルタはローカル絞り込み、All projects タブの検索はサーバー検索で、全文横断検索は `/search` が担う。
2. **Project Home（`/projects/[project_key]`）**:
   - Project の全 Workspace を 1 画面で俯瞰する。ヘッダーに Project 名・Git URL・参加ノード数・running / waiting / error・最終活動を出し、New session / Refresh / Manage project を置く。
   - 本文は **Workstream（branch。不明時はフォルダ）× ノード** のマトリクス。セルは `(node_id, local_path)` の Workspace レプリカで、running / waiting / error / path missing / offline / 最終活動 / セッション数を表示する。セルをクリックすると Workspace を開き、最新セッションがあれば `?session=` を付ける。空セルからはそのノードの New session を開ける。
   - マトリクスの下に全ノードの横断セッション（最近の更新順、node / branch バッジ付き、Load older sessions）と Needs attention（`waiting_permission` / `waiting_input` / `error`）を並べる。オフラインノードは `last_seen_at` 付きで残す。
   - マトリクスの counts / 最新セッション / node online / Needs attention は `GET /api/v1/projects/:project_id/overview` を正とする。読み込み中・取得失敗時は読み込み済みセッションから組み立てたローカル値でフォールバックし、ページは停止しない。横断セッション一覧は既存の `GET /api/v1/sessions` ページングを使う。
   - オンラインなノードの可視 Workspace については、`GET /api/v1/nodes/:node_id/workspace/git/status` を遅延取得して各セルに HEAD SHA と ahead / behind を表示する（overview レスポンスは肥大化させない）。
   - 同じ branch の複数ノードは 1 つの Workstream 行にまとめるが、セッション・状態・カウントはマージしない。branch 不明時は `(project_id, local_path)` を Workstream として扱う。
   - モバイル（`< 64rem`）ではマトリクスを Workstream カード + ノード行に転置する。Project Home は閲覧とジャンプに徹し、ペイン分割やファイル編集は行わない。
   - 各 Workspace には、その workspace のターミナルを開く導線（`?terminal=1`）と、ノード上で実行中または終了済みのターミナル件数（`GET /api/v1/terminals`）を表示する。
   - セッション ID だけを持つ通知・監査ログ・Fork 元リンクは、読み込み済みセッションまたは `GET /api/v1/sessions/:id` から Workspace URL を解決して遷移する。

3. **セッション詳細（チャット & ワークスペース）**:
   - **ヘッダー**: 独立した上部のワークスペースバーは置かず、デスクトップでは最上段のタブバー（左上ペインの左端にサイドバー閉時の再表示ボタンと常時表示のワークスペースチップ、右端にプリセット・コマンドパレット・新規セッション）と左サイドバーのプロジェクト / ワークスペースメニューへ統合する。ワークスペースチップは現在のワークスペース（`branch @ node`）を表示し、クリックでワークスペース切替ポップオーバーを開く。各 chat ペインはコンパクトなセッションヘッダー（タイトル・実行ステータス・コンテキストピル・利用上限・操作）で構成する。新規セッションは現在のワークスペースを初期値にしたドラフトビューとしてワークベンチの中央領域に表示する。ダイアログにも永続化される Workbench タブにもせず、Workspace URL の `?new=1` で表す一時的なビュー状態として扱う（ペインツリー・保存レイアウト・プリセットには追加しない）。閉じると元のレイアウトに戻り、入力内容は Composer Drafts に残る。ワークスペースを特定できない起動（Project Home のプロジェクト単位など）や起動パラメータ付きディープリンクは `/new` にフォールバックし、作成後は対象セッションの Workspace URL へ置き換える。`/` は起動パラメータ付きディープリンクの入口として扱う。モバイルではチャット表示中に独立した 2 段目のグローバルバーを作らず（チャット外では 1 行のコンパクトバー）、chat ヘッダーの文脈行へ畳む。chat ペインのヘッダーはタイトル、実行ステータス、コンテキストピル（実行ノード・ブランチ）、利用上限アイコンのみ常時表示し、詳細メタデータ（node 接続状態・作業ディレクトリ・agent・mode・権限ポリシー・使用量・ID・Fork 元）は「Session details」ポップオーバーに集約。利用上限は数値を常時出さず、ヘッダー（狭い split ペインではコンテキスト行）にエージェントアイコンだけを置く。アイコンは `AgentSummary.icon`（エージェントカタログ）から取得し、停止中でも消さない。usage が未取得のときはポップオーバーで再開を促す。source（例: `OpenCode Go` / `Antigravity`）・group・window はポップオーバーで示し、アイコンの title / aria-label に `OpenCode Go · 1m 15% left` のような要約を入れる。
   - **チャットタイムライン**:
     - `LiveStreamDelta` を逐次描画し、確定イベントで置換。思考プロセスはストリーミング中のみ自動展開し、確定後に自動折りたたみ（ユーザーの手動開閉を優先）。
     - 確定イベント由来のアイテム列はイベント列が変わったときだけ再構築し、ストリーミング差分はその末尾に重ねる。差分ごとに全会話を作り直さないため、長いセッションでもチャンク受信で他メッセージが再レンダリングされない。
     - 連続する思考・ツール実行・サブエージェント・端末出力・Plan は「作業ブロック」として 1 行に集約・折りたたみ（承認・入力要求・通知は折りたたまず常に表示）。
     - 端末カードはコマンドとライブ出力を表示する。コマンドは開始イベントで確定するため、実行中も ID ではなくコマンド名が出る。**実行中の端末出力および `ToolCall` の `terminal_id` から参照される端末カードは終了後も折りたたまず**、実行中は停止ボタンを出したまま残す（ツールカードから `#terminal-<id>` アンカーで遷移できるよう DOM を維持する）。停止は `kill_terminal` でそのコマンドだけを終了し（ターンやセッションは止めない）、終了すると exit code バッジに変わる。fxg 所有の ACP `terminal/*` ではない、エージェント内蔵の bash ツールや OpenCode ネイティブドライバのコマンド（`terminal_id` なし）は個別停止できないため、実行中のツールカードに個別停止不可（ターンの Stop のみ）である旨を明示する。
     - 履歴は `before_cursor` で最新ページから読み込み、上部の「Load earlier messages」で古いページを追加する。セッション先頭のページ（capabilities などセッション全体のメタデータ）は別に保持し、会話のページングが先頭へ到達した時点で表示に統合する。開いていないセッションのイベントは保持上限を超えると古いものから破棄し、開いたときに再取得する。
     - **ターン間の移動**: タイムライン右端に常時表示するターンレール（`TurnRail`）が、レンダリング済みの高さに比例した位置へターン開始のティックを置き、いま読んでいるターンだけ色を変える。表示範囲を囲う枠は持たず、スクロールバーと役割が重ならないようにする。未解決の承認・質問は点で示し、エラー通知は最後のターンのものだけを点・目次バッジにする（過去ターンの通知は本文に残し、次の `user` イベントで注意喚起から外す）。クリックでそのターン先頭へ、ドラッグでスクラブし、上端のシェブロンは未読み込みの古い履歴（追加読み込みのみ）。ヘッダーの Turns ボタンで開くターン目次（`TurnOutline`）は本文に重ねるオーバーレイで、発言の先頭行と要対応バッジを一覧し、スクロール位置に追従する。上部の検索欄は `session_id` を付けた `GET /api/v1/search` でそのセッションだけを検索し、ヒットを選ぶとタイムラインの該当イベントへ移動して点滅させる（古いページは必要に応じて追加読み込みする）。ターンは `user` イベントで区切って作る（`ActivityBlock` で畳まれる作業を単位にしない）。
     - 本文の Markdown リンクが workspace 内のファイルを指す場合（相対 / 絶対パス、`file:` URI、Windows ドライブ / UNC）は、新しいブラウザタブではなくワークベンチの file タブで開く（プレビュータブとして開き、同じペインの既存プレビュータブを置き換える）。`#L12` / `:42` の行番号は該当行へスクロールして強調し、行番号付きの Markdown ファイルは Source 表示を既定にする。ハブ経由でも同じように Files ツールで開き、workspace 外のパスはリンクの既定動作を変えない。
   - `native_features` に `revert` があるエージェントでは、メッセージ境界の
     「Revert to here」を表示する。revert は `SessionReverted` を境界として
     区間をタイムラインから隠し、それ以降の新しいターンは表示する。
     - サブエージェントは `SubagentUpdated` と `subagent_id` から親タイムライン内にツリー・インラインカードとして再構築する。
     - 境界行のアクションから Copy / Fork from here を実行可能（Fork 先ではコピー履歴末尾に元セッションへのリンクを表示）。
   - **ワークスペースワークベンチ（中央ペイン）**:
     - 中央は workspace（`node_id` + canonical `local_path`）スコープのペインツリー。各ペインは **Chat / File / Diff / Terminal** を対等なタブとして持ち、水平・垂直に分割できる。ペイン境界は 1px ヘアライン＋6px のドラッグ領域で、比率は workspace ごとに保存する。アクティブペインはタブバー上端の signal ヘアラインと文字ウェイトだけで示し、強い枠線や影は使わない。
     - タブは Workbench 全体で resource ごとに 1 つ（chat = `session_id`、file = 絶対パス、terminal = `terminal_id`）。同じ resource を開いたときは既存タブのペインへフォーカスする。プレビュー枠はペイン単位で最大 1 枚、固定タブは全体で一意。chat / file / diff はプレビュータブとして開き、次のプレビューオープンで同じペインの既存プレビューを置き換える。タブのダブルクリックやタブ内のピン留め操作で固定すると、以降は置き換わらない。タブのドラッグ＆ドロップでペイン間移動と、ペインの上下左右エッジへのドロップによる新規分割ができる。中クリックで閉じ、キーボードでもタブ移動・分割（`Cmd/Ctrl+Shift+→` / `↓`）・最大化（`Cmd/Ctrl+Shift+M`）・プリセット切替（`Cmd/Ctrl+Shift+1..4`）を操作できる。コマンドパレットは `Cmd/Ctrl+Shift+P`（`Cmd/Ctrl+K` も可）、クイックオープンは `Cmd/Ctrl+P`（`Cmd/Ctrl+Shift+O` も可）。ターミナルにフォーカスがある間は plain な `Ctrl/Cmd` キーを端末へ残し、Shift 付きの形だけをワークベンチが受け取る。
     - ペインが空になったら兄弟を昇格してツリーを折りたたむ。最後の 1 ペインだけはクイックアクション付きの Welcome（セッション一覧・Files / Changes / Terminal を開く）を残す。1 ペインだけのときは Workspace のランディング画面として同じ Welcome を使う。
     - **プリセット（Perspectives）**は **Agent / Review / Develop / Terminal** の 4 種。既存タブを破棄せず、種別に応じて新しいペイン構成へ再配置するだけ。空スロットは Welcome、余ったタブは同種を受け入れる直近のペインへ残す。ユーザー定義プリセットは Phase 2 以降。
     - **Files パネル**（左サイドバー / モバイルシート）: workspace の Git toplevel（非 Git なら workspace パス）を起点にした遅延読み込みのツリー。`git status` の変更バッジ、隠しファイル / 重いディレクトリの表示切替、変更のみの一覧を持つ。上部のフィルタは `GET .../workspace/fs/search` による **ファイル名のクイックオープン** で、展開していないディレクトリのファイルも相対パスの部分一致で探して開ける。行の単クリックはプレビュー、ダブルクリックは固定タブとして開く。ハブ経由でも利用できる（ハブが対象ノードへ中継する）。
     - **File タブ**: 読み取りは Shiki 表示（Markdown は Preview / Source を切替、PNG / JPEG / GIF / WebP / BMP / AVIF / ICO は画像プレビュー）と、単一ファイルの Diff を同じタブの `view` / `diff` モードで切り替える（PC は `monaco-editor`、モバイルは `shiki`）。テキストは `Edit` で Monaco の編集モードに入り、`Cmd/Ctrl+S` または Save で `POST .../workspace/fs/write` に保存する。保存は最後に読んだ `content_hash` を期待値にした楽観ロックで、ディスク側が変わっていれば競合バナー（Reload / Overwrite）を出し、手元の本文は失わない。未保存のままタブを閉じる・ワークスペースを移る・ページを離れる操作は確認する。保存後は Changes パネルが再取得される。Git status バッジ、バイナリ・大きすぎるファイル・削除済みファイルを区別する。
     - **Code Search パネル**: `GET .../workspace/fs/grep` によるリテラル検索。リポジトリの ignore 規則に従い、大小文字の切替と 200 行 / 20,000 ファイルの上限を持つ。結果はファイルごとにまとめ、行をクリックすると該当行へジャンプする file タブを開く（未編集なら編集モードを抜ける）。
     - **コマンドパレット**: `CommandRegistry`（owner ごとに登録・解除）のコマンドを検索して実行する。標準コマンドは新規ターミナル / セッション、ペイン分割・最大化・結合、プリセット、サイドバーパネル、クイックオープン。クイックオープンは `GET .../workspace/fs/search` のファイル名検索で、選択すると固定タブで開く。
     - **Changes パネル**: `Session`（セッション内の tool diff）/ `Worktree`（`git status`）/ `Branch`（base との累積 diff）の 3 スコープ。行をクリックすると単一ファイルの Diff モードで file タブを開く。複数ファイルをまとめて見る場合は専用の diff タブを開く。Session の編集差分はノードがオフラインでも閲覧できる。`Worktree` スコープでは変更一覧の下の入力欄から、worktree の全変更を `git add -A` で stage して 1 コミットを作成できる（メッセージ必須、部分 stage は対象外）。ヘッダーの Pull / Push から upstream と同期できる。Pull は fetch + `git merge --ff-only` のみで、merge commit の作成や conflict の解消は行わない。Push は force せず、upstream が未設定なら `origin` に初回 push して upstream を設定する。
     - **Terminal タブ**: workspace の統合 Web PTY（§4）。タブごとに独立したシェルを持ち、タブバーの `+` で追加、× / 中クリックで閉じる。同じペイン内の非アクティブのターミナルタブは `hidden` でマウントを維持し、PTY の attach を保つ。タブを閉じたときは `kill` を送る。
     - **モバイル投影**: `< 64rem` では保存済みの分割ツリーを変更せず、アクティブな chat を全画面表示する。Files / Changes / Code Search / Terminal と非チャットタブは全画面シートとして重ね、背景の chat は `inert` にする。シートを閉じてもタブは残し、デスクトップへ戻ると元の分割・タブ位置がそのまま復元される。
4. **統一コンポーザー**:
   - 新規セッションのドラフトビューとチャットペインで同一コンポーザーを使用。「文脈行（新規のみ）→ 入力 → セレクタ行（Agent / Mode / Model / その他）→ アクション行（添付 / 自動承認 / その他 / 中断 / 送信）」の順を固定し、未存在項目は非表示にするだけで位置を動かさない。添付チップの一覧と画像添付ボタンは `ComposerAttachments` / `ComposerAttachImageButton` を共有し、2 箇所で同じ見た目・削除・再選択の挙動にする。
   - セッション詳細の入力欄は既定 2 行（内容に応じて自動伸長、上限あり）とし、会話タイムラインへ縦スペースを優先配分する。
   - 入力途中のプロンプトは複数の下書きとしてハブの `hub.db` に保存し、そのストアに接続する端末間で共有する。下書きは本文を初めて入力した時点で作成し、空のコンポーザーは保存しない。コンポーザーの Drafts メニューから切替・新規作成・リネーム・削除ができ、本文はデバウンス付きで自動保存する。保存中 / 未保存の状態を表示し、失敗時はその場で再試行できる。選択中の下書きは端末ローカルの `localStorage` に保持し、内容は同期しない。**添付は画像を content-addressed blob（`POST /api/v1/drafts/blobs`）としてアップロードし、下書きにはメタデータ（`sha256`・ファイル名・MIME・サイズ）だけを保存する**。他端末で下書きを開くと `GET /api/v1/drafts/blobs/:sha256` で実体を復元し、送信時に inline payload へ解決する。ローカルパス参照の添付は従来どおり端末ローカル。送信に成功した下書きは破棄する（空の下書きは用意しない）。セッションなし下書きの一覧・切替もこのメニューで行い、専用の一覧画面は持たない。編集が競合した場合はサーバー側の内容を採用し、手元の本文・添付は複製として残す。他端末の更新は Client WS の `DraftChanged` で反映し、編集中の端末は未保存の変更を優先する。下書きは最大 500 件・本文 1 MiB まで（超過時は保存エラー表示）、削除済み tombstone と未参照 blob はハブが定期回収する。
   - 送信時、ネイティブ復元対応エージェントであれば停止済みセッションでも自動再開（Auto Resume on Send）して送信する（非対応時はメニューの Resume から履歴 Replay）。
5. **Problem center & 接続スイッチャー**:
   - ブラウザで収集したエラー / 警告はサイドバー下部・モバイルヘッダーの件数バッジから開く **Problem center** シートに集約し、レイアウトを押し下げない。
   - 接続先バッジはハブへの接続状態を表示し、緊急停止（Kill Switch）は Hub 設定の Process タブに配置する。

### 3.3 プラグインホスト（ハブ専用）

プラグインはハブの `設定 > Hub > Plugins`（`/settings/hub/plugins`）でローカル
ディレクトリのパスを検査し、宣言から導出された要求権限を確認・取捨してインストールする。
管理画面では有効化 / 無効化、付与権限の変更、アンインストールができる。`ui.panel` を
付与された有効なプラグインはサイドバーの **More** メニューに項目を追加し、
`/plugins/[plugin_id]` でパネルを開く。

- **描画境界**: プラグインの UI エントリ（既定 `index.html`）はホストが認証付き
  API で取得し、`sandbox="allow-scripts"`（`allow-same-origin` なし）の iframe に
  `srcdoc` で渡す。CSP（`default-src 'none'; connect-src 'none'`）を meta として注入し、
  semantic CSS 変数をコピーする。iframe は opaque origin なのでハブの
  Cookie / トークン / same-origin JS に触れられない。
- **Generative UI（チャット埋め込み）**: アシスタント本文のフェンス文字列のうち、
  有効なプラグインが `ui.chat_blocks` で宣言しユーザーが `ui.chat_block` を付与した
  言語（例: `ui`）だけをホストが切り出し、同じ UI を埋め込み iframe として
  タイムラインに描画する。未完了のフェンスは Markdown のまま表示し、完了後に
  切り替える。初期化メッセージには `context.sessionId` と
  `context.chatBlock { language, source, title }` を渡し、iframe は
  `fxg-plugin:resize { height }` で高さを通知できる（ホスト側で clamp）。
- **ホストブリッジ**: 親は `MessageChannel` の port を初期化メッセージで渡し、
  プラグインは `storage.get` / `storage.set`（`storage`）、`sessions.list`
  （`sessions.read`）、`worker.call`（宣言 worker と `background`）、
  `composer.queue`（`composer.queue`、セッション文脈のあるビューのみ）を呼べる。
  ホストは呼び出しごとにそのプラグインの付与権限を検査し、未付与は
  `PERMISSION_DENIED` を返す。`sessions.list` はセッションの要約フィールドだけを
  返す。`composer.queue` は返信テキストをコンポーザーの下書きへ追記するだけで、
  送信はユーザーが行う。初期化メッセージにはプラグインの表示情報・付与権限・
  セッション / chat block 文脈を含める。
- **管理 UI**: インストール前の検査（inspect）でマニフェストの要求権限を表示し、
  既定で全選択・個別解除できる。UI エントリ / chat block 言語 / worker runtime /
  購読イベント / フックもプレビューに表示する。インストール済み一覧では権限の
  チェックを切り替えられ、変更は即座にハブへ保存されて worker の再起動または
  次のパネル・chat block 描画から反映される。

---

## 4. 統合 Web ターミナル (`ITerminalAdapter`)

Web ターミナルは `ghostty-web`（WASM 版 `libghostty-vt` + Canvas 2D）を標準採用し、UI と実装を疎結合にするため `ui/src/lib/components/terminal/types.ts` の `ITerminalAdapter`（`mount` / `clear` / `write` / `onData` / `onResize` / `fit` / `focus` / `dispose`）を介して利用します。

- ターミナルのスコープは **workspace**（`(node_id, session.local_path)`）と
  **terminal ID** の組です。セッションはターミナルの所有者ではなく**origin**で、
  同じ worktree の別セッションへ切り替えても接続は維持されます（`TerminalView.svelte`
  は `sessionId` ではなく workspace + terminal ID の変化で再接続します）。
- `/api/v1/pty/ws` の `open` は workspace + terminal ID に対して冪等で、既存の
  シェルがあれば attach します。タブを増やすと terminal ID が変わるため、同じ
  workspace に独立したシェルが複数できます。ターミナルタブを unmount する・リロードすると socket
  は閉じますが、ノード側は **detach** するだけでシェルは残ります（無操作 TTL の
  既定は 30 分）。同じ workspace のセッション切替では socket を維持します。
- attach 時は保持済み出力（リングバッファ + シーケンス番号）が先に送られるため、開き直すと scrollback が復元されます。UI は再描画の重複を避けるため、再接続前に端末バッファを clear します。
- **1 表示 1 PTY**: ワークベンチはデスクトップ用（分割ペイン）とモバイル用（全画面シート）の
  外殻をビューポートで切り替えて**片方だけ**マウントします。両方をマウント
  すると同じ `terminal_id` の `TerminalView` が 2 つ動き、同じシェルへ 2 つの
  socket が attach して resize とフォーカスが競合します。ターミナルのタブ自体は
  複数持てますが、各タブの表示は 1 つだけです。
- **タブ切替と detach**: 同じペイン内の非アクティブのターミナルタブは
  `hidden` でマウントしたままにし、タブ切替や Files / Changes の表示で PTY を
  detach しない。再アクティブ時に `fit()` と resize を送る。タブを閉じたときは
  `kill` を送る。ペイン自体を閉じた・最大化で隠れたときだけ unmount → detach し、
  再度開くと `open` が冪等に attach + replay する。
- **IME 入力の不変条件**: `ghostty-web` は入力用の隠し `textarea` ではなく `contenteditable` なラッパーにフォーカスし、ラッパーで `beforeinput` を打ち消す（`textarea` からバブリングする分も止まる）上に、変換中 (`isComposing` / `keyCode === 229`) のキーをすべて破棄する。このため `GhosttyWebAdapter` がフォーカスを `textarea` へ移し、`beforeinput` を `textarea` で止めて挿入を許可したうえで、挿入されたテキストを `input`（`compositionend` が先に来る場合の取りこぼしも）から 1 回だけ送る。変換中テキストはカーソルセルに自前で描画する。
- ウィンドウ幅がデスクトップ / モバイルの境界（`64rem`）をまたいで再マウントされても、dispose は detach のみなので PTY は作り直されません。
- **共有・read-only・resize 調停**: 複数クライアントが同じ terminal に接続すると `clients` イベントで接続数が届き、1 より多い間は「共有中」バッジを表示します。ツールバーの「Read only」はこの接続だけ入力を抑止します。あるクライアントの resize は最後の 1 件が採用され、`resized` で他の全クライアントへ配信されて表示サイズが追従します。
- **New shell と終了済み表示**: シェルが終了すると status は `exited` になり、終了コードと直近の scrollback が残ります。ツールバーの「New shell」は `open { new: true }` で既存（終了済みを含む）を置き換えて新しいシェルを起動します。ナビゲーションの「Reconnect」は `open { new: false }` で既存シェル／終了済みスナップショットへ attach します。
- **一覧からの復元と Project Home**: Workspace を開くと `GET /api/v1/terminals?node_id=...` でノード上の実行中・終了済みターミナルを取得し、保存済みレイアウトにまだ無い `terminal_id` のタブを復元します。Project Home の各 Workspace にはターミナル導線（`?terminal=1`）と端末件数を置き、クリックするとその Workspace のターミナルタブを開いてフォーカスします。
- **ノード設定**: 無操作 TTL（`terminal_idle_timeout_secs`、既定 1800 秒）とリングバッファ容量（`terminal_scrollback_bytes`、既定 262144 バイト）は Settings > Node > General から変更でき、実行中のターミナルにも即時反映されます。worktree を削除すると、そのパス配下のターミナルは自動的に終了します。
- モバイル向けに仮想キーバー（`Ctrl`, `Esc`, `Tab`, 矢印キー等）を提供。

---

## 5. Android PWA・Window Controls Overlay・Web Push (VAPID)

- **`manifest.webmanifest`**: `"display": "standalone"`, `"display_override": ["window-controls-overlay", "standalone"]` を設定。
- **Safe area**: `app.html` の `viewport-fit=cover` に対し、`app.css` の `--safe-*`（`env(safe-area-inset-*)`）を `.safe-area-shell`（アプリ全体の上下左右）と `.safe-area-portal`（フルハイトのドロワー / シート）に適用する。ノッチ・ステータスバー・ホームインジケータの下にヘッダー / コンポーザー / ナビゲーションを置かない。トーストも上端のインセット分だけ下げる。
- **モバイル入力とスクロール**: `viewport` に `interactive-widget=resizes-content` を指定し、`innerHeight` と `visualViewport` の差から `--app-height` / `--keyboard-inset` を更新する。シェルとポータルは下インセットを `max(safe-area, keyboard)` で確保するため、composer がキーボードに隠れない。スクロール領域は `overscroll-behavior-y: contain` で scroll chaining と PWA の pull-to-refresh（アプリ再起動）を止め、タップ可能要素は `touch-action: manipulation` と透明な tap highlight で 300ms 待ち・二重タップズーム・グレーのフラッシュを避ける。
- **戻る操作とオーバーレイ**: モバイルで開く drawer / dock / TurnOutline / SubagentDetail / Problem center / ピッカーシート / ダイアログは、開いている間だけ overlay stack に登録する。`beforeNavigate` の `popstate` で最上位を閉じて遷移をキャンセルするため、戻るは「最上位のシートを閉じる」、次の戻るが「前の画面へ」になる。オーバーレイのために番兵の履歴エントリは積まない。
- **ドロワーのスワイプ**: モバイルのナビゲーション drawer は左端 24px からの横スワイプで指に追従して開き、開いている間は左スワイプで閉じる。パネル位置と backdrop の不透明度は同じ進捗で動き、35% / 65% の閾値と velocity で開閉をスナップする。OS の戻るジェスチャー（Android のエッジスワイプ / iOS の画面端スワイプ）が優先される環境ではブラウザがタッチを渡さないため、ヘッダーのメニューボタンも併用する。
- **タッチ形状**: コントロールの見た目とヒット領域はデスクトップと同じサイズを使い、`pointer: coarse` で拡大しない。入力欄だけは 16px にして iOS のフォーカスズームを避ける。`lg` 未満かつ `pointer: coarse` のときだけピッカーを vaul のボトムシートにし、マウス操作の狭いデスクトップウィンドウでは通常の Popover を使う。ワークベンチの非チャットタブとサイドバーパネルは `lg` 未満で全画面シートにする。
- **モバイルのセッションヘッダー**: 1 行目にタイトルとメニュー、2 行目にコンテキストとセッションアクションを置く。2 行目は上方向のスクロール（古い履歴を読む方向）で上に隠れたままになり、下方向のスクロールまたは最上部で戻る。スクロール停止では戻さない。2 行目はタイムラインの上に重ねるだけで高さを変えないため、開閉でスクロール位置が動かない。隠れている間は 1 行目右端の「…」で呼び出せる。問題（Problem center）がある間は隠さない。
- **幅と入力デバイスの分離**: シェルの compact / desktop は画面幅（`lg`）で決め、ボトムシートのようなタッチ専用 UI は「幅 + coarse pointer」で決める。横幅が狭いだけのデスクトップ（マウス / トラックパッド）は、通常の Popover とコンパクトなコントロールを使う。
- **タッチ向け先読み**: `data-sveltekit-preload-data="tap"` により、hover のないタッチ端末でもタップ開始時に遷移先のデータ / コードを取得する。
- **履歴の置換**: セッション作成後の遷移は `replaceState` で行い、戻る操作が消費済みの新規作成画面ではなく元の画面へ戻るようにする。外部セッションの取り込みは一覧へ戻れるよう通常の push のままにする。
- **Window Controls Overlay (WCO)**: インストール済みデスクトップ Chromium では `env(titlebar-area-*)` と `.wco-*` クラス（`ui/src/app.css`）により OS タイトルバーとアプリトップバーを統合する。
- **Service Worker (`ui/src/service-worker/index.ts`)**:
  - `$app/manifest` と `$app/env` を用いた App Shell キャッシュ（`/api/**` は常にネットワーク素通し）。
  - **Web Push (VAPID)**: ハブ（`<data>/hub/vapid.json` / `hub.db`）だけが `push_subscriptions` を管理する（RFC 8291 / 8292）。ノードは Web Push を送らない。
  - **通知種別**:
    - 承認リクエスト: `[Approve]` / `[Reject]` アクションボタン付き（Service Worker からバックグラウンドで `POST /api/v1/sessions/:id/permissions/:req_id/respond` を実行。`ALREADY_RESOLVED` は正常終了扱い）。
    - 質問 (`elicitation`): ボタンなし、タップでセッションを開く。
    - ターン完了: `Running` 観測後の `Idle` / `Error` 遷移時に通知（`Running` 未観測や resync 再生時は送らない）。
  - 失効購読（`404` / `410`）は送信時に自動削除する。

### 5.1 非セキュアオリジン（HTTP）での縮退動作

ブラウザの **Secure Context** 限定 API は、`localhost` / `127.0.0.1` 以外の
`http://` オリジンでは利用できません。FlexAgent の Web UI は LAN / Tailscale の
HTTP アドレスで直接開かれることが多いため、使えない機能を明示しつつ、
それ以外の基本機能は HTTP でも動作させます。

- **HTTP でも動作する**: 認証（Bearer / `fxg_session_hub` Cookie）、セッション一覧・
  チャット、Web PTY、ファイル差分、設定。
- **HTTP では制限される**（ブラウザの仕様であり、サーバー側の制限ではない）:
  - Service Worker と PWA インストール（オフライン App Shell を含む）
  - Web Push の購読・通知、Notification API
  - `navigator.clipboard`（非同期 Clipboard API）
  - `crypto.randomUUID()`
- **代替実装**:
  - UUID が必要な箇所は `crypto.getRandomValues()` から v4 UUID を生成する
    (`ui/src/lib/uuid.ts`)。
  - コピー操作は `navigator.clipboard` が無い / 拒否された場合に、一時的な
    textarea と `document.execCommand("copy")` へフォールバックする
    (`ui/src/lib/clipboard.ts`)。コピーはユーザー操作（クリック）を起点に
    実行するため、レガシー経路でも成功する。
- 通知パネル（**設定 > ブラウザ > 通知**）は、非セキュアオリジンでは
  `Requires HTTPS or localhost (secure context)` と表示して購読ボタンを無効化する。
  Notification API 自体が無い環境では権限を「拒否」ではなく「未要求」として扱う。
- 制限を解除するには、TLS リバースプロキシで HTTPS 配信するか `localhost` で開く。
  HTTP のまま公開する場合も、ハブは LAN / VPN の内側に限定する
  （[`docs/01-architecture-and-sync.md`](./01-architecture-and-sync.md) §6）。
