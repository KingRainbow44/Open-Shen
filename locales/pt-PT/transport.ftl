### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = Não tem a permissão { $node }, de que este pedido precisa.
transport-admin-player-offline = O jogador { $uid } está offline. Este comando precisa de um jogador online.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Não encontrado: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = O jogo recusou o pedido ({ $retcode }).
transport-admin-not-here = Este servidor de jogo não tem o jogador. Tente novamente.
transport-admin-wrong-server = Este pedido não é executado neste servidor.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = «{ $what }» não está disponível. Tente novamente mais tarde.
# $what names a server kind or "command".
transport-admin-timeout = «{ $what }» não respondeu a tempo. Tente novamente mais tarde.
transport-admin-internal = O servidor não conseguiu concluir o pedido: { $what }.
