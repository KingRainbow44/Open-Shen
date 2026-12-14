### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = リージョンの管理サーバーに対するオペレーターコマンドです。
operator-cli-param-endpoint = `https://` は TLS を使います。暗号化なしの `http://` はループバックアドレスにしか届きません。
operator-cli-param-token = 環境変数を推奨します。引数はプロセス一覧に表示されます。
operator-cli-param-ca = システムのルート証明書に加えて信頼する PEM 証明書。サーバーの `cert.pem` など。
operator-cli-param-region = 管理サーバー自身のリージョン以外のリージョン。
operator-cli-param-language = このツールのヘルプとメッセージの言語。`ja-JP` のような BCP 47 タグです。返信は管理サーバーの `[admin] language` で届きます。
operator-cli-account-create-summary = パスワードは stdin から読み取る 1 行で、引数にはしません。
operator-cli-account-permissions-replace-summary = FROM をそのまま持つすべてのアカウントが TO になります。
operator-cli-account-ban-summary = `--until` がなければ永久です。
operator-cli-account-ban-param-reason = 7.2 クライアントは `FORBID_CHEATING_PLUGINS` のような独自のコードしか表示しません。
operator-cli-player-tp-param-scene = 0：現在のシーン。
operator-cli-player-quest-param-force = 開始可能チェックを越えて受注します。完了時には拒否されます。
operator-cli-player-mail-param-item-limit-type = 受け取り時に数えるアイテム制限の種類。0 はなしで、公式の muip メールと同じです。
operator-cli-player-audit-result-summary = プレイヤーが設定したニックネームまたは署名に対する審査結果。
operator-cli-player-rename-audit-result-summary = `rename_id` が指すアイテム名変更に対する審査結果。名前は `name` として待機中です。
operator-cli-player-rename-reset-summary = キャラクターに設定された名前を消去します。理由によって送るメールが決まります。
operator-cli-player-charge-back-summary = `currency` はそのアイテム ID です。残高はマイナスになることがあります。
operator-cli-player-ban-summary = `--until` がなければ永久です。
operator-cli-player-ban-param-reason = 7.2 クライアントは `FORBID_CHEATING_PLUGINS` のような独自のコードしか表示しません。
operator-cli-player-export-summary = 最後のセーブ。オンラインのプレイヤーの未保存の変更は含まれません。
operator-cli-player-import-summary = 保存済みのプレイヤー全体を置き換えます。プレイヤーはオフラインである必要があります。
operator-cli-server-list-param-kind = `game` のようなサーバーの種類。省略するとすべての種類です。
operator-cli-server-quest-report-summary = 1 つのゲームのライブ任務レポート。`--server` がなければ番号が最も小さい稼働中のゲームです。
operator-cli-server-quest-report-param-main = 1 つのメイン任務。省略するとすべてです。
operator-cli-mail-global-send-param-begin = 省略すると送信時刻です。
operator-cli-mail-global-send-param-created-before = この時刻以降に作成されたアカウントにはメールが届きません。省略すると送信時刻です。
operator-cli-activity-calendar-disable-banner-summary = 今終了するバナーのエントリーを設定します。`remove banner` で常設バナーのデフォルトに戻ります。
operator-cli-activity-calendar-enable-banner-summary = 今から `--end` までのバナーのエントリーを設定します。省略すると 2031-01-01 UTC までです。
operator-cli-activity-calendar-remove-summary = その種類と ID のエントリーを削除します。常設バナーのスケジュールはデフォルトに戻ります。
operator-cli-activity-calendar-remove-param-id = スケジュール ID。`battle-pass` のエントリーではシーズン ID です。
operator-cli-activity-calendar-set-summary = リージョンのカレンダーにエントリーを追加します。同じ種類と ID のものがあれば置き換えます。
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`。`NewActivityCondType` のコードとそのパラメーターで、すべて満たす必要があります。
operator-cli-activity-calendar-set-banner-summary = `Server/GachaScheduleConfig.json` の行を、スケジュール ID で BEGIN から END まで開きます。
operator-cli-activity-calendar-set-banner-param-schedule-id = クライアントが送る `gacha_schedule_id`。開催ごとに新しい ID を使ってください。行の `permanentScheduleId` を使うと、その常設バナーを置き換えます。
operator-cli-activity-calendar-set-banner-param-banner-id = パックの `Server/GachaScheduleConfig.json` にある行の `id`。
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339 形式（例: `2026-11-20T18:00:00Z`）。この時刻にバナーが開きます。
operator-cli-activity-calendar-set-banner-param-end = RFC 3339 形式。この時刻にバナーが閉じます。すでに過ぎた終了時刻はスケジュールをすぐに閉じます。
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`。`14:LEVEL` はプレイヤーレベル、`4:QUEST` は完了したクエストです。すべて満たす必要があります。
operator-cli-activity-calendar-set-banner-param-payload = エンコード済みの `BannerOverridesBin`。そのまま送信します。なければその行のリストを使います。
operator-cli-offline-op-dead-list-param-limit = dbgate は 1 ページに最大 100 件を一覧表示します。
operator-cli-offline-op-dead-list-param-after-uid = 満杯のページが最後に出力するカーソル。
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`。例：`SceneEntityInfo.entity_id=9`。
operator-cli-proto-load-summary = `dir` は gate ホスト上のパスです。
operator-cli-audit-list-summary = 新しい順。
operator-cli-audit-list-param-caller = 監査での表記。`token ops` や `player 100000001` など。
operator-cli-plugins-summary = サーバープラグイン。リージョンのすべてのサーバーに問い合わせます。
operator-cli-plugins-disable-summary = 再び有効にするか、そのサーバーが再起動するまで続きます。
operator-cli-plugins-reload-summary = プラグインのフォルダーを読み直します。新しいビルドが失敗したサーバーは古いものを使い続けます。
operator-cli-plugins-send-summary = `admin` からのメッセージとしてプラグインに届けます。
operator-cli-plugins-send-param-kind = `game` などのサーバー種別。省略すると、プラグインを実行するすべての種別です。
operator-cli-run-summary = コマンドを登録したゲームでコマンドラインを実行します。
operator-cli-shell-summary = Ctrl-D を押すまで Tab 補完付きでコマンドラインを入力します。テキストのみなので、スクリプトには `run` を使ってください。
operator-cli-shell-param-uid = `target` で変更するまで、各行がターゲットにするプレイヤー。
operator-cli-param-sdk = `login` と `logout` が呼ぶ sdk の公開 URL。例: `https://example.com`。
operator-cli-param-operator-file = `login` がオペレータートークンを保存する場所。省略時は `~/.config/open-shen/operator`。
operator-cli-param-operator-token = `<アカウント ID>:<トークン>` 形式のオペレータートークン。ファイルの代わりに送信されます。
operator-cli-login-summary = stdin から読んだパスワードで sdk にサインインし、リーフリージョンの admin がアカウント操作を行えるようにします。
operator-cli-logout-summary = sdk でオペレータートークンを終了し、そのファイルを削除します。

