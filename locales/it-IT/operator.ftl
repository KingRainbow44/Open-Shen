### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Comandi dell'operatore verso il server di amministrazione di una regione.
operator-cli-param-endpoint = `https://` usa TLS; un semplice `http://` raggiunge solo un indirizzo di loopback.
operator-cli-param-token = Preferisci la variabile: un argomento compare negli elenchi dei processi.
operator-cli-param-ca = Un certificato PEM da considerare attendibile oltre alle radici di sistema, come il `cert.pem` del server.
operator-cli-param-region = Una regione diversa da quella del server di amministrazione.
operator-cli-param-language = La lingua della guida e dei messaggi di questo strumento, un tag BCP 47 come `ja-JP`. Le risposte arrivano nella `[admin] language` del server di amministrazione.
operator-cli-account-create-summary = La password è una riga letta da stdin, mai un argomento.
operator-cli-account-permissions-replace-summary = Ogni account che ha esattamente FROM riceve TO.
operator-cli-account-ban-summary = Permanente senza `--until`.
operator-cli-account-ban-param-reason = Il client 7.2 mostra solo i propri codici, come `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: la scena attuale.
operator-cli-player-quest-param-force = Accetta oltre il controllo di avviabilità; rifiutato per un completamento.
operator-cli-player-mail-param-item-limit-type = Il tipo di limite degli oggetti sotto cui conta il ritiro; 0, nessuno, come le mail muip ufficiali.
operator-cli-player-audit-result-summary = Un verdetto di moderazione sul nickname o sulla firma impostati dal giocatore.
operator-cli-player-rename-audit-result-summary = Un verdetto di moderazione sulla rinomina dell'oggetto indicata da `rename_id`, in attesa come `name`.
operator-cli-player-rename-reset-summary = Cancella il nome impostato del personaggio; il motivo sceglie la mail.
operator-cli-player-charge-back-summary = `currency` è il suo ID oggetto; il saldo può scendere sotto zero.
operator-cli-player-ban-summary = Permanente senza `--until`.
operator-cli-player-ban-param-reason = Il client 7.2 mostra solo i propri codici, come `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = L'ultimo salvataggio; le modifiche non salvate di un giocatore online non ci sono.
operator-cli-player-import-summary = Sostituisce l'intero giocatore salvato; deve essere offline.
operator-cli-server-list-param-kind = Un tipo di server come `game`; tutti i tipi se omesso.
operator-cli-server-quest-report-summary = Il rapporto delle missioni in tempo reale di un gioco, senza `--server` quello attivo più basso.
operator-cli-server-quest-report-param-main = Una missione principale; tutte se omessa.
operator-cli-mail-global-send-param-begin = L'ora di invio se omesso.
operator-cli-mail-global-send-param-created-before = Gli account creati in quel momento o dopo non ricevono mai la mail; l'ora di invio se omesso.
operator-cli-activity-calendar-disable-banner-summary = Imposta una voce di banner terminata ora; `remove banner` ripristina il valore predefinito di un banner permanente.
operator-cli-activity-calendar-enable-banner-summary = Imposta una voce di banner da ora fino a `--end`, il 2031-01-01 UTC se omesso.
operator-cli-activity-calendar-remove-summary = Rimuove la voce di quel tipo e id; il calendario di un banner permanente riapre il suo valore predefinito.
operator-cli-activity-calendar-remove-param-id = L'id del calendario, o l'id della stagione di una voce `battle-pass`.
operator-cli-activity-calendar-set-summary = Aggiunge una voce al calendario della regione, o sostituisce quella con lo stesso tipo e id.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, un codice `NewActivityCondType` e i suoi parametri; ognuna deve essere soddisfatta.
operator-cli-activity-calendar-set-banner-summary = Apre una riga di `Server/GachaScheduleConfig.json` con un id di calendario da BEGIN a END.
operator-cli-activity-calendar-set-banner-param-schedule-id = Il `gacha_schedule_id` che il client invia; usane uno nuovo per ogni edizione. Il `permanentScheduleId` di una riga sostituisce il suo banner permanente.
operator-cli-activity-calendar-set-banner-param-banner-id = L'`id` della riga in `Server/GachaScheduleConfig.json` del pacchetto.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, come `2026-11-20T18:00:00Z`; il banner apre a quest'ora.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; il banner chiude a quest'ora. Una fine già passata chiude subito il calendario.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` per un livello del giocatore, `4:QUEST` per una missione completata; ognuna deve essere soddisfatta.
operator-cli-activity-calendar-set-banner-param-payload = Il `BannerOverridesBin` codificato, inviato così com'è; senza di esso, gli elenchi della riga.
operator-cli-offline-op-dead-list-param-limit = dbgate elenca al massimo 100 voci per pagina.
operator-cli-offline-op-dead-list-param-after-uid = Il cursore che una pagina piena stampa per ultimo.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, come in `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` è un percorso sugli host gate.
operator-cli-audit-list-summary = Prima i più recenti.
operator-cli-audit-list-param-caller = La forma di audit, come `token ops` o `player 100000001`.
operator-cli-plugins-summary = Plugin del server, interrogati su ogni server della regione.
operator-cli-plugins-disable-summary = Finché non viene riattivato o il suo server si riavvia.
operator-cli-plugins-reload-summary = Rilegge la cartella del plugin; un server la cui nuova build fallisce mantiene quella vecchia.
operator-cli-plugins-send-summary = Consegnato al plugin come messaggio da `admin`.
operator-cli-plugins-send-param-kind = Un tipo di server come `game`; se omesso, ogni tipo che esegue plugin.
operator-cli-run-summary = Esegue una riga di comando su un gioco che l'ha registrata.
operator-cli-shell-summary = Digita righe di comando con il completamento via Tab fino a Ctrl-D; solo testo, quindi gli script usano `run`.
operator-cli-shell-param-uid = Il giocatore a cui puntano le righe, finché `target` non lo cambia.
operator-cli-param-sdk = L'URL pubblico del sdk che `login` e `logout` chiamano, ad esempio `https://example.com`.
operator-cli-param-operator-file = Dove `login` conserva il token operatore; `~/.config/open-shen/operator` se omesso.
operator-cli-param-operator-token = Un token operatore nella forma `<id account>:<token>`, inviato al posto di quello del file.
operator-cli-login-summary = Accede al sdk con la password letta da stdin, così l'admin di una regione foglia può fare le chiamate sugli account.
operator-cli-logout-summary = Chiude il token operatore sul sdk e rimuove il suo file.

