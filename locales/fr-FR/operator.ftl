### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Commandes d'opérateur sur le serveur d'administration d'une région.
operator-cli-param-endpoint = `https://` utilise TLS ; un simple `http://` n'atteint qu'une adresse de bouclage.
operator-cli-param-token = Préférez la variable : un argument apparaît dans les listes de processus.
operator-cli-param-ca = Un certificat PEM à approuver en plus des racines du système, comme le `cert.pem` du serveur.
operator-cli-param-region = Une autre région que celle du serveur d'administration.
operator-cli-param-language = La langue de l'aide et des messages de cet outil, une balise BCP 47 comme `ja-JP`. Les réponses arrivent dans la `[admin] language` du serveur d'administration.
operator-cli-account-create-summary = Le mot de passe est une ligne lue sur stdin, jamais un argument.
operator-cli-account-permissions-replace-summary = Chaque compte qui détient exactement FROM reçoit TO.
operator-cli-account-ban-summary = Permanent sans `--until`.
operator-cli-account-ban-param-reason = Le client 7.2 n'affiche que ses propres codes, comme `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0 : la scène actuelle.
operator-cli-player-quest-param-force = Accepte au-delà du contrôle de démarrage ; refusé pour une fin.
operator-cli-player-mail-param-item-limit-type = Le type de limite d'objets sous lequel la récupération compte ; 0, aucun, comme les courriers muip officiels.
operator-cli-player-audit-result-summary = Un verdict de modération sur le pseudo ou la signature définis par le joueur.
operator-cli-player-rename-audit-result-summary = Un verdict de modération sur le renommage d'objet désigné par `rename_id`, en attente sous `name`.
operator-cli-player-rename-reset-summary = Efface le nom donné au personnage ; le motif choisit le courrier.
operator-cli-player-charge-back-summary = `currency` est son ID d'objet ; le solde peut passer sous zéro.
operator-cli-player-ban-summary = Permanent sans `--until`.
operator-cli-player-ban-param-reason = Le client 7.2 n'affiche que ses propres codes, comme `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = La dernière sauvegarde ; les modifications non sauvegardées d'un joueur en ligne n'y figurent pas.
operator-cli-player-import-summary = Remplace tout le joueur enregistré ; il doit être hors ligne.
operator-cli-server-list-param-kind = Un type de serveur comme `game` ; tous les types s'il est omis.
operator-cli-server-quest-report-summary = Le rapport de quêtes en direct d'un jeu, le plus bas en service sans `--server`.
operator-cli-server-quest-report-param-main = Une quête principale ; toutes si elle est omise.
operator-cli-mail-global-send-param-begin = L'heure d'envoi s'il est omis.
operator-cli-mail-global-send-param-created-before = Les comptes créés à cette date ou après ne reçoivent jamais le courrier ; l'heure d'envoi s'il est omis.
operator-cli-activity-calendar-disable-banner-summary = Définit une entrée de bannière terminée maintenant ; `remove banner` rétablit la valeur par défaut d'une bannière permanente.
operator-cli-activity-calendar-enable-banner-summary = Définit une entrée de bannière de maintenant jusqu'à `--end`, le 2031-01-01 UTC s'il est omis.
operator-cli-activity-calendar-remove-summary = Supprime l'entrée de ce type et de cet id ; le calendrier d'une bannière permanente rouvre sa valeur par défaut.
operator-cli-activity-calendar-remove-param-id = L'id de calendrier, ou l'id de saison d'une entrée `battle-pass`.
operator-cli-activity-calendar-set-summary = Ajoute une entrée au calendrier de la région, ou remplace celle de même type et de même id.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, un code `NewActivityCondType` et ses paramètres ; chacune doit être remplie.
operator-cli-activity-calendar-set-banner-summary = Ouvre une ligne de `Server/GachaScheduleConfig.json` sous un id de calendrier, de BEGIN à END.
operator-cli-activity-calendar-set-banner-param-schedule-id = Le `gacha_schedule_id` que le client envoie ; prenez-en un nouveau à chaque édition. Le `permanentScheduleId` d'une ligne remplace sa bannière permanente.
operator-cli-activity-calendar-set-banner-param-banner-id = L'`id` de la ligne dans `Server/GachaScheduleConfig.json` du pack.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, comme `2026-11-20T18:00:00Z` ; la bannière ouvre à cette heure.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339 ; la bannière ferme à cette heure. Une fin déjà passée ferme le calendrier aussitôt.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...` : `14:LEVEL` pour un niveau de joueur, `4:QUEST` pour une quête terminée ; chacune doit être remplie.
operator-cli-activity-calendar-set-banner-param-payload = Le `BannerOverridesBin` encodé, envoyé tel quel ; sans lui, les listes de la ligne.
operator-cli-offline-op-dead-list-param-limit = dbgate liste au plus 100 entrées par page.
operator-cli-offline-op-dead-list-param-after-uid = Le curseur qu'une page complète affiche en dernier.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, comme dans `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` est un chemin sur les hôtes gate.
operator-cli-audit-list-summary = Les plus récents d'abord.
operator-cli-audit-list-param-caller = La forme d'audit, comme `token ops` ou `player 100000001`.
operator-cli-plugins-summary = Plugins serveur, interrogés sur chaque serveur de la région.
operator-cli-plugins-disable-summary = Jusqu’à sa réactivation ou au redémarrage de son serveur.
operator-cli-plugins-reload-summary = Relit le dossier du plugin ; un serveur dont la nouvelle version échoue garde l’ancienne.
operator-cli-plugins-send-summary = Remis au plugin comme message de `admin`.
operator-cli-plugins-send-param-kind = Un type de serveur comme `game` ; tous les types qui exécutent des plugins s’il est omis.
operator-cli-run-summary = Exécute une ligne de commande sur un jeu qui l'a enregistrée.
operator-cli-shell-summary = Saisit des lignes de commande avec complétion par Tab jusqu'à Ctrl-D ; texte uniquement, les scripts utilisent donc `run`.
operator-cli-shell-param-uid = Le joueur que visent les lignes, jusqu'à ce que `target` le change.
operator-cli-param-sdk = L'URL publique du sdk qu'appellent `login` et `logout`, par exemple `https://example.com`.
operator-cli-param-operator-file = L'endroit où `login` garde le jeton d'opérateur ; `~/.config/open-shen/operator` par défaut.
operator-cli-param-operator-token = Un jeton d'opérateur sous la forme `<id de compte>:<jeton>`, envoyé à la place de celui du fichier.
operator-cli-login-summary = Se connecte au sdk avec le mot de passe lu sur stdin, pour que l'admin d'une région feuille puisse faire les appels de compte.
operator-cli-logout-summary = Met fin au jeton d'opérateur auprès du sdk et supprime son fichier.

