### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Comandos de operador contra el servidor de administración de una región.
operator-cli-param-endpoint = `https://` usa TLS; un `http://` simple solo llega a una dirección de loopback.
operator-cli-param-token = Mejor usa la variable: un argumento aparece en las listas de procesos.
operator-cli-param-ca = Un certificado PEM en el que confiar además de las raíces del sistema, como el `cert.pem` del servidor.
operator-cli-param-region = Otra región distinta de la del servidor de administración.
operator-cli-param-language = El idioma de la ayuda y los mensajes de esta herramienta, una etiqueta BCP 47 como `ja-JP`. Las respuestas llegan en la `[admin] language` del servidor de administración.
operator-cli-account-create-summary = La contraseña es una línea leída de stdin, nunca un argumento.
operator-cli-account-permissions-replace-summary = Cada cuenta que tenga exactamente FROM recibe TO.
operator-cli-account-ban-summary = Permanente sin `--until`.
operator-cli-account-ban-param-reason = El cliente 7.2 solo muestra sus propios códigos, como `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: la escena actual.
operator-cli-player-quest-param-force = Acepta por encima de la comprobación de inicio; se rechaza en una finalización.
operator-cli-player-mail-param-item-limit-type = El tipo de límite de objetos en el que cuenta la recogida; 0, ninguno, como los correos muip oficiales.
operator-cli-player-audit-result-summary = Un veredicto de moderación sobre el apodo o la firma que puso el jugador.
operator-cli-player-rename-audit-result-summary = Un veredicto de moderación sobre el cambio de nombre de objeto que indica `rename_id`, pendiente como `name`.
operator-cli-player-rename-reset-summary = Borra el nombre puesto al personaje; el motivo elige el correo.
operator-cli-player-charge-back-summary = `currency` es su ID de objeto; el saldo puede bajar de cero.
operator-cli-player-ban-summary = Permanente sin `--until`.
operator-cli-player-ban-param-reason = El cliente 7.2 solo muestra sus propios códigos, como `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = El último guardado; los cambios sin guardar de un jugador conectado no están en él.
operator-cli-player-import-summary = Sustituye todo el jugador guardado; debe estar desconectado.
operator-cli-server-list-param-kind = Un tipo de servidor como `game`; todos los tipos si se omite.
operator-cli-server-quest-report-summary = El informe de misiones en vivo de un juego, el activo más bajo sin `--server`.
operator-cli-server-quest-report-param-main = Una misión principal; todas si se omite.
operator-cli-mail-global-send-param-begin = La hora de envío si se omite.
operator-cli-mail-global-send-param-created-before = Las cuentas creadas en ese momento o después nunca reciben el correo; la hora de envío si se omite.
operator-cli-activity-calendar-disable-banner-summary = Establece una entrada de banner que termina ahora; `remove banner` restaura el valor predeterminado de uno permanente.
operator-cli-activity-calendar-enable-banner-summary = Establece una entrada de banner desde ahora hasta `--end`, el 2031-01-01 UTC si se omite.
operator-cli-activity-calendar-remove-summary = Elimina la entrada de ese tipo e id; el calendario de un banner permanente vuelve a abrir su valor predeterminado.
operator-cli-activity-calendar-remove-param-id = El id de calendario, o el id de temporada de una entrada `battle-pass`.
operator-cli-activity-calendar-set-summary = Añade una entrada al calendario de la región o reemplaza la que tiene el mismo tipo e id.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, un código `NewActivityCondType` y sus parámetros; deben cumplirse todas.
operator-cli-activity-calendar-set-banner-summary = Abre una fila de `Server/GachaScheduleConfig.json` con un id de calendario desde BEGIN hasta END.
operator-cli-activity-calendar-set-banner-param-schedule-id = El `gacha_schedule_id` que envía el cliente; usa uno nuevo en cada edición. El `permanentScheduleId` de una fila reemplaza su banner permanente.
operator-cli-activity-calendar-set-banner-param-banner-id = El `id` de la fila en `Server/GachaScheduleConfig.json` del paquete.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, como en `2026-11-20T18:00:00Z`; el banner se abre a esta hora.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; el banner se cierra a esta hora. Un final ya pasado cierra el calendario al instante.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` para un nivel de jugador, `4:QUEST` para una misión completada; deben cumplirse todas.
operator-cli-activity-calendar-set-banner-param-payload = El `BannerOverridesBin` codificado, enviado tal cual; sin él, las listas de la fila.
operator-cli-offline-op-dead-list-param-limit = dbgate muestra como máximo 100 por página.
operator-cli-offline-op-dead-list-param-after-uid = El cursor que una página completa imprime al final.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, como en `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` es una ruta en los hosts gate.
operator-cli-audit-list-summary = Los más recientes primero.
operator-cli-audit-list-param-caller = La forma de auditoría, como `token ops` o `player 100000001`.
operator-cli-plugins-summary = Plugins de servidor, consultados en cada servidor de la región.
operator-cli-plugins-disable-summary = Hasta que se vuelva a activar o se reinicie su servidor.
operator-cli-plugins-reload-summary = Vuelve a leer la carpeta del plugin; un servidor cuya nueva compilación falla conserva la anterior.
operator-cli-plugins-send-summary = Se entrega al plugin como mensaje de `admin`.
operator-cli-plugins-send-param-kind = Un tipo de servidor como `game`; si se omite, todos los tipos que ejecutan plugins.
operator-cli-run-summary = Ejecuta una línea de comando en un juego que la registró.
operator-cli-shell-summary = Escribe líneas de comando con autocompletado con Tab hasta Ctrl-D; solo texto, así que los scripts usan `run`.
operator-cli-shell-param-uid = El jugador al que apuntan las líneas hasta que `target` lo cambie.
operator-cli-param-sdk = La URL pública del sdk a la que llaman `login` y `logout`, como `https://example.com`.
operator-cli-param-operator-file = Dónde guarda `login` el token de operador; `~/.config/open-shen/operator` si se omite.
operator-cli-param-operator-token = Un token de operador como `<id de cuenta>:<token>`, enviado en lugar del del archivo.
operator-cli-login-summary = Inicia sesión en el sdk con la contraseña leída de stdin, para que el admin de una región hoja pueda hacer llamadas de cuenta.
operator-cli-logout-summary = Termina el token de operador en el sdk y borra su archivo.

