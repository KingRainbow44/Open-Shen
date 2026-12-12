### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Listet die Befehle auf, die du ausführen darfst, oder beschreibt einen davon.
commands-target-summary = Merkt sich ein Ziel für die folgenden Befehle oder vergisst es.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } oder { $last }
commands-list-and = { $rest } und { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Meintest du { $names }?
commands-type-help = Gib help ein, um die Befehle aufzulisten.
commands-usage = Verwendung:
commands-expected-parameter = ein benannter Parameter
commands-and-more = { $shown } und { $more } weitere
commands-none = keine
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Der Rest dieser Antwort wurde nach { $messages ->
        [one] { $messages } Nachricht
       *[other] { $messages } Nachrichten
    } abgeschnitten.

## Parse errors

commands-error-unclosed-quote = Das Anführungszeichen, das hier beginnt, wird nie geschlossen.
commands-error-unknown-command = Es gibt keinen Befehl namens „{ $name }“.
commands-error-expected = Erwartet: { $expected }, erhalten: „{ $got }“.
commands-error-expected-at-end = Am Zeilenende erwartet: { $expected }.
commands-error-missing-target = Dieser Befehl braucht ein Ziel. Gib @s, eine UID oder einen Spitznamen ein oder merke dir eines mit target.
commands-error-not-a-number = Für { $name } wird eine ganze Zahl erwartet, erhalten: „{ $got }“.
commands-error-not-a-float = Für { $name } wird eine Zahl erwartet, erhalten: „{ $got }“.
commands-error-not-a-duration = Für { $name } wird eine Dauer erwartet, etwa { $examples }, erhalten: „{ $got }“.
commands-error-duration-too-long = „{ $got }“ ist länger als die erlaubten { $max } Sekunden.
commands-error-out-of-range = Der Wert für { $name } muss zwischen { $min } und { $max } liegen, erhalten: { $got }.
commands-error-unknown-choice = „{ $got }“ ist kein gültiger Wert für { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = „{ $got }“ ist keine gültige ID (Typ: { $noun }).
commands-error-no-such-id = Nicht gefunden: { $noun } mit der ID { $id }.
commands-error-no-such-name = Nicht gefunden: { $noun } namens „{ $name }“.
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = „{ $name }“ passt auf { $count } { $things }: { $candidates }. Gib die ID ein.
commands-error-bad-selector = „{ $got }“ ist kein Ziel. Gib @s, @a, @w, @<uid>, eine UID oder einen Spitznamen ein.
commands-error-self-needs-player = Nur ein Spieler kann @s als Ziel nutzen. Gib stattdessen eine UID oder einen Spitznamen ein.
commands-error-unknown-uid = Kein bekannter Spieler hat die UID { $uid }. Schreibe @{ $uid }, um sie trotzdem als Ziel zu nutzen.
commands-error-ambiguous-target = „{ $word }“ lässt sich sowohl als Ziel als auch als <{ $argument }> für das gemerkte Ziel lesen. Schreibe das Ziel als @<uid> oder @s.
commands-error-target-past-unknown = Dieser Server kann <{ $name }> nicht lesen und findet daher das Ziel in dieser Zeile nicht. Nenne das Ziel mit target oder dem Ziel der Anfrage und lass es aus der Zeile weg.
commands-error-player-past-unknown = „{ $word }“ steht nach <{ $name }>, das dieser Server nicht lesen kann, und kann daher nicht das Ziel sein. Setze es in Anführungszeichen, wenn es kein Spieler ist, oder lass es weg und nenne das Ziel mit target oder dem Ziel der Anfrage.
commands-error-bad-uid = „{ $got }“ ist keine gültige UID.
commands-error-no-such-player = Kein Online-Spieler heißt „{ $name }“.
commands-error-ambiguous-player = „{ $name }“ passt auf { $count } Online-Spieler: { $uids }. Gib stattdessen die UID ein.
commands-error-not-a-coordinate = Für { $axis } wird eine Koordinate erwartet, etwa 120, ~ oder ~-5, erhalten: „{ $got }“.
commands-error-short-position = Eine Position ist ein Spieler oder drei Koordinaten, x y z, erhalten: { $got ->
        [one] { $got } Koordinate
       *[other] { $got } Koordinaten
    }.
commands-error-many-as-position = „{ $got }“ bezeichnet mehr als einen Spieler, eine Position aber nur einen. Gib @<uid> oder einen Spitznamen ein.
commands-error-scene-after-player = Eine Szene darf nur auf drei Koordinaten, x y z, folgen, daher kann „{ $got }“ nicht auf einen Spieler folgen.
commands-error-too-long = { $name } ist { $chars } Zeichen lang und überschreitet die Grenze von { $max }.
commands-error-too-few = { $name } braucht mindestens { $min } Werte, erhalten: { $got }.
commands-error-incomplete = Der Befehl ist unvollständig.
commands-error-unexpected = Der Befehl endet vor „{ $got }“.
commands-error-unknown-parameter = Es gibt keinen Parameter namens „{ $got }“. Dieser Befehl nimmt { $params }.
commands-error-parameter-shaped = „{ $got }“ sieht wie ein benannter Parameter aus. Setze es in Anführungszeichen, um es als <{ $name }> zu verwenden.
commands-error-not-one-word = { $name } lässt sich nicht aus einem einzelnen Wort lesen.
commands-error-repeated-parameter = Der Parameter { $name } wurde zweimal angegeben, als „{ $first }“ und als „{ $second }“.
commands-error-no-such-page = Es gibt keine Seite { $page }. Gib help { $pages } für die letzte Seite ein.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Eine Position mit ~ geht von deiner eigenen aus, und die Konsole, die CLI und die Admin-API haben keine. Gib die Position als X Y Z ein.
commands-unresolved-unread = Deine Position konnte für ~ nicht gelesen werden. Gib die Position als X Y Z ein.
commands-unresolved-other-scene = Eine Position mit ~ wird in deiner Szene { $current } gelesen und kann daher nicht Szene { $scene } nennen. Lass die Szene weg oder gib die Position als X Y Z ein.
commands-unresolved-too-far = Eine Koordinate mit ~ überschreitet den größten Wert, den eine Koordinate fassen kann.
commands-unresolved-other-world = Spieler { $uid } ist nicht in deiner Welt, daher kann ~ ihn nicht platzieren. Hol ihn mit tp @{ $uid } @s zu dir.
commands-unresolved-offline = Spieler { $uid } ist offline. Dieser Befehl braucht einen Online-Spieler.

## A command reading an argument its own tree never gave it

commands-argument-missing = Der Befehl hat das Argument { $name } gelesen, das er nie erhalten hat.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = Der Befehl hat das Argument { $name } als { $wanted } gelesen, was es nicht ist.
commands-argument-as-int = ganze Zahl
commands-argument-as-u32 = ganze Zahl ab 0
commands-argument-as-float = Zahl
commands-argument-as-id = ID
commands-argument-as-ids = Liste von IDs
commands-argument-as-text = Text
commands-argument-as-words = Liste von Wörtern
commands-argument-as-position = Position
commands-argument-as-list = Liste

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } bis { $max }
commands-hint-float = eine Zahl
commands-hint-duration-open = { $min ->
        [one] { $min } Sekunde
       *[other] { $min } Sekunden
    } oder mehr, zum Beispiel 90 oder 2h
commands-hint-duration = { $min } bis { $max } Sekunden, zum Beispiel 90 oder 1m30s
commands-hint-lookup = { $noun }: Name oder ID
commands-hint-player = @s, @a, @w, eine UID oder ein Spitzname

## Help

commands-help-commands-page = Befehle (Seite { $page } von { $pages })
commands-help-permissions-page = Berechtigungen (Seite { $page } von { $pages })
commands-help-next-page = Gib help { $next } für die nächste Seite ein oder help <command> für Details.
commands-help-details = Gib help <command> für Details ein.
commands-help-aliases = Aliasse: { $aliases }.
commands-help-showing = { $shown } von { $paths } Pfaden werden angezeigt.
commands-help-narrow = Gib { $help } <subcommand> ein, um sie einzugrenzen.
commands-help-permission = Berechtigung: { $node }
commands-help-parameter = Parameter:
commands-help-targets-player = Zielt auf einen Spieler, online oder offline.
commands-help-targets-online = Zielt auf einen Online-Spieler.

## Running a line

commands-denied = Dir fehlt die Berechtigung { $node }, die dieser Befehl braucht.
commands-no-command = Es gibt keinen Befehl namens { $name }.
commands-target-set = Befehle zielen jetzt auf { $player }.
commands-target-cleared = Befehle zielen nicht mehr auf einen gemerkten Spieler.
commands-no-memory = Hier merkt sich nichts ein Ziel. Füge stattdessen jeder Zeile @<uid> hinzu.
commands-no-world = Ein Operator hat keine Welt für @w. Merke dir mit target einen Spieler, dann meint @w dessen Welt.
commands-no-world-typed = Ein Operator hat keine Welt für @w. Füge der Zeile stattdessen @<uid> hinzu.
commands-self-needs-player = Nur ein Spieler kann @s als Ziel nutzen. Füge der Zeile stattdessen @<uid> hinzu.
commands-needs-target = Dieser Befehl braucht ein Ziel. Füge der Zeile @<uid> hinzu.
commands-needs-target-remember = Dieser Befehl braucht ein Ziel. Füge der Zeile @<uid> hinzu oder merke dir eines mit target.
commands-nobody-online = Kein Spieler ist online.
commands-ran = Der Befehl wurde ausgeführt.
commands-failed = Der Befehl ist fehlgeschlagen.

## A line run for several players

commands-fan-ran-all = Der Befehl wurde für { $total } Spieler ausgeführt.
commands-fan-ran-some = Der Befehl wurde für { $ran } von { $total } Spielern ausgeführt.
commands-fan-failed-all = Der Befehl ist für alle { $total } Spieler fehlgeschlagen.
commands-fan-none-in-time = Kein Spieler hat den Befehl rechtzeitig bestätigt.
commands-fan-late = Spieler { $uid } hat nicht rechtzeitig geantwortet. Der Befehl kann dort noch abgeschlossen werden; prüfe das, bevor du ihn erneut ausführst.
commands-fan-unsent = Die Zeit für den Befehl lief ab, bevor er Spieler { $uid } erreichte. Führe ihn für diesen Spieler erneut aus.
commands-fan-player = Spieler { $uid }:
commands-fan-more = ...und { $more } weitere.

## Permission changes

commands-account-set = Konto { $id } hat jetzt { $set }.
commands-account-gap = Der Knoten { $node } gewährt keinen seiner Unterbefehle. Füge { $grant } hinzu, um genau diese zu gewähren.
commands-account-replaced = Die Berechtigungen von { $count ->
        [one] { $count } Konto
       *[other] { $count } Konten
    } wurden ersetzt.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] Abgrundkrieg-Stufe
   *[other] Abgrundkrieg-Stufen
}
commands-noun-activity = { $count ->
    [one] Event
   *[other] Events
}
commands-noun-amusement-stage = { $count ->
    [one] Vergnügungsetappe
   *[other] Vergnügungsetappen
}
commands-noun-avatar = { $count ->
    [one] Figur
   *[other] Figuren
}
commands-noun-catchable-monster = { $count ->
    [one] Monster
   *[other] Monster
}
commands-noun-chess-map = { $count ->
    [one] Schachkarte
   *[other] Schachkarten
}
commands-noun-daily-task = { $count ->
    [one] tägliche Kommission
   *[other] tägliche Kommissionen
}
commands-noun-drop-tag = { $count ->
    [one] Beute-Tag
   *[other] Beute-Tags
}
commands-noun-dungeon = { $count ->
    [one] Sphäre
   *[other] Sphären
}
commands-noun-effigy2-level = { $count ->
    [one] Bildnis-Stufe
   *[other] Bildnis-Stufen
}
commands-noun-effigy-challenge = { $count ->
    [one] Bildnis-Herausforderung
   *[other] Bildnis-Herausforderungen
}
commands-noun-expedition-path = { $count ->
    [one] Expeditionsroute
   *[other] Expeditionsrouten
}
commands-noun-explore-area = { $count ->
    [one] Erkundungsgebiet
   *[other] Erkundungsgebiete
}
commands-noun-fish-bait = { $count ->
    [one] Köder
   *[other] Köder
}
commands-noun-fungus = { $count ->
    [one] Pilz
   *[other] Pilze
}
commands-noun-fungus-cultivate = { $count ->
    [one] Pilzzucht
   *[other] Pilzzuchten
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] Pilz-Handlungssphäre
   *[other] Pilz-Handlungssphären
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] Pilz-Trainingssphäre
   *[other] Pilz-Trainingssphären
}
commands-noun-gadget = { $count ->
    [one] Gadget
   *[other] Gadgets
}
commands-noun-gallery = { $count ->
    [one] Galerie
   *[other] Galerien
}
commands-noun-gcg-card = { $count ->
    [one] Karte
   *[other] Karten
}
commands-noun-gcg-char = { $count ->
    [one] Figurenkarte
   *[other] Figurenkarten
}
commands-noun-gcg-guest = { $count ->
    [one] Kartenspiel-Gast
   *[other] Kartenspiel-Gäste
}
commands-noun-gcg-level = { $count ->
    [one] Kartenspiel-Stufe
   *[other] Kartenspiel-Stufen
}
commands-noun-group = { $count ->
    [one] Gruppe
   *[other] Gruppen
}
commands-noun-group-config = { $count ->
    [one] Gruppenkonfiguration
   *[other] Gruppenkonfigurationen
}
commands-noun-group-link = { $count ->
    [one] Gruppenverknüpfung
   *[other] Gruppenverknüpfungen
}
commands-noun-group-var = { $count ->
    [one] Gruppenvariable
   *[other] Gruppenvariablen
}
commands-noun-hide-and-seek-map = { $count ->
    [one] Versteckspiel-Karte
   *[other] Versteckspiel-Karten
}
commands-noun-home-module = { $count ->
    [one] Reich-Modul
   *[other] Reich-Module
}
commands-noun-irodori-level = { $count ->
    [one] Irodori-Stufe
   *[other] Irodori-Stufen
}
commands-noun-irodori-theme = { $count ->
    [one] Irodori-Thema
   *[other] Irodori-Themen
}
commands-noun-item = { $count ->
    [one] Gegenstand
   *[other] Gegenstände
}
commands-noun-level-tag = { $count ->
    [one] Level-Tag
   *[other] Level-Tags
}
commands-noun-main-quest = { $count ->
    [one] Hauptauftrag
   *[other] Hauptaufträge
}
commands-noun-monster = { $count ->
    [one] Monster
   *[other] Monster
}
commands-noun-monster-affix = { $count ->
    [one] Monster-Affix
   *[other] Monster-Affixe
}
commands-noun-mp-play = { $count ->
    [one] Mehrspieler-Spiel
   *[other] Mehrspieler-Spiele
}
commands-noun-open-state = { $count ->
    [one] Freischaltung
   *[other] Freischaltungen
}
commands-noun-point = { $count ->
    [one] Punkt
   *[other] Punkte
}
commands-noun-product-card = { $count ->
    [one] Kartenprodukt
   *[other] Kartenprodukte
}
commands-noun-product-mcoin = { $count ->
    [one] Schöpfungskristall-Produkt
   *[other] Schöpfungskristall-Produkte
}
commands-noun-quest = { $count ->
    [one] Auftrag
   *[other] Aufträge
}
commands-noun-rand-task = { $count ->
    [one] Zufallsaufgabe
   *[other] Zufallsaufgaben
}
commands-noun-ranked-gallery = { $count ->
    [one] Ranglisten-Galerie
   *[other] Ranglisten-Galerien
}
commands-noun-running-quest = { $count ->
    [one] Auftrag
   *[other] Aufträge
}
commands-noun-scene = { $count ->
    [one] Szene
   *[other] Szenen
}
commands-noun-server-buff = { $count ->
    [one] Server-Buff
   *[other] Server-Buffs
}
commands-noun-slab-dungeon = { $count ->
    [one] Tafel-Sphäre
   *[other] Tafel-Sphären
}
commands-noun-spawnable-gadget = { $count ->
    [one] Gadget
   *[other] Gadgets
}
commands-noun-suite = { $count ->
    [one] Suite
   *[other] Suiten
}
commands-noun-talk = { $count ->
    [one] Dialog
   *[other] Dialoge
}
commands-noun-vintage-hunt = { $count ->
    [one] Vintage-Jagd
   *[other] Vintage-Jagden
}
commands-noun-unknown = { $count ->
    [one] Wert
   *[other] Werte
}
