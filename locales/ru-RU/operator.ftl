### Machine draft. Review it in Crowdin before trusting it.

### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Команды оператора для сервера администрирования региона.
operator-cli-param-endpoint = `https://` использует TLS; обычный `http://` доступен только для loopback-адреса.
operator-cli-param-token = Лучше использовать переменную: аргумент виден в списках процессов.
operator-cli-param-ca = PEM-сертификат, которому доверять помимо системных корневых, например `cert.pem` сервера.
operator-cli-param-region = Другой регион, а не собственный регион сервера администрирования.
operator-cli-param-language = Язык справки и сообщений этого инструмента, тег BCP 47, например `ja-JP`. Ответы приходят на языке `[admin] language` сервера администрирования.
operator-cli-account-create-summary = Пароль читается одной строкой из stdin, никогда не аргументом.
operator-cli-account-permissions-replace-summary = Каждая учётная запись, у которой ровно FROM, получает TO.
operator-cli-account-ban-summary = Без `--until` навсегда.
operator-cli-account-ban-param-reason = Клиент 7.2 показывает только свои коды, например `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: текущая сцена.
operator-cli-player-quest-param-force = Принять в обход проверки возможности запуска; при завершении отклоняется.
operator-cli-player-mail-param-item-limit-type = Тип лимита предметов, по которому считается получение; 0 (нет), как в официальных письмах muip.
operator-cli-player-audit-result-summary = Решение модерации по никнейму или подписи, которые задал игрок.
operator-cli-player-rename-audit-result-summary = Решение модерации по переименованию предмета, на которое указывает `rename_id`, ожидающему как `name`.
operator-cli-player-rename-reset-summary = Сбрасывает заданное имя персонажа; причина определяет письмо.
operator-cli-player-charge-back-summary = `currency` — это id предмета; баланс может уйти ниже нуля.
operator-cli-player-ban-summary = Без `--until` навсегда.
operator-cli-player-ban-param-reason = Клиент 7.2 показывает только свои коды, например `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = Последнее сохранение; несохранённых изменений игрока в сети в нём нет.
operator-cli-player-import-summary = Заменяет весь сохранённый профиль игрока; игрок должен быть не в сети.
operator-cli-server-list-param-kind = Тип сервера, например `game`; если не указан, все типы.
operator-cli-server-quest-report-summary = Текущий отчёт о заданиях одного игрового сервера; без `--server` берётся работающий с наименьшим номером.
operator-cli-server-quest-report-param-main = Одно основное задание; если не указано, все.
operator-cli-mail-global-send-param-begin = Если не указано, время отправки.
operator-cli-mail-global-send-param-created-before = Учётные записи, созданные в этот момент или позже, письмо не получат; если не указано, время отправки.
operator-cli-activity-calendar-disable-banner-summary = Задаёт запись баннера, закончившуюся сейчас; `remove banner` возвращает постоянному баннеру значение по умолчанию.
operator-cli-activity-calendar-enable-banner-summary = Задаёт запись баннера с текущего момента до `--end`, если не указано, до 2031-01-01 UTC.
operator-cli-activity-calendar-remove-summary = Удаляет запись этого типа и ID; расписание постоянного баннера снова открывает значение по умолчанию.
operator-cli-activity-calendar-remove-param-id = ID расписания или ID сезона для записи `battle-pass`.
operator-cli-activity-calendar-set-summary = Добавляет запись в календарь региона или заменяет запись того же типа и ID.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, код `NewActivityCondType` и его параметры; должны выполняться все.
operator-cli-activity-calendar-set-banner-summary = Открывает строку `Server/GachaScheduleConfig.json` под ID расписания с BEGIN до END.
operator-cli-activity-calendar-set-banner-param-schedule-id = `gacha_schedule_id`, который отправляет клиент; для каждого запуска берите новый. `permanentScheduleId` строки заменяет её постоянный баннер.
operator-cli-activity-calendar-set-banner-param-banner-id = `id` строки в `Server/GachaScheduleConfig.json` пакета.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, например `2026-11-20T18:00:00Z`; баннер открывается в это время.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; баннер закрывается в это время. Уже прошедший конец сразу закрывает расписание.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` для уровня игрока, `4:QUEST` для завершённого задания; должны выполняться все.
operator-cli-activity-calendar-set-banner-param-payload = Закодированный `BannerOverridesBin`, отправляется как есть; без него берутся списки строки.
operator-cli-offline-op-dead-list-param-limit = dbgate выдаёт не более 100 на страницу.
operator-cli-offline-op-dead-list-param-after-uid = Курсор, который полная страница печатает последним.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, например `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` — путь на хостах шлюза.
operator-cli-audit-list-summary = Сначала новые.
operator-cli-audit-list-param-caller = Форма из журнала аудита, например `token ops` или `player 100000001`.
operator-cli-plugins-summary = Серверные плагины, запрашиваемые у каждого сервера региона.
operator-cli-plugins-disable-summary = До повторного включения или перезапуска его сервера.
operator-cli-plugins-reload-summary = Заново читает папку плагина; сервер, на котором новая сборка не запустилась, сохраняет старую.
operator-cli-plugins-send-summary = Доставляется плагину как сообщение от `admin`.
operator-cli-plugins-send-param-kind = Тип сервера, например `game`; если не указан, все типы, запускающие плагины.
operator-cli-run-summary = Выполняет командную строку на игровом сервере, который её зарегистрировал.
operator-cli-shell-summary = Ввод командных строк с дополнением по Tab до Ctrl-D; только текст, поэтому в скриптах используйте `run`.
operator-cli-shell-param-uid = Игрок, на которого направлены строки, пока `target` его не сменит.
operator-cli-param-sdk = Публичный URL sdk, к которому обращаются `login` и `logout`, например `https://example.com`.
operator-cli-param-operator-file = Где `login` хранит токен оператора; по умолчанию `~/.config/open-shen/operator`.
operator-cli-param-operator-token = Токен оператора в виде `<id аккаунта>:<токен>`, отправляется вместо токена из файла.
operator-cli-login-summary = Входит в sdk с паролем из stdin, чтобы admin листового региона мог выполнять операции с аккаунтами.
operator-cli-logout-summary = Завершает токен оператора в sdk и удаляет его файл.

