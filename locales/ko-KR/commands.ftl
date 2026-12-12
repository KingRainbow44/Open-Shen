### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = 실행할 수 있는 명령어를 나열하거나 그중 하나를 설명합니다.
commands-target-summary = 이후 명령어에 쓸 대상을 기억하거나 잊습니다.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } 또는 { $last }
commands-list-and = { $rest } 및 { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = { $names }을(를) 입력하려고 하셨나요?
commands-type-help = help를 입력하면 명령어 목록을 볼 수 있습니다.
commands-usage = 사용법:
commands-expected-parameter = 이름 있는 매개변수
commands-and-more = { $shown } 외 { $more }개
commands-none = 없음
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = 이 응답의 나머지는 메시지 { $messages }개에서 잘렸습니다.

## Parse errors

commands-error-unclosed-quote = 여기서 시작하는 따옴표가 닫히지 않았습니다.
commands-error-unknown-command = "{ $name }"(이)라는 명령어가 없습니다.
commands-error-expected = { $expected }이(가) 필요하지만 "{ $got }"을(를) 받았습니다.
commands-error-expected-at-end = 줄 끝에 { $expected }이(가) 필요합니다.
commands-error-missing-target = 이 명령어에는 대상이 필요합니다. @s, uid 또는 닉네임을 입력하거나 target으로 기억시키세요.
commands-error-not-a-number = { $name }에는 정수가 필요하지만 "{ $got }"을(를) 받았습니다.
commands-error-not-a-float = { $name }에는 숫자가 필요하지만 "{ $got }"을(를) 받았습니다.
commands-error-not-a-duration = { $name }에는 { $examples } 같은 시간이 필요하지만 "{ $got }"을(를) 받았습니다.
commands-error-duration-too-long = "{ $got }"은(는) 허용된 { $max }초보다 깁니다.
commands-error-out-of-range = { $name }은(는) { $min }에서 { $max } 사이여야 하지만 { $got }을(를) 받았습니다.
commands-error-unknown-choice = "{ $got }"은(는) 올바른 { $name }이(가) 아닙니다.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }"은(는) 올바른 { $noun } ID가 아닙니다.
commands-error-no-such-id = ID가 { $id }인 { $noun }이(가) 없습니다.
commands-error-no-such-name = 이름이 "{ $name }"인 { $noun }이(가) 없습니다.
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }"에 해당하는 { $things }이(가) { $count }개 있습니다: { $candidates }. ID를 입력하세요.
commands-error-bad-selector = "{ $got }"은(는) 대상이 아닙니다. @s, @a, @w, @<uid>, uid 또는 닉네임을 입력하세요.
commands-error-self-needs-player = 플레이어만 @s를 대상으로 지정할 수 있습니다. 대신 uid나 닉네임을 입력하세요.
commands-error-unknown-uid = uid가 { $uid }인 알려진 플레이어가 없습니다. 그래도 대상으로 지정하려면 @{ $uid }로 쓰세요.
commands-error-ambiguous-target = "{ $word }"은(는) 대상으로도, 기억된 대상의 <{ $argument }>(으)로도 읽힙니다. 대상을 @<uid> 또는 @s로 쓰세요.
commands-error-target-past-unknown = 이 서버는 <{ $name }>을(를) 읽을 수 없어 이 줄에서 대상을 찾을 수 없습니다. target이나 요청의 대상으로 지정하고 이 줄에서는 빼세요.
commands-error-player-past-unknown = "{ $word }"은(는) 이 서버가 읽을 수 없는 <{ $name }> 뒤에 있어 대상이 될 수 없습니다. 플레이어가 아니라면 따옴표로 감싸고, 아니라면 빼고 target이나 요청의 대상으로 지정하세요.
commands-error-bad-uid = "{ $got }"은(는) 올바른 uid가 아닙니다.
commands-error-no-such-player = 이름이 "{ $name }"인 온라인 플레이어가 없습니다.
commands-error-ambiguous-player = "{ $name }"에 해당하는 온라인 플레이어가 { $count }명 있습니다: { $uids }. 대신 uid를 입력하세요.
commands-error-not-a-coordinate = { $axis }에는 120, ~, ~-5 같은 좌표가 필요하지만 "{ $got }"을(를) 받았습니다.
commands-error-short-position = 위치는 플레이어 한 명이나 좌표 세 개(x y z)이지만 좌표를 { $got }개 받았습니다.
commands-error-many-as-position = "{ $got }"은(는) 여러 플레이어를 가리키지만 위치는 한 명만 가리킵니다. @<uid>나 닉네임을 입력하세요.
commands-error-scene-after-player = 씬은 좌표 세 개(x y z) 뒤에만 올 수 있으므로 "{ $got }"은(는) 플레이어 뒤에 올 수 없습니다.
commands-error-too-long = { $name }의 길이가 { $chars }자로 한도 { $max }을(를) 넘습니다.
commands-error-too-few = { $name }에는 값이 최소 { $min }개 필요하지만 { $got }개를 받았습니다.
commands-error-incomplete = 명령어가 완전하지 않습니다.
commands-error-unexpected = 명령어가 "{ $got }" 앞에서 끝나야 합니다.
commands-error-unknown-parameter = "{ $got }"(이)라는 매개변수가 없습니다. 이 명령어가 받는 것은 { $params }입니다.
commands-error-parameter-shaped = "{ $got }"은(는) 이름 있는 매개변수로 읽힙니다. <{ $name }>(으)로 쓰려면 따옴표로 감싸세요.
commands-error-not-one-word = { $name }은(는) 한 단어로 읽을 수 없습니다.
commands-error-repeated-parameter = 매개변수 { $name }이(가) "{ $first }"와(과) "{ $second }"(으)로 두 번 주어졌습니다.
commands-error-no-such-page = { $page } 페이지가 없습니다. 마지막 페이지는 help { $pages }를 입력하세요.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = ~가 들어간 위치는 자신의 위치에서 시작하지만, 콘솔, CLI, 관리 API에는 위치가 없습니다. 위치를 X Y Z로 입력하세요.
commands-unresolved-unread = ~에 쓸 당신의 위치를 읽을 수 없습니다. 위치를 X Y Z로 입력하세요.
commands-unresolved-other-scene = ~가 들어간 위치는 현재 씬 { $current }에서 읽히므로 씬 { $scene }을(를) 지정할 수 없습니다. 씬을 빼거나 위치를 X Y Z로 입력하세요.
commands-unresolved-too-far = ~가 들어간 좌표가 좌표의 최댓값을 넘습니다.
commands-unresolved-other-world = 플레이어 { $uid }은(는) 당신의 월드에 없으므로 ~로 배치할 수 없습니다. tp @{ $uid } @s로 데려오세요.
commands-unresolved-offline = 플레이어 { $uid }은(는) 오프라인입니다. 이 명령어에는 온라인 플레이어가 필요합니다.

