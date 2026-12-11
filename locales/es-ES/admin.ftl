### Machine draft. Review it in Crowdin before trusting it.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Este juego no tiene ningún comando { $command }.
admin-out-of-bounds = { $what } debe estar entre { $min } y { $max }.
admin-bound-count = La cantidad
admin-bound-ahead = La distancia hacia delante
admin-bound-level = El nivel
admin-unknown-prop = Ninguna propiedad de jugador se llama { $prop }.
admin-wrong-server = Esta operación no se ejecuta en un servidor de juego.
admin-spawn-failed = La aparición { $nth } de { $count } falló, así que no se conservó ninguna: { $error }.
admin-spawn-unknown-kind = el tipo de aparición { $kind } es desconocido

admin-gave = El jugador { $uid } recibió { $count } × objeto { $item }.
admin-gave-capped = El jugador { $uid } recibió { $count } × objeto { $item }. Un límite retuvo { $cut } más.
admin-teleport-unreachable-home = La escena { $scene } está en el reino del jugador { $owner }, al que un teletransporte no puede llegar.
admin-teleport-unreachable-world = La escena { $scene } está en el mundo del jugador { $owner }, al que un teletransporte no puede llegar.
admin-teleported-born = Jugador { $uid } teletransportado al punto de aparición de la escena { $scene }.
admin-teleported = Jugador { $uid } teletransportado a ({ $x }, { $y }, { $z }) en la escena { $scene }.
admin-teleport-target-away = El jugador { $target } está desconectado o en otro servidor de juego, así que el jugador { $uid } no puede teletransportarse hasta él.
admin-teleport-target-loading = El jugador { $target } todavía está cargando una escena, así que el jugador { $uid } aún no puede teletransportarse hasta él. Inténtalo de nuevo en un momento.
admin-teleport-target-no-spot = El jugador { $target } no tiene una posición que el servidor pueda leer, así que el jugador { $uid } no puede teletransportarse hasta él.
admin-spawned-monster = Aparecieron { $count } × monstruo { $id }.
admin-spawned-gadget = Aparecieron { $count } × gadget { $id }.
admin-prop-set = { $prop } del jugador { $uid } establecido en { $value }.
admin-godmode-on = Los personajes del jugador { $uid } ya no reciben daño.
admin-godmode-off = Los personajes del jugador { $uid } vuelven a recibir daño.
admin-healed = { $avatars ->
        [one] Curado { $avatars } personaje
       *[other] Curados { $avatars } personajes
    }.
admin-map-unlocked = Desbloqueado: { $points ->
        [one] { $points } punto
       *[other] { $points } puntos
    }, { $areas ->
        [one] { $areas } zona
       *[other] { $areas } zonas
    } y { $map-areas ->
        [one] { $map-areas } zona del mapa
       *[other] { $map-areas } zonas del mapa
    }.
