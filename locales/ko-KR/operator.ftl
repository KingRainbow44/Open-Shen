### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = 리전의 관리 서버에 보내는 운영자 명령어입니다.
operator-cli-param-endpoint = `https://`는 TLS를 사용합니다. 일반 `http://`는 루프백 주소에만 닿습니다.
operator-cli-param-token = 환경 변수를 권장합니다. 인수는 프로세스 목록에 보입니다.
operator-cli-param-ca = 시스템 루트 인증서 외에 신뢰할 PEM 인증서입니다. 예: 서버의 `cert.pem`.
operator-cli-param-region = 관리 서버 자신의 리전이 아닌 다른 리전입니다.
operator-cli-param-language = 이 도구의 도움말과 메시지 언어로, `ja-JP` 같은 BCP 47 태그입니다. 응답은 관리 서버의 `[admin] language`로 옵니다.
operator-cli-account-create-summary = 비밀번호는 stdin에서 읽는 한 줄이며, 인수로는 받지 않습니다.
operator-cli-account-permissions-replace-summary = 정확히 FROM을 가진 모든 계정이 TO를 받습니다.
operator-cli-account-ban-summary = `--until`이 없으면 영구입니다.
operator-cli-account-ban-param-reason = 7.2 클라이언트는 `FORBID_CHEATING_PLUGINS` 같은 자체 코드만 표시합니다.
operator-cli-player-tp-param-scene = 0: 현재 씬.
operator-cli-player-quest-param-force = 시작 가능 검사를 건너뛰고 수락합니다. 완료 시에는 거부됩니다.
operator-cli-player-mail-param-item-limit-type = 수령 시 계산되는 아이템 한도 유형입니다. 0은 없음이며, 공식 muip 메일과 같습니다.
operator-cli-player-audit-result-summary = 플레이어가 설정한 닉네임 또는 서명에 대한 심사 결과입니다.
operator-cli-player-rename-audit-result-summary = `rename_id`가 가리키는 아이템 이름 변경에 대한 심사 결과로, 이름은 `name`으로 대기 중입니다.
operator-cli-player-rename-reset-summary = 캐릭터에 설정된 이름을 지웁니다. 사유에 따라 보낼 메일이 정해집니다.
operator-cli-player-charge-back-summary = `currency`는 해당 아이템 ID입니다. 잔액은 0 아래로 내려갈 수 있습니다.
operator-cli-player-ban-summary = `--until`이 없으면 영구입니다.
operator-cli-player-ban-param-reason = 7.2 클라이언트는 `FORBID_CHEATING_PLUGINS` 같은 자체 코드만 표시합니다.
operator-cli-player-export-summary = 마지막 저장본입니다. 온라인 플레이어의 저장되지 않은 변경 사항은 들어 있지 않습니다.
operator-cli-player-import-summary = 저장된 플레이어 전체를 교체합니다. 플레이어는 오프라인이어야 합니다.
operator-cli-server-list-param-kind = `game` 같은 서버 종류입니다. 생략하면 모든 종류입니다.
operator-cli-server-quest-report-summary = 한 게임의 실시간 임무 보고입니다. `--server`가 없으면 번호가 가장 낮은 실행 중인 게임입니다.
operator-cli-server-quest-report-param-main = 메인 임무 하나입니다. 생략하면 전부입니다.
operator-cli-mail-global-send-param-begin = 생략하면 발송 시각입니다.
operator-cli-mail-global-send-param-created-before = 이 시각 또는 그 이후에 만든 계정은 메일을 받지 못합니다. 생략하면 발송 시각입니다.
operator-cli-activity-calendar-disable-banner-summary = 지금 끝나는 배너 항목을 설정합니다. `remove banner`는 상시 배너의 기본값을 되돌립니다.
operator-cli-activity-calendar-enable-banner-summary = 지금부터 `--end`까지의 배너 항목을 설정합니다. 생략하면 2031-01-01 UTC까지입니다.
operator-cli-activity-calendar-remove-summary = 해당 종류와 ID의 항목을 삭제합니다. 상시 배너의 일정은 기본값으로 돌아갑니다.
operator-cli-activity-calendar-remove-param-id = 일정 ID입니다. `battle-pass` 항목은 시즌 ID입니다.
operator-cli-activity-calendar-set-summary = 지역 캘린더에 항목을 추가하거나, 종류와 ID가 같은 항목을 교체합니다.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, 즉 `NewActivityCondType` 코드와 그 매개변수입니다. 모두 충족되어야 합니다.
operator-cli-activity-calendar-set-banner-summary = `Server/GachaScheduleConfig.json`의 행을 일정 ID로 BEGIN부터 END까지 엽니다.
operator-cli-activity-calendar-set-banner-param-schedule-id = 클라이언트가 보내는 `gacha_schedule_id`입니다. 회차마다 새 ID를 사용하세요. 행의 `permanentScheduleId`를 쓰면 해당 상시 배너를 교체합니다.
operator-cli-activity-calendar-set-banner-param-banner-id = 팩의 `Server/GachaScheduleConfig.json`에 있는 행의 `id`입니다.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339 형식(예: `2026-11-20T18:00:00Z`)입니다. 이 시각에 배너가 열립니다.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339 형식입니다. 이 시각에 배너가 닫힙니다. 이미 지난 종료 시각은 일정을 즉시 닫습니다.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL`은 플레이어 레벨, `4:QUEST`는 완료한 퀘스트입니다. 모두 충족되어야 합니다.
operator-cli-activity-calendar-set-banner-param-payload = 인코딩된 `BannerOverridesBin`으로, 그대로 보냅니다. 없으면 해당 행의 목록을 씁니다.
operator-cli-offline-op-dead-list-param-limit = dbgate는 한 페이지에 최대 100개를 나열합니다.
operator-cli-offline-op-dead-list-param-after-uid = 가득 찬 페이지가 마지막에 출력하는 커서입니다.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, 예: `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir`은 gate 호스트의 경로입니다.
operator-cli-audit-list-summary = 최신순.
operator-cli-audit-list-param-caller = 감사 표기 형식입니다. 예: `token ops` 또는 `player 100000001`.
operator-cli-plugins-summary = 서버 플러그인. 지역의 모든 서버에 요청합니다.
operator-cli-plugins-disable-summary = 다시 활성화하거나 해당 서버가 재시작될 때까지 유지됩니다.
operator-cli-plugins-reload-summary = 플러그인 폴더를 다시 읽습니다. 새 빌드가 실패한 서버는 이전 빌드를 유지합니다.
operator-cli-plugins-send-summary = `admin`이 보낸 메시지로 플러그인에 전달됩니다.
operator-cli-plugins-send-param-kind = `game` 같은 서버 종류. 생략하면 플러그인을 실행하는 모든 종류입니다.
operator-cli-run-summary = 명령어를 등록한 게임에서 명령줄을 실행합니다.
operator-cli-shell-summary = Ctrl-D를 누를 때까지 Tab 자동 완성으로 명령줄을 입력합니다. 텍스트 전용이므로 스크립트는 `run`을 쓰세요.
operator-cli-shell-param-uid = `target`으로 바꾸기 전까지 각 줄이 대상으로 하는 플레이어입니다.
operator-cli-param-sdk = `login`과 `logout`이 호출하는 sdk의 공개 URL. 예: `https://example.com`.
operator-cli-param-operator-file = `login`이 운영자 토큰을 보관하는 곳. 생략하면 `~/.config/open-shen/operator`.
operator-cli-param-operator-token = `<계정 ID>:<토큰>` 형식의 운영자 토큰. 파일의 토큰 대신 보냅니다.
operator-cli-login-summary = stdin에서 읽은 비밀번호로 sdk에 로그인하여 리프 리전의 admin이 계정 호출을 할 수 있게 합니다.
operator-cli-logout-summary = sdk에서 운영자 토큰을 끝내고 파일을 삭제합니다.

