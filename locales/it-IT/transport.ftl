### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = Non hai il permesso { $node }, necessario per questa richiesta.
transport-admin-player-offline = Il giocatore { $uid } è offline. Questo comando richiede un giocatore online.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Non trovato: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = Il gioco l'ha rifiutato ({ $retcode }).
transport-admin-not-here = Questo server di gioco non ospita il giocatore. Riprova.
transport-admin-wrong-server = Questa richiesta non viene eseguita su questo server.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = «{ $what }» non è disponibile. Riprova più tardi.
# $what names a server kind or "command".
transport-admin-timeout = «{ $what }» non ha risposto in tempo. Riprova più tardi.
transport-admin-internal = Il server non è riuscito a completare la richiesta: { $what }.