## Arguments

operator-cli-language-invalid = « { $text } » n'est pas une langue de cette version. Passez une balise BCP 47 comme en-US ou ja-JP.
operator-cli-item-invalid = « { $text } » n'est pas une pile d'objets. Écrivez-la sous la forme ID:COUNT, comme dans 202:1000.
operator-cli-time-invalid = « { $text } » n'est pas une heure RFC 3339 ({ $error }). Écrivez-la comme dans 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = « { $text } » n'est pas une condition. Écrivez-la sous la forme KIND:P,..., comme dans 3:20,1.
operator-cli-remap-invalid = « { $text } » n'est pas un remappage. Écrivez-le sous la forme <Message>.<field>=<number>, comme dans SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = Le point d'accès « { $endpoint } » n'est pas une URL valide ({ $error }).
operator-cli-endpoint-userinfo = Le point d'accès contient un nom d'utilisateur ou un mot de passe, ce qui masque le véritable hôte. Passez plutôt le jeton avec --token.
operator-cli-endpoint-clear = Le point d'accès « { $endpoint } » enverrait le jeton en clair. Utilisez https:// pour un hôte distant.
operator-cli-endpoint-scheme = Le point d'accès « { $endpoint } » ne commence ni par http:// ni par https://. Faites-le commencer par https://.

## Errors