## Arguments

operator-cli-language-invalid = "{ $text }"은(는) 이 빌드의 언어가 아닙니다. en-US나 ja-JP 같은 BCP 47 태그를 넘기세요.
operator-cli-item-invalid = "{ $text }"은(는) 아이템 묶음이 아닙니다. 202:1000처럼 ID:COUNT로 쓰세요.
operator-cli-time-invalid = "{ $text }"은(는) RFC 3339 시각이 아닙니다({ $error }). 2026-11-20T18:00:00Z처럼 쓰세요.
operator-cli-condition-invalid = "{ $text }"은(는) 조건이 아닙니다. 3:20,1처럼 KIND:P,...로 쓰세요.
operator-cli-remap-invalid = "{ $text }"은(는) 리매핑이 아닙니다. SceneEntityInfo.entity_id=9처럼 <Message>.<field>=<number>로 쓰세요.
operator-cli-endpoint-unparsed = 엔드포인트 "{ $endpoint }"은(는) 올바른 URL이 아닙니다({ $error }).
operator-cli-endpoint-userinfo = 엔드포인트에 사용자 이름이나 비밀번호가 들어 있어 실제 호스트가 가려집니다. 대신 --token으로 토큰을 넘기세요.
operator-cli-endpoint-clear = 엔드포인트 "{ $endpoint }"은(는) 토큰을 평문으로 보냅니다. 원격 호스트에는 https://를 쓰세요.
operator-cli-endpoint-scheme = 엔드포인트 "{ $endpoint }"은(는) http://로도 https://로도 시작하지 않습니다. https://로 시작하세요.

