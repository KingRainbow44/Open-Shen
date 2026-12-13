### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Il token manca o non è valido. Invia uno dei token di [[admin.tokens]] come token bearer.
admin-server-bad-operator-token = Il token operatore non è un id account con un token di accesso. Esegui di nuovo open-shen-cli login.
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
admin-server-plugin-message-size = Un messaggio di plugin contiene al massimo { $channel } byte di canale e { $payload } byte di contenuto. Inviane uno più corto.
