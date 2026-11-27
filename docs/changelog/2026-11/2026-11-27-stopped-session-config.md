# 停止中セッションのモード・設定変更

- **日付**: 2026-11-27
- **対象パッケージ**: `fxg-db`, `fxg-node`, `docs`
- **対象スクリプト**: `cargo test`, `cargo clippy`, `mise run sqlx:prepare`,
  `mise run fmt`

停止中（未レジューム）のセッションでモデルやモードを変更すると
`INVALID_STATE`（「This operation is not available in the current state.」）に
なっていた。Web UI は停止中もピッカーを表示して操作できるため、成功する操作と
失敗する操作が混在していた。

## 決定

- ノードは停止中の `set_mode` / `set_config` も受け付ける。変更は
  `CapabilitiesUpdated` として `sessions.current_mode` / `config_options_json`
  に投影し、全クライアントへ即時反映する。
- 次回のレジュームでは、その投影を `initial_mode` / `initial_config` として
  ドライバへ渡して再適用する。ネイティブ復元に失敗して履歴リプレイ用の
  新しいエージェントセッションを作る経路でも同じ値を使う。
- モードは `initial_mode` で適用するため、`initial_config` からは
  モード用の config option を除外する（二重適用の防止）。
- レジューム進行中に設定変更が来た場合は、`resuming` ガードが外れるまで待って
  から適用先（アクティブなドライバ / 永続化）を決める。開始処理が読んだ
  `initial_config` と競合して変更が失われるのを避けるため。
- 停止中の `cancel` は「実行中のターンがない」ため成功扱いにする。

## 変更点

- `fxg-db`: `queries::session_resume_config` と `Db::session_resume_config` を
  追加。`current_mode` と `config_options_json` を読み出す。
- `fxg-node`: `SessionManager::control` が非アクティブ時に
  `set_mode_while_stopped` / `set_config_while_stopped` へ分岐する。
  `resume_stopped_session` が永続化されたモード・設定を再適用する。
- 未知の config key は `INVALID_STATE` として拒否する。

## トレードオフ

- `config_options_json` は「エージェントが最後に報告した状態」と「停止中の
  ユーザー選択」を兼ねる。レジューム時に全オプションを再適用するため、
  エージェントが値を拒否した場合は警告ログのみでレジューム自体は継続する
  （既存の `apply_initial_config` と同じ扱い）。
- 停止中の操作はドライバの検証を受けない。値の妥当性はレジューム時の
  エージェント応答で最終的に決まる。
