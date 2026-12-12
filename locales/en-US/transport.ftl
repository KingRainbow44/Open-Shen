## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = You do not have the permission { $node }, which this request needs.
transport-admin-player-offline = Player { $uid } is offline. This command needs an online player.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = There is no { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = The game refused it ({ $retcode }).
transport-admin-not-here = This game server does not hold the player. Try again.
transport-admin-wrong-server = This request does not run on this server.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = The { $what } is unavailable. Try again later.
# $what names a server kind or "command".
transport-admin-timeout = The { $what } did not answer in time. Try again later.
transport-admin-internal = The server failed to finish the request: { $what }.
