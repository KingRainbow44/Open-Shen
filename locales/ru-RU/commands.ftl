### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Показать список команд, которые вам доступны, или описать одну из них.
commands-target-summary = Запомнить цель для следующих команд или забыть её.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } или { $last }
commands-list-and = { $rest } и { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Возможно, вы имели в виду { $names }?
commands-type-help = Введите help, чтобы увидеть список команд.
commands-usage = Использование:
commands-expected-parameter = именованный параметр
commands-and-more = { $shown } и ещё { $more }
commands-none = нет
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Остаток этого ответа обрезан после { $messages ->
        [one] { $messages } сообщения
        [few] { $messages } сообщений
        [many] { $messages } сообщений
       *[other] { $messages } сообщений
    }.

## Parse errors

commands-error-unclosed-quote = Кавычка, открытая здесь, нигде не закрыта.
commands-error-unknown-command = Команды "{ $name }" не существует.
commands-error-expected = Ожидалось: { $expected }, но получено "{ $got }".
commands-error-expected-at-end = В конце строки ожидалось: { $expected }.
commands-error-missing-target = Этой команде нужна цель. Введите @s, uid или никнейм либо запомните цель командой target.
commands-error-not-a-number = Для { $name } ожидалось целое число, но получено "{ $got }".
commands-error-not-a-float = Для { $name } ожидалось число, но получено "{ $got }".
commands-error-not-a-duration = Для { $name } ожидалась длительность, например { $examples }, но получено "{ $got }".
commands-error-duration-too-long = "{ $got }" длиннее допустимых { $max } с.
commands-error-out-of-range = Значение { $name } должно быть от { $min } до { $max }, но получено { $got }.
commands-error-unknown-choice = "{ $got }" не является допустимым значением { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }" не является допустимым id (тип: { $noun }).
commands-error-no-such-id = Нет записи с id { $id } (тип: { $noun }).
commands-error-no-such-name = Нет записи с именем "{ $name }" (тип: { $noun }).
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }": найдено { $count } { $things }: { $candidates }. Введите id.
commands-error-bad-selector = "{ $got }" не является целью. Введите @s, @a, @w, @<uid>, uid или никнейм.
commands-error-self-needs-player = Только игрок может указать цель @s. Введите uid или никнейм.
commands-error-unknown-uid = Нет известного игрока с uid { $uid }. Напишите @{ $uid }, чтобы всё равно выбрать его целью.
commands-error-ambiguous-target = "{ $word }" читается и как цель, и как <{ $argument }> для запомненной цели. Запишите цель как @<uid> или @s.
commands-error-target-past-unknown = Этот сервер не может прочитать <{ $name }>, поэтому не может найти цель в этой строке. Укажите цель через target или цель запроса и уберите её из строки.
commands-error-player-past-unknown = "{ $word }" идёт после <{ $name }>, который этот сервер не может прочитать, поэтому это не может быть целью. Возьмите его в кавычки, если это не игрок, или уберите его и укажите цель через target или цель запроса.
commands-error-bad-uid = "{ $got }" не является допустимым uid.
commands-error-no-such-player = Нет игрока в сети с именем "{ $name }".
commands-error-ambiguous-player = "{ $name }": найдено игроков в сети: { $count } ({ $uids }). Введите uid.
commands-error-not-a-coordinate = Для { $axis } ожидалась координата, например 120, ~ или ~-5, но получено "{ $got }".
commands-error-short-position = Позиция — это один игрок или три координаты x y z, но получено { $got ->
        [one] { $got } координата
        [few] { $got } координаты
        [many] { $got } координат
       *[other] { $got } координаты
    }.
