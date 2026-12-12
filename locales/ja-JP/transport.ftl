### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = このリクエストに必要な権限 { $node } がありません。
transport-admin-player-offline = プレイヤー { $uid } はオフラインです。このコマンドにはオンラインのプレイヤーが必要です。
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = { $what } は存在しません。
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = ゲームに拒否されました（{ $retcode }）。
transport-admin-not-here = このゲームサーバーにはそのプレイヤーがいません。再試行してください。
transport-admin-wrong-server = このリクエストはこのサーバーでは実行されません。
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = { $what } を利用できません。しばらくしてから再試行してください。
# $what names a server kind or "command".
transport-admin-timeout = { $what } が時間内に応答しませんでした。しばらくしてから再試行してください。
transport-admin-internal = サーバーはリクエストを完了できませんでした：{ $what }。