## Arguments

operator-cli-language-invalid = «{ $text }» non è una lingua di questa build. Passa un tag BCP 47 come en-US o ja-JP.
operator-cli-item-invalid = «{ $text }» non è una pila di oggetti. Scrivila come ID:COUNT, come in 202:1000.
operator-cli-time-invalid = «{ $text }» non è un orario RFC 3339 ({ $error }). Scrivilo come in 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = «{ $text }» non è una condizione. Scrivila come KIND:P,..., come in 3:20,1.
operator-cli-remap-invalid = «{ $text }» non è una rimappatura. Scrivila come <Message>.<field>=<number>, come in SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = L'endpoint «{ $endpoint }» non è un URL valido ({ $error }).
operator-cli-endpoint-userinfo = L'endpoint contiene un nome utente o una password, che nasconde l'host reale. Passa invece il token con --token.
operator-cli-endpoint-clear = L'endpoint «{ $endpoint }» invierebbe il token in chiaro. Usa https:// per un host remoto.
operator-cli-endpoint-scheme = L'endpoint «{ $endpoint }» non inizia né con http:// né con https://. Fallo iniziare con https://.

## Errors

operator-cli-error = Errore: { $message }
operator-cli-runtime-failed = Il runtime asincrono non si è avviato: { $error }.
operator-cli-shell-text-only = La shell stampa solo testo. Usa run per l'output JSON.
operator-cli-token-not-ascii = Il token deve essere ASCII stampabile. Controlla che non contenga caratteri estranei.
operator-cli-endpoint-invalid = L'endpoint non è un URL valido: { $error }.
operator-cli-tls-failed = La configurazione TLS non è riuscita: { $error }.
operator-cli-connect-failed = Impossibile connettersi a { $endpoint }: { $error }. Controlla l'endpoint e che il server sia in esecuzione.
operator-cli-password-unread = Impossibile leggere la password da stdin: { $error }.
operator-cli-password-missing = Lo standard input non conteneva una password. Passa la password in pipe su una riga.
operator-cli-import-not-export = { $file } non è un'esportazione di giocatore ({ $error }). Passa un file scritto da player export.
operator-cli-time-before-1970 = L'orario { $time } è precedente al 1970. Passa un orario successivo.
operator-cli-read-failed = Impossibile leggere { $path }: { $error }.
operator-cli-write-failed = Impossibile scrivere { $path }: { $error }.
operator-cli-sdk-missing = login e logout chiamano il sdk. Imposta --sdk o OPEN_SHEN_SDK_URL sul suo URL pubblico.
operator-cli-sdk-unreachable = Impossibile raggiungere il sdk su { $url }: { $error }.
operator-cli-sdk-refused = Il sdk ha rifiutato: { $error }
operator-cli-sdk-garbled = La risposta del sdk non contiene un token operatore. Controlla che --sdk indichi il sdk.
operator-cli-operator-file-missing = Non c'è dove conservare il token operatore. Imposta --operator-file o HOME.
operator-cli-operator-expired = Il token operatore in { $path } è scaduto, quindi le chiamate sugli account partono senza firma. Esegui di nuovo open-shen-cli login.

