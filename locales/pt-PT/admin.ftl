### Machine draft. Review it in Crowdin before trusting it.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Este jogo não tem nenhum comando { $command }.
admin-out-of-bounds = { $what } tem de estar entre { $min } e { $max }.
admin-bound-count = A quantidade
admin-bound-ahead = A distância à frente
admin-bound-level = O nível
admin-unknown-prop = Nenhuma propriedade de jogador se chama { $prop }.
admin-wrong-server = Esta operação não é executada num servidor de jogo.
admin-spawn-failed = A geração { $nth } de { $count } falhou, por isso nenhuma foi mantida: { $error }.
admin-spawn-unknown-kind = o tipo de geração { $kind } é desconhecido

admin-gave = O jogador { $uid } recebeu { $count } × item { $item }.
admin-gave-capped = O jogador { $uid } recebeu { $count } × item { $item }. Um limite reteve mais { $cut }.
admin-teleport-unreachable-home = A cena { $scene } está no reino do jogador { $owner }, que um teletransporte não consegue alcançar.
admin-teleport-unreachable-world = A cena { $scene } está no mundo do jogador { $owner }, que um teletransporte não consegue alcançar.
admin-teleported-born = Jogador { $uid } teletransportado para o ponto de surgimento da cena { $scene }.
admin-teleported = Jogador { $uid } teletransportado para ({ $x }, { $y }, { $z }) na cena { $scene }.
admin-teleport-target-away = O jogador { $target } está offline ou noutro servidor de jogo, por isso o jogador { $uid } não pode ser teletransportado até ele.
admin-teleport-target-loading = O jogador { $target } ainda está a carregar uma cena, por isso o jogador { $uid } ainda não pode ser teletransportado até ele. Tente de novo dentro de momentos.
admin-teleport-target-no-spot = O jogador { $target } não tem uma posição que o servidor consiga ler, por isso o jogador { $uid } não pode ser teletransportado até ele.
admin-spawned-monster = Gerados { $count } × monstro { $id }.
admin-spawned-gadget = Gerados { $count } × gadget { $id }.
admin-prop-set = { $prop } do jogador { $uid } definido como { $value }.
admin-godmode-on = As personagens do jogador { $uid } já não sofrem dano.
admin-godmode-off = As personagens do jogador { $uid } voltam a sofrer dano.
admin-healed = { $avatars ->
        [one] Curada { $avatars } personagem
       *[other] Curadas { $avatars } personagens
    }.
admin-map-unlocked = Desbloqueado: { $points ->
        [one] { $points } ponto
       *[other] { $points } pontos
    }, { $areas ->
        [one] { $areas } área
       *[other] { $areas } áreas
    } e { $map-areas ->
        [one] { $map-areas } área do mapa
       *[other] { $map-areas } áreas do mapa
    }.
