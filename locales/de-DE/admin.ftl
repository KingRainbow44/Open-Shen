### Machine draft. Review it in Crowdin before trusting it.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Dieses Spiel hat keinen Befehl namens { $command }.
admin-out-of-bounds = { $what } muss zwischen { $min } und { $max } liegen.
admin-bound-count = Die Anzahl
admin-bound-ahead = Der Abstand nach vorn
admin-bound-level = Die Stufe
admin-unknown-prop = Keine Spielereigenschaft heißt { $prop }.
admin-wrong-server = Diese Operation läuft nicht auf einem Spielserver.
admin-spawn-failed = Erzeugung { $nth } von { $count } ist fehlgeschlagen, daher wurde keine behalten: { $error }.
admin-spawn-unknown-kind = Erzeugungsart { $kind } ist unbekannt

admin-gave = Spieler { $uid } hat { $count }× Gegenstand { $item } erhalten.
admin-gave-capped = Spieler { $uid } hat { $count }× Gegenstand { $item } erhalten. Ein Limit hat { $cut } weitere zurückgehalten.
admin-teleport-unreachable-home = Szene { $scene } liegt im Reich von Spieler { $owner }, das ein Teleport nicht erreichen kann.
admin-teleport-unreachable-world = Szene { $scene } liegt in der Welt von Spieler { $owner }, die ein Teleport nicht erreichen kann.
admin-teleported-born = Spieler { $uid } wurde zum Startpunkt von Szene { $scene } teleportiert.
admin-teleported = Spieler { $uid } wurde nach ({ $x }, { $y }, { $z }) in Szene { $scene } teleportiert.
admin-teleport-target-away = Spieler { $target } ist offline oder auf einem anderen Spielserver, daher kann Spieler { $uid } nicht zu ihm teleportiert werden.
admin-teleport-target-loading = Spieler { $target } lädt noch eine Szene, daher kann Spieler { $uid } noch nicht zu ihm teleportiert werden. Versuche es gleich noch einmal.
admin-teleport-target-no-spot = Spieler { $target } hat keine Position, die der Server lesen kann, daher kann Spieler { $uid } nicht zu ihm teleportiert werden.
admin-spawned-monster = { $count }× Monster { $id } erzeugt.
admin-spawned-gadget = { $count }× Gadget { $id } erzeugt.
admin-prop-set = { $prop } von Spieler { $uid } auf { $value } gesetzt.
admin-godmode-on = Die Figuren von Spieler { $uid } nehmen jetzt keinen Schaden mehr.
admin-godmode-off = Die Figuren von Spieler { $uid } nehmen wieder Schaden.
admin-healed = { $avatars ->
        [one] { $avatars } Figur
       *[other] { $avatars } Figuren
    } geheilt.
admin-map-unlocked = { $points ->
        [one] { $points } Punkt
       *[other] { $points } Punkte
    }, { $areas ->
        [one] { $areas } Gebiet
       *[other] { $areas } Gebiete
    } und { $map-areas ->
        [one] { $map-areas } Kartenbereich
       *[other] { $map-areas } Kartenbereiche
    } freigeschaltet.
