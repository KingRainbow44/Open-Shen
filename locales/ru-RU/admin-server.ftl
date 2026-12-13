### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Токен отсутствует или недействителен. Передайте один из токенов из [[admin.tokens]] как bearer-токен.
admin-server-bad-operator-token = Токен оператора не состоит из id аккаунта и токена входа. Снова выполните open-shen-cli login.
admin-server-permission-denied = У вас нет разрешения { $node }, которое требуется для этого запроса.
admin-server-region-needed = Этому запросу нужен регион. Укажите его.
admin-server-bad-region = { $region } не является именем региона. Имя региона состоит не более чем из { $max } строчных латинских букв, цифр и подчёркиваний, начинается с буквы и не равно "global".
admin-server-no-op = В запросе не указана операция.
admin-server-spawn-kind = Для создания нужен тип монстра или гаджета.
admin-server-product-kind = Тип товара должен быть MCOIN, CARD или BATTLE_PASS.
admin-server-map-category = Категория карты должна быть CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS или WORLD.
admin-server-force-finish = Force применяется только к принятию задания. Уберите force из запроса.
admin-server-quest-action = Запросу задания нужно действие accept или finish.
admin-server-audit-kind = Результату проверки нужен тип: никнейм или подпись.
admin-server-rename-reason = Сбросу имени нужна причина: чёрный список IP, проверка заданий или активная причина.
admin-server-bad-server-kind = Нет типа сервера { $kind }. Доступные типы: { $kinds }.
admin-server-export-format = Экспорт в формате { $format }, а этот сервер читает формат { $wanted }. Экспортируйте игрока заново с сервера, который пишет формат { $wanted }.
admin-server-bad-ip = { $ip } не является IP-адресом. Укажите адрес IPv4 или IPv6, например 203.0.113.7.
admin-server-plugin-message-size = Сообщение плагину вмещает не более { $channel } байт канала и { $payload } байт данных. Отправьте сообщение короче.
