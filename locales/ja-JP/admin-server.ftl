### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = トークンがないか、無効です。[[admin.tokens]] にあるトークンのいずれかを Bearer トークンとして送信してください。
admin-server-bad-operator-token = オペレータートークンがアカウント ID とログイントークンの形式ではありません。open-shen-cli login をもう一度実行してください。
admin-server-permission-denied = このリクエストに必要な権限 { $node } がありません。
admin-server-region-needed = このリクエストにはリージョンが必要です。指定してください。
admin-server-bad-region = { $region } はリージョン名ではありません。リージョン名は小文字、数字、アンダースコアの { $max } 文字以内で、英字で始まり、「global」以外である必要があります。
admin-server-no-op = リクエストに操作が指定されていません。
admin-server-spawn-kind = スポーンには魔物またはギミックの種類が必要です。
admin-server-product-kind = 商品の種類は MCOIN、CARD、BATTLE_PASS のいずれかにしてください。
admin-server-map-category = マップのカテゴリーは CATEGORY_ALL、WAYPOINTS、STATUES、DOMAINS、WORLD のいずれかにしてください。
admin-server-force-finish = force は任務の受注にのみ使えます。リクエストから force を外してください。
admin-server-quest-action = 任務のリクエストには accept または finish の操作が必要です。
admin-server-audit-kind = 審査結果にはニックネームまたは署名の種類が必要です。
admin-server-rename-reason = 名前のリセットには IP ブラックリスト、任務審査、能動的のいずれかの理由が必要です。
admin-server-bad-server-kind = { $kind } というサーバーの種類はありません。種類は { $kinds } です。
admin-server-export-format = エクスポートの形式は { $format } ですが、このサーバーが読めるのは形式 { $wanted } です。形式 { $wanted } を書き出すサーバーからプレイヤーをエクスポートし直してください。
admin-server-bad-ip = { $ip } は IP アドレスではありません。203.0.113.7 のような IPv4 または IPv6 アドレスを書いてください。
admin-server-plugin-message-size = プラグインメッセージはチャンネル { $channel } バイト、ペイロード { $payload } バイトまでです。短いものを送ってください。