commands-error-many-as-position = "{ $got }" обозначает больше одного игрока, а позиция обозначает одного. Введите @<uid> или никнейм.
commands-error-scene-after-player = Сцена может идти только после трёх координат x y z, поэтому "{ $got }" не может идти после игрока.
commands-error-too-long = Длина { $name }: { $chars } симв., больше предела { $max }.
commands-error-too-few = Для { $name } нужно не меньше { $min } значений, но получено { $got }.
commands-error-incomplete = Команда не завершена.
commands-error-unexpected = Команда заканчивается перед "{ $got }".
commands-error-unknown-parameter = Параметра "{ $got }" не существует. Эта команда принимает { $params }.
commands-error-parameter-shaped = "{ $got }" читается как именованный параметр. Чтобы использовать его как <{ $name }>, возьмите его в кавычки.
commands-error-not-one-word = { $name } нельзя прочитать из одного слова.
commands-error-repeated-parameter = Параметр { $name } указан дважды: "{ $first }" и "{ $second }".
commands-error-no-such-page = Страницы { $page } нет. Введите help { $pages } для последней страницы.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Позиция с ~ отсчитывается от вашей, а у консоли, CLI и API администрирования её нет. Введите позицию как X Y Z.
commands-unresolved-unread = Не удалось прочитать вашу позицию для ~. Введите позицию как X Y Z.
commands-unresolved-other-scene = Позиция с ~ читается в вашей сцене { $current }, поэтому не может указывать на сцену { $scene }. Уберите сцену или введите позицию как X Y Z.
commands-unresolved-too-far = Координата с ~ выходит за наибольшее значение, которое может хранить координата.
commands-unresolved-other-world = Игрок { $uid } не в вашем мире, поэтому ~ не может его разместить. Используйте tp @{ $uid } @s, чтобы перенести его к себе.
commands-unresolved-offline = Игрок { $uid } не в сети. Этой команде нужен игрок в сети.

## A command reading an argument its own tree never gave it

commands-argument-missing = Команда прочитала аргумент { $name }, который она так и не получила.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = Команда прочитала аргумент { $name } как { $wanted }, но он им не является.
commands-argument-as-int = целое число
commands-argument-as-u32 = целое число от 0
commands-argument-as-float = число
commands-argument-as-id = id
commands-argument-as-ids = список id
commands-argument-as-text = текст
commands-argument-as-words = список слов
commands-argument-as-position = позицию
commands-argument-as-list = список

## Completion hints, shown after <name> in parentheses

commands-hint-range = от { $min } до { $max }
commands-hint-float = число
commands-hint-duration-open = { $min ->
        [one] { $min } секунда
        [few] { $min } секунды
        [many] { $min } секунд
       *[other] { $min } секунды
    } или больше, например 90 или 2h
commands-hint-duration = от { $min } до { $max } секунд, например 90 или 1m30s
commands-hint-lookup = { $noun }: имя или id
commands-hint-player = @s, @a, @w, uid или никнейм

## Help

commands-help-commands-page = Команды (страница { $page } из { $pages })
commands-help-permissions-page = Разрешения (страница { $page } из { $pages })
commands-help-next-page = Введите help { $next } для следующей страницы или help <command> для подробностей.
commands-help-details = Введите help <command> для подробностей.
commands-help-aliases = Псевдонимы: { $aliases }.
commands-help-showing = Показано { $shown } из { $paths } путей.
commands-help-narrow = Введите { $help } <subcommand>, чтобы сузить список.
commands-help-permission = Разрешение: { $node }
commands-help-parameter = Параметр:
commands-help-targets-player = Цель — игрок, в сети или нет.
commands-help-targets-online = Цель — игрок в сети.

## Running a line

commands-denied = У вас нет разрешения { $node }, которое требуется для этой команды.
commands-no-command = Команды { $name } не существует.
commands-target-set = Теперь команды направлены на { $player }.
commands-target-cleared = Команды больше не направлены на запомненного игрока.
commands-no-memory = Здесь цель не запоминается. Добавляйте @<uid> к каждой строке.
commands-no-world = У оператора нет мира для @w. Запомните игрока командой target, тогда @w будет означать его мир.
commands-no-world-typed = У оператора нет мира для @w. Добавьте @<uid> к строке.
commands-self-needs-player = Только игрок может указать цель @s. Добавьте @<uid> к строке.
commands-needs-target = Этой команде нужна цель. Добавьте @<uid> к строке.
commands-needs-target-remember = Этой команде нужна цель. Добавьте @<uid> к строке или запомните цель командой target.
commands-nobody-online = Нет игроков в сети.
commands-ran = Команда выполнена.
commands-failed = Команда завершилась ошибкой.

## A line run for several players

commands-fan-ran-all = Команда выполнена для всех игроков ({ $total }).
commands-fan-ran-some = Команда выполнена для { $ran } из { $total } игроков.
commands-fan-failed-all = Команда завершилась ошибкой для всех игроков ({ $total }).
commands-fan-none-in-time = Ни один игрок не подтвердил команду вовремя.
commands-fan-late = Игрок { $uid } не ответил вовремя. Команда может ещё завершиться у него; проверьте, прежде чем запускать её снова.
commands-fan-unsent = Время вышло до того, как команда дошла до игрока { $uid }. Запустите её снова для этого игрока.
commands-fan-player = Игрок { $uid }:
commands-fan-more = ...и ещё { $more }.