## Arguments

operator-cli-language-invalid = 「{ $text }」はこのビルドの言語ではありません。en-US や ja-JP のような BCP 47 タグを渡してください。
operator-cli-item-invalid = 「{ $text }」はアイテムスタックではありません。202:1000 のように ID:COUNT の形で書いてください。
operator-cli-time-invalid = 「{ $text }」は RFC 3339 の時刻ではありません（{ $error }）。2026-11-20T18:00:00Z のように書いてください。
operator-cli-condition-invalid = 「{ $text }」は条件ではありません。3:20,1 のように KIND:P,... の形で書いてください。
operator-cli-remap-invalid = 「{ $text }」はリマップではありません。SceneEntityInfo.entity_id=9 のように <Message>.<field>=<number> の形で書いてください。
operator-cli-endpoint-unparsed = エンドポイント「{ $endpoint }」は有効な URL ではありません（{ $error }）。
operator-cli-endpoint-userinfo = エンドポイントにユーザー名かパスワードが含まれており、本当のホストが隠れています。代わりに --token でトークンを渡してください。
operator-cli-endpoint-clear = エンドポイント「{ $endpoint }」ではトークンが平文で送信されます。リモートホストには https:// を使ってください。
operator-cli-endpoint-scheme = エンドポイント「{ $endpoint }」は http:// でも https:// でも始まっていません。https:// で始めてください。

## Errors

