### Machine draft. Review it in Crowdin before trusting it.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Ce jeu n'a aucune commande { $command }.
admin-out-of-bounds = { $what } doit aller de { $min } à { $max }.
admin-bound-count = Le nombre
admin-bound-ahead = La distance devant
admin-bound-level = Le niveau
admin-unknown-prop = Aucune propriété de joueur ne s'appelle { $prop }.
admin-wrong-server = Cette opération ne s'exécute pas sur un serveur de jeu.
admin-spawn-failed = L'apparition { $nth } sur { $count } a échoué, donc aucune n'a été conservée : { $error }.
admin-spawn-unknown-kind = le type d'apparition { $kind } est inconnu

admin-gave = Le joueur { $uid } a reçu { $count } × objet { $item }.
admin-gave-capped = Le joueur { $uid } a reçu { $count } × objet { $item }. Une limite en a retenu { $cut } de plus.
admin-teleport-unreachable-home = La scène { $scene } se trouve dans le royaume du joueur { $owner }, qu'une téléportation ne peut pas atteindre.
admin-teleport-unreachable-world = La scène { $scene } se trouve dans le monde du joueur { $owner }, qu'une téléportation ne peut pas atteindre.
admin-teleported-born = Joueur { $uid } téléporté au point d'apparition de la scène { $scene }.
admin-teleported = Joueur { $uid } téléporté en ({ $x }, { $y }, { $z }) dans la scène { $scene }.
admin-teleport-target-away = Le joueur { $target } est hors ligne ou sur un autre serveur de jeu, le joueur { $uid } ne peut donc pas être téléporté jusqu'à lui.
admin-teleport-target-loading = Le joueur { $target } est encore en train de charger une scène, le joueur { $uid } ne peut donc pas encore être téléporté jusqu'à lui. Réessayez dans un instant.
admin-teleport-target-no-spot = Le joueur { $target } n'a aucune position que le serveur puisse lire, le joueur { $uid } ne peut donc pas être téléporté jusqu'à lui.
admin-spawned-monster = Apparition de { $count } × monstre { $id }.
admin-spawned-gadget = Apparition de { $count } × gadget { $id }.
admin-prop-set = { $prop } du joueur { $uid } défini sur { $value }.
admin-godmode-on = Les personnages du joueur { $uid } ne subissent plus de dégâts.
admin-godmode-off = Les personnages du joueur { $uid } subissent de nouveau des dégâts.
admin-healed = { $avatars ->
        [one] { $avatars } personnage soigné
       *[other] { $avatars } personnages soignés
    }.
admin-map-unlocked = Débloqué : { $points ->
        [one] { $points } point
       *[other] { $points } points
    }, { $areas ->
        [one] { $areas } zone
       *[other] { $areas } zones
    } et { $map-areas ->
        [one] { $map-areas } zone de carte
       *[other] { $map-areas } zones de carte
    }.
