### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Comandos de operador para o servidor de administração de uma região.
operator-cli-param-endpoint = `https://` usa TLS; um `http://` simples só chega a um endereço de loopback.
operator-cli-param-token = Prefira a variável: um argumento aparece nas listas de processos.
operator-cli-param-ca = Um certificado PEM em que confiar além das raízes do sistema, como o `cert.pem` do servidor.
operator-cli-param-region = Uma região diferente da do servidor de administração.
operator-cli-param-language = O idioma da ajuda e das mensagens desta ferramenta, uma etiqueta BCP 47 como `ja-JP`. As respostas chegam na `[admin] language` do servidor de administração.
operator-cli-account-create-summary = A palavra-passe é uma linha lida de stdin, nunca um argumento.
operator-cli-account-permissions-replace-summary = Cada conta que tenha exatamente FROM recebe TO.
operator-cli-account-ban-summary = Permanente sem `--until`.
operator-cli-account-ban-param-reason = O cliente 7.2 só mostra os seus próprios códigos, como `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: a cena atual.
operator-cli-player-quest-param-force = Aceita para além da verificação de início; recusado numa conclusão.
operator-cli-player-mail-param-item-limit-type = O tipo de limite de itens em que a recolha conta; 0, nenhum, como os correios muip oficiais.
operator-cli-player-audit-result-summary = Um veredicto de moderação sobre a alcunha ou a assinatura que o jogador definiu.
operator-cli-player-rename-audit-result-summary = Um veredicto de moderação sobre a mudança de nome de item que `rename_id` indica, pendente como `name`.
operator-cli-player-rename-reset-summary = Apaga o nome definido da personagem; o motivo escolhe o correio.
operator-cli-player-charge-back-summary = `currency` é o seu ID de item; o saldo pode ficar abaixo de zero.
operator-cli-player-ban-summary = Permanente sem `--until`.
operator-cli-player-ban-param-reason = O cliente 7.2 só mostra os seus próprios códigos, como `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = A última gravação; as alterações não gravadas de um jogador online não estão incluídas.
operator-cli-player-import-summary = Substitui todo o jogador guardado; tem de estar offline.
operator-cli-server-list-param-kind = Um tipo de servidor como `game`; todos os tipos se for omitido.
operator-cli-server-quest-report-summary = O relatório de missões em direto de um jogo, o ativo mais baixo sem `--server`.
operator-cli-server-quest-report-param-main = Uma missão principal; todas se for omitida.
operator-cli-mail-global-send-param-begin = A hora de envio se for omitido.
operator-cli-mail-global-send-param-created-before = As contas criadas nesse momento ou depois nunca recebem o correio; a hora de envio se for omitido.
operator-cli-activity-calendar-disable-banner-summary = Define uma entrada de banner que termina agora; `remove banner` repõe a predefinição de um permanente.
operator-cli-activity-calendar-enable-banner-summary = Define uma entrada de banner de agora até `--end`, 2031-01-01 UTC se for omitido.
operator-cli-activity-calendar-remove-summary = Remove a entrada desse tipo e id; o calendário de um banner permanente volta a abrir a sua predefinição.
operator-cli-activity-calendar-remove-param-id = O id do calendário, ou o id da temporada de uma entrada `battle-pass`.
operator-cli-activity-calendar-set-summary = Adiciona uma entrada ao calendário da região, ou substitui a que tem o mesmo tipo e id.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, um código `NewActivityCondType` e os seus parâmetros; todas têm de se cumprir.
operator-cli-activity-calendar-set-banner-summary = Abre uma linha de `Server/GachaScheduleConfig.json` com um id de calendário de BEGIN até END.
operator-cli-activity-calendar-set-banner-param-schedule-id = O `gacha_schedule_id` que o cliente envia; use um novo em cada edição. O `permanentScheduleId` de uma linha substitui o seu banner permanente.
operator-cli-activity-calendar-set-banner-param-banner-id = O `id` da linha em `Server/GachaScheduleConfig.json` do pacote.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, como em `2026-11-20T18:00:00Z`; o banner abre a esta hora.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; o banner fecha a esta hora. Um fim já passado fecha o calendário de imediato.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` para um nível de jogador, `4:QUEST` para uma missão concluída; todas têm de se cumprir.
operator-cli-activity-calendar-set-banner-param-payload = O `BannerOverridesBin` codificado, enviado tal como está; sem ele, as listas da linha.
operator-cli-offline-op-dead-list-param-limit = O dbgate lista no máximo 100 por página.
operator-cli-offline-op-dead-list-param-after-uid = O cursor que uma página cheia imprime em último lugar.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, como em `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` é um caminho nos anfitriões gate.
operator-cli-audit-list-summary = Os mais recentes primeiro.
operator-cli-audit-list-param-caller = A forma de auditoria, como `token ops` ou `player 100000001`.
operator-cli-plugins-summary = Plugins de servidor, consultados em cada servidor da região.
operator-cli-plugins-disable-summary = Até ser ativado de novo ou o seu servidor reiniciar.
operator-cli-plugins-reload-summary = Volta a ler a pasta do plugin; um servidor cuja nova compilação falha mantém a anterior.
operator-cli-plugins-send-summary = Entregue ao plugin como mensagem de `admin`.
operator-cli-plugins-send-param-kind = Um tipo de servidor como `game`; todos os tipos que executam plugins se omitido.
operator-cli-run-summary = Executa uma linha de comando num jogo que a registou.
operator-cli-shell-summary = Escreve linhas de comando com conclusão por Tab até Ctrl-D; só texto, por isso os scripts usam `run`.
operator-cli-shell-param-uid = O jogador que as linhas visam até `target` o mudar.
operator-cli-param-sdk = O URL público do sdk que `login` e `logout` chamam, por exemplo `https://example.com`.
operator-cli-param-operator-file = Onde `login` guarda o token de operador; `~/.config/open-shen/operator` se omitido.
operator-cli-param-operator-token = Um token de operador como `<id da conta>:<token>`, enviado em vez do do ficheiro.
operator-cli-login-summary = Inicia sessão no sdk com a palavra-passe lida do stdin, para que o admin de uma região folha possa fazer chamadas de conta.
operator-cli-logout-summary = Termina o token de operador no sdk e remove o seu ficheiro.