## Arguments

operator-cli-language-invalid = "{ $text }" не является языком этой сборки. Укажите тег BCP 47, например en-US или ja-JP.
operator-cli-item-invalid = "{ $text }" не является стопкой предметов. Запишите как ID:COUNT, например 202:1000.
operator-cli-time-invalid = "{ $text }" не является временем RFC 3339 ({ $error }). Запишите как 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = "{ $text }" не является условием. Запишите как KIND:P,..., например 3:20,1.
operator-cli-remap-invalid = "{ $text }" не является переназначением. Запишите как <Message>.<field>=<number>, например SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = Адрес "{ $endpoint }" не является корректным URL ({ $error }).
operator-cli-endpoint-userinfo = Адрес содержит имя пользователя или пароль, которые скрывают настоящий хост. Передайте токен через --token.
operator-cli-endpoint-clear = Адрес "{ $endpoint }" отправит токен открытым текстом. Для удалённого хоста используйте https://.
operator-cli-endpoint-scheme = Адрес "{ $endpoint }" начинается не с http:// и не с https://. Начните его с https://.

## Errors

operator-cli-error = Ошибка: { $message }
operator-cli-runtime-failed = Асинхронная среда выполнения не запустилась: { $error }.
operator-cli-shell-text-only = Оболочка выводит только текст. Для вывода JSON используйте run.
operator-cli-token-not-ascii = Токен должен состоять из печатных символов ASCII. Проверьте его на лишние символы.
operator-cli-endpoint-invalid = Адрес не является корректным URL: { $error }.
operator-cli-tls-failed = Настройка TLS не удалась: { $error }.
operator-cli-connect-failed = Не удалось подключиться к { $endpoint }: { $error }. Проверьте адрес и что сервер запущен.
operator-cli-password-unread = Не удалось прочитать пароль из stdin: { $error }.
operator-cli-password-missing = Стандартный ввод не содержит пароля. Передайте пароль через конвейер одной строкой.
operator-cli-import-not-export = { $file } не является экспортом игрока ({ $error }). Передайте файл, записанный командой player export.
operator-cli-time-before-1970 = Время { $time } раньше 1970 года. Укажите более позднее время.
operator-cli-read-failed = Не удалось прочитать { $path }: { $error }.
operator-cli-write-failed = Не удалось записать { $path }: { $error }.
operator-cli-sdk-missing = login и logout обращаются к sdk. Укажите в --sdk или OPEN_SHEN_SDK_URL его публичный URL.
operator-cli-sdk-unreachable = Не удалось связаться с sdk по адресу { $url }: { $error }.
operator-cli-sdk-refused = sdk отказал: { $error }
operator-cli-sdk-garbled = В ответе sdk нет токена оператора. Проверьте, что --sdk указывает на sdk.
operator-cli-operator-file-missing = Негде хранить токен оператора. Укажите --operator-file или HOME.
operator-cli-operator-expired = Срок токена оператора в { $path } истёк, поэтому операции с аккаунтами уходят без подписи. Снова выполните open-shen-cli login.

