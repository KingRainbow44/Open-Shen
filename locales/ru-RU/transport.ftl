### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = У вас нет разрешения { $node }, которое требуется для этого запроса.
transport-admin-player-offline = Игрок { $uid } не в сети. Этой команде нужен игрок в сети.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Не найдено: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = Игра отклонила запрос ({ $retcode }).
transport-admin-not-here = Этот игровой сервер не держит этого игрока. Повторите попытку.
transport-admin-wrong-server = Этот запрос не выполняется на этом сервере.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = Недоступно: «{ $what }». Повторите попытку позже.
# $what names a server kind or "command".
transport-admin-timeout = Нет ответа вовремя: «{ $what }». Повторите попытку позже.
transport-admin-internal = Сервер не смог завершить запрос: { $what }.
