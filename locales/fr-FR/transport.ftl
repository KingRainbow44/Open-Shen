### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = Vous n'avez pas la permission { $node }, nécessaire à cette requête.
transport-admin-player-offline = Le joueur { $uid } est hors ligne. Cette commande a besoin d'un joueur en ligne.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Introuvable : { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = Le jeu l'a refusé ({ $retcode }).
transport-admin-not-here = Ce serveur de jeu ne détient pas le joueur. Réessayez.
transport-admin-wrong-server = Cette requête ne s'exécute pas sur ce serveur.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = « { $what } » est indisponible. Réessayez plus tard.
# $what names a server kind or "command".
transport-admin-timeout = « { $what } » n'a pas répondu à temps. Réessayez plus tard.
transport-admin-internal = Le serveur n'a pas pu terminer la requête : { $what }.
