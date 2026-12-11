### Machine draft translated from en-US; review it in Crowdin.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = На этом игровом сервере нет команды { $command }.
admin-out-of-bounds = { $what }: допустимо от { $min } до { $max }.
admin-bound-count = Количество
admin-bound-ahead = Расстояние вперёд
admin-bound-level = Уровень
admin-unknown-prop = Свойства игрока { $prop } не существует.
admin-wrong-server = Эта операция не выполняется на игровом сервере.
admin-spawn-failed = Создание { $nth } из { $count } не удалось, поэтому ничего не сохранено: { $error }.
admin-spawn-unknown-kind = неизвестный тип создания { $kind }

admin-gave = Игроку { $uid } выдан предмет { $item } × { $count }.
admin-gave-capped = Игроку { $uid } выдан предмет { $item } × { $count }. Ещё { $cut } не выдано из-за лимита.
admin-teleport-unreachable-home = Сцена { $scene } находится в доме игрока { $owner }, туда нельзя телепортироваться.
admin-teleport-unreachable-world = Сцена { $scene } находится в мире игрока { $owner }, туда нельзя телепортироваться.
admin-teleported-born = Игрок { $uid } телепортирован в точку появления сцены { $scene }.
admin-teleported = Игрок { $uid } телепортирован в ({ $x }, { $y }, { $z }) в сцене { $scene }.
admin-teleport-target-away = Игрок { $target } не в сети или на другом игровом сервере, поэтому игрока { $uid } нельзя к нему телепортировать.
admin-teleport-target-loading = Игрок { $target } ещё загружается в сцену, поэтому игрока { $uid } пока нельзя к нему телепортировать. Повторите чуть позже.
admin-teleport-target-no-spot = Сервер не может прочитать позицию игрока { $target }, поэтому игрока { $uid } нельзя к нему телепортировать.
admin-spawned-monster = Создан монстр { $id } × { $count }.
admin-spawned-gadget = Создан гаджет { $id } × { $count }.
admin-prop-set = Свойство { $prop } игрока { $uid } установлено в { $value }.
admin-godmode-on = Персонажи игрока { $uid } теперь не получают урона.
admin-godmode-off = Персонажи игрока { $uid } снова получают урон.
admin-healed = Вылечено { $avatars ->
        [one] { $avatars } персонаж
        [few] { $avatars } персонажа
        [many] { $avatars } персонажей
       *[other] { $avatars } персонажа
    }.
admin-map-unlocked = Открыто: { $points ->
        [one] { $points } точка
        [few] { $points } точки
        [many] { $points } точек
       *[other] { $points } точки
    }, { $areas ->
        [one] { $areas } область
        [few] { $areas } области
        [many] { $areas } областей
       *[other] { $areas } области
    } и { $map-areas ->
        [one] { $map-areas } область карты
        [few] { $map-areas } области карты
        [many] { $map-areas } областей карты
       *[other] { $map-areas } области карты
    }.