## Errors

operator-cli-error = 오류: { $message }
operator-cli-runtime-failed = 비동기 런타임이 시작되지 않았습니다: { $error }.
operator-cli-shell-text-only = 셸은 텍스트만 출력합니다. JSON 출력에는 run을 쓰세요.
operator-cli-token-not-ascii = 토큰은 출력 가능한 ASCII여야 합니다. 불필요한 문자가 없는지 확인하세요.
operator-cli-endpoint-invalid = 엔드포인트가 올바른 URL이 아닙니다: { $error }.
operator-cli-tls-failed = TLS 설정에 실패했습니다: { $error }.
operator-cli-connect-failed = { $endpoint }에 연결할 수 없습니다: { $error }. 엔드포인트와 서버 실행 여부를 확인하세요.
operator-cli-password-unread = stdin에서 비밀번호를 읽을 수 없습니다: { $error }.
operator-cli-password-missing = 표준 입력에 비밀번호가 없습니다. 비밀번호를 한 줄로 파이프하세요.
operator-cli-import-not-export = { $file }은(는) 플레이어 내보내기 파일이 아닙니다({ $error }). player export가 쓴 파일을 넘기세요.
operator-cli-time-before-1970 = 시각 { $time }은(는) 1970년 이전입니다. 더 늦은 시각을 넘기세요.
operator-cli-read-failed = { $path }을(를) 읽을 수 없습니다: { $error }.
operator-cli-write-failed = { $path }에 쓸 수 없습니다: { $error }.
operator-cli-sdk-missing = login과 logout은 sdk를 호출합니다. --sdk 또는 OPEN_SHEN_SDK_URL을 공개 URL로 설정하세요.
operator-cli-sdk-unreachable = { $url }의 sdk에 연결할 수 없습니다: { $error }.
operator-cli-sdk-refused = sdk가 거부했습니다: { $error }
operator-cli-sdk-garbled = sdk의 응답에 운영자 토큰이 없습니다. --sdk가 sdk를 가리키는지 확인하세요.
operator-cli-operator-file-missing = 운영자 토큰을 보관할 곳이 없습니다. --operator-file 또는 HOME을 설정하세요.
operator-cli-operator-expired = { $path }의 운영자 토큰이 만료되어 계정 호출이 서명 없이 전송됩니다. open-shen-cli login을 다시 실행하세요.

## Replies

operator-cli-logged-in = 계정 { $id }(으)로 { $until }까지 로그인했습니다. 리프 리전을 거치는 계정 호출에 이제 서명이 붙습니다.
operator-cli-logged-out = 로그아웃했습니다. 운영자 토큰은 더 이상 아무것도 서명하지 않습니다.

