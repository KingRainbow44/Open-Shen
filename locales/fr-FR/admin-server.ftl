### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Le jeton est absent ou invalide. Envoyez l'un des jetons de [[admin.tokens]] comme jeton bearer.
admin-server-bad-operator-token = Le jeton d'opérateur n'est pas un identifiant de compte suivi d'un jeton de connexion. Relancez open-shen-cli login.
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
admin-server-plugin-message-size = Un message de plugin contient au plus { $channel } octets de canal et { $payload } octets de contenu. Envoyez-en un plus court.
