### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Operator-Befehle gegen den Admin-Server einer Region.
operator-cli-param-endpoint = `https://` nutzt TLS; einfaches `http://` erreicht nur eine Loopback-Adresse.
operator-cli-param-token = Nutze lieber die Variable: Ein Argument taucht in Prozesslisten auf.
operator-cli-param-ca = Ein PEM-Zertifikat, dem neben den Systemwurzeln vertraut wird, etwa das `cert.pem` des Servers.
operator-cli-param-region = Eine andere Region als die des Admin-Servers.
operator-cli-param-language = Die Sprache von Hilfe und Meldungen dieses Tools, ein BCP-47-Tag wie `ja-JP`. Antworten kommen in der `[admin] language` des Admin-Servers.
operator-cli-account-create-summary = Das Passwort ist eine Zeile von stdin, nie ein Argument.
operator-cli-account-permissions-replace-summary = Jedes Konto, das genau FROM hat, bekommt TO.
operator-cli-account-ban-summary = Dauerhaft ohne `--until`.
operator-cli-account-ban-param-reason = Der 7.2-Client zeigt nur seine eigenen Codes an, etwa `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: die aktuelle Szene.
operator-cli-player-quest-param-force = Nimmt über die Startbarkeitsprüfung hinweg an; bei einem Abschluss abgelehnt.
operator-cli-player-mail-param-item-limit-type = Der Gegenstandslimit-Typ, unter dem die Abholung zählt; 0, keiner, wie bei offiziellen muip-Mails.
operator-cli-player-audit-result-summary = Ein Moderationsurteil über den Spitznamen oder die Signatur, die der Spieler gesetzt hat.
operator-cli-player-rename-audit-result-summary = Ein Moderationsurteil über die Gegenstandsumbenennung, die `rename_id` nennt und die als `name` wartet.
operator-cli-player-rename-reset-summary = Löscht den gesetzten Namen der Figur; der Grund wählt die Mail.
operator-cli-player-charge-back-summary = `currency` ist ihre Gegenstands-ID; das Guthaben darf unter null fallen.
operator-cli-player-ban-summary = Dauerhaft ohne `--until`.
operator-cli-player-ban-param-reason = Der 7.2-Client zeigt nur seine eigenen Codes an, etwa `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = Der letzte Speicherstand; ungespeicherte Änderungen eines Online-Spielers fehlen darin.
operator-cli-player-import-summary = Ersetzt den gesamten gespeicherten Spieler; er muss offline sein.
operator-cli-server-list-param-kind = Eine Serverart wie `game`; jede Art, wenn weggelassen.
operator-cli-server-quest-report-summary = Der Live-Auftragsbericht eines Spiels, ohne `--server` der des niedrigsten laufenden.
operator-cli-server-quest-report-param-main = Ein Hauptauftrag; jeder, wenn weggelassen.
operator-cli-mail-global-send-param-begin = Der Sendezeitpunkt, wenn weggelassen.
operator-cli-mail-global-send-param-created-before = Konten, die zu oder nach diesem Zeitpunkt erstellt wurden, bekommen die Mail nie; der Sendezeitpunkt, wenn weggelassen.
operator-cli-activity-calendar-disable-banner-summary = Setzt einen Bannereintrag, der jetzt endet; `remove banner` stellt die Vorgabe eines dauerhaften wieder her.
operator-cli-activity-calendar-enable-banner-summary = Setzt einen Bannereintrag von jetzt bis `--end`, ohne Angabe bis 2031-01-01 UTC.
operator-cli-activity-calendar-remove-summary = Entfernt den Eintrag dieser Art und ID; der Zeitplan eines dauerhaften Banners öffnet wieder seine Vorgabe.
operator-cli-activity-calendar-remove-param-id = Die Zeitplan-ID, bei einem `battle-pass`-Eintrag die Saison-ID.
operator-cli-activity-calendar-set-summary = Fügt dem Kalender der Region einen Eintrag hinzu oder ersetzt den mit derselben Art und ID.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, ein `NewActivityCondType`-Code und seine Parameter; jede muss erfüllt sein.
operator-cli-activity-calendar-set-banner-summary = Lässt eine Zeile aus `Server/GachaScheduleConfig.json` unter einer Zeitplan-ID von BEGIN bis END laufen.
operator-cli-activity-calendar-set-banner-param-schedule-id = Die `gacha_schedule_id`, die der Client sendet; nimm für jeden Lauf eine neue. Die `permanentScheduleId` einer Zeile ersetzt ihr dauerhaftes Banner.
operator-cli-activity-calendar-set-banner-param-banner-id = Die `id` der Zeile in `Server/GachaScheduleConfig.json` des Pakets.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, etwa `2026-11-20T18:00:00Z`; das Banner öffnet zu dieser Zeit.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; das Banner schließt zu dieser Zeit. Ein bereits vergangenes Ende schließt den Zeitplan sofort.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` für eine Spielerstufe, `4:QUEST` für eine abgeschlossene Quest; jede muss erfüllt sein.
operator-cli-activity-calendar-set-banner-param-payload = Das kodierte `BannerOverridesBin`, unverändert gesendet; ohne es die Listen der Zeile.
operator-cli-offline-op-dead-list-param-limit = dbgate listet höchstens 100 pro Seite.
operator-cli-offline-op-dead-list-param-after-uid = Der Cursor, den eine volle Seite zuletzt ausgibt.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, wie in `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` ist ein Pfad auf den Gate-Hosts.
operator-cli-audit-list-summary = Neueste zuerst.
operator-cli-audit-list-param-caller = Die Prüfform, etwa `token ops` oder `player 100000001`.
operator-cli-plugins-summary = Server-Plugins, abgefragt bei jedem Server der Region.
operator-cli-plugins-disable-summary = Bis es wieder aktiviert wird oder sein Server neu startet.
operator-cli-plugins-reload-summary = Liest den Ordner des Plugins neu ein; ein Server, dessen neuer Build fehlschlägt, behält den alten.
operator-cli-plugins-send-summary = Wird dem Plugin als Nachricht von `admin` zugestellt.
operator-cli-plugins-send-param-kind = Eine Serverart wie `game`; ohne Angabe jede Art, die Plugins ausführt.
operator-cli-run-summary = Führt eine Befehlszeile auf einem Spiel aus, das sie registriert hat.
operator-cli-shell-summary = Gibt Befehlszeilen mit Tab-Vervollständigung ein, bis Strg-D; nur Text, Skripte nutzen daher `run`.
operator-cli-shell-param-uid = Der Spieler, auf den Zeilen zielen, bis `target` ihn ändert.
operator-cli-param-sdk = Die öffentliche URL des sdk, die `login` und `logout` aufrufen, etwa `https://example.com`.
operator-cli-param-operator-file = Wo `login` das Operator-Token ablegt; ohne Angabe `~/.config/open-shen/operator`.
operator-cli-param-operator-token = Ein Operator-Token als `<Konto-ID>:<Token>`, das statt dem der Datei gesendet wird.
operator-cli-login-summary = Meldet sich mit dem Passwort aus stdin beim sdk an, damit der Admin einer Leaf-Region Kontoaufrufe machen kann.
operator-cli-logout-summary = Beendet das Operator-Token beim sdk und entfernt seine Datei.

