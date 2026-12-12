### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Liste les commandes que vous pouvez exécuter, ou en décrit une.
commands-target-summary = Retient une cible pour les commandes suivantes, ou l'oublie.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } ou { $last }
commands-list-and = { $rest } et { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Vouliez-vous dire { $names } ?
commands-type-help = Tapez help pour lister les commandes.
commands-usage = Utilisation :
commands-expected-parameter = un paramètre nommé
commands-and-more = { $shown } et { $more } de plus
commands-none = aucun
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Le reste de cette réponse a été coupé après { $messages ->
        [one] { $messages } message
       *[other] { $messages } messages
    }.

## Parse errors

commands-error-unclosed-quote = Le guillemet qui commence ici n'est jamais fermé.
commands-error-unknown-command = Il n'existe aucune commande « { $name } ».
commands-error-expected = Attendu : { $expected }, reçu : « { $got } ».
commands-error-expected-at-end = Attendu en fin de ligne : { $expected }.
commands-error-missing-target = Cette commande a besoin d'une cible. Tapez @s, un UID ou un pseudo, ou retenez-en une avec target.
commands-error-not-a-number = Un nombre entier est attendu pour { $name }, reçu : « { $got } ».
commands-error-not-a-float = Un nombre est attendu pour { $name }, reçu : « { $got } ».
commands-error-not-a-duration = Une durée est attendue pour { $name }, par exemple { $examples }, reçu : « { $got } ».
commands-error-duration-too-long = « { $got } » dépasse la limite de { $max } secondes.
commands-error-out-of-range = La valeur de { $name } doit aller de { $min } à { $max }, reçu : { $got }.
commands-error-unknown-choice = « { $got } » n'est pas une valeur valide pour { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = « { $got } » n'est pas un ID valide (type : { $noun }).
commands-error-no-such-id = Introuvable : { $noun } d'ID { $id }.
commands-error-no-such-name = Introuvable : { $noun } « { $name } ».
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = « { $name } » correspond à { $count } { $things } : { $candidates }. Tapez l'ID.
commands-error-bad-selector = « { $got } » n'est pas une cible. Tapez @s, @a, @w, @<uid>, un UID ou un pseudo.
commands-error-self-needs-player = Seul un joueur peut cibler @s. Tapez plutôt un UID ou un pseudo.
commands-error-unknown-uid = Aucun joueur connu n'a l'UID { $uid }. Écrivez @{ $uid } pour le cibler quand même.
commands-error-ambiguous-target = « { $word } » peut se lire à la fois comme la cible et comme <{ $argument }> pour la cible retenue. Écrivez la cible sous la forme @<uid> ou @s.
commands-error-target-past-unknown = Ce serveur ne sait pas lire <{ $name }> et ne peut donc pas trouver la cible dans cette ligne. Désignez la cible avec target, ou avec la cible de la requête, et retirez-la de la ligne.
commands-error-player-past-unknown = « { $word } » vient après <{ $name }>, que ce serveur ne sait pas lire, et ne peut donc pas être la cible. Mettez-le entre guillemets si ce n'est pas un joueur, ou retirez-le et désignez la cible avec target ou avec la cible de la requête.
commands-error-bad-uid = « { $got } » n'est pas un UID valide.
commands-error-no-such-player = Aucun joueur en ligne ne s'appelle « { $name } ».
commands-error-ambiguous-player = « { $name } » correspond à { $count } joueurs en ligne : { $uids }. Tapez plutôt l'UID.
commands-error-not-a-coordinate = Une coordonnée est attendue pour { $axis }, par exemple 120, ~ ou ~-5, reçu : « { $got } ».
commands-error-short-position = Une position est un joueur ou trois coordonnées, x y z, reçu : { $got ->
        [one] { $got } coordonnée
       *[other] { $got } coordonnées
    }.
commands-error-many-as-position = « { $got } » désigne plus d'un joueur, alors qu'une position n'en désigne qu'un. Tapez @<uid> ou un pseudo.
commands-error-scene-after-player = Une scène ne peut suivre que trois coordonnées, x y z, donc « { $got } » ne peut pas suivre un joueur.
commands-error-too-long = { $name } fait { $chars } caractères, au-delà de la limite de { $max }.
commands-error-too-few = { $name } demande au moins { $min } valeurs, reçu : { $got }.
commands-error-incomplete = La commande est incomplète.
commands-error-unexpected = La commande se termine avant « { $got } ».
commands-error-unknown-parameter = Il n'existe aucun paramètre « { $got } ». Cette commande accepte { $params }.
commands-error-parameter-shaped = « { $got } » se lit comme un paramètre nommé. Pour l'utiliser comme <{ $name }>, mettez-le entre guillemets.
commands-error-not-one-word = { $name } ne peut pas être lu à partir d'un seul mot.
commands-error-repeated-parameter = Le paramètre { $name } est donné deux fois, comme « { $first } » et comme « { $second } ».
commands-error-no-such-page = Il n'y a pas de page { $page }. Tapez help { $pages } pour la dernière page.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Une position avec ~ part de la vôtre, et la console, la CLI et l'API d'administration n'en ont pas. Tapez la position sous la forme X Y Z.
commands-unresolved-unread = Votre position n'a pas pu être lue pour ~. Tapez la position sous la forme X Y Z.
commands-unresolved-other-scene = Une position avec ~ se lit dans votre scène { $current }, elle ne peut donc pas désigner la scène { $scene }. Retirez la scène, ou tapez la position sous la forme X Y Z.
commands-unresolved-too-far = Une coordonnée avec ~ dépasse la plus grande valeur qu'une coordonnée peut contenir.
commands-unresolved-other-world = Le joueur { $uid } n'est pas dans votre monde, donc ~ ne peut pas le placer. Utilisez tp @{ $uid } @s pour l'amener jusqu'à vous.
commands-unresolved-offline = Le joueur { $uid } est hors ligne. Cette commande a besoin d'un joueur en ligne.

## A command reading an argument its own tree never gave it

commands-argument-missing = La commande a lu l'argument { $name }, qu'elle n'a jamais reçu.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = La commande a lu l'argument { $name } comme { $wanted }, ce qu'il n'est pas.
commands-argument-as-int = un nombre entier
commands-argument-as-u32 = un nombre entier à partir de 0
commands-argument-as-float = un nombre
commands-argument-as-id = un ID
commands-argument-as-ids = une liste d'ID
commands-argument-as-text = du texte
commands-argument-as-words = une liste de mots
commands-argument-as-position = une position
commands-argument-as-list = une liste

## Completion hints, shown after <name> in parentheses

commands-hint-range = de { $min } à { $max }
commands-hint-float = un nombre
commands-hint-duration-open = { $min ->
        [one] { $min } seconde
       *[other] { $min } secondes
    } ou plus, par exemple 90 ou 2h
commands-hint-duration = de { $min } à { $max } secondes, par exemple 90 ou 1m30s
commands-hint-lookup = { $noun } : nom ou ID
commands-hint-player = @s, @a, @w, un UID ou un pseudo

## Help

commands-help-commands-page = Commandes (page { $page } sur { $pages })
commands-help-permissions-page = Permissions (page { $page } sur { $pages })
commands-help-next-page = Tapez help { $next } pour la page suivante, ou help <command> pour les détails.
commands-help-details = Tapez help <command> pour les détails.
commands-help-aliases = Alias : { $aliases }.
commands-help-showing = { $shown } chemins affichés sur { $paths }.
commands-help-narrow = Tapez { $help } <subcommand> pour affiner.
commands-help-permission = Permission : { $node }
commands-help-parameter = Paramètre :
commands-help-targets-player = Cible un joueur, en ligne ou hors ligne.
commands-help-targets-online = Cible un joueur en ligne.

## Running a line

commands-denied = Vous n'avez pas la permission { $node }, nécessaire à cette commande.
commands-no-command = Aucune commande ne s'appelle { $name }.
commands-target-set = Les commandes visent maintenant { $player }.
commands-target-cleared = Les commandes ne visent plus de joueur retenu.
commands-no-memory = Rien ici ne retient de cible. Ajoutez plutôt @<uid> à chaque ligne.
commands-no-world = Un opérateur n'a pas de monde pour @w. Retenez un joueur avec target, et @w désignera alors le sien.
commands-no-world-typed = Un opérateur n'a pas de monde pour @w. Ajoutez plutôt @<uid> à la ligne.
commands-self-needs-player = Seul un joueur peut cibler @s. Ajoutez plutôt @<uid> à la ligne.
commands-needs-target = Cette commande a besoin d'une cible. Ajoutez @<uid> à la ligne.
commands-needs-target-remember = Cette commande a besoin d'une cible. Ajoutez @<uid> à la ligne, ou retenez-en une avec target.
commands-nobody-online = Aucun joueur n'est en ligne.
commands-ran = La commande s'est exécutée.
commands-failed = La commande a échoué.

## A line run for several players

commands-fan-ran-all = La commande s'est exécutée pour { $total } joueurs.
commands-fan-ran-some = La commande s'est exécutée pour { $ran } joueurs sur { $total }.
commands-fan-failed-all = La commande a échoué pour les { $total } joueurs.
commands-fan-none-in-time = Aucun joueur n'a confirmé la commande à temps.
commands-fan-late = Le joueur { $uid } n'a pas répondu à temps. La commande peut encore aboutir chez lui ; vérifiez avant de la relancer.
commands-fan-unsent = Le délai de la commande a expiré avant qu'elle n'atteigne le joueur { $uid }. Relancez-la pour ce joueur.
commands-fan-player = Joueur { $uid } :
commands-fan-more = ...et { $more } de plus.

## Permission changes

commands-account-set = Le compte { $id } détient maintenant { $set }.
commands-account-gap = Le nœud { $node } n'accorde aucune de ses sous-commandes. Ajoutez { $grant } pour les accorder, et rien de plus.
commands-account-replaced = Ensemble de permissions remplacé sur { $count ->
        [one] { $count } compte
       *[other] { $count } comptes
    }.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] niveau de guerre abyssale
   *[other] niveaux de guerre abyssale
}
commands-noun-activity = { $count ->
    [one] événement
   *[other] événements
}
commands-noun-amusement-stage = { $count ->
    [one] étape d'amusement
   *[other] étapes d'amusement
}
commands-noun-avatar = { $count ->
    [one] personnage
   *[other] personnages
}
commands-noun-catchable-monster = { $count ->
    [one] monstre
   *[other] monstres
}
commands-noun-chess-map = { $count ->
    [one] carte d'échecs
   *[other] cartes d'échecs
}
commands-noun-daily-task = { $count ->
    [one] mission quotidienne
   *[other] missions quotidiennes
}
commands-noun-drop-tag = { $count ->
    [one] étiquette de butin
   *[other] étiquettes de butin
}
commands-noun-dungeon = { $count ->
    [one] domaine
   *[other] domaines
}
commands-noun-effigy2-level = { $count ->
    [one] niveau d'effigie
   *[other] niveaux d'effigie
}
commands-noun-effigy-challenge = { $count ->
    [one] défi d'effigie
   *[other] défis d'effigie
}
commands-noun-expedition-path = { $count ->
    [one] itinéraire d'expédition
   *[other] itinéraires d'expédition
}
commands-noun-explore-area = { $count ->
    [one] zone d'exploration
   *[other] zones d'exploration
}
commands-noun-fish-bait = { $count ->
    [one] appât
   *[other] appâts
}
commands-noun-fungus = { $count ->
    [one] champignon
   *[other] champignons
}
commands-noun-fungus-cultivate = { $count ->
    [one] culture de champignon
   *[other] cultures de champignons
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] domaine d'histoire des champignons
   *[other] domaines d'histoire des champignons
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] domaine d'entraînement des champignons
   *[other] domaines d'entraînement des champignons
}
commands-noun-gadget = { $count ->
    [one] gadget
   *[other] gadgets
}
commands-noun-gallery = { $count ->
    [one] galerie
   *[other] galeries
}
commands-noun-gcg-card = { $count ->
    [one] carte
   *[other] cartes
}
commands-noun-gcg-char = { $count ->
    [one] carte de personnage
   *[other] cartes de personnage
}
commands-noun-gcg-guest = { $count ->
    [one] invité du jeu de cartes
   *[other] invités du jeu de cartes
}
commands-noun-gcg-level = { $count ->
    [one] niveau du jeu de cartes
   *[other] niveaux du jeu de cartes
}
commands-noun-group = { $count ->
    [one] groupe
   *[other] groupes
}
commands-noun-group-config = { $count ->
    [one] configuration de groupe
   *[other] configurations de groupe
}
commands-noun-group-link = { $count ->
    [one] lien de groupe
   *[other] liens de groupe
}
commands-noun-group-var = { $count ->
    [one] variable de groupe
   *[other] variables de groupe
}
commands-noun-hide-and-seek-map = { $count ->
    [one] carte de cache-cache
   *[other] cartes de cache-cache
}
commands-noun-home-module = { $count ->
    [one] module de royaume
   *[other] modules de royaume
}
commands-noun-irodori-level = { $count ->
    [one] niveau d'Irodori
   *[other] niveaux d'Irodori
}
commands-noun-irodori-theme = { $count ->
    [one] thème d'Irodori
   *[other] thèmes d'Irodori
}
commands-noun-item = { $count ->
    [one] objet
   *[other] objets
}
commands-noun-level-tag = { $count ->
    [one] étiquette de niveau
   *[other] étiquettes de niveau
}
commands-noun-main-quest = { $count ->
    [one] quête principale
   *[other] quêtes principales
}
commands-noun-monster = { $count ->
    [one] monstre
   *[other] monstres
}
commands-noun-monster-affix = { $count ->
    [one] affixe de monstre
   *[other] affixes de monstre
}
commands-noun-mp-play = { $count ->
    [one] jeu multijoueur
   *[other] jeux multijoueurs
}
commands-noun-open-state = { $count ->
    [one] état de déblocage
   *[other] états de déblocage
}
commands-noun-point = { $count ->
    [one] point
   *[other] points
}
commands-noun-product-card = { $count ->
    [one] produit carte
   *[other] produits carte
}
commands-noun-product-mcoin = { $count ->
    [one] produit Cristal primaire
   *[other] produits Cristal primaire
}
commands-noun-quest = { $count ->
    [one] quête
   *[other] quêtes
}
commands-noun-rand-task = { $count ->
    [one] tâche aléatoire
   *[other] tâches aléatoires
}
commands-noun-ranked-gallery = { $count ->
    [one] galerie classée
   *[other] galeries classées
}
commands-noun-running-quest = { $count ->
    [one] quête
   *[other] quêtes
}
commands-noun-scene = { $count ->
    [one] scène
   *[other] scènes
}
commands-noun-server-buff = { $count ->
    [one] buff de serveur
   *[other] buffs de serveur
}
commands-noun-slab-dungeon = { $count ->
    [one] domaine des tablettes
   *[other] domaines des tablettes
}
commands-noun-spawnable-gadget = { $count ->
    [one] gadget
   *[other] gadgets
}
commands-noun-suite = { $count ->
    [one] suite
   *[other] suites
}
commands-noun-talk = { $count ->
    [one] dialogue
   *[other] dialogues
}
commands-noun-vintage-hunt = { $count ->
    [one] chasse vintage
   *[other] chasses vintage
}
commands-noun-unknown = { $count ->
    [one] valeur
   *[other] valeurs
}
