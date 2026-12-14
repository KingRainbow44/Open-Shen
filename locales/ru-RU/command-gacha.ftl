### Machine draft. Review it in Crowdin before trusting it.

command-gacha-summary = Заново прочитать таблицы молитв из пакета на каждом игровом сервере региона.
command-gacha-reloaded = { $rows ->
        [one] Перезагружена { $rows } строка баннеров молитв
        [few] Перезагружены { $rows } строки баннеров молитв
        [many] Перезагружено { $rows } строк баннеров молитв
       *[other] Перезагружено { $rows } строки баннеров молитв
    } на { $games ->
        [one] { $games } игровом сервере
       *[other] { $games } игровых серверах
    }.
command-gacha-reload-failed = Перезагрузку таблиц молитв подтвердили { $reloaded } из { $games } игровых серверов. Остальные и причина указаны в журнале сервера.