## Arguments

operator-cli-language-invalid = „{ $text }“ ist keine Sprache dieses Builds. Gib ein BCP-47-Tag wie en-US oder ja-JP an.
operator-cli-item-invalid = „{ $text }“ ist kein Gegenstandsstapel. Schreibe ihn als ID:COUNT, wie in 202:1000.
operator-cli-time-invalid = „{ $text }“ ist keine RFC-3339-Zeit ({ $error }). Schreibe sie wie in 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = „{ $text }“ ist keine Bedingung. Schreibe sie als KIND:P,..., wie in 3:20,1.
operator-cli-remap-invalid = „{ $text }“ ist kein Remap. Schreibe ihn als <Message>.<field>=<number>, wie in SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = Der Endpunkt „{ $endpoint }“ ist keine gültige URL ({ $error }).
operator-cli-endpoint-userinfo = Der Endpunkt enthält einen Benutzernamen oder ein Passwort, was den echten Host verbirgt. Übergib das Token stattdessen mit --token.
operator-cli-endpoint-clear = Der Endpunkt „{ $endpoint }“ würde das Token im Klartext senden. Nutze https:// für einen entfernten Host.
operator-cli-endpoint-scheme = Der Endpunkt „{ $endpoint }“ beginnt weder mit http:// noch mit https://. Beginne ihn mit https://.

## Errors

