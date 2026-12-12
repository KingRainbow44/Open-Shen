### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Enumera los comandos que puedes ejecutar, o describe uno.
commands-target-summary = Recuerda un objetivo para los comandos siguientes, o lo olvida.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } o { $last }
commands-list-and = { $rest } y { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = ¿Querías decir { $names }?
commands-type-help = Escribe help para ver la lista de comandos.
commands-usage = Uso:
commands-expected-parameter = un parámetro con nombre
commands-and-more = { $shown } y { $more } más
commands-none = ninguno
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = El resto de esta respuesta se cortó tras { $messages ->
        [one] { $messages } mensaje
       *[other] { $messages } mensajes
    }.

## Parse errors

commands-error-unclosed-quote = La comilla que empieza aquí nunca se cierra.
commands-error-unknown-command = No existe ningún comando «{ $name }».
commands-error-expected = Se esperaba: { $expected }, se recibió: «{ $got }».
commands-error-expected-at-end = Se esperaba al final de la línea: { $expected }.
commands-error-missing-target = Este comando necesita un objetivo. Escribe @s, un UID o un apodo, o recuerda uno con target.
commands-error-not-a-number = Se esperaba un número entero para { $name }, se recibió: «{ $got }».
commands-error-not-a-float = Se esperaba un número para { $name }, se recibió: «{ $got }».
commands-error-not-a-duration = Se esperaba una duración para { $name }, como { $examples }, se recibió: «{ $got }».
commands-error-duration-too-long = «{ $got }» supera el límite permitido de { $max } segundos.
commands-error-out-of-range = El valor de { $name } debe estar entre { $min } y { $max }, se recibió: { $got }.
commands-error-unknown-choice = «{ $got }» no es un valor válido para { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = «{ $got }» no es un ID válido (tipo: { $noun }).
commands-error-no-such-id = Sin resultados: { $noun } con el ID { $id }.
commands-error-no-such-name = Sin resultados: { $noun } «{ $name }».
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = «{ $name }» coincide con { $count } { $things }: { $candidates }. Escribe el ID.
commands-error-bad-selector = «{ $got }» no es un objetivo. Escribe @s, @a, @w, @<uid>, un UID o un apodo.
commands-error-self-needs-player = Solo un jugador puede usar @s como objetivo. Escribe un UID o un apodo en su lugar.
commands-error-unknown-uid = Ningún jugador conocido tiene el UID { $uid }. Escribe @{ $uid } para usarlo como objetivo de todos modos.
commands-error-ambiguous-target = «{ $word }» se lee tanto como el objetivo como <{ $argument }> para el objetivo recordado. Escribe el objetivo como @<uid> o @s.
commands-error-target-past-unknown = Este servidor no sabe leer <{ $name }>, así que no puede encontrar el objetivo en esta línea. Indica el objetivo con target, o con el objetivo de la solicitud, y quítalo de la línea.
commands-error-player-past-unknown = «{ $word }» va después de <{ $name }>, que este servidor no sabe leer, así que no puede ser el objetivo. Ponlo entre comillas si no es un jugador, o quítalo e indica el objetivo con target o con el objetivo de la solicitud.
commands-error-bad-uid = «{ $got }» no es un UID válido.
commands-error-no-such-player = Ningún jugador conectado se llama «{ $name }».
commands-error-ambiguous-player = «{ $name }» coincide con { $count } jugadores conectados: { $uids }. Escribe el UID en su lugar.
commands-error-not-a-coordinate = Se esperaba una coordenada para { $axis }, como 120, ~ o ~-5, se recibió: «{ $got }».
commands-error-short-position = Una posición es un jugador o tres coordenadas, x y z, se recibió: { $got ->
        [one] { $got } coordenada
       *[other] { $got } coordenadas
    }.
commands-error-many-as-position = «{ $got }» designa a más de un jugador, y una posición designa a uno solo. Escribe @<uid> o un apodo.
commands-error-scene-after-player = Una escena solo puede ir después de tres coordenadas, x y z, así que «{ $got }» no puede ir después de un jugador.
commands-error-too-long = { $name } tiene { $chars } caracteres, por encima del límite de { $max }.
commands-error-too-few = { $name } necesita al menos { $min } valores, se recibió: { $got }.
commands-error-incomplete = El comando está incompleto.
commands-error-unexpected = El comando termina antes de «{ $got }».
commands-error-unknown-parameter = No existe ningún parámetro «{ $got }». Este comando acepta { $params }.
commands-error-parameter-shaped = «{ $got }» se lee como un parámetro con nombre. Para usarlo como <{ $name }>, ponlo entre comillas.
commands-error-not-one-word = { $name } no se puede leer a partir de una sola palabra.
commands-error-repeated-parameter = El parámetro { $name } aparece dos veces, como «{ $first }» y como «{ $second }».
commands-error-no-such-page = No hay página { $page }. Escribe help { $pages } para ver la última página.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Una posición con ~ parte de la tuya, y la consola, la CLI y la API de administración no tienen ninguna. Escribe la posición como X Y Z.
commands-unresolved-unread = No se pudo leer tu posición para ~. Escribe la posición como X Y Z.
commands-unresolved-other-scene = Una posición con ~ se lee en tu escena { $current }, así que no puede designar la escena { $scene }. Quita la escena, o escribe la posición como X Y Z.
commands-unresolved-too-far = Una coordenada con ~ supera el valor más alto que puede tener una coordenada.
commands-unresolved-other-world = El jugador { $uid } no está en tu mundo, así que ~ no puede colocarlo. Usa tp @{ $uid } @s para traerlo hasta ti.
commands-unresolved-offline = El jugador { $uid } está desconectado. Este comando necesita un jugador conectado.

## A command reading an argument its own tree never gave it

commands-argument-missing = El comando leyó el argumento { $name }, que nunca recibió.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = El comando leyó el argumento { $name } como { $wanted }, y no lo es.
commands-argument-as-int = un número entero
commands-argument-as-u32 = un número entero desde 0
commands-argument-as-float = un número
commands-argument-as-id = un ID
commands-argument-as-ids = una lista de ID
commands-argument-as-text = texto
commands-argument-as-words = una lista de palabras
commands-argument-as-position = una posición
commands-argument-as-list = una lista

## Completion hints, shown after <name> in parentheses

commands-hint-range = de { $min } a { $max }
commands-hint-float = un número
commands-hint-duration-open = { $min ->
        [one] { $min } segundo
       *[other] { $min } segundos
    } o más, por ejemplo 90 o 2h
commands-hint-duration = de { $min } a { $max } segundos, por ejemplo 90 o 1m30s
commands-hint-lookup = { $noun }: nombre o ID
commands-hint-player = @s, @a, @w, un UID o un apodo

## Help

commands-help-commands-page = Comandos (página { $page } de { $pages })
commands-help-permissions-page = Permisos (página { $page } de { $pages })
commands-help-next-page = Escribe help { $next } para la página siguiente, o help <command> para ver los detalles.
commands-help-details = Escribe help <command> para ver los detalles.
commands-help-aliases = Alias: { $aliases }.
commands-help-showing = Se muestran { $shown } de { $paths } rutas.
commands-help-narrow = Escribe { $help } <subcommand> para acotarlas.
commands-help-permission = Permiso: { $node }
commands-help-parameter = Parámetro:
commands-help-targets-player = Tiene como objetivo a un jugador, conectado o no.
commands-help-targets-online = Tiene como objetivo a un jugador conectado.

## Running a line

commands-denied = No tienes el permiso { $node }, que este comando necesita.
commands-no-command = Ningún comando se llama { $name }.
commands-target-set = Los comandos apuntan ahora a { $player }.
commands-target-cleared = Los comandos ya no apuntan a un jugador recordado.
commands-no-memory = Aquí nada recuerda un objetivo. Añade @<uid> a cada línea en su lugar.
commands-no-world = Un operador no tiene mundo para @w. Recuerda a un jugador con target y @w designará el suyo.
commands-no-world-typed = Un operador no tiene mundo para @w. Añade @<uid> a la línea en su lugar.
commands-self-needs-player = Solo un jugador puede usar @s como objetivo. Añade @<uid> a la línea en su lugar.
commands-needs-target = Este comando necesita un objetivo. Añade @<uid> a la línea.
commands-needs-target-remember = Este comando necesita un objetivo. Añade @<uid> a la línea, o recuerda uno con target.
commands-nobody-online = No hay ningún jugador conectado.
commands-ran = El comando se ejecutó.
commands-failed = El comando falló.

## A line run for several players

commands-fan-ran-all = El comando se ejecutó para { $total } jugadores.
commands-fan-ran-some = El comando se ejecutó para { $ran } de { $total } jugadores.
commands-fan-failed-all = El comando falló para los { $total } jugadores.
commands-fan-none-in-time = Ningún jugador confirmó el comando a tiempo.
commands-fan-late = El jugador { $uid } no respondió a tiempo. El comando aún puede terminar allí; compruébalo antes de volver a ejecutarlo.
commands-fan-unsent = Se agotó el tiempo del comando antes de llegar al jugador { $uid }. Vuelve a ejecutarlo para ese jugador.
commands-fan-player = Jugador { $uid }:
commands-fan-more = ...y { $more } más.

## Permission changes

commands-account-set = La cuenta { $id } tiene ahora { $set }.
commands-account-gap = El nodo { $node } no concede ninguno de sus subcomandos. Añade { $grant } para concederlos, y nada más.
commands-account-replaced = Se sustituyó el conjunto de permisos en { $count ->
        [one] { $count } cuenta
       *[other] { $count } cuentas
    }.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] nivel de guerra abisal
   *[other] niveles de guerra abisal
}
commands-noun-activity = { $count ->
    [one] evento
   *[other] eventos
}
commands-noun-amusement-stage = { $count ->
    [one] fase de diversión
   *[other] fases de diversión
}
commands-noun-avatar = { $count ->
    [one] personaje
   *[other] personajes
}
commands-noun-catchable-monster = { $count ->
    [one] monstruo
   *[other] monstruos
}
commands-noun-chess-map = { $count ->
    [one] mapa de ajedrez
   *[other] mapas de ajedrez
}
commands-noun-daily-task = { $count ->
    [one] encargo diario
   *[other] encargos diarios
}
commands-noun-drop-tag = { $count ->
    [one] etiqueta de botín
   *[other] etiquetas de botín
}
commands-noun-dungeon = { $count ->
    [one] dominio
   *[other] dominios
}
commands-noun-effigy2-level = { $count ->
    [one] nivel de efigie
   *[other] niveles de efigie
}
commands-noun-effigy-challenge = { $count ->
    [one] desafío de efigie
   *[other] desafíos de efigie
}
commands-noun-expedition-path = { $count ->
    [one] ruta de expedición
   *[other] rutas de expedición
}
commands-noun-explore-area = { $count ->
    [one] zona de exploración
   *[other] zonas de exploración
}
commands-noun-fish-bait = { $count ->
    [one] cebo
   *[other] cebos
}
commands-noun-fungus = { $count ->
    [one] hongo
   *[other] hongos
}
commands-noun-fungus-cultivate = { $count ->
    [one] cultivo de hongos
   *[other] cultivos de hongos
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] dominio de historia de hongos
   *[other] dominios de historia de hongos
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] dominio de entrenamiento de hongos
   *[other] dominios de entrenamiento de hongos
}
commands-noun-gadget = { $count ->
    [one] gadget
   *[other] gadgets
}
commands-noun-gallery = { $count ->
    [one] galería
   *[other] galerías
}
commands-noun-gcg-card = { $count ->
    [one] carta
   *[other] cartas
}
commands-noun-gcg-char = { $count ->
    [one] carta de personaje
   *[other] cartas de personaje
}
commands-noun-gcg-guest = { $count ->
    [one] invitado del juego de cartas
   *[other] invitados del juego de cartas
}
commands-noun-gcg-level = { $count ->
    [one] nivel del juego de cartas
   *[other] niveles del juego de cartas
}
commands-noun-group = { $count ->
    [one] grupo
   *[other] grupos
}
commands-noun-group-config = { $count ->
    [one] configuración de grupo
   *[other] configuraciones de grupo
}
commands-noun-group-link = { $count ->
    [one] vínculo de grupo
   *[other] vínculos de grupo
}
commands-noun-group-var = { $count ->
    [one] variable de grupo
   *[other] variables de grupo
}
commands-noun-hide-and-seek-map = { $count ->
    [one] mapa del escondite
   *[other] mapas del escondite
}
commands-noun-home-module = { $count ->
    [one] módulo de reino
   *[other] módulos de reino
}
commands-noun-irodori-level = { $count ->
    [one] nivel de Irodori
   *[other] niveles de Irodori
}
commands-noun-irodori-theme = { $count ->
    [one] tema de Irodori
   *[other] temas de Irodori
}
commands-noun-item = { $count ->
    [one] objeto
   *[other] objetos
}
commands-noun-level-tag = { $count ->
    [one] etiqueta de nivel
   *[other] etiquetas de nivel
}
commands-noun-main-quest = { $count ->
    [one] misión principal
   *[other] misiones principales
}
commands-noun-monster = { $count ->
    [one] monstruo
   *[other] monstruos
}
commands-noun-monster-affix = { $count ->
    [one] afijo de monstruo
   *[other] afijos de monstruo
}
commands-noun-mp-play = { $count ->
    [one] juego multijugador
   *[other] juegos multijugador
}
commands-noun-open-state = { $count ->
    [one] estado de desbloqueo
   *[other] estados de desbloqueo
}
commands-noun-point = { $count ->
    [one] punto
   *[other] puntos
}
commands-noun-product-card = { $count ->
    [one] producto de tarjeta
   *[other] productos de tarjeta
}
commands-noun-product-mcoin = { $count ->
    [one] producto de Cristal génesis
   *[other] productos de Cristal génesis
}
commands-noun-quest = { $count ->
    [one] misión
   *[other] misiones
}
commands-noun-rand-task = { $count ->
    [one] tarea aleatoria
   *[other] tareas aleatorias
}
commands-noun-ranked-gallery = { $count ->
    [one] galería clasificatoria
   *[other] galerías clasificatorias
}
commands-noun-running-quest = { $count ->
    [one] misión
   *[other] misiones
}
commands-noun-scene = { $count ->
    [one] escena
   *[other] escenas
}
commands-noun-server-buff = { $count ->
    [one] bonificación de servidor
   *[other] bonificaciones de servidor
}
commands-noun-slab-dungeon = { $count ->
    [one] dominio de losas
   *[other] dominios de losas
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
    [one] caza vintage
   *[other] cazas vintage
}
commands-noun-unknown = { $count ->
    [one] valor
   *[other] valores
}
