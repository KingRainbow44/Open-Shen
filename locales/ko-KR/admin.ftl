### Machine draft. Review it in Crowdin before trusting it.
### Most variables here arrive as text already written out, uids and counts too.
### Only the ones a message here already selects on (such as $avatars) can pick a plural.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = 이 게임에는 { $command }(이)라는 명령어가 없습니다.
admin-out-of-bounds = { $what }은(는) { $min }에서 { $max } 사이여야 합니다.
admin-bound-count = 개수
admin-bound-ahead = 앞쪽 거리
admin-bound-level = 레벨
admin-unknown-prop = { $prop }(이)라는 플레이어 속성이 없습니다.
admin-wrong-server = 이 작업은 게임 서버에서 실행되지 않습니다.
admin-spawn-failed = { $count }번 중 { $nth }번째 소환이 실패해 아무것도 남기지 않았습니다: { $error }.
admin-spawn-unknown-kind = 소환 종류 { $kind }을(를) 알 수 없습니다

admin-gave = 플레이어 { $uid }에게 아이템 { $item }을(를) { $count }개 지급했습니다.
admin-gave-capped = 플레이어 { $uid }에게 아이템 { $item }을(를) { $count }개 지급했습니다. 한도 때문에 { $cut }개는 지급하지 않았습니다.
admin-teleport-unreachable-home = 씬 { $scene }은(는) 플레이어 { $owner }의 속세의 주전자 안에 있어 순간이동으로 갈 수 없습니다.
admin-teleport-unreachable-world = 씬 { $scene }은(는) 플레이어 { $owner }의 월드 안에 있어 순간이동으로 갈 수 없습니다.
admin-teleport-guest-scene = 플레이어 { $uid }은(는) 플레이어 { $owner }의 월드에 게스트로 있어 순간이동은 씬 { $scene } 안에서만 가능합니다.
admin-teleported-born = 플레이어 { $uid }을(를) 씬 { $scene }의 시작 지점으로 순간이동시켰습니다.
admin-teleported = 플레이어 { $uid }을(를) 씬 { $scene }의 ({ $x }, { $y }, { $z })(으)로 순간이동시켰습니다.
admin-teleport-target-away = 플레이어 { $target }이(가) 오프라인이거나 다른 게임 서버에 있어 플레이어 { $uid }을(를) 그곳으로 순간이동시킬 수 없습니다.
admin-teleport-target-loading = 플레이어 { $target }이(가) 아직 씬을 불러오는 중이라 플레이어 { $uid }을(를) 그곳으로 순간이동시킬 수 없습니다. 잠시 후 다시 시도하세요.
admin-teleport-target-no-spot = 서버가 플레이어 { $target }의 위치를 읽을 수 없어 플레이어 { $uid }을(를) 그곳으로 순간이동시킬 수 없습니다.
admin-spawned-monster = 마물 { $id }을(를) { $count }마리 소환했습니다.
admin-spawned-gadget = 장치 { $id }을(를) { $count }개 소환했습니다.
admin-prop-set = 플레이어 { $uid }의 { $prop }을(를) { $value }(으)로 설정했습니다.
admin-godmode-on = 이제 플레이어 { $uid }의 캐릭터가 피해를 받지 않습니다.
admin-godmode-off = 플레이어 { $uid }의 캐릭터가 다시 피해를 받습니다.
admin-healed = 캐릭터 { $avatars }명을 치유했습니다.
admin-heal-revive-failed = 전투 불능 캐릭터를 부활시키지 못해 치유가 도중에 멈췄습니다. 자세한 내용은 서버 로그에 있습니다.
admin-map-unlocked = 포인트 { $points }개, 지역 { $areas }개, 지도 지역 { $map-areas }개를 해금했습니다.
admin-map-bad-category = 지도 분류는 all, waypoints, statues, domains 또는 world여야 합니다.
admin-product-bad-kind = 상품 종류는 mcoin, card 또는 battle-pass여야 합니다.
admin-product-battle-pass = 플레이어 { $uid }에게 유료 기행을 지급했습니다.
admin-product-mcoin = 플레이어 { $uid }에게 창세의 결정 상품 { $product }을(를) 지급했습니다.
admin-product-card = 플레이어 { $uid }에게 공월 축복 상품 { $product }을(를) 지급했습니다.
admin-product-no-shop = 이 게임은 상점 없이 빌드되어 상품을 지급하지 않습니다.
admin-world-failed = 월드에서 명령어가 실패했습니다
admin-quest-report-stopped = 임무 보고가 응답하기 전에 멈췄습니다

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = ID가 { $quest }인 임무가 없습니다.
admin-quest-unknown-main = ID가 { $main }인 메인 임무가 없습니다.
admin-quest-blocked = 메인 임무 { $main }은(는) 이 서버에서 시작할 수 없습니다({ $reasons }). 그래도 수락하려면 force를 붙이세요.
admin-quest-exists = 임무 { $quest }은(는) 이미 임무 목록에 있습니다.
admin-quest-not-live = 임무 { $quest }은(는) 진행 중이 아니라서 완료할 수 없습니다.
admin-quest-main-never-started = 메인 임무 { $main }은(는) 시작된 적이 없습니다.
admin-quest-main-ended = 메인 임무 { $main }은(는) 끝났습니다.
admin-quest-conds-not-met = 임무 { $quest }의 수락 조건이 충족되지 않았습니다.
admin-quest-start-rolled-back = 임무 { $quest }이(가) 시작하면서 롤백되었습니다. 씬에 들어갈 때 다시 시도합니다.
admin-quest-single-mode = 임무 { $quest }은(는) 다인 모드 밖에서만 진행됩니다. 다인 모드를 나간 뒤 다시 시도하세요.
admin-quest-main-done = 메인 임무 { $main }은(는) 이미 완료되었으며 반복되지 않습니다.
admin-quest-coop-point = 임무 { $quest }은(는) 현재 다인 지점 아래에 있지 않습니다.
admin-quest-not-rewind = 임무 { $quest }은(는) 되감기 단계가 아닙니다.
admin-quest-no-content = 임무 { $quest }에는 내용 { $index }이(가) 없습니다. 그 목록에는 { $len }개가 있습니다.
admin-quest-settled = 임무 { $quest }이(가) 시작하면서 스스로 { $state } 상태가 되었습니다.
admin-quest-block-no-steps = 단계가 없습니다
admin-quest-block-no-accept-data = 단계 { $quest }에 수락 데이터가 없습니다
admin-quest-block-no-finish-data = 단계 { $quest }에 완료 데이터가 없습니다
admin-quest-block-no-exhibition-data = 전시 { $id }에 데이터가 없습니다
admin-quest-block-unknown-type = 이 서버는 { $name }을(를) 읽을 수 없습니다
admin-quest-block-unsupported = 이 서버는 { $handler }을(를) 실행하지 않습니다
admin-quest-block-needs-plugin = { $handler }에는 { $plugin } 플러그인이 필요합니다
admin-quest-block-holds-player = 단계 { $quest }에 수락 데이터가 없고, 이전 단계가 잠근 것을 다시 풀지 않습니다
admin-quest-accepted = 임무 { $quest }을(를) 수락했습니다.
admin-quest-rewind-no-row = 임무 { $quest }은(는) 수락 행이 없는 되감기 단계라서 재접속이나 롤백 시 사라집니다.
admin-quest-rewind-conds-fail = 임무 { $quest }은(는) 수락 조건이 충족되지 않는 되감기 단계라서 재접속이나 롤백 시 사라집니다.
admin-quest-finished = 임무 { $quest }을(를) 완료했습니다.
admin-quest-not-running-fail = 임무 { $quest }은(는) 진행 중이 아니라서 실패 처리할 수 없습니다.
admin-quest-failed = 임무 { $quest }을(를) 실패 처리했습니다.
admin-quest-main-cleared = 메인 임무 { $main }을(를) 초기화했습니다.
admin-quest-main-finished = 메인 임무 { $main }을(를) 완료했습니다.
admin-quest-main-already-finished = 메인 임무 { $main }은(는) 이미 완료되었습니다.
admin-quest-main-not-finished = 한 단계가 수락이나 완료를 거부해 메인 임무 { $main }이(가) 완료되지 않았습니다.
admin-quest-main-ended-rollback = 메인 임무 { $main }은(는) 끝났으므로 quest clear로만 다시 시작할 수 있습니다.
admin-quest-main-rolled-back = 메인 임무 { $main }을(를) 롤백했습니다.
admin-quest-main-rolled-back-dropped = 메인 임무 { $main }을(를) 롤백한 뒤, 다시 수락된 단계가 없어 버렸습니다.
admin-quest-bad-action = 임무 작업은 accept, finish, fail, clear, finish-parent, rollback, var, global, state 또는 content여야 합니다.
admin-quest-bad-state = 임무 상태는 unstarted, running, finished 또는 failed여야 합니다.
admin-quest-not-running-state = 임무 { $quest }은(는) 진행 중이 아니라서 { $state }(으)로 설정할 수 없습니다.
admin-quest-state-set = 임무 { $quest }을(를) { $state }(으)로 설정했습니다.
admin-quest-bad-list = 내용 목록은 finish 또는 fail이어야 합니다.
admin-quest-negative-progress = 진행도는 0 이상이어야 하며 { $value }일 수 없습니다.
admin-quest-not-running-progress = 임무 { $quest }은(는) 진행 중이 아니라서 진행도를 설정할 수 없습니다.
admin-quest-no-list-content = 임무 { $quest }에는 { $list } 내용 { $index }이(가) 없습니다. { $list } 목록에는 { $len }개가 있습니다.
admin-quest-content-set = 임무 { $quest }의 { $list } 내용 { $index }을(를) { $progress }(으)로 설정했습니다.
admin-quest-no-var = 메인 임무 { $main }에는 임무 변수 { $index }이(가) 없습니다.
admin-quest-var-set = 메인 임무 { $main }의 임무 변수 { $index }을(를) { $value }(으)로 설정했습니다.
admin-quest-unknown-global = ID가 { $key }인 임무 전역 변수가 없습니다.
admin-quest-global-set = 임무 전역 변수 { $key }을(를) { $value }(으)로 설정했습니다.
