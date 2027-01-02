### Most variables here arrive as text already written out, uids and counts too.
### Only the ones a message here already selects on (such as $avatars) can pick a plural.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = This game has no command called { $command }.
admin-out-of-bounds = { $what } must be from { $min } to { $max }.
admin-bound-count = The count
admin-bound-ahead = The distance ahead
admin-bound-level = The level
admin-unknown-prop = No player property is called { $prop }.
admin-wrong-server = This op does not run on a game server.
admin-spawn-failed = Spawn { $nth } of { $count } failed, so none were kept: { $error }.
admin-spawn-unknown-kind = spawn kind { $kind } is unknown

admin-gave = Gave { $count } of item { $item } to player { $uid }.
admin-gave-capped = Gave { $count } of item { $item } to player { $uid }. A cap kept back { $cut } more.
admin-card-before-born = Player { $uid } has not chosen a Traveler yet. Give avatar cards once the opening has chosen one.
admin-weapon-not-weapon = Item { $item } is not a weapon, so it takes no level, ascension or refinement.
admin-weapon-bad-level = Weapon { $item } takes a level from 1 to { $top }.
admin-weapon-bad-ascension = Weapon { $item } cannot be at ascension { $ascension } and level { $level }.
admin-weapon-bad-rank = Weapon { $item } takes a refinement rank from 1 to { $top }.
admin-teleport-unreachable-home = Scene { $scene } is in the home of player { $owner }, which a teleport cannot reach.
admin-teleport-unreachable-world = Scene { $scene } is in the world of player { $owner }, which a teleport cannot reach.
admin-teleport-guest-scene = Player { $uid } is a guest in the world of player { $owner }, so a teleport can only move them within scene { $scene }.
admin-teleport-dungeon-scene = Scene { $scene } belongs to dungeon { $dungeons }, which a teleport does not start. Enter it with: dungeon @{ $uid } { $dungeons }
admin-teleport-dungeon-scene-shared = Scene { $scene } belongs to several dungeons, which a teleport does not start. Enter it with dungeon @{ $uid } and one of: { $dungeons }
admin-teleported-born = Teleported player { $uid } to the born point of scene { $scene }.
admin-teleported = Teleported player { $uid } to ({ $x }, { $y }, { $z }) in scene { $scene }.
admin-teleport-target-away = Player { $target } is offline or on another game server, so player { $uid } cannot be teleported to them.
admin-teleport-target-loading = Player { $target } is still loading into a scene, so player { $uid } cannot be teleported to them yet. Try again in a moment.
admin-teleport-target-in-dungeon = Player { $target } is inside dungeon { $dungeon }, which a teleport does not enter, so player { $uid } cannot be teleported to them.
admin-teleport-target-no-spot = Player { $target } has no position the server can read, so player { $uid } cannot be teleported to them.
admin-spawned-monster = Spawned { $count } of monster { $id }.
admin-spawned-gadget = Spawned { $count } of gadget { $id }.
admin-prop-set = Set { $prop } of player { $uid } to { $value }.
admin-godmode-on = The avatars of player { $uid } now take no damage.
admin-godmode-off = The avatars of player { $uid } take damage again.
admin-healed = Healed { $avatars ->
        [one] { $avatars } avatar
       *[other] { $avatars } avatars
    }.
admin-heal-revive-failed = A dead avatar could not be revived, so the heal stopped part way. The server log has the details.
admin-map-unlocked = Unlocked { $points ->
        [one] { $points } point
       *[other] { $points } points
    }, { $areas ->
        [one] { $areas } area
       *[other] { $areas } areas
    } and { $map-areas ->
        [one] { $map-areas } map area
       *[other] { $map-areas } map areas
    }.