admin-map-bad-category = Die Kartenkategorie muss all, waypoints, statues, domains oder world sein.
admin-product-bad-kind = Die Produktart muss mcoin, card oder battle-pass sein.
admin-product-battle-pass = Spieler { $uid } hat den bezahlten Battle Pass erhalten.
admin-product-mcoin = Spieler { $uid } hat das Schöpfungskristall-Produkt { $product } erhalten.
admin-product-card = Spieler { $uid } hat das Kartenprodukt { $product } erhalten.
admin-product-no-shop = Dieses Spiel wurde ohne Shop gebaut und gewährt daher keine Produkte.
admin-world-failed = der Befehl ist in der Welt fehlgeschlagen
admin-quest-report-stopped = der Auftragsbericht wurde beendet, bevor er antwortete

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Kein Auftrag hat die ID { $quest }.
admin-quest-unknown-main = Kein Hauptauftrag hat die ID { $main }.
admin-quest-blocked = Hauptauftrag { $main } kann auf diesem Server nicht starten ({ $reasons }). Füge force hinzu, um ihn trotzdem anzunehmen.
admin-quest-exists = Auftrag { $quest } steht bereits in der Auftragsliste.
admin-quest-not-live = Auftrag { $quest } läuft nicht und kann daher nicht abgeschlossen werden.
admin-quest-main-never-started = Hauptauftrag { $main } wurde nie gestartet.
admin-quest-main-ended = Hauptauftrag { $main } ist beendet.
admin-quest-conds-not-met = Die Annahmebedingungen von Auftrag { $quest } sind nicht erfüllt.
admin-quest-start-rolled-back = Auftrag { $quest } wurde beim Start zurückgesetzt; er wird beim nächsten Betreten einer Szene erneut versucht.
admin-quest-single-mode = Auftrag { $quest } läuft nur außerhalb des Koop-Modus. Verlasse den Koop-Modus und versuche es erneut.
admin-quest-main-done = Hauptauftrag { $main } ist bereits abgeschlossen und wiederholt sich nicht.
admin-quest-coop-point = Auftrag { $quest } gehört nicht zum aktuellen Koop-Punkt.
admin-quest-not-rewind = Auftrag { $quest } ist kein Rücksprung-Schritt.
admin-quest-no-content = Auftrag { $quest } hat keine Bedingung { $index }; die Liste enthält { $len }.
admin-quest-settled = Auftrag { $quest } ist beim Start von selbst in den Zustand { $state } übergegangen.
admin-quest-block-no-steps = er hat keine Schritte
admin-quest-block-no-accept-data = Schritt { $quest } hat keine Annahmedaten
admin-quest-block-no-finish-data = Schritt { $quest } hat keine Abschlussdaten
admin-quest-block-no-exhibition-data = Ausstellung { $id } hat keine Daten
admin-quest-block-unknown-type = dieser Server kann { $name } nicht lesen
admin-quest-block-unsupported = dieser Server führt { $handler } nicht aus
admin-quest-block-needs-plugin = { $handler } braucht das Plugin { $plugin }
admin-quest-accepted = Auftrag { $quest } angenommen.
admin-quest-rewind-no-row = Auftrag { $quest } ist ein Rücksprung-Schritt ohne Annahmezeile, daher verwirft ihn ein erneuter Login oder ein Zurücksetzen.
admin-quest-rewind-conds-fail = Auftrag { $quest } ist ein Rücksprung-Schritt, dessen Annahmebedingungen nicht erfüllt sind, daher verwirft ihn ein erneuter Login oder ein Zurücksetzen.
admin-quest-finished = Auftrag { $quest } abgeschlossen.
admin-quest-not-running-fail = Auftrag { $quest } läuft nicht und kann daher nicht fehlschlagen.
admin-quest-failed = Auftrag { $quest } als fehlgeschlagen markiert.
admin-quest-main-cleared = Hauptauftrag { $main } gelöscht.
admin-quest-main-finished = Hauptauftrag { $main } abgeschlossen.
admin-quest-main-already-finished = Hauptauftrag { $main } war bereits abgeschlossen.
admin-quest-main-not-finished = Hauptauftrag { $main } wurde nicht abgeschlossen, weil ein Schritt die Annahme oder den Abschluss verweigert hat.
admin-quest-main-ended-rollback = Hauptauftrag { $main } ist beendet, daher startet ihn nur quest clear neu.
admin-quest-main-rolled-back = Hauptauftrag { $main } zurückgesetzt.
admin-quest-main-rolled-back-dropped = Hauptauftrag { $main } zurückgesetzt und dann verworfen, weil kein Schritt erneut angenommen wurde.
admin-quest-bad-action = Die Auftragsaktion muss accept, finish, fail, clear, finish-parent, rollback, var, global, state oder content sein.
admin-quest-bad-state = Der Auftragszustand muss unstarted, running, finished oder failed sein.
admin-quest-not-running-state = Auftrag { $quest } läuft nicht und kann daher nicht auf { $state } gesetzt werden.
admin-quest-state-set = Auftrag { $quest } auf { $state } gesetzt.
admin-quest-bad-list = Die Bedingungsliste muss finish oder fail sein.
admin-quest-negative-progress = Der Fortschritt muss 0 oder mehr sein, nicht { $value }.
admin-quest-not-running-progress = Auftrag { $quest } läuft nicht, daher kann sein Fortschritt nicht gesetzt werden.
admin-quest-no-list-content = Auftrag { $quest } hat keine { $list }-Bedingung { $index }; seine { $list }-Liste enthält { $len }.
admin-quest-content-set = { $list }-Bedingung { $index } von Auftrag { $quest } auf { $progress } gesetzt.
admin-quest-no-var = Hauptauftrag { $main } hat keine Auftragsvariable { $index }.
admin-quest-var-set = Auftragsvariable { $index } von Hauptauftrag { $main } auf { $value } gesetzt.
admin-quest-unknown-global = Keine globale Auftragsvariable hat die ID { $key }.
admin-quest-global-set = Globale Auftragsvariable { $key } auf { $value } gesetzt.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Das Token fehlt oder ist ungültig. Sende eines der Tokens aus [[admin.tokens]] als Bearer-Token.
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