## Arguments

operator-cli-language-invalid = «{ $text }» no es un idioma de esta compilación. Pasa una etiqueta BCP 47 como en-US o ja-JP.
operator-cli-item-invalid = «{ $text }» no es una pila de objetos. Escríbela como ID:COUNT, como en 202:1000.
operator-cli-time-invalid = «{ $text }» no es una hora RFC 3339 ({ $error }). Escríbela como en 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = «{ $text }» no es una condición. Escríbela como KIND:P,..., como en 3:20,1.
operator-cli-remap-invalid = «{ $text }» no es una reasignación. Escríbela como <Message>.<field>=<number>, como en SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = El endpoint «{ $endpoint }» no es una URL válida ({ $error }).
operator-cli-endpoint-userinfo = El endpoint lleva un nombre de usuario o una contraseña, lo que oculta el host real. Pasa el token con --token en su lugar.
operator-cli-endpoint-clear = El endpoint «{ $endpoint }» enviaría el token sin cifrar. Usa https:// para un host remoto.
operator-cli-endpoint-scheme = El endpoint «{ $endpoint }» no empieza ni por http:// ni por https://. Haz que empiece por https://.

## Errors

operator-cli-error = Error: { $message }
operator-cli-runtime-failed = El runtime asíncrono no arrancó: { $error }.
operator-cli-shell-text-only = La shell solo imprime texto. Usa run para obtener JSON.
operator-cli-token-not-ascii = El token debe ser ASCII imprimible. Revisa que no tenga caracteres extraños.
operator-cli-endpoint-invalid = El endpoint no es una URL válida: { $error }.
operator-cli-tls-failed = La configuración de TLS falló: { $error }.
operator-cli-connect-failed = No se pudo conectar a { $endpoint }: { $error }. Revisa el endpoint y que el servidor esté en marcha.
operator-cli-password-unread = No se pudo leer la contraseña de stdin: { $error }.
operator-cli-password-missing = La entrada estándar no contenía ninguna contraseña. Pásale la contraseña por una tubería, en una línea.
operator-cli-import-not-export = { $file } no es una exportación de jugador ({ $error }). Pasa un archivo escrito por player export.
operator-cli-time-before-1970 = La hora { $time } es anterior a 1970. Pasa una hora posterior.
operator-cli-read-failed = No se pudo leer { $path }: { $error }.
operator-cli-write-failed = No se pudo escribir { $path }: { $error }.
operator-cli-sdk-missing = login y logout llaman al sdk. Define --sdk o OPEN_SHEN_SDK_URL con su URL pública.
operator-cli-sdk-unreachable = No se pudo contactar con el sdk en { $url }: { $error }.
operator-cli-sdk-refused = El sdk se negó: { $error }
operator-cli-sdk-garbled = La respuesta del sdk no trae ningún token de operador. Comprueba que --sdk apunta al sdk.
operator-cli-operator-file-missing = No hay dónde guardar el token de operador. Define --operator-file o HOME.
operator-cli-operator-expired = El token de operador de { $path } ha caducado, así que las llamadas de cuenta van sin firmar. Vuelve a ejecutar open-shen-cli login.

