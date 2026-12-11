### Machine draft. Review it in Crowdin before trusting it.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Questo gioco non ha alcun comando { $command }.
admin-out-of-bounds = { $what } deve essere compreso tra { $min } e { $max }.
admin-bound-count = Il numero
admin-bound-ahead = La distanza davanti
admin-bound-level = Il livello
admin-unknown-prop = Nessuna proprietà del giocatore si chiama { $prop }.
admin-wrong-server = Questa operazione non viene eseguita su un server di gioco.
admin-spawn-failed = La generazione { $nth } di { $count } non è riuscita, quindi non ne è stata tenuta nessuna: { $error }.
admin-spawn-unknown-kind = il tipo di generazione { $kind } è sconosciuto

admin-gave = Il giocatore { $uid } ha ricevuto { $count } × oggetto { $item }.
admin-gave-capped = Il giocatore { $uid } ha ricevuto { $count } × oggetto { $item }. Un limite ne ha trattenuti altri { $cut }.
admin-teleport-unreachable-home = La scena { $scene } si trova nel reame del giocatore { $owner }, che un teletrasporto non può raggiungere.
admin-teleport-unreachable-world = La scena { $scene } si trova nel mondo del giocatore { $owner }, che un teletrasporto non può raggiungere.
admin-teleported-born = Giocatore { $uid } teletrasportato al punto di partenza della scena { $scene }.
admin-teleported = Giocatore { $uid } teletrasportato in ({ $x }, { $y }, { $z }) nella scena { $scene }.
admin-teleport-target-away = Il giocatore { $target } è offline o su un altro server di gioco, quindi il giocatore { $uid } non può essere teletrasportato da lui.
admin-teleport-target-loading = Il giocatore { $target } sta ancora caricando una scena, quindi il giocatore { $uid } non può ancora essere teletrasportato da lui. Riprova tra un momento.
admin-teleport-target-no-spot = Il giocatore { $target } non ha una posizione che il server possa leggere, quindi il giocatore { $uid } non può essere teletrasportato da lui.
admin-spawned-monster = Generati { $count } × mostro { $id }.
admin-spawned-gadget = Generati { $count } × gadget { $id }.
admin-prop-set = { $prop } del giocatore { $uid } impostato a { $value }.
admin-godmode-on = I personaggi del giocatore { $uid } ora non subiscono danni.
admin-godmode-off = I personaggi del giocatore { $uid } subiscono di nuovo danni.
admin-healed = { $avatars ->
        [one] Curato { $avatars } personaggio
       *[other] Curati { $avatars } personaggi
    }.
admin-map-unlocked = Sbloccati: { $points ->
        [one] { $points } punto
       *[other] { $points } punti
    }, { $areas ->
        [one] { $areas } area
       *[other] { $areas } aree
    } e { $map-areas ->
        [one] { $map-areas } area della mappa
       *[other] { $map-areas } aree della mappa
    }.