admin-map-bad-category = La catégorie de carte doit être all, waypoints, statues, domains ou world.
admin-product-bad-kind = Le type de produit doit être mcoin, card ou battle-pass.
admin-product-battle-pass = Passe de combat payant accordé au joueur { $uid }.
admin-product-mcoin = Produit Cristal primaire { $product } accordé au joueur { $uid }.
admin-product-card = Produit carte { $product } accordé au joueur { $uid }.
admin-product-no-shop = Ce jeu est compilé sans la boutique, il n'accorde donc aucun produit.
admin-world-failed = la commande a échoué dans le monde
admin-quest-report-stopped = le rapport de quêtes s'est arrêté avant de répondre

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Aucune quête n'a l'ID { $quest }.
admin-quest-unknown-main = Aucune quête principale n'a l'ID { $main }.
admin-quest-blocked = La quête principale { $main } ne peut pas démarrer sur ce serveur ({ $reasons }). Ajoutez force pour l'accepter quand même.
admin-quest-exists = La quête { $quest } est déjà dans le journal des quêtes.
admin-quest-not-live = La quête { $quest } n'est pas en cours, elle ne peut donc pas être terminée.
admin-quest-main-never-started = La quête principale { $main } n'a jamais été démarrée.
admin-quest-main-ended = La quête principale { $main } est terminée.
admin-quest-conds-not-met = Les conditions d'acceptation de la quête { $quest } ne sont pas remplies.
admin-quest-start-rolled-back = La quête { $quest } a été annulée au démarrage ; elle sera retentée à l'entrée dans une scène.
admin-quest-single-mode = La quête { $quest } ne se joue qu'en dehors du mode Coop. Quittez le mode Coop et réessayez.
admin-quest-main-done = La quête principale { $main } est déjà terminée et ne se répète pas.
admin-quest-coop-point = La quête { $quest } ne dépend pas du point coop actuel.
admin-quest-not-rewind = La quête { $quest } n'est pas une étape de retour.
admin-quest-no-content = La quête { $quest } n'a pas de condition { $index } ; cette liste en contient { $len }.
admin-quest-settled = La quête { $quest } est passée d'elle-même à l'état { $state } au démarrage.
admin-quest-block-no-steps = elle n'a aucune étape
admin-quest-block-no-accept-data = l'étape { $quest } n'a pas de données d'acceptation
admin-quest-block-no-finish-data = l'étape { $quest } n'a pas de données de fin
admin-quest-block-no-exhibition-data = l'exposition { $id } n'a pas de données
admin-quest-block-unknown-type = ce serveur ne sait pas lire { $name }
admin-quest-block-unsupported = ce serveur n'exécute pas { $handler }
admin-quest-block-needs-plugin = { $handler } nécessite le plugin { $plugin }
admin-quest-accepted = Quête { $quest } acceptée.
admin-quest-rewind-no-row = La quête { $quest } est une étape de retour sans ligne d'acceptation, une reconnexion ou une annulation la supprime donc.
admin-quest-rewind-conds-fail = La quête { $quest } est une étape de retour dont les conditions d'acceptation échouent, une reconnexion ou une annulation la supprime donc.
admin-quest-finished = Quête { $quest } terminée.
admin-quest-not-running-fail = La quête { $quest } n'est pas en cours, elle ne peut donc pas échouer.
admin-quest-failed = Quête { $quest } marquée comme échouée.
admin-quest-main-cleared = Quête principale { $main } effacée.
admin-quest-main-finished = Quête principale { $main } terminée.
admin-quest-main-already-finished = La quête principale { $main } était déjà terminée.
admin-quest-main-not-finished = La quête principale { $main } ne s'est pas terminée, car une étape a refusé son acceptation ou sa fin.
admin-quest-main-ended-rollback = La quête principale { $main } est terminée, seul quest clear peut donc la redémarrer.
admin-quest-main-rolled-back = Quête principale { $main } annulée.
admin-quest-main-rolled-back-dropped = Quête principale { $main } annulée puis supprimée, car aucune étape n'a été acceptée de nouveau.
admin-quest-bad-action = L'action de quête doit être accept, finish, fail, clear, finish-parent, rollback, var, global, state ou content.
admin-quest-bad-state = L'état de quête doit être unstarted, running, finished ou failed.
admin-quest-not-running-state = La quête { $quest } n'est pas en cours, elle ne peut donc pas passer à { $state }.
admin-quest-state-set = Quête { $quest } passée à { $state }.
admin-quest-bad-list = La liste de conditions doit être finish ou fail.
admin-quest-negative-progress = La progression doit être de 0 ou plus, pas { $value }.
admin-quest-not-running-progress = La quête { $quest } n'est pas en cours, sa progression ne peut donc pas être définie.
admin-quest-no-list-content = La quête { $quest } n'a pas de condition { $list } { $index } ; sa liste { $list } en contient { $len }.
admin-quest-content-set = Condition { $list } { $index } de la quête { $quest } définie sur { $progress }.
admin-quest-no-var = La quête principale { $main } n'a pas de variable de quête { $index }.
admin-quest-var-set = Variable de quête { $index } de la quête principale { $main } définie sur { $value }.
admin-quest-unknown-global = Aucune variable globale de quête n'a l'ID { $key }.
admin-quest-global-set = Variable globale de quête { $key } définie sur { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Le jeton est absent ou invalide. Envoyez l'un des jetons de [[admin.tokens]] comme jeton bearer.
admin-server-permission-denied = Vous n'avez pas la permission { $node }, nécessaire à cette requête.
admin-server-region-needed = Cette requête a besoin d'une région. Indiquez-en une.
admin-server-bad-region = { $region } n'est pas un nom de région. Un nom de région compte au plus { $max } lettres minuscules, chiffres et tirets bas, commence par une lettre et n'est pas « global ».
admin-server-no-op = La requête n'indique aucune opération.
admin-server-spawn-kind = Une apparition a besoin d'un type de monstre ou de gadget.
admin-server-product-kind = Le type de produit doit être MCOIN, CARD ou BATTLE_PASS.
admin-server-map-category = La catégorie de carte doit être CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS ou WORLD.
admin-server-force-finish = Force ne s'applique qu'à l'acceptation d'une quête. Retirez force de la requête.
admin-server-quest-action = Une requête de quête a besoin d'une action accept ou finish.
admin-server-audit-kind = Un résultat de vérification a besoin d'un type pseudo ou signature.
admin-server-rename-reason = Une réinitialisation de nom a besoin d'un motif : liste noire d'IP, vérification de quête ou motif actif.
admin-server-bad-server-kind = Aucun type de serveur ne s'appelle { $kind }. Les types sont { $kinds }.
admin-server-export-format = L'export est au format { $format }, mais ce serveur lit le format { $wanted }. Exportez de nouveau le joueur depuis un serveur qui écrit le format { $wanted }.
admin-server-bad-ip = { $ip } n'est pas une adresse IP. Écrivez une adresse IPv4 ou IPv6, par exemple 203.0.113.7.