operator-cli-error = Erreur : { $message }
operator-cli-runtime-failed = Le runtime asynchrone n'a pas démarré : { $error }.
operator-cli-shell-text-only = Le shell n'affiche que du texte. Utilisez run pour une sortie JSON.
operator-cli-token-not-ascii = Le jeton doit être en ASCII imprimable. Vérifiez qu'il ne contient pas de caractères parasites.
operator-cli-endpoint-invalid = Le point d'accès n'est pas une URL valide : { $error }.
operator-cli-tls-failed = La configuration TLS a échoué : { $error }.
operator-cli-connect-failed = Connexion à { $endpoint } impossible : { $error }. Vérifiez le point d'accès et que le serveur est en marche.
operator-cli-password-unread = Impossible de lire le mot de passe sur stdin : { $error }.
operator-cli-password-missing = L'entrée standard ne contenait aucun mot de passe. Transmettez le mot de passe par un pipe, sur une ligne.
operator-cli-import-not-export = { $file } n'est pas un export de joueur ({ $error }). Passez un fichier écrit par player export.
operator-cli-time-before-1970 = L'heure { $time } est antérieure à 1970. Passez une heure plus tardive.
operator-cli-read-failed = Impossible de lire { $path } : { $error }.
operator-cli-write-failed = Impossible d'écrire { $path } : { $error }.
operator-cli-sdk-missing = login et logout appellent le sdk. Définissez --sdk ou OPEN_SHEN_SDK_URL sur son URL publique.
operator-cli-sdk-unreachable = Impossible de joindre le sdk à { $url } : { $error }.
operator-cli-sdk-refused = Le sdk a refusé : { $error }
operator-cli-sdk-garbled = La réponse du sdk ne contient aucun jeton d'opérateur. Vérifiez que --sdk désigne le sdk.
operator-cli-operator-file-missing = Aucun endroit pour garder le jeton d'opérateur. Définissez --operator-file ou HOME.
operator-cli-operator-expired = Le jeton d'opérateur de { $path } a expiré, les appels de compte partent donc sans signature. Relancez open-shen-cli login.

## Replies

operator-cli-logged-in = Connecté en tant que compte { $id } jusqu'au { $until }. Les appels de compte passant par une région feuille portent désormais sa signature.
operator-cli-logged-out = Déconnecté. Le jeton d'opérateur ne signe plus rien.

operator-cli-global-mail-sent = Courrier global { $id } envoyé.
operator-cli-global-mail-revoked = Le courrier global { $id } n'est plus enregistré.
operator-cli-calendar-removed = Le calendrier ne contient { $kind ->
        [banner] aucun calendrier de bannière
        [battle-pass] aucune saison de passe de combat
       *[activity] aucun calendrier d'événement
    } { $id }.
operator-cli-calendar-set-activity = Calendrier d'événement { $schedule } défini pour l'événement { $activity }, du { $begin } au { $end }.
operator-cli-calendar-set-banner = Calendrier de bannière { $schedule } défini pour la bannière { $banner }, du { $begin } au { $end }.
operator-cli-calendar-set-battle-pass = Saison de passe de combat { $season } définie avec le calendrier { $schedule }, du { $begin } au { $end }.
operator-cli-banner-disabled = Bannière { $banner } désactivée dans le calendrier de bannière { $schedule }.
operator-cli-banner-enabled = Bannière { $banner } activée dans le calendrier de bannière { $schedule } jusqu'au { $until }.
operator-cli-dead-op-discarded = Opération morte { $seq } du joueur { $uid } abandonnée.
operator-cli-maintenance-scheduled = Maintenance planifiée pour la région { $region } du { $begin } au { $end }.
operator-cli-maintenance-scheduled-own = Maintenance planifiée pour la région du serveur d'administration du { $begin } au { $end }.
operator-cli-maintenance-cleared = Maintenance de la région { $region } annulée.
operator-cli-maintenance-cleared-own = Maintenance de la région du serveur d'administration annulée.
operator-cli-imported = Joueur { $uid } importé avec la version de données { $version }.
operator-cli-exported = Joueur { $uid } exporté en version de données { $version }, avec { $blocks ->
        [one] { $blocks } bloc
       *[other] { $blocks } blocs
    }, vers { $file }.
operator-cli-permissions-unchanged = Aucun compte ne détenait cet ensemble de permissions, rien n'a donc changé.
operator-cli-permissions-replaced = Ensemble de permissions remplacé sur { $accounts ->
        [one] { $accounts } compte
       *[other] { $accounts } comptes
    }.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  banni jusqu'au { $banned-until }  supprimé le { $deleted-at }