operator-cli-error = Fehler: { $message }
operator-cli-runtime-failed = Die asynchrone Laufzeit ist nicht gestartet: { $error }.
operator-cli-shell-text-only = Die Shell gibt nur Text aus. Nutze run für JSON-Ausgabe.
operator-cli-token-not-ascii = Das Token muss druckbares ASCII sein. Prüfe es auf überzählige Zeichen.
operator-cli-endpoint-invalid = Der Endpunkt ist keine gültige URL: { $error }.
operator-cli-tls-failed = Die TLS-Einrichtung ist fehlgeschlagen: { $error }.
operator-cli-connect-failed = Keine Verbindung zu { $endpoint }: { $error }. Prüfe den Endpunkt und ob der Server läuft.
operator-cli-password-unread = Das Passwort konnte nicht von stdin gelesen werden: { $error }.
operator-cli-password-missing = Die Standardeingabe enthielt kein Passwort. Leite das Passwort in einer Zeile ein.
operator-cli-import-not-export = { $file } ist kein Spielerexport ({ $error }). Übergib eine Datei, die player export geschrieben hat.
operator-cli-time-before-1970 = Die Zeit { $time } liegt vor 1970. Gib eine spätere Zeit an.
operator-cli-read-failed = { $path } konnte nicht gelesen werden: { $error }.
operator-cli-write-failed = { $path } konnte nicht geschrieben werden: { $error }.
operator-cli-sdk-missing = login und logout rufen das sdk auf. Setze --sdk oder OPEN_SHEN_SDK_URL auf seine öffentliche URL.
operator-cli-sdk-unreachable = Das sdk unter { $url } war nicht erreichbar: { $error }.
operator-cli-sdk-refused = Das sdk lehnte ab: { $error }
operator-cli-sdk-garbled = Die Antwort des sdk enthält kein Operator-Token. Prüfe, ob --sdk das sdk nennt.
operator-cli-operator-file-missing = Es gibt keinen Ort für das Operator-Token. Setze --operator-file oder HOME.
operator-cli-operator-expired = Das Operator-Token in { $path } ist abgelaufen, Kontoaufrufe gehen unsigniert. Führe open-shen-cli login erneut aus.

## Replies

operator-cli-logged-in = Angemeldet als Konto { $id } bis { $until }. Kontoaufrufe über eine Leaf-Region tragen jetzt seine Signatur.
operator-cli-logged-out = Abgemeldet. Das Operator-Token signiert nichts mehr.

operator-cli-global-mail-sent = Globale Mail { $id } gesendet.
operator-cli-global-mail-revoked = Globale Mail { $id } ist nicht mehr gespeichert.
operator-cli-calendar-removed = Der Kalender enthält { $kind ->
        [banner] keinen Banner-Zeitplan
        [battle-pass] keine Battle-Pass-Saison
       *[activity] keinen Event-Zeitplan
    } { $id }.
operator-cli-calendar-set-activity = Event-Zeitplan { $schedule } für Event { $activity } im Kalender gesetzt, von { $begin } bis { $end }.
operator-cli-calendar-set-banner = Banner-Zeitplan { $schedule } für Banner { $banner } im Kalender gesetzt, von { $begin } bis { $end }.
operator-cli-calendar-set-battle-pass = Battle-Pass-Saison { $season } mit Zeitplan { $schedule } im Kalender gesetzt, von { $begin } bis { $end }.
operator-cli-banner-disabled = Banner { $banner } im Banner-Zeitplan { $schedule } deaktiviert.
operator-cli-banner-enabled = Banner { $banner } im Banner-Zeitplan { $schedule } bis { $until } aktiviert.
operator-cli-dead-op-discarded = Tote Operation { $seq } für Spieler { $uid } verworfen.
operator-cli-maintenance-scheduled = Wartung für Region { $region } von { $begin } bis { $end } geplant.
operator-cli-maintenance-scheduled-own = Wartung für die Region des Admin-Servers von { $begin } bis { $end } geplant.
operator-cli-maintenance-cleared = Wartung der Region { $region } aufgehoben.
operator-cli-maintenance-cleared-own = Wartung der Region des Admin-Servers aufgehoben.
operator-cli-imported = Spieler { $uid } mit Datenversion { $version } importiert.
operator-cli-exported = Spieler { $uid } mit Datenversion { $version } und { $blocks ->
        [one] { $blocks } Block
       *[other] { $blocks } Blöcken
    } nach { $file } exportiert.
operator-cli-permissions-unchanged = Kein Konto hatte diese Berechtigungen, daher hat sich nichts geändert.
operator-cli-permissions-replaced = Die Berechtigungen von { $accounts ->
        [one] { $accounts } Konto
       *[other] { $accounts } Konten
    } wurden ersetzt.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  gesperrt bis { $banned-until }  gelöscht am { $deleted-at }
operator-cli-standing = { $uid }  gesperrt bis { $banned-until }  gelöscht am { $deleted-at }  endgültig entfernt nach { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] online
        [saving] speichert
        [offline] offline
       *[logging-in] meldet sich an
    }  Spiel { $game }  Gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  Last { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  Art { $kind }  geparkt am { $parked-at }  { $reason }
operator-cli-dead-ops-none = Keine toten Operationen passen.
operator-cli-dead-ops-more = Es gibt möglicherweise weitere tote Operationen. Für die nächste Seite führe { $command } mit denselben globalen Optionen aus.
operator-cli-dead-op-queued = Tote Operation { $seq } für Spieler { $uid } ist bereits als Änderung { $change } eingereiht.
operator-cli-dead-op-requeued = Tote Operation { $seq } erneut als Änderung { $change } für Spieler { $uid } eingereiht.
operator-cli-audit-none = Keine Prüfzeilen passen.
operator-cli-audit-typed = eingegeben: { $line }
operator-cli-audit-ran = ausgeführt: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  keine Plugins
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] deaktiviert
        [faulted] gestört
       *[running] läuft
    }  Fehler { $faults }  sha256 { $sha256 }  Rechte [{ $grants }]