operator-cli-error = エラー：{ $message }
operator-cli-runtime-failed = 非同期ランタイムを起動できませんでした：{ $error }。
operator-cli-shell-text-only = シェルはテキストのみを出力します。JSON 出力には run を使ってください。
operator-cli-token-not-ascii = トークンは印字可能な ASCII である必要があります。余計な文字がないか確認してください。
operator-cli-endpoint-invalid = エンドポイントは有効な URL ではありません：{ $error }。
operator-cli-tls-failed = TLS の設定に失敗しました：{ $error }。
operator-cli-connect-failed = { $endpoint } に接続できませんでした：{ $error }。エンドポイントと、サーバーが動作しているかを確認してください。
operator-cli-password-unread = stdin からパスワードを読み取れませんでした：{ $error }。
operator-cli-password-missing = 標準入力にパスワードがありませんでした。パスワードを 1 行でパイプしてください。
operator-cli-import-not-export = { $file } はプレイヤーのエクスポートではありません（{ $error }）。player export が書き出したファイルを渡してください。
operator-cli-time-before-1970 = 時刻 { $time } は 1970 年より前です。それより後の時刻を渡してください。
operator-cli-read-failed = { $path } を読み取れませんでした：{ $error }。
operator-cli-write-failed = { $path } に書き込めませんでした：{ $error }。
operator-cli-sdk-missing = login と logout は sdk を呼びます。--sdk または OPEN_SHEN_SDK_URL に公開 URL を設定してください。
operator-cli-sdk-unreachable = { $url } の sdk に接続できませんでした: { $error }。
operator-cli-sdk-refused = sdk が拒否しました: { $error }
operator-cli-sdk-garbled = sdk の応答にオペレータートークンがありません。--sdk が sdk を指しているか確認してください。
operator-cli-operator-file-missing = オペレータートークンの保存先がありません。--operator-file または HOME を設定してください。
operator-cli-operator-expired = { $path } のオペレータートークンは期限切れのため、アカウント操作は署名なしで送られます。open-shen-cli login をもう一度実行してください。

## Replies

operator-cli-logged-in = アカウント { $id } として { $until } までサインインしました。リーフリージョン経由のアカウント操作にはその署名が付きます。
operator-cli-logged-out = サインアウトしました。オペレータートークンはもう何も署名しません。

operator-cli-global-mail-sent = 全体メール { $id } を送信しました。
operator-cli-global-mail-revoked = 全体メール { $id } はもう保存されていません。
operator-cli-calendar-removed = カレンダーに{ $kind ->
        [banner] バナースケジュール
        [battle-pass] 紀行シーズン
       *[activity] イベントスケジュール
    } { $id } はありません。
operator-cli-calendar-set-activity = カレンダーにイベント { $activity } のイベントスケジュール { $schedule } を設定しました。期間は { $begin } から { $end } です。
operator-cli-calendar-set-banner = カレンダーにバナー { $banner } のバナースケジュール { $schedule } を設定しました。期間は { $begin } から { $end } です。
operator-cli-calendar-set-battle-pass = カレンダーに紀行シーズン { $season }（スケジュール { $schedule }）を設定しました。期間は { $begin } から { $end } です。
operator-cli-banner-disabled = バナースケジュール { $schedule } のバナー { $banner } を無効にしました。
operator-cli-banner-enabled = バナースケジュール { $schedule } のバナー { $banner } を { $until } まで有効にしました。
operator-cli-dead-op-discarded = プレイヤー { $uid } のデッド操作 { $seq } を破棄しました。
operator-cli-maintenance-scheduled = リージョン { $region } のメンテナンスを { $begin } から { $end } に予定しました。
operator-cli-maintenance-scheduled-own = 管理サーバーのリージョンのメンテナンスを { $begin } から { $end } に予定しました。
operator-cli-maintenance-cleared = リージョン { $region } のメンテナンスを解除しました。
operator-cli-maintenance-cleared-own = 管理サーバーのリージョンのメンテナンスを解除しました。
operator-cli-imported = プレイヤー { $uid } をデータバージョン { $version } でインポートしました。
operator-cli-exported = プレイヤー { $uid } をデータバージョン { $version }、ブロック { $blocks } 個で { $file } にエクスポートしました。
operator-cli-permissions-unchanged = その権限セットを持つアカウントがなかったため、何も変わっていません。
operator-cli-permissions-replaced = { $accounts } 件のアカウントの権限セットを置き換えました。
operator-cli-account = { $id }  { $username }  [{ $permissions }]  停止期限 { $banned-until }  削除日時 { $deleted-at }
operator-cli-standing = { $uid }  停止期限 { $banned-until }  削除日時 { $deleted-at }  完全削除 { $purge-after } 以降
operator-cli-presence = { $uid }  { $state ->
        [online] オンライン
        [saving] 保存中
        [offline] オフライン
       *[logging-in] ログイン中
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  負荷 { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  種類 { $kind }  保留日時 { $parked-at }  { $reason }
operator-cli-dead-ops-none = 該当するデッド操作はありません。
operator-cli-dead-ops-more = デッド操作がまだある可能性があります。次のページは、同じグローバルオプションで { $command } を実行してください。
operator-cli-dead-op-queued = プレイヤー { $uid } のデッド操作 { $seq } は、すでに変更 { $change } としてキューに入っています。
operator-cli-dead-op-requeued = プレイヤー { $uid } のデッド操作 { $seq } を変更 { $change } としてキューに入れ直しました。
operator-cli-audit-none = 該当する監査行はありません。
operator-cli-audit-typed = 入力：{ $line }
operator-cli-audit-ran = 実行：{ $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  プラグインなし
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] 無効
        [faulted] 障害
       *[running] 実行中
    }  障害数 { $faults }  sha256 { $sha256 }  権限 [{ $grants }]
operator-cli-plugin-sandbox = ファイルシステム [{ $filesystem }]  ネットワーク [{ $network }]  環境変数 [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } を有効にしました。
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } を無効にしました。
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } を再読み込みしました。
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } が失敗しました: { $error }
operator-cli-plugin-nowhere = リージョンにプラグイン { $plugin } を実行しているサーバーはありません。
operator-cli-plugin-sent = メッセージを { $servers ->
       *[other] { $servers } 台のサーバー
    } に送信しました。

