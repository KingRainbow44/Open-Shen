### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = 이 요청에 필요한 권한 { $node }이(가) 없습니다.
transport-admin-player-offline = 플레이어 { $uid }은(는) 오프라인입니다. 이 명령어에는 온라인 플레이어가 필요합니다.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = { $what }이(가) 없습니다.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = 게임이 거부했습니다({ $retcode }).
transport-admin-not-here = 이 게임 서버에 해당 플레이어가 없습니다. 다시 시도하세요.
transport-admin-wrong-server = 이 요청은 이 서버에서 실행되지 않습니다.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = { $what }을(를) 사용할 수 없습니다. 나중에 다시 시도하세요.
# $what names a server kind or "command".
transport-admin-timeout = { $what }이(가) 제시간에 응답하지 않았습니다. 나중에 다시 시도하세요.
transport-admin-internal = 서버가 요청을 완료하지 못했습니다: { $what }.