## Replies

operator-cli-logged-in = Sesión iniciada como la cuenta { $id } hasta { $until }. Las llamadas de cuenta a través de una región hoja llevan ahora su firma.
operator-cli-logged-out = Sesión cerrada. El token de operador ya no firma nada.

operator-cli-global-mail-sent = Correo global { $id } enviado.
operator-cli-global-mail-revoked = El correo global { $id } ya no está guardado.
operator-cli-calendar-removed = El calendario no contiene { $kind ->
        [banner] ningún calendario de banner
        [battle-pass] ninguna temporada del pase de batalla
       *[activity] ningún calendario de evento
    } { $id }.
operator-cli-calendar-set-activity = Calendario de evento { $schedule } establecido para el evento { $activity }, de { $begin } a { $end }.
operator-cli-calendar-set-banner = Calendario de banner { $schedule } establecido para el banner { $banner }, de { $begin } a { $end }.
operator-cli-calendar-set-battle-pass = Temporada del pase de batalla { $season } establecida con el calendario { $schedule }, de { $begin } a { $end }.
operator-cli-banner-disabled = Banner { $banner } desactivado en el calendario de banner { $schedule }.
operator-cli-banner-enabled = Banner { $banner } activado en el calendario de banner { $schedule } hasta { $until }.
operator-cli-dead-op-discarded = Operación muerta { $seq } del jugador { $uid } descartada.
operator-cli-maintenance-scheduled = Mantenimiento programado para la región { $region } de { $begin } a { $end }.
operator-cli-maintenance-scheduled-own = Mantenimiento programado para la región del servidor de administración de { $begin } a { $end }.
operator-cli-maintenance-cleared = Mantenimiento de la región { $region } cancelado.
operator-cli-maintenance-cleared-own = Mantenimiento de la región del servidor de administración cancelado.
operator-cli-imported = Jugador { $uid } importado con la versión de datos { $version }.
operator-cli-exported = Jugador { $uid } exportado en la versión de datos { $version }, con { $blocks ->
        [one] { $blocks } bloque
       *[other] { $blocks } bloques
    }, a { $file }.
operator-cli-permissions-unchanged = Ninguna cuenta tenía ese conjunto de permisos, así que no cambió nada.
operator-cli-permissions-replaced = Se sustituyó el conjunto de permisos en { $accounts ->
        [one] { $accounts } cuenta
       *[other] { $accounts } cuentas
    }.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  vetado hasta { $banned-until }  eliminado el { $deleted-at }
operator-cli-standing = { $uid }  vetado hasta { $banned-until }  eliminado el { $deleted-at }  purga tras { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] conectado
        [saving] guardando
        [offline] desconectado
       *[logging-in] iniciando sesión
    }  juego { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  carga { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  tipo { $kind }  aparcada el { $parked-at }  { $reason }
operator-cli-dead-ops-none = Ninguna operación muerta coincide.
operator-cli-dead-ops-more = Puede haber más operaciones muertas. Para la página siguiente, ejecuta { $command } con las mismas opciones globales.
operator-cli-dead-op-queued = La operación muerta { $seq } del jugador { $uid } ya está en cola como cambio { $change }.
operator-cli-dead-op-requeued = Operación muerta { $seq } puesta otra vez en cola como cambio { $change } para el jugador { $uid }.
operator-cli-audit-none = Ninguna fila de auditoría coincide.
operator-cli-audit-typed = escrito: { $line }
operator-cli-audit-ran = ejecutado: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  sin plugins
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] desactivado
        [faulted] averiado
       *[running] en marcha
    }  fallos { $faults }  sha256 { $sha256 }  permisos [{ $grants }]