admin-map-bad-category = Категория карты должна быть all, waypoints, statues, domains или world.
admin-product-bad-kind = Тип товара должен быть mcoin, card или battle-pass.
admin-product-battle-pass = Игроку { $uid } выдан платный Боевой пропуск.
admin-product-mcoin = Игроку { $uid } выдан товар Кристаллов Сотворения { $product }.
admin-product-card = Игроку { $uid } выдан товар-карта { $product }.
admin-product-no-shop = Этот игровой сервер собран без магазина, поэтому товары не выдаются.
admin-world-failed = команда завершилась ошибкой в мире
admin-quest-report-stopped = отчёт о заданиях прервался, не дав ответа

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Нет задания с id { $quest }.
admin-quest-unknown-main = Нет основного задания с id { $main }.
admin-quest-blocked = Основное задание { $main } не может начаться на этом сервере ({ $reasons }). Добавьте force, чтобы принять его всё равно.
admin-quest-exists = Задание { $quest } уже есть в журнале заданий.
admin-quest-not-live = Задание { $quest } не выполняется, поэтому его нельзя завершить.
admin-quest-main-never-started = Основное задание { $main } ни разу не начиналось.
admin-quest-main-ended = Основное задание { $main } закончилось.
admin-quest-conds-not-met = Условия принятия задания { $quest } не выполнены.
admin-quest-start-rolled-back = Задание { $quest } откатилось при запуске; оно будет запущено снова при входе в сцену.
admin-quest-single-mode = Задание { $quest } выполняется только вне совместного режима. Выйдите из совместного режима и повторите.
admin-quest-main-done = Основное задание { $main } уже завершено и не повторяется.
admin-quest-coop-point = Задание { $quest } не относится к текущей точке совместного режима.
admin-quest-not-rewind = Задание { $quest } не является шагом перемотки.
admin-quest-no-content = У задания { $quest } нет содержимого { $index }; в этом списке { $len }.
admin-quest-settled = Задание { $quest } само перешло в состояние { $state } при запуске.
admin-quest-block-no-steps = у него нет шагов
admin-quest-block-no-accept-data = у шага { $quest } нет данных принятия
admin-quest-block-no-finish-data = у шага { $quest } нет данных завершения
admin-quest-block-no-exhibition-data = у экспозиции { $id } нет данных
admin-quest-block-unknown-type = этот сервер не может прочитать { $name }
admin-quest-block-unsupported = этот сервер не выполняет { $handler }
admin-quest-block-needs-plugin = { $handler } требует плагин { $plugin }
admin-quest-accepted = Задание { $quest } принято.
admin-quest-rewind-no-row = Задание { $quest } является шагом перемотки без строки принятия, поэтому повторный вход или откат его сбросит.
admin-quest-rewind-conds-fail = Задание { $quest } является шагом перемотки с невыполненными условиями принятия, поэтому повторный вход или откат его сбросит.
admin-quest-finished = Задание { $quest } завершено.
admin-quest-not-running-fail = Задание { $quest } не выполняется, поэтому его нельзя провалить.
admin-quest-failed = Задание { $quest } провалено.
admin-quest-main-cleared = Основное задание { $main } очищено.
admin-quest-main-finished = Основное задание { $main } завершено.
admin-quest-main-already-finished = Основное задание { $main } уже было завершено.
admin-quest-main-not-finished = Основное задание { $main } не завершено: один из шагов отказал в принятии или завершении.
admin-quest-main-ended-rollback = Основное задание { $main } закончилось, поэтому перезапустить его может только quest clear.
admin-quest-main-rolled-back = Основное задание { $main } откачено.
admin-quest-main-rolled-back-dropped = Основное задание { $main } откачено и затем сброшено: ни один шаг не был принят снова.
admin-quest-bad-action = Действие задания должно быть accept, finish, fail, clear, finish-parent, rollback, var, global, state или content.
admin-quest-bad-state = Состояние задания должно быть unstarted, running, finished или failed.
admin-quest-not-running-state = Задание { $quest } не выполняется, поэтому ему нельзя задать состояние { $state }.
admin-quest-state-set = Заданию { $quest } задано состояние { $state }.
admin-quest-bad-list = Список содержимого должен быть finish или fail.
admin-quest-negative-progress = Прогресс должен быть не меньше 0, а не { $value }.
admin-quest-not-running-progress = Задание { $quest } не выполняется, поэтому его прогресс нельзя задать.
admin-quest-no-list-content = У задания { $quest } нет содержимого { $list } { $index }; в его списке { $list } { $len }.
admin-quest-content-set = Содержимое { $list } { $index } задания { $quest } установлено в { $progress }.
admin-quest-no-var = У основного задания { $main } нет переменной задания { $index }.
admin-quest-var-set = Переменная задания { $index } основного задания { $main } установлена в { $value }.
admin-quest-unknown-global = Нет глобальной переменной заданий с id { $key }.
admin-quest-global-set = Глобальная переменная заданий { $key } установлена в { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Токен отсутствует или недействителен. Передайте один из токенов из [[admin.tokens]] как bearer-токен.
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