admin-map-bad-category = La categoria della mappa deve essere all, waypoints, statues, domains o world.
admin-product-bad-kind = Il tipo di prodotto deve essere mcoin, card o battle-pass.
admin-product-battle-pass = Pass di battaglia a pagamento concesso al giocatore { $uid }.
admin-product-mcoin = Prodotto Cristallo della genesi { $product } concesso al giocatore { $uid }.
admin-product-card = Prodotto carta { $product } concesso al giocatore { $uid }.
admin-product-no-shop = Questo gioco è compilato senza il negozio, quindi non concede prodotti.
admin-world-failed = il comando non è riuscito nel mondo
admin-quest-report-stopped = il rapporto delle missioni si è fermato prima di rispondere

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Nessuna missione ha l'ID { $quest }.
admin-quest-unknown-main = Nessuna missione principale ha l'ID { $main }.
admin-quest-blocked = La missione principale { $main } non può iniziare su questo server ({ $reasons }). Aggiungi force per accettarla comunque.
admin-quest-exists = La missione { $quest } è già nel registro delle missioni.
admin-quest-not-live = La missione { $quest } non è in corso, quindi non può essere completata.
admin-quest-main-never-started = La missione principale { $main } non è mai stata iniziata.
admin-quest-main-ended = La missione principale { $main } è terminata.
admin-quest-conds-not-met = Le condizioni di accettazione della missione { $quest } non sono soddisfatte.
admin-quest-start-rolled-back = La missione { $quest } è stata annullata all'avvio; verrà ritentata all'ingresso in una scena.
admin-quest-single-mode = La missione { $quest } si svolge solo fuori dalla modalità cooperativa. Esci dalla modalità cooperativa e riprova.
admin-quest-main-done = La missione principale { $main } è già completata e non si ripete.
admin-quest-coop-point = La missione { $quest } non rientra nel punto cooperativo attuale.
admin-quest-not-rewind = La missione { $quest } non è un passo di riavvolgimento.
admin-quest-no-content = La missione { $quest } non ha la condizione { $index }; l'elenco ne contiene { $len }.
admin-quest-settled = La missione { $quest } è passata da sola allo stato { $state } all'avvio.
admin-quest-block-no-steps = non ha passi
admin-quest-block-no-accept-data = il passo { $quest } non ha dati di accettazione
admin-quest-block-no-finish-data = il passo { $quest } non ha dati di completamento
admin-quest-block-no-exhibition-data = l'esposizione { $id } non ha dati
admin-quest-block-unknown-type = questo server non sa leggere { $name }
admin-quest-block-unsupported = questo server non esegue { $handler }
admin-quest-block-needs-plugin = { $handler } richiede il plugin { $plugin }
admin-quest-accepted = Missione { $quest } accettata.
admin-quest-rewind-no-row = La missione { $quest } è un passo di riavvolgimento senza riga di accettazione, quindi un nuovo accesso o un annullamento la elimina.
admin-quest-rewind-conds-fail = La missione { $quest } è un passo di riavvolgimento le cui condizioni di accettazione non sono soddisfatte, quindi un nuovo accesso o un annullamento la elimina.
admin-quest-finished = Missione { $quest } completata.
admin-quest-not-running-fail = La missione { $quest } non è in corso, quindi non può fallire.
admin-quest-failed = Missione { $quest } segnata come fallita.
admin-quest-main-cleared = Missione principale { $main } cancellata.
admin-quest-main-finished = Missione principale { $main } completata.
admin-quest-main-already-finished = La missione principale { $main } era già completata.
admin-quest-main-not-finished = La missione principale { $main } non è stata completata, perché un passo ha rifiutato l'accettazione o il completamento.
admin-quest-main-ended-rollback = La missione principale { $main } è terminata, quindi solo quest clear può farla ripartire.
admin-quest-main-rolled-back = Missione principale { $main } annullata.
admin-quest-main-rolled-back-dropped = Missione principale { $main } annullata e poi eliminata, perché nessun passo è stato accettato di nuovo.
admin-quest-bad-action = L'azione della missione deve essere accept, finish, fail, clear, finish-parent, rollback, var, global, state o content.
admin-quest-bad-state = Lo stato della missione deve essere unstarted, running, finished o failed.
admin-quest-not-running-state = La missione { $quest } non è in corso, quindi non può essere impostata a { $state }.
admin-quest-state-set = Missione { $quest } impostata a { $state }.
admin-quest-bad-list = L'elenco delle condizioni deve essere finish o fail.
admin-quest-negative-progress = Il progresso deve essere 0 o più, non { $value }.
admin-quest-not-running-progress = La missione { $quest } non è in corso, quindi il suo progresso non può essere impostato.
admin-quest-no-list-content = La missione { $quest } non ha la condizione { $list } { $index }; il suo elenco { $list } ne contiene { $len }.
admin-quest-content-set = Condizione { $list } { $index } della missione { $quest } impostata a { $progress }.
admin-quest-no-var = La missione principale { $main } non ha la variabile di missione { $index }.
admin-quest-var-set = Variabile di missione { $index } della missione principale { $main } impostata a { $value }.
admin-quest-unknown-global = Nessuna variabile globale delle missioni ha l'ID { $key }.
admin-quest-global-set = Variabile globale delle missioni { $key } impostata a { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Il token manca o non è valido. Invia uno dei token di [[admin.tokens]] come token bearer.
admin-server-permission-denied = Non hai il permesso { $node }, necessario per questa richiesta.
admin-server-region-needed = Questa richiesta ha bisogno di una regione. Indicane una.
admin-server-bad-region = { $region } non è un nome di regione. Un nome di regione ha al massimo { $max } lettere minuscole, cifre e trattini bassi, inizia con una lettera e non è "global".
admin-server-no-op = La richiesta non indica alcuna operazione.
admin-server-spawn-kind = Una generazione ha bisogno di un tipo di mostro o di gadget.
admin-server-product-kind = Il tipo di prodotto deve essere MCOIN, CARD o BATTLE_PASS.
admin-server-map-category = La categoria della mappa deve essere CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS o WORLD.
admin-server-force-finish = Force vale solo per l'accettazione di una missione. Togli force dalla richiesta.
admin-server-quest-action = Una richiesta di missione ha bisogno di un'azione accept o finish.
admin-server-audit-kind = Un esito di verifica ha bisogno del tipo nickname o firma.
admin-server-rename-reason = Un ripristino del nome ha bisogno di un motivo: lista nera degli IP, verifica della missione o motivo attivo.
admin-server-bad-server-kind = Nessun tipo di server si chiama { $kind }. I tipi sono { $kinds }.
admin-server-export-format = L'esportazione è nel formato { $format }, ma questo server legge il formato { $wanted }. Esporta di nuovo il giocatore da un server che scrive il formato { $wanted }.
admin-server-bad-ip = { $ip } non è un indirizzo IP. Scrivi un indirizzo IPv4 o IPv6, ad esempio 203.0.113.7.
