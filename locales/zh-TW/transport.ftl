### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = 你沒有此請求所需的權限 { $node }。
transport-admin-player-offline = 玩家 { $uid } 已離線。此指令需要一名線上玩家。
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = 不存在 { $what }。
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = 遊戲拒絕了此請求（{ $retcode }）。
transport-admin-not-here = 此遊戲伺服器上沒有該玩家。請重試。
transport-admin-wrong-server = 此請求不在此伺服器上執行。
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = { $what } 無法使用。請稍後重試。
# $what names a server kind or "command".
transport-admin-timeout = { $what } 未及時回應。請稍後重試。
transport-admin-internal = 伺服器未能完成此請求：{ $what }。