## A command reading an argument its own tree never gave it

commands-argument-missing = 명령어가 인수 { $name }을(를) 읽었지만 그 인수를 받은 적이 없습니다.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = 명령어가 인수 { $name }을(를) { $wanted }(으)로 읽었지만 그렇지 않습니다.
commands-argument-as-int = 정수
commands-argument-as-u32 = 0 이상의 정수
commands-argument-as-float = 숫자
commands-argument-as-id = ID
commands-argument-as-ids = ID 목록
commands-argument-as-text = 텍스트
commands-argument-as-words = 단어 목록
commands-argument-as-position = 위치
commands-argument-as-list = 목록

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min }~{ $max }
commands-hint-float = 숫자
commands-hint-duration-open = { $min }초 이상, 예: 90 또는 2h
commands-hint-duration = { $min }~{ $max }초, 예: 90 또는 1m30s
commands-hint-lookup = { $noun } 이름 또는 ID
commands-hint-player = @s, @a, @w, uid 또는 닉네임

## Help

commands-help-commands-page = 명령어 ({ $page }/{ $pages } 페이지)
commands-help-permissions-page = 권한 ({ $page }/{ $pages } 페이지)
commands-help-next-page = 다음 페이지는 help { $next }, 자세한 내용은 help <command>를 입력하세요.
commands-help-details = 자세한 내용은 help <command>를 입력하세요.
commands-help-aliases = 별칭: { $aliases }.
commands-help-showing = 경로 { $paths }개 중 { $shown }개를 표시합니다.
commands-help-narrow = 범위를 좁히려면 { $help } <subcommand>를 입력하세요.
commands-help-permission = 권한: { $node }
commands-help-parameter = 매개변수:
commands-help-targets-player = 온라인 또는 오프라인 플레이어를 대상으로 합니다.
commands-help-targets-online = 온라인 플레이어를 대상으로 합니다.

