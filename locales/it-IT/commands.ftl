### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Elenca i comandi che puoi eseguire, o ne descrive uno.
commands-target-summary = Memorizza un bersaglio per i comandi successivi, o lo dimentica.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } o { $last }
commands-list-and = { $rest } e { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Intendevi { $names }?
commands-type-help = Digita help per elencare i comandi.
commands-usage = Uso:
commands-expected-parameter = un parametro con nome
commands-and-more = { $shown } e altri { $more }
commands-none = nessuno
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Il resto di questa risposta è stato troncato dopo { $messages ->
        [one] { $messages } messaggio
       *[other] { $messages } messaggi
    }.

## Parse errors

commands-error-unclosed-quote = Le virgolette aperte qui non vengono mai chiuse.
commands-error-unknown-command = Non esiste alcun comando «{ $name }».
commands-error-expected = Atteso: { $expected }, ricevuto: «{ $got }».
commands-error-expected-at-end = Atteso a fine riga: { $expected }.
commands-error-missing-target = Questo comando ha bisogno di un bersaglio. Digita @s, un UID o un nickname, oppure memorizzane uno con target.
commands-error-not-a-number = Per { $name } è atteso un numero intero, ricevuto: «{ $got }».
commands-error-not-a-float = Per { $name } è atteso un numero, ricevuto: «{ $got }».
commands-error-not-a-duration = Per { $name } è attesa una durata, ad esempio { $examples }, ricevuto: «{ $got }».
commands-error-duration-too-long = «{ $got }» supera il limite consentito di { $max } secondi.
commands-error-out-of-range = Il valore di { $name } deve essere compreso tra { $min } e { $max }, ricevuto: { $got }.
commands-error-unknown-choice = «{ $got }» non è un valore valido per { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = «{ $got }» non è un ID valido (tipo: { $noun }).
commands-error-no-such-id = Nessun risultato: { $noun } con ID { $id }.
commands-error-no-such-name = Nessun risultato: { $noun } «{ $name }».
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = «{ $name }» corrisponde a { $count } { $things }: { $candidates }. Digita l'ID.
commands-error-bad-selector = «{ $got }» non è un bersaglio. Digita @s, @a, @w, @<uid>, un UID o un nickname.
commands-error-self-needs-player = Solo un giocatore può usare @s come bersaglio. Digita invece un UID o un nickname.
commands-error-unknown-uid = Nessun giocatore noto ha l'UID { $uid }. Scrivi @{ $uid } per usarlo comunque come bersaglio.
commands-error-ambiguous-target = «{ $word }» si legge sia come bersaglio sia come <{ $argument }> per il bersaglio memorizzato. Scrivi il bersaglio come @<uid> o @s.
commands-error-target-past-unknown = Questo server non sa leggere <{ $name }>, quindi non può trovare il bersaglio in questa riga. Indica il bersaglio con target, o con il bersaglio della richiesta, e toglilo dalla riga.
commands-error-player-past-unknown = «{ $word }» viene dopo <{ $name }>, che questo server non sa leggere, quindi non può essere il bersaglio. Mettilo tra virgolette se non è un giocatore, oppure toglilo e indica il bersaglio con target o con il bersaglio della richiesta.
commands-error-bad-uid = «{ $got }» non è un UID valido.
commands-error-no-such-player = Nessun giocatore online si chiama «{ $name }».
commands-error-ambiguous-player = «{ $name }» corrisponde a { $count } giocatori online: { $uids }. Digita invece l'UID.
commands-error-not-a-coordinate = Per { $axis } è attesa una coordinata, ad esempio 120, ~ o ~-5, ricevuto: «{ $got }».
commands-error-short-position = Una posizione è un giocatore o tre coordinate, x y z, ricevuto: { $got ->
        [one] { $got } coordinata
       *[other] { $got } coordinate
    }.
commands-error-many-as-position = «{ $got }» indica più di un giocatore, mentre una posizione ne indica uno solo. Digita @<uid> o un nickname.
commands-error-scene-after-player = Una scena può seguire solo tre coordinate, x y z, quindi «{ $got }» non può seguire un giocatore.
commands-error-too-long = { $name } è lungo { $chars } caratteri, oltre il limite di { $max }.
commands-error-too-few = { $name } richiede almeno { $min } valori, ricevuti: { $got }.
commands-error-incomplete = Il comando è incompleto.
commands-error-unexpected = Il comando finisce prima di «{ $got }».
commands-error-unknown-parameter = Non esiste alcun parametro «{ $got }». Questo comando accetta { $params }.
commands-error-parameter-shaped = «{ $got }» si legge come un parametro con nome. Per usarlo come <{ $name }>, mettilo tra virgolette.
commands-error-not-one-word = { $name } non si può leggere da una sola parola.
commands-error-repeated-parameter = Il parametro { $name } è indicato due volte, come «{ $first }» e come «{ $second }».
commands-error-no-such-page = La pagina { $page } non esiste. Digita help { $pages } per l'ultima pagina.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Una posizione con ~ parte dalla tua, e la console, la CLI e l'API di amministrazione non ne hanno una. Digita la posizione come X Y Z.
commands-unresolved-unread = Non è stato possibile leggere la tua posizione per ~. Digita la posizione come X Y Z.
commands-unresolved-other-scene = Una posizione con ~ si legge nella tua scena { $current }, quindi non può indicare la scena { $scene }. Togli la scena, oppure digita la posizione come X Y Z.
commands-unresolved-too-far = Una coordinata con ~ supera il valore massimo che una coordinata può contenere.
commands-unresolved-other-world = Il giocatore { $uid } non è nel tuo mondo, quindi ~ non può posizionarlo. Usa tp @{ $uid } @s per portarlo da te.
commands-unresolved-offline = Il giocatore { $uid } è offline. Questo comando richiede un giocatore online.

## A command reading an argument its own tree never gave it

commands-argument-missing = Il comando ha letto l'argomento { $name }, che non ha mai ricevuto.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = Il comando ha letto l'argomento { $name } come { $wanted }, ma non lo è.
commands-argument-as-int = un numero intero
commands-argument-as-u32 = un numero intero da 0 in su
commands-argument-as-float = un numero
commands-argument-as-id = un ID
commands-argument-as-ids = un elenco di ID
commands-argument-as-text = testo
commands-argument-as-words = un elenco di parole
commands-argument-as-position = una posizione
commands-argument-as-list = un elenco

## Completion hints, shown after <name> in parentheses

commands-hint-range = da { $min } a { $max }
commands-hint-float = un numero
commands-hint-duration-open = { $min ->
        [one] { $min } secondo
       *[other] { $min } secondi
    } o più, ad esempio 90 o 2h
commands-hint-duration = da { $min } a { $max } secondi, ad esempio 90 o 1m30s
commands-hint-lookup = { $noun }: nome o ID
commands-hint-player = @s, @a, @w, un UID o un nickname

## Help

commands-help-commands-page = Comandi (pagina { $page } di { $pages })
commands-help-permissions-page = Permessi (pagina { $page } di { $pages })
commands-help-next-page = Digita help { $next } per la pagina successiva, o help <command> per i dettagli.
commands-help-details = Digita help <command> per i dettagli.
commands-help-aliases = Alias: { $aliases }.
commands-help-showing = Mostrati { $shown } percorsi su { $paths }.
commands-help-narrow = Digita { $help } <subcommand> per restringerli.
commands-help-permission = Permesso: { $node }
commands-help-parameter = Parametro:
commands-help-targets-player = Ha come bersaglio un giocatore, online o offline.
commands-help-targets-online = Ha come bersaglio un giocatore online.

## Running a line

commands-denied = Non hai il permesso { $node }, necessario per questo comando.
commands-no-command = Nessun comando si chiama { $name }.
commands-target-set = I comandi ora puntano a { $player }.
commands-target-cleared = I comandi non puntano più a un giocatore memorizzato.
commands-no-memory = Qui nulla memorizza un bersaglio. Aggiungi invece @<uid> a ogni riga.
commands-no-world = Un operatore non ha un mondo per @w. Memorizza un giocatore con target, poi @w indicherà il suo.
commands-no-world-typed = Un operatore non ha un mondo per @w. Aggiungi invece @<uid> alla riga.
commands-self-needs-player = Solo un giocatore può usare @s come bersaglio. Aggiungi invece @<uid> alla riga.
commands-needs-target = Questo comando ha bisogno di un bersaglio. Aggiungi @<uid> alla riga.
commands-needs-target-remember = Questo comando ha bisogno di un bersaglio. Aggiungi @<uid> alla riga, oppure memorizzane uno con target.
commands-nobody-online = Nessun giocatore è online.
commands-ran = Il comando è stato eseguito.
commands-failed = Il comando non è riuscito.

## A line run for several players

commands-fan-ran-all = Il comando è stato eseguito per { $total } giocatori.
commands-fan-ran-some = Il comando è stato eseguito per { $ran } giocatori su { $total }.
commands-fan-failed-all = Il comando non è riuscito per tutti i { $total } giocatori.
commands-fan-none-in-time = Nessun giocatore ha confermato il comando in tempo.
commands-fan-late = Il giocatore { $uid } non ha risposto in tempo. Il comando potrebbe ancora completarsi lì; controlla prima di eseguirlo di nuovo.
commands-fan-unsent = Il tempo del comando è scaduto prima che raggiungesse il giocatore { $uid }. Eseguilo di nuovo per quel giocatore.
commands-fan-player = Giocatore { $uid }:
commands-fan-more = ...e altri { $more }.

## Permission changes

commands-account-set = L'account { $id } ora ha { $set }.
commands-account-gap = Il nodo { $node } non concede nessuno dei suoi sottocomandi. Aggiungi { $grant } per concederli, e nient'altro.
commands-account-replaced = Insieme di permessi sostituito su { $count ->
        [one] { $count } account
       *[other] { $count } account
    }.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] livello di guerra abissale
   *[other] livelli di guerra abissale
}
commands-noun-activity = { $count ->
    [one] evento
   *[other] eventi
}
commands-noun-amusement-stage = { $count ->
    [one] fase di divertimento
   *[other] fasi di divertimento
}
commands-noun-avatar = { $count ->
    [one] personaggio
   *[other] personaggi
}
commands-noun-catchable-monster = { $count ->
    [one] mostro
   *[other] mostri
}
commands-noun-chess-map = { $count ->
    [one] mappa degli scacchi
   *[other] mappe degli scacchi
}
commands-noun-daily-task = { $count ->
    [one] incarico giornaliero
   *[other] incarichi giornalieri
}
commands-noun-drop-tag = { $count ->
    [one] etichetta di bottino
   *[other] etichette di bottino
}
commands-noun-dungeon = { $count ->
    [one] dominio
   *[other] domini
}
commands-noun-effigy2-level = { $count ->
    [one] livello dell'effigie
   *[other] livelli dell'effigie
}
commands-noun-effigy-challenge = { $count ->
    [one] sfida dell'effigie
   *[other] sfide dell'effigie
}
commands-noun-expedition-path = { $count ->
    [one] percorso di spedizione
   *[other] percorsi di spedizione
}
commands-noun-explore-area = { $count ->
    [one] area di esplorazione
   *[other] aree di esplorazione
}
commands-noun-fish-bait = { $count ->
    [one] esca
   *[other] esche
}
commands-noun-fungus = { $count ->
    [one] fungo
   *[other] funghi
}
commands-noun-fungus-cultivate = { $count ->
    [one] coltivazione di funghi
   *[other] coltivazioni di funghi
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] dominio della trama dei funghi
   *[other] domini della trama dei funghi
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] dominio di addestramento dei funghi
   *[other] domini di addestramento dei funghi
}
commands-noun-gadget = { $count ->
    [one] gadget
   *[other] gadget
}
commands-noun-gallery = { $count ->
    [one] galleria
   *[other] gallerie
}
commands-noun-gcg-card = { $count ->
    [one] carta
   *[other] carte
}
commands-noun-gcg-char = { $count ->
    [one] carta personaggio
   *[other] carte personaggio
}
commands-noun-gcg-guest = { $count ->
    [one] ospite del gioco di carte
   *[other] ospiti del gioco di carte
}
commands-noun-gcg-level = { $count ->
    [one] livello del gioco di carte
   *[other] livelli del gioco di carte
}
commands-noun-group = { $count ->
    [one] gruppo
   *[other] gruppi
}
commands-noun-group-config = { $count ->
    [one] configurazione di gruppo
   *[other] configurazioni di gruppo
}
commands-noun-group-link = { $count ->
    [one] collegamento di gruppo
   *[other] collegamenti di gruppo
}
commands-noun-group-var = { $count ->
    [one] variabile di gruppo
   *[other] variabili di gruppo
}
commands-noun-hide-and-seek-map = { $count ->
    [one] mappa di nascondino
   *[other] mappe di nascondino
}
commands-noun-home-module = { $count ->
    [one] modulo del reame
   *[other] moduli del reame
}
commands-noun-irodori-level = { $count ->
    [one] livello di Irodori
   *[other] livelli di Irodori
}
commands-noun-irodori-theme = { $count ->
    [one] tema di Irodori
   *[other] temi di Irodori
}
commands-noun-item = { $count ->
    [one] oggetto
   *[other] oggetti
}
commands-noun-level-tag = { $count ->
    [one] etichetta di livello
   *[other] etichette di livello
}
commands-noun-main-quest = { $count ->
    [one] missione principale
   *[other] missioni principali
}
commands-noun-monster = { $count ->
    [one] mostro
   *[other] mostri
}
commands-noun-monster-affix = { $count ->
    [one] affisso del mostro
   *[other] affissi del mostro
}
commands-noun-mp-play = { $count ->
    [one] gioco multigiocatore
   *[other] giochi multigiocatore
}
commands-noun-open-state = { $count ->
    [one] stato di sblocco
   *[other] stati di sblocco
}
commands-noun-point = { $count ->
    [one] punto
   *[other] punti
}
commands-noun-product-card = { $count ->
    [one] prodotto carta
   *[other] prodotti carta
}
commands-noun-product-mcoin = { $count ->
    [one] prodotto Cristallo della genesi
   *[other] prodotti Cristallo della genesi
}
commands-noun-quest = { $count ->
    [one] missione
   *[other] missioni
}
commands-noun-rand-task = { $count ->
    [one] compito casuale
   *[other] compiti casuali
}
commands-noun-ranked-gallery = { $count ->
    [one] galleria classificata
   *[other] gallerie classificate
}
commands-noun-running-quest = { $count ->
    [one] missione
   *[other] missioni
}
commands-noun-scene = { $count ->
    [one] scena
   *[other] scene
}
commands-noun-server-buff = { $count ->
    [one] buff del server
   *[other] buff del server
}
commands-noun-slab-dungeon = { $count ->
    [one] dominio delle lastre
   *[other] domini delle lastre
}
commands-noun-spawnable-gadget = { $count ->
    [one] gadget
   *[other] gadget
}
commands-noun-suite = { $count ->
    [one] suite
   *[other] suite
}
commands-noun-talk = { $count ->
    [one] dialogo
   *[other] dialoghi
}
commands-noun-vintage-hunt = { $count ->
    [one] caccia vintage
   *[other] cacce vintage
}
commands-noun-unknown = { $count ->
    [one] valore
   *[other] valori
}