## Replies

operator-cli-logged-in = Вход выполнен как аккаунт { $id } до { $until }. Операции с аккаунтами через листовой регион теперь несут его подпись.
operator-cli-logged-out = Выход выполнен. Токен оператора больше ничего не подписывает.

operator-cli-global-mail-sent = Глобальное письмо { $id } отправлено.
operator-cli-global-mail-revoked = Глобальное письмо { $id } больше не хранится.
operator-cli-calendar-removed = В календаре нет { $kind ->
        [banner] расписания баннера
        [battle-pass] сезона Боевого пропуска
       *[activity] расписания мероприятия
    } { $id }.
operator-cli-calendar-set-activity = В календарь записано расписание мероприятия { $schedule } для мероприятия { $activity } с { $begin } по { $end }.
operator-cli-calendar-set-banner = В календарь записано расписание баннера { $schedule } для баннера { $banner } с { $begin } по { $end }.
operator-cli-calendar-set-battle-pass = В календарь записан сезон Боевого пропуска { $season } с расписанием { $schedule } с { $begin } по { $end }.
operator-cli-banner-disabled = Баннер { $banner } в расписании баннеров { $schedule } отключён.
operator-cli-banner-enabled = Баннер { $banner } в расписании баннеров { $schedule } включён до { $until }.
operator-cli-dead-op-discarded = Мёртвая операция { $seq } игрока { $uid } отброшена.
operator-cli-maintenance-scheduled = Техобслуживание региона { $region } запланировано с { $begin } по { $end }.
operator-cli-maintenance-scheduled-own = Техобслуживание региона сервера администрирования запланировано с { $begin } по { $end }.
operator-cli-maintenance-cleared = Техобслуживание региона { $region } отменено.
operator-cli-maintenance-cleared-own = Техобслуживание региона сервера администрирования отменено.
operator-cli-imported = Игрок { $uid } импортирован с версией данных { $version }.
operator-cli-exported = Игрок { $uid } экспортирован с версией данных { $version }, { $blocks ->
        [one] { $blocks } блок
        [few] { $blocks } блока
        [many] { $blocks } блоков
       *[other] { $blocks } блока
    }, в { $file }.
operator-cli-permissions-unchanged = Ни у одной учётной записи не было этого набора разрешений, ничего не изменено.
operator-cli-permissions-replaced = Набор разрешений заменён у { $accounts ->
        [one] { $accounts } учётной записи
        [few] { $accounts } учётных записей
        [many] { $accounts } учётных записей
       *[other] { $accounts } учётной записи
    }.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  заблокирован до { $banned-until }  удалён { $deleted-at }
operator-cli-standing = { $uid }  заблокирован до { $banned-until }  удалён { $deleted-at }  очистка после { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] в сети
        [saving] сохранение
        [offline] не в сети
       *[logging-in] входит в игру
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  нагрузка { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  тип { $kind }  отложена { $parked-at }  { $reason }
operator-cli-dead-ops-none = Подходящих мёртвых операций нет.
operator-cli-dead-ops-more = Мёртвых операций может быть больше. Для следующей страницы выполните { $command } с теми же глобальными параметрами.
operator-cli-dead-op-queued = Мёртвая операция { $seq } игрока { $uid } уже в очереди как изменение { $change }.
operator-cli-dead-op-requeued = Мёртвая операция { $seq } снова поставлена в очередь как изменение { $change } для игрока { $uid }.
operator-cli-audit-none = Подходящих записей аудита нет.
operator-cli-audit-typed = введено: { $line }
operator-cli-audit-ran = выполнено: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  нет плагинов
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] отключён
        [faulted] сбой
       *[running] работает
    }  сбоев { $faults }  sha256 { $sha256 }  права [{ $grants }]
