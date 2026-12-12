### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = No tienes el permiso { $node }, que esta solicitud necesita.
transport-admin-player-offline = El jugador { $uid } está desconectado. Este comando necesita un jugador conectado.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = No encontrado: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = El juego lo rechazó ({ $retcode }).
transport-admin-not-here = Este servidor de juego no tiene al jugador. Inténtalo de nuevo.
transport-admin-wrong-server = Esta solicitud no se ejecuta en este servidor.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = «{ $what }» no está disponible. Inténtalo más tarde.
# $what names a server kind or "command".
transport-admin-timeout = «{ $what }» no respondió a tiempo. Inténtalo más tarde.
transport-admin-internal = El servidor no pudo completar la solicitud: { $what }.
