### Machine draft. Review it in Crowdin before trusting it.

command-gacha-summary = Заново прочитать таблицы молитв из пакета и подставить их во все миры этого игрового сервера.
command-gacha-reloaded = { $rows ->
        [one] Перезагружена { $rows } строка баннеров молитв
        [few] Перезагружены { $rows } строки баннеров молитв
        [many] Перезагружено { $rows } строк баннеров молитв
       *[other] Перезагружено { $rows } строки баннеров молитв
    } в { $worlds ->
        [one] { $worlds } мир
        [few] { $worlds } мира
        [many] { $worlds } миров
       *[other] { $worlds } мира
    }.
command-gacha-reload-failed = Таблицы молитв остались прежними: таблицы молитв из пакета не загрузились. Подробности в журнале сервера.