operator-cli-plugin-sandbox = файловая система [{ $filesystem }]  сеть [{ $network }]  окружение [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } включён.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } отключён.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } перезагружен.
operator-cli-plugin-failed = { $kind } { $id }: ошибка { $plugin }: { $error }
operator-cli-plugin-nowhere = Ни один сервер региона не запускает плагин { $plugin }.
operator-cli-plugin-sent = Сообщение отправлено на { $servers ->
        [one] { $servers } сервер
        [few] { $servers } сервера
       *[other] { $servers } серверов
    }.

## Shell

operator-cli-editor-failed = Редактор строк не запустился: { $error }.
operator-cli-line-unread = Не удалось прочитать строку: { $error }.
operator-cli-target = Команды направлены на @{ $uid }.
operator-cli-target-none = Команды не направлены на запомненного игрока. Введите target <uid>, чтобы запомнить его.
operator-cli-target-set = Теперь команды направлены на @{ $uid }.
operator-cli-target-cleared = Команды больше не направлены на запомненного игрока.
operator-cli-target-invalid = Ожидался uid, @<uid> или off, но получено "{ $word }".
operator-cli-wait-stopped = Ожидание сервера прекращено. Сервер всё ещё может выполнить строку.
operator-cli-no-commands = Этот токен не может выполнять команды в этом регионе.
operator-cli-aliases = Псевдонимы: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Включить плагин '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = Плагину '{ $id }' для работы нужны эти разрешения:
operator-plugin-grant-required = Выдать их все? [y/N]
operator-plugin-grant-optional = Выдать также необязательное разрешение { $node }? [y/N]
operator-plugin-sandbox = Доступ к файловой системе, сети и окружению (filesystem, network, env) здесь не предлагается; чтобы выдать его, отредактируйте [plugins.{ $id }.sandbox] в { $path }.
operator-plugin-declined = Плагин '{ $id }' остаётся выключенным. Вопрос повторится при следующем запуске.
operator-plugin-enabled = Плагин '{ $id }' включён в { $path }.
operator-plugin-write-failed = Не удалось записать { $path }: { $error }. Плагин '{ $id }' работает до остановки сервера, а вопрос повторится при следующем запуске.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Показывает, включает, выключает или перезагружает серверные плагины этого процесса.
operator-plugin-console-list-summary = Показывает каждый плагин этого процесса с его состоянием, сбоями и разрешениями.
operator-plugin-console-enable-summary = Снова включает плагин этого процесса.
operator-plugin-console-disable-summary = Выключает плагин этого процесса, пока его не включат или процесс не перезапустится.
operator-plugin-console-reload-summary = Заново читает папку плагина и переводит его на новую сборку.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } сбой
        [few] { $faults } сбоя
        [many] { $faults } сбоев
       *[other] { $faults } сбоя
    }, разрешения: { $grants }
operator-plugin-console-running = работает
operator-plugin-console-off = выключен
operator-plugin-console-faulted = остановлен из-за сбоев
operator-plugin-console-no-grants = нет
operator-plugin-console-none = В этом процессе не загружено ни одного плагина.
operator-plugin-console-enabled = Плагин '{ $id }' включён на { $role }.
operator-plugin-console-disabled = Плагин '{ $id }' выключен на { $role }.
operator-plugin-console-reloaded = Плагин '{ $id }' перезагружен на { $role }.
operator-plugin-console-failed = Плагин '{ $id }' на { $role } не перезагружен: { $error }
operator-plugin-console-not-loaded = Плагин '{ $id }' не загружен в этом процессе. Добавьте его в [plugins] enabled вместе с разрешениями и перезапустите сервер; сервер, запущенный в терминале, спросит о нём.
operator-plugin-console-not-running = В этом процессе не работает плагин '{ $id }'.
operator-plugin-console-usage = Использование: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