operator-cli-global-mail-sent = 전체 메일 { $id }을(를) 보냈습니다.
operator-cli-global-mail-revoked = 전체 메일 { $id }은(는) 더 이상 저장되어 있지 않습니다.
operator-cli-calendar-removed = 캘린더에 { $kind ->
        [banner] 배너 일정
        [battle-pass] 기행 시즌
       *[activity] 이벤트 일정
    } { $id }이(가) 없습니다.
operator-cli-calendar-set-activity = 캘린더에 이벤트 { $activity }의 이벤트 일정 { $schedule }을(를) { $begin }부터 { $end }까지 설정했습니다.
operator-cli-calendar-set-banner = 캘린더에 배너 { $banner }의 배너 일정 { $schedule }을(를) { $begin }부터 { $end }까지 설정했습니다.
operator-cli-calendar-set-battle-pass = 캘린더에 기행 시즌 { $season }(일정 { $schedule })을(를) { $begin }부터 { $end }까지 설정했습니다.
operator-cli-banner-disabled = 배너 일정 { $schedule }에서 배너 { $banner }을(를) 비활성화했습니다.
operator-cli-banner-enabled = 배너 일정 { $schedule }에서 배너 { $banner }을(를) { $until }까지 활성화했습니다.
operator-cli-dead-op-discarded = 플레이어 { $uid }의 실패 작업 { $seq }을(를) 버렸습니다.
operator-cli-maintenance-scheduled = 리전 { $region }의 점검을 { $begin }부터 { $end }까지로 예약했습니다.
operator-cli-maintenance-scheduled-own = 관리 서버 리전의 점검을 { $begin }부터 { $end }까지로 예약했습니다.
operator-cli-maintenance-cleared = 리전 { $region }의 점검을 해제했습니다.
operator-cli-maintenance-cleared-own = 관리 서버 리전의 점검을 해제했습니다.
operator-cli-imported = 플레이어 { $uid }을(를) 데이터 버전 { $version }(으)로 가져왔습니다.
operator-cli-exported = 플레이어 { $uid }을(를) 데이터 버전 { $version }, 블록 { $blocks }개로 { $file }에 내보냈습니다.
operator-cli-permissions-unchanged = 그 권한 세트를 가진 계정이 없어 바뀐 것이 없습니다.
operator-cli-permissions-replaced = 계정 { $accounts }개의 권한 세트를 교체했습니다.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  정지 기한 { $banned-until }  삭제 시각 { $deleted-at }
operator-cli-standing = { $uid }  정지 기한 { $banned-until }  삭제 시각 { $deleted-at }  완전 삭제 { $purge-after } 이후
operator-cli-presence = { $uid }  { $state ->
        [online] 온라인
        [saving] 저장 중
        [offline] 오프라인
       *[logging-in] 로그인 중
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  부하 { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  종류 { $kind }  보류 시각 { $parked-at }  { $reason }
operator-cli-dead-ops-none = 일치하는 실패 작업이 없습니다.
operator-cli-dead-ops-more = 실패 작업이 더 있을 수 있습니다. 다음 페이지는 같은 전역 옵션으로 { $command }을(를) 실행하세요.
operator-cli-dead-op-queued = 플레이어 { $uid }의 실패 작업 { $seq }은(는) 이미 변경 { $change }(으)로 대기열에 있습니다.
operator-cli-dead-op-requeued = 플레이어 { $uid }의 실패 작업 { $seq }을(를) 변경 { $change }(으)로 다시 대기열에 넣었습니다.
operator-cli-audit-none = 일치하는 감사 행이 없습니다.
operator-cli-audit-typed = 입력: { $line }
operator-cli-audit-ran = 실행: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  플러그인 없음
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] 비활성
        [faulted] 장애
       *[running] 실행 중
    }  장애 { $faults }  sha256 { $sha256 }  권한 [{ $grants }]
operator-cli-plugin-sandbox = 파일 시스템 [{ $filesystem }]  네트워크 [{ $network }]  환경 변수 [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } 활성화됨.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } 비활성화됨.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } 다시 불러옴.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } 실패: { $error }
operator-cli-plugin-nowhere = 지역에 플러그인 { $plugin }을(를) 실행하는 서버가 없습니다.
operator-cli-plugin-sent = 메시지를 { $servers ->
       *[other] 서버 { $servers }대
    }에 보냈습니다.