## Arguments

operator-cli-language-invalid = «{ $text }» não é um idioma desta compilação. Passe uma etiqueta BCP 47 como en-US ou ja-JP.
operator-cli-item-invalid = «{ $text }» não é uma pilha de itens. Escreva-a como ID:COUNT, como em 202:1000.
operator-cli-time-invalid = «{ $text }» não é uma hora RFC 3339 ({ $error }). Escreva-a como em 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = «{ $text }» não é uma condição. Escreva-a como KIND:P,..., como em 3:20,1.
operator-cli-remap-invalid = «{ $text }» não é um remapeamento. Escreva-o como <Message>.<field>=<number>, como em SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = O endpoint «{ $endpoint }» não é um URL válido ({ $error }).
operator-cli-endpoint-userinfo = O endpoint contém um nome de utilizador ou uma palavra-passe, o que esconde o anfitrião real. Passe antes o token com --token.
operator-cli-endpoint-clear = O endpoint «{ $endpoint }» enviaria o token sem cifra. Use https:// para um anfitrião remoto.
operator-cli-endpoint-scheme = O endpoint «{ $endpoint }» não começa nem por http:// nem por https://. Comece-o por https://.

## Errors

operator-cli-error = Erro: { $message }
operator-cli-runtime-failed = O runtime assíncrono não arrancou: { $error }.
operator-cli-shell-text-only = A shell só imprime texto. Use run para obter JSON.
operator-cli-token-not-ascii = O token tem de ser ASCII imprimível. Verifique se tem caracteres estranhos.
operator-cli-endpoint-invalid = O endpoint não é um URL válido: { $error }.
operator-cli-tls-failed = A configuração de TLS falhou: { $error }.
operator-cli-connect-failed = Não foi possível ligar a { $endpoint }: { $error }. Verifique o endpoint e se o servidor está a correr.
operator-cli-password-unread = Não foi possível ler a palavra-passe de stdin: { $error }.
operator-cli-password-missing = A entrada padrão não continha nenhuma palavra-passe. Passe a palavra-passe por pipe, numa linha.
operator-cli-import-not-export = { $file } não é uma exportação de jogador ({ $error }). Passe um ficheiro escrito por player export.
operator-cli-time-before-1970 = A hora { $time } é anterior a 1970. Passe uma hora posterior.
operator-cli-read-failed = Não foi possível ler { $path }: { $error }.
operator-cli-write-failed = Não foi possível escrever { $path }: { $error }.
operator-cli-sdk-missing = login e logout chamam o sdk. Defina --sdk ou OPEN_SHEN_SDK_URL com o seu URL público.
operator-cli-sdk-unreachable = Não foi possível contactar o sdk em { $url }: { $error }.
operator-cli-sdk-refused = O sdk recusou: { $error }
operator-cli-sdk-garbled = A resposta do sdk não tem nenhum token de operador. Verifique se --sdk indica o sdk.
operator-cli-operator-file-missing = Não há onde guardar o token de operador. Defina --operator-file ou HOME.
operator-cli-operator-expired = O token de operador em { $path } expirou, por isso as chamadas de conta seguem sem assinatura. Execute open-shen-cli login novamente.

