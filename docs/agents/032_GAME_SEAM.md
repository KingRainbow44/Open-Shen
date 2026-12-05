# Human - Game Seam

"World / player / features"

"One entity, components from both sides"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"Official model"

"mlua, official split"

---

# Agent - Game Seam

## Scope

Builds `src/open-shen-game/src/seam/`: the eight crossing mechanisms of 001 section 5 made concrete
(event routes, intent executors, the shared components in use, bridge systems, the transaction
helper, fact caches, where script sits, and the read functions it installs), then the seven wide
crossings found in the official code (player scene state, avatar as creature, quest exec and cond,
ScriptLib, activity scene halves, dungeon entry, home) and four worked examples (equip, item use,
dungeon settle, chest with a cost).

Human decisions this plan follows, in the ledger's words: the crates split into world, player and
features in a strict DAG, the world side knows nothing of progression, the player side nothing of
scenes, leaf features depend on player only, and the game server joins them and owns packet
handlers; one entity carries components from both sides, with the shared vocabulary in a crate
below both; logic crates never see sessions, broker or database and push to an outbox and to event
and intent queues; the game drains to a fixpoint after each handler and flushes the outbox as one
ordered batch, and plans note client-visible orderings; the client reports hits and runs AI while
the server owns HP, fight props, buffs, ability state, energy and drops; Lua uses mlua with the
official split.

Left to other plans: the mechanisms' runtime (020_ECS_CORE, 030_GAME_RUNTIME); the logic on each
side, which this plan only calls (the world, player and feature plans named per crossing); the
`ScriptLib` bindings themselves (053_SCRIPT_LIB); login, co-op and console handlers (031, 033,
034).

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE, 030_GAME_RUNTIME: `Plugin`, `Registrar` (`on_event`,
  `on_intent`, `on_request`, `react`, `tick`, `has`), `Phase`, `Event`, `Intent`, `SignalQueue`,
  `emit`, `request`, `Outbox`, `Recipient`, `PlayerIndex`, `GuidIndex`, the seam components
  (`Avatar`, `ActiveTeam`, `Equipment`, `EquippedBy`, `EquipSummary`, `PropSources`,
  `GrantedTalents`, `GrantedAbilities`, `Stamina`, `PlayerLevel`, `WorldLevel`), `WorldRng`,
  `GameData`.
- 003_TYPES: `Retcode`, `LifeState`, `Vec3`, `SceneId`, `GroupId`, `DungeonId`, `DropId`,
  `RewardId`, `ItemCount`.
- 017_RESOURCES_TABLES: `drop::roll(pack: &ResourcePack, drop: DropId, count: u32,
  player_level: u32, below: &mut dyn FnMut(u32) -> u32) -> Vec<ItemCount>` (the official
  `DropUtils::processDropNode`) and `reward::items(pack, RewardId) -> Vec<ItemCount>`, called
  with `&data.0` from `GameData` and `&mut |n| rng.below(n)` over `WorldRng`.
- 039 world-scene: `ScenePresence`, `PlayerLocation`, `SavedPresence`, events `EnteredScene`,
  `LeftScene`, `LeftQuestSceneRange { uid, quest }`, `GameTimeChanged`, `GameHourPassed`,
  `SpeedKick { uid }`;
  `set_paused(world, uid, ClockState)`, `set_game_time`, `lock_game_time(world, TimeLock)`,
  `lock_weather(world, WeatherLock)`, `set_scene_tag(world, scene_id, SceneTagOp)` with
  `TagOp::{Add, Remove, Reload}`, `register_quest_scene_range`, `unregister_quest_scene_range`;
  the `SceneUnlockFacts` fact this plan writes.
- 040 world-scene AOI: the `ActiveParentQuests` fact this plan writes.
- 041 world-scene enter: `Entering`, `TransferDest`, `TransferReason`, `can_transfer`,
  `begin_transfer`, `can_change_equip`, `can_change_team`, `check_point_reach`,
  `announce_point_unlock`, `revive_destination(world, player, TeamDeath, unlocked)` with
  `TeamDeath { die_type, revivable_after_all_dead }`, events `TransPointUnlocked`,
  `SceneInitFinished { uid, scene_id }`, the
  `InfoHooks::team_avatar` hook this plan registers.
- 042, 043 world-combat: `recalc_fight_props` (react system), `item_targets(&World, Entity,
  Guid) -> CombatTargets`,
  `check_satiation(world, &[Entity])`, `heal(world, entity, HealAmount, HpReason) -> HpOutcome`,
  `change_stamina(world, player, delta, StaminaReason)`, `add_energy`, `revive`, `add_server_buff`,
  `del_server_buff`, `team_death(world, player) -> TeamDeath` (043), events `AvatarHpChanged`,
  `ElementReactionTriggered`, `AvatarDied`, `AllAvatarsDead`.
- 044, 045 world-ability: `sync_granted_abilities` (react system), intents `AddAbilityGroup`,
  `RemoveAbilityGroup`, `UseItemFromAbility`, the event `AbilityCookRequested { uid, avatar:
  AvatarId }` (045), and world-gadget's `WatcherProgressAdded { uid, watcher_id: u32 }` from
  045's `ServerFinishWatcherMixin`; 053 executes `AbilityLuaCall` and
  runs the gadget controller calls (053 `gadget.rs`).
- 046 world-group: `find_group(world, scene, GroupId)`, `refresh(world, group,
  RefreshRequest { suite: SuiteRef, .. })`, `register_dynamic_group`,
  `unregister_dynamic_group`, `create_pattern_group`, `remove_pattern_group`,
  `register_daily_task_groups`, `unregister_daily_task_groups`, `notify_lua(world, scene,
  GroupTarget, ScriptEvent)`, `member`; events `PlayerEnteredRegion`, `GroupTriggerFired`,
  `GroupMonstersCleared`, `GroupsReplaced`. 046 runs trigger bodies itself on its `ScriptVm`.
- 047 world-group challenges: event `ChallengeFinished`.
- 048 world-gadget: `interact::plan(&World, Entity, EntityId, InteractOp) -> Result<InteractPlan,
  Retcode>` (`InteractCost`, `InteractReward` with `Drop { drop, count, owner_items: ItemLimit }`,
  `InteractEffect`), `interact::apply`, `Chest { kind: ChestKind, .. }`,
  `trifle::{split_drops(pack, items, max_split_count) -> Vec<Landed>, bag_items, landing,
  drop_origin, spawn_world_drops, DropConfig, Trifle}`, `spawn_at_avatar`, `set_state`,
  `respawn_weapon_gadget` (react system),
  events `ChestOpened`, `Gathered`, `GadgetStateChanged`, `GadgetDied`, `WorktopSelected`,
  `GadgetInteracted`.
- 049 world-gadget monsters: events `MonsterDied`, `MonsterHpDropped`, `MonsterCaptured`,
  `BossKilledByHate`; `rescale_monsters(world)`.
- 050 world-dungeon: `EnterPlan`, `check_enter`, `enter`, `quit(world, player, QuitReason)`,
  `entry::dungeons_at`, `relax_time`, `statue::{plan, apply, StatuePlan}`, `tower::{enter_level,
  surrender, add_buff, outcome, TowerLevelPlan}`, events `DungeonStarted`, `DungeonSettled {
  scene, dungeon_id, result: SettleResult, players }`, `DungeonStatueClaimed`,
  `TowerEnterFailed { uid, attempt, live }`, `CandidateTeamStarted { host }` (after
  every successful `DungeonCandidateTeamInviteReq`).
- 051 world-play: events `GalleryStarted`, `GallerySettled { scene, gallery, gallery_id, uid,
  result }`.
- 052 world-home and 075 feature-home: `HomeLevel { level, exp }`, `add_home_exp(world, exp,
  reason) -> LevelChange`, the limited shop's `shop::{check_refresh, check_open, goods_list,
  check_buy, apply_buy, BuyPlan}` (052 owns the stock), events
  `HomeLevelChanged { owner, level, exp }`, `HomeShopRefreshed { owner, refresh, djinn }`,
  `HomeVisitorKicked`, `HomeArrangementChanged`, `HomeComfortChanged`
  (052); 075's `snapshot::{on_arrangement, on_comfort, on_level, ArrangementFacts}`,
  `shop::{on_refreshed, LimitedShopInfo}`, intents `AddHomeExp {
  owner, exp, reason }` and `BlueprintCall`.
- 033_GAME_COOP_TRANSFER: events `PlayerJoinedWorld`, `PlayerLeftWorld`.
- 054 to 057 player-core: `PlayerEvent { uid, kind: PlayerEventKind }`; shared intents
  `TransferPlayer { uid, dest: TransferDest, reason: TransferReason }` (054's own enums),
  `HealAvatar`, `AddAvatarEnergy`, `ReviveAvatar`, `AddServerBuff`, `DelServerBuff`, 054's
  `SubmitAudit { uid, kind, content, auto_pass_at }`, `basic::audit::BornAudit { uid, nickname }`
  and their `[game.audit]` keys (`url`, `timeout_ms`, `language`); `equip::{check_wear, wear, WearPlan}`, `item::{check_use, consume,
  check_cost(&World, Entity, &Cost, ActionReason), pay, grant(world, player, &items, ActionReason)
  -> GrantReport, check_grant, check_loose, grant_or_mail, grant_with_stack_limit, CostToken,
  ItemEffect, UsePlan}` (055's official bag checks, one per call site), `avatar::{check_upgrade,
  upgrade, upgrade_in_order}`, `team::{check_setup, set_team, check_switch, switch_current, check_choose}`,
  `scene_progress::{is_point_unlocked, record_point}`, `dungeon_records::{check_enter,
  settle(world, player, dungeon_id, outcome, mode), is_weekly_boss_chest(&WeeklyBossRules,
  Option<DungeonId>, SceneId, GroupId), weekly_boss_cost(&World, Entity, &WeeklyBossRules, u32)
  -> WeeklyBossCost, count_weekly_discount, WeeklyBossRules}`, `team::notify_counters`, `UseTargets`, events `SceneLocked`, `SceneUnlocked`,
  `ForceChanged` (057), facts `WorldFacts`, `FieldAvatars`.
- 058, 059 player-quest: `is_quest_finished(&World, Entity, QuestId) -> bool` (058, for the
  limited shop's goods condition), `QuestFacts` (with `activity_conds`, `activity_open`,
  `activity_ended`, `city_levels`, `reputation_requests`, `aranara_states`,
  `game_minutes`) and `QuestStateChanged` (058), `QuestTrigger`,
  `trigger(&mut World, Entity, QuestTrigger)`, and 059's intents in `player_quest::intent`
  (`RefreshGroupSuite { uid, scene_id, group_id, suite: QuestSuite }`, `NotifyGroupLua { uid,
  scene_id, group_id, event: QuestLuaEvent }` and the rest listed under mechanism 2).
- 060 player-quest tasks: `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups`,
  `SetGadgetState`.
- 061 player-watcher: `add_raw(world, player, u32, delta)` (the ability mixin's bare row id),
  `report(world, player, WatcherTriggerType, param, delta)`.
- 067 feature-achievement: `record(world, player, CodexInput::MonsterKilled { .. })`.
- 068 feature-craft: `cook::ability_cook(world, player, AbilityCook { avatar }) ->
  Result<Vec<ItemCount>, Retcode>`.
- 062 feature-activity: `on_play_settled(world, player, &PlaySettle)`, `set_cond_state(world,
  player, ActivityCondId, CondActive)`, events
  `ActivityStarted`, `ActivitySettled`, `ActivityCondChanged`; 070 feature-tower:
  `on_dungeon_settled(world, player, &TowerSettle)`, `on_enter_failed`, intents
  `SelectTowerBuff`, `SurrenderTowerLevel`, `progress::enter_level` (the `TowerEnterLevelReq`
  checks, returning the Rsp and the `EnterTowerLevel` to run).
- Leaf features (each route `#[cfg]`-gated on its feature): 066 `blacklist(world, player)`; 069
  `on_group_signal(world, owner, GroupSignal)`, `explore::add_points`, hunting, routine and
  blossom feeds, `aranara::set_state(world, player, id, state)`, events `CityLevelChanged`,
  `ReputationRequestChanged`, `AranaraStateChanged`; 071 `match_state::{on_member_joined,
  on_member_left, on_team_started}`, `MatchFacts`, `on_match_reply`, `on_match_event`,
  `MatchPlayer` (with `name_card_id`, `signature`, `head_avatar_id`, `head_costume_id`), intents
  `StartMatch`, `CancelMatch`, `ConfirmMatch { reply: MatchReply }`, `ReportMatchMember { host,
  uid, joined }`, `SyncMatchUnit { uid, players }`, `StartMatchedPlay`, `RunDraftExec`, and 033's
  `SetWorldMpMode { host }`, `PreApproveGuests`, `JoinHostWorld`;
  072 `on_gather_collected(world, player, group, config)`; 063 intent `IssueAuthkey`,
  `history::on_authkey_issued`; 074 intent `LeaveDungeon`, event
  `GcgExpOverflowed { uid }`, `BusinessType`, `check_can_match(world, player, match_id, now)`,
  `duel::on_match_formed(world, uid, duel)`, `on_match_refused(progress, punish, match_id, now)`.
- 036_MULTI_SERVICES: `ServerCalls`, through which the broker-backed executors run, addressing
  each multi call with its `PartitionMap` (partition 0 for 037's `mp` and `match`); the calendar
  glue (`multi/calendar.rs`), split by multi's `CalendarKind` codes (`GachaBanner = 2` as a
  test-pinned constant; `Activity` and `BattlePassSeason` added with 062 and 064). 037: `MatchPlayerInfo` (fields 6 to
  9: `name_card_id`, `signature`, `head_avatar_id`, `head_costume_id`), `RemoveReason::{Refused,
  ConfirmTimeout}`. 062 `feature_activity::apply_calendar`, 063
  `feature_gacha::apply_banner_windows`, 064 `feature_shop::apply_battle_pass_windows`.
- 030_GAME_RUNTIME: `RuntimeEnv::http`, the process `reqwest::Client` (`reqwest` 0.13.5, the
  workspace version 023 pins, rustls and `json`) for the audit callout; `WorldDirectory::get`
  for a home world, 031's `PlayerLocator::world_of` for an owner elsewhere.

## Design

### Module layout

```
src/open-shen-game/src/seam/
  mod.rs        PLUGIN, register order
  routes.rs     cross-seam event subscriptions (mechanism 1), leaf rows `#[cfg]`-gated
  intents.rs    intent executors (mechanism 2), leaf rows `#[cfg]`-gated
  audit.rs      the moderation callout: AuditCallout, the audit body, submit, born_action
  bridges.rs    bridge systems (mechanism 4)
  txn.rs        transact, Rejected (mechanism 5)
  facts.rs      fact cache writers (mechanism 6)
  monster_drop.rs  death and HP drop routes: roll with 017, spawn with 048
  tree.rs       HitTreeNotify: player-core's hit rules, the tree drop with monster_drop's roll
  scene.rs      crossing: player scene state, map_dest, map_reason, the teleport handlers
  avatar.rs     crossing: avatar as creature, team handlers, AvatarUpgradeReq, the info hooks
  revive.rs     AvatarDieAnimationEndReq, WorldPlayerReviveReq, the die invincible route
  quest.rs      crossing: quest exec, cond, content
  activity.rs   crossing: activity scene halves
  dungeon_entry.rs  crossing: DungeonEntryInfoReq, GetDailyDungeonEntryInfoReq, tower intents
  equip.rs      WearEquipReq, TakeoffEquipReq
  item.rs       WeaponUpgradeReq, CalcWeaponUpgradeReturnItemsReq, WeaponPromoteReq,
                ReliquaryUpgradeReq, SetEquipLockStateReq, UseItemReq
  dungeon.rs    PlayerEnterDungeonReq, EnterDungeon, dungeon settle
  interact.rs   GadgetInteractReq with a cost
  home.rs       crossing: home exp and level, HomeBasicInfoNotify, the limited shop handlers
  widget.rs     the widget use requests and the ApplyWidgetEffect executor (072's design)
```

Mechanism 3 (shared components) is 020's `seam.rs`; mechanism 7 (script) is the script crates
(`open-shen-script` and its binding crates, 053); mechanism 8 (reads) is each consumer's install
in its crossing file (`quest.rs` installs 058's `WorldReads`).
Nothing here defines a component. `bridges.rs` exists only once a bridge does (mechanism 4).

### The seam plugin

```rust
pub const PLUGIN: Plugin = Plugin { name: "game-seam", build };

fn build(r: &mut Registrar) {
    scene::register(r);
    avatar::register(r);
    equip::register(r);
    item::register(r);
    interact::register(r);
    monster_drop::register(r);
    #[cfg(feature = "player-quest")]
    if r.has(open_shen_player_quest::PLUGIN.name) { quest::register(r); }
    #[cfg(feature = "world-dungeon")]
    if r.has(open_shen_world_dungeon::PLUGIN.name) { dungeon::register(r); }
    #[cfg(all(feature = "feature-activity", feature = "world-play"))]
    if r.has(open_shen_feature_activity::PLUGIN.name) && r.has(open_shen_world_play::PLUGIN.name) {
        activity::register(r);
    }
}
```

Each crossing module is `#[cfg]`-gated on the Cargo features of the crates it joins (022), so a
build without them does not name their types. The runtime `has` check, against the plugin's own
`PLUGIN.name` constant, covers a plugin compiled in but left out with `GameBuilder::without`. The
builder adds `game-seam` after every logic plugin, so `has` sees them all and seam subscribers
run after same-side subscribers (020 registration order). A crossing whose plugins are absent is
skipped silently (agent; no `debug!` listing). Only the game crate may name both a world type and a
player or feature type; every function below lives here for that reason.

The plugin also registers the `InfoHooks::team_avatar` hook 041 asks for: it fills
`SceneTeamAvatar.avatar_info` from player-core's avatar data (056), which world-scene cannot read.

### Mechanism 1: event routes (`routes.rs`)

An event type lives in the crate that publishes it. A same-side or higher-side crate that depends
on the publisher subscribes in its own plugin; a crossing goes through a seam route here, which
translates the event into a call on the other side. Within one event, seam subscribers register in
this order (agent): fact writers, then quest triggers, then watcher, then leaf features, so
conditions read fresh facts.

Each item: event and publisher, then the seam subscribers in order. This list is complete: an
event that crosses and is not here is a defect, and a new one is added here with its reason.

- `EnteredScene { uid, scene_id, kind, owner_uid }` (world-scene): `facts::scene_entered`,
  `facts::refresh` (`WorldFacts`, `FieldAvatars`), `facts::match_facts` (`in_dungeon`), quest
  `EnterScene` trigger, watcher.
- `LeftScene { uid, scene_id }` (world-scene): `facts::scene_left`, `facts::refresh`, quest
  `LeaveScene` trigger.
- `SceneTeamChanged { uid }` (041): `facts::refresh` (`FieldAvatars`).
- `TransPointUnlocked { uid, scene_id, point_id }` (world-scene, 041): player-core
  `scene_progress::record_point`, quest `UnlockTransPoint` trigger.
- `SceneInitFinished { uid, scene_id }` (041): `facts::refresh` (`FieldAvatars`; a same-scene
  entry raises no `EnteredScene`, yet `join_scene` may shrink the field), then player-core
  `team::notify_counters(world, player)` (057), so its counter notifies precede
  `SceneInitFinishRsp`.
- `LeftQuestSceneRange { uid, quest }` (039): quest `LEAVE_SCENE_RANGE` content (059).
- `SpeedKick { uid }` (039, only with `[game.world.speed_check] kick = true`): `defer` (030)
  into 031's `leave_world` with `LeaveReason::Kick(CloseReason::CheckMoveSpeed)` (13), as the
  official `disconnectSession(13)` after a speed check, with no reconnect hold (agent: a held
  entity keeps world-scene's private `SpeedKicked` mark, so a reconnect inside the grace would
  never be kicked again).
- `WorldFullKick { uid }` (039, a player spawned while all four peers are held): `defer` (030)
  into 031's `leave_world` with `LeaveReason::Kick(CloseReason::ServerKick)` (agent: the plain
  server kick, since a full world has no reconnect to hold for).
- `GameTimeChanged { owner, minutes }`, `GameHourPassed { owner, hour }` (039): `QuestFacts.
  game_minutes` writer for every player of the world. As built (059 slice A): a
  `QuestTrigger::GameTime { minutes }` to the owner, the clock read through `WorldReads`
  (mechanism 8), no `QuestFacts`.
- `PlayerEnteredRegion { uid, scene_id, group_id, region_config_id, movement: RegionMove }`
  (world-group, 046): `facts::region`, quest `EnterRegion` or `LeaveRegion` trigger.
- `GroupTriggerFired { owner, uid, scene_id, group_id, trigger_config_id, trigger_name }`
  (world-group): quest content `TRIGGER_FIRE`; 069 `on_group_signal(world, owner,
  GroupSignal::TriggerFired { .. })` when the group is in the owner's `RegisteredGroups`.
- `GroupMonstersCleared { scene_id, group_id, uid }` (world-group): quest `CLEAR_GROUP_MONSTER`;
  069 `on_group_signal(.., GroupSignal::MonstersCleared { .. })` for a registered group.
- `GroupsReplaced { scene_id, new, old }` (world-group): quest, watcher.
- `ChallengeFinished { scene_id, group_id, index, challenge_id, result, .. }` (world-group, 047):
  quest, watcher.
- `MonsterDied { scene, pos, killer, monster_id, group_id, config_id, drop, drop_tag, owners,
  kind }` (world-gadget, 049): `monster_drop::on_monster_died`, quest `KillMonster` trigger,
  watcher, 069 hunting (the bounty monster) and routine (a kill in a routine group). No codex
  row: the codex counts kills from `BossKilledByHate` only.
- `MonsterHpDropped { origin, monster_id, drop, owners }` (049):
  `monster_drop::on_monster_hp_dropped`, once per owner at that owner's level.
- `MonsterCaptured { uid, monster_id }` (049): quest, watcher.
- `BossKilledByHate { monster_id, group_id, uids }` (049): player-core boss reward qualification
  (M3+); 067 `record(world, player, CodexInput::MonsterKilled { monster_id })` for every uid in
  `uids`, each on that player's entity (official `PlayerCodexComp::onMonsterBeKilledByHateList`),
  so a killer on the hate list counts once; `seam/achievement.rs`, with feature-achievement.
