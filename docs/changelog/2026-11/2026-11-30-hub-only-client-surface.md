# クライアント面のハブ一本化（ノードの Web UI・製品 API 撤去）

- **日付**: 2026-11-30
- **対象パッケージ**: `fxg-protocol`, `fxg-node`, `fxg-cli`, `ui`, `docs`
- **対象スクリプト**: `cargo test --workspace`, `cargo clippy --workspace`,
  `mise run types`, `mise run fmt`

「ハブでしか実装したくない機能」（直近ではセッション整理メタデータ）を足すたびに、
「ノード直結からの書き込みをどう扱うか」という分岐を設計する必要があった。原因は
ノードのローカル API がハブ実装の部分集合の二重実装になっていたことにある。

## 決定

- **クライアント面はハブのみ**。ノードは Web UI / REST / Client WS / PTY WS /
  Web Push / VAPID を提供しない。スタンドアロン（ノード単体）運用は廃止。
- ノードの待受は **loopback の制御 API だけ**に縮小する:
  `healthz` / `readyz` / `control/info` / `control/pairing` / `control/shutdown`。
- `sessions` / `session_events` の書き込み権威は引き続き実行ノード。
  Outbox と `NodeHello` → `ResyncRequest` の再接続経路は変更しない
  （ハブ DB を失ってもノードのイベントログから復旧できる性質を維持する）。
- マシン固有の実行設定（`node_settings` / `agent_settings` / `custom_agents` /
  `project_path_links`）はノード所有のまま。編集は既存のハブ
  `NodeRpcRequest::GetNodeSettings` / `UpdateNodeSettings` 経由で行う。
- 単一スキーマ原則は維持する。`drafts` / `push_subscriptions` /
  `session_events_fts` はノードでも DDL を持つが未使用（トリガ停止は第二段階）。

## 変更点

- `fxg-protocol`: 制御 API の型 `NodeControlInfo` / `NodeControlPairing` を追加。
  `NodeRpcRequest::ArchiveSession` の削除などメッセージ集合が変わるため、
  `PROTOCOL_VERSION` を 2 から 3 へ上げる（旧ノード・旧ハブは `NodeHello` で明示エラー）。
- `fxg-node`: `daemon/http.rs`（1,513 行）と `daemon/api.rs`（1,361 行）を削除し、
  `daemon/control.rs`（制御ルータ）へ置き換え。`daemon/mod.rs` から
  Client WS 向けのイベントフォワーダ・Web Push 送出・`PushService` /
  `RunningTurns` を削除。`fxg-api` 依存は `addr` / `shutdown` / PTY 型 /
  診断カウンタだけになった。
- `fxg-cli`: `session` / `web` サブコマンドと `tray` モジュール（909 行）を
  削除。`client.rs` を制御 API 専用の薄いクライアントへ縮小。
  `fxg node pair|unpair|status|stop` は制御 API を使う。
  `fxg agents login|logout` は残す: `terminal` 方式の認証は対話シェルが要り、
  Web UI からは実行できないため。
- `ui`: `ConnectionRole` / ローカルノード分岐は残るが、ハブ接続のみが実際の経路。
  生成 bindings を再生成。

## 移行

- 既存のスタンドアロン利用者は、同一マシンで `fxg hub start` と
  `fxg hub pairing-token issue` → `fxg node pair --hub ... --token ...` を行うまで
  UI が見えない。データは `node.db` に残り、初回ペアリング時に
  `ResyncRequest`（未知セッションは `from_node_seq = 1`）で全履歴がハブへ流れる。
- ノード直結 PWA の Web Push 購読は失効する。ハブへ再購読する必要がある。
- `node.toml` の `allowed_origins` は削除された。設定は `deny_unknown_fields` で
  読むため、残っていると起動に失敗する。アップグレード時に該当行を消すこと。
  `node_settings` の `tray` / `vapid_subject` も migration `0009` で削除される。

## トレードオフ

- ハブ停止中は承認・送信・整理ができない（制御の SPOF）。実行中のターンは継続する。
- 「ローカルファースト」の意味は「イベントログはノードに残る」に再定義され、
  「ノードだけで完結する」ではない。