admin-map-bad-category = The map category must be all, waypoints, statues, domains or world.
admin-product-bad-kind = The product kind must be mcoin, card or battle-pass.
admin-product-battle-pass = Granted the paid battle pass to player { $uid }.
admin-product-mcoin = Granted Genesis Crystal product { $product } to player { $uid }.
admin-product-card = Granted card product { $product } to player { $uid }.
admin-product-no-shop = This game is built without the shop, so it grants no products.
admin-world-failed = the command failed in the world
admin-quest-report-stopped = the quest report stopped before it answered

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = No quest has the id { $quest }.
admin-quest-unknown-main = No main quest has the id { $main }.
admin-quest-blocked = Main quest { $main } cannot start on this server ({ $reasons }). Add force to accept it anyway.
admin-quest-exists = Quest { $quest } is already in the quest log.
admin-quest-not-live = Quest { $quest } is not running, so it cannot be finished.
admin-quest-main-never-started = Main quest { $main } was never started.
admin-quest-main-ended = Main quest { $main } has ended.
admin-quest-conds-not-met = The accept conditions of quest { $quest } do not hold.
admin-quest-start-rolled-back = Quest { $quest } rolled back as it started; it is tried again on a scene entry.
admin-quest-single-mode = Quest { $quest } runs only outside co-op. Leave co-op and try again.
admin-quest-main-done = Main quest { $main } is already finished and does not repeat.
admin-quest-coop-point = Quest { $quest } is not under the current co-op point.
admin-quest-not-rewind = Quest { $quest } is not a rewind step.
admin-quest-no-content = Quest { $quest } has no content { $index }; that list holds { $len }.
admin-quest-settled = Quest { $quest } ended up { $state } on its own as it started.
admin-quest-block-no-steps = it has no steps
admin-quest-block-no-accept-data = step { $quest } has no accept data
admin-quest-block-no-finish-data = step { $quest } has no finish data
admin-quest-block-no-exhibition-data = exhibition { $id } has no data
admin-quest-block-unknown-type = this server cannot read { $name }
admin-quest-block-unsupported = this server does not run { $handler }
admin-quest-block-needs-plugin = { $handler } needs the { $plugin } plugin
admin-quest-block-holds-player = step { $quest } has no accept data, and the steps before it lock something they never give back
admin-quest-accepted = Accepted quest { $quest }.
admin-quest-rewind-no-row = Quest { $quest } is a rewind step with no accept row, so a relog or rollback drops it.
admin-quest-rewind-conds-fail = Quest { $quest } is a rewind step whose accept conditions fail, so a relog or rollback drops it.
admin-quest-finished = Finished quest { $quest }.
admin-quest-not-running-fail = Quest { $quest } is not running, so it cannot be failed.
admin-quest-failed = Failed quest { $quest }.
admin-quest-main-cleared = Cleared main quest { $main }.
admin-quest-main-finished = Finished main quest { $main }.
admin-quest-main-already-finished = Main quest { $main } was already finished.
admin-quest-main-not-finished = Main quest { $main } did not finish, because a step refused its accept or finish.
admin-quest-main-ended-rollback = Main quest { $main } has ended, so only quest clear restarts it.
admin-quest-main-rolled-back = Rolled back main quest { $main }.
admin-quest-main-rolled-back-dropped = Rolled back main quest { $main }, then dropped it, because no step accepted again.
admin-quest-bad-action = The quest action must be accept, finish, fail, clear, finish-parent, rollback, var, global, state or content.
admin-quest-bad-state = The quest state must be unstarted, running, finished or failed.
admin-quest-not-running-state = Quest { $quest } is not running, so it cannot be set to { $state }.
admin-quest-state-set = Set quest { $quest } to { $state }.
admin-quest-bad-list = The content list must be finish or fail.
admin-quest-negative-progress = The progress must be 0 or more, not { $value }.
admin-quest-not-running-progress = Quest { $quest } is not running, so its progress cannot be set.
admin-quest-no-list-content = Quest { $quest } has no { $list } content { $index }; its { $list } list holds { $len }.
admin-quest-content-set = Set { $list } content { $index } of quest { $quest } to { $progress }.
admin-quest-no-var = Main quest { $main } has no quest var { $index }.
admin-quest-var-set = Set quest var { $index } of main quest { $main } to { $value }.
admin-quest-unknown-global = No quest global var has the id { $key }.
admin-quest-global-set = Set quest global var { $key } to { $value }.
