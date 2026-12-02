# セッション整理メタデータの単一権威化とサイドバー刷新

- **日付**: 2026-12-02
- **対象パッケージ**: `fxg-protocol`, `fxg-db`, `fxg-api`, `fxg-hub`, `fxg-node`, `ui`, `docs`
- **対象スクリプト**: `cargo test --workspace`, `mise run types`, `mise run fmt`,
  `pnpm --dir ui check`

セッションの Archive / Pin を `session_events` から分離し、ハブ単一権威にした。
あわせてサイドバーを 3 タブ（`Active` / `Archived` / `All`）とビュー切替
（`Project` / `Worktree` / `Time`、Fork ネスト）へ刷新した。

## 決定

- **整理メタデータはイベントログに載せない**。`session_organization`
  （`session_id` / `archived_at` / `pinned_at` / `updated_at`）に置き、
  ハブだけが読み書きする。ノードはテーブルを持つが未使用（単一スキーマ原則）。
- **`sessions.archived_at` を廃止**。`sessions` は `session_events` の投影という
  不変条件を維持し、整理状態は投影の再構築で変化しない。
- **Archive 時に自動 Unpin**（DB の `CHECK` でも禁止）。**Archive 済みへの Pin は
  `INVALID_STATE`**。
- **自動 Unarchive** は 2 経路のみ: ハブが受理した `SendPrompt` と、ノードから
  取り込んだ `UserMessage`（`created_at > archived_at` のときだけ。
  `ResyncRequest` の再送では復帰しない）。
- 一覧の並びは `archive_state` で変える。`active` / `all` は Pin 済み先頭・
  `updated_at` 降順、`archived` は `archived_at` 降順。`q`（メタデータ検索）、
  `agent_id`、複数 `status`、`per_project_limit` をサーバー側で適用する。
- **CLI は整理操作を持たない**（クライアント面はハブのみ）。

## 変更点

- `fxg-db`: migration `0007_session_organization.sql`、`organization` モジュール、
  `SessionFilter` / キーセットカーソル拡張、`ProjectSummary` の
  `active_session_count` / `archived_session_count`。
- `fxg-protocol`: `ArchiveState`、`SessionSummary.pinned_at`、
  `UpdateSessionOrganizationRequest` / `SessionOrganizationResponse`、
  `ServerWsMessage::SessionOrganizationChanged`。`SessionArchived` イベントと
  `NodeRpcRequest::ArchiveSession` を削除。
- `fxg-api` / `fxg-hub`: `PATCH /api/v1/sessions/:id/organization` と Client WS
  ブロードキャスト。ノードは整理メタデータの書き込み経路を持たない。
- `ui`: サイドバー専用のサーバー側クエリ（タブ / 検索 / フィルタ /
  per-project limit）、ワンクリック Archive と Undo、Pin のサーバー同期。
  `localStorage` の Pin ストアは廃止。

## トレードオフ

- ノードは交換（import の replace）時に旧セッションを archive できなくなった。
  「stop のみ」とし、Archive はハブで行う。
- Archive / Pin はハブの可用性に依存する（オフライン中は変更できない）。
  一覧の読み取りはハブの投影による。
- `q` はメタデータ（title / project / path / branch / agent）に限定する。
  会話本文は既存の `/api/v1/search`（FTS5）が担う。
