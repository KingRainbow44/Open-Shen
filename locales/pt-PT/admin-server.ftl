### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = O token está em falta ou não é válido. Envie um dos tokens de [[admin.tokens]] como token bearer.
admin-server-bad-operator-token = O token de operador não é um id de conta e um token de sessão. Execute open-shen-cli login novamente.
admin-server-permission-denied = Não tem a permissão { $node }, de que este pedido precisa.
admin-server-region-needed = Este pedido precisa de uma região. Indique uma.
admin-server-bad-region = { $region } não é um nome de região. Um nome de região tem no máximo { $max } letras minúsculas, algarismos e sublinhados, começa por uma letra e não é «global».
admin-server-no-op = O pedido não indica nenhuma operação.
admin-server-spawn-kind = Uma geração precisa de um tipo de monstro ou de gadget.
admin-server-product-kind = O tipo de produto tem de ser MCOIN, CARD ou BATTLE_PASS.
admin-server-map-category = A categoria do mapa tem de ser CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS ou WORLD.
admin-server-force-finish = Force só se aplica à aceitação de uma missão. Retire force do pedido.
admin-server-quest-action = Um pedido de missão precisa de uma ação accept ou finish.
admin-server-audit-kind = Um resultado de revisão precisa do tipo alcunha ou assinatura.
admin-server-rename-reason = Uma reposição de nome precisa de um motivo: lista negra de IP, revisão de missão ou motivo ativo.
admin-server-bad-server-kind = Nenhum tipo de servidor se chama { $kind }. Os tipos são { $kinds }.
admin-server-export-format = A exportação está no formato { $format }, mas este servidor lê o formato { $wanted }. Exporte o jogador de novo a partir de um servidor que escreva o formato { $wanted }.
admin-server-bad-ip = { $ip } não é um endereço IP. Escreva um endereço IPv4 ou IPv6, como 203.0.113.7.
admin-server-plugin-message-size = Uma mensagem de plugin leva no máximo { $channel } bytes de canal e { $payload } bytes de conteúdo. Envie uma mais curta.
