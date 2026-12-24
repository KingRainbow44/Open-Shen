### Machine draft. Review it in Crowdin before trusting it.
### Most variables here arrive as text already written out, uids and counts too.
### Only the ones a message here already selects on (such as $avatars) can pick a plural.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = 此游戏服没有名为 { $command } 的命令。
admin-out-of-bounds = { $what }必须在 { $min } 到 { $max } 之间。
admin-bound-count = 数量
admin-bound-ahead = 前方距离
admin-bound-level = 等级
admin-unknown-prop = 没有名为 { $prop } 的玩家属性。
admin-wrong-server = 此操作不在游戏服务器上运行。
admin-spawn-failed = 第 { $nth } 次生成（共 { $count } 次）失败，因此一个都未保留：{ $error }。
admin-spawn-unknown-kind = 未知的生成种类 { $kind }

admin-gave = 已向玩家 { $uid } 发放 { $count } 个道具 { $item }。
admin-gave-capped = 已向玩家 { $uid } 发放 { $count } 个道具 { $item }。另有 { $cut } 个因上限未能发放。
admin-teleport-unreachable-home = 场景 { $scene } 位于玩家 { $owner } 的尘歌壶中，传送无法到达。
admin-teleport-unreachable-world = 场景 { $scene } 位于玩家 { $owner } 的世界中，传送无法到达。
admin-teleport-guest-scene = 玩家 { $uid } 是玩家 { $owner } 世界中的访客，传送只能在场景 { $scene } 内移动。
admin-teleported-born = 已将玩家 { $uid } 传送到场景 { $scene } 的出生点。
admin-teleported = 已将玩家 { $uid } 传送到场景 { $scene } 中的 ({ $x }, { $y }, { $z })。
admin-teleport-target-away = 玩家 { $target } 已离线或位于另一台游戏服务器上，因此无法将玩家 { $uid } 传送到其身边。
admin-teleport-target-loading = 玩家 { $target } 仍在载入场景，因此暂时无法将玩家 { $uid } 传送到其身边。请稍后重试。
admin-teleport-target-no-spot = 服务器无法读取玩家 { $target } 的位置，因此无法将玩家 { $uid } 传送到其身边。
admin-spawned-monster = 已生成 { $count } 个魔物 { $id }。
admin-spawned-gadget = 已生成 { $count } 个物件 { $id }。
admin-prop-set = 已将玩家 { $uid } 的 { $prop } 设为 { $value }。
admin-godmode-on = 玩家 { $uid } 的角色现在不会受到伤害。
admin-godmode-off = 玩家 { $uid } 的角色会再次受到伤害。
admin-healed = 已治疗 { $avatars } 名角色。
admin-heal-revive-failed = 有一名倒下的角色无法复苏，因此治疗中途停止。详情见服务器日志。
admin-map-unlocked = 已解锁 { $points } 个点位、{ $areas } 个区域和 { $map-areas } 个地图区域。
admin-map-bad-category = 地图类别必须是 all、waypoints、statues、domains 或 world。
admin-product-bad-kind = 商品种类必须是 mcoin、card 或 battle-pass。
admin-product-battle-pass = 已向玩家 { $uid } 发放付费纪行。
admin-product-mcoin = 已向玩家 { $uid } 发放创世结晶商品 { $product }。
admin-product-card = 已向玩家 { $uid } 发放空月祝福商品 { $product }。
admin-product-no-shop = 此游戏服构建时未包含商城，因此不发放任何商品。
admin-world-failed = 命令在世界中失败
admin-quest-report-stopped = 任务报告在应答前就停止了

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = 没有 id 为 { $quest } 的任务。
admin-quest-unknown-main = 没有 id 为 { $main } 的主任务。
admin-quest-blocked = 主任务 { $main } 无法在此服务器上开始（{ $reasons }）。添加 force 可强制接取。
admin-quest-exists = 任务 { $quest } 已在任务列表中。
admin-quest-not-live = 任务 { $quest } 未在进行中，因此无法完成。
admin-quest-main-never-started = 主任务 { $main } 从未开始。
admin-quest-main-ended = 主任务 { $main } 已结束。
admin-quest-conds-not-met = 任务 { $quest } 的接取条件不满足。
admin-quest-start-rolled-back = 任务 { $quest } 在开始时回滚了；进入场景时会再次尝试。
admin-quest-single-mode = 任务 { $quest } 只能在联机之外进行。请退出联机后重试。
admin-quest-main-done = 主任务 { $main } 已完成，且不会重复。
admin-quest-coop-point = 任务 { $quest } 不在当前联机节点下。
admin-quest-not-rewind = 任务 { $quest } 不是回退步骤。
admin-quest-no-content = 任务 { $quest } 没有内容 { $index }；该列表共有 { $len } 项。
admin-quest-settled = 任务 { $quest } 在开始时自行变为了 { $state }。
admin-quest-block-no-steps = 它没有任何步骤
admin-quest-block-no-accept-data = 步骤 { $quest } 没有接取数据
admin-quest-block-no-finish-data = 步骤 { $quest } 没有完成数据
admin-quest-block-no-exhibition-data = 展示 { $id } 没有数据
admin-quest-block-unknown-type = 此服务器无法读取 { $name }
admin-quest-block-unsupported = 此服务器不运行 { $handler }
admin-quest-block-needs-plugin = { $handler } 需要 { $plugin } 插件
admin-quest-block-holds-player = 步骤 { $quest } 没有接取数据，而之前的步骤锁定的内容不会再解除
admin-quest-accepted = 已接取任务 { $quest }。
admin-quest-rewind-no-row = 任务 { $quest } 是没有接取数据行的回退步骤，因此重新登录或回滚会将其丢弃。
admin-quest-rewind-conds-fail = 任务 { $quest } 是接取条件不满足的回退步骤，因此重新登录或回滚会将其丢弃。
admin-quest-finished = 已完成任务 { $quest }。
admin-quest-not-running-fail = 任务 { $quest } 未在进行中，因此无法使其失败。
admin-quest-failed = 已使任务 { $quest } 失败。
admin-quest-main-cleared = 已清除主任务 { $main }。
admin-quest-main-finished = 已完成主任务 { $main }。
admin-quest-main-already-finished = 主任务 { $main } 早已完成。
admin-quest-main-not-finished = 主任务 { $main } 未能完成，因为某个步骤拒绝了接取或完成。
admin-quest-main-ended-rollback = 主任务 { $main } 已结束，因此只有 quest clear 能让它重新开始。
admin-quest-main-rolled-back = 已回滚主任务 { $main }。
admin-quest-main-rolled-back-dropped = 已回滚主任务 { $main }，随后将其丢弃，因为没有步骤再次被接取。
admin-quest-bad-action = 任务操作必须是 accept、finish、fail、clear、finish-parent、rollback、var、global、state 或 content。
admin-quest-bad-state = 任务状态必须是 unstarted、running、finished 或 failed。
admin-quest-not-running-state = 任务 { $quest } 未在进行中，因此无法设为 { $state }。
admin-quest-state-set = 已将任务 { $quest } 设为 { $state }。
admin-quest-bad-list = 内容列表必须是 finish 或 fail。
admin-quest-negative-progress = 进度必须为 0 或以上，而不是 { $value }。
admin-quest-not-running-progress = 任务 { $quest } 未在进行中，因此无法设置其进度。
admin-quest-no-list-content = 任务 { $quest } 没有 { $list } 内容 { $index }；其 { $list } 列表共有 { $len } 项。
admin-quest-content-set = 已将任务 { $quest } 的 { $list } 内容 { $index } 设为 { $progress }。
admin-quest-no-var = 主任务 { $main } 没有任务变量 { $index }。
admin-quest-var-set = 已将主任务 { $main } 的任务变量 { $index } 设为 { $value }。
admin-quest-unknown-global = 没有 id 为 { $key } 的任务全局变量。
admin-quest-global-set = 已将任务全局变量 { $key } 设为 { $value }。
