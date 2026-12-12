### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = Dir fehlt die Berechtigung { $node }, die diese Anfrage braucht.
transport-admin-player-offline = Spieler { $uid } ist offline. Dieser Befehl braucht einen Online-Spieler.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Nicht gefunden: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = Das Spiel hat es abgelehnt ({ $retcode }).
transport-admin-not-here = Dieser Spielserver hält den Spieler nicht. Versuche es erneut.
transport-admin-wrong-server = Diese Anfrage läuft nicht auf diesem Server.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = „{ $what }“ ist nicht verfügbar. Versuche es später erneut.
# $what names a server kind or "command".
transport-admin-timeout = „{ $what }“ hat nicht rechtzeitig geantwortet. Versuche es später erneut.
transport-admin-internal = Der Server konnte die Anfrage nicht abschließen: { $what }.