## Running a line

commands-denied = 이 명령어에 필요한 권한 { $node }이(가) 없습니다.
commands-no-command = { $name }(이)라는 명령어가 없습니다.
commands-target-set = 이제 명령어가 { $player }을(를) 대상으로 합니다.
commands-target-cleared = 이제 명령어가 기억된 플레이어를 대상으로 하지 않습니다.
commands-no-memory = 여기서는 대상을 기억하지 않습니다. 대신 각 줄에 @<uid>를 붙이세요.
commands-no-world = 운영자에게는 @w가 가리킬 월드가 없습니다. target으로 플레이어를 기억하면 @w는 그 플레이어의 월드를 가리킵니다.
commands-no-world-typed = 운영자에게는 @w가 가리킬 월드가 없습니다. 대신 이 줄에 @<uid>를 붙이세요.
commands-self-needs-player = 플레이어만 @s를 대상으로 지정할 수 있습니다. 대신 이 줄에 @<uid>를 붙이세요.
commands-needs-target = 이 명령어에는 대상이 필요합니다. 이 줄에 @<uid>를 붙이세요.
commands-needs-target-remember = 이 명령어에는 대상이 필요합니다. 이 줄에 @<uid>를 붙이거나 target으로 기억시키세요.
commands-nobody-online = 온라인 플레이어가 없습니다.
commands-ran = 명령어를 실행했습니다.
commands-failed = 명령어가 실패했습니다.

## A line run for several players

commands-fan-ran-all = 플레이어 { $total }명에게 명령어를 실행했습니다.
commands-fan-ran-some = 플레이어 { $total }명 중 { $ran }명에게 명령어를 실행했습니다.
commands-fan-failed-all = 플레이어 { $total }명 모두에게 명령어가 실패했습니다.
commands-fan-none-in-time = 제시간에 명령어를 확인한 플레이어가 없습니다.
commands-fan-late = 플레이어 { $uid }이(가) 제시간에 응답하지 않았습니다. 명령어가 그쪽에서 아직 끝날 수 있으니 다시 실행하기 전에 확인하세요.
commands-fan-unsent = 명령어가 플레이어 { $uid }에게 닿기 전에 시간이 초과되었습니다. 그 플레이어에게 다시 실행하세요.
commands-fan-player = 플레이어 { $uid }:
commands-fan-more = ...외 { $more }명.

## Permission changes