operator-cli-plugin-sandbox = Dateisystem [{ $filesystem }]  Netzwerk [{ $network }]  Umgebung [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } aktiviert.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } deaktiviert.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } neu geladen.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } fehlgeschlagen: { $error }
operator-cli-plugin-nowhere = Kein Server der Region führt das Plugin { $plugin } aus.
operator-cli-plugin-sent = Nachricht an { $servers ->
        [one] { $servers } Server
       *[other] { $servers } Server
    } gesendet.

## Shell

operator-cli-editor-failed = Der Zeileneditor ist nicht gestartet: { $error }.
operator-cli-line-unread = Eine Zeile konnte nicht gelesen werden: { $error }.
operator-cli-target = Befehle zielen auf @{ $uid }.
operator-cli-target-none = Befehle zielen auf keinen gemerkten Spieler. Gib target <uid> ein, um dir einen zu merken.
operator-cli-target-set = Befehle zielen jetzt auf @{ $uid }.
operator-cli-target-cleared = Befehle zielen nicht mehr auf einen gemerkten Spieler.
operator-cli-target-invalid = Erwartet: eine UID, @<uid> oder off, erhalten: „{ $word }“.
operator-cli-wait-stopped = Das Warten auf den Server wurde beendet. Er führt die Zeile möglicherweise trotzdem aus.
operator-cli-no-commands = Dieses Token darf in dieser Region keine Befehle ausführen.
operator-cli-aliases = Aliasse: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Plugin '{ $id }' ({ $name } { $version }) aktivieren? [y/N]
operator-plugin-requires = Plugin '{ $id }' braucht diese Berechtigungen, um zu laufen:
operator-plugin-grant-required = Alle gewähren? [y/N]
operator-plugin-grant-optional = Auch die optionale Berechtigung { $node } gewähren? [y/N]
operator-plugin-sandbox = Zugriff auf Dateisystem, Netzwerk und Umgebung (filesystem, network, env) wird hier nicht angeboten; bearbeite [plugins.{ $id }.sandbox] in { $path }, um ihn zu gewähren.
operator-plugin-declined = Plugin '{ $id }' bleibt aus. Beim nächsten Start wirst du erneut gefragt.
operator-plugin-enabled = Plugin '{ $id }' in { $path } aktiviert.
operator-plugin-write-failed = { $path } konnte nicht geschrieben werden: { $error }. Plugin '{ $id }' läuft, bis der Server stoppt, und beim nächsten Start wirst du erneut gefragt.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Server-Plugins dieses Prozesses auflisten, aktivieren, deaktivieren oder neu laden.
operator-plugin-console-list-summary = Jedes Plugin dieses Prozesses mit Zustand, Fehlern und Berechtigungen auflisten.
operator-plugin-console-enable-summary = Ein Plugin dieses Prozesses wieder einschalten.
operator-plugin-console-disable-summary = Ein Plugin dieses Prozesses ausschalten, bis es aktiviert wird oder der Prozess neu startet.
operator-plugin-console-reload-summary = Den Ordner des Plugins erneut lesen und es auf den neuen Build umstellen.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } Fehler
       *[other] { $faults } Fehler
    }, Berechtigungen: { $grants }
operator-plugin-console-running = läuft
operator-plugin-console-off = deaktiviert
operator-plugin-console-faulted = gestört
operator-plugin-console-no-grants = keine
operator-plugin-console-none = In diesem Prozess ist kein Plugin geladen.
operator-plugin-console-enabled = Plugin '{ $id }' auf { $role } aktiviert.
operator-plugin-console-disabled = Plugin '{ $id }' auf { $role } deaktiviert.
operator-plugin-console-reloaded = Plugin '{ $id }' auf { $role } neu geladen.
operator-plugin-console-failed = Plugin '{ $id }' auf { $role } wurde nicht neu geladen: { $error }
operator-plugin-console-not-loaded = Plugin '{ $id }' ist in diesem Prozess nicht geladen. Trage es mit seinen Berechtigungen unter [plugins] enabled ein und starte neu; ein Server, der in einem Terminal startet, fragt danach.
operator-plugin-console-not-running = In diesem Prozess läuft kein Plugin '{ $id }'.
operator-plugin-console-usage = Verwendung: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
