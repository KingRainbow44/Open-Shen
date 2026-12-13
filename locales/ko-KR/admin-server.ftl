### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = 토큰이 없거나 올바르지 않습니다. [[admin.tokens]]에 있는 토큰 중 하나를 Bearer 토큰으로 보내세요.
admin-server-bad-operator-token = 운영자 토큰이 계정 ID와 로그인 토큰 형식이 아닙니다. open-shen-cli login을 다시 실행하세요.
admin-server-permission-denied = 이 요청에 필요한 권한 { $node }이(가) 없습니다.
admin-server-region-needed = 이 요청에는 리전이 필요합니다. 리전을 지정하세요.
admin-server-bad-region = { $region }은(는) 리전 이름이 아닙니다. 리전 이름은 소문자, 숫자, 밑줄로 된 최대 { $max }자이며, 영문자로 시작하고 "global"이 아니어야 합니다.
admin-server-no-op = 요청에 작업이 지정되지 않았습니다.
admin-server-spawn-kind = 소환에는 마물 또는 장치 종류가 필요합니다.
admin-server-product-kind = 상품 종류는 MCOIN, CARD 또는 BATTLE_PASS여야 합니다.
admin-server-map-category = 지도 분류는 CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS 또는 WORLD여야 합니다.
admin-server-force-finish = force는 임무 수락에만 쓸 수 있습니다. 요청에서 force를 빼세요.
admin-server-quest-action = 임무 요청에는 accept 또는 finish 작업이 필요합니다.
admin-server-audit-kind = 심사 결과에는 닉네임 또는 서명 종류가 필요합니다.
admin-server-rename-reason = 이름 초기화에는 IP 블랙리스트, 임무 심사 또는 직접 사유가 필요합니다.
admin-server-bad-server-kind = { $kind }(이)라는 서버 종류가 없습니다. 종류는 { $kinds }입니다.
admin-server-export-format = 내보낸 파일의 형식은 { $format }이지만 이 서버는 형식 { $wanted }을(를) 읽습니다. 형식 { $wanted }을(를) 쓰는 서버에서 플레이어를 다시 내보내세요.
admin-server-bad-ip = { $ip }은(는) IP 주소가 아닙니다. 203.0.113.7 같은 IPv4 또는 IPv6 주소를 쓰세요.
admin-server-plugin-message-size = 플러그인 메시지는 채널 최대 { $channel }바이트, 페이로드 최대 { $payload }바이트입니다. 더 짧게 보내세요.