## Shell

operator-cli-editor-failed = 行エディターを起動できませんでした：{ $error }。
operator-cli-line-unread = 行を読み取れませんでした：{ $error }。
operator-cli-target = コマンドのターゲットは @{ $uid } です。
operator-cli-target-none = コマンドは記憶したプレイヤーをターゲットにしていません。記憶するには target <uid> と入力してください。
operator-cli-target-set = コマンドのターゲットを @{ $uid } にしました。
operator-cli-target-cleared = コマンドは記憶したプレイヤーをターゲットにしなくなりました。
operator-cli-target-invalid = uid、@<uid>、off のいずれかが必要ですが、「{ $word }」が入力されました。
operator-cli-wait-stopped = サーバーの待機をやめました。その行はまだ実行される可能性があります。
operator-cli-no-commands = このトークンはこのリージョンでコマンドを実行できません。
operator-cli-aliases = エイリアス：{ $aliases }。

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = プラグイン '{ $id }'（{ $name } { $version }）を有効にしますか? [y/N]
operator-plugin-requires = プラグイン '{ $id }' の実行には次の権限が必要です:
operator-plugin-grant-required = すべて付与しますか? [y/N]
operator-plugin-grant-optional = 任意の権限 { $node } も付与しますか? [y/N]
operator-plugin-sandbox = ファイルシステム、ネットワーク、環境変数（filesystem、network、env）へのアクセスはここでは提示しません。付与するには { $path } の [plugins.{ $id }.sandbox] を編集してください。
operator-plugin-declined = プラグイン '{ $id }' は無効のままです。次回の起動時にもう一度確認します。
operator-plugin-enabled = { $path } でプラグイン '{ $id }' を有効にしました。
operator-plugin-write-failed = { $path } に書き込めませんでした: { $error }。プラグイン '{ $id }' はサーバーが停止するまで動作し、次回の起動時にもう一度確認します。

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = このプロセスのサーバープラグインを一覧表示、有効化、無効化、または再読み込みします。
operator-plugin-console-list-summary = このプロセスの各プラグインを状態、障害数、権限とともに一覧表示します。
operator-plugin-console-enable-summary = このプロセスのプラグインを再び有効にします。
operator-plugin-console-disable-summary = このプロセスのプラグインを、有効にするかプロセスが再起動するまで無効にします。
operator-plugin-console-reload-summary = プラグインのフォルダーを読み直し、新しいビルドに切り替えます。
operator-plugin-console-entry = { $role }: { $id } { $version }、{ $state }、障害 { $faults } 件、権限: { $grants }
operator-plugin-console-running = 実行中
operator-plugin-console-off = 無効
operator-plugin-console-faulted = 障害で停止
operator-plugin-console-no-grants = なし
operator-plugin-console-none = このプロセスに読み込まれたプラグインはありません。
operator-plugin-console-enabled = { $role } でプラグイン '{ $id }' を有効にしました。
operator-plugin-console-disabled = { $role } でプラグイン '{ $id }' を無効にしました。
operator-plugin-console-reloaded = { $role } でプラグイン '{ $id }' を再読み込みしました。
operator-plugin-console-failed = { $role } のプラグイン '{ $id }' を再読み込みできませんでした: { $error }
operator-plugin-console-not-loaded = プラグイン '{ $id }' はこのプロセスに読み込まれていません。権限とともに [plugins] enabled に追加して再起動してください。ターミナルで起動したサーバーは有効にするか確認します。
operator-plugin-console-not-running = このプロセスで動作しているプラグイン '{ $id }' はありません。
operator-plugin-console-usage = 使い方: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