## Permission changes

commands-account-set = Учётная запись { $id } теперь имеет { $set }.
commands-account-gap = Узел { $node } не даёт ни одной из своих подкоманд. Добавьте { $grant }, чтобы дать их и ничего больше.
commands-account-replaced = Набор разрешений заменён у { $count ->
        [one] { $count } учётной записи
        [few] { $count } учётных записей
        [many] { $count } учётных записей
       *[other] { $count } учётной записи
    }.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] уровень битвы Бездны
    [few] уровня битвы Бездны
    [many] уровней битвы Бездны
   *[other] уровня битвы Бездны
}
commands-noun-activity = { $count ->
    [one] мероприятие
    [few] мероприятия
    [many] мероприятий
   *[other] мероприятия
}
commands-noun-amusement-stage = { $count ->
    [one] этап аттракциона
    [few] этапа аттракциона
    [many] этапов аттракциона
   *[other] этапа аттракциона
}
commands-noun-avatar = { $count ->
    [one] персонаж
    [few] персонажа
    [many] персонажей
   *[other] персонажа
}
commands-noun-catchable-monster = { $count ->
    [one] монстр
    [few] монстра
    [many] монстров
   *[other] монстра
}
commands-noun-chess-map = { $count ->
    [one] шахматная карта
    [few] шахматные карты
    [many] шахматных карт
   *[other] шахматные карты
}
commands-noun-daily-task = { $count ->
    [one] ежедневное поручение
    [few] ежедневных поручения
    [many] ежедневных поручений
   *[other] ежедневных поручения
}
commands-noun-drop-tag = { $count ->
    [one] тег добычи
    [few] тега добычи
    [many] тегов добычи
   *[other] тега добычи
}
commands-noun-dungeon = { $count ->
    [one] подземелье
    [few] подземелья
    [many] подземелий
   *[other] подземелья
}
commands-noun-effigy2-level = { $count ->
    [one] уровень изваяния
    [few] уровня изваяния
    [many] уровней изваяния
   *[other] уровня изваяния
}
commands-noun-effigy-challenge = { $count ->
    [one] испытание изваяния
    [few] испытания изваяния
    [many] испытаний изваяния
   *[other] испытания изваяния
}
commands-noun-expedition-path = { $count ->
    [one] маршрут экспедиции
    [few] маршрута экспедиции
    [many] маршрутов экспедиции
   *[other] маршрута экспедиции
}
commands-noun-explore-area = { $count ->
    [one] область исследования
    [few] области исследования
    [many] областей исследования
   *[other] области исследования
}
commands-noun-fish-bait = { $count ->
    [one] наживка
    [few] наживки
    [many] наживок
   *[other] наживки
}
commands-noun-fungus = { $count ->
    [one] плесенник
    [few] плесенника
    [many] плесенников
   *[other] плесенника
}
commands-noun-fungus-cultivate = { $count ->
    [one] выращивание плесенника
    [few] выращивания плесенника
    [many] выращиваний плесенника
   *[other] выращивания плесенника
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] сюжетное подземелье плесенников
    [few] сюжетных подземелья плесенников
    [many] сюжетных подземелий плесенников
   *[other] сюжетных подземелья плесенников
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] тренировочное подземелье плесенников
    [few] тренировочных подземелья плесенников
    [many] тренировочных подземелий плесенников
   *[other] тренировочных подземелья плесенников
}
commands-noun-gadget = { $count ->
    [one] гаджет
    [few] гаджета
    [many] гаджетов
   *[other] гаджета
}
commands-noun-gallery = { $count ->
    [one] галерея
    [few] галереи
    [many] галерей
   *[other] галереи
}
commands-noun-gcg-card = { $count ->
    [one] карта
    [few] карты
    [many] карт
   *[other] карты
}
commands-noun-gcg-char = { $count ->
    [one] карта персонажа
    [few] карты персонажа
    [many] карт персонажа
   *[other] карты персонажа
}
commands-noun-gcg-guest = { $count ->
    [one] гость карточной игры
    [few] гостя карточной игры
    [many] гостей карточной игры
   *[other] гостя карточной игры
}
commands-noun-gcg-level = { $count ->
    [one] уровень карточной игры
    [few] уровня карточной игры
    [many] уровней карточной игры
   *[other] уровня карточной игры
}
commands-noun-group = { $count ->
    [one] группа
    [few] группы
    [many] групп
   *[other] группы
}
commands-noun-group-config = { $count ->
    [one] конфигурация группы
    [few] конфигурации группы
    [many] конфигураций группы
   *[other] конфигурации группы
}
commands-noun-group-link = { $count ->
    [one] связь группы
    [few] связи группы
    [many] связей группы
   *[other] связи группы
}
commands-noun-group-var = { $count ->
    [one] переменная группы
    [few] переменные группы
    [many] переменных группы
   *[other] переменные группы
}
commands-noun-hide-and-seek-map = { $count ->
    [one] карта пряток
    [few] карты пряток
    [many] карт пряток
   *[other] карты пряток
}
commands-noun-home-module = { $count ->
    [one] модуль обители
    [few] модуля обители
    [many] модулей обители
   *[other] модуля обители
}
commands-noun-irodori-level = { $count ->
    [one] уровень Иродори
    [few] уровня Иродори
    [many] уровней Иродори
   *[other] уровня Иродори
}
commands-noun-irodori-theme = { $count ->
    [one] тема Иродори
    [few] темы Иродори
    [many] тем Иродори
   *[other] темы Иродори
}
commands-noun-item = { $count ->
    [one] предмет
    [few] предмета
    [many] предметов
   *[other] предмета
}
commands-noun-level-tag = { $count ->
    [one] тег уровня
    [few] тега уровня
    [many] тегов уровня
   *[other] тега уровня
}
commands-noun-main-quest = { $count ->
    [one] основное задание
    [few] основных задания
    [many] основных заданий
   *[other] основных задания
}
commands-noun-monster = { $count ->
    [one] монстр
    [few] монстра
    [many] монстров
   *[other] монстра
}
commands-noun-monster-affix = { $count ->
    [one] аффикс монстра
    [few] аффикса монстра
    [many] аффиксов монстра
   *[other] аффикса монстра
}
commands-noun-mp-play = { $count ->
    [one] совместная игра
    [few] совместные игры
    [many] совместных игр
   *[other] совместные игры
}
commands-noun-open-state = { $count ->
    [one] состояние открытия
    [few] состояния открытия
    [many] состояний открытия
   *[other] состояния открытия
}
commands-noun-point = { $count ->
    [one] точка
    [few] точки
    [many] точек
   *[other] точки
}
commands-noun-product-card = { $count ->
    [one] товар-карта
    [few] товара-карты
    [many] товаров-карт
   *[other] товара-карты
}
commands-noun-product-mcoin = { $count ->
    [one] товар Кристаллов Сотворения
    [few] товара Кристаллов Сотворения
    [many] товаров Кристаллов Сотворения
   *[other] товара Кристаллов Сотворения
}
commands-noun-quest = { $count ->
    [one] задание
    [few] задания
    [many] заданий
   *[other] задания
}
commands-noun-rand-task = { $count ->
    [one] случайное поручение
    [few] случайных поручения
    [many] случайных поручений
   *[other] случайных поручения
}
commands-noun-ranked-gallery = { $count ->
    [one] галерея рейтингового матча
    [few] галереи рейтингового матча
    [many] галерей рейтингового матча
   *[other] галереи рейтингового матча
}
commands-noun-running-quest = { $count ->
    [one] задание
    [few] задания
    [many] заданий
   *[other] задания
}
commands-noun-scene = { $count ->
    [one] сцена
    [few] сцены
    [many] сцен
   *[other] сцены
}
commands-noun-server-buff = { $count ->
    [one] серверный бафф
    [few] серверных баффа
    [many] серверных баффов
   *[other] серверных баффа
}
commands-noun-slab-dungeon = { $count ->
    [one] подземелье плит
    [few] подземелья плит
    [many] подземелий плит
   *[other] подземелья плит
}
commands-noun-spawnable-gadget = { $count ->
    [one] гаджет
    [few] гаджета
    [many] гаджетов
   *[other] гаджета
}
commands-noun-suite = { $count ->
    [one] набор
    [few] набора
    [many] наборов
   *[other] набора
}
commands-noun-talk = { $count ->
    [one] диалог
    [few] диалога
    [many] диалогов
   *[other] диалога
}
commands-noun-vintage-hunt = { $count ->
    [one] охота за раритетами
    [few] охоты за раритетами
    [many] охот за раритетами
   *[other] охоты за раритетами
}
commands-noun-unknown = { $count ->
    [one] значение
    [few] значения
    [many] значений
   *[other] значения
}