## Replies

operator-cli-logged-in = Accesso come account { $id } fino a { $until }. Le chiamate sugli account tramite una regione foglia ora portano la sua firma.
operator-cli-logged-out = Disconnesso. Il token operatore non firma più nulla.

operator-cli-global-mail-sent = Mail globale { $id } inviata.
operator-cli-global-mail-revoked = La mail globale { $id } non è più salvata.
operator-cli-calendar-removed = Il calendario non contiene { $kind ->
        [banner] alcuna programmazione del banner
        [battle-pass] alcuna stagione del pass di battaglia
       *[activity] alcuna programmazione dell'evento
    } { $id }.
operator-cli-calendar-set-activity = Programmazione dell'evento { $schedule } impostata per l'evento { $activity } nel calendario, da { $begin } a { $end }.
operator-cli-calendar-set-banner = Programmazione del banner { $schedule } impostata per il banner { $banner } nel calendario, da { $begin } a { $end }.
operator-cli-calendar-set-battle-pass = Stagione del pass di battaglia { $season } impostata con la programmazione { $schedule } nel calendario, da { $begin } a { $end }.
operator-cli-banner-disabled = Banner { $banner } disattivato nella programmazione del banner { $schedule }.
operator-cli-banner-enabled = Banner { $banner } attivato nella programmazione del banner { $schedule } fino a { $until }.
operator-cli-dead-op-discarded = Operazione morta { $seq } del giocatore { $uid } scartata.
operator-cli-maintenance-scheduled = Manutenzione programmata per la regione { $region } da { $begin } a { $end }.
operator-cli-maintenance-scheduled-own = Manutenzione programmata per la regione del server di amministrazione da { $begin } a { $end }.
operator-cli-maintenance-cleared = Manutenzione della regione { $region } annullata.
operator-cli-maintenance-cleared-own = Manutenzione della regione del server di amministrazione annullata.
operator-cli-imported = Giocatore { $uid } importato con la versione dei dati { $version }.
operator-cli-exported = Giocatore { $uid } esportato alla versione dei dati { $version }, con { $blocks ->
        [one] { $blocks } blocco
       *[other] { $blocks } blocchi
    }, in { $file }.
operator-cli-permissions-unchanged = Nessun account aveva quell'insieme di permessi, quindi non è cambiato nulla.
operator-cli-permissions-replaced = Insieme di permessi sostituito su { $accounts ->
        [one] { $accounts } account
       *[other] { $accounts } account
    }.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  bannato fino a { $banned-until }  eliminato il { $deleted-at }
operator-cli-standing = { $uid }  bannato fino a { $banned-until }  eliminato il { $deleted-at }  rimozione dopo { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] online
        [saving] salvataggio
        [offline] offline
       *[logging-in] accesso in corso
    }  gioco { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  carico { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  tipo { $kind }  parcheggiata il { $parked-at }  { $reason }
operator-cli-dead-ops-none = Nessuna operazione morta corrisponde.
operator-cli-dead-ops-more = Potrebbero esserci altre operazioni morte. Per la pagina successiva, esegui { $command } con le stesse opzioni globali.
operator-cli-dead-op-queued = L'operazione morta { $seq } del giocatore { $uid } è già in coda come modifica { $change }.
operator-cli-dead-op-requeued = Operazione morta { $seq } rimessa in coda come modifica { $change } per il giocatore { $uid }.
operator-cli-audit-none = Nessuna riga di audit corrisponde.
operator-cli-audit-typed = digitato: { $line }
operator-cli-audit-ran = eseguito: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  nessun plugin
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] disattivato
        [faulted] guasto
       *[running] attivo
    }  errori { $faults }  sha256 { $sha256 }  permessi [{ $grants }]