- `GadgetDied { scene, entity_id, pos, rot, killer, gadget_id, group_id, config_id, owners,
  drop }` (048): `monster_drop::on_gadget_died` when `drop` is set, once per owner at that
  owner's `PlayerLevel` with a count of 1 under `GADGET_DIE`; quest `DESTROY_GADGET`.
- `ChestOpened { uid, gadget_id, chest_kind, group_id, config_id }` (048): quest `OpenChest`
  trigger, watcher, 069 blossom (`ChestKind::Blossom`) and `explore::add_points`.
- `Gathered { uid, gadget, gadget_id, group_id, config_id, item }` (048): quest content,
  watcher, 069 routine and `explore::add_points`, and 072 `on_gather_collected(world, player,
  group_id, config_id)`, all taken from the event (0 outside a group).
- `WorktopSelected { uid, gadget_id, group_id, config_id,
  option }`, `GadgetInteracted { uid, gadget_id, group_id, config_id, kind }`,
  `GadgetStateChanged { gadget_id, group_id, config_id, old, new }` (048): quest content and
  watcher.
- `AvatarHpChanged { avatar, uid, cur_hp, max_hp }` (042): watcher.
- `ElementReactionTriggered { target, source, reaction, source_uid }` (043): quest, watcher.
- `AvatarDied { uid, avatar, die_type, scene, killer }` (043): watcher, as `AvatarKilled` with
  the killer's top owner's creature describe id when that owner is a monster (official
  `Avatar::onDie`); `AllAvatarsDead` stays on the world side (050, 051).