operator-cli-standing = { $uid }  banni jusqu'au { $banned-until }  supprimé le { $deleted-at }  purgé après le { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] en ligne
        [saving] sauvegarde
        [offline] hors ligne
       *[logging-in] connexion
    }  jeu { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  charge { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  type { $kind }  parquée le { $parked-at }  { $reason }
operator-cli-dead-ops-none = Aucune opération morte ne correspond.
operator-cli-dead-ops-more = Il peut y avoir d'autres opérations mortes. Pour la page suivante, lancez { $command } avec les mêmes options globales.
operator-cli-dead-op-queued = L'opération morte { $seq } du joueur { $uid } est déjà en file comme changement { $change }.
operator-cli-dead-op-requeued = Opération morte { $seq } remise en file comme changement { $change } pour le joueur { $uid }.
operator-cli-audit-none = Aucune ligne d'audit ne correspond.
operator-cli-audit-typed = saisi : { $line }
operator-cli-audit-ran = exécuté : { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  aucun plugin
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] désactivé
        [faulted] en défaut
       *[running] actif
    }  pannes { $faults }  sha256 { $sha256 }  droits [{ $grants }]
operator-cli-plugin-sandbox = système de fichiers [{ $filesystem }]  réseau [{ $network }]  environnement [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id } : { $plugin } activé.
operator-cli-plugin-disabled = { $kind } { $id } : { $plugin } désactivé.
operator-cli-plugin-reloaded = { $kind } { $id } : { $plugin } rechargé.
operator-cli-plugin-failed = { $kind } { $id } : échec de { $plugin } : { $error }
operator-cli-plugin-nowhere = Aucun serveur de la région n’exécute le plugin { $plugin }.
operator-cli-plugin-sent = Message envoyé à { $servers ->
        [one] { $servers } serveur
       *[other] { $servers } serveurs
    }.

## Shell

operator-cli-editor-failed = L'éditeur de ligne n'a pas démarré : { $error }.
operator-cli-line-unread = Impossible de lire une ligne : { $error }.
operator-cli-target = Les commandes visent @{ $uid }.
operator-cli-target-none = Les commandes ne visent aucun joueur retenu. Tapez target <uid> pour en retenir un.
operator-cli-target-set = Les commandes visent maintenant @{ $uid }.
operator-cli-target-cleared = Les commandes ne visent plus de joueur retenu.
operator-cli-target-invalid = Attendu : un UID, @<uid> ou off, reçu : « { $word } ».
operator-cli-wait-stopped = Attente du serveur interrompue. Il peut encore exécuter la ligne.
operator-cli-no-commands = Ce jeton ne peut exécuter aucune commande dans cette région.
operator-cli-aliases = Alias : { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Activer le plugin '{ $id }' ({ $name } { $version }) ? [y/N]
operator-plugin-requires = Le plugin '{ $id }' a besoin de ces autorisations pour fonctionner :
operator-plugin-grant-required = Les accorder toutes ? [y/N]
operator-plugin-grant-optional = Accorder aussi l'autorisation facultative { $node } ? [y/N]
operator-plugin-sandbox = L'accès au système de fichiers, au réseau et à l'environnement (filesystem, network, env) n'est pas proposé ici ; modifiez [plugins.{ $id }.sandbox] dans { $path } pour l'accorder.
operator-plugin-declined = Le plugin '{ $id }' reste désactivé. La question sera reposée au prochain démarrage.
operator-plugin-enabled = Plugin '{ $id }' activé dans { $path }.
operator-plugin-write-failed = Impossible d'écrire { $path } : { $error }. Le plugin '{ $id }' tourne jusqu'à l'arrêt du serveur, et la question sera reposée au prochain démarrage.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Liste, active, désactive ou recharge les plugins serveur de ce processus.
operator-plugin-console-list-summary = Liste chaque plugin de ce processus avec son état, ses erreurs et ses autorisations.
operator-plugin-console-enable-summary = Réactive un plugin de ce processus.
operator-plugin-console-disable-summary = Désactive un plugin de ce processus jusqu'à ce qu'il soit réactivé ou que le processus redémarre.
operator-plugin-console-reload-summary = Relit le dossier du plugin et le fait passer au nouveau build.
operator-plugin-console-entry = { $role } : { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } erreur
       *[other] { $faults } erreurs
    }, autorisations : { $grants }
operator-plugin-console-running = en cours
operator-plugin-console-off = désactivé
operator-plugin-console-faulted = en erreur
operator-plugin-console-no-grants = aucune
operator-plugin-console-none = Aucun plugin n'est chargé dans ce processus.
operator-plugin-console-enabled = Plugin '{ $id }' activé sur { $role }.
operator-plugin-console-disabled = Plugin '{ $id }' désactivé sur { $role }.
operator-plugin-console-reloaded = Plugin '{ $id }' rechargé sur { $role }.
operator-plugin-console-failed = Le plugin '{ $id }' sur { $role } n'a pas été rechargé : { $error }
operator-plugin-console-not-loaded = Le plugin '{ $id }' n'est pas chargé dans ce processus. Ajoutez-le à [plugins] enabled avec ses autorisations et redémarrez ; un serveur démarré dans un terminal pose la question.
operator-plugin-console-not-running = Aucun plugin '{ $id }' ne tourne dans ce processus.
operator-plugin-console-usage = Utilisation : plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