admin-map-bad-category = A categoria do mapa tem de ser all, waypoints, statues, domains ou world.
admin-product-bad-kind = O tipo de produto tem de ser mcoin, card ou battle-pass.
admin-product-battle-pass = Passe de Batalha pago concedido ao jogador { $uid }.
admin-product-mcoin = Produto de Cristal Gênesis { $product } concedido ao jogador { $uid }.
admin-product-card = Produto de cartão { $product } concedido ao jogador { $uid }.
admin-product-no-shop = Este jogo foi compilado sem a loja, por isso não concede produtos.
admin-world-failed = o comando falhou no mundo
admin-quest-report-stopped = o relatório de missões parou antes de responder

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Nenhuma missão tem o ID { $quest }.
admin-quest-unknown-main = Nenhuma missão principal tem o ID { $main }.
admin-quest-blocked = A missão principal { $main } não pode começar neste servidor ({ $reasons }). Acrescente force para a aceitar mesmo assim.
admin-quest-exists = A missão { $quest } já está no registo de missões.
admin-quest-not-live = A missão { $quest } não está em curso, por isso não pode ser concluída.
admin-quest-main-never-started = A missão principal { $main } nunca foi iniciada.
admin-quest-main-ended = A missão principal { $main } terminou.
admin-quest-conds-not-met = As condições de aceitação da missão { $quest } não se cumprem.
admin-quest-start-rolled-back = A missão { $quest } foi revertida ao começar; será tentada de novo ao entrar numa cena.
admin-quest-single-mode = A missão { $quest } só funciona fora do modo cooperativo. Saia do modo cooperativo e tente de novo.
admin-quest-main-done = A missão principal { $main } já está concluída e não se repete.
admin-quest-coop-point = A missão { $quest } não pertence ao ponto cooperativo atual.
admin-quest-not-rewind = A missão { $quest } não é um passo de retrocesso.
admin-quest-no-content = A missão { $quest } não tem a condição { $index }; essa lista contém { $len }.
admin-quest-settled = A missão { $quest } passou sozinha ao estado { $state } ao começar.
admin-quest-block-no-steps = não tem passos
admin-quest-block-no-accept-data = o passo { $quest } não tem dados de aceitação
admin-quest-block-no-finish-data = o passo { $quest } não tem dados de conclusão
admin-quest-block-no-exhibition-data = a exibição { $id } não tem dados
admin-quest-block-unknown-type = este servidor não consegue ler { $name }
admin-quest-block-unsupported = este servidor não executa { $handler }
admin-quest-block-needs-plugin = { $handler } precisa do plugin { $plugin }
admin-quest-accepted = Missão { $quest } aceite.
admin-quest-rewind-no-row = A missão { $quest } é um passo de retrocesso sem linha de aceitação, por isso um novo início de sessão ou uma reversão descarta-a.
admin-quest-rewind-conds-fail = A missão { $quest } é um passo de retrocesso cujas condições de aceitação falham, por isso um novo início de sessão ou uma reversão descarta-a.
admin-quest-finished = Missão { $quest } concluída.
admin-quest-not-running-fail = A missão { $quest } não está em curso, por isso não pode falhar.
admin-quest-failed = Missão { $quest } marcada como falhada.
admin-quest-main-cleared = Missão principal { $main } limpa.
admin-quest-main-finished = Missão principal { $main } concluída.
admin-quest-main-already-finished = A missão principal { $main } já estava concluída.
admin-quest-main-not-finished = A missão principal { $main } não foi concluída, porque um passo recusou a aceitação ou a conclusão.
admin-quest-main-ended-rollback = A missão principal { $main } terminou, por isso só quest clear a reinicia.
admin-quest-main-rolled-back = Missão principal { $main } revertida.
admin-quest-main-rolled-back-dropped = Missão principal { $main } revertida e depois descartada, porque nenhum passo voltou a ser aceite.
admin-quest-bad-action = A ação de missão tem de ser accept, finish, fail, clear, finish-parent, rollback, var, global, state ou content.
admin-quest-bad-state = O estado de missão tem de ser unstarted, running, finished ou failed.
admin-quest-not-running-state = A missão { $quest } não está em curso, por isso não pode ser definida como { $state }.
admin-quest-state-set = Missão { $quest } definida como { $state }.
admin-quest-bad-list = A lista de condições tem de ser finish ou fail.
admin-quest-negative-progress = O progresso tem de ser 0 ou mais, não { $value }.
admin-quest-not-running-progress = A missão { $quest } não está em curso, por isso o seu progresso não pode ser definido.
admin-quest-no-list-content = A missão { $quest } não tem a condição { $list } { $index }; a sua lista { $list } contém { $len }.
admin-quest-content-set = Condição { $list } { $index } da missão { $quest } definida como { $progress }.
admin-quest-no-var = A missão principal { $main } não tem a variável de missão { $index }.
admin-quest-var-set = Variável de missão { $index } da missão principal { $main } definida como { $value }.
admin-quest-unknown-global = Nenhuma variável global de missão tem o ID { $key }.
admin-quest-global-set = Variável global de missão { $key } definida como { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = O token está em falta ou não é válido. Envie um dos tokens de [[admin.tokens]] como token bearer.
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