operator-cli-plugin-sandbox = filesystem [{ $filesystem }]  rete [{ $network }]  ambiente [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } attivato.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } disattivato.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } ricaricato.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } non riuscito: { $error }
operator-cli-plugin-nowhere = Nessun server della regione esegue il plugin { $plugin }.
operator-cli-plugin-sent = Messaggio inviato a { $servers ->
        [one] { $servers } server
       *[other] { $servers } server
    }.

## Shell

operator-cli-editor-failed = L'editor di riga non si è avviato: { $error }.
operator-cli-line-unread = Impossibile leggere una riga: { $error }.
operator-cli-target = I comandi puntano a @{ $uid }.
operator-cli-target-none = I comandi non puntano a nessun giocatore memorizzato. Digita target <uid> per memorizzarne uno.
operator-cli-target-set = I comandi ora puntano a @{ $uid }.
operator-cli-target-cleared = I comandi non puntano più a un giocatore memorizzato.
operator-cli-target-invalid = Atteso: un UID, @<uid> o off, ricevuto: «{ $word }».
operator-cli-wait-stopped = Attesa del server interrotta. Potrebbe comunque eseguire la riga.
operator-cli-no-commands = Questo token non può eseguire alcun comando in questa regione.
operator-cli-aliases = Alias: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Attivare il plugin '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = Il plugin '{ $id }' ha bisogno di questi permessi per funzionare:
operator-plugin-grant-required = Concederli tutti? [y/N]
operator-plugin-grant-optional = Concedere anche il permesso facoltativo { $node }? [y/N]
operator-plugin-sandbox = L'accesso a file system, rete e ambiente (filesystem, network, env) non viene offerto qui; modifica [plugins.{ $id }.sandbox] in { $path } per concederlo.
operator-plugin-declined = Il plugin '{ $id }' resta disattivato. Ti verrà chiesto di nuovo al prossimo avvio.
operator-plugin-enabled = Plugin '{ $id }' attivato in { $path }.
operator-plugin-write-failed = Impossibile scrivere { $path }: { $error }. Il plugin '{ $id }' funziona finché il server non si ferma, e ti verrà chiesto di nuovo al prossimo avvio.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Elenca, abilita, disabilita o ricarica i plugin server di questo processo.
operator-plugin-console-list-summary = Elenca ogni plugin di questo processo con stato, errori e permessi.
operator-plugin-console-enable-summary = Riattiva un plugin di questo processo.
operator-plugin-console-disable-summary = Disattiva un plugin di questo processo finché non viene abilitato o il processo si riavvia.
operator-plugin-console-reload-summary = Rilegge la cartella del plugin e lo passa alla nuova build.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } errore
       *[other] { $faults } errori
    }, permessi: { $grants }
operator-plugin-console-running = in esecuzione
operator-plugin-console-off = disabilitato
operator-plugin-console-faulted = in errore
operator-plugin-console-no-grants = nessuno
operator-plugin-console-none = Nessun plugin è caricato in questo processo.
operator-plugin-console-enabled = Plugin '{ $id }' abilitato su { $role }.
operator-plugin-console-disabled = Plugin '{ $id }' disabilitato su { $role }.
operator-plugin-console-reloaded = Plugin '{ $id }' ricaricato su { $role }.
operator-plugin-console-failed = Il plugin '{ $id }' su { $role } non è stato ricaricato: { $error }
operator-plugin-console-not-loaded = Il plugin '{ $id }' non è caricato in questo processo. Aggiungilo a [plugins] enabled con i suoi permessi e riavvia; un server avviato in un terminale lo chiede.
operator-plugin-console-not-running = Nessun plugin '{ $id }' è in esecuzione in questo processo.
operator-plugin-console-usage = Uso: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
