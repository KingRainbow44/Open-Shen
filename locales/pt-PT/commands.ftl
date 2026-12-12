### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Lista os comandos que pode executar, ou descreve um deles.
commands-target-summary = Memoriza um alvo para os comandos seguintes, ou esquece-o.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } ou { $last }
commands-list-and = { $rest } e { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Queria dizer { $names }?
commands-type-help = Escreva help para listar os comandos.
commands-usage = Utilização:
commands-expected-parameter = um parâmetro com nome
commands-and-more = { $shown } e mais { $more }
commands-none = nenhum
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = O resto desta resposta foi cortado após { $messages ->
        [one] { $messages } mensagem
       *[other] { $messages } mensagens
    }.

## Parse errors

commands-error-unclosed-quote = As aspas que abrem aqui nunca são fechadas.
commands-error-unknown-command = Não existe nenhum comando «{ $name }».
commands-error-expected = Esperado: { $expected }, recebido: «{ $got }».
commands-error-expected-at-end = Esperado no fim da linha: { $expected }.
commands-error-missing-target = Este comando precisa de um alvo. Escreva @s, um UID ou uma alcunha, ou memorize um com target.
commands-error-not-a-number = Esperava-se um número inteiro para { $name }, recebido: «{ $got }».
commands-error-not-a-float = Esperava-se um número para { $name }, recebido: «{ $got }».
commands-error-not-a-duration = Esperava-se uma duração para { $name }, como { $examples }, recebido: «{ $got }».
commands-error-duration-too-long = «{ $got }» excede o limite permitido de { $max } segundos.
commands-error-out-of-range = O valor de { $name } tem de estar entre { $min } e { $max }, recebido: { $got }.
commands-error-unknown-choice = «{ $got }» não é um valor válido para { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = «{ $got }» não é um ID válido (tipo: { $noun }).
commands-error-no-such-id = Sem resultados: { $noun } com o ID { $id }.
commands-error-no-such-name = Sem resultados: { $noun } «{ $name }».
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = «{ $name }» corresponde a { $count } { $things }: { $candidates }. Escreva o ID.
commands-error-bad-selector = «{ $got }» não é um alvo. Escreva @s, @a, @w, @<uid>, um UID ou uma alcunha.
commands-error-self-needs-player = Só um jogador pode usar @s como alvo. Escreva antes um UID ou uma alcunha.
commands-error-unknown-uid = Nenhum jogador conhecido tem o UID { $uid }. Escreva @{ $uid } para o usar como alvo mesmo assim.
commands-error-ambiguous-target = «{ $word }» lê-se tanto como o alvo como <{ $argument }> para o alvo memorizado. Escreva o alvo como @<uid> ou @s.
commands-error-target-past-unknown = Este servidor não consegue ler <{ $name }>, por isso não encontra o alvo nesta linha. Indique o alvo com target, ou com o alvo do pedido, e retire-o da linha.
commands-error-player-past-unknown = «{ $word }» vem depois de <{ $name }>, que este servidor não consegue ler, por isso não pode ser o alvo. Coloque-o entre aspas se não for um jogador, ou retire-o e indique o alvo com target ou com o alvo do pedido.
commands-error-bad-uid = «{ $got }» não é um UID válido.
commands-error-no-such-player = Nenhum jogador online se chama «{ $name }».
commands-error-ambiguous-player = «{ $name }» corresponde a { $count } jogadores online: { $uids }. Escreva antes o UID.
commands-error-not-a-coordinate = Esperava-se uma coordenada para { $axis }, como 120, ~ ou ~-5, recebido: «{ $got }».
commands-error-short-position = Uma posição é um jogador ou três coordenadas, x y z, recebido: { $got ->
        [one] { $got } coordenada
       *[other] { $got } coordenadas
    }.
commands-error-many-as-position = «{ $got }» designa mais de um jogador, e uma posição designa apenas um. Escreva @<uid> ou uma alcunha.
commands-error-scene-after-player = Uma cena só pode vir depois de três coordenadas, x y z, por isso «{ $got }» não pode vir depois de um jogador.
commands-error-too-long = { $name } tem { $chars } caracteres, acima do limite de { $max }.
commands-error-too-few = { $name } precisa de pelo menos { $min } valores, recebido: { $got }.
commands-error-incomplete = O comando está incompleto.
commands-error-unexpected = O comando termina antes de «{ $got }».
commands-error-unknown-parameter = Não existe nenhum parâmetro «{ $got }». Este comando aceita { $params }.
commands-error-parameter-shaped = «{ $got }» lê-se como um parâmetro com nome. Para o usar como <{ $name }>, coloque-o entre aspas.
commands-error-not-one-word = { $name } não pode ser lido a partir de uma única palavra.
commands-error-repeated-parameter = O parâmetro { $name } foi indicado duas vezes, como «{ $first }» e como «{ $second }».
commands-error-no-such-page = Não existe a página { $page }. Escreva help { $pages } para ver a última página.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Uma posição com ~ parte da sua, e a consola, a CLI e a API de administração não têm nenhuma. Escreva a posição como X Y Z.
commands-unresolved-unread = Não foi possível ler a sua posição para ~. Escreva a posição como X Y Z.
commands-unresolved-other-scene = Uma posição com ~ é lida na sua cena { $current }, por isso não pode designar a cena { $scene }. Retire a cena, ou escreva a posição como X Y Z.
commands-unresolved-too-far = Uma coordenada com ~ ultrapassa o maior valor que uma coordenada pode ter.
commands-unresolved-other-world = O jogador { $uid } não está no seu mundo, por isso ~ não o pode posicionar. Use tp @{ $uid } @s para o trazer até si.
commands-unresolved-offline = O jogador { $uid } está offline. Este comando precisa de um jogador online.

## A command reading an argument its own tree never gave it

commands-argument-missing = O comando leu o argumento { $name }, que nunca recebeu.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = O comando leu o argumento { $name } como { $wanted }, o que ele não é.
commands-argument-as-int = um número inteiro
commands-argument-as-u32 = um número inteiro a partir de 0
commands-argument-as-float = um número
commands-argument-as-id = um ID
commands-argument-as-ids = uma lista de ID
commands-argument-as-text = texto
commands-argument-as-words = uma lista de palavras
commands-argument-as-position = uma posição
commands-argument-as-list = uma lista

## Completion hints, shown after <name> in parentheses

commands-hint-range = de { $min } a { $max }
commands-hint-float = um número
commands-hint-duration-open = { $min ->
        [one] { $min } segundo
       *[other] { $min } segundos
    } ou mais, por exemplo 90 ou 2h
commands-hint-duration = de { $min } a { $max } segundos, por exemplo 90 ou 1m30s
commands-hint-lookup = { $noun }: nome ou ID
commands-hint-player = @s, @a, @w, um UID ou uma alcunha

## Help

commands-help-commands-page = Comandos (página { $page } de { $pages })
commands-help-permissions-page = Permissões (página { $page } de { $pages })
commands-help-next-page = Escreva help { $next } para a página seguinte, ou help <command> para ver os detalhes.
commands-help-details = Escreva help <command> para ver os detalhes.
commands-help-aliases = Alias: { $aliases }.
commands-help-showing = A mostrar { $shown } de { $paths } caminhos.
commands-help-narrow = Escreva { $help } <subcommand> para os restringir.
commands-help-permission = Permissão: { $node }
commands-help-parameter = Parâmetro:
commands-help-targets-player = Tem como alvo um jogador, online ou offline.
commands-help-targets-online = Tem como alvo um jogador online.

## Running a line

commands-denied = Não tem a permissão { $node }, de que este comando precisa.
commands-no-command = Nenhum comando se chama { $name }.
commands-target-set = Os comandos visam agora { $player }.
commands-target-cleared = Os comandos já não visam um jogador memorizado.
commands-no-memory = Nada aqui memoriza um alvo. Acrescente antes @<uid> a cada linha.
commands-no-world = Um operador não tem mundo para @w. Memorize um jogador com target e @w passa a designar o dele.
commands-no-world-typed = Um operador não tem mundo para @w. Acrescente antes @<uid> à linha.
commands-self-needs-player = Só um jogador pode usar @s como alvo. Acrescente antes @<uid> à linha.
commands-needs-target = Este comando precisa de um alvo. Acrescente @<uid> à linha.
commands-needs-target-remember = Este comando precisa de um alvo. Acrescente @<uid> à linha, ou memorize um com target.
commands-nobody-online = Nenhum jogador está online.
commands-ran = O comando foi executado.
commands-failed = O comando falhou.

## A line run for several players

commands-fan-ran-all = O comando foi executado para { $total } jogadores.
commands-fan-ran-some = O comando foi executado para { $ran } de { $total } jogadores.
commands-fan-failed-all = O comando falhou para todos os { $total } jogadores.
commands-fan-none-in-time = Nenhum jogador confirmou o comando a tempo.
commands-fan-late = O jogador { $uid } não respondeu a tempo. O comando ainda pode terminar lá; verifique antes de o executar de novo.
commands-fan-unsent = O tempo do comando esgotou-se antes de chegar ao jogador { $uid }. Execute-o de novo para esse jogador.
commands-fan-player = Jogador { $uid }:
commands-fan-more = ...e mais { $more }.

## Permission changes

commands-account-set = A conta { $id } tem agora { $set }.
commands-account-gap = O nó { $node } não concede nenhum dos seus subcomandos. Acrescente { $grant } para os conceder, e nada mais.
commands-account-replaced = Conjunto de permissões substituído em { $count ->
        [one] { $count } conta
       *[other] { $count } contas
    }.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] nível de guerra abissal
   *[other] níveis de guerra abissal
}
commands-noun-activity = { $count ->
    [one] evento
   *[other] eventos
}
commands-noun-amusement-stage = { $count ->
    [one] fase de diversão
   *[other] fases de diversão
}
commands-noun-avatar = { $count ->
    [one] personagem
   *[other] personagens
}
commands-noun-catchable-monster = { $count ->
    [one] monstro
   *[other] monstros
}
commands-noun-chess-map = { $count ->
    [one] mapa de xadrez
   *[other] mapas de xadrez
}
commands-noun-daily-task = { $count ->
    [one] comissão diária
   *[other] comissões diárias
}
commands-noun-drop-tag = { $count ->
    [one] etiqueta de espólio
   *[other] etiquetas de espólio
}
commands-noun-dungeon = { $count ->
    [one] domínio
   *[other] domínios
}
commands-noun-effigy2-level = { $count ->
    [one] nível de efígie
   *[other] níveis de efígie
}
commands-noun-effigy-challenge = { $count ->
    [one] desafio de efígie
   *[other] desafios de efígie
}
commands-noun-expedition-path = { $count ->
    [one] rota de expedição
   *[other] rotas de expedição
}
commands-noun-explore-area = { $count ->
    [one] área de exploração
   *[other] áreas de exploração
}
commands-noun-fish-bait = { $count ->
    [one] isco
   *[other] iscos
}
commands-noun-fungus = { $count ->
    [one] fungo
   *[other] fungos
}
commands-noun-fungus-cultivate = { $count ->
    [one] cultivo de fungos
   *[other] cultivos de fungos
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] domínio de história dos fungos
   *[other] domínios de história dos fungos
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] domínio de treino dos fungos
   *[other] domínios de treino dos fungos
}
commands-noun-gadget = { $count ->
    [one] gadget
   *[other] gadgets
}
commands-noun-gallery = { $count ->
    [one] galeria
   *[other] galerias
}
commands-noun-gcg-card = { $count ->
    [one] carta
   *[other] cartas
}
commands-noun-gcg-char = { $count ->
    [one] carta de personagem
   *[other] cartas de personagem
}
commands-noun-gcg-guest = { $count ->
    [one] convidado do jogo de cartas
   *[other] convidados do jogo de cartas
}
commands-noun-gcg-level = { $count ->
    [one] nível do jogo de cartas
   *[other] níveis do jogo de cartas
}
commands-noun-group = { $count ->
    [one] grupo
   *[other] grupos
}
commands-noun-group-config = { $count ->
    [one] configuração de grupo
   *[other] configurações de grupo
}
commands-noun-group-link = { $count ->
    [one] ligação de grupo
   *[other] ligações de grupo
}
commands-noun-group-var = { $count ->
    [one] variável de grupo
   *[other] variáveis de grupo
}
commands-noun-hide-and-seek-map = { $count ->
    [one] mapa de escondidas
   *[other] mapas de escondidas
}
commands-noun-home-module = { $count ->
    [one] módulo de reino
   *[other] módulos de reino
}
commands-noun-irodori-level = { $count ->
    [one] nível de Irodori
   *[other] níveis de Irodori
}
commands-noun-irodori-theme = { $count ->
    [one] tema de Irodori
   *[other] temas de Irodori
}
commands-noun-item = { $count ->
    [one] item
   *[other] itens
}
commands-noun-level-tag = { $count ->
    [one] etiqueta de nível
   *[other] etiquetas de nível
}
commands-noun-main-quest = { $count ->
    [one] missão principal
   *[other] missões principais
}
commands-noun-monster = { $count ->
    [one] monstro
   *[other] monstros
}
commands-noun-monster-affix = { $count ->
    [one] afixo de monstro
   *[other] afixos de monstro
}
commands-noun-mp-play = { $count ->
    [one] jogo multijogador
   *[other] jogos multijogador
}
commands-noun-open-state = { $count ->
    [one] estado de desbloqueio
   *[other] estados de desbloqueio
}
commands-noun-point = { $count ->
    [one] ponto
   *[other] pontos
}
commands-noun-product-card = { $count ->
    [one] produto de cartão
   *[other] produtos de cartão
}
commands-noun-product-mcoin = { $count ->
    [one] produto de Cristal Gênesis
   *[other] produtos de Cristal Gênesis
}
commands-noun-quest = { $count ->
    [one] missão
   *[other] missões
}
commands-noun-rand-task = { $count ->
    [one] tarefa aleatória
   *[other] tarefas aleatórias
}
commands-noun-ranked-gallery = { $count ->
    [one] galeria classificatória
   *[other] galerias classificatórias
}
commands-noun-running-quest = { $count ->
    [one] missão
   *[other] missões
}
commands-noun-scene = { $count ->
    [one] cena
   *[other] cenas
}
commands-noun-server-buff = { $count ->
    [one] bónus de servidor
   *[other] bónus de servidor
}
commands-noun-slab-dungeon = { $count ->
    [one] domínio das lajes
   *[other] domínios das lajes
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
    [one] diálogo
   *[other] diálogos
}
commands-noun-vintage-hunt = { $count ->
    [one] caça vintage
   *[other] caças vintage
}
commands-noun-unknown = { $count ->
    [one] valor
   *[other] valores
}