- `WatcherProgressAdded { uid, watcher_id: u32 }` (world-gadget, 045's mixin): player-watcher
  `add_raw(world, player, watcher_id, 1)` (061), since the mixin names a bare row id and official
  `tryAddWatcherProgress` adds one step (`seam/watcher.rs`).
- `VehicleExited { uid, vehicle_type, seated_s }` (048): not an event but a `VehicleExitHooks`
  hook the seam installs at init, run inside `exit`, so a rider leaving the world feeds 061's
  `VEHICLE_DURATION` before its save (`seam/watcher.rs`; official notifies `ExitVehicleEvent`
  inline).
- `AbilityCookRequested { uid, avatar }` (045): not routed. 068's `AvatarEscoffierSkillCookReq`
  handler is the one caller of `cook::ability_cook`, so one hold cannot cook twice (068 Open
  question 4, taken as an assumption).
- `DungeonStarted { scene, dungeon_id, players }` (050): quest, watcher.
- `DungeonSettled` (050): `dungeon::on_settled` (worked example below).
- `DungeonStatueClaimed { uid, dungeon_id }` (050): no route; official counts the weekly boss
  discount in `BossChestComp` (048 calls `count_weekly_discount`), never on a statue claim.
- `CandidateTeamStarted { host }` (050, after a successful `DungeonCandidateTeamInviteReq`): 071
  `match_state::on_team_started(world, host)`, which interrupts a host still matching.
- `TowerEnterFailed { uid, attempt, live }` (050): feature-tower's `on_enter_failed` (070), which
  returns that attempt to the `live` one, else to `TeamsChosen`; the tower team lock comes off
  only when nothing is live and the player is in no dungeon.
- `DungeonLeft` (050): the tower team lock the seam put on comes off.
- `GallerySettled { scene, gallery, gallery_id, uid, result }` (world-play, 051):
  `feature_activity::on_play_settled` with a `PlaySettle` built here (crossing 5).
- `HomeLevelChanged { owner, level, exp }` (052, in the home world): the owner's player side,
  075 `snapshot::on_level(world, owner, level, exp)`, through `PlayerLocator::world_of(owner)` and
  `WorldHandle::run` from a `defer` when the owner is in another world; an owner not online here
  is skipped at `debug!` (only the owner's own furniture make raises home exp).
- `HomeShopRefreshed { owner, refresh, djinn: Vec<(u32, DjinnSpot)> }` (052): 075
  `shop::on_refreshed(world, owner, refresh, djinn)`, each `(module_id, DjinnSpot { scene_id,
  block, index })` copied into 075's `shop::DjinnSpot { module, scene, block, index }`, reaching
  the owner the same way.
- `HomeVisitorKicked` (052): 033's transfer out of the home.
- `PlayerPhase::Leaving` in a home world, for its owner (`home_world::owner_leaving_home`): 052
  `marks::current_mark_points` (empty before a first module) into 075
  `snapshot::on_owner_left`, which keeps and sends it (official `Home::onOwnerPlayerLeave`). A
  hook, not a `HomeOwnerLeft` handler, since extraction drops the player before events run. The
  login burst outside a home sends 075 `snapshot::mark_points` before `HomeBasicInfoNotify`.
- `HomeArrangementChanged` (052): 075 `snapshot::on_arrangement(world, owner, ArrangementFacts)`,
  the facts copied out field by field (`placed_avatars`, `suites_with_avatar`,
  `unlocked_blocks`), so 075 never names 052's type. `HomeComfortChanged { owner, modules }`
  (052): `snapshot::on_comfort(world, owner, module, comfort)` for the current realm's entry.
- `WorldSceneListSent { owner, list }` (039, from a big world): `home::scene_list_sent` sends the
  list to every player in the owner's loaded home through `in_home`, skipped quietly when none is
  loaded (official `broadcastPlayerWorldSceneInfoListNotify`'s `getMyHomeWorld` step). Each list
  is stamped in send order and the home drops one older than the last it sent, since each crosses
  on its own spawned task.
- `PlayerJoinedWorld`, `PlayerLeftWorld` (033): `facts::refresh` (`WorldFacts.players`),
  `facts::match_facts` (071's `MatchFacts`: `world_host`, `world_members`), then 071 `match_state::on_member_joined(world, host, uid)` and
  `on_member_left(world, host, uid)`. A separate route in `seam/routes.rs`, registered only with
  the world-gadget plugin, calls its `rescale_monsters` (049) on both.
- `CityLevelChanged`, `ReputationRequestChanged`, `AranaraStateChanged` (069): the `QuestFacts`
  writers of `city_levels`, `reputation_requests` and `aranara_states`.
- `ActivitySettled` (062): `QuestTrigger::ActivityEnded`, which re-checks the `ACTIVITY_END`
  accepts (official `refreshActivity`; built in `seam/activity.rs`). `ActivityCondChanged` and
  `ActivityStarted` get no quest route, as official quests hear neither: the activity conds read
  062's records and calendar through `WorldReads` (mechanism 8) instead of `QuestFacts`.
- `GcgExpOverflowed { uid }` (074): `QuestTrigger::GcgExpOverflow`, which re-checks the
  `GCG_EXP_OVERFLOW` accepts; the cond reads 074's `exp_overflow` through
  `WorldReads::gcg_exp_overflow` (built in `seam/quest.rs` as `register_gcg`).
- `SceneLocked`, `SceneUnlocked`, `ForceChanged { scene_id, force_id, state }` (057):
  `facts::scene_unlocks`, the only writer of 039's `SceneUnlockFacts` on the owner's player
  entity; 039 then sends `PlayerWorldSceneInfoListNotify` and `SceneForceUnlockNotify`.
- `QuestStateChanged { uid, quest_id, state }` (player-quest, 058): `facts::active_parent_quests`,
  world-group `notify_lua` with `QUEST_START` or `QUEST_FINISH` and quest-gated suite refresh,
  player-watcher `feed` (finished only, `QuestFinished`), world-dungeon `pass_input` (050,
  `seam/dungeon.rs`; finished only, `PassInput::QuestFinished` into the player's own dungeon).
- `ParentQuestStateChanged { uid, main_id, state }` (player-quest): player-watcher `feed`
  (finished only, `ParentQuestFinished`).
- `PlayerEvent { uid, kind: PlayerEventKind::PauseChanged { state } }` (player-core, 054):
  `world_scene::set_paused(world, uid, state)` (039). Game time of day is world-scene's own (039);
  no player event carries it.
- `PlayerEvent { uid, kind: PlayerEventKind::StaminaLimitChanged { limit } }` (054):
  world-combat's stamina limit (042), which caps the shared `Stamina` it drains.
- `PlayerEvent` with `ActiveTeamChanged` or `CurrentAvatarChanged` (057): not routed;
  `FieldAvatars` follows the scene team's own `SceneTeamChanged`, which fires after the field
  follows `ActiveTeam`.

A route resolves `uid` through `PlayerIndex`; an absent player (left this world) skips the route at
`trace!`. Translators are plain functions, one per row, so each is testable alone:

```rust
fn monster_died_to_quest(world: &mut World, event: &MonsterDied);
pub(crate) fn kill_trigger(event: &MonsterDied) -> Option<QuestTrigger>;   // pure, tested
```

The death and HP drop routes (`monster_drop.rs`) roll with 017 and spawn with 048. As the official
`Entity::dropItemsForPlayers`, each drop is rolled once per owner at that owner's `PlayerLevel`
(official `processDropNode` reads the receiving player's level):

```rust
/// Official `findDropIdCountByFallbackDropIdOrDropTag`: `drop_id` once, else the tag's level row.
fn script_drop(data: &ResourcePack, drop: Option<DropId>, drop_tag: Option<&str>, level: u32)
    -> Option<(DropId, u32)>;   // pure, tested
/// Per owner: `drop::roll(&data, drop, count, level, ..)`, 048's `split_drops`, 055's
/// `check_loose` on the bag-checked lines, `grant` of `bag_items`, `spawn_world_drops` of the rest.
fn drop_for(world: &mut World, origin: &DropOrigin, drop: DropId, count: u32, level: u32);
```

`count` is the source's: a `MonsterDied` with a `drop` passes 1, one resolved from its `drop_tag`
passes the monster drop row's `dropCount` (the row for the tag at the monster's `level`, 018's
`Server/MonsterDropTag`), and the excel `kill_drop_id` follows with 1, under `MONSTER_DIE`. A
`GadgetDied` passes its `drop` with 1 (official `Gadget::dropDie`; the script's `drop_count`
plays no part) under `GADGET_DIE`. An HP drop (049's `MonsterHpDropped`) passes 1 (the
official caller passes 1) under its origin's `MONSTER_CHANGE_HP`. World drops are world pickups:
a refused `check_loose` drops that owner's roll with the full-bag notice 055 sends (`is_drop`),
and the other owners still get theirs. Chests and gathering roll in the interaction transaction instead
(worked example below).

### Mechanism 2: intent executors (`intents.rs`)

An intent lives in the lowest crate that pushes it (human): requests several player-side crates
share (`TransferPlayer`, `HealAvatar`) live in `player_core::intent`; quest-only ones in
`player_quest::intent` (059); activity-only ones in feature-activity. None lives in
`open-shen-ecs`, whose shared vocabulary 001 keeps small. Exactly one executor each,
registered here. This list is complete in the same sense as the route list.

Each item: intent, who pushes it, what the executor calls.

- `TransferPlayer { uid, dest, reason }` (054): player-core, quest, features; `map_dest` and
  `map_reason` (crossing 1), then `enter::begin_transfer`.
- `RefreshGroupSuite { uid, scene_id, group_id, suite }` (059): quest and feature-exploration;
  the group's scene check and `find_or_load_group`, then the suite refresh. Quest draws a
  `REFRESH_GROUP_SUITE_RANDOM` suite itself, so the intent always names one suite.
- `RefreshGroupMonster`, `RegisterDynamicGroup`, `UnregisterDynamicGroup`, `CreatePatternGroup`,
  `RemovePatternGroup` (059): quest; the matching world-group call.
- `NotifyGroupLua { uid, scene_id, group_id, event: QuestLuaEvent }` (059): quest;
  `notify_lua(world, scene, GroupTarget::Group(group), map_lua_event(event))`, `QuestStart` and
  `QuestFinish` to the `QUEST_START` and `QUEST_FINISH` script events, `Notify { param }` to
  `EVENT_LUA_NOTIFY`.
- `SetSceneTag { uid, scene_id, tag, op }` (059): quest; 039 `set_scene_tag(world, scene_id,
  SceneTagOp { tag: SceneTagId(tag), op: map_tag_op(op) })`, `Add` to `Add`, `Del` to `Remove`,
  `Reload` to `Reload`, then the `scene_tags` fact. `ChangeLevelTag`, `SetWeatherArea`: quest;
  world-scene (039).
- `ReloadTerrain { uid, scene_id }` (059): quest, own world only; 039 `reload_terrain(world,
  scene, None)` on that scene when loaded.
- `RefreshWorldQuestFlowSuite { uid, scene_id, group_id, suite, force, load }` (059): quest, own
  world only; `find_or_load_group` for `FlowGroupLoad::IfMissing`, `find_active_group` for
  `ActiveOnly`, then 046 `refresh_world_quest_flow_suite(world, group, suite, force)`.
- `LockWeather`, `LockGameTime` (059): 039 `lock_weather` and `lock_game_time`, `QuestLock::Free`
  to `WeatherLock::Free` and `TimeLock::Running`, `Locked` to `Locked`. `SetGameTime { uid,
  minute_of_day, extra_days }`: 039 `set_game_time` on the player's world. `SetClimateArea` is
  blocked with 045's climate kinds (no climate plan); its executor logs at `debug!`.
- `RegisterQuestSceneRange`, `UnregisterQuestSceneRange` (059): quest; 039
  `register_quest_scene_range(world, uid, QuestSceneRange { .. })` and
  `unregister_quest_scene_range`; 039 emits `LeftQuestSceneRange`, routed above.
- `SetActivityCondState { uid, activity_id, cond_id, state }` (059): quest; only for an opening
  record of an activity whose row lists the cond (official `onQuestChangeCondState` and
  `setCondDefaultState`), then 062 `feature_activity::set_cond_state(world, player, cond,
  state)`. `SetAranaraCollection { uid, id, state }` (059): 069 `aranara::set_state(world,
  player, id, state)`.
- `OpenBored` (059): blocked; no world plan has a bored play entry point (051 defines none).
- `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups` (060): world-group's daily task groups.
- `ReviveTeam { uid, refill: TeamRefill }` (059): quest; world-combat `revive` of each dead
  `on_field` avatar at the hurt revive percent, then `set_hp_ratio` and `add_energy` as the refill
  says, in whatever world the player is in.
- `TransferToScenePoint { uid, scene_id, point: ScenePoint }` (060): the quest talk exec;
  `enter::begin_transfer` to `DummyPoint` or `Pos` with `TransferReason::TalkExec`, own world only.
- `SetGadgetState { uid, group_id, config_id, state }` (060): `find_group`, `member`, then 048's
  `set_state`.
- No `SpawnRandTask` intent: official 3.4 creates a random task only in the scene encounter's
  check and through GM `RANDTASK TRYCREATE` (no quest, script or other caller), and both are the
  seam's `rand_task.rs` (the console `randtask` calls `rand_task::create_by_gm`; QST-128).
- `HealAvatar { avatar: Guid, amount: HealAmount }` (054): player-core, features;
  `heal(world, avatar, amount, HpReason::AddItem)`.
- `AddAvatarEnergy`, `ReviveAvatar`, `AddServerBuff`, `DelServerBuff` (054): player-core,
  features; world-combat. `AddAvatarEnergy { avatar, amount }`: `add_energy(world, avatar,
  EnergyGain::Flat(amount), PropChangeReason::NONE, &[])` (agent: the intent carries no reason).
  `ReviveAvatar { avatar, hp_ratio }`: `revive(world, avatar, ReviveHp::Ratio(hp_ratio),
  HpReason::AddRevive)` (agent, as the item revive). `AddServerBuff { avatar, buff_id, secs }`:
  043's `add_server_buff(world, avatar, BuffId(buff_id), ms)`, which puts the buff on the avatar
  or its player's team by the row's `serverBuffType`, `secs` truncated to milliseconds as 045's
  `AddServerBuff` action does, 0 taking the buff row's own time. `DelServerBuff { avatar,
  buff_id }`: `del_avatar_buff(world, avatar, BuffId(buff_id))`, which world-combat exports.
  034's `serverbuff add` and `serverbuff del` push them for the current avatar.
- `AddAbilityGroup`, `RemoveAbilityGroup` (044): feature-activity, quest; world-ability.
- `UseItemFromAbility { uid, item, count }` (045): world-ability; player-core's `check_cost` and
  `pay` for the smaller of `count` and the held count, nothing at 0, with
  `ACTION_REASON_ABILITY` (official `useItemHandler`'s `subItem`); a refusal only logs.
- `EnterDungeon { uid, dungeon_id, point_id }`: 074 (the duel table) and quest; 050
  `check_enter_led`, `enter_led`, led by `EntryLead::AnyPlayer` for a `DUNGEON_GCG` row (a co-op
  guest's duel seat, official `createAndEnterGCGDungeon`), else `EntryLead::Owner`. `TransferPlayer` has no dungeon destination; a dungeon is entered only
  through this intent. A dungeon match never pushes it: matched players enter through 050's
  candidate team at the entrance (071).
- `SelectTowerBuff { uid, buff }` (070, `tower.rs`): `tower::add_buff`, lasting unless the buff
  row's `lastingType` is `TOWER_BUFF_LASTING_IMMEDIATE`.
  `SurrenderTowerLevel { uid }` (070): `world_dungeon::tower::surrender(world, player)`.
- `LeaveDungeon { uid }` (074): 050 `quit(world, player, QuitReason::Client)`.
- `StartGallery { uid, gallery_id }` (062): feature-activity; world-play.
- `AddHomeExp { owner, exp, reason }` (075): from a `defer`, `WorldDirectory::get(WorldKey {
  Home, owner })` and `WorldHandle::run` into 052's `add_home_exp(world, exp, reason)` in the
  owner's home world; no home world of that owner loaded is a `warn!` and the intent is dropped,
  as the official `FurnitureMake::addHomeExp` does when `findMyHome` finds none. A level change
  comes back as 052's `HomeLevelChanged`, routed above.
- `SetWorldMpMode { host }`, `PreApproveGuests`, `JoinHostWorld` (071): executed by 033.
- `StartMatchedPlay` (071): `seam/matched_play.rs` logs it and sends nothing, as official
  `onHostUnitMatchSucc` and `onGeneralMatchSucc` do for a play that is not open, until 051 and
  062 provide the plays.
- `RunDraftExec` (071): `seam/draft.rs`, with world-play, starts a `Gallery` exec's gallery through
  051's `gallery::start` on the host's scene, as official `onDraftProgressFinish`; other execs
  are logged and dropped.
- `SubmitAudit { uid, kind, content, auto_pass_at }` (054): from a `defer`, an HTTP or HTTPS
  `POST` (official `is_ssl` allows either) of the JSON body 054 defines to `[game.audit] url`
  with `[game.audit] timeout_ms`, through `RuntimeEnv::http`, which follows no redirect, off the
  world task on `RuntimeEnv::audits`, which shutdown waits for next to the save flush, for at
  most `save_drain_timeout_ms`.
  `load_config` refuses a url that does not parse or is not `http` or `https`, and
  `timeout_ms = 0`. The body (`audit.rs`) is the official `NicknameSignatureAuditData` printed
  with its proto field names: `queue_key` the official `hk4e_nickname` or `hk4e_signature`, `aid`
  the account id, `region` the broker's region, `entity_id` `<region>_<uid>`, `lang` from
  `[game.audit] language` (official `audit_config->language`), `audit_field_list` the audited
  text with its `auto_pass_time` in Unix seconds, `source_nickname`, `source_signature` and the
  other kind's text only while it is waiting (official `getAuditSignature`, empty otherwise),
  `aux_field_list` `uid`, `aid`, `region` and `lang` (agent: the official binary names the first
  two aux rows through string constants not recovered). Nothing comes back into the world: the
  verdict arrives later as 015's `AuditResult` offline op. A timeout, a transport error or a
  non-2xx status (a redirect included) logs `warn!` with the uid, the kind and the transport
  error's cause chain (never the content, never the url, which may carry a token) and counts
  `open_shen_game_audit_submit_failures_total{reason}` (`timeout`, `transport`, `status`); there
  is no retry, as the official callback only logs, and the text stays waiting until 054's auto
  pass.
- `BornAudit { uid, nickname }` (054, returned by `basic::audit::born_audit` and sent by 031's
  born handler, not pushed as an intent): from 031's `defer`, the same `POST` through
  `RuntimeEnv::http` with the same body, `queue_key` `born_nickname` and no current nickname.
  The result is the reply's `action` as `Option<u32>`, `None` on a timeout, a transport error, a
  non-2xx status or a reply without `action`, the first three counted on the same failure
  counter; a reply that is not JSON logs `warn!` and is not counted. 031 maps it
  with `basic::audit::born_verdict` inside `WorldHandle::run`.
- Broker-backed intents run through 036's `ServerCalls` from a `defer` (030), each multi call
  addressed with 036's `PartitionMap`: `SendMail`, `SendOverflowMail` (054, executed with 065),
  `StartMatch`, `CancelMatch`, `ConfirmMatch`, `ReportMatchMember` (`R.multi.0.match.unit.member`,
  `MatchMemberNotify`), `SyncMatchUnit` (`R.multi.0.match.unit.sync`, `SyncMatchUnitReq`) (071),
  `CreateDuel`, `ForwardDuelInit`, `AskDuel`, `ForwardDuelOperation`, `GiveUpDuel` (074),
  `BlueprintCall` (075), the social and activity requests 066 and 062 name. Replies come back
  through `WorldHandle::run` (071's into `on_match_reply`). `StartMatch` fills each
  `MatchPlayer`'s `nickname`, `level`, `world_level`, `name_card_id`, `signature`,
  `head_avatar_id` and `head_costume_id` from 054's `PlayerCard` and its `blacklist` from 066's
  `blacklist(world, player)` before the call, and the profile fields go into 037's
  `MatchPlayerInfo` fields 6 to 9 (`name_card_id`, `signature`, `head_avatar_id`,
  `head_costume_id`) as sent; for a `Gcg`
  target it first calls 074's `check_can_match(world, player, match_id, now)`, and a refusal
  answers `PlayerStartMatchRsp` with 074's retcode without calling multi. `ConfirmMatch` carries
  `reply: MatchReply`, which 037's `confirm(uid, agree)` takes as `Agree` = true; `CreateDuel`
  maps 074's `BusinessType` to the `u32` of `GCGGameBusinessType` that 037 stores.
- Match pushes from multi (037, through 036's push subscriptions) re-enter the player's world:
  `MatchTeamFormed` for a card game match goes to 074's `duel::on_match_formed(world, uid,
  duel)`; a `Removed` or `Dismissed` with reason `Refused` or `ConfirmTimeout` for this player in
  a `Gcg` match goes to 074's `on_match_refused` with the `[game.gcg] match_punish_secs`
  fallback; every other match push goes to 071's `on_match_event`.
- The calendar push from multi (036 glue, `R.game.activity.changed`): after the refetch the
  glue (`multi/calendar.rs`) splits the entries by multi's `CalendarKind` codes and calls, on each
  world,
  `feature_activity::apply_calendar` with the `Activity` entries,
  `feature_gacha::apply_banner_windows` with the `GachaBanner` ones and
  `feature_shop::apply_battle_pass_windows` with the `BattlePassSeason` ones, each call `#[cfg]`-gated
  on its feature. 066's `ContactMessage` is executed by 034,
  which owns the server contact.
- `IssueAuthkey { uid, ctx, req }` (063): from a `defer` (030), `G.sdk.authkey.issue`
  (`IssueAuthkeyReq { account_id, uid, region }`, 023), then through `WorldHandle::run`
  `feature_gacha::history::on_authkey_issued(world, &ctx, &req, result)`: `Ok(authkey)` on
  `SUCC`, the reply's retcode otherwise, `SVR_ERROR` on a broker error.

Executors resolve `Guid` through `GuidIndex` and `Uid` through `PlayerIndex`. A target that no
longer exists is dropped at `debug!`; an executor that cannot act (transfer to a locked scene)
logs `warn!` and emits the owning side's failure event if that plan defines one. Intents carry no
reply; whatever the pusher needs back arrives as an event.

### Mechanism 3: shared components in use

The table in 020 is the whole list. This plan relies on: `PropSources`, `GrantedTalents` and
`GrantedAbilities` (player-core writes them, 056 and 057; world-combat and world-ability react,
044 reads both grant types and no other grant type exists), `Stamina` (world-combat drains and
saves it, 042; player-core reads it), `Equipment`,
`EquippedBy`, `EquipSummary` (player-core writes, world-gadget reacts), `ActiveTeam` (player-core
writes, world-scene's scene team reacts), `PlayerLevel` and `WorldLevel` (read by world crates for
level math).

### Mechanism 4: bridge systems (`bridges.rs`)

A bridge is a system in `Phase::Bridge` that reads one side with change detection and writes the
other. It is the right tool only when the target needs a continuously current copy and an event
would fire at movement or combat rate; everything else is an event (agent). Bridges sit in the
react schedule when the copy must reach the client in the same batch, otherwise in the tick
schedule.

This plan foresees no bridge. Current stamina is 020's shared `Stamina` component, written and
saved by world-combat (042) and read by player-core; its limit is a player prop of 054 that
crosses as the `StaminaLimitChanged` route above, so nothing needs copying. A new bridge is
added here with its reason; `bridges.rs` is created with the first one.

### Mechanism 5: transactions (`txn.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rejected(pub Retcode);

/// `check` writes nothing but its refusal notify; `apply` runs only once it passed, and cannot fail.
pub(crate) fn transact<P>(
    world: &mut World,
    check: impl FnOnce(&mut World) -> Result<P, Rejected>,
    apply: impl FnOnce(&mut World, P),
) -> Result<(), Rejected>;
```

Rules (agent):

- Check functions take `&World` where they can, so the compiler proves they mutate nothing. They
  use direct entity access (`get`, `entity`), not cached query states. The exception is a check
  that sends its own refusal notify: 055's `check_grant` and `check_loose` send
  `CheckAddItemExceedLimitNotify`, and `check_use` runs them, so those take `&mut World`. The
  check half of `transact` is therefore `&mut World` (deviation from the `&World` closure first
  designed here, which no bag-checking transaction could use), and the rule it follows is a
  convention: a check writes nothing but that notify.
- `begin_transfer` (041) and 057's `unlock_point` are fallible all-or-nothing writes: a refusal
  changes nothing, but they cannot sit in an `apply` that cannot fail. The scene handlers
  (crossing 1) therefore order their own steps and do not go through `transact`.
- Pay, act and grant take a plan or token that only a check function can build
  (`CostToken`, `InteractPlan`, `UsePlan`), so they need no second validation and return no error.
- Within one world task nothing runs between check and apply, so no locking and no rollback.
- Every transaction that grants runs, in its check step, the bag check 055 assigns to its
  official call site: `check_grant` before anything the player pays for or claims,
  `check_loose` for world pickups (chests, statues and boss chests, gathering), `grant_or_mail`
  in place of `grant` for rewards that already left their source, `grant_with_stack_limit` where
  the official code clips. A refused check is the response's retcode, with 055's
  `CheckAddItemExceedLimitNotify`. `grant` itself adds without checking, as the official
  `addItemBatch`.
- The handler turns `Rejected(code)` into its response's retcode and sends nothing else.

### Mechanism 6: cached facts (`facts.rs`)

A consumer crate that evaluates conditions on facts from the other side defines a facts component
on its player entity and never writes it; only seam fact writers do, from events. The consumer
reacts on `Changed<_>` in `Phase::Player`, so a condition that a fact satisfies completes in the
same settle as the event.

Fact components and their writers (059's slice A built no `QuestFacts`: the quest crate reads the
world through `WorldReads`, mechanism 8, so the `QuestFacts` rows below are not built):

- `QuestFacts` (058; `scene_id`, `in_own_world`, `regions`, `level_tags`, `scene_tags`,
  `activity_conds` and the rest 058 lists): `scene_entered`, `scene_left`, `region`, and the
  scene and level tag executors.
- `ActiveParentQuests` (040, read by 049's quest visibility): `active_parent_quests` from
  `QuestStateChanged`.
- `SceneUnlockFacts` (039): `scene_unlocks` from 057's `SceneLocked`, `SceneUnlocked` and
  `ForceChanged`.
- `QuestFacts`' leaf and clock fields (058): the activity, city, reputation, aranara, GCG and
  `game_minutes` writers in the route table above.
- `WorldFacts` and `FieldAvatars` (057): `facts::refresh` on `Spawned`, `EnteredScene`,
  `LeftScene`, `SceneTeamChanged`, `SceneInitFinished` (041), 033's `PlayerJoinedWorld` and
  `PlayerLeftWorld`, and a direct call after 033's `set_world_mp_mode` turns the world multi (no
  event carries that change), rewriting every player of the world and writing only what changed.
  `players` is the world's `PlayerIndex` count, `in_own_world` and `is_host` that the world owner
  is this player (every scene's `SceneRoot.owner` is the world owner), `scene_id` and `in_dungeon`
  from `ScenePresence`, kept from the last scene while a player is between scenes. `FieldAvatars` is
  every player's `on_field` avatars in slot order, players by uid. `world_mp` is the world's own
  flag, official `HomeWorld::isInMpMode` (always) and `PlayerWorld::isInMpMode` (the mode): a home
  world, or a `WorldMode::Multi` world. `in_mp()` is official `PlayerMpComp::isInMpMode`:
  `world_mp`, more than one player, or not the world owner. A matched host alone in a world
  `set_world_mp_mode` turned multi, and a home owner alone, both read co-op.
- `MatchFacts` (071): `match_facts` from `EnteredScene` (`in_dungeon`) and 033's
  `PlayerJoinedWorld` and `PlayerLeftWorld` (`world_host`, `world_members`, host first).

```rust
fn scene_entered(world: &mut World, event: &EnteredScene);   // sets scene_id, in_own_world
fn region(world: &mut World, event: &PlayerEnteredRegion);
pub(crate) fn apply_scene_entered(facts: &mut QuestFacts, event: &EnteredScene);   // pure, tested
```

On `PlayerPhase::Spawned` the seam seeds the facts that already hold (current scene, tags, active
parent quests, world player count) by reading both sides once, so a cond is not stuck waiting for
an event that already happened.

### Mechanism 7: script

The core `open-shen-script` depends on lua, ecs, world-scene, world-combat, world-ability,
world-group and player-core, and each other provider Lua reaches has its own binding crate `open-shen-script-<provider>` depending on the core and that
provider (053, compiled in by 022's `script-<provider>` feature), so a `ScriptLib` function is a
direct call over `&mut World` on both sides, never a crossing. A function whose binding crate is
compiled out is 053's unimplemented stub. The seam adds nothing for it. World-group runs trigger
bodies on its `ScriptVm` itself (046); `open-shen-script` installs `ScriptLib`, executes 045's
`AbilityLuaCall` and runs the gadget controller calls (053 `gadget.rs`). Script effects that other crates react to are emitted as their
owners' events (a quest progress write calls quest's API, which emits quest's events), so routes
stay the single path.

### Mechanism 8: reads

A consumer crate that needs a value from the other side at the moment it evaluates (a position, a
loaded gadget's state, the game clock) defines a `Resource` of function pointers whose defaults
stand in until the seam installs the real functions over `&World`. Nothing is cached, so nothing
goes stale between events. Built: 058's `WorldReads` (`location`, `level_tags`, `gadget_state`,
`game_minutes`, `group_scene`, `cur_avatar_on_scene`, `reaches_group`, `cur_dungeon`,
`dummy_point`, `own_world`), installed by
`seam/quest.rs`.

### Crossing 1: player scene state

Official `PlayerSceneComp` (229 methods) splits three ways:

- World-side presence on the player entity, three components: `ScenePresence` (041: current
  scene entity, scene id and kind), `Entering` (041: enter state, token, transfer destination,
  present only while a transfer runs), and `PlayerLocation` with `SavedPresence` (039: position,
  rotation, last valid position, current and previous scene for the save).
- World-side own-world state on the host's player entity (world-scene): scene map, level tags,
  persistent dungeons. Saved with the player; dormant while the player is a guest elsewhere.
- Player-side `SceneProgress` (player-core): unlocked and hidden points, mark points, seen
  monsters, chest and interaction counters, drop limits.

Crossings: entering and leaving are events (route table), the point unlock is an event that
player-core records, a move requested by the player side is `TransferPlayer`. 054's transfer
types are player-core's own and map onto 041's (agent):

```rust
pub(crate) fn map_dest(dest: player_core::TransferDest) -> world_scene::TransferDest;  // tested
pub(crate) fn map_reason(reason: player_core::TransferReason) -> world_scene::TransferReason;
```

- `TransferDest`: `Point` to `Point`, `Position { pos, rot }` to `Pos { pos, rot: Some(rot) }`,
  `DummyPoint` to `DummyPoint`.
- `TransferReason`: `Quest` to `QuestRollback` (058's rollback, official
  `movePosAfterRollbackQuest`), `Waypoint` to `TransPoint`, `Command` to `Gm`, `ItemUse`
  to `ClientTransmit`, `Dungeon` to `DungeonQuit`.

The scene handlers check first and call the fallible `begin_transfer` last, outside `transact`
(mechanism 5):

```rust
fn scene_trans_to_point(world: &mut World, ctx: &HandlerCtx, req: SceneTransToPointReq)
    -> SceneTransToPointRsp;
// check: player-core is_point_unlocked(scene_id, point_id), world-scene can_transfer(player)
// apply: world-scene begin_transfer(player, TransferDest::Point { scene_id, point_id }, TransPoint)
```

- `PersonalSceneJumpReq`: the same checks on the personal scene's point; apply `begin_transfer`
  with reason `PersonalScene`.
- `UnlockTransPointReq { scene_id, point_id }`: check 041 `check_point_reach` and 057
  `is_point_unlocked` (already unlocked answers `POINT_ALREAY_UNLOCKED`); apply 041
  `announce_point_unlock`, whose `TransPointUnlocked` route calls `record_point`
  (`ScenePointUnlockNotify`); then the response.
- `WorldPlayerReviveReq` (official `rebornTeam`): check 041 `revive_destination(world, player,
  team_death(world, player), &|p| is_point_unlocked(world, owner, scene_id, p))`, `owner` the
  world owner as official `Scene::isPointUnlocked`, the `TeamDeath { die_type,
  revivable_after_all_dead }` coming from 043's `team_death`; apply `begin_transfer(dest,
  Revival)`; HP restore and life state are 042's on arrival.

Order to the player: `PlayerEnterSceneNotify` (from `begin_transfer`), then the Rsp. The official
handler calls `jumpToScene` before returning, so its notify also precedes the Rsp.

### Crossing 2: avatar as creature

One entity per owned avatar, with `ObjectGuid`, `Avatar`, `ChildOf(player)`; player-core
components (level, promote, skills, talents, fetter, costume, the equipment part); world-combat
and world-ability components (fight properties, HP, energy, life state, abilities, server buffs);
shared `PropSources`, `GrantedAbilities`, `AvatarSceneInfo`, `Equipment`.

- Spawn: player-core restores or creates the avatar and writes the shared components on
  `PlayerPhase::Spawned`; world-combat's react system initialises any world-side component still
  missing on `Added<Avatar>`.
- Properties: player-core writes its `PropSource`s; `recalc_fight_props` reacts.
- Abilities: player-core writes `GrantedAbilities` (hashes only) and `GrantedTalents` (talent
  open configs with their params); `sync_granted_abilities` diffs and applies, and 044 reads both.
- Life state reads by the player side (item targets, revive) are passed into player-core's check by
  the seam (worked example 2); player-core never reads `Life`.
- Info views: the seam inserts 056's `WorldAvatarView { fill_info, entity_id }` with functions
  reading world-combat and world-scene, and registers 041's `InfoHooks::team_avatar` reading
  player-core, so each side's notify carries the other's fields without naming them.
- Save: the official `AvatarBin` holds both halves; here they are two tags keyed by the same guid,
  player-core's `PlayerAvatars` roster and world-combat's `AvatarCombatState` (HP, energy, life
  state, server buffs), so no crate writes another's bytes (015, 021). The roster claims each
  avatar entity; the combat tag attaches to it with `LoadCx::object`.
- Team handlers, `SetUpAvatarTeamReq`, `ChooseCurAvatarTeamReq` and `ChangeAvatarReq`, are
  transactions: check player-core `team::check_setup`, `check_choose` or `check_switch` and
  world-scene `can_change_team`; for `ChangeAvatarReq` also world-combat's life state of the
  target (`CUR_AVATAR_NOT_ALIVE`); apply player-core `set_team`, `choose` or `switch_current`,
  which write `ActiveTeam`; world-scene's scene-team react system swaps the on-field entities and
  sends `SceneTeamUpdateNotify`, appear and disappear notifies; then the response.
- `AvatarDieAnimationEndReq { die_guid, .. }` (043, in `revive.rs`): 043's `after_die_animation`
  first (official `procAfterAvatarDie`). A marked avatar revives in place. With others alive,
  043's `AfterDie::OthersAlive` names the first living field avatar in slot order (official
  `replaceWithAliveAvatar`) and 057's `replace_current` fields it, with no cooldown and no life
  check. With the whole team dead outside a dungeon it runs `rebornTeam` when
  `revivable_after_all_dead`, else sends `WorldPlayerDieNotify`.
- `AvatarUpgradeReq`: read the old fight property map and level, then call 056's
  `upgrade_in_order` over the 3.4 `item_id` and `count` pair (when its count is above 0, or when
  the 7.2 `item_param_list` is empty) followed by each `item_param_list` entry. Each item is a
  `check_upgrade` then an `upgrade`, which rewrites the avatar's prop sources; the first refusal
  answers its retcode and stops the rest, and earlier items stay applied. `recalc_fight_props`
  reacts in the same settle; the new map and level are filled only when an item was applied.

### Crossing 3: quest exec, cond and content

- Exec: of the official exec types, and of the post-3.4 ones 059 recovers from the 7.2 client
  and data, every one that targets a world crate becomes a quest intent (refresh suite, dynamic
  and pattern groups, scene and level tags, weather and climate, game time lock, transfer, avatar
  energy, trial avatar placement); the quest crate pushes it, the seam executes it. A recovered
  type that needs a world call no intent covers gets its intent and executor here, listed under
  mechanism 2. Official precedent: `PlayerQuestComp::checkAndPushQuestGroupAction` already defers
  six of them.
- Cond: world-side conditions (scene level tag, region, climate area) and leaf ones (activity
  cond, city level) read `QuestFacts`.
- Content: every progress trigger is an input enum the quest crate owns (`QuestTrigger`); world and
  leaf events are translated by the routes.
- Ordering (agent, accepted): the official server flushes quest group actions at the start of the
  next packet (`flushQuestGroupAction` in `Player::corotinueLoop`); here they run in the same
  settle as the quest change. The client sees `QuestListUpdateNotify` and then the group's appear
  notifies in one batch instead of after its next packet.

### Crossing 4: ScriptLib

Mechanism 7 above; 053 lists the functions. The seam only guarantees that Lua side effects go
through owners' APIs.

### Crossing 5: activity scene halves

Galleries, multistage plays and activity gadgets are world-play and world-gadget code; the
activity's progress, rewards and schedule are feature-activity code. They meet only here:
world-play emits `GalleryStarted` and `GallerySettled { scene, gallery, gallery_id, uid, result }`,
and world-dungeon emits `DungeonSettled`. The seam builds 062's `PlaySettle { source, outcome,
score, elapsed }` from either (`PlaySource::Gallery` or `PlaySource::Dungeon`) and calls
`feature_activity::on_play_settled(world, player, &settle)`, the replacement for the official
settle callbacks:

```rust
pub(crate) fn gallery_settle(event: &GallerySettled) -> PlaySettle;              // pure, tested
pub(crate) fn dungeon_settle(event: &DungeonSettled, uid: Uid) -> Option<PlaySettle>;
```

The activity's requests to the world (`StartGallery`, `EnterDungeon`, revise level) are its own
intents. Lua reads of activity state are mechanism 7.

### Crossing 6: dungeon entry

- `DungeonEntryInfoReq { scene_id, point_id }` (`dungeon_entry.rs`): read-only, official
  `onDungeonEntryInfoReq`. A third request within a second of the first is `FREQUENT` (a
  per-player window, not saved). Point 0 answers success with nothing (official then fills the
  `scene_point_id_list` 7.2 cannot send). Scene 0 is the world's main scene; a scene not live in
  the world is `FAIL`. 050 `entry::dungeons_at(data, scene_id, point_id, week_day)` lists the
  dungeons (`NOT_FOUND_CONFIG` off an entrance), with `week_day` from player-core's
  `dungeon_records::week_day` for the daily domains; player-core `dungeon_records::entry_info`
  fills each from the world owner's records, and 050 `entry::recommend` picks by the owner's
  level. Official sets `point_id` only once the scene and its owner resolve, so the `FREQUENT`
  and `FAIL` answers carry none, while success and `NOT_FOUND_CONFIG` echo it. Unit test: the
  request window; the rest is an in-game check.
- `GetDailyDungeonEntryInfoReq { scene_id }` (`dungeon_entry.rs`, the Adventurer's Handbook
  Domains tab): read-only, official `onGetDailyDungeonEntryInfoReq`, no request window. Official
  ignores `scene_id` and reads the requester's own big world main scene from any world, the
  home included; the seam takes world-scene's `BIG_WORLD_MAIN_SCENE` (scene 3), never the current
  world's `main_scene`. 050 `entry::daily_entrances` walks the handbook entrances with the
  requester's level, `dungeon_records::week_day` and player-core's
  `scene_progress::is_point_unlocked` for the requester; an `Err` is `NOT_FOUND_CONFIG` with an
  empty list (official keeps the entries before it). Each entrance becomes a
  `DailyDungeonEntryInfo` with its config id, point and `recommend_dungeon_entry_info` from
  `dungeon_records::entry_info` for the requester (an empty entry when nothing is recommended,
  as official always sets it); `recommend_dungeon_id` stays 0, as official never sets it. The
  7.2 `is_explorable` is 050's `explorable`, with player-quest's `is_quest_finished` for the
  requester, and `dungeon_id_list` 050's `dungeons`. No unit test of its own (050 tests the walk); an in-game check.
- `PlayerEnterDungeonReq { point_id, dungeon_id }`: check player-core
  `dungeon_records::check_enter(world, player, dungeon_id)` (level, quest, cost) and 050
  `check_enter(world, &plan)`; apply 050 `enter(world, plan)`; the scene entry notifies precede
  the response.
- `TowerEnterLevelReq { enter_point_id }` (official `enterTowerLevelDungeon`): 070's
  `progress::enter_level` checks and returns the Rsp and an `EnterTowerLevel`; the handler builds
  050's `TowerLevelPlan` (star conditions from the level row, buff ids to their
  `TowerBuffExcelConfigData` buff, the point from the spire only), puts the first chosen team on
  through player-core's quest team lock (not over a quest's own lock), then calls
  `tower::enter_level(world, player, plan)`; an `Err` is the Rsp's retcode, and 050's
  `TowerEnterFailed` rolls 070's run back. The entry notifies precede the Rsp.
  `SurrenderTowerLevel` calls `tower::surrender`, `SelectTowerBuff` `tower::add_buff` with
  `lasting` false for a `TOWER_BUFF_LASTING_IMMEDIATE` row. Built in
  `tower.rs`, not `dungeon_entry.rs`.

### Crossing 7: home

A home is its own world (030), so the owner's player side and the home aggregate are often in
two world tasks. Home exp and level cross as above: 075's `AddHomeExp` runs in the owner's home
world, and 052's `HomeLevelChanged` and `HomeShopRefreshed` reach the owner's player side
wherever the owner is. 039's `WorldSceneListSent` carries each big-world scene list broadcast into
the owner's loaded home, as the route list says.

- `HomeBasicInfoNotify` is 052's (`notify_basic_info`, every input a home world component); the
  seam sends it with `comfort::info_notify` on a player's first home scene of the world (official
  `HomeWorld::playerEnter`, not each scene jump) and to the whole home after a room change.
- The weekend merchant's stock and bought counts are home aggregate state (052), shared by owner
  and visitors, so its requests run in the home world as crossings, each after 052's
  `shop::check_refresh(world, now)`. `HomeLimitedShopInfoReq` answers from
  `shop::check_open(world, uid, now)` (the times) and the module's spot;
  `HomeLimitedShopGoodsListReq` runs `check_open`, then `shop::goods_list(world)`.
  `HomeLimitedShopBuyGoodsReq` is a transaction: check `shop::check_buy(world, uid, goods,
  count, now, &quest_finished) -> BuyPlan`, where `quest_finished` is a closure over 058's
  `is_quest_finished(world, buyer, quest)` for the buyer's player entity
  (052's rule: open for this buyer, goods in this period, `bought + count <= buyLimit` across
  every buyer of that home, the goods' condition), then player-core `check_cost(plan.cost)` from
  the buyer and `check_grant(plan.grant)`; apply `pay`, `shop::apply_buy(world, uid, &plan)`
  (bought count, goods notify to the buyer), `grant`, then watcher `HomeLimitedShopBuy`
  reported for the buyer through 061's `report`; then the response.

### Worked example: equip

`WearEquipReq { avatar_guid, equip_guid }` to `WearEquipRsp { retcode, avatar_guid, equip_guid }`,
registered with `on_request` in `equip.rs`.

1. Check: player-core `equip::check_wear(world, player, avatar_guid, equip_guid) -> WearPlan`
   (both owned, slot matches, trial avatar rules); world-scene `can_change_equip(world, avatar)`
   (the official `isCurAvatarOnScene` and equip-switch-closed checks).
2. Apply: player-core `equip::wear(world, plan)` updates its equipment part, swaps
   `Equipment` and `EquippedBy` when the item was on another avatar, sets `PropSource::Equip` and
   `AbilitySource::EquipAffix` on every affected avatar, emits its `EquipChanged` event.
3. Settle, react schedule, `Phase::World`, chained in this order by the world plans:
   `respawn_weapon_gadget` on `Changed<Equipment>` sends `AvatarEquipChangeNotify` to the scene,
   `sync_granted_abilities` sends the ability change, `recalc_fight_props` keeps the HP ratio and
   sends `AvatarFightPropNotify` to the owner and `EntityFightPropUpdateNotify` to the scene when
   the avatar is on the field.
4. Response.

Order to the owner: `AvatarEquipChangeNotify`, ability change, fight property notifies,
`WearEquipRsp`. This follows the official handler: the equip notify goes out inside
`internalWearEquip`, then `RefreshAbilityGuard` and `FightPropGuard` drop in that order before the
wrapper sends the Rsp.

### Worked example: item use

`UseItemReq { guid, count, target_guid, option_idx, .. }` to `UseItemRsp`, in `item.rs`.

1. Check: world-combat `item_targets(world, player, target_guid) -> CombatTargets` with each
   target's entity and `LifeState`, which the seam turns into 055's `UseTargets` with
   `use_targets(&CombatTargets, target_guid) -> UseTargets` (pure, tested: `LifeState::Alive` to
   `TargetLife::Alive`, anything else `Dead`, `chosen` the entry whose guid is `target_guid`);
   player-core `item::check_use(world, player, &request, &targets) -> UsePlan` (count, cooldown,
   target rules such as "dead avatar only"); world-combat `check_satiation(world, &avatars)` for
   food, with the target avatar entities from `UseTargets`.
2. Apply: player-core `item::consume(world, plan) -> Vec<ItemEffect>` removes the items
   (`StoreItemChangeNotify` or `StoreItemDelNotify`) and emits `ItemUsed`; the seam applies each
   effect:

```rust
fn apply_effect(world: &mut World, player: Entity, effect: ItemEffect) {
    match effect {
        ItemEffect::Heal { avatar, amount } => {
            world_combat::heal(world, avatar, amount, HpReason::AddItem);
        }
        ItemEffect::Energy { avatar, element, same, other } => {
            world_combat::add_energy(world, avatar, energy_gain(element, same, other), ITEM)
        }
        ItemEffect::Revive { avatar, hp } => {
            world_combat::revive(world, avatar, revive_hp(hp), HpReason::AddRevive);
        }
        ItemEffect::ServerBuff { avatar, buff_id, secs } => {
            world_combat::add_server_buff(world, avatar, BuffId(buff_id), secs)
        }
        ItemEffect::Stamina { gain: StaminaGain::Current, amount } => {
            world_combat::change_stamina(world, player, amount.into(), StaminaReason::ItemUse);
        }
        ItemEffect::Stamina { gain: StaminaGain::Temporary, .. } => {
            debug!(?effect, "temporary stamina has no world owner yet")
        }
        ItemEffect::SpawnGadget { gadget_id } => {
            world_gadget::spawn_at_avatar(world, player, gadget_id)
        }
        ItemEffect::RelaxDungeonTime { seconds } => {
            world_dungeon::relax_time(world, player, seconds)
        }
        ItemEffect::RegionalPlayVar { .. } | ItemEffect::GadgetChainLevel { .. } => {
            debug!(?effect, "no world owner yet")
        }
    }
}
```

   `energy_gain`, `revive_hp`, `ITEM` and `StaminaReason::ItemUse` stand for 042's argument
   types and reasons, whose exact names 042 owns; the mapping functions are pure and tested.

   Effects only a leaf understands (an activity buff) are not `ItemEffect`s: player-core emits
   `ItemUsed`, and the leaf subscribes directly since it depends on player-core.
3. Settle, response.

Order (agent, to verify): item store notifies, then each effect's notifies (fight property update,
life state change, buff change), then `UseItemRsp`. A check failure leaves inventory and avatars
untouched.

### Worked example: dungeon settle

No request; world-dungeon settles from a challenge result or timeout inside whatever input or tick
caused it.

1. world-dungeon `settle` revives the dead, finishes open challenges
   (`DungeonChallengeFinishNotify`), raises the group Lua event, then emits
   `DungeonSettled { scene, dungeon_id, result: SettleResult, players: Vec<PlayerSettle> }`, where
   `PlayerSettle { uid, stats }` carries what player code needs from the scene (avatars by element,
   time taken), replacing the official `countPlayerAvatarsByElementType` cross-read.
2. `dungeon::on_settled`, per player in `players` order: player-core `dungeon_records::settle(world,
   player, dungeon_id, &result, &stats) -> SettleRewards` (records, first-pass and daily rewards
   through `grant_or_mail`, emits `DungeonFinished`); then, when present, feature-tower
   `on_dungeon_settled` for a tower level, with a `TowerSettle` built from `SettleResult.outcome`
   and 050's `tower::outcome` (attempt and met conditions), which returns the
   `TowerLevelEndNotify` that goes in `DungeonSettleNotify.tower_level_end_notify` (official
   `onDungeonSettle`; built), and feature-activity `on_play_settled` with `dungeon_settle(event, uid)`
   (crossing 5); then the seam composes `DungeonSettleNotify` for that player and pushes it from a `runtime::defer` closure (030), not from the route.
3. Settle continues: `DungeonFinished` reaches quest and watcher, and their updates, the react
   schedule's included, are flushed. Then the deferred closure runs and the settle notifies go out
   in the next flush, in `players` order.

```rust
/// Composed during the route, pushed after the flush, so it trails every update the settle caused.
fn send_settle_notifies(world: &mut World, notifies: Vec<(Uid, SettleNotify)>);
pub(crate) struct SettleNotify(DungeonSettleNotify);
```

Order per player: `DungeonChallengeFinishNotify`, reward item notifies, quest and watcher updates,
`DungeonSettleNotify`. This is the official order (human): `DungeonScene::playerSettle` calls
`PlayerDungeonComp::onDungeonSucceed`, whose `FinishDungeonEvent` runs through the player's
`EventCenter` to the end, followed by the mp-dungeon and same-element watcher triggers, before
`composeDungeonSettleNotify` and `sendMessage`. The deferred push reaches that order without a
second queue: whatever the `DungeonFinished` chain pushes, however deep, is flushed first.

### Worked example: chest with a cost

`GadgetInteractReq { gadget_entity_id, op_type, .. }` to `GadgetInteractRsp`, in `interact.rs`, for
interactions that consume resin or a key and grant a reward (ley line blossoms, boss rewards).
Free chests go through the same handler with `cost: None`.

1. Check: world-gadget `interact::plan(world, player, gadget_entity_id, op) -> InteractPlan
   { uid, gadget, gadget_id, kind, op, cost: Option<InteractCost>, reward: InteractReward,
   effect: InteractEffect }` (exists, in range, state allows it); player-core
   `item::check_cost(world, player, &cost, ActionReason::GADGET_INTERACT) -> CostToken`, the
   world-side `InteractCost { items }` turned into player-core's `Cost` here. An open-world boss
   chest (`Chest { kind: ChestKind::Boss }` outside a dungeon) asks 057
   `is_weekly_boss_chest(rules, None, scene_id, group_id)` first, and when it holds the resin
   becomes `weekly_boss_cost(world, player, rules, resin).resin` before `check_cost`, with
   `count_weekly_discount` after `pay` when the cost was `discounted`. Then the reward becomes
   items: `InteractReward::Drop { drop, count, owner_items }` through `drop::roll(&data.0, drop,
   count, level, &mut |n| rng.below(n))` with the plan's `count` (the gadget's `drop_count`, 1
   when absent) and the interacting player's `PlayerLevel`, `Items` as is; `Reward(id)` through
   `reward::items(&data.0, id)` once 048 adds that variant (M3; 048's `InteractReward` has only
   `None`, `Drop` and `Items`). Before the roll, a drop whose `reachable_items` include one
   player-core's `classify` refuses (an artifact, furniture, a `useOnGain` material, a virtual item
   it does not know such as 133) answers `GADGET_INTERACT_COND_NOT_MEET`, so a retry cannot
   reroll past it (agent); a roll that ends in `DropError` answers `FAIL` (official
   `processDropNode` -1). The roll runs before `transact`,
   since it only advances `WorldRng`, and 048's `split_drops` divides it. Last, the bag check on
   the whole batch under the reward's reason, `OPEN_CHEST` for a chest and `GATHER` for a gather
   point (official `ChestComp` and `GatherComp`; `GADGET_INTERACT` is only the cost's): a chest
   takes player-core `item::check_loose`, 055's check for world pickups, and a gather point the
   strict `item::check_grant`, as official `GatherComp::interact`. A caught env animal (049's
   `InteractKind::EnvAnimal`) takes `check_grant` under `MONSTER_ENV_ANIMAL`, as official
   `MonsterEnvAnimalComp::interact`; a caught gadget env animal (048's
   `InteractKind::GadgetEnvAnimal`) takes it under `GADGET_ENV_ANIMAL`, as official
   `GadgetEnvAnimalComp::interact`. A refused check answers the
   request before `apply`, so a chest with a full bag stays closed and opens again once there is
   room (human, 048).
   player-core's `classify` refuses answers `GADGET_INTERACT_COND_NOT_MEET`, so a retry cannot
   reroll past it (agent), unless the item is a `useOnGain` material or the activity coin 131 or
   145 and 048's `landing` puts it on the ground or shows it (human, 055): that one opens the
   chest and waits there, where a coin's pickup refuses and a `useOnGain` material dies granting
   nothing until 042. An artifact the weights cannot roll still refuses. A roll that ends in `DropError`
   answers `FAIL` (official `processDropNode` -1). The roll runs before `transact`, since it only
   advances `WorldRng`, and 048's `split_drops` divides and lands it (official
   `dropAndSplitItems`, `checkIsDirectAddDropItem`). Last, the bag check under the reward's
   reason, `OPEN_CHEST` for a chest and `GATHER` for a gather point (official `ChestComp` and
   `GatherComp`; `GADGET_INTERACT` is only the cost's): a chest takes player-core
   `item::check_loose`, 055's check for world pickups, on every landed line except a ground or
   shown one `classify` refuses, and a gather point the strict `item::check_grant`, as official
   `GatherComp::interact`. A caught env animal (049's `InteractKind::EnvAnimal`) takes
   `check_grant` under `MONSTER_ENV_ANIMAL`, as official `MonsterEnvAnimalComp::interact`, and a
   picked trifle (`InteractKind::PickItem`) takes `check_grant` under the trifle's own reason, as
   official `TrifleComp::interactCheck`. A refused check answers the request before `apply`, so
   a chest with a full bag stays closed and opens again once there is room (human, 048), and a
   refused trifle stays on the ground. After `pay`, an auto-pick chest (048 `Chest.auto_pick`)
   whose whole roll passes `check_grant` takes it all through `grant`, with no world drops and no
   `DropHintNotify`, then `apply` (official `ChestComp::interact`); otherwise it drops as any
   chest.
   A domain statue or a boss chest inside a dungeon (`Gadget.kind == GadgetType::RewardStatue`,
   or `Chest { kind: ChestKind::Boss }` in a dungeon scene) takes 050's path instead: `statue::plan(world, player, gadget, choice)`,
   priced at the plan's own cost (official never gives a statue the weekly boss discount; a
   dungeon boss chest takes 057 `is_weekly_boss_chest(rules, Some(dungeon_id), ..)` with 048's
   boss chest); the plan's `drop` is rolled (doubled for `Condensed`) and `check_loose`
   runs on the result before `pay`; apply is `pay`, `statue::apply`, `grant` (050 "Statue and
   boss chest").
2. Apply, items first as official: player-core `pay(world, token)` (resin and item notifies);
   player-core `item::grant(world, player, &bag_items(&drops), reason)` under the check's reason
   (`StoreItemChangeNotify`, `ItemAddHintNotify`), one `DropHintNotify { position, item_id_list }`
   per bag line at the chest or the picked trifle (official `notifyDropHint`; not for gathering);
   for a chest, `spawn_world_drops` of the other lines for the player from the chest's
   `drop_origin`, read before `apply`; then world-gadget `interact::apply(world, plan)`
   (`GadgetStateNotify`, emits `ChestOpened`, the dead chest's `VISION_DIE`, or the picked
   trifle's).
3. Settle: `ChestOpened` reaches quest and watcher. Response.

Order: cost notifies, grant notifies and drop hints, the trifles' appear, `GadgetStateNotify`,
quest and watcher updates, `GadgetInteractRsp`. The roll comes before paying, as the official blossom chest rolls with
`DropUtils::dropItems` before `subItem`, so the bag check sees the real items; a rejected request
changes nothing but the RNG position.

### Metrics

Recorded into 022's process recorder, next to 030's and 031's:

| Metric | Kind | Source |
|---|---|---|
| `open_shen_game_audit_submit_failures_total` | counter, label `reason` (`timeout`, `transport`, `status`) | the `SubmitAudit` executor and the `BornAudit` send |

## Persistence

None. Every component crossing the seam is persisted by its owner (021); the seam owns no state.

## Events and intents

All of this plan: the route table (mechanism 1) consumes the listed events; the executor table
(mechanism 2) consumes the listed intents; it publishes nothing of its own besides what the called
functions emit.

## Packets

Handled here, all with `on_request` so the response follows every notify it caused:
`SceneTransToPointReq`, `PersonalSceneJumpReq`, `UnlockTransPointReq`, `WorldPlayerReviveReq`,
`SetUpAvatarTeamReq`, `ChooseCurAvatarTeamReq`, `ChangeAvatarReq`, `AvatarDieAnimationEndReq`,
`AvatarUpgradeReq`, `WearEquipReq`, `TakeoffEquipReq`, `UseItemReq`, `GadgetInteractReq`,
`DungeonEntryInfoReq`, `GetDailyDungeonEntryInfoReq`, `PlayerEnterDungeonReq`,
`HomeLimitedShopInfoReq`,
`HomeLimitedShopGoodsListReq`, `HomeLimitedShopBuyGoodsReq`. `TowerEnterLevelReq` is 070's
handler; the seam executes its intent. Sent here: `DungeonSettleNotify`, or for a tower dungeon
the `TowerLevelEndNotify` 070 returns; `HomeBasicInfoNotify`; `PlayerMatchStopNotify` for an
`DungeonEntryInfoReq`, `PlayerEnterDungeonReq`, `HomeLimitedShopInfoReq`,
`HomeLimitedShopGoodsListReq`, `HomeLimitedShopBuyGoodsReq`, `TowerEnterLevelReq` (070's
checks, then 050's entry). Sent here: `DungeonSettleNotify`, for a tower level with
the `TowerLevelEndNotify` 070 returns inside; `HomeBasicInfoNotify`; `PlayerMatchStopNotify` for an
unprovided matched play. Every other packet named above is sent by
the called crate. The orderings are listed per crossing and example.

## Data

None directly. Item use, interaction costs and drops read tables through player-core,
world-gadget and `drop::roll` (017); those plans state whether the 7.2 tables exist.

## Tests

Unit tests in `src/open-shen-game/src/seam/`:

- `txn.rs`: `transact_applies_nothing_when_a_check_rejects`,
  `transact_applies_once_after_every_check_passed`.
- `mod.rs`: `crossings_for_missing_plugins_are_skipped`,
  `seam_subscribers_run_after_same_side_subscribers`, `the_stock_registry_registers_the_seam_last`.
- `routes.rs`: `kill_trigger_maps_a_monster_death_to_a_kill_monster_trigger`,
  `kill_trigger_ignores_a_death_without_a_killer`,
  `a_route_for_a_player_outside_this_world_does_nothing`,
  `pause_changed_reaches_the_world_clock`.
- `tower.rs`: `the_level_plan_takes_the_level_conds_and_the_buff_rows`,
  `tower_settle_is_built_from_the_outcome_and_the_met_conditions`.
- `routes.rs` also: `scene_unlock_events_update_scene_unlock_facts`,
  `activity_facts_are_keyed_by_activity_id_not_schedule_id`,
  `a_speed_kick_closes_the_session_and_holds_nothing_for_reconnect`,
  `a_world_full_kick_from_the_spawn_hook_closes_the_entering_session`,
  `watcher_finished_calls_finish_raw_with_the_row_id`,
  `candidate_team_started_reaches_on_team_started`,
  `home_level_changed_reaches_the_owner_in_another_world`,
  `world_joins_and_leaves_update_match_facts_before_the_member_calls`.
- `monster_drop.rs`: `a_script_drop_id_wins_over_the_tag_and_rolls_once`,
  `a_tag_resolved_monster_drop_passes_the_row_drop_count`,
  `an_unknown_or_missing_tag_drops_nothing_from_the_script`. The per-owner rolls, `check_loose`
  and the spawn are wiring over tested 017, 048 and 055 calls, checked in-game.
- `achievement.rs`: wiring over 067's tested `record`, so the planned
  `a_hate_list_kill_records_every_engaged_player_once` is not written; checked in-game on its
  `seam/INDEX.md` entry by a first Invoker Archdeacon (monster 22100101) kill.
- `scene.rs`: `map_dest_covers_every_player_core_destination`,
  `map_reason_covers_every_player_core_reason`, `revive_passes_the_team_death_from_combat`.
- `intents.rs` mappings: `map_suite_keeps_the_candidate_list_of_a_random_refresh`,
  `map_tag_op_turns_del_into_remove`, `quest_lock_maps_to_the_time_and_weather_locks`,
  `map_lua_event_turns_quest_finish_into_the_quest_finish_script_event`.
- `dungeon.rs`: `the_settle_notify_is_flushed_after_the_quest_updates_of_its_settle` (test
  plugins and 030's runtime harness, asserting outbox order across the deferred flush),
  `a_settled_dungeon_grants_rewards_once_per_player` and
  `a_co_op_dungeon_counts_every_player_but_grants_no_first_pass` (fixture reward rows, calling
  `dungeon_settled` directly), `a_guest_entering_while_the_host_has_a_team_gets_mp_in_mp_mode`.
- `activity.rs`: `gallery_settle_builds_a_gallery_play_settle`,
  `dungeon_settle_is_none_for_a_player_not_in_the_dungeon`,
  `a_record_holds_a_cond_state_only_while_opening`,
  `a_cond_state_exec_needs_an_opening_record_of_an_activity_listing_the_cond`.
- `item.rs`: `every_item_effect_maps_to_one_world_call`,
  `use_targets_mark_dead_avatars_and_the_chosen_guid`.
- `facts.rs`: `apply_scene_entered_records_scene_and_ownership`,
  `leaving_a_region_removes_it_from_the_facts`, `spawned_players_get_seeded_facts` (the
  `QuestFacts` rows, not built); for `WorldFacts` and `FieldAvatars`, on a bare world:
  `a_lone_owner_gets_single_player_facts`, `a_guest_puts_both_players_in_co_op`,
  `the_last_guest_leaving_writes_one_player_instead_of_removing_the_facts`,
  `a_home_owner_alone_is_in_co_op`, `a_lone_host_in_a_multiplayer_world_is_in_co_op`,
  `a_dungeon_scene_sets_in_dungeon`, `a_player_between_scenes_keeps_its_last_scene_facts`,
  `unchanged_facts_and_field_are_not_rewritten`,
  `field_avatars_list_every_players_field_in_slot_order`; through the routes:
  `entering_a_dungeon_reaches_the_facts_through_the_route`,
  `a_guest_leaving_the_world_returns_the_host_to_single_player`,
  `a_spawned_guest_resumes_the_hosts_paused_clock`,
  `a_scene_team_change_reaches_the_field_through_the_route`,
  `leaving_a_scene_drops_the_players_field_through_the_route`,
  `a_same_scene_entry_updates_the_field_on_scene_init_finished`,
  `matching_a_lone_host_into_multiplayer_puts_it_in_co_op`.
- `intents.rs`: `an_intent_for_an_unknown_guid_is_dropped`,
  `every_seam_intent_has_exactly_one_executor` (builds the stock registry),
  `a_gcg_start_match_refused_by_check_can_match_never_calls_multi`,
  `a_card_game_match_team_formed_push_reaches_on_match_formed`,
  `add_home_exp_without_a_loaded_home_is_dropped`,
  `a_non_2xx_audit_reply_is_a_status_failure`,
  `a_redirect_reply_is_a_status_failure_and_not_followed`,
  `a_rejected_other_text_is_not_sent_as_pending`,
  `an_audit_post_past_its_timeout_is_a_timeout_failure`,
  `an_unreachable_audit_service_is_a_transport_failure`, `a_born_audit_returns_the_reply_action`,
  `a_born_audit_reply_without_an_action_is_none`, `a_born_audit_that_times_out_is_none`,
  `a_transport_failure_reason_leaves_out_the_url`,
  `an_unreadable_reply_reason_leaves_out_the_url` (in `audit.rs`, a local HTTP stub),
  `the_nickname_body_carries_every_audit_data_field`,
  `start_match_copies_the_player_card_profile_into_match_player`,
  `a_gcg_confirm_timeout_removal_reaches_on_match_refused`,
  `the_calendar_push_hands_each_schedule_kind_to_its_owner`.
- `home.rs`: `home_basic_info_takes_level_and_exp_from_home_level`,
  `a_limited_shop_buy_past_the_buy_limit_is_refused_and_charges_nothing`,
  `a_limited_shop_buy_reports_the_watcher_for_the_buyer` (in `home_world.rs`, with
  `an_arrangement_update_needs_the_owners_furniture_then_applies` on the 7.2 pack), and in
  `home.rs` `a_fact_sent_while_the_home_is_unloaded_reaches_the_restored_home`,
  `the_help_offline_op_applies_once`, `the_furniture_help_kind_is_three`; the named
  `home_level_changed_reaches_the_owner_in_another_world` and
  `add_home_exp_without_a_loaded_home_is_dropped` live there too, on the runtime's directory and
  locator.
- Integration, `tests/seam.rs`, with the real plugins and no client: asserting world state, not
  packets: `a_rejected_item_use_leaves_inventory_and_hp_unchanged`,
  `a_rejected_chest_interaction_charges_nothing`,
  `a_chest_with_a_full_store_is_refused_by_check_loose_before_paying`,
  `wearing_equipment_updates_both_avatars_when_swapping`. The boss chest price is the
  `interact.rs` unit test `a_weekly_boss_chest_costs_half_for_the_weeks_first_three_claims`. The
  settled dungeon rewards case moved to a `dungeon.rs` unit test above, so the `DungeonSettled`
  route through the real plugins has no integration case; official never prices a statue with
  the weekly discount, so that case is dropped.

In-game checks live in `docs/CATALOGUE.md` under the feature each proves:

- `scene.rs`: WLD-13, WLD-15, WLD-354, ACC-192.
- `team.rs`: ACC-179, ACC-181.
- `equip.rs`: ACC-131, ACC-139, WLD-268.
- `item.rs`: CMB-12, CMB-38.
- `revive.rs`: WLD-20, CMB-41, CMB-42.
- `dungeon.rs`: DUN-39, QST-54.
- `dungeon_entry.rs`: DUN-17, DUN-23.
- `interact.rs`: WLD-233.
- `quest_exec.rs`: QST-70.
- `home.rs`, `home_world.rs`: HOM-95, HOM-99.

## References

- hk4e-sources: `gameserver/src/scene/player_scene_comp.cpp`,
  `gameserver/src/handler/scene_handler.cpp` (`onSceneTransToPointReq` calls `jumpToScene` before
  the Rsp), `gameserver/src/player/avatar/avatar.cpp`
  and `gameserver/src/player/avatar/player_avatar_comp.cpp` (avatar as creature, team),
  `gameserver/src/scene/scene_team.cpp`, `gameserver/src/item/equip_comp.cpp`,
  `gameserver/src/handler/item_handler.cpp` (`onWearEquipReq` with `FightPropGuard` and
  `RefreshAbilityGuard`), `gameserver/src/creature/fight_prop_comp.cpp`,
  `gameserver/src/player/item/player_item_comp.cpp` (item use effects),
  `gameserver/src/player/quest/player_quest_comp.cpp` (`checkAndPushQuestGroupAction`,
  `flushQuestGroupAction`), `gameserver/src/player/player.cpp` (`corotinueLoop`),
  `gameserver/src/dungeon/dungeon_scene.cpp` and `gameserver/src/dungeon/player_dungeon_comp.cpp`
  (`playerSettle`, `onDungeonSucceed` with `FinishDungeonEvent` before
  `composeDungeonSettleNotify`), `gameserver/src/gadget/chest_comp.cpp`,
  `gameserver/src/script/script_lib.cpp`, `gameserver/src/scene/scene_gallery/`,
  `gameserver/src/player/activity/player_activity_comp.cpp`,
  `gameserver/src/entity/entity.cpp` (`dropItemsForPlayers`: one roll per player),
  `gameserver/src/monster/monster.cpp` (`findDropIdCountByFallbackDropIdOrDropTag`),
  `gameserver/src/gadget/blossom_chest_comp.cpp` (`dropItems` before `subItem`),
  `gameserver/src/player/avatar/player_avatar_comp.cpp` (speed check kick,
  `disconnectSession(13)`).
- Grasscutter: `src/main/java/emu/grasscutter/server/packet/recv/HandlerWearEquipReq.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerUseItemReq.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerGadgetInteractReq.java`,
  `src/main/java/emu/grasscutter/game/systems/InventorySystem.java`,
  `src/main/java/emu/grasscutter/game/entity/EntityGadget.java`,
  `src/main/java/emu/grasscutter/game/dungeons/DungeonManager.java`,
  `src/main/java/emu/grasscutter/scripts/ScriptLib.java` (the god-object version of each crossing).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_item.proto`, `cmd_gadget.proto`,
  `cmd_dungeon.proto`, `cmd_scene.proto` (base message names used above).

## Tasks

- [x] `txn.rs`: tests, then `transact` and `Rejected` (check on `&mut World`, mechanism 5).
- [x] `mod.rs`: plugin skeleton with the skip-and-order tests.
- [x] `routes.rs` and `facts.rs`: pure translator and fact tests, then the subscribers, starting
  with the scene rows (milestone 1 needs them).
  - [x] `SceneUnlockFacts` and 071's `MatchFacts` (`facts.rs`). No `ActiveParentQuests` writer:
    quest NPCs are visible to everyone (049, human 11-26-2026), so nothing reads it. The
    `QuestFacts` rows are not built (mechanism 8 replaced them).
- [x] `intents.rs`: executor tests, then executors as each target plan lands.
  - [x] 054's `TransferPlayer`, `HealAvatar`, `AddAvatarEnergy`, `ReviveAvatar` and
    `AddServerBuff`, with `every_seam_intent_has_exactly_one_executor` over player-core's,
    player-quest's, mail's, social's and the seam's own intents and
    `an_intent_for_an_unknown_guid_is_dropped`.
  - [x] `DelServerBuff` through world-combat's exported `del_avatar_buff`.
  - [x] 045's `UseItemFromAbility`, with
    `an_ability_item_use_takes_its_count_but_never_more_than_the_bag_holds`.
- [x] `scene.rs`: `map_dest` and `map_reason` tests, then the teleport and unlock handlers;
  record their in-game items.
- [x] `monster_drop.rs`: the drop route tests, then per-owner rolls with the source's level and
  count, `split_drops`, `check_loose` and `grant`, after 017's `drop::roll` and 048's
  `spawn_world_drops`. The monster death, gadget death and HP drop routes are built.
- [x] `avatar.rs`: team handlers, `AvatarUpgradeReq` and the info hooks, after 056 and 057.
  `AvatarDieAnimationEndReq` is in `revive.rs`.
  - [x] From 056 (M4): `AvatarUpgradeReq` is built, in `equip.rs`; `WorldAvatarView` is
    registered here with the entity id only.
- [x] `revive.rs`: `AvatarDieAnimationEndReq`, `WorldPlayerReviveReq`, the die invincible
  route, the switch after a death and the entry revive's swap.
- [x] `equip.rs`, `item.rs`, `interact.rs`: integration tests first, then handlers, as
  player-core, world-combat and world-gadget land.
  - [x] `interact.rs` for M2: the handler with `reward_items` unit tests. Boss chests, statues,
    `split_drops` and the integration tests came later: a chest roll goes through 048's
    `split_drops` (`crates/open-shen-world-gadget/src/trifle.rs`), the rest is listed below.
  - [x] `equip.rs` from 056 (M4): `WearEquipReq`, `TakeoffEquipReq` and `AvatarUpgradeReq`
    handlers; no integration tests.
  - [x] `tests/seam.rs` on the 7.2 pack with fixture drop rows:
    `wearing_equipment_updates_both_avatars_when_swapping`,
    `a_rejected_item_use_leaves_inventory_and_hp_unchanged`,
    `a_rejected_chest_interaction_charges_nothing` and
    `a_chest_with_a_full_store_is_refused_by_check_loose_before_paying`.
  - [x] `interact.rs` statue path (050's official `StatueComp`) with unit tests:
    `a_statue_claim_pays_its_cost_then_grants_the_roll_once`,
    `a_statue_claim_into_a_full_bag_charges_nothing`, `a_statue_start_op_only_checks`.
  - [x] `a_settled_dungeon_grants_rewards_once_per_player`, a unit test in `dungeon.rs` on fixture
    reward rows (no 7.2 first pass reward has a reward row), with
    `a_co_op_dungeon_counts_every_player_but_grants_no_first_pass`.
  - [x] The boss chest's weekly price, as the `interact.rs` unit test
    `a_weekly_boss_chest_costs_half_for_the_weeks_first_three_claims`.
    `a_weekly_boss_statue_is_priced_with_weekly_boss_cost_and_checked_before_paying` is dropped:
    official prices only boss chests with the weekly discount, never a statue.
- [x] `dungeon.rs` after 050 and 057: player-core's `check_enter` before world-dungeon's `enter`,
  and `dungeon_records::settle` per player before `DungeonSettleNotify`.
- [x] `dungeon_entry.rs`: `DungeonEntryInfoReq` (7.2 id 23010) with its request window test.
- [x] `dungeon_entry.rs`: `GetDailyDungeonEntryInfoReq` (7.2 id 6912) over 050's
  `daily_entrances`, its in-game check on the seam index.
- [x] `quest.rs` after 058 and 059; `dungeon_entry.rs`'s tower intents after 070; `activity.rs`
  after 051 and 062.
- [x] 070's rows: `tower.rs` with the `TowerEnterLevelReq` handler, two tower executors, the
  `TowerEnterFailed` and `DungeonLeft` routes and the settle notify's tower part; the intents
  test rows.
- [x] Leaf rows (066, 067, 068, 069, 071, 072, 074, 075) in `routes.rs` and `intents.rs`,
  each behind its feature, as those plans land: 071's match intents and member routes, 074's
  match glue (`check_can_match`, `on_match_formed`, `on_match_refused`), 067's codex row, 068's
  ability cook row (built in `craft.rs`, then removed: 068 Open question 4). Built: 071's in
  `multi/matching.rs`, `seam/draft.rs` and `seam/matched_play.rs`, 074's in `multi/gcg.rs`.
- [x] 067's codex row: `seam/achievement.rs` routes `BossKilledByHate` to `record` behind
  feature-achievement.
- [x] `home.rs`: tests, then `AddHomeExp`, the `HomeLevelChanged` and `HomeShopRefreshed`
  routes, `HomeBasicInfoNotify` and the limited shop handlers, after 052 and 075 (the handlers in
  `home_world.rs`; `HomeLimitedShopInfoReq` has no base or 7.2 id, so it is not registered).
- [x] `SubmitAudit` executor and the `BornAudit` send over `RuntimeEnv::http`, with their failure
  counter, after 054.
- [x] The calendar glue's 063 call: `apply_banner_windows` from the seam's world init, each
  player's spawn and the `activity.changed` push (036's Game side).
- [x] The calendar glue's 064 call: `apply_battle_pass_windows` with the `BattlePassSeason`
  entries (`seam/shop.rs`, `multi/calendar.rs`).
- [x] The calendar glue's 062 call, after that plan is built.
- [x] Create `src/open-shen-game/src/seam/INDEX.md` with the in-game items; run the full gate.
- [x] M8 open-world tree hitting: `HitTreeNotify` (official `PlayerSceneComp::hitTree`) in
  `tree.rs`, player-core's `hit` for the cooldown and chance, the `TreeDropExcelConfigData` drop
  at `drop_pos` under `HIT_TREE_DROP`, then 075's `OBTAIN_WOOD_*` reports.

## Open questions

None.

## Progress

- [11-18-2026] (03:08:16) From 039 (world-scene core): insert `SceneLayouts` from the scene
  scripts at world init (without it no bounds check runs) and `WorldSceneConfig` from
  `[game.world]`; `set_game_time` returns `Result<(), SceneError>`; scenes spawn through
  `get_or_spawn_scene_of_kind` until the 017 scene type lands; route `SpeedKick` and
  `WorldFullKick` to a kick; executors for `lock_game_time`, `lock_weather`, the quest scene
  ranges and the tag ops, and 054's `PauseChanged` to `set_paused`. The `SceneUnlockFacts` writer
  waits for the 017 rows.
- [11-18-2026] (04:00:54) From 041 (world-scene enter): final names are `enter::can_transfer`,
  `begin_transfer(world, player, TransferDest, TransferReason) -> Result<TransferStart, Retcode>`,
  `can_change_team`, `can_change_equip`, `check_point_reach`, `announce_point_unlock`, and events
  `EnteredScene`, `LeftScene`, `TransferFinished`, `TransPointUnlocked`, `CrossWorldTransfer`,
  `SceneInitFinished`, `SceneEnterDone`, `AvatarSwitched`, `SceneTeamChanged` in `events`. The
  four enter-scene handlers and `leave_world` on `PlayerPhase::Leaving` are registered by the
  crate. Preset `aoi::VisionTable::from_rows` from the vision overlay once 017 and 018 add it;
  without it no ranged entity is ever seen.
- [11-18-2026] (04:02:58) From 039 (world-scene time): `time::set_game_time` now returns `()` and
  does nothing while the game time is locked; `force_set_game_time` ignores the lock (official
  `setGameTime` and `forceSetGameTime`).
- [11-18-2026] (04:09:03) Phase 1 on `feat/game-seam`: every crossing whose two sides are on main.
  Built: `open-shen-world-scene` and `open-shen-player-core` as workspace dependencies of the game
  crate; `seam/mod.rs` (`PLUGIN` `game-seam`, which adds both core plugins before its own rows),
  registered last by `main.rs` after world-scene, player-core and the login plugin; `routes.rs`
  (`SpeedKick` to `CloseReason::CheckMoveSpeed` on the disconnect path, `WorldFullKick` to
  `LeaveReason::Kick(ServerKick)`, `PlayerEvent` `PauseChanged` to `set_paused`); `intents.rs`
  (`SubmitAudit`: the request built on the world task, the account from 031's locator and the
  region from the broker in a `defer`, the `POST` on a task the worlds' shutdown token cancels);
  `audit.rs` (`AuditCallout`, the body, `submit`, `born_action`, the failure counter); 030's
  `preset.rs` (`WorldPreset` with `WorldSceneConfig` from `[game.world]`, `AuditRules` from
  `[game.audit]`, `DailyRules` from `[game.daily]` with the 4 am reset kept, `AuditCallout`, and
  `SceneLayouts` copied from every `Scene/<id>/scene<id>.lua` at pack load, only those scripts
  compiled), `RuntimeEnv::preset` and `RuntimeEnv::http`. `StaminaRules` has no config section:
  player-core fills it from the pack's const values in its own `init_world`. Agent picks: queue
  keys stay 054's `nickname`, `signature`, `born_nickname` (official 3.4 uses `hk4e_nickname` and
  `hk4e_signature`); the born body has empty current texts and `auto_pass_time` 0; a born reply
  that is not JSON is `None` and not counted. Left as seams for phase 2, each needing a plan not
  on main:
  - 039's quest executors (`LockGameTime`, `LockWeather`, `SetGameTime`, `SetSceneTag`,
    `ChangeLevelTag`, `SetWeatherArea`, `RegisterQuestSceneRange`, `UnregisterQuestSceneRange`):
    the world calls exist, the intents are 059's `player_quest::intent`; `set_scene_tag`,
    `change_level_tag` and `set_weather_area` are also not built in 039 yet.
  - Routes: `LeftQuestSceneRange`, `GameTimeChanged`, `GameHourPassed` (058, 059);
    `StaminaLimitChanged` (042); `EnteredScene`, `LeftScene`, `TransPointUnlocked`,
    `SceneInitFinished` (041); the `SceneUnlockFacts` writer from 057's `SceneLocked`,
    `SceneUnlocked`, `ForceChanged`; `ActiveTeamChanged` and `CurrentAvatarChanged` to
    `FieldAvatars` (057).
  - 054's intents: `TransferPlayer` with `map_dest` and `map_reason` (041 `begin_transfer`);
    `HealAvatar`, `AddAvatarEnergy`, `ReviveAvatar`, `AddServerBuff`, `DelServerBuff` (042, 043);
    `EnterDungeon` (050); `SendMail`, `SendOverflowMail` (065, 036). `RequestSave` is 031's
    (`save_now`), not this plan's, and has no executor on main either.
  - The `AuditResult` offline op handler: 015's `OfflineOp` proto, `OfflineOpKind` and
    `OfflineOpHandler` and 022's `GameBuilder::offline_op` are not on main.
  - `born_action` has no caller until 031's born handler and 054's `born.rs` exist.
  - `PauseChanged` has no emitter until 054's `PlayerSetPauseReq` (waits on 057's `WorldFacts`).
  - `InfoHooks::team_avatar` and `WorldAvatarView` (041, 056); `ActiveParentQuests` (040, 058);
    `WorldFacts`, `FieldAvatars` and the scene, team and avatar handlers (041, 056, 057);
    `ProcessResources` (no consumer yet); `crossings_for_missing_plugins_are_skipped` and
    `seam_subscribers_run_after_same_side_subscribers` wait for the first gated crossing.
- [11-18-2026] (12:10:51) Phase 1 review fixes, written into the design above, on `feat/game-seam`
  with main merged in. `SpeedKick` now leaves through `LeaveReason::Kick` with no reconnect hold.
  `stock_registry` in `lib.rs` holds the stock plugin list, the seam last, for `main.rs` and its
  test. `load_config` refuses a `[game.audit]` url that is not `http` or `https` and
  `timeout_ms = 0`. The queue keys are the official `hk4e_nickname` and `hk4e_signature` (the
  earlier agent pick for 054's guessed keys is withdrawn; `born_nickname` stays, with no official
  queue). The other pending text is sent only while it is waiting, the audit client follows no
  redirect, a failure logs the transport cause chain, an unreadable born reply logs `warn!`,
  shutdown waits out the `POST`s in flight on `RuntimeEnv::audits`, and a pack whose scripts
  cannot be read starts with no scene bounds instead of failing. Checked against hk4e-sources and
  not built: a retry of a failed `POST` (official `asyncNicknameSignatureAuditRequest` only logs
  the failure) and `lang` from the client language (official reads the audit config's
  `language`). Not built: refusing `auto_pass_hours = 0`, which has a defined meaning (every text
  passes at the next check). Also not built, since `open-shen-resources` has no public filtered
  read: loading only the scene meta scripts; `read_scripts` still reads every script once at
  start. Corrections to the phase 1 entry: 054's `born.rs` is on main, so only 031's born handler
  blocks `born_action`; world-scene's `InfoHooks::team_avatar` and 056's `avatar_info` are both on
  main, so that hook is buildable and left to phase 2 with `WorldAvatarView` (041). The all-in-one
  `stock_game` in `src/open-shen` still registers only the login plugin; it should call
  `stock_registry`, and 022's `game` feature should pull world-scene and player-core.
  `a_route_for_a_player_outside_this_world_does_nothing` is written for the two kick routes. The
  `PauseChanged` in-game check now names 054's `PlayerSetPauseReq` as its prerequisite.
- [11-18-2026] (12:13:57) From 041 (world-scene enter): any login needs `SceneLayouts`, not only
  the bounds check: a fresh account resumes at scene 3's born point, and without that scene's
  layout `begin_login_enter` answers `NOT_FOUND_CONFIG`. `begin_transfer` now spawns the
  destination scene and can answer its scene error's retcode.
- [11-18-2026] (12:20:45) Second review fixes on `feat/game-seam`: shutdown waits for the audit
  `POST`s in flight for at most `save_drain_timeout_ms`, tested by
  `the_audit_drain_gives_up_at_the_save_drain_deadline` in `lib.rs`; a logged transport or born
  reply failure leaves out the url; the born timeout test bounds the elapsed time on both sides;
  the `LeaveReason::Kick` doc names the world-scene kicks.
- [11-18-2026] (13:11:45) Phase 2 (M1) on `feat/game-seam-login`. Built: `avatar.rs` registers
  `InfoHooks::team_avatar`, filling `SceneTeamAvatar.avatar_info` from 056's `avatar_info` only in
  multiplayer, as official `SceneTeamAvatar::toClient` does (test
  `the_team_avatar_carries_avatar_info_only_in_multiplayer`); `born_action` now has its caller,
  031's `login/born.rs`; 030's `preset.rs` presets `VisionTable` from 017's `VisionRows` through
  `vision_table` (each row through `VisionLevel::from_name`, an unknown name refused as
  `VisionError::UnknownLevel`, a missing level or zero width as 040's `AoiError`), and a bad or
  missing overlay refuses the game's start (agent, after 040: the official server refuses to start
  without its vision config); `SceneLayouts` come from 016's new `read_scene_meta_scripts`, so the
  pack's other scripts are no longer read. Not built, each waiting on a plan not on main:
  `WorldAvatarView` (056 has not added it, and world-combat does not exist, so nothing world-side
  fills `AvatarInfo` yet); the `FieldAvatars` and `WorldFacts` writers (057 has neither); the
  `SceneUnlockFacts` writer (057 emits no `SceneLocked`, `SceneUnlocked` or `ForceChanged`; the
  login needs none, since the main scene is unlocked without facts); `TransferPlayer` with
  `map_dest` and `map_reason` (nothing pushes it at M1); the rest of phase 1's list below.
- [11-18-2026] (13:29:18) Phase 2 review fix on `feat/game-seam-login`: the game now refuses to
  start when `read_scene_meta_scripts` fails or the layouts lack scene 3, the big-world main scene
  (`preset::require_main_scene`, `GameError::MainScene`, test
  `layouts_without_the_main_scene_refuse_the_start`). This withdraws the phase 1 pick of
  12:10:51 (start with no scene bounds): since the login enters the scene, such a server answered
  every new account `NOT_FOUND_CONFIG` and kicked it, and official `LuaConfigMgr::loadAllScript`
  fails the start when `loadAllSceneScript` fails. A scene other than 3 whose meta script fails
  still only loses its bounds.
- [11-18-2026] (13:37:46) Second login review fix on `feat/game-seam-login`: any scene meta script
  that fails to build a layout now refuses the start (`SceneScriptError::Broken` naming each scene,
  `GameError::SceneScripts`, test `any_broken_scene_meta_script_refuses_the_start_naming_each`), as
  official `loadAllSceneScript` returns -1 after a config error in any scene it iterates. This
  replaces the 13:29:18 rule that only scene 3 refused; all 2340 meta scripts of the 7.2 pack
  build. Official also iterates every `SceneExcelConfigData` scene and fails on a missing script
  file; here only a missing scene 3 refuses.
- [11-18-2026] (14:19:57) Pulled forward from 042 on `feat/game-avatar-entity-props`, so the M1
  field avatar reaches the 7.2 client with its HP, max HP and level: `avatar.rs` registers an
  `InfoHooks::entity` hook, `avatar_entity_props(&World, Entity, &mut SceneEntityInfo)`, which on
  an entity with player-core's `AvatarCore` sets `prop_list` to the one `PROP_LEVEL` (4001) pair
  and `fight_prop_list` to player-core's `fight_prop_map(PropSources)` in prop order, as official
  `Creature::toClient` (`appendIntPropValue(PROP_LEVEL)`, then `getFightPropValueList` without the
  ability layer); Grasscutter's `EntityAvatar.toProto` sends the same two lists. Any other entity
  is left alone. A unit test covers the two lists and the non-avatar case; the client showing them
  is an in-game check. No weapon hook: the field weapon has no `SceneEntityInfo` of its own, only
  `SceneAvatarInfo.weapon`. This is a read-only snapshot with `CUR_HP` at `MAX_HP`; 042 owns live
  fight props. When world-combat lands, its own `InfoHooks::entity` hook takes over
  `fight_prop_list` and this hook keeps only the `PROP_LEVEL` pair, so one writer fills the list.
- [11-18-2026] (16:28:34) Review fixes on `feat/game-avatar-entity-props`: the `PROP_LEVEL` pair
  now comes from player-core's new `level_prop_pair(&AvatarCore) -> PropPair`, built on the same
  `AvatarProp::Level` as `AvatarInfo.prop_map`, so the seam holds no prop id of its own. The two
  in-game checks on `avatar.rs` now name what the hook changes on screen (the field HP bar's
  numbers, the co-op party list HP bar) instead of a gate log or the party bar level.
- [11-18-2026] (16:31:52) Second review fix on `feat/game-avatar-entity-props`: neither in-game
  check on `avatar.rs` can tell the entity hook apart yet. `AvatarDataNotify` and, in co-op,
  `SceneTeamAvatar.avatar_info` already carry the same `fight_prop_map` with `CUR_HP` at `MAX_HP`,
  so the field HP bar and the co-op party list may draw from `AvatarInfo` alone. Both checks stay
  as client sanity checks; the one that proves `fight_prop_list` reaches the client is a damage
  check, which waits for 042's live `CUR_HP` and replaces this hook's half of the list.
- [11-18-2026] (18:21:04) From 048 (human answer): a chest reward goes through `check_loose`, then
  `grant`; a full bag refuses the interaction before `apply` and the chest stays closed. Written
  into the worked example; `interact.rs` is not built yet. The game now registers world-gadget's
  and script's plugins, so the M2 gadget in-game checks wait only on this handler.
- [11-18-2026] (19:32:41) `interact.rs` built (`feat/game-gadget-interact`), as the worked example:
  `plan`, then 048's `record_distance` whatever `plan` answered, `check_cost` on the plan's cost,
  the reward to items (`Drop` through `drop::roll` with the plan's count and the player's
  `PlayerLevel`, `Items` as planned), `check_loose` with `GADGET_INTERACT`; then `pay`,
  `interact::apply`, `grant`. The response carries the request's `gadget_entity_id`, `gadget_id` and
  `op_type`, the plan's interact type (`NONE` after a refused plan) and the retcode. The handler
  registers only when world-gadget is in the registry. Deviations: no `txn.rs` (`check_loose` takes
  `&mut World` to send its notify, so the check half cannot be a `&World` closure; the handler
  orders the steps itself); every item is granted direct, since 048's `split_drops` and
  `spawn_world_drops` are M3; `ItemLimit` is not applied (055 has no output limits). Not built: the
  open-world boss chest cost (057), the statue path (050),
  `a_rejected_chest_interaction_charges_nothing` and
  `a_chest_with_a_full_store_is_refused_by_check_loose_before_paying`, which need a gadget in a game
  world harness; the full-bag order is an in-game check. The `InteractPlan` field names here already
  follow 048. In-game checks recorded unticked in `src/open-shen-game/src/seam/INDEX.md`.
- [11-18-2026] (19:48:10) Self-review fix: a `Drop` reward whose drop id the pack lacks answers
  `GADGET_INTERACT_COND_NOT_MEET` before any check (agent, as 048's unresolved `drop_tag` rule),
  since opening records a one-off chest for good and the 7.2.0 pack has no drop overlay yet; test
  `a_drop_the_pack_lacks_refuses_instead_of_opening_empty`. 017's accessor is `ResourcePack::drops`,
  not `drop`, which through `GameData`'s `Arc` resolves to `Drop::drop`.
- [11-18-2026] (20:01:17) Review fixes to `interact.rs`: a roll that ends in 017's new `DropError`
  (missing root, unknown child, node count, random type) answers `FAIL`, as official, replacing
  the missing-drop check and its `GADGET_INTERACT_COND_NOT_MEET` (test
  `a_failed_roll_refuses_with_fail_instead_of_opening_empty`). A drop whose `reachable_items`
  include an item `classify` refuses answers `GADGET_INTERACT_COND_NOT_MEET` before the roll, so
  an artifact chest refuses every time instead of whenever the artifact comes up (agent; test
  `a_drop_that_can_reach_an_item_this_server_cannot_grant_refuses_whatever_the_draw`). The reward
  is checked and granted under `OPEN_CHEST` or `GATHER` (official), the cost stays
  `GADGET_INTERACT`; gathered items take the strict `check_grant`, as official `GatherComp`
  (deviation from 048's plan text, which named `check_loose`). Correction to the 19:32:41 line:
  the worked example's `Reward(id)` is not one of 048's variants; it is now marked M3.
- [11-18-2026] (20:17:08) Review fixes to `interact.rs`: furniture now reaches the pre-roll check
  (017's new `FurnitureRow`), so a chest that can roll furniture refuses every time instead of
  only on the draw. The strict or loose bag check is chosen in `check_reward`, tested with a gather
  past a stack limit that a chest takes.
- [11-18-2026] (19:50:05) From 031 (login save): `RequestSave` now has its executor,
  `save::cadence::request_save`, registered in `seam/intents.rs`.
- [11-18-2026] (20:36:45) Chest drop tags (`feat/resources-drop-tags`): 048's `chest::reward` now
  resolves a `drop_tag` through 017's `ChestDrops`, so `interact.rs` rolls tag chests with the
  row's drop and count; nothing in this file changed but its test pack literal. On the 7.2.0 pack
  most Mondstadt common chests can reach a 1-star artifact, so the pre-roll check still refuses
  them with `GADGET_INTERACT_COND_NOT_MEET` until 055 grants artifacts; search points and chests
  whose drop reaches only items 055 grants roll and grant.
- [11-18-2026] (21:40:00) `interact.rs` answers env animals (049): `reward_reason` gives
  `MONSTER_ENV_ANIMAL` and `check_reward` the strict `check_grant`, as official
  `MonsterEnvAnimalComp::interact` (`checkAddItemBatch`); a monster that is not an env animal now
  answers `FAIL` from 048's `plan` instead of `ENTITY_NOT_EXIST`.
- [11-18-2026] (21:43:01) From 055 (`feat/player-core-reliquary-furniture-grant`): `classify` now
  knows furniture and every artifact the pack's weights can roll, so the pre-roll check in
  `interact.rs` passes a drop that can reach them and only refuses one that can reach an
  unrollable artifact or a `useOnGain` material; no seam code changed, its test pack and the
  pre-roll tests did (`a_drop_that_can_reach_an_artifact_or_furniture_rolls`). The 7.2.0 pack
  now carries 018's drop and reliquary weight overlays, so Mondstadt common chests pass it.
- [11-18-2026] (22:52:21) From 048 (`fix/world-gadget-chest-official-drop`, human: follow
  official): `act` now grants before world-gadget's `apply`, since official `ChestComp`,
  `GatherComp` and `MonsterEnvAnimalComp::interact` add the items before the die event, so the
  order to the player is cost notifies, grant notifies, `GadgetStateNotify`, the death and
  disappear, quest updates, `GadgetInteractRsp`; the worked example's apply step and its `Order:`
  line still name the old order. A chest's `Drop` count is now 1 for a `chest_drop_id` (the
  script's `drop_count` is the death drop's) or the tag row's, and a chest with neither id nor
  resolvable tag answers `FAIL` from 048's `plan`. Wiring only, no seam test; the chest in-game
  check in `seam/INDEX.md` now reflects the seeded pack.
- [11-19-2026] (00:09:40) World drops (`feat/world-gadget-drop-items`), written into the
  interaction steps above: a chest roll goes through 048's `split_drops`; `check_loose` skips
  ground and shown lines `classify` refuses; `grant` takes only `bag_items`, each with a
  `DropHintNotify`; the other lines spawn as trifles from the chest's `drop_origin` before
  `apply`. A picked trifle takes `check_grant` and `grant` under its own reason (`TRIFLE` as the
  fallback), less a `useOnGain` material. The pre-roll refusal now covers only unclassified bag
  landings. `[game.world.drop] max_split_count` reaches the world as 048's `DropConfig` through
  the preset. 6 seam tests added or reworded, seen failing on `todo!()` stubs; no integration
  test of `act`. `drops.rs`, the death and monster drop route, is still not built.
- [11-19-2026] (00:30:43) Review fixes from 048 (`feat/world-gadget-drop-items`), written into
  the interaction steps above: an auto-pick chest grants its whole roll when `check_grant`
  passes, and the pre-roll refusal exempts only `useOnGain` materials and coins 131 and 145 on
  the ground. 3 seam tests added or reworded, seen failing first.
- [11-19-2026] (01:36:10) From 056 (`feat/player-avatar-progression`): `WearEquipReq`,
  `TakeoffEquipReq` and `AvatarUpgradeReq` are built in `seam/equip.rs`, so do not register them
  again; `AvatarUpgradeReq` sits there, not in `avatar.rs` as the layout above says, beside the
  other two player-core crossings. The equip handlers follow official order: `isCurAvatarOnScene`
  (`AVATAR_NOT_ON_SCENE`, 103) through the seam's private `cur_avatar_on_scene`, then
  `findFormalAvatar` (`CAN_NOT_FIND_AVATAR`, 104). world-scene's `can_change_equip` is not used:
  it answers `CUR_SCENE_IS_NULL` or `IN_TRANSFER` from `can_transfer`, not official's 103, and the
  equip worked example's step 1 is stale on that point. `AvatarEquipChangeNotify` is sent by the
  seam to the world, the weapon entity id from `OnField.weapon_id`, until 048's
  `respawn_weapon_gadget` exists. `seam/avatar.rs` registers 056's `WorldAvatarView` with the
  avatar's `InScene` entity id; `fill_info` waits for world-combat.
- [11-19-2026] (02:12:00) From 042 on `fix/world-combat-login-props`: `seam/avatar.rs` inserts
  056's `WorldAvatarView` with `world_avatar_fields`: world-combat's `saved_view` while a loaded
  state waits for the first recalc, then `client_map` once the avatar is summed (max HP above 0)
  and its `Life` state, so both a fresh and a held login's `AvatarDataNotify` carry the current
  HP (`a_saved_player_logging_in_gets_its_saved_avatar_hp_after_the_burst` and
  `a_held_player_logging_in_again_gets_its_live_avatar_hp_after_the_burst` check it).
  The `entity_id` half is not built. In-game check recorded unticked on `avatar.rs` in the seam
  index; not run.
- [11-19-2026] (04:44:35) Drop route on `feat/world-combat-gadget-hp-drop-tags`: `monster_drop.rs`
  gains the tag fallback (`script_drop`, pure, 3 tests seen failing on a `todo!()` stub),
  `check_loose` per owner on the bag-checked lines (`interact.rs`'s `bag_checked`, shared), and the
  `GadgetDied` route: count 1, scene owner's level, `GADGET_DIE`, born `GADGET`. No `drops.rs` or
  `DropLevel`; the two routes stay in `monster_drop.rs`.
- [11-19-2026] (04:51:14) Revive crossing built on `feat/world-combat-revive` in `seam/revive.rs`:
  `WorldPlayerReviveReq` (7.2 id 21369, recovered from the 7.2 client) through `rebornTeam`;
  `AvatarDieAnimationEndReq` through 043's `after_die_animation`, then for a dead team outside a
  dungeon the team revive when `revivable_after_all_dead`, else `WorldPlayerDieNotify` with the
  murderer's monster or gadget id; a `TransferFinished` route calling `start_die_invincible` after
  an all-dead entry. Waiting on 057: `is_point_unlocked` (the seam passes `|_| false`, so the team
  revives at the born point) and `switch_current` (a death with others alive does not switch).
  Not built: dungeon deaths (050), `TeamDeadEvent`. Not run in-game.
- [11-19-2026] (05:15:00) Review fixes on `feat/world-combat-gadget-hp-drop-tags`: the `GadgetDied`
  route rolls at each owner's level, not the scene owner's (official `dropItemsForPlayers` reads
  the receiving player's level), correcting the line above. The drop route design, layout, tests
  and task now name the built `monster_drop.rs`.
- [11-19-2026] (05:43:31) Revive review fixes: `WorldPlayerDieNotify` names the murderer 043 now resolves as
  official `getDieInfoFromAttacker` (a gadget's owner), and the revive point is any official trans
  point class of type `NORMAL` or `TOWER` in every scene kind (041). Also waiting on 057: the
  entry revive's appear avatar swap. Layout and the `AvatarDieAnimationEndReq` text now name
  `revive.rs`.
- [11-19-2026] (06:24:30) Revive and team wired on `fix/game-revive-team-switch`, against official
  3.4. `AvatarDieAnimationEndReq` with others alive fields 043's `OthersAlive` avatar through
  057's `replace_current` (a refusal answers its retcode, official -1). The seam fills 043's new
  `ReviveHooks::set_current` with the same call, so the entry revive's swap writes `ActiveTeam`
  through player-core. `rebornTeam` passes `is_point_unlocked` over the world owner's points in
  the player's scene, so a team wipe revives at the nearest unlocked waypoint instead of the born
  point. Not built: `reborn_pos` (official moves both avatars there when the scene accepts it;
  ours appear where the dead one stood) and `VISION_REPLACE_DIE` (world-scene's switch sends
  `VISION_REPLACE`). In-game checks recorded unticked in `seam/INDEX.md`.
- [11-19-2026] (09:30:00) From 059's review fixes: `GroupTriggerFired` raises `TRIGGER_FIRE` with
  the `TriggerExcelConfigData` id (official `findSceneTriggerId`, nothing when there is none);
  `QuestFacts` replaced by `WorldReads` is recorded as an agent pick pending a human ruling.
- [11-19-2026] (06:44:12) From 061 (player-watcher): `seam/watcher.rs` routes into
  `open_shen_player_watcher::feed`: `QuestStateChanged` (finished) as `QuestFinished` and
  `ParentQuestStateChanged` (finished) as `ParentQuestFinished`, both only with player-quest
  present; `MonsterDied` to its `killer` as `MonsterKilled { group_id, config_id }`;
  `EnteredScene` as `SceneEntered` (dungeon or not); `AvatarDied` with a monster killer as
  `AvatarKilled { describe_id }`. `ParentQuestStateChanged` is a new crossing row. The
  `WatcherFinished` route to `finish_raw` waits for 045 to raise the event.
- [11-19-2026] (07:21:55) Watcher review fixes: the `QuestStateChanged` entry names its
  player-watcher route and `ParentQuestStateChanged` has its own entry; `AvatarDied` resolves a
  gadget killer to its top owner and reads official `getCreatureDescribeId`.
- [11-19-2026] (11:28:41) `BossKilledByHate` also feeds player-watcher (`seam/watcher.rs`):
  `WatcherEvent::BossKilledByHate { monster_id }` for every uid in `uids`, for the
  `BATTLE_FOR_MONSTER_DIE_OR` and `BATTLE_FOR_MONSTER_DIE_AND` watchers (`fix/m3-followups`).
- [11-19-2026] (12:35:12) 039 knock-on from `feat/world-scene-weather-areas`: world-scene's
  `set_weather_area` is removed, so no executor will call it. Weather areas are per scene
  (`open_weather_area`, `close_weather_area`); 045's `ChangeEnviroWeather` needs a climate setter
  on the scene's weather area (039, not built).
- [11-19-2026] (19:56:00) 049 M6 (`feat/world-gadget-mp-rescale`), edited in place: the 049
  dependency line adds `rescale_monsters`, and the `PlayerJoinedWorld`/`PlayerLeftWorld` route
  names the second subscriber, `routes::register_gadget`, gated on world-gadget.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#drop-trees`, `079#monster-drop-tags`, `079#item-output-limits`.
- [11-20-2026] (00:52:18) Human decision: `WorldReads` is accepted as an eighth crossing
  mechanism (001 section 5, **Reads**); the scope, the module layout note and a "Mechanism 8:
  reads" section say so, and the agent pick wording on the `GameTimeChanged` route and the fact
  cache list is dropped.
- [11-20-2026] (02:31:16) New routes on `feat/player-quest-opening-chain`: `SkillSucceeded` and
  `AvatarSkillStarted` to the quest `Skill` trigger, a dungeon scene's `EnteredScene` to
  `EnterDungeon`, `DungeonSettled` to `FinishDungeon` or `FailDungeon` per settled player,
  `WorldReads::cur_dungeon`, and the quest intents `FillCurAvatarEnergy` and
  `ChangeAvatarElement`; `WorldAvatarView` gains the avatar's scene reader.
- [11-20-2026] (03:22:26) `seam/quest_entity.rs` on `feat/game-quest-entity-requests`: the
  `QuestCreateEntityReq`, `QuestDestroyEntityReq` and `QuestDestroyNpcReq` handlers (058's "seam
  handler calling this crate's checks"), registered with player-quest, world-group and
  world-gadget, spawning through world-gadget's `spawn_npc`, `spawn_monster`, `spawn_gadget` and
  `spawn_trifle`; a `Leaving` hook removes the entities a player created. Design and tests in 059.
- [11-20-2026] (05:50:01) `save::hold` calls `seam::destroy_created` when the seam is registered,
  so a disconnect inside the reconnect grace removes the entities a player created at once, as
  official `onDisconnect` does. Design in 059.
- [11-20-2026] (03:14:58) On `feat/game-pathfinding-enter-scene`: `pathfinding.rs` answers the
  two requests the 7.2 client sends on every scene entry, `PathfindingEnterSceneReq` (2375) with
  `PathfindingEnterSceneRsp` (2340) and `ToTheMoonEnterSceneReq` (6191) with
  `ToTheMoonEnterSceneRsp` (6179), both `SUCC`. Official 3.4 answers them from its pathfinding and
  tothemoon services: retcode 0 once the scene's nav data is loaded for the player; with none,
  `PathfindingEnterSceneRsp` carries 6001 `RETCODE_PATHFINDING_DATA_NOT_EXIST` and
  `ToTheMoonEnterSceneRsp` -1. `SUCC` is kept on purpose, as the task asked, until the 7.2
  client's handling of a failed retcode is recovered. No unit test: there is no logic beyond the
  reply. 6949 stays unmapped: official 3.4's gate builds `PathfindingPingNotify` and
  `ToTheMoonPingNotify` itself from each `PingReq` and the client never sends them, and 009
  already names 6949 a widget request.
- [11-20-2026] (03:29:47) Review fixes on `feat/game-pathfinding-enter-scene`: `pathfinding.rs`
  also answers `QueryPathReq` (2302) with `QueryPathRsp` (2377) and `ToTheMoonQueryPathReq` with
  `ToTheMoonQueryPathRsp`. `QueryPathReq` is answered on every client; `ToTheMoonQueryPathReq`
  only on v65, v66 and v70, so a 7.2 client told `SUCC` on entry may still wait on it. Official
  walks the scene nav mesh or voxel data (`079#scene-nav-data`); here both echo `query_id` and
  answer `SUCC` with corners `[source, first destination]`, as Grasscutter and AstaPS do, once
  official's type and destination checks pass (next line). Unit tested: the two reply builders.
  The 7.2 version dump maps no `ToTheMoonQueryPathReq`; AstaPS's 7.2 opcode table names 6111 as
  the candidate cmd id, unconfirmed against the maintainer-supplied 7.2 version dump. The
  scene-entry in-game check now needs the replies in the gate trace, and a monster pathing check
  is added.
- [11-20-2026] (06:06:57) Second review fixes on `feat/game-pathfinding-enter-scene`: both path
  queries now branch on `query_type` before any path, as official 3.4 does. `QueryPathReq`:
  `NORMAL` needs exactly one destination and `FIRST_CAN_GO` at least one, else 6002
  `RETCODE_PATHFINDING_DESTINATION_NOT_EXIST`; any other type, `NONE` included, gets -1.
  `ToTheMoonQueryPathReq`: any type but `NORMAL` gets -1; an unset destination is read as the
  origin, as official reads it. Both failures echo `query_id` with status `FAIL`. The 7.2
  version dump confirms `query_type` as field 9 and adds `OPTION_FIRST_CAN_GO_SUCCESS_ONLY` (3),
  which official 3.4 lacks and so answers -1. Unit tested: one case per branch. The monster
  pathing check now looks for an unanswered unknown cmd 6111 instead of `ToTheMoonQueryPathReq`
  by name.
- [11-20-2026] (08:40:05) New on `feat/player-quest-slice-b-part-2`: the quest intents
  `ReviveTeam` (059) and `TransferToScenePoint` (060) in the intent list, and
  `WorldReads::own_world` (the seam's `quest_exec::own_world`), which fails the talk exec outside
  the player's own world.
- [11-20-2026] (08:39:05) On `fix/proto-v72-batch-3`: 009 maps `ToTheMoonQueryPathReq` to 6111
  on 7.2, and base gained its 7.2 option `FIRST_CAN_GO` (2) and `destination_pos_list` (7.2
  field 10), which official 3.4 lacks. `pathfinding.rs` answers that option like `QueryPathReq`'s
  `FIRST_CAN_GO`: a straight line to the first listed destination, or 6002
  `RETCODE_PATHFINDING_DESTINATION_NOT_EXIST` on an empty list. Unit tested: both branches. The
  monster pathing check now looks for each 6111 request answered on 6156 by `query_id`.
- [11-20-2026] (16:11:39) On `feat/game-seam-world-facts`: `facts.rs` keeps 057's `WorldFacts`
  and `FieldAvatars` true (design under mechanism 6 and the route list), so `in_mp()` now holds in
  co-op and the co-op team, the co-op clock and the quest co-op paths run. `mod.rs` gains
  `crossings_for_missing_plugins_are_skipped` (`GameBuilder::new` lacks the dungeon and gadget
  handlers the stock build has) and `seam_subscribers_run_after_same_side_subscribers` (a
  world-side `EnteredScene` subscriber still sees the old `WorldFacts`). `facts::register` runs
  first in the seam's build, so the quest and watcher routes read fresh facts. Agent picks: the
  `debug!` listing of skipped crossings is not built; `ActiveTeamChanged` and
  `CurrentAvatarChanged` are not routed, as `SceneTeamChanged` carries the field change. Not
  built: the `SceneUnlockFacts` writer (no `SceneLocked` or `SceneUnlocked` event yet). Known
  gap: `WorldFacts` has no world mode, so once 071 calls `set_world_mp_mode`, a host alone in a
  matched multi world reads single where official `isInMpMode` reads co-op; home worlds raise no
  leave event, so a visitor leaving a home keeps the owner's `players` until the next refresh
  (home visits are not built).
- [11-20-2026] (16:32:47) Review fixes on `feat/game-seam-world-facts`: 057's `WorldFacts` gains
  `world_mp` (a home world, or a `WorldMode::Multi` world) and `in_mp()` folds it in as official
  `PlayerMpComp::isInMpMode`, so the earlier known gap is closed: `set_world_mp_mode` calls
  `facts::refresh` after turning the world multi, and a matched host alone, or a home owner alone,
  reads co-op. `facts::refresh` also follows `SceneInitFinished`, so a same-scene entry that shrinks
  the field updates `FieldAvatars`. Unit tested: both new `world_mp` cases on a bare world, and
  the `SceneTeamChanged`, `LeftScene`, `SceneInitFinished` and `set_world_mp_mode` paths through
  the registry. The skipped-crossing `debug!` listing is dropped from the design (agent pick).
- [11-20-2026] (16:55:34) Second review fixes on `feat/game-seam-world-facts`: the guest-leaving
  test now puts the world in multi first and asserts `world_mp` clears after the last guest
  leaves. The seam index swaps the resonance check (nothing reads `FieldAvatars` until 057's
  resonance rebuild) for a matched-host and a home-owner clock check. 054 and 033 now describe
  `in_mp()` with `world_mp` and the refresh after `set_world_mp_mode`.
- [11-20-2026] (22:22:15) `txn.rs`, the 054 executors and the seam integration suite
  (`feat/game-seam-transfer-txn`). `transact` takes its check on `&mut World`: 055's
  `check_grant` and `check_loose` send their own exceed notify, so the `&World` closure first
  designed could not hold a bag check (the 19:32:41 deviation); the scene handlers stay outside
  it, since `begin_transfer` and `unlock_point` can still refuse after their checks. Nothing
  calls `transact` yet. Executors for `TransferPlayer` (`map_dest`, `map_reason`, then
  `begin_transfer`, a refusal logged at `warn!`), `HealAvatar`, `AddAvatarEnergy`,
  `ReviveAvatar` and `AddServerBuff`, each on an `Avatar` its guid names; agent picks:
  `PropChangeReason::NONE` for the energy and `HpReason::AddRevive` for the revive.
  `DelServerBuff` has no executor (world-combat's `del_avatar_buff` is private). Nothing pushes
  these intents yet, so they carry no in-game check. `tests/seam.rs` runs on the pack named by
  `OPEN_SHEN_TEST_PACK` with fixture drop rows, since drops are server-only data; the chest
  refusal is a failed roll (`FAIL`), as a drop line naming no item or row answers.
- [11-20-2026] (22:36:57) Review fixes on `feat/game-seam-transfer-txn`. `map_reason` sends a
  `Quest` transfer as `QuestRollback`, replacing the agent pick `Lua`: 058's rollback is
  official `movePosAfterRollbackQuest`, which enters with `ENTER_REASON_QUEST_ROLLBACK`, while
  official uses `ENTER_REASON_LUA` only for activity transfers. The executor test heals a weapon
  guid and an unknown one and sees neither land; the exactly-one test also covers mail's,
  social's and the seam's own intents and asserts `DelServerBuff` still unexecuted. The
  `del_avatar_buff` owner is 043 and the secs precedent 045's action, not 042 and 044.
- [11-21-2026] (00:46:17) `interact.rs` claims reward statues through 050's `statue` (cost check, the roll, a
  bag check, then pay and grant under `DUNGEON_STATUE_DROP`); `dungeon.rs` runs player-core's
  level check and 050's candidate team checks before `enter`, settles each player's dungeon
  records before `DungeonSettleNotify`, and sends `DungeonCandidateTeamInfoNotify` on
  `CandidateTeamChanged`. `DungeonEntryInfoReq` has no 7.2 id, so `dungeon_entry.rs` waits.
- [11-21-2026] (02:01:25) `dungeon.rs` refuses a dungeon entry from anyone but the world owner
  with `MP_IN_MP_MODE` before 050's candidate team checks, as official `enterDungeon`; the
  reconnect hold takes the player off the candidate team (050's `on_disconnect`). The Tests
  section now lists the dungeon settle cases where they were built.
- [11-21-2026] (02:25:57) `dungeon.rs` runs world-dungeon's `check_enter` on the lone requester
  before the team, so a co-op guest gets `DUNGEON_CANNOT_ENTER_PLOT_IN_MP` before
  `MP_IN_MP_MODE`, as official; every disconnect, held or not, takes the player off the candidate
  team in `save::leave`. The player-core dependency list, the `DungeonStatueClaimed` route (none)
  and the chest worked example now name the built dungeon records API.
- [11-21-2026] (02:10:21) From 068 (`feat/feature-craft-social-leftovers`): craft needs no new
  seam row for its item unlocks; `unlock.rs` subscribes to `PlayerEvent::ItemUsed` in its own
  crate and claims its three use ops at world init. 068's one seam row, `AbilityCookRequested`
  to `cook::ability_cook`, stays blocked on the unrecovered 7.2 ability cook rule.
- [11-21-2026] (02:28:59) The calendar glue's `GachaBanner` part is built in `multi/calendar.rs`
  (036's Game side): the seam's `gacha.rs` registers its world init behind `feature-gacha`, and
  `push.rs` takes `activity.changed`. With one kind split, the kind is a constant pinned to multi's
  `CalendarKind` rather than `ScheduleKind`, and the split test is 036's
  `the_game_glue_hands_each_calendar_kind_to_its_owner`; the 062 and 064 calls stay open.
- [11-21-2026] (03:20:56) Calendar glue review fixes: the design and Game-side text name multi's
  `CalendarKind` codes instead of `ScheduleKind`, and the 063 call also runs on each player's
  `PlayerPhase::Spawned`, so a sleeping world reused for a returning player catches up.
- [11-21-2026] (03:27:08) `feature-achievement` is registered in `stock_plugins` behind its Cargo
  feature (in `all-logic`), and `seam/achievement.rs` records `CodexInput::MonsterKilled` for each
  uid of `BossKilledByHate` when world-gadget is present. Wiring only: its in-game check is on
  `seam/INDEX.md`.
- [11-21-2026] (03:43:32) The unit-test list names `seam/achievement.rs` as wiring with its in-game
  check, dropping the `routes.rs` hate-list test that 067 never owed.
- [11-21-2026] (03:05:43) `dungeon_entry.rs` answers `DungeonEntryInfoReq` (7.2 cmd 23010, `point_id` 9,
  `scene_id` 10) as official `onDungeonEntryInfoReq`: the request window, the point list from
  050's `entry::dungeons_at`, the entries from 057's `entry_info` and the recommendation from
  050's `recommend`, all from the world owner. The response carries no `left_times`, times or
  boss chest numbers: 7.2's `DungeonEntryInfo` has none. Not built: official's quest and roster
  dungeons (050); the random dungeons followed in review. In-game check on the seam index.
- [11-21-2026] (03:45:28) Review fixes on `dungeon_entry.rs`: the `FREQUENT` and scene or owner
  `FAIL` answers no longer echo `point_id`, as official sets it after those checks; the point
  list passes `dungeon_records::week_day`, so a daily domain lists the day's dungeons (050). A
  second in-game check on the seam index covers a daily domain entrance.
- [11-21-2026] (04:09:34) 069's first rows: `seam/exploration.rs`, behind `feature-exploration`
  with world-gadget, routes `ChestOpened` and `Gathered` to `explore::add_points` for the big world
  owner and answers `GetInvestigationMonsterReq` from the group scripts and live groups.
- [11-21-2026] (05:11:17) Review fixes on `seam/exploration.rs`: `ChestOpened` and `Gathered` add
  explore points only when the world owner did it (official `Scene::getOwnerUid` check), and only a
  chest skips a pattern group. `GetInvestigationMonsterReq` leaves out an enemy with no scripted
  place and reads a loaded group's enemy as alive unless `GroupRecords` holds its kill. 069 no
  longer feeds `GroupMonstersCleared` to explore.
- [11-21-2026] (05:24:03) `dungeon_entry.rs` answers `GetDailyDungeonEntryInfoReq` (7.2 cmd
  6912) as official `onGetDailyDungeonEntryInfoReq` over 050's `daily_entrances`: the world's
  main scene, the requester's level, point unlocks and records; `recommend_dungeon_id` stays 0
  as official. In-game check on the seam index.
- [11-21-2026] (05:41:17) Review fixes on `feat/game-daily-dungeon-entry`:
  `GetDailyDungeonEntryInfoReq` reads world-scene's `BIG_WORLD_MAIN_SCENE` from any world, so
  the Serenitea Pot lists the domains as official does (the `FAIL` without a main scene is gone),
  and 050's walk lists every `isShowInAdvHandbook` entrance. A second in-game check on the seam
  index covers the home.
- [11-21-2026] (07:06:18) On `feat/feature-shop`: the calendar glue's 064 call is built, the
  `BattlePassSeason` entries handed to `feature_shop::apply_battle_pass_windows` (`seam/shop.rs`,
  `multi/calendar.rs`); the task is split and its 062 part stays open.
- [11-21-2026] (03:21:29) Tower rows built in `seam/tower.rs` behind `feature-tower`: the
  `EnterTowerLevel`, `SelectTowerBuff` and `SurrenderTowerLevel` executors, `TowerEnterFailed` to
  070, the team lock off on `DungeonLeft`, and `dungeon.rs` filling
  `DungeonSettleNotify.tower_level_end_notify` from 070's `on_dungeon_settled` (official
  `onDungeonSettle`), replacing the plan's separate tower notify. The tower team goes on through
  player-core's quest team lock until 041's `TeamOverride` exists. Not built: tower fight
  statistics (`PlayerStats.fight`), which 050 does not collect.
- [11-21-2026] (04:12:34) Tower review fixes in `seam/tower.rs`: `TowerEnterLevelReq` moved from
  070 into the seam, which runs 070's checks, then 050's entry, so the Rsp carries a refusal's
  retcode, as official `enterTowerLevelDungeon`; `EnterTowerLevel` is no longer an intent and
  its intents test row is gone. `TowerEnterFailed` names the attempt still live, which 070 goes
  back to and whose team stays locked. Test renamed to
  `tower_settle_is_built_from_the_outcome_and_the_met_conditions`.
- [11-21-2026] (04:46:56) Tower: `SelectTowerBuff` tells 050's `add_buff` whether the pick lasts,
  from the buff row's `lastingType`, so an immediate pick goes on once.
- [11-21-2026] (07:11:03) 051 registered `world-play` in `stock_plugins` behind the game's
  `world-play` feature (after world-dungeon) and in the facade's `all-logic`. No seam rows yet:
  `GallerySettled` waits on 062, and `SealBattleEnded` on a `SEAL_BATTLE_RESULT` quest trigger.
- [11-21-2026] (07:11:43) From 069 stage 1 on `seam/exploration.rs` and `seam/scene.rs`:
  executors for `NotifyOfferingGroup` (`EVENT_OFFERING_LEVELUP` to the group, loaded in the scene
  its script belongs to) and `GroupRequest` (046's dynamic groups on that scene, owner's world
  only), the blossoms' `BlossomReads` at world init, and the city levels in `GetSceneAreaRsp`.
  `quest::group_scene` is shared with the exploration seam. Not built: the `CityActionRequested`
  executor and the blossom `ScriptLib` calls, chest and guest entry notify (069's Tasks).
- [11-21-2026] (08:42:22) On `feat/feature-activity`: the calendar glue's 062 call is built. `seam/activity.rs`
  fetches the calendar at world init and on spawn when neither gacha's nor shop's glue does, and
  `multi/calendar.rs` hands the `Activity` entries to `apply_calendar`. The `activity.rs` routes
  and executors (`on_play_settled`, the fact writers, `StartGallery`, `SetActivityCondState`)
  stay open.
- [11-21-2026] (12:53:23) `seam/home.rs` (with world-home and feature-home): the
  `HomeArrangementChanged`, `HomeComfortChanged`, `HomeLevelChanged` and `HomeShopRefreshed`
  routes to 075 (here, else through `PlayerLocator::world_of` and `WorldHandle::run`), 075's
  `HomeCreated`, `HomeUnlocksChanged` and `FriendEnterHomeOptionChanged` into a loaded home world
  (dropped with `warn!` otherwise), the `AddHomeExp` executor, and an `EnterHome` executor that
  answers `HOME_NOT_SUPPORT`. Open: `HomeSummonFinished` (052 has none), the real `EnterHome`
  executor, `HomeSceneInitFinishReq` with `notify_after_init`, `HomeBasicInfoNotify`, the comfort
  notify on entry and the arrangement transaction all wait for 033's home hosting; the limited
  shop crossings and their tests are not built.
- [11-21-2026] (13:48:33) Crossing 7 built on `feat/feature-home` (`seam/home_world.rs`):
  `HomeUpdateArrangementInfoReq` as a transaction (052's `check_update`, which passes
  `data.scene()` to `validate`, with the owner's furniture, avatars, suites and open state), the
  module change, the sow transaction, `HomeSceneInitFinishReq` (the owner's reward events, then
  052's `notify_after_init`), `HomeBasicInfoNotify` and `comfort::info_notify` on entering a home
  scene and after a room change, and the merchant's goods list and buy (watcher
  `HOME_LIMITED_SHOP_BUY` for a buy in another's home). 075's first realm, unlocks and friend
  option for an unloaded home wait in `RuntimeEnv::home_pending` for `apply_pending` after 033's
  restore; the stand-in `EnterHome` executor is gone. The `FurnitureMakeHelp` offline op handler
  is registered with feature-home, and the cargo feature `feature-home` implies `world-home`.
- [11-21-2026] (14:21:29) Second review fixes on `feat/feature-home`: `RuntimeEnv::home_pending`
  keeps the latest call per owner and `HomeFact` (first module, unlocks, friend option) instead
  of every call; the owner's first home scene chooses the first realm when the home has none
  (a restart drops a queued `HomeCreated`); the entry notifies go out once per world, not on each
  scene jump; `HomeBasicInfoNotify` comes from 052; `HomeArrangementChanged.furniture_counts`
  reaches 075's snapshot; the furniture help op carries its own time (`time_secs`, field 4).
- [11-21-2026] (12:38:09) From 059 and 069 on `feat/player-quest-watcher-exploration`:
  `seam/exploration.rs` `register_quest`, with feature-exploration and player-quest, replaces the
  unbuilt `QuestFacts` writers of the route table's `CityLevelChanged` and `AranaraStateChanged`
  row: `CityLevelChanged` becomes `QuestTrigger::CityLevelUp` (the level before it the step's
  last) and `AranaraStateChanged` `QuestTrigger::AranaraState`; `SetAranaraCollection` now carries
  `collection_type` and runs `aranara::set_state`; it fills in 058's `WorldReads` city level,
  accepted request (`request::is_accepted_by_request`) and Aranara state after `seam/quest.rs`
  installs it. `ReputationRequestChanged` is not published; the request cond reads instead.
- [11-21-2026] (16:53:24) From 048 (`feat/world-gadget-viewpoint`): `SceneryViewed { uid,
  scene_id, group_id, config_id }` becomes `record(CodexInput::ViewpointUnlocked)` on the
  viewer's entity, in `seam/achievement.rs` with feature-achievement (official
  `PlayerCodexComp::onViewScenery`).
- [11-21-2026] (19:08:02) Design for the `SceneUnlockFacts` writer on
  `fix/game-scene-unlock-facts`: `seam/facts.rs` gains `scene_unlock_facts(scenes) ->
  SceneUnlockFacts` (pure, tested: a scene with `ScenePoints.unlocked` set goes into
  `unlocked_scenes`, a non-empty force set into `forces`, empty ones are left out) and
  `write_scene_unlocks(world, player)`, which copies the player's `SceneProgress` (through
  player-core's new `SceneProgress::iter`) and writes only on change. It runs on `Spawned` and on
  `PlayerEvent` `SceneUnlocked`, `SceneLocked` and `ForceChanged`; 039's burst and
  `resend_unlock_facts` then send `PlayerWorldSceneInfoListNotify` when `unlocked_scenes` moved
  (official `broadcastPlayerWorldSceneInfoListNotify` after `unlockPlayerWorldScene` and
  `lockPlayerWorldScene`) and one force notify per force moved to that scene's players (official
  `Scene::unlockForce` and `lockForce`). The send stays an in-game check.
- [11-21-2026] (19:38:25) Built on `fix/game-scene-unlock-facts`: the `SceneUnlockFacts` writer
  in `seam/facts.rs` (`scene_unlock_facts`, `write_scene_unlocks`) from `SceneUnlocked`,
  `SceneLocked`, `ForceChanged` and `Spawned`, with player-core's `SceneProgress::iter`. The
  Tasks item above that waits on 057's events is done. Its scene 101 check is in
  `src/open-shen-game/src/seam/INDEX.md`, not run.
- [11-21-2026] (20:34:06) On `fix/world-scene-home-scene-list`: the `WorldSceneListSent` route
  in `seam/home.rs` (route list and Crossing 7), with the in-order stamp the home checks
  (`newest_scene_list`), and `write_scene_unlocks` now writes empty facts on spawn when the player
  has no `SceneProgress`, since 039 sends no list on the first write. Tests
  `a_home_sends_no_scene_list_older_than_the_last_one` and
  `a_player_without_scene_progress_gets_empty_unlock_facts`, seen failing first. Not run in-game.
- [11-21-2026] (21:58:07) On `feat/script-dungeon-tower-bindings`: `seam/tower.rs` passes 070's
  chosen teams into 050's `TowerLevelPlan.teams` and locks the next team on 050's
  `TowerTeamSetUp`, through the same quest team lock as the entry.
  `the_level_plan_takes_the_level_conds_and_the_buff_rows` seen failing first. Not run in-game;
  the floor 5 check is on script-world-dungeon's `dungeon.rs`.
- [11-21-2026] (22:35:18) Review fix on `feat/script-dungeon-tower-bindings`: on
  `TowerTeamSetUp` the seam calls 050's `field_team` once it locked the next team, and
  `keep_team` when a quest lock is held, the lock fails or the team is already fielded, so the
  player is never moved without a re-add. Not run in-game.
- [11-21-2026] (21:17:39) On `fix/game-home-follow-ups`: `seam/home.rs` sends
  `HomeBasicInfoNotify` and `HomeComfortInfoNotify` in the login burst outside a home (075's
  snapshot, 052's `owner_shop_info`), after 075's notifies at `RANK_HOME`; `sync_owner_facts`
  also copies the owner's nickname into the home card, as official `Home::onOwnerPlayerEnter`.
  `apply_pending` still has no caller: 033's `start_home` and the `EnterHome` executor are not
  built, so no home world is ever started and the owner facts sync runs only in tests. Tests
  `the_login_burst_outside_the_home_sends_the_basic_and_comfort_info`,
  `the_login_burst_in_a_home_leaves_the_basic_and_comfort_info_to_the_entry` and
  `the_owner_entering_its_home_names_it_after_its_nickname`, seen failing first. Not run in-game.
- [11-21-2026] (22:59:02) Review fixes on `fix/game-home-follow-ups`: `sync_owner_facts` sets the
  owner's home open state (`OPEN_STATE`, 1500) to 1 first, as official `Home::onOwnerPlayerEnter`
  calls `setOpenState(1500, 1)` before copying the nickname. The basic and comfort info outside a
  home now go between 075's comp info (`RANK_HOME`) and the rest of its burst (`RANK_HOME_DATA`,
  5350, new in `login/burst.rs`). Tests `the_owner_entering_its_home_opens_the_home_state` and the
  extended `the_login_burst_outside_the_home_sends_the_basic_and_comfort_info`, seen failing
  first. Not run in-game.
- [11-22-2026] (00:05:12) On `feat/game-home-entry`: `home_world.rs`'s owner sync is `OwnerFacts`
  (`owner_facts`, `apply_owner_facts`), shared with 033's `start_home`; a home without a realm takes
  the owner's current realm (else the first) at the snapshot's trust rank. The seam's home glue
  registers 033's `EnterHome` executor, and `start_home` runs `apply_pending`. Tests
  `the_owners_facts_name_the_current_realm_over_the_first_one`,
  `a_home_without_a_realm_takes_the_owners_realm_and_trust_rank` and
  `a_home_with_a_realm_keeps_it_and_its_trust_rank`, seen failing first. Not run in-game.
- [11-21-2026] (23:55:14) Design, for 062's effigy and slab dungeons (`feat/script-effigy-channeller-bindings`):
  `seam/activity_dungeon.rs` answers `StartEffigyChallengeReq`,
  `EffigyChallengeV2EnterDungeonReq` and `ChannellerSlabEnterLoopDungeonReq` (base messages, no
  7.2 command ids): 062's `start_*` check, then `dungeon.rs`'s checked entry from where the
  player stands (the request's point the entrance), then `ActivityDungeon` and, when given, 049's
  `SceneReviseLevel` on the returned scene. `enter_activity_dungeon` is shared with 034's
  `actdungeon`. Test:
  `an_activity_start_enters_its_dungeon_with_the_picks_and_level_on_the_scene`.
- [11-22-2026] (00:35:02) On `feat/script-effigy-channeller-bindings`: `seam/activity_dungeon.rs` and `dungeon.rs`'s
  `enter_activity_dungeon` as designed (V2 enters with point 0, as official); `enter_checked` now
  gives the entered scene. Test seen failing on `todo!()` first. Not run in-game.
- [11-22-2026] (02:52:35) Review fixes on `feat/script-effigy-channeller-bindings`: `ChannellerSlabEnterLoopDungeonReq` needs its point
  to be a `DungeonEntry` of the player's scene (else `NOT_FOUND_CONFIG`, 5) whose `dungeonIds`
  list the dungeon (else `FAIL`), as official `enterLoopDungeon`; 034's `actdungeon` keeps point 0
  and skips it. Test `a_slab_loop_entry_is_a_dungeon_entry_point_listing_the_dungeon`, seen
  failing on `todo!()` first. Not run in-game.
- [11-22-2026] (03:56:48) Design, for 062's fungus fighter kind (`feat/script-fungus-fighter-bindings`):
  `seam/fungus_fighter.rs` registers 051's `GALLERY_TYPE_FUNGUS_FIGHTING_CAPTURE` kind, whose
  `update_score` captures the monster the update's `group_id` and `config_id` name for the
  gallery owner (062's `capture`), as designed under 062's "Fungus fighter". Tests:
  `the_owner_captures_the_monster_while_the_activity_is_open`,
  `a_score_update_names_its_group_and_config_or_nothing`.
- [11-22-2026] (04:16:06) On `feat/script-fungus-fighter-bindings`: `seam/fungus_fighter.rs` as
  designed, with world-play and feature-activity. Tests seen failing on `todo!()` first. The
  capture through a running gallery is an unticked in-game check, not run.
- [11-22-2026] (06:07:08) Design, for 051's hide and seek kind and 062's `hide_and_seek.rs`
  (`feat/script-hide-and-seek-bindings`): `seam/hide_and_seek.rs` with world-play and
  feature-activity. `start_hide_and_seek(world, player, map_id) -> Result<u32, Retcode>` is
  official `startHideAndSeekByGm` and `initHideAndSeekPlay`: the player's opening
  `HIDEANDSEEK` (`ACTIVITY_CLOSE` without), the world owner (`DRAFT_NOT_IN_MY_WORLD`), every
  world player with the lowest uid as hunter (official the most hider rounds, which only the
  unbuilt settle counts), not in play, a world scene under the owner, the map row, 2 to 4
  players (`FAIL` for each), 062's `next_play_index`, 051's `start` (`FAIL` when refused), then
  `set_in_play`; it answers the play index. `HideAndSeekEnded` calls 062's `end_play` for the
  owner. Tests: `a_start_counts_a_play_and_runs_its_first_stage`,
  `a_start_is_refused_without_the_activity_a_guest_or_a_second_player`,
  `the_end_of_the_play_clears_the_activity`.
- [11-22-2026] (10:50:48) Design change, same branch: the checks move into a plain
  `check_start` (testing.md's extracted computation), as a successful start needs scene 3's
  scripts the seam fixture lacks; `a_start_counts_a_play_and_runs_its_first_stage` becomes
  `a_start_takes_every_world_player_with_the_lowest_uid_as_hunter`, the play itself staying
  051's tests and world-play's in-game check. `running_play(world, player)` (official
  `findCurrentHideAndSeekPlay`: the activity's in-play map's group and play index) is added for
  034's `endstage` and `end`.
- [11-22-2026] (10:50:48) Built `seam/hide_and_seek.rs` on `feat/script-hide-and-seek-bindings` as the design
  change says; tests written alongside the code, not seen failing first. Not run in-game.
- [11-22-2026] (11:55:16) Design change, `feat/script-hide-and-seek`: `HideAndSeekEnded` carries
  the play index, and the seam calls `end_play` only while the owner's activity holds that index
  and `running_play` finds none; a stale play's drop (051) no longer clears a newer play started
  after a login reset the index. Test: `an_end_naming_another_play_leaves_the_activity_in_play`.
- [11-22-2026] (12:29:40) Built the `HideAndSeekEnded` play index guard as the design change
  says; the test seen failing first. Not run in-game.
- [11-22-2026] (16:17:49) The `QuestStateChanged` entry names the world-dungeon `pass_input` route
  that `seam/dungeon.rs` registers with world-dungeon and player-quest (merge of
  `fix/game-dungeon-quest-pass`). Docs only.
- [11-22-2026] (16:51:48) From 045 (`feat/world-ability-s3-actions`): world-ability now defines
  the intent `UseItemFromAbility { uid, item, count }` and the event
  `AbilityCookRequested { uid, avatar }`, both re-exported at its root. Neither seam route is
  built: `UseItemFromAbility` takes the smaller of `count` and the player's material count,
  nothing at 0, with `ACTION_REASON_ABILITY` (official `useItemHandler`'s `subItem`); the
  `AbilityCookRequested` route stays blocked as the 11-21-2026 (02:10:21) entry says.
- [11-22-2026] (17:02:37) From 068 and 059 on `feat/feature-craft-watcher-reports`:
  `seam/craft.rs` `register_quest`, with feature-craft and player-quest, routes craft's
  `cook::RecipeUnlocked { uid, recipe_id }` to `QuestTrigger::RecipeUnlocked { recipe_id }` and
  fills in 058's `WorldReads::recipe_unlocked` from `cook::is_recipe_unlocked` after
  `seam/quest.rs` installs it, as `seam/exploration.rs` does for the city reads. Craft's watcher
  reports stay inside feature-craft (it depends on player-watcher).
- [11-22-2026] (17:40:39) `seam/hunting.rs` (069): the `HuntingAbilityGroup` and
  `NotifyHuntingFinal` executors and `PlayerJoinedWorld` to `hunting::on_guest_entered`
  (`feat/feature-exploration-hunting-rest`).
- [11-22-2026] (21:00:38) On `feat/feature-home-watcher-reports`, `seam/home_world.rs`: after a
  successful `HomeUpdateArrangementInfoReq` or `HomeChangeModuleReq`, a seam-local `LayoutSaved`
  event queues behind 052's facts and calls 075's `snapshot::on_layout`; the owner's first home
  scene reports 075's `self_home_entered`, and `entered_home_room` reports `home_room_entered` for
  every `EnteredScene` of kind `HomeRoom`, a friend's home included (3.4
  `triggerEnterSceneEvent`). No unit test (routing); in-game items on the seam and 075 entries.
  Not run in-game.
- [11-22-2026] (23:27:22) On `feat/world-dungeon-roster-entry`: `dungeon_entry.rs` and
  `dungeon.rs` pass player-core's `dungeon_records::roster_dungeons` at the wall clock with
  `DailyRules` to 050's `entrance_list`, `daily_entrances` and `dungeon_exists`, so the weekly
  trial entrance (scene 3 point 271) lists, recommends and admits roster 1's open pool. Two
  in-game checks on the seam index, not run.
- [11-22-2026] (23:36:15) From 050 (`feat/world-dungeon-candidate-team-entry`): `seam/dungeon.rs`
  locks each candidate team member on its way into the dungeon to world-dungeon's
  `chosen_avatars` through player-core's quest team lock (a held quest lock is kept, as in
  `tower.rs`), and its `DungeonLeft` route unlocks it. Wiring; in-game checks on world-dungeon's
  `candidate.rs` entry, unticked.
- [11-22-2026] (19:08:34) For 062's and 069's group link bundles on
  `feat/feature-activity-kind-bundles`, `seam/exploration.rs`: 069's `DropBundleReward` lands
  as official `Scene::dropItems` (each line by 048's `landing`, direct-add lines through
  `grant_with_stack_limit`, the rest as trifles, no bag check) at the owner's current avatar,
  else at the bundle's hint group's place; with feature-activity, 062's
  `RegisterGroupBundle` runs 069's `register`, 069's `GroupBundleFinished` reaches 062's
  `on_group_bundle_finished`, and 062's `GroupBundleReads` read 069's `is_registered` and
  `is_finished`. Wiring, no new tests; in-game checks recorded on the crates' indexes, not run.
- [11-23-2026] (03:56:27) M8 batch B8 on `feat/game-ability-item-cook-routes`: `intents.rs`
  executes 045's `UseItemFromAbility` (player-core's `check_cost` and `pay` for the smaller of
  `count` and the held count, nothing at 0, `ACTION_REASON_ABILITY`, a refusal at `debug!`; test
  `an_ability_item_use_takes_its_count_but_never_more_than_the_bag_holds`, seen failing on a
  stub); `craft.rs` `register`, with feature-craft and world-ability, routes
  `AbilityCookRequested` to 068's `ability_cook`, which still refuses (an `Err` at `debug!`);
  `watcher.rs` routes world-gadget's `WatcherProgressAdded` to 061's `add_raw(.., 1)`, which
  replaces the `WatcherFinished` to `finish_raw` row (official adds one step, 045's entry of this
  date). In-game checks recorded unticked on `seam/INDEX.md` and world-gadget's index.
- [11-23-2026] (05:37:02) Review of integration H, on `fix/game-integration-h-review`: `watcher.rs`
  feeds `VehicleExited` from 048's `VehicleExitHooks` (installed at init, run inline) instead of
  a queued event route, so a rider leaving the world steps `VEHICLE_DURATION` before its save; a
  `WatcherProgressAdded` for a player not in the world logs at `trace!`; the module doc names
  `add_raw`.
  Gate on the tree merged with `main`: `cargo fmt --all --check` and `cargo clippy --workspace
  --all-targets -- -D warnings` pass; `cargo test --workspace --no-fail-fast` passes (10116
  tests, 0 failed).
- [11-23-2026] (05:29:34) `feat/feature-gcg-watcher-quest-reports`: `seam/quest.rs`
  `register_gcg`, registered when feature-gcg and player-quest are both present, routes 074's
  `GcgExpOverflowed` to `QuestTrigger::GcgExpOverflow` and installs
  `WorldReads::gcg_exp_overflow`; the `QuestFacts.gcg_exp_overflow` design is dropped, since
  official's cond reads a level, not a flag. Wiring only, no test (the planned
  `gcg_exp_overflow_sets_the_quest_fact` is gone with the fact).
- [11-23-2026] (08:09:04) Integration M review fix: the `AbilityCookRequested` row
  (`seam/craft.rs`'s `ability_cook_requested`, registered with feature-craft and world-ability)
  is removed, as 068 Open question 4 recommends, so the client's cook request is the only
  `ability_cook` caller; its in-game check on `seam/INDEX.md` went with it. Not run in-game.
- [11-23-2026] (08:45:27) From 050 (`fix/game-tester3-findings`): `seam/dungeon.rs`'s
  `DungeonLeft` route drops the candidate team lock through player-core's `unlock_without_sync`
  instead of the quest `unlock`, so a member's co-op team from before the entry fields again
  (official's dungeon scene team never replaces the world's). In-game check on the seam index,
  unticked.
- [11-23-2026] (10:07:25) On `fix/game-integration-o-review`: `seam/draft.rs` executes 071's
  `RunDraftExec` for a `Gallery` exec (051's `gallery::start` on the host's scene), and its draft
  move sets each player's location before the jump, as official `transferPlayerToDraftPos`.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: `seam/climate.rs` writes
  039's `ClimateChanged` into 054's four climate props and 042's team buffs (official
  `refreshCurrentClimateServerBuffs`, also on `EnteredScene`), behind `[game.world] climate_meter`;
  the preset builds 069's `DeathZoneConfigs` when the pack has no death zone overlay, and
  `seam/exploration.rs` walks the polygons each second for `PlayerDeathZoneNotify`.
- [11-23-2026] (23:58:00) On `feat/m8-small-leftovers`: `seam/tree.rs` handles `HitTreeNotify`
  as official `hitTree`: a valid tree type (1 to 34, the 7.2 client's `TreeType`) in a big world
  scene, player-core's `scene_progress::hit` (tests in `trees.rs`, seen failing first) with
  `CONST_VALUE_HIT_TREE_DROP_PARAM` and `_PROB`, then the tree type's `TreeDropExcelConfigData`
  drop rolled once by `monster_drop::drop_for` (now returning the roll) at `drop_pos`; landed
  items add the type to the saved `ObtainedWoodTypes` and report 075's wood watchers. Tree types
  18 to 34 drop nothing until their drop rows are recovered (`079#drop-trees`). The 3.4 talent
  extra drop is not built (no 7.2 column). In-game check on the seam index's `tree.rs`, not run.
- [11-24-2026] (12:05:00) Co-op whole-team death on `fix/game-coop-guest-revive`: in a
  multiplayer world the 7.2 client opens its co-op down screen ("Down / Will revive at the most
  recently visited Teleport Waypoint or Statue"), which has no revive button and no countdown and
  sends no `WorldPlayerReviveReq`; it closes once the team stands again. Official 3.4 only runs
  `rebornTeam` from that request, so after `WorldPlayerDieNotify` in a `WorldMode::Multi` world
  `revive.rs` now schedules the same `rebornTeam` on a 5 s wall timer (`PendingMpRevive`; the
  timer skips a team that stands again, a revive request cancels it). The 5 s wait is an agent
  pick: neither 3.4's server nor the 7.2 client holds the official value. Tests:
  `a_team_downed_in_a_multiplayer_world_revives_after_the_wait`,
  `a_team_downed_alone_waits_for_the_revive_button`,
  `a_revive_request_cancels_the_pending_revive`, written first against `todo!()` stubs. In-game
  check on the seam index's `revive.rs`, not run.
- [11-25-2026] (11:49:00) On `fix/proto-v72-gcg-unlock-and-make-help`: the owner's leave hook
  and the login burst's kept `HomeMarkPointNotify` (above, plan 052 "Mark points"). Tests
  `only_the_owner_leaving_its_home_keeps_and_sends_the_realm_map` and
  `the_login_burst_outside_the_home_sends_the_basic_and_comfort_info` (now with the marks first),
  seen failing first. In-game check under HOM-22, not run.
- [11-25-2026] (14:13:04) On `feat/player-avatar-glider-and-buffs`: the `DelServerBuff` executor
  (`del_avatar_buff` on the avatar its guid names), now in `every_seam_intent_has_exactly_one_executor`
  with 039's `SetClimateArea` executor; nothing pushes `DelServerBuff` yet, so no in-game check.
- [11-25-2026] (21:14:30) On `feat/proto-v72-preview-and-session-recoveries`: `pathfinding.rs` answers `PathfindingLeaveSceneReq` and
  `ToTheMoonLeaveSceneReq` with a 0 retcode (7.2 only, no 3.4 rule), which stops the client's
  3 s resend (WLD-393). Reply only, so no unit test; in-game checks under WLD-393, not run.
- [11-26-2026] (14:12:44) On `fix/game-ability-server-buff-team-type`: the `AddServerBuff`
  executor calls 043's `add_server_buff` instead of `add_avatar_buff`, so a team row lands on the
  player's team instead of being refused. Nothing pushes the intent yet; CMB-164's in-game check
  is blocked on that.
- [11-26-2026] (16:14:20) On `fix/game-mist-trial-entry-team-quiet`: `mist_trial.rs`'s entry lend
  and `char_amusement.rs`'s entry field their lent team through 057's `set_entry_team`, so a scene
  entry raises no `CurrentAvatarChanged` (official `initEnterDungeonAvatar` and
  `initEnterSceneAvatar` skip `changeCurAvatar`); the char amusement switch, the recalls and
  fishing keep `set_scene_team`. The test runtime records the event (`record_avatar_changes`,
  `avatar_changes`, `first_team`). Tests in 057's progress; no in-game check.
- [11-26-2026] (19:17:59) From 058's quest scripts (`feat/player-quest-share-config-scripts`): the preset
  inserts `QuestScripts`, read in `group_scripts` after the dummy points; `seam/quest.rs` installs
  `WorldReads::cur_avatar_dead` (the current avatar not `LIFE_ALIVE`) and a `Login` hook, after
  quest's, that takes player-quest's `PendingRewindMove` and, in the owner's big world, sets it as
  world-scene's return location (official `notifyPlayerData`). Test
  `a_login_resumes_at_a_pending_big_world_rewind_point`; in-game checks on QST-18.
- [11-26-2026] (19:58:03) From 058's quest scripts follow-up
  (`refactor/game-seam-quest-handlers-on-quest-scripts`): `quest_entity.rs` and
  `quest_transmit.rs` read the startup-loaded `QuestScripts` (the share config VM reader
  `share_config` is gone; the pack test's world gets them through `preset::group_scripts`);
  `revive.rs`'s `rebornTeam` takes a held `PendingRewindMove` first and revives at it in its scene
  (official `findRebornPositionRotation`); `quest.rs`'s `Login` hook takes a room point too, as
  the saved scene (`SavedPresence.cur_scene`, `resume_at_prev` cleared, the room's owner
  location), never as the return location (058 Design, "Quest scripts"). Tests
  `a_revive_takes_a_held_rewind_move_in_its_scene`,
  `a_revive_in_another_scene_drops_the_held_rewind_move`,
  `a_login_enters_a_pending_room_rewind_point_keeping_the_return_location`, each seen failing
  first; in-game checks on QST-18.
- [11-28-2026] (07:40:34) Coverage sweep of the 27 open items against main
  (`docs/plan-sweep-056-033-032`). No item is a GAP, so no code changed.
  - STALE, the 15 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under the features the list now names per file. Two had no catalogue copy and moved
    there unticked: a ley line blossom claimed short of resin (WLD-233) and a quest's domain
    cleared (QST-54).
  - DONE: the fact writers (`scene_unlock_facts_copy_unlocked_scenes_and_non_empty_forces`,
    `match_facts_list_the_host_first_then_by_uid`); `intents.rs`
    (`every_seam_intent_has_exactly_one_executor`); `monster_drop.rs`
    (`a_script_drop_id_wins_over_the_tag_and_rolls_once`,
    `a_tag_resolved_monster_drop_passes_the_row_drop_count`); `avatar.rs`
    (`the_team_avatar_carries_avatar_info_only_in_multiplayer`, team handlers in `team.rs`);
    `equip.rs`, `item.rs`, `interact.rs` with the boss chest price
    (`a_weekly_boss_chest_costs_half_for_the_weeks_first_three_claims`); `quest.rs`, `tower.rs`
    and `activity.rs`; the leaf rows (071 and 074 glue in `multi/`).
  - STALE: moving the equip, item use and interact handlers onto `transact` (each already checks
    through a plan only its check builds, then applies; `home_world.rs` uses `transact`);
    `ActiveParentQuests` (no reader, quest NPCs are visible to everyone by the 11-26 human
    answer in 049); `SuiteRef::RandomOf` (player-quest draws the random suite itself,
    `refresh_group_suite_random_draws_only_from_the_listed_suites`); the duplicate equip and leaf
    row tasks.
- [12-01-2026] (12:36:39) From 068 and 059 on `feat/feature-craft-cook-pot-quest`:
  `seam/craft.rs` `register_quest`, with feature-craft and player-quest, also routes craft's
  `cook::FoodCooked { uid, group_id, config_id, item_id }` to `QuestTrigger::FoodCooked` through
  the `PlayerIndex` lookup, as it does `RecipeUnlocked`. Docs only.
- [12-01-2026] (19:27:35) On `feat/game-to-the-moon-obstacle-h5-red-dot`: `pathfinding.rs` answers
  `ToTheMoonAddObstacleReq` (6159) with `ToTheMoonAddObstacleRsp` (6133) as official
  `ToTheMoonHandler::onToTheMoonAddObstacleReq` does on success: the `query_id` echoed, retcode 0
  and `DynamicNodes` set. Official adds the obstacle to the player's voxel nav data and lists
  every dynamic node of it; with no flyer nav data loaded (WLD-105) there is nothing to add to, so
  the list is empty. `ToTheMoonRemoveObstacleReq` has no 7.2 id and stays unhandled. Test
  `an_added_obstacle_echoes_its_query_with_no_dynamic_nodes` failed on `todo!()` first. In-game
  check under WLD-412, not run.
- [12-03-2026] (01:56:24) On `feat/world-dungeon-live-quest-entrances`: the `SpawnRandTask` gap is
  closed without code. Official 3.4 creates a random task only from `SceneEncounterRandTask`'s
  check and `tryCreateRandTaskByGm`; no quest exec, script call or other component reaches
  either, so player-quest has nothing to push. Both are built in the seam's `rand_task.rs`
  (QST-128). The intent is dropped from Depends on and the Design's intents, and from 060.
- [12-05-2026] (03:05:39) On `fix/world-scene-release-audit`: `SceneTransToPointReq` from inside a
  domain no longer answers `FAIL`. As official `onSceneTransToPointReq` with
  `trySettleCurDungeonBeforeTransfer`, a lone run still going skips the life check, every other
  run is refused `AVATAR_NOT_ALIVE` (102) for a dead current avatar, and the player then leaves
  through world-dungeon's `leave_to` for the waypoint (its `tranPos`, else its position) with
  `TransPoint`, so `PointJumpStarted` and `ManualTransport` fire as from the world. `leave_to`
  starts the transfer before it settles a lone run `Cancel` (`QuitReason::Transfer`), so a refused
  transfer leaves the run alone; it skips the pass jump and `quit_to`, drops the `ReturnPoint`
  and raises `DungeonLeft`, so the team, tower and tavern leave flows run. Point 0 and the
  domain's own scene stay `FAIL`. Plain `begin_transfer` out of a dungeon would skip
  `DungeonLeft`, hence the world-dungeon entry. Seam tests in `scene.rs` (WLD-432) failed on
  `todo!()` first; in-game check not run.