operator-cli-plugin-sandbox = sistema de archivos [{ $filesystem }]  red [{ $network }]  entorno [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } activado.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } desactivado.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } recargado.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } falló: { $error }
operator-cli-plugin-nowhere = Ningún servidor de la región ejecuta el plugin { $plugin }.
operator-cli-plugin-sent = Mensaje enviado a { $servers ->
        [one] { $servers } servidor
       *[other] { $servers } servidores
    }.

## Shell

operator-cli-editor-failed = El editor de líneas no arrancó: { $error }.
operator-cli-line-unread = No se pudo leer una línea: { $error }.
operator-cli-target = Los comandos apuntan a @{ $uid }.
operator-cli-target-none = Los comandos no apuntan a ningún jugador recordado. Escribe target <uid> para recordar uno.
operator-cli-target-set = Los comandos apuntan ahora a @{ $uid }.
operator-cli-target-cleared = Los comandos ya no apuntan a un jugador recordado.
operator-cli-target-invalid = Se esperaba un UID, @<uid> u off, se recibió: «{ $word }».
operator-cli-wait-stopped = Se dejó de esperar al servidor. Puede que aún ejecute la línea.
operator-cli-no-commands = Este token no puede ejecutar ningún comando en esta región.
operator-cli-aliases = Alias: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = ¿Activar el plugin '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = El plugin '{ $id }' necesita estos permisos para funcionar:
operator-plugin-grant-required = ¿Concederlos todos? [y/N]
operator-plugin-grant-optional = ¿Conceder también el permiso opcional { $node }? [y/N]
operator-plugin-sandbox = El acceso al sistema de archivos, la red y el entorno (filesystem, network, env) no se ofrece aquí; edita [plugins.{ $id }.sandbox] en { $path } para concederlo.
operator-plugin-declined = El plugin '{ $id }' sigue desactivado. Se te volverá a preguntar en el próximo arranque.
operator-plugin-enabled = Plugin '{ $id }' activado en { $path }.
operator-plugin-write-failed = No se pudo escribir { $path }: { $error }. El plugin '{ $id }' funciona hasta que el servidor se detenga, y se te volverá a preguntar en el próximo arranque.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Lista, activa, desactiva o recarga los plugins de servidor de este proceso.
operator-plugin-console-list-summary = Lista cada plugin de este proceso con su estado, fallos y permisos.
operator-plugin-console-enable-summary = Vuelve a activar un plugin de este proceso.
operator-plugin-console-disable-summary = Desactiva un plugin de este proceso hasta que se active o el proceso se reinicie.
operator-plugin-console-reload-summary = Vuelve a leer la carpeta del plugin y lo pasa a la nueva compilación.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } fallo
       *[other] { $faults } fallos
    }, permisos: { $grants }
operator-plugin-console-running = en ejecución
operator-plugin-console-off = desactivado
operator-plugin-console-faulted = con fallos
operator-plugin-console-no-grants = ninguno
operator-plugin-console-none = No hay ningún plugin cargado en este proceso.
operator-plugin-console-enabled = Plugin '{ $id }' activado en { $role }.
operator-plugin-console-disabled = Plugin '{ $id }' desactivado en { $role }.
operator-plugin-console-reloaded = Plugin '{ $id }' recargado en { $role }.
operator-plugin-console-failed = El plugin '{ $id }' no se recargó en { $role }: { $error }
operator-plugin-console-not-loaded = El plugin '{ $id }' no está cargado en este proceso. Añádelo a [plugins] enabled con sus permisos y reinicia; un servidor iniciado en una terminal pregunta por él.
operator-plugin-console-not-running = Ningún plugin '{ $id }' se ejecuta en este proceso.
operator-plugin-console-usage = Uso: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