## Replies

operator-cli-logged-in = Sessão iniciada como a conta { $id } até { $until }. As chamadas de conta através de uma região folha levam agora a sua assinatura.
operator-cli-logged-out = Sessão terminada. O token de operador já não assina nada.

operator-cli-global-mail-sent = Correio global { $id } enviado.
operator-cli-global-mail-revoked = O correio global { $id } já não está guardado.
operator-cli-calendar-removed = O calendário não contém { $kind ->
        [banner] nenhum calendário de banner
        [battle-pass] nenhuma temporada do Passe de Batalha
       *[activity] nenhum calendário de evento
    } { $id }.
operator-cli-calendar-set-activity = Calendário de evento { $schedule } definido para o evento { $activity }, de { $begin } a { $end }.
operator-cli-calendar-set-banner = Calendário de banner { $schedule } definido para o banner { $banner }, de { $begin } a { $end }.
operator-cli-calendar-set-battle-pass = Temporada do Passe de Batalha { $season } definida com o calendário { $schedule }, de { $begin } a { $end }.
operator-cli-banner-disabled = Banner { $banner } desativado no calendário de banner { $schedule }.
operator-cli-banner-enabled = Banner { $banner } ativado no calendário de banner { $schedule } até { $until }.
operator-cli-dead-op-discarded = Operação morta { $seq } do jogador { $uid } descartada.
operator-cli-maintenance-scheduled = Manutenção agendada para a região { $region } de { $begin } a { $end }.
operator-cli-maintenance-scheduled-own = Manutenção agendada para a região do servidor de administração de { $begin } a { $end }.
operator-cli-maintenance-cleared = Manutenção da região { $region } cancelada.
operator-cli-maintenance-cleared-own = Manutenção da região do servidor de administração cancelada.
operator-cli-imported = Jogador { $uid } importado com a versão de dados { $version }.
operator-cli-exported = Jogador { $uid } exportado na versão de dados { $version }, com { $blocks ->
        [one] { $blocks } bloco
       *[other] { $blocks } blocos
    }, para { $file }.
operator-cli-permissions-unchanged = Nenhuma conta tinha esse conjunto de permissões, por isso nada mudou.
operator-cli-permissions-replaced = Conjunto de permissões substituído em { $accounts ->
        [one] { $accounts } conta
       *[other] { $accounts } contas
    }.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  banido até { $banned-until }  eliminado a { $deleted-at }
operator-cli-standing = { $uid }  banido até { $banned-until }  eliminado a { $deleted-at }  purga após { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] online
        [saving] a gravar
        [offline] offline
       *[logging-in] a iniciar sessão
    }  jogo { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  carga { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  tipo { $kind }  estacionada a { $parked-at }  { $reason }
operator-cli-dead-ops-none = Nenhuma operação morta corresponde.
operator-cli-dead-ops-more = Pode haver mais operações mortas. Para a página seguinte, execute { $command } com as mesmas opções globais.
operator-cli-dead-op-queued = A operação morta { $seq } do jogador { $uid } já está na fila como alteração { $change }.
operator-cli-dead-op-requeued = Operação morta { $seq } colocada de novo na fila como alteração { $change } para o jogador { $uid }.
operator-cli-audit-none = Nenhuma linha de auditoria corresponde.
operator-cli-audit-typed = escrito: { $line }
operator-cli-audit-ran = executado: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  sem plugins
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] desativado
        [faulted] avariado
       *[running] em execução
    }  falhas { $faults }  sha256 { $sha256 }  permissões [{ $grants }]