commands-account-set = 이제 계정 { $id }은(는) { $set }을(를) 가집니다.
commands-account-gap = 노드 { $node }은(는) 하위 명령어를 하나도 부여하지 않습니다. 그것만 부여하려면 { $grant }을(를) 추가하세요.
commands-account-replaced = 계정 { $count }개의 권한 세트를 교체했습니다.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] 심연 전역 스테이지
}
commands-noun-activity = { $count ->
   *[other] 이벤트
}
commands-noun-amusement-stage = { $count ->
   *[other] 놀이 스테이지
}
commands-noun-avatar = { $count ->
   *[other] 캐릭터
}
commands-noun-catchable-monster = { $count ->
   *[other] 마물
}
commands-noun-chess-map = { $count ->
   *[other] 기관 디펜스 맵
}
commands-noun-daily-task = { $count ->
   *[other] 일일 의뢰
}
commands-noun-drop-tag = { $count ->
   *[other] 드롭 태그
}
commands-noun-dungeon = { $count ->
   *[other] 비경
}
commands-noun-effigy2-level = { $count ->
   *[other] 환영 스테이지
}
commands-noun-effigy-challenge = { $count ->
   *[other] 환영 도전
}
commands-noun-expedition-path = { $count ->
   *[other] 탐사 파견 경로
}
commands-noun-explore-area = { $count ->
   *[other] 탐사 지역
}
commands-noun-fish-bait = { $count ->
   *[other] 미끼
}
commands-noun-fungus = { $count ->
   *[other] 버섯몬
}
commands-noun-fungus-cultivate = { $count ->
   *[other] 버섯몬 육성
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] 버섯몬 스토리 비경
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] 버섯몬 훈련 비경
}
commands-noun-gadget = { $count ->
   *[other] 장치
}
commands-noun-gallery = { $count ->
   *[other] 갤러리
}
commands-noun-gcg-card = { $count ->
   *[other] 카드
}
commands-noun-gcg-char = { $count ->
   *[other] 캐릭터 카드
}
commands-noun-gcg-guest = { $count ->
   *[other] 일곱 성인의 소환 손님
}
commands-noun-gcg-level = { $count ->
   *[other] 일곱 성인의 소환 스테이지
}
commands-noun-group = { $count ->
   *[other] 그룹
}
commands-noun-group-config = { $count ->
   *[other] 그룹 설정
}
commands-noun-group-link = { $count ->
   *[other] 그룹 링크
}
commands-noun-group-var = { $count ->
   *[other] 그룹 변수
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] 바람의 행방 맵
}
commands-noun-home-module = { $count ->
   *[other] 속세의 주전자 모듈
}
commands-noun-irodori-level = { $count ->
   *[other] 이로도리 축제 스테이지
}
commands-noun-irodori-theme = { $count ->
   *[other] 이로도리 축제 테마
}
commands-noun-item = { $count ->
   *[other] 아이템
}
commands-noun-level-tag = { $count ->
   *[other] 스테이지 태그
}
commands-noun-main-quest = { $count ->
   *[other] 메인 임무
}
commands-noun-monster = { $count ->
   *[other] 마물
}
commands-noun-monster-affix = { $count ->
   *[other] 마물 접사
}
commands-noun-mp-play = { $count ->
   *[other] 멀티플레이
}
commands-noun-open-state = { $count ->
   *[other] 개방 상태
}
commands-noun-point = { $count ->
   *[other] 포인트
}
commands-noun-product-card = { $count ->
   *[other] 공월 축복 상품
}
commands-noun-product-mcoin = { $count ->
   *[other] 창세의 결정 상품
}
commands-noun-quest = { $count ->
   *[other] 임무
}
commands-noun-rand-task = { $count ->
   *[other] 랜덤 임무
}
commands-noun-ranked-gallery = { $count ->
   *[other] 랭크전 갤러리
}
commands-noun-running-quest = { $count ->
   *[other] 임무
}
commands-noun-scene = { $count ->
   *[other] 씬
}
commands-noun-server-buff = { $count ->
   *[other] 서버 버프
}
commands-noun-slab-dungeon = { $count ->
   *[other] 석판 비경
}
commands-noun-spawnable-gadget = { $count ->
   *[other] 장치
}
commands-noun-suite = { $count ->
   *[other] 스위트
}
commands-noun-talk = { $count ->
   *[other] 대화
}
commands-noun-vintage-hunt = { $count ->
   *[other] 빈티지 헌트
}
commands-noun-unknown = { $count ->
   *[other] 값
}
