### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = 你没有此请求所需的权限 { $node }。
transport-admin-player-offline = 玩家 { $uid } 已离线。此命令需要一名在线玩家。
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = 不存在 { $what }。
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = 游戏拒绝了该请求（{ $retcode }）。
transport-admin-not-here = 此游戏服务器上没有该玩家。请重试。
transport-admin-wrong-server = 此请求不在此服务器上运行。
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = { $what } 不可用。请稍后重试。
# $what names a server kind or "command".
transport-admin-timeout = { $what } 未及时应答。请稍后重试。
transport-admin-internal = 服务器未能完成该请求：{ $what }。
