### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Das Token fehlt oder ist ungültig. Sende eines der Tokens aus [[admin.tokens]] als Bearer-Token.
admin-server-bad-operator-token = Das Operator-Token besteht nicht aus Kontonummer und Anmeldetoken. Führe open-shen-cli login erneut aus.
admin-server-permission-denied = Dir fehlt die Berechtigung { $node }, die diese Anfrage braucht.
admin-server-region-needed = Diese Anfrage braucht eine Region. Nenne eine.
admin-server-bad-region = { $region } ist kein Regionsname. Ein Regionsname hat höchstens { $max } Kleinbuchstaben, Ziffern und Unterstriche, beginnt mit einem Buchstaben und ist nicht „global“.
admin-server-no-op = Die Anfrage nennt keine Operation.
admin-server-spawn-kind = Eine Erzeugung braucht eine Monster- oder Gadget-Art.
admin-server-product-kind = Die Produktart muss MCOIN, CARD oder BATTLE_PASS sein.
admin-server-map-category = Die Kartenkategorie muss CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS oder WORLD sein.
admin-server-force-finish = Force gilt nur für die Annahme eines Auftrags. Entferne force aus der Anfrage.
admin-server-quest-action = Eine Auftragsanfrage braucht eine accept- oder finish-Aktion.
admin-server-audit-kind = Ein Prüfergebnis braucht die Art Spitzname oder Signatur.
admin-server-rename-reason = Ein Zurücksetzen des Namens braucht als Grund eine IP-Sperrliste, eine Auftragsprüfung oder einen aktiven Grund.
admin-server-bad-server-kind = Keine Serverart heißt { $kind }. Die Arten sind { $kinds }.
admin-server-export-format = Der Export hat das Format { $format }, aber dieser Server liest das Format { $wanted }. Exportiere den Spieler erneut von einem Server, der das Format { $wanted } schreibt.
admin-server-bad-ip = { $ip } ist keine IP-Adresse. Schreibe eine IPv4- oder IPv6-Adresse, etwa 203.0.113.7.
admin-server-plugin-message-size = Eine Plugin-Nachricht fasst höchstens { $channel } Byte Kanal und { $payload } Byte Nutzlast. Sende eine kürzere.