admin-map-bad-category = La categoría del mapa debe ser all, waypoints, statues, domains o world.
admin-product-bad-kind = El tipo de producto debe ser mcoin, card o battle-pass.
admin-product-battle-pass = Pase de batalla de pago concedido al jugador { $uid }.
admin-product-mcoin = Producto de Cristal génesis { $product } concedido al jugador { $uid }.
admin-product-card = Producto de tarjeta { $product } concedido al jugador { $uid }.
admin-product-no-shop = Este juego está compilado sin la tienda, así que no concede productos.
admin-world-failed = el comando falló en el mundo
admin-quest-report-stopped = el informe de misiones se detuvo antes de responder

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Ninguna misión tiene el ID { $quest }.
admin-quest-unknown-main = Ninguna misión principal tiene el ID { $main }.
admin-quest-blocked = La misión principal { $main } no puede empezar en este servidor ({ $reasons }). Añade force para aceptarla de todos modos.
admin-quest-exists = La misión { $quest } ya está en el registro de misiones.
admin-quest-not-live = La misión { $quest } no está en curso, así que no se puede completar.
admin-quest-main-never-started = La misión principal { $main } nunca se inició.
admin-quest-main-ended = La misión principal { $main } ha terminado.
admin-quest-conds-not-met = No se cumplen las condiciones de aceptación de la misión { $quest }.
admin-quest-start-rolled-back = La misión { $quest } se revirtió al empezar; se volverá a intentar al entrar en una escena.
admin-quest-single-mode = La misión { $quest } solo funciona fuera del modo cooperativo. Sal del modo cooperativo e inténtalo de nuevo.
admin-quest-main-done = La misión principal { $main } ya está completada y no se repite.
admin-quest-coop-point = La misión { $quest } no pertenece al punto cooperativo actual.
admin-quest-not-rewind = La misión { $quest } no es un paso de retroceso.
admin-quest-no-content = La misión { $quest } no tiene la condición { $index }; esa lista contiene { $len }.
admin-quest-settled = La misión { $quest } pasó sola al estado { $state } al empezar.
admin-quest-block-no-steps = no tiene pasos
admin-quest-block-no-accept-data = el paso { $quest } no tiene datos de aceptación
admin-quest-block-no-finish-data = el paso { $quest } no tiene datos de finalización
admin-quest-block-no-exhibition-data = la exhibición { $id } no tiene datos
admin-quest-block-unknown-type = este servidor no sabe leer { $name }
admin-quest-block-unsupported = este servidor no ejecuta { $handler }
admin-quest-block-needs-plugin = { $handler } necesita el plugin { $plugin }
admin-quest-accepted = Misión { $quest } aceptada.
admin-quest-rewind-no-row = La misión { $quest } es un paso de retroceso sin fila de aceptación, así que un reinicio de sesión o una reversión la descarta.
admin-quest-rewind-conds-fail = La misión { $quest } es un paso de retroceso cuyas condiciones de aceptación no se cumplen, así que un reinicio de sesión o una reversión la descarta.
admin-quest-finished = Misión { $quest } completada.
admin-quest-not-running-fail = La misión { $quest } no está en curso, así que no puede fallar.
admin-quest-failed = Misión { $quest } marcada como fallida.
admin-quest-main-cleared = Misión principal { $main } borrada.
admin-quest-main-finished = Misión principal { $main } completada.
admin-quest-main-already-finished = La misión principal { $main } ya estaba completada.
admin-quest-main-not-finished = La misión principal { $main } no se completó, porque un paso rechazó su aceptación o finalización.
admin-quest-main-ended-rollback = La misión principal { $main } ha terminado, así que solo quest clear la reinicia.
admin-quest-main-rolled-back = Misión principal { $main } revertida.
admin-quest-main-rolled-back-dropped = Misión principal { $main } revertida y luego descartada, porque ningún paso se volvió a aceptar.
admin-quest-bad-action = La acción de misión debe ser accept, finish, fail, clear, finish-parent, rollback, var, global, state o content.
admin-quest-bad-state = El estado de misión debe ser unstarted, running, finished o failed.
admin-quest-not-running-state = La misión { $quest } no está en curso, así que no se puede establecer en { $state }.
admin-quest-state-set = Misión { $quest } establecida en { $state }.
admin-quest-bad-list = La lista de condiciones debe ser finish o fail.
admin-quest-negative-progress = El progreso debe ser 0 o más, no { $value }.
admin-quest-not-running-progress = La misión { $quest } no está en curso, así que no se puede establecer su progreso.
admin-quest-no-list-content = La misión { $quest } no tiene la condición { $list } { $index }; su lista { $list } contiene { $len }.
admin-quest-content-set = Condición { $list } { $index } de la misión { $quest } establecida en { $progress }.
admin-quest-no-var = La misión principal { $main } no tiene la variable de misión { $index }.
admin-quest-var-set = Variable de misión { $index } de la misión principal { $main } establecida en { $value }.
admin-quest-unknown-global = Ninguna variable global de misión tiene el ID { $key }.
admin-quest-global-set = Variable global de misión { $key } establecida en { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Falta el token o no es válido. Envía uno de los tokens de [[admin.tokens]] como token bearer.
admin-server-permission-denied = No tienes el permiso { $node }, que esta solicitud necesita.
admin-server-region-needed = Esta solicitud necesita una región. Indica una.
admin-server-bad-region = { $region } no es un nombre de región. Un nombre de región tiene como máximo { $max } letras minúsculas, cifras y guiones bajos, empieza por una letra y no es «global».
admin-server-no-op = La solicitud no indica ninguna operación.
admin-server-spawn-kind = Una aparición necesita un tipo de monstruo o de gadget.
admin-server-product-kind = El tipo de producto debe ser MCOIN, CARD o BATTLE_PASS.
admin-server-map-category = La categoría del mapa debe ser CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS o WORLD.
admin-server-force-finish = Force solo se aplica a la aceptación de una misión. Quita force de la solicitud.
admin-server-quest-action = Una solicitud de misión necesita una acción accept o finish.
admin-server-audit-kind = Un resultado de revisión necesita el tipo apodo o firma.
admin-server-rename-reason = Un restablecimiento de nombre necesita un motivo: lista negra de IP, revisión de misión o motivo activo.
admin-server-bad-server-kind = Ningún tipo de servidor se llama { $kind }. Los tipos son { $kinds }.
admin-server-export-format = La exportación está en el formato { $format }, pero este servidor lee el formato { $wanted }. Vuelve a exportar el jugador desde un servidor que escriba el formato { $wanted }.
admin-server-bad-ip = { $ip } no es una dirección IP. Escribe una dirección IPv4 o IPv6, como 203.0.113.7.
