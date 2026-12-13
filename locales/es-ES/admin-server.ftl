### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Falta el token o no es válido. Envía uno de los tokens de [[admin.tokens]] como token bearer.
admin-server-bad-operator-token = El token de operador no es un id de cuenta y un token de inicio de sesión. Vuelve a ejecutar open-shen-cli login.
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
admin-server-plugin-message-size = Un mensaje de plugin admite como máximo { $channel } bytes de canal y { $payload } bytes de contenido. Envía uno más corto.
