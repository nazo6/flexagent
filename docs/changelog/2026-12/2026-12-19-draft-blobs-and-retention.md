# 下書き添付の共有 blob・保持期間・上限

- **日付**: 2026-12-19
- **対象パッケージ**: `fxg-protocol`, `fxg-db`, `fxg-hub`, `ui`, `docs`
- **対象スクリプト / 設定**: `mise run types`, `mise run sqlx:prepare`, `mise run check`,
  `cargo test -p fxg-db`, `cargo test -p fxg-hub`, `pnpm --dir ui check`, `pnpm --dir ui test`
- **関連ドキュメント**:
  - [`docs/02-database-schema.md`](../../02-database-schema.md) §1.3
  - [`docs/03-protocol-and-api.md`](../../03-protocol-and-api.md) §3.1
  - [`docs/07-web-ui-and-pwa.md`](../../07-web-ui-and-pwa.md) §3.2
  - [`docs/proposals/2026-11-27-composer-drafts-and-sync.md`](../../proposals/2026-11-27-composer-drafts-and-sync.md)

## 決定

- **共有添付は content-addressed blob**: 画像（`image/*`、最大 10 MiB）を
  `POST /api/v1/drafts/blobs` で `<data>/hub/drafts/blobs/<sha256>` に保存し、
  下書きの `attachments_json` には `sha256`・ファイル名・MIME・サイズだけを残す。
  `data_b64` はサーバーへ送らない。他端末で下書きを開くと blob を取得して表示・送信に使う。
  ローカルパス参照の添付は従来どおり端末ローカル扱い。
- **保持期間と上限**: tombstone は 30 日保持後に物理削除、有効な下書きは最大 500 件、
  本文は 1 MiB まで。超過は `INVALID_STATE`（400）。未参照 blob と期限切れ tombstone は
  ハブの定期メンテナンス（起動直後 + 6 時間ごと）が回収する。
- **node ⇔ hub 複製は行わない**: クライアント面はハブ一本化済みで、`node.db` の
  `drafts` は単一スキーマ原則のための未使用テーブルのため、tombstone 伝播を含めて
  この経路は追加しない。

## 変更

- `fxg-protocol`: `AttachmentMeta.sha256`、`DRAFT_BLOB_MAX_BYTES`、
  `UploadDraftBlobRequest` / `UploadDraftBlobResponse`。
- `fxg-db`: 下書きの件数・本文上限、`prune_draft_tombstones`、`referenced_draft_blobs`。
- `fxg-hub`: `draft_blobs` モジュール（原子的保存・検証・読み出し・GC）、
  blob アップロード / ダウンロード API、起動と 6 時間ごとのメンテナンスタスク。
- `fxg-protocol::paths`: `<data>/<role>/drafts/blobs` パスを追加。
- `ui`: 画像添付のアップロード、下書きへの添付メタデータ保存、復元時の blob 取得、
  送信時の inline payload 解決、添付変更の自動保存。

## トレードオフ

- blob 共有は画像のみ。PDF / テキストなどは既存のローカルパス添付を使う。
- blob は予備アップロード後に下書きへ保存されなかった場合も、次回 GC まで残る。
- 下書きの tombstone 中は参照 blob を保持するため、削除直後にディスク領域は解放されない。