operator-cli-plugin-sandbox = sistema de ficheiros [{ $filesystem }]  rede [{ $network }]  ambiente [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } ativado.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } desativado.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } recarregado.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } falhou: { $error }
operator-cli-plugin-nowhere = Nenhum servidor da região executa o plugin { $plugin }.
operator-cli-plugin-sent = Mensagem enviada para { $servers ->
        [one] { $servers } servidor
       *[other] { $servers } servidores
    }.

## Shell

operator-cli-editor-failed = O editor de linhas não arrancou: { $error }.
operator-cli-line-unread = Não foi possível ler uma linha: { $error }.
operator-cli-target = Os comandos visam @{ $uid }.
operator-cli-target-none = Os comandos não visam nenhum jogador memorizado. Escreva target <uid> para memorizar um.
operator-cli-target-set = Os comandos visam agora @{ $uid }.
operator-cli-target-cleared = Os comandos já não visam um jogador memorizado.
operator-cli-target-invalid = Esperado: um UID, @<uid> ou off, recebido: «{ $word }».
operator-cli-wait-stopped = Deixou de se esperar pelo servidor. Ele ainda pode executar a linha.
operator-cli-no-commands = Este token não pode executar nenhum comando nesta região.
operator-cli-aliases = Alias: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Ativar o plugin '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = O plugin '{ $id }' precisa destas permissões para funcionar:
operator-plugin-grant-required = Conceder todas? [y/N]
operator-plugin-grant-optional = Conceder também a permissão opcional { $node }? [y/N]
operator-plugin-sandbox = O acesso ao sistema de ficheiros, à rede e ao ambiente (filesystem, network, env) não é oferecido aqui; edite [plugins.{ $id }.sandbox] em { $path } para o conceder.
operator-plugin-declined = O plugin '{ $id }' fica desativado. A pergunta repete-se no próximo arranque.
operator-plugin-enabled = Plugin '{ $id }' ativado em { $path }.
operator-plugin-write-failed = Não foi possível escrever { $path }: { $error }. O plugin '{ $id }' funciona até o servidor parar, e a pergunta repete-se no próximo arranque.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Lista, ativa, desativa ou recarrega os plugins de servidor deste processo.
operator-plugin-console-list-summary = Lista cada plugin deste processo com o seu estado, falhas e permissões.
operator-plugin-console-enable-summary = Volta a ativar um plugin deste processo.
operator-plugin-console-disable-summary = Desativa um plugin deste processo até ser ativado ou o processo reiniciar.
operator-plugin-console-reload-summary = Volta a ler a pasta do plugin e passa-o para a nova compilação.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } falha
       *[other] { $faults } falhas
    }, permissões: { $grants }
operator-plugin-console-running = em execução
operator-plugin-console-off = desativado
operator-plugin-console-faulted = com falhas
operator-plugin-console-no-grants = nenhuma
operator-plugin-console-none = Nenhum plugin está carregado neste processo.
operator-plugin-console-enabled = Plugin '{ $id }' ativado em { $role }.
operator-plugin-console-disabled = Plugin '{ $id }' desativado em { $role }.
operator-plugin-console-reloaded = Plugin '{ $id }' recarregado em { $role }.
operator-plugin-console-failed = O plugin '{ $id }' em { $role } não foi recarregado: { $error }
operator-plugin-console-not-loaded = O plugin '{ $id }' não está carregado neste processo. Adicione-o a [plugins] enabled com as suas permissões e reinicie; um servidor iniciado num terminal pergunta por ele.
operator-plugin-console-not-running = Nenhum plugin '{ $id }' está em execução neste processo.
operator-plugin-console-usage = Utilização: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