## Shell

operator-cli-editor-failed = 줄 편집기가 시작되지 않았습니다: { $error }.
operator-cli-line-unread = 줄을 읽을 수 없습니다: { $error }.
operator-cli-target = 명령어가 @{ $uid }을(를) 대상으로 합니다.
operator-cli-target-none = 명령어가 기억된 플레이어를 대상으로 하지 않습니다. 기억하려면 target <uid>를 입력하세요.
operator-cli-target-set = 이제 명령어가 @{ $uid }을(를) 대상으로 합니다.
operator-cli-target-cleared = 이제 명령어가 기억된 플레이어를 대상으로 하지 않습니다.
operator-cli-target-invalid = uid, @<uid> 또는 off가 필요하지만 "{ $word }"을(를) 받았습니다.
operator-cli-wait-stopped = 서버 대기를 멈췄습니다. 그 줄은 아직 실행될 수 있습니다.
operator-cli-no-commands = 이 토큰은 이 리전에서 어떤 명령어도 실행할 수 없습니다.
operator-cli-aliases = 별칭: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = 플러그인 '{ $id }'({ $name } { $version })을(를) 활성화할까요? [y/N]
operator-plugin-requires = 플러그인 '{ $id }'을(를) 실행하려면 다음 권한이 필요합니다:
operator-plugin-grant-required = 모두 부여할까요? [y/N]
operator-plugin-grant-optional = 선택 권한 { $node }도 부여할까요? [y/N]
operator-plugin-sandbox = 파일 시스템, 네트워크, 환경 변수(filesystem, network, env) 접근은 여기서 제공하지 않습니다. 부여하려면 { $path }의 [plugins.{ $id }.sandbox]를 편집하세요.
operator-plugin-declined = 플러그인 '{ $id }'은(는) 꺼진 상태로 남습니다. 다음 시작 때 다시 묻습니다.
operator-plugin-enabled = { $path }에서 플러그인 '{ $id }'을(를) 활성화했습니다.
operator-plugin-write-failed = { $path }에 쓸 수 없습니다: { $error }. 플러그인 '{ $id }'은(는) 서버가 멈출 때까지 실행되며, 다음 시작 때 다시 묻습니다.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = 이 프로세스의 서버 플러그인을 나열, 활성화, 비활성화하거나 다시 불러옵니다.
operator-plugin-console-list-summary = 이 프로세스의 각 플러그인을 상태, 오류 수, 권한과 함께 나열합니다.
operator-plugin-console-enable-summary = 이 프로세스의 플러그인을 다시 켭니다.
operator-plugin-console-disable-summary = 이 프로세스의 플러그인을 다시 활성화하거나 프로세스가 재시작될 때까지 끕니다.
operator-plugin-console-reload-summary = 플러그인 폴더를 다시 읽고 새 빌드로 옮깁니다.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, 오류 { $faults }회, 권한: { $grants }
operator-plugin-console-running = 실행 중
operator-plugin-console-off = 비활성화됨
operator-plugin-console-faulted = 오류로 중지됨
operator-plugin-console-no-grants = 없음
operator-plugin-console-none = 이 프로세스에 불러온 플러그인이 없습니다.
operator-plugin-console-enabled = { $role }에서 플러그인 '{ $id }'을(를) 활성화했습니다.
operator-plugin-console-disabled = { $role }에서 플러그인 '{ $id }'을(를) 비활성화했습니다.
operator-plugin-console-reloaded = { $role }에서 플러그인 '{ $id }'을(를) 다시 불러왔습니다.
operator-plugin-console-failed = { $role }의 플러그인 '{ $id }'을(를) 다시 불러오지 못했습니다: { $error }
operator-plugin-console-not-loaded = 플러그인 '{ $id }'은(는) 이 프로세스에 불러오지 않았습니다. 권한과 함께 [plugins] enabled에 추가하고 재시작하세요. 터미널에서 시작한 서버는 활성화할지 묻습니다.
operator-plugin-console-not-running = 이 프로세스에서 실행 중인 플러그인 '{ $id }'이(가) 없습니다.
operator-plugin-console-usage = 사용법: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
