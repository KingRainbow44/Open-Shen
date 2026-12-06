# Index of `seam/`

Where world and player crates meet: the `game-seam` plugin, its event routes, intent executors
and info hooks, and the moderation callout.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `achievement.rs`: With feature-achievement, world-gadget's `BossKilledByHate` to the codex
  `record` (`CodexInput::MonsterKilled`) for each uid on it, and `SceneryViewed` to
  `CodexInput::ViewpointUnlocked` for the viewer, `EnvAnimalCaught` to `record_catch` for the
  catcher; `record_catch` (a `CodexInput`, skipped without the codex index) for the env animal
  (`AnimalCaptured`), fishing (`FishCaught`) and capture (`AnimalNetted`) seams. With
  player-quest, `AchievementMoved` as the `AchievementStatus` trigger and the
  `achievement_status` `WorldReads` over feature-achievement's `status_code`.
- `activity.rs`: With feature-activity, the calendar fetch in each new world and on each spawn,
  so operator-scheduled activities open; left to gacha's or shop's glue when either is built in.
  The `ChangeActivityAbilityGroups` executor: world-ability's avatar filter attach or detach on
  the uid's player. The `LockRoomScene` executor: world-scene's `set_room_locked`.
  With player-quest too, the activity cond, schedule and open `WorldReads` over the records and
  the calendar (a schedule the calendar lacks has ended once a calendar arrived), the
  `ACTIVITY_TRIGGER_UPDATE` count read and `ActivityTriggerUpdated` as its trigger,
  `ActivityTriggerFailed` as the `ACTIVITY_TRIGGER_FAILED` trigger,
  `IrodoriFlowerThemeFinished`, `IrodoriPoetryMinReached` and `IrodoriPoetryFilled` as the three
  `IRODORI_*` triggers, `ExhibitionAccumulated` and the exhibition accumulable read for
  `EXHIBITION_ACCUMULATE_GT_EQ`,
  `ActivityStarted` as the `PERSONAL_LINE_UNLOCK` accept retry (at login too, after the quest's
  own login pass), `ActivitySettled` as the `ACTIVITY_END` accept trigger, and the
  `SetActivityCondState` executor (an opening record of an activity listing the cond, then
  feature-activity's `set_cond_state`). The treasure map's `TreasureReads` (a group's first worktop gadget from its
  block script) and `ChallengeFinished` routed to each player's `on_challenge_finished`, and to the world owner's
  Graven Innocence camps. A sprint
  boat `ChallengeMarked` to the world owner's `summer_time::sprint_boat_marked`.
  With world-gadget, world-gadget's `GeneralRewardTaken` to feature-activity's
  `on_general_reward_taken` and its `ChestOpened` to the world owner's treasure seelie and
  treasure hunt V4 `on_chest_opened`. Feature-activity's `SendExpeditionAssist` queued on the friend as the
  `ExpeditionAssist` offline op through multi, whose handler (`on_expedition_assist`) adds the
  record; `SendVintageDividend` queued the same way as `VintageDividend`, only to a friend of the
  settling player, whose handler (`on_vintage_dividend`) runs `receive_dividend`. Without
  feature-social, `FetchFriendBriefs` fails its waiting request at once.
- `activity_drop.rs`: With feature-activity and world-gadget, the second `MonsterDied` subscriber,
  official `activityDropOnMonsterDie`: the world owner's `find_activity_drops` for the monster's
  id, drop tag (without a script `drop_id`) and climate area, each rolled once per activity drop
  owner under its limit type through `monster_drop.rs`'s `drop_for` (`ACTIVITY_MONSTER_DROP`).
- `activity_dungeon.rs`: With feature-activity and world-dungeon, `StartEffigyChallengeReq`,
  `EffigyChallengeV2EnterDungeonReq` (point 0, as official),
  `ChannellerSlabEnterLoopDungeonReq`, `EnterChessDungeonReq` (the map's entry point as the return,
  else point 0; no 7.2 command id yet), `EnterIrodoriChessDungeonReq` (the level's map entry point
  as the return the same way, feature-activity's `enter_irodori_chess` cards),
  `MistTrialSelectAvatarAndEnterDungeonReq` and
  `EnterTrialAvatarActivityDungeonReq` (the last two with `WorldState.owner`): feature-activity's start checks (the slab request also
  needs its point to be a `DungeonEntry` of the current scene listing the dungeon, as official),
  then `dungeon.rs`'s `enter_activity_dungeon`; a trial avatar entry that lands in no trial
  dungeon answers `FAIL` and drops its context (`trial_avatar.rs`'s `keep_trial_context`, official's
  check after the entry); a slab loop entry keeps the entering player's buff scheme of the
  made dungeon's mode (`DungeonScene.multi_player`) on the scene as feature-activity's
  `SlabLoopScheme`, and each player's `SceneInitFinished` there adds its ability groups once
  (none-filter avatar groups; those not already held are taken off on `LeftScene` or
  `Leaving`); each answer echoes the
  request with the retcode. The 7.2 client has
  no cmd id for the first three, so the console's `actdungeon` drives the same path. Registers
  feature-activity's `check_enter_activity_dungeon` in world-dungeon's `CandidateChecks`, and
  world-group's `ChallengeSettleHook` as official's effigy and slab loop challenge settle
  callbacks (feature-activity's `challenge_settle_detail` on the scene's `ActivityDungeon`, with
  the group's `IS_IN_LIMIT_TIME`); `settle_detail` (on `&mut World`), the effigy, slab loop,
  crystal link and instable spray dungeon settle for `dungeon.rs`.
- `arena_challenge.rs`: With world-play and feature-activity, the 7.2 arena level start:
  `CheckArenaChallengeLevelReq` (official `startArenaChallengeLevel`'s checks before the gadget,
  and `FAIL` for a gallery with no row)
  and `EnterArenaChallengeLevelReq` (the same, then the group gadget at the schedule's preview
  centre, world-play's `start_for` and `EVENT_SELECT_DIFFICULTY` on the gallery's control group,
  else on the gadget's own group); the 3.4 `StartArenaChallengeLevelReq`, the same start on the
  group gadget its `gadget_entity_id` names;
  the player's arena gallery stopped on its level's `ChallengeFinished`, the arena's settle and an
  opening arena's login.
- `aster.rs`: With world-play and feature-activity, `SelectAsterMidDifficultyReq` (official
  `onSelectAsterMidDifficultyReq`: the own world, the schedule's Aster, the open mid, the gadget
  in the main scene, then `EVENT_SELECT_DIFFICULTY` on its group with the monster level), an
  energy charge seal's end to the world owner's Aster battle, a general reward's destroy to the
  world owner's Aster camp finish, and `AsterMidCampsChanged` as `AsterMidCampInfoNotify` to the
  world with each camp group's position.
- `audit.rs`: `AuditCallout` (`[game.audit]` url, timeout, language, rename queue key),
  `http_client` (no redirects), the JSON audit body, `post`, `submit`, `born_action`, `PostFailure`,
  the `open_shen_game_audit_submit_failures_total` counter; `on_audit_result`, the `AuditResult`
  offline op handler.
- `avatar.rs`: The `InfoHooks::team_avatar` hook: `avatar_info` from player-core, in
  multiplayer only. The `InfoHooks::entity` hook: an avatar's `PROP_LEVEL` pair; world-combat's
  hook fills the fight props. `WorldAvatarView`: the avatar's entity id and scene from world-scene's
  `InScene`, and its fill: world-combat's saved state (`saved_view`) before the first recalc, then
  its live fight props and life state, in `AvatarInfo` with world-ability's
  `equip_affix_list` (official `EquipComp::toClient`) and world-combat's satiation props
  (`fill_info_props`), and the same life state alone for
  player-core's expedition check. Both use `appear_map`, so ability buffs
  stay out but for max HP and max energy, as official. `DamageHooks::avatar_level`: the
  avatar's level from `AvatarCore`, for world-combat's damage recompute. On player-core's
  `AvatarLevelUp` and `AvatarPromoted` it fills a living, summed avatar's HP (official
  `setCurHpFull`). The `InfoHooks::avatar_entered` hook: player-core's `notify_skill_info` for
  each avatar joining a
  field on a team change or same-scene entry (official `notifySkillInfo`), to its own player
  only; on a full entry or relogin the `InfoHooks::entry_avatar_rows` hook puts it in the scene
  init rows after `PlayerGameTimeNotify` instead (official `notifySceneAndHostData`), and
  world-scene's `EnteredScene` at `PostEnterScene` sends it again for each field avatar, after
  the avatar's appear (the 7.2 client dropped the rows' copy on a relog). On
  player-core's `CostumeChanged` it defers `notify_skill_info` past the flush carrying the
  costume notify and `AvatarChangeCostumeRsp` (official `onAvatarChangeCostumeReq` order). A
  finished quest or parent quest rechecks player-core's friendship entries naming it
  (`refresh_related`, official `onFinishQuestEvent`). `AvatarChangeElementTypeReq`: player-core's
  `check_change_element`, then world-combat's `zero_energy` and `change_element`; no reply, a
  refusal is logged.
- `bounce_conjuring.rs`: With world-play and feature-activity, a bounce conjuring
  `GallerySettled` for a player still in the gallery's scene: 062's `report_score`, then
  `gallery_settled` with each player's settle info.
- `buoyant_combat.rs`: With world-play and feature-activity, `StartBuoyantCombatGalleryReq`
  (official `startBuoyantCombatGallery`: 062's checks, the own big world, the level count, the
  gallery for the player, prepared, levelled, then started, a refusal discarding the prepare; the
  ids echoed whenever the activity is opening), the activity settle's stop of its level galleries, and the gallery's settle handed
  to the owner's activity with its own world check.
- `char_amusement.rs`: With world-play, 051's char amusement trial avatars (official
  `createAvatarsAndSetToScene`, `initEnterSceneAvatar`, `recallInDungeonAvatars`): each slot's
  trial ids lent through player-core's reason 13 `TrialGrant::Activity` (a held trial avatar of
  the same avatar reused, a refused grant taking the slot's others back) and fielded alone with
  `set_scene_team` (`set_entry_team` on entry), the last level's others recalled; lent on `CharAmusementTeamSwitch` (a slot
  once) and on joining the context's scene (after `specified::enter_scene`, the lent ones again
  or the current level's); all recalled on `LeftScene`. With feature-activity, a won
  `CharAmusementEnded` goes to 062's `char_amusement::finish_stage` with its cost time, and
  official `checkGeneralMatch`'s and `onGeneralMatchSucc`'s char amusement cases
  (`check_general_match`; `start_by_match`: the world multiplayer, the host into the stage's
  dungeon with the matched team, the context keeping the match id).
- `chess.rs`: With world-play and feature-activity, 051's `ChessReads` from 062's
  `chess::opening_level`, `ChessDungeonSettled` to 062's `chess::on_dungeon_settle`,
  a `player_leaving` hook running `chess::deal_punish` for world-play's `leaves_running_play`
  (inside the leave, before a logout's save snapshot), and 071's `ChessMatchCheck` as
  `chess::check_match_dungeon`.
- `climate.rs`: With world-combat, 039's `ClimateChanged` onto player-core's four climate props
  (`CUR_CLIMATE_METER` as 100 times the meter) and the climate team buffs (official
  `refreshCurrentClimateServerBuffs`, also on `EnteredScene`), and the meter restored from the
  props on spawn, all behind `[game.world] climate_meter`. `ClimateMeterFull` moves the player
  to `trans_target` among the area's trans points (unlocks of the world owner, as official
  `Scene::isPointUnlocked`) through `begin_transfer`. `ClimateAreaChanged` and
  `ClimateTypeChanged` move 039's area play (`AreaPlayInfoNotify`, also in the login burst). With
  player-quest, `ClimateAreaChanged` re-runs the `CUR_CLIMATE` accepts
  (`QuestTrigger::ClimateArea`).
- `coin_collect.rs`: With world-play and feature-activity, 051's `CoinCollectChoice` reads 062's
  `coin_collect::chosen_skill` for the player; `CoinCollectChooseSkillReq` with the player's place
  (no scene, in a running coin collect gallery, free).
- `craft.rs`: With feature-craft and player-quest, `RecipeUnlocked` and `FoodCooked` as quest
  triggers, the learned recipe `WorldReads`, and the quest-gated combines' `CombineQuestReads`
  with their unlock and lock notifies on a step's accept and finish and a parent quest's end.
  world-ability's `AbilityCookRequested` is not routed: the cook request answers Escoffier's dish
  alone, with `FAIL` until its 7.2 rule is recovered.
- `crystal_link.rs`: With world-play and feature-activity, `CrystalLinkEnterDungeonReq` (the
  opening activity, then own single world, outside a dungeon and 062's `start_crystal_link`),
  the two teams' dungeon-only copies made on joining (trials of `TrialGrant::CrystalLink`,
  snapshots of `SnapshotKind::CRYSTAL_LINK`) with the fighting team's live ones fielded, the
  `CrystalLinkDungeonInfoNotify` at each scene init finish, the `SetUpCrystalLinkTeam` switch
  (groups dropped, only the live copies fielded, led by the first at the born point), the crystal
  link gallery kind (team groups at its start, a group the pack lacks as its row's ability on the
  copies, kill scores and buff notifies, the score in its info), and the recall on leaving the
  scene or logging out.
- `draft.rs`: With feature-match, the `MoveToDraftPositions` executor (official
  `transferPlayerToDraftPos`): each player in turn located at, then jumped to, the next draft
  position that resolves, a `points` entry of the group's script by group id alone, in the host's
  scene. With world-play, the `RunDraftExec` executor (official `onDraftProgressFinish`): a
  `Gallery` exec starts its gallery for every player of the host's scene; other execs only log.
- `dungeon.rs`: With world-dungeon, the `PlayerEnterDungeonReq` handler (first official's
  `NOT_IN_SELF_SCENE` without a scene and `FAIL` for a dungeon without a row, then world-dungeon's
  `entry::dungeon_exists`, official `checkDungeonExists`, on the requester's scene and own
  quests, its roster leg from player-core's `dungeon_records::roster_dungeons`, then a named
  quest's share config enter-dungeon point as the arrival, official
  `getEnterPosFromQuestConfig`), `enter_by_gm`
  (the console's `dungeon`: the same entry without that check, point 0) and the `EnterDungeon`
  intent executor (into the dungeon the player is already in, world-dungeon's `restart` with
  `Reenter`, as a card game restart enters a fresh duel table; otherwise player-core's `dungeon_records::check_enter`, world-dungeon's `check_enter`
  on the lone requester so a guest gets plot-in-MP before `MP_IN_MP_MODE`, world-dungeon's
  candidate team checks, then world-dungeon's `enter` from the player's scene and the point, a
  candidate team whole and then disbanded, each member on its way in locked to its
  `chosen_avatars` through player-core's quest team lock (a held quest lock is kept) until its
  `DungeonLeft` drops it without a preset sync (`unlock_without_sync`), so the co-op team from
  before the entry fields again; `team.rs`'s `may_enter` hook refuses each member's
  transfer), `enter_activity_dungeon` (with feature-activity: that entry, the effigy and slab
  picks' level entity configs when it created the instance, then `attach_start`: the
  start's `ActivityDungeon` and `SceneReviseLevel` on the new scene, which it returns, after
  feature-activity's `entered`; with world-play
  too, a char amusement start's `CharAmusementContext` for the instance's team and an Irodori
  chess start's cards as world-play's `IrodoriChessContext`), the `CandidateTeamChanged` route to
  `DungeonCandidateTeamInfoNotify` with each slot's avatar info, and the `DungeonSettled` route: each player's
  `dungeon_records::settle` (a co-op instance passes no first pass), then `DungeonSettleNotify`
  (result, close and use time, creator, fail conds, `tower.rs`'s tower part, else `trial_avatar.rs`'s first pass, else `activity_dungeon.rs`'s effigy or slab loop cancel, else `role_combat.rs`'s act settle; the row's settle shows from the first player's stats, keyed by `SettleShow::code`, a chest count followed by 0; `settle_strengthen_points` fills the strengthen advice on a lone player's run not won). The advice is player-core's `avatar::strengthen_point_data` over `team_strengthen_points`' choice: a tower run's teams, else empty in co-op, else the active team. `scene_strengthen_points` answers world-group's `StrengthenAdviceHook` with the same choice. With player-quest, a finished sub
  quest's `QuestStateChanged` to world-dungeon's `pass_input` (`PassInput::QuestFinished`), and
  the assumed `ResetPersistentDungeon` (own world only, world-dungeon's `reset_scene`) and
  `SetDungeonExitPoint` (world-dungeon's `set_exit_point`) exec intents.
  The `ItemUsed` of an `ITEM_USE_ADD_DUNGEON_COND_TIME` item goes to world-dungeon's `relax_time`
  with its play type and seconds times the count (`cond_time_relaxes`).
- `dungeon_entry.rs`: The `DungeonEntryInfoReq` handler (official `onDungeonEntryInfoReq`): a
  third request within a second is `FREQUENT`, scene 0 is the main scene, and these and a scene
  not live carry no `point_id`; world-dungeon's `entry::entrance_list` (the owner's unfinished
  quests by start time, daily domains by player-core's `dungeon_records::week_day`) with
  player-core's `dungeon_records::entry_info`, both from the world owner, and the roster pools
  of player-core's `dungeon_records::roster_dungeons` at the wall clock. The
  `GetDailyDungeonEntryInfoReq`
  handler (official `onGetDailyDungeonEntryInfoReq`): world-scene's `default_main_scene` from
  any world, the home included; world-dungeon's `entry::daily_entrances` with the requester's
  level, point unlocks and finished quests, each recommendation filled by
  `dungeon_records::entry_info` for the requester, the 7.2 `is_explorable` set from the
  entrance's explore conditions and `dungeon_id_list` the entrance's dungeons of the day, whose
  reward previews the 7.2 row shows. Each login holds the main world's `entry::unexplorable`
  entrances in player-core; a level up or a finished quest releases each `entry::newly_explorable`
  one, sends `DungeonEntryToBeExploreNotify` and feeds the player `DungeonEntryToBeExplored`
  (official `onTriggerDungeonEntryEvent`).
- `echo_shell.rs`: With feature-activity, the echo shell gadget's interact (the activity's check
  on both ops, then `interact_shell` and the gadget's `ShellAct`, from `interact.rs`), and
  `ChestOpened` and won `DungeonSettled` to the activity's chest and pass counts.
- `effigy_v2.rs`: With world-play and feature-activity, 051's `GALLERY_TYPE_EFFIGY_CHALLENGE_V2`
  kind (official `EffigyChallengeV2Gallery`) on 062's `ActivityDungeon::EffigyV2`: the start reads
  the level's difficulty row (T uses), the dungeon creator as host and the room's skill (a normal
  room's paired with the gallery id, a challenge room's picked); with a skill row the host's team
  gets the overall row's T skill value and the skill's team ability group, again when the host
  enters and off when the host leaves (no T uses left; a leave that empties the room through a
  `despawning` hook, since the room is gone before `LeftScene` runs) or the room stops; the four
  score keys and the info oneof (start time on the highest difficulty only); a `LuaSuccess` stop
  calls 062's `effigy_v2::room_finished` for each gallery player in the room.
- `electrohercules.rs`: With world-play and feature-activity,
  `ElectroherculesBattleSelectDifficultyReq` (official `selectGalleryDifficulty`): 062's stage
  check, the own big world, the level's gallery prepared (world-play's `prepare_for`) with its
  level (`init_detail`) and `EVENT_SELECT_DIFFICULTY` raised on it; the control group's Lua
  starts it. The gallery's settle goes to the owner's activity with its own world check.
- `equip.rs`: The `WearEquipReq`, `TakeoffEquipReq` and `AvatarUpgradeReq` handlers: official
  `isCurAvatarOnScene` (`AVATAR_NOT_ON_SCENE`) and `findFormalAvatar` (`CAN_NOT_FIND_AVATAR`),
  then player-core's `equip`, and `upgrade_in_order` (the 3.4 pair when its count is set, then
  each 7.2 `item_param_list` entry, stopping at the first refusal);
  `AvatarEquipChangeNotify` to the world for each avatar whose slot changed, the weapon's entity
  id from world-scene's `OnField`, renewed first on a weapon wear (`renew_weapon_id`), and after
  a `WeaponSkinChanged` for a field avatar, past the response; the upgrade's fight prop maps
  from player-core's `fight_prop_map`.
- `exploration.rs`: Explore points from `ChestOpened`, `Gathered`, temple `GadgetInteracted` and
  items obtained in an owned domain, `GetInvestigationMonsterReq` (with a group's next refresh,
  loaded or saved, and a boss chest's resin with the weekly boss discount), `InvestigationMonsterUpdateNotify` to a tracker on `MonsterDied` and `GroupsReplaced`,
  the `CityActionRequested` executor (official `replaceAmberWindWithNewGadgetId`: in the owner's
  world, each gadget of the old id in a loaded group of the city removed and made again from its
  config), world-gadget's `CityLevelRead` over the owner's statue levels, and the
  `NotifyOfferingGroup`, `NotifyTransPointGroup` (`EVENT_UNLOCK_TRANS_POINT` to a loaded group of
  the point's scene), `GroupRequest` (a refresh sent on as `RefreshGroupSuite` in the group's
  scene) and `BlossomReads`
  (`can_register_groups`, the scene tag read over world-scene's `active_scene_tags`) wiring; the
  `RegionSearchAbilityGroup` executor (world-ability's none filter, a group already in the asked
  state left alone) and, with feature-widget, `RegionSearchReads::water_sprite_pos` (the
  quick-use water sprite in a world scene); the
  blossom feeds (`SceneTagChanged` and `GroupsReplaced` to the owner's camps, world-gadget's
  `BlossomChestOpened` to its claimer's watchers) and the `GrantBlossomBagReward` executor (one
  roll to each player whose current avatar stands within `CONST_VALUE_BLOSSOM_BAG_REWARD_RADIUS`
  of the group, granted with the stack limit);
  with player-quest, `CityLevelChanged` and `AranaraStateChanged` as quest triggers, the
  `SetAranaraCollection` executor and the city, request and Aranara `WorldReads`; the
  `GroupLinkReads` (with feature-activity, the schedule of a record inside its window) and `ActivitySettled`
  unregistering the settled activity's group link bundles; with feature-activity also the
  blossom activity cond read (official `isActivityCondMeet`) and 062's `ActivityCondChanged` to
  the player's own blossoms, 062's `UnregisterGroupBundle` and `UnregisterActivityBundles`
  executors, 062's `OpenRegionSearch` and `CloseRegionSearch` as 069's region search `change`
  (with `RegionSearchReads`: the activity cond, group places, the avatar and the relogin flag),
  062's `RegionSearchFinishReads`
  and `RegionSearchFinished` to 062's cond refresh, the winter camp's
  `WinterCampReads` (a group's gadget count from its script) and a successful
  `ChallengeFinished` to the scene owner's winter camp battle stage with the group's bundle; `PlayerJoinedWorld` sends the guest
  the host's `WorldOwnerDailyTaskNotify` (player-quest's `daily::world_notify`),
  `WorldAllRoutineTypeNotify`, `WorldOwnerBlossomBriefInfoNotify`, `GroupLinkAllNotify` and
  `DeathZoneInfoNotify`, the owner's first `SceneInitFinished` (again after a `Login`) the first
  four (the 7.2 client drops the marks of bundles it hears before it knows the world's owner,
  and the commission marks of a list heard before a level loads),
  and every `SceneInitFinished` the owner's `DeathZoneInfoNotify` and the entering player's
  regional play (`regional_play::enter_scene`, its ability groups put on the team, or on every
  avatar for a non-team play; held plays end on `LeftScene` and in a `PlayerPhase::Leaving`
  hook, as a logout or going home despawns the player first), and world-ability's
  `RegionalPlayVarHooks` filled with `set_var` and `add_var`; a 1 s player-clock timer per
  player walks the scene's common polygons (official `PlayerPolygonComp::updatePolygon`) and
  sends `PlayerDeathZoneNotify` when the zone stood in changes, and runs the death zone play
  each check (`death_zone_play::on_check`, its erosion level SGV set on the team), then every
  other held play's step (`regional_play::on_timer`); `RegionalPlayHooks` (the status to
  world-scene's area play, the light stone's group refresh with feature-widget, the team SGVs on
  the team entity) and `michiae_play::post_enter_scene` on `TransferFinished`; every scene
  entry runs that walk at once, then `on_change_polygon` on a changed zone and `resume` in a
  world or room scene; `HuntingReads` (the
  game hour from the world clock, the climate from `PlayerWeather`) and the hunting and routine
  feeds from `MonsterDied`, `Gathered`, `ChallengeFinished` and quest gadget `GadgetInteracted`
  (`finishes_clue`). `DropBundleReward` lands a reward the bag refused, under its reason, as official
  `Scene::dropItems` at the current avatar in its scene, else at the hint group's place. With
  feature-activity, the `GroupBundleReads` (with the hint group and player positions, the
  latter the owner's main world place outside a big world scene, and the hint group's variable
  in the owner's main scene, loading the group when it is not), the `RegisterGroupBundle` executor (sending its `BundleTold`
  notify only after a register that succeeded), the `ShowGroupBundleMark` and
  `ActivateGroupBundle` executors and `GroupBundleFinished` to the activity kinds and conds.
- `facts.rs`: The fact writer for player-core's `WorldFacts` (player count, own world, host,
  scene, dungeon, world mp mode), feature-match's `MatchFacts` (the big world's owner, none in a
  home, the players host first then by uid, in a dungeon, with world-play the enabled scene play
  battles) and `FieldAvatars`, rewritten for every
  player on `Spawned`,
  `EnteredScene`, `LeftScene`, `SceneTeamChanged`, `SceneInitFinished`, `PlayerJoinedWorld`,
  `PlayerLeftWorld` and after `set_world_mp_mode`, written only when changed and never removed.
  World-scene's `SceneUnlockFacts` (`scene_unlock_facts`: the unlocked world scenes and each
  scene's forces of player-core's `SceneProgress`, `map_layer_scenes` and
  `map_layer_group_scenes`), written for the player on `Spawned` (empty without `SceneProgress`)
  and on its `SceneUnlocked`, `SceneLocked`, `ForceChanged` and `MapLayersChanged`, only when
  changed. World-scene's `team_changed` hook (`rebuild_resonances`, official `onSceneTeamChange`):
  `FieldAvatars`, player-core's resonance `rebuild`, then world-ability's `sync_field_grants`
  over the field, before every team change's scene team update is built (step 4, `grow_field`,
  `leave_world`, the init burst); the loaded avatars hear their `AbilityChangeNotify` after it.
- `fishing.rs`: With feature-exploration and world-gadget, the fishing requests (official
  `FishingHandler`) over world-gadget's fish pool, each step in official order:
  `EnterFishingReq` (the traveler swapped in to lead, official `changeDefaultAvatar`, the old team
  kept in `AnglerTeams` under the pool it was saved for and restored on that pool's
  `AnglerExited`, or at once by the `Leaving` hook, before the save), `StartFishingReq`, `FishCastRodReq` (the bag's bait, `set_last_rod`,
  `report_shock`), `FishBiteReq` (the bait paid), `FishBattleBeginReq`, `FishBattleEndReq`
  (official `onFishingSucc` and `tryGrantFishReward`: pure `catch_pay` reads the reward row and
  the fish's then the pool's drops (a fish row with no drop id takes its `Server/FishDrop.json`
  row, rolled by `fish_drop_items`), the bag checks follow, the talent bonus falls back to the
  plain reward, `Paid` fills the reply; the compound unlock with feature-craft, the fish's
  Archive entry with feature-achievement, the `FishingSucc` quest trigger and the watcher
  reports) and `ExitFishingReq`.
- `fleur_fair.rs`: With world-play and feature-activity, 051's `FleurFairReads` from 062's
  opening `FLEUR_FAIR` activity and its `latest_dungeon_section`, for the type 2 play's init;
  `FleurFairDungeonFinished` to 062's `dungeon_finished` and `FleurFairDungeonWon` to its
  `dungeon_won`; `FleurFairMusicGameStartReq` (refused while a gallery of the scene runs) and
  `FleurFairReplayMiniGameReq` (the scene owner's jump to the gallery's revive point).
- `fungus_fighter.rs`: With world-play and feature-activity, 051's
  `GALLERY_TYPE_FUNGUS_FIGHTING_CAPTURE` kind, whose score update captures the monster its
  `group_id` and `config_id` name for the gallery owner (062's `capture`, official
  `FungusFighterCaptureGallery::updatePlayerScore`).
- `fungus_training.rs`: With world-play and feature-activity, 051's
  `GALLERY_TYPE_FUNGUS_FIGHTING_TRAINING` kind (its score update to
  `FungusFighterTrainingInfoNotify`) and 062's training runtime on the world: the entry's skill
  count as a team server global value, the leave, the fungus deaths, each round's gallery settle
  (the dungeon settle, the transfer with enter reason 88, the fungus removed) and the spawner;
  the console's `fungustrain select`, `backup` and `clear`.
- `gacha.rs`: With feature-gacha, the `AppendGachaRecords` executor (dbgate's `gacha.append`,
  fire and forget with `warn!`), the `IssueAuthkey` executor (sdk's `authkey.issue` for the
  player's account and this region, answered on the world through `on_authkey_issued`) and the
  world init and spawn hook that fetch multi's calendar into the world (`multi/calendar.rs`);
  `GachaReload` and `reload`, the console's `gacha reload` (the gacha area read again from
  `resources.path` and checked by `check_reload`, then `reload_banners` in every listed world,
  one reload at a time), and the world init that swaps in the tables last reloaded.
- `gacha_activity.rs`: With feature-activity, feature-widget and world-gadget, world-gadget's
  `Gathered` (the gatherer, the gather row's item), `TriflePicked` (the picker, the item, as a
  gather target) and `BossKilledByHate` (each uid on it) to 062's gacha activity
  `update_target` with the player's quick-use widget (official `onGatherEvent`,
  `onTrifleEvent` and `onMonsterBeKilledByHateListEvent`).
- `game_time_lock.rs`: The world owner's `IS_GAME_TIME_LOCKED` prop mirrored onto world-scene's
  `lock_game_time` on each `PropChanged` and on the owner's spawn (a guest's prop is ignored), and
  player-core's `ClientTimeLockChanged` to `set_client_lock`.
- `gcg_festival.rs`: With feature-activity and feature-gcg, feature-gcg's `GcgFestivalReads`
  answered from 062's `open_mode_schedules`, for the festival match check.
- `gcg_pve.rs`: With feature-activity and feature-gcg, the 7.2 `GCGPVEStartGameReq` (330): the
  opening `NEW_ACTIVITY_GCG_PVE` record's schedule handed to feature-gcg's `duel::start_pve`;
  062's `GcgPveReads` answered from feature-gcg's `GcgPve` bests, and feature-gcg's
  `GcgPveHooks` filled to resend the opening record's info before the settle and, as
  `opening_schedule`, to name the opening Endless Swarm or puzzle record's schedule for a stage
  start.
- `graven_innocence.rs`: With feature-activity, `GravenInnocencePhotoFinishReq` (no 7.2 command
  id): the player's current scene handed to 062's `finish_photo`; `RefreshPhotoGroups` raises
  `EVENT_GRAVEN_PHOTO_REFRESH_GROUP` on each of the bundle's active groups.
- `hide_and_seek.rs`: With world-play and feature-activity, official `startHideAndSeekByGm`
  (`start_hide_and_seek`: the opening `HIDEANDSEEK` or `ACTIVITY_CLOSE`, the world owner or
  `DRAFT_NOT_IN_MY_WORLD`, a big world scene, the map row, 2 to 4 world players with 062's
  `choose_hunter` over their hider counts as hunter, else `FAIL`; 062's counter, then 051's
  `start`), `running_play`, the pick page's requests routed as official (a guest's through the
  world owner's activity): `HideAndSeekSelectAvatarReq` (pick stage, the picked formal avatar as
  the player's one-avatar co-op team, the team it replaced kept, then 051's notify) and
  `HideAndSeekSetReadyReq`, neither answered, and `HideAndSeekSelectSkillReq` (051's
  `select_skills`, answered), `HideAndSeekEntered` counting the player's identity, and
  `HideAndSeekEnded` putting each kept team back once no play runs and clearing the owner's
  activity while it holds that play index and no play of it runs; 071's `HideAndSeekMatch` as the
  world owner's running play's match id; official `startHideAndSeekByMatch`
  (`start_hide_and_seek_by_match`: the world owner, the map's conds, the team's first player with
  the most hider plays as hunter, the play keeping the match id; `world_team` for the GM twin) and
  official `checkGeneralMatch`'s hide and seek case (the opening activity's maps whose conds hold
  as the unit's params), and `HideAndSeekDisappeared` banned through 071's `force_quit` (once
  when disconnected, by 062's `count_away` when back).
- `home.rs`: With world-home and feature-home, 052's arrangement, comfort, level and merchant
  events routed to the owner's player side (here or through the locator), 075's first realm,
  unlocks and friend option (`set_enter_option`) into the loaded home world or
  `RuntimeEnv::home_pending` (the latest per `HomeFact`) for `apply_pending` after a restore,
  the `AddHomeExp` executor (dropped with no home loaded), the console's `set_level_by_gm` (an unloaded
  home started first, the owner's copy set at once), the `FurnitureMakeHelp` offline op
  handler (the help's own time) and 075's `SendFurnitureHelp` sent as that op through multi as
  the visitor, multi's answer handed to 075's `make::help_sent`, and
  world-scene's `WorldSceneListSent` to every player in the owner's loaded home (skipped with none,
  a list older than the last sent dropped), and in the login burst outside a home 075's kept
  `HomeMarkPointNotify`, `HomeBasicInfoNotify` (075's snapshot with 052's `owner_shop_info`, a spot it rolls stored by
  075's `on_spot_rolled`) and the current realm's
  `HomeComfortInfoNotify`, between 075's comp info and the rest of its notifies; it registers
  033's `EnterHome` executor (`coop/home_entry.rs`), whose `start_home` runs `apply_pending`,
  and the multi glue's `BlueprintCall` executor (`multi/blueprint.rs`); 075's `AwayOwnerCall`
  executor (the copy apply to an owner outside its home, through the locator to the owner's
  world here, else `owner_unreachable`) and `PlayerApplyCreateBlueprintResultReq` (075's `on_apply_result` in the own home, else
  relayed into the owner's home with `on_apply_result_away` and its reply sent back, `FAIL` with
  no home of the owner here).
- `home_world.rs`: Home requests run in the home world with the requester's player side:
  `HomeUpdateArrangementInfoReq` (the blocks the 7.2 client leaves out kept as they are, then
  052's `check_update` with the owner's furniture, avatars, suites, bgms, open state and granted blocks,
  then `apply` and 052's `HomeMarkPointNotify` to the saver), the owner's default furniture (052's `default_grant` on each entry into a scene
  of the owner's home and for every entered scene on `HomeLevelChanged`, recorded in 075),
  `HomeChangeModuleReq`, `HomePlantSeedReq` (the seeds as
  a cost, then 075's `plant_sown`), `HomeEditCustomFurnitureReq` (052's check, then its repair with the owner's item
  counts), `HomeUpdatePictureFrameInfoReq` (052's frame, then 060's `check_picture` on the
  owner), `HomeSceneInitFinishReq` (the owner's reward events, then 052's after-init notifies,
  then 075's `HomeBlueprintInfoNotify`), `HomePreviewBlueprintReq` (075's `blueprint::preview`
  with 052's edit mode, the current realm and its unlocked exterior blocks, and the scene the
  player stands in),
  `HomeCreateBlueprintReq` (075's `blueprint::on_create` with 052's current realm and room and
  the owner card's nickname), `HomeLimitedShopGoodsListReq` and `HomeLimitedShopBuyGoodsReq` (watcher
  `HomeLimitedShopBuy` for a buy in another's home); 052's `HomeBasicInfoNotify` and the comfort
  notify on a player's first home scene of the world (the owner's home open state and
  `OwnerFacts` applied first), the basic info alone on each later home scene entry (the 7.2
  client asks for the scene's arrangement on it) and both after a room change. `OwnerFacts`,
  `owner_facts` and `apply_owner_facts`: unlocks, friend option, nickname and the blueprint
  friend option (075's `keep_home_option`), and for a home
  without a realm the owner's current realm (else the first) at its trust rank, from the default
  save. After a successful save or realm change, `LayoutSaved` queues behind 052's facts and
  calls 075's `snapshot::on_layout`; the owner's first home scene reports 075's
  `self_home_entered`, and each entry into any home's room, a friend's included, its
  `home_room_entered`; 052's `HomePlantGathered` calls 075's `plant_gathered` for the harvester.
  `FurnitureMakeHelpReq` calls 075's `make::help_owner` with the home root; 075's
  `MakeSlotsChanged` and the owner's first home scene store the owner's slots as `HomeMakeCopy`
  on the root through 075's `make::store_copy`.
  As the owner leaves its home (`PlayerPhase::Leaving`), 052's `current_mark_points` goes to
  075's `on_owner_left`, kept for the realm map outside and sent.
  Player-core's `CostumeChanged` of an avatar in 075's `HomeSnapshot::deployed`, in a home world
  only: 052's `change_companion_costume` in the player's own home, else 075's
  `on_companion_costume` (official `onAvatarCosumeChangeEvent`). `dress_companions` (official
  `updateAllHomeAvatarCostumeInfo`): the current realm's companions wear the owner's worn
  costumes (`worn_costumes`) through 052's `dress_companions`, on the owner's
  `HomeSceneInitFinishReq`, an applied save and an accepted realm change; the last two then end
  every running companion summon event (052's `summon::clear_all`).
  `HomeUpdateFishFarmingInfoReq`: 052's `fish::check_update`, every pond's fish against the
  owner's item counts (`HOME_FISH_COUNT_NOT_ENOUGH`), then `apply_update` and the fish notify to
  the requester; the 7.2 reply has no command id yet and is dropped.
  `HomeUpdateScenePointFishFarmingInfoReq` (22050): `fish::check_point_update`, every pond's and
  scene point's fish against the owner's items, then `apply_point_update`,
  `HomeScenePointFishFarmingInfoNotify` (2070) and the reply (6433).
- `hunting.rs`: With feature-exploration and world-gadget, the bounty glue: the
  `HuntingAbilityGroup` executor (world-ability's none filter), `NotifyHuntingFinal` as
  `EVENT_HUNTING_FINISH_FINAL` to the loaded final group, `PlayerJoinedWorld` to
  `hunting::on_guest_entered`, `GroupMonstersCleared` and `GroupsReplaced` to the world owner's
  chase, `LeftScene` to `hunting::on_left_scene` and `natlan_bounty::on_left_scene`, the owner's
  `EnteredScene` into their own main scene to `hunting::on_entered_main_scene`, and the
  `NatlanBountyMonster` executor (the Natlan bounty monster spawned in the main scene, removed,
  its `MonsterDied` to `natlan_bounty::on_monster_killed`).
- `instable_spray.rs`: With world-play and feature-activity, `InstableSprayEnterDungeonReq` (base
  915, never answered: the opening activity, own single world, outside a dungeon, then 062's
  `start_instable_spray`), the picked avatars' copies on joining, the round's
  `InstableSprayLevelFinishNotify` on scene init, the recall on leaving, and the
  `GALLERY_TYPE_INSTABLE_SPRAY` kind: level cache and team groups at start, kills and buff times,
  `InstableSprayGalleryInfoNotify`, the round end (next level or dungeon success) and its info.
- `intents.rs`: Intent executors: `SubmitAudit` and `SubmitRenameAudit` (deferred `POST`s off the
  world task, tracked by `RuntimeEnv::audits`), `RequestSave` (save's `request_save`),
  `TransferPlayer` (`map_dest`, `map_reason`, then world-scene's `begin_transfer`), and on an avatar
  by guid world-combat's `heal`, `add_energy`, `revive`, `add_server_buff` and `del_avatar_buff` for
  `HealAvatar`, `AddAvatarEnergy`, `ReviveAvatar`, `AddServerBuff` and `DelServerBuff`;
  player-core's `check_cost` and `pay` for `UseItemFromAbility` (at most the held count,
  `ACTION_REASON_ABILITY`).
- `interact.rs`: The `GadgetInteractReq` handler: world-gadget's `plan` and `record_distance`,
  player-core's `check_cost` (all a `Start` does, as official `interactCheck`), the reward rolled
  with player-core's `roll_drop` (the roll less the lines its limit type forbids) at the player's
  level, a chest roll split and landed by world-gadget's `split_drops`, then `check_loose` for a
  chest or `check_grant` for a gather point, a caught env animal (monster or gadget) or a picked
  trifle, under `OPEN_CHEST`, `GATHER`, `MONSTER_ENV_ANIMAL`, `GADGET_ENV_ANIMAL` or the trifle's
  own reason; only then `pay`, the `chain_buff` team buff read from the world owner's chain level,
  `grant` of the bag lines (a chest's one by one through `grant_with_stack_limit`, as official
  `Scene::dropItem`) with a `DropHintNotify` each (chests and pickups), player-core's
  `flush_item_notifies` (so the item notifies go out before the gadget's packets, as official),
  the chest's world drops, and world-gadget's `apply`, items first. An auto-pick chest grants its
  whole roll instead when `check_grant` passes, with no drops and no hint. A failed roll answers
  `FAIL`, and a drop that can reach an item `classify` refuses answers
  `GADGET_INTERACT_COND_NOT_MEET`, unless it is a `useOnGain` material or coin 131 or 145 landing
  on the ground, which opens the chest and waits there. A picked `useOnGain` material is used, not
  granted: an energy particle or orb goes to world-combat's `use_energy_item`. A reward statue
  takes world-dungeon's statue path first (`OPEN_STATUE`): world-gadget's `interact::reachable`
  (`ENTITY_NOT_EXIST` unseen, `DISTANCE_LONG` too far, either with interact type `NONE`),
  `statue::plan`, `check_cost` (Primogems at player-core's `resin::purchase_price`),
  feature-activity's `pick_op_bonus` for an op activity claim (its ratio as the rolls, one roll
  and no spend past `over_double_limit`, the bonus spent by `use_op_bonus` after the grant's item
  notifies; without feature-activity `FAIL` for an uncovered source, else not open), a Reunion
  privilege claim's use spent by feature-reunion's `use_privilege` after the same notifies, the statue's
  drop rolled once (three times for a stand-in resin), `FAIL` on an empty roll, `check_loose`,
  then `pay` (a Primogem claim counted as the day's resin purchase), `grant` under
  `DUNGEON_STATUE_DROP`, `GadgetAutoPickDropInfoNotify` with what was granted (official's statue
  drop reason shows it) and `statue::apply`; a `Start` op only checks. A blossom chest takes
  world-gadget's `blossom_chest` path the same way (`OPEN_CHEST`): `reachable`,
  `blossom_chest::check`, open state 45 set if closed (official `interactCheck`),
  `blossom_chest::plan`, `check_cost` (any item refusal `RESIN_NOT_ENOUGH`, as official; Primogems
  as the statue's), `pick_op_bonus` and `use_op_bonus` for an op activity claim, `use_privilege`
  for a Reunion privilege claim, the drop rolled
  once (three times for a stand-in resin), `FAIL` on an empty roll, `check_loose`, then `pay`,
  `grant` under `OPEN_BLOSSOM_CHEST` and `blossom_chest::apply`; a disabled one answers
  `GADGET_NOT_INTERACTIVE`. A boss chest takes world-gadget's `boss_chest` path (`OPEN_CHEST`):
  `reachable`, `boss_chest::check`, then `take_boss_chest`: the week's takes from player-core at
  or above the script's `take_num` (in a dungeon, its serial's `maxTakeNum`)
  `BOSS_CHEST_WEEK_NUM_LIMIT`, open state 45, original resin only (the script's `resin`, halved by
  the weekly boss discount on a listed world boss or weekly boss dungeon), `check_cost`
  (`RESIN_NOT_ENOUGH`), then the drop at the boss's level, `FAIL` on an empty roll, `check_loose`,
  the take counted (per serial in a dungeon), `pay`, `grant` under `OPEN_WORLD_BOSS_CHEST`, the
  discount counted and `boss_chest::apply`. Its appear carries each qualified player's weekly
  discount in the scene. A general reward gadget takes world-gadget's `reward` path
  (`GENERAL_REWARD`): `reachable`, `reward::plan`, `check_cost` (any refusal `RESIN_NOT_ENOUGH`),
  then under `TAKE_GENERAL_REWARD` the reward id's items through `check_grant` and `grant`, or the
  `drop_id` rolls to the bag when auto-picked and they fit, else dropped at the gadget like a
  chest's, and each `drop_map` drop dropped there; then `pay` and `reward::apply`.
- `irodori_chess.rs`: With world-play and feature-activity, 051's `IrodoriChessRecord` over
  062's `chess_dungeon_settled`, the Irodori chess settle's level record.
- `irodori_master.rs`: With world-play and feature-activity, `IrodoriMasterStartGalleryReq`
  (062's checks, the level's scene, official `checkCanStartGallery`'s owner-alone checks,
  world-play's gallery, then a reason 82 jump to the level group's own point, `group_point_dest`
  shared with `vintage.rs`; its reply has no
  base command id), the arrival's dynamic group registered and loaded, trial (reason 8), buffs
  dropped and `EVENT_SELECT_DIFFICULTY`, `IrodoriMasterGalleryCgEndNotify` (the clock and
  `EVENT_IRODORI_MASTER_READY`) and the `GallerySettled` recycle (the group unregistered before
  the owner is looked up), `IrodoriMasterGallerySettleNotify` and 062's `master_settled`.
- `item.rs`: The `WeaponUpgradeReq`, `CalcWeaponUpgradeReturnItemsReq`, `WeaponPromoteReq`,
  `WeaponAwakenReq`, `ReliquaryUpgradeReq`, `SetEquipLockStateReq` and `UseItemReq` handlers:
  official `isCurAvatarOnScene` (`AVATAR_NOT_ON_SCENE`), then player-core's handler, `set_lock`, or
  `check_use` on the `UseTargets` built from the field, `Life` and `satiation_full` (the
  `ChooseAvatar` avatar as the player avatar) and the Spiral Abyss level verdict (`IN_TOWER_LEVEL`,
  official `checkIsAllowUseItem`), then
  `consume` with each `ItemEffect` applied through world-combat: `add_energy` (reason
  `ENERGY_BALL`, the item id), `change_stamina`, `heal` (reason `AddItem`) on the living targets,
  `revive` (reason `AddRevive`, `ReviveHp::Kept`), `add_team_buff`, `add_avatar_buff` and
  `add_satiation`, or world-gadget's `spawn_at_avatar` for `MAKE_GADGET`. A revive with
  `is_enter_mp_dungeon_team` then goes to `team.rs`'s `add_revived_to_share`.
- `ley_line.rs`: With feature-activity, the Stygian Onslaught team confirm (20391): 14271
  from inside the fight and 14283 from a co-op world, then feature-activity's `start_ley_line`
  and `dungeon.rs`'s `enter_activity_dungeon` at point 0, answered by 28510; the fight's first
  `ChallengeStarted` on the scene, and a `DungeonSettled` holding `LeyLineFight` for its creator
  only: `fight_won` timed from that start (`clear_time`), else `fight_lost`; the artifact claim
  (22026): feature-activity's `reliquary_claim` and `roll_reliquary_items`, or without a drop row
  the domain statue's drop through `interact.rs`'s `reward_items` (`roll_statue_drop`), priced as
  the domain's statue (`claim_cost`, `interact.rs`'s `check_claim_cost` and `pay_claim`),
  answered by 9785; the claim's resin (`claim_rolls` times the statue's) to `claim_paid`; the
  claim ended on every scene leave and on a confirmed fight (`end_reliquary_claim`).
- `luminance.rs`: With world-play and feature-activity, a `GallerySettled` carrying 051's
  luminance stone settle goes to 062's `final_gallery_settled` for its player (a client quit as
  official `GALLERY_STOP_CLIENT_INTERRUPT`, home when the world's owner is that player).
- `mechanicus.rs`: With world-play and feature-activity, 051's `MechanicusDungeonSettled` goes to
  062's `mechanicus::dungeon_settled` for its player (the kill and difficulty watchers).
- `matched_play.rs`: With feature-match, the `StartMatchedPlay` executor (official
  `onHostUnitMatchSucc` and `onGeneralMatchSucc`): with world-play an mp play target jumps the
  host's open mp play (`mp_play_battle.rs`), then goes to `scene_play.rs`'s `on_match_succ`, and
  with feature-activity a general match, once coop's `mp_mode_available` passes on the host,
  goes as hide and seek to `hide_and_seek.rs`'s matched start on the drawn map, a char amusement one to `char_amusement.rs`'s `start_by_match`, a bounce conjuring
  one to nothing (official's default case); anything else only logs, as official for a play that
  is not open. With feature-activity, 071's `ActivityMatchCheck` (official `checkGeneralMatch`'s
  switch: hide and seek, bounce conjuring and char amusement, any other sub type closed).
- `mist_trial.rs`: With world-play and feature-activity, 051's `GALLERY_TYPE_MIST_TRIAL` kind
  whose `on_start` is official `MistTrialGallery::onStart`: the owner's opening mist trial level
  row (062's `opening_schedule` and `level`) for the gallery's dungeon, its
  `serverGlobalValueKey` set to 1 on the owner's team entity in that scene; nothing without the
  owner, off a dungeon, or without the activity, the row or the team entity. Joining a scene
  whose context is 062's `MistTrial` lends its picks (official `checkGrantDungeonAvatars`: reason
  4 trial avatars and `MIST_TRIAL_ACTIVITY` mirrors as the scene team through `set_entry_team`,
  all taken back when one fails), leaving any scene recalls them (a logout in a
  `PlayerPhase::Leaving` hook, before the save), and a settled mist trial gallery of the dungeon's
  creator goes to 062's `gallery_settled` with the lent team, the strongest blow and the avatar
  that dealt it, the damage borne, bursts and reaction counts, a success being `LuaSuccess`. The first joining enables world-combat's mist
  trial stats with the level's `statisticsIdList`; `MistTrialStatRaised` of a player in the scene
  reports 062's `DUNGEON_MIST_TRIAL_STAT`; `GadgetStateChanged` and `ChallengeFinished` feed
  the counts; `DungeonSettled` settles them and calls 062's
  `dungeon_settled` per settled player.
- `mod.rs`: `PLUGIN` (`game-seam`), registered last by `GameBuilder`.
- `monster_drop.rs`: The `MonsterDied` subscriber, official `Monster::dropDie`: per drop owner,
  the script `drop_id` (else its `drop_tag` row from `Server/MonsterDropTag` at the monster's
  level, rolled `dropCount` times) then the excel `kill_drop_id`, each rolled with player-core's
  `roll_drop` under the source's limit type at the owner's level, split, with no bag check (as
  official), bag lines granted one at a time under `MONSTER_DIE`, each clipped at its stack
  limit (official `addItemBatchWithStackLimit`), with `flush_item_notifies`, the rest landed
  by `spawn_world_drops` around the monster. The `MonsterHpDropped` subscriber, official
  `dropChangeHp`: the same per owner, under `MONSTER_CHANGE_HP`. The `GadgetDied` subscriber,
  official `Gadget::dropDie`: the script `drop_id` once at each owner's level under `GADGET_DIE`
  and the gadget's `DieDrop::item_limit`, the same way. The `SubfieldDropped` subscriber, official
  `subfieldDropItem`: the subfield's drop once per owner under `SUBFIELD_DROP` and the subfield
  row's limit type, the same way. `drop_for` returns the roll, which `tree.rs` reads.
- `mp_play.rs`: With world-play, feature-match and world-group, official `PlayerMpPlayComp`
  over feature-match's records: `open` and `close` (the entry's groups loaded or unloaded on the
  player's own main world only; with `MpPlayHeadGroups`, `[game.groups] mp_play_head_groups`,
  its born, reborn and reward groups too) for the GM `mpplay` and feature-activity's `ToggleMpPlay`, the
  own-world login reload of an open play's groups and of a reward gadget still owed, and
  world-gadget's `MpPlayRead` (the world owner's open play and its prepare end); with
  feature-activity, `MpPlayReads` (the target of a player's first play of a type, open or closed).
- `mp_play_battle.rs`: With world-play, feature-match and world-group, official `BaseMpPlay`'s
  battle over feature-match's records: `JumpMpPlay` and the match success's jump (born point
  jumps, a single world turned multiplayer), the 5 s player count, the prepare countdown and
  battle with their notifies and group events, the interrupt and pull back, a close's leftovers,
  world-gadget's `MpPlayBattleHooks` (the crucible play's start joining each player's battle
  watchers, its scores fed as Crucible watcher events with each title, and its settle: the settle
  event to each player and, with feature-activity, to each player's Crucible activity, then the
  battle watchers dropped; a halfway join or leave adds or drops one player's), the reward gadget
  and its take (called from `interact.rs`), and the GM clear's leftovers.
- `pari.rs`: With feature-exploration, `OfferingPariSearchReq` and
  `OfferingPariTakeFinishRewardReq` over the hint gadgets of the pari row's group scripts (a
  group in no block in the scene of the row's listed ones; got when world-group's `dead_gadgets`
  holds them) and the avatar's main scene position, the same read installed as
  `PariPointsRead` for the offering data's count, and `Gathered` and `GadgetDied` passed to the
  world owner's `point_got` with their gadget id.
- `pathfinding.rs`: The `PathfindingEnterSceneReq` and `ToTheMoonEnterSceneReq` handlers, both
  answering `SUCC` with no nav data loaded, and `QueryPathReq` and `ToTheMoonQueryPathReq`,
  answered, once official's type and destination checks pass, with a straight line from the
  source to the first destination (`079#scene-nav-data`); the 7.2 `ToTheMoonQueryPathReq`
  option `FIRST_CAN_GO` goes to the first of `destination_pos_list`; `ToTheMoonAddObstacleReq`,
  answered with its `query_id`, retcode 0 and no dynamic nodes, as no nav data keeps obstacles.
- `phlogiston.rs`: 055's `CurPhlogiston` prop shown on the owner's team entities as the server
  global value `CONST_VALUE_PLAYER_PHLOGISTON_TEAM_SGV_KEY` names, set on each change and seeded
  on a new team entity, where the 7.2 phlogiston bar reads it; world-ability's
  `PhlogistonChanged` applied to the prop up to the limit, rounded up with the owed fraction held
  and the exact value shown.
- `quest.rs`: Quest routes when player-quest is registered: the `Login` hook taking a pending
  rewind move of the own world, a big-world one as the return location, a room one as the saved
  scene at the point (`SavedPresence.cur_scene` and the room's owner location), `WorldReads` (location, the owner's
  level tags in the player's scene, a group gadget's state, the game clock, the scene whose
  scripts hold a group (`group_scene`, shared with the exploration seam), the position its
  scene block lists for a group, the current avatar on scene, the current avatar dead, a group in reach, the current dungeon, a
  scene dummy point's position, the gadget id of the vehicle ridden, the group and config of a
  gadget of the player's scene by entity id), `EnteredScene` (a dungeon scene's of enter type `ENTER_DUNGEON` also as `EnterDungeon`; the
  owner's own home world scene as `Entered::MyHomeWorld`),
  `DungeonSettled` (`FinishDungeon` or `FailDungeon` per player), `DungeonStatueClaimed`
  (`DungeonOpenStatue` to the claimer), `SkillSucceeded` (not the
  caster's normal attack) and `AvatarSkillStarted` (the owner) as `Skill`,
  `LeftQuestSceneRange`, `GroupTriggerFired` (the avatar's player, its
  `TriggerExcelConfigData` id), `MonsterDied` (`KillMonster`
  to the killer, `MonsterDie` to the owner), `GadgetDied` (`GadgetDestroyed` to the owner),
  `GadgetInteracted` of a quest gadget (`InteractGadget` to its user), world-ability's
  `PlayerTrainCalled` (`PlayerTrainCalled` to the caller), `VehicleEntered`
  (`EnterVehicle` to the rider), with world-gadget a `VehicleExitHooks` entry (`LeaveVehicle`
  to the rider), `GadgetStateChanged`, `GroupMonstersCleared`,
  `LevelTagChanged`, `GameHourPassed` and `GameTimeChanged` (the owner), a cleared pattern
  group of scene 3 as `PatternGroupCleared` and `ChestOpened` (the chest group's block entry
  area) to the owner, and with world-play
  `SealBattleEnded` (`SealBattle` to the battle's starter) as `QuestTrigger`s; with feature-gcg,
  `register_gcg` routes `GcgExpOverflowed` as `GcgExpOverflow` and installs the
  `gcg_exp_overflow` read;
  `MonsterDied`, `GadgetDied`, `ChestOpened` and a successful `ChallengeFinished` as daily task
  events to the owner, `ChestOpened` as encounter points to the opener, the scene range intents
  to world-scene, and `raise` for the other seam files.
- `quest_entity.rs`: The `QuestCreateEntityReq`, `QuestDestroyEntityReq` and `QuestDestroyNpcReq`
  handlers, official `createEntityFromClient` and `destroyEntityFromClient`: an NPC becomes the
  player's quest NPC for its parent (`QuestNpc`); a monster, gadget or item must be listed under
  the quest in the parent's share config (player-quest's startup-loaded `QuestScripts`) and the
  parent running, a chest gadget
  opening into the request's `chest_drop_id`, an item landing as one owner-only `QUEST_ITEM`
  trifle that never expires; a room scene places the entity in the request's room; every created entity (`QuestEntity`) leaves when its creator
  disconnects (`save::hold` calls `destroy_created`) or leaves the world. A destroy NPC request removes only a quest NPC of that id and
  parent, else answers `FAIL`, or `SUCC` when the request names no parent.
- `quest_exec.rs`: Executors of player-quest's exec intents, each in the player's own world only:
  group suite refresh and `EVENT_QUEST_START` or `EVENT_QUEST_FINISH` to a group, loaded if missing
  as official `Scene::findGroup` (a dungeon the player is in counts too), scene and level tags,
  weather areas opened and closed on their row's world or room scene (the assumed
  `SetDungeonWeatherArea` on the dungeon scene the player is in), a climate area changed on
  the exec's scene (`modify_climate_area`, no meter carried over), the weather and clock locks,
  and the forward-only game time set, and the daily task groups registered and unregistered through
  world-group's dynamic groups with the intent's revise level, the current avatar's energy filled to
  its max, the element change (world-combat's `zero_energy`, then player-core's `change_element`),
  the field avatars revived at the hurt revive percent and refilled by `ReviveTeam` in whatever
  world the player is in, and the talk exec's transfer to a scene point under `TALK_EXEC_TRANSFER`;
  the talk exec's gadget talk state, set on the gadget of the player's scene (world-gadget's
  `set_talk_state`), a non-zero one then raising `EVENT_GADGETTALK_DONE` on its group at once;
  `reaches_group` and `own_world` give the talk execs the same lookups. `RefreshGroupMonster` alone
  looks in the player's current scene, whoever owns it, loading the group (world-group's
  `refresh_all_monsters`). Quest dynamic groups register with their revise level, a
  `REGISTER_DYNAMIC_GROUP` one then refreshing the group, loaded if missing, to its init suite,
  unregister now or once out of range, and a world quest flow group, loaded if missing, takes its
  forced flow suite. A pattern group is created on, or its parent quest's group of the pattern
  removed from, the loaded main world scene (world-group's `create_pattern_group` at the exec's
  point, its revise level else `rand_task.rs`'s last zone level, `find_pattern_group`,
  `remove_pattern_group`). The owner's login, not a relogin, queues world-group's
  `clear_unregistered_dynamic_saves` behind the registrations its quest rollbacks pushed. The
  assumed `ChangeCurrentAvatar` makes the team member of that avatar current through `team.rs`'s
  `change_on_field_avatar`, in whatever world the player is in.
- `quest_transmit.rs`: The `QuestTransmitReq` handler (official `onQuestTransmitReq`): the quest
  row's parent must be running, the point is `quest_data[quest].transmit_points` of the parent's
  share config in `QuestScripts` by `point_id`, and the pose it resolved to at load (a dummy
  point or the placed `[scene_name:x,y,z,...]` form) in `scene_id` is the destination of a
  `ClientTransmit` transfer, out of a dungeon too; a point that never resolved, in the other
  world kind, in a dungeon scene the player is not in, or any refusal answers `FAIL`, a refused
  transfer its own retcode.
- `quest_vehicle.rs`: Executors of player-quest's assumed vehicle intents, with world-gadget, in
  the player's own world only: `SpawnVehicle` (world-gadget's `create_player_vehicle` on the
  loaded scene at the placed pose or the named dummy point's, marked `QuestVehicle` so never
  saved, then `enter` the `DRIVER_SEAT` for `Driver` when the player stands in that scene within
  `CONST_VALUE_VEHICLE_CONFIG` slot 0's enter distance, else on foot), `ExitVehicle` (`exit` from
  the ridden vehicle when its gadget matches or any was asked) and `ClearVehicle`
  (`clear_owned_vehicles`: the live ones die, the saved ones are forgotten).
- `rand_task.rs`: Random tasks, official `SceneEncounterComp` and `SceneEncounterRandTask`:
  `RandTaskRules` from three const rows, `RandTaskEncounter` on each big world scene (never
  saved), the 5 s check (remote tasks and leftover groups leave, then a due refresh spawns a
  zone's task as a pattern group at its point), `AddRandTaskInfoNotify` and
  `RemoveRandTaskInfoNotify`, the `RandTaskHooks` finish behind `FinishRandTask` (player-quest's
  `reward` under the cap), `create_by_gm` (official GM `RANDTASK TRYCREATE`) and
  `last_zone_level`; the random quest half, official `SceneEncounterRandQuest`: `RandQuestRules`,
  the owner meeting one random parent per slot (player-quest `random`, a template held back while
  a pattern it spawns has no script), its reward and removal, and the clear when a guest joins.
- `ranked_match.rs`: With world-play and feature-activity, every `GallerySettled` to
  feature-activity's `ranked_match_settled`, so a ranked match level's settle moves its play level
  watchers.
- `rename_audit.rs`: The item rename callout (`RenameAuditRequest`, official
  `AvatarRenameAuditData` as JSON, `submit`) and the `AvatarRenameAuditResult` and
  `ResetAvatarRename` offline op handlers over player-core's `on_audit_result` and `reset`; an op
  that changed nothing is rejected with why (`verdict_applied`, `reset_applied`).
- `reunion.rs`: With feature-reunion, feature-reunion's `ReunionReads`: a `Relogin` login
  (`LoginInfo`) is official `isRelogin`, so the reunion only resends its activate notify; and
  world-gadget's `ReunionPrivilegeRead` over feature-reunion's `privilege_valid`.
- `reunion_brief.rs`: The always-built `ReunionBriefInfoReq` fallback (official's no-reunion
  reply, `is_activate` false); feature-reunion's own handler replaces it when registered.
- `revive.rs`: The `AvatarDieAnimationEndReq` handler (world-combat's `after_die_animation`, then
  player-core's `replace_current` to the first living field avatar in slot order, or for a dead
  team outside a dungeon `TEAM_DEAD` to the quests, then the team
  revive or `WorldPlayerDieNotify` with the murderer's monster or gadget id, and in a
  multiplayer world `rebornTeam` 5 s later (`PendingMpRevive`, cancelled by a revive request),
  as a 7.2 co-op down screen need not send a revive request; in a dungeon,
  world-dungeon's `revive_by_slip` for a team with HP left, else `on_all_dead` with the last
  death and the murderer's entity id), the
  `WorldPlayerReviveReq` handler (official `rebornTeam`: a held quest `PendingRewindMove`, taken
  first, revives at its pose when it names the current scene (official
  `findRebornPositionRotation`), else world-scene's `revive_destination` over
  the world owner's unlocked points from player-core's `is_point_unlocked`, the death zone
  play's `on_reborn_team`, then a `Revival` transfer), world-combat's
  `ReviveHooks::set_current` (the entry revive's swap, through `replace_current`), world-combat's `KillHooks::monster_is_boss` (a `MONSTER_BOSS` monster
  or one with no excel row neither drowns nor dies out of bounds), and the `TransferFinished` route starting the die invincibility after an
  all-dead entry.
- `rogue_diary.rs`: With feature-activity and world-dungeon, the rogue diary's dungeon side:
  the load on entering a diary
  scene (its `DungeonScene`'s dungeon), the leave on any `LeftScene` and at a logout, and the
  executors raising `RaiseRogueDiaryEvent` on the room group in the player's scene and attaching
  or detaching `ChangeRogueDiaryBuffs` on the team and avatar filters.
- `roguelike.rs`: With feature-activity and world-dungeon, the roguelike runs:
  `RoguelikeSelectAvatarAndEnterDungeonReq` (7.2 command 9347, no reply command, so a refusal
  only logs) after the own single world check, the level's mirrored team on joining (onstage
  fielded, the player marked `InRoguelikeLevel`), kept into the next level and recalled on
  leaving the run or at a logout, `TriggerRoguelikeRuneReq` in the run's dungeon, the level
  settle detail and the `EnterRoguelikeNextLevel` executor (the next level entered from inside
  the settled one through world-dungeon's `enter_from`, keeping the stage's return point, or out
  once passed), each room group's construct event, `EnterRoguelikeDungeonNotify` and the run's
  card and curse effects (the team and no-heal copy values, then their notifies) on arriving in a
  level, the run's dynamic values following `TeamServerGlobalValueChanged`, a monster's death
  in an unsettled level and an avatar's death there handed to the run, a room's won
  challenge paying its coins (`room_challenge_settled`, from `activity_dungeon.rs`'s challenge
  hook), `RogueSwitchAvatarReq` (base command 1246), the level's room doors and operators
  spawned on arrival and kept in line on `RoguelikeRoomsChanged`, and `heal_spring_room` (the
  spring heal's revive, heal and room `FINISH`; `RogueHealAvatarsReq` has no command id, so
  nothing calls it); with player-quest, `QuestTrigger::EnterRogueDungeon` on every entry of a
  run's level.
- `role_combat.rs`: With feature-role-combat, `RoleCombatStartFightReq` entering `act_dungeon`'s
  dungeon from where the player stands (from the lounge through world-dungeon's `enter_from`, so
  the act's quits go back into it) and marking it with `begin_act`, `RoleCombatQuitStageReq`
  and the unanswered `RoleCombatBackToRestReq` quitting an act's dungeon (the latter also the
  lounge to where it was entered from, only once `season_over` holds), the unanswered
  `RoleCombatSurrenderReq` and `RoleCombatCheckEndReq` (feature-role-combat's `surrender`, then
  into the lounge) and `RoleCombatContinueFightReq` (nothing without a run (`has_run`), the run's
  act restarted in place, else into the lounge; a lounge
  restarts in place, another dungeon is left through `enter_from` with the way out kept), on joining a
  `DUNGEON_ROLE_COMBAT` scene `arrive_in_act` and the run's `act_team` fielded as mirrors of own
  avatars (reused over a rejoin) and
  `TrialGrant::RoleCombat` guests (recalled with `leave_act` on leaving any scene, and in a
  `PlayerPhase::Leaving` hook before a logout's save), on joining a `DUNGEON_ROLE_COMBAT_REST`
  scene feature-role-combat's `clear_finished_run`, `win_act_by_gm` (the console's
  `rolecombat win`, refused with no act under way) and a `DUNGEON_ROLE_COMBAT` dungeon's settle
  detail: feature-role-combat's `on_act_settled` for the creator with the dungeon's outcome as an
  `ActOutcome`, as `RoleCombatSettleInfo` (a won act only), and world-combat's
  `ElementReactionTriggered` by a player's avatar to `count_reaction` (`theater_kind` maps the
  reaction to a Theater target kind).
- `role_combat_stage.rs`: With feature-role-combat, a Theater act scene fought from its row's
  `act_waves`: on arrival (from `role_combat.rs`'s joining hook, a rejoin of the same fight
  keeping it) the first wave spawned from its group's config entry with the row's monster, level
  and affixes and, once anything spawned, the scene's group monsters removed (a
  `GroupLoadHooks::created` hook for groups loading later, a reload respawning the wave's
  monsters it held, a reset's reload left to the arrival that restages); the next wave once the last one's monsters
  died or left (an `InfoHooks::leaving` hook), world-dungeon's `settle` as won only after a death
  ends the last wave, and any `DungeonSettled` dropping the stage.
- `routes.rs`: Event routes: `SpeedKick` and `WorldFullKick` to a kick with no reconnect hold,
  `PauseChanged` to world-scene's `set_paused`, `StaminaLimitChanged` to world-combat's
  `set_limit`, and with world-gadget co-op's `PlayerJoinedWorld` and `PlayerLeftWorld` to its
  `rescale_monsters`.
- `scene.rs`: The `UnlockTransPointReq` handler (official `onUnlockTransPointReq`: own world only,
  player-core's `check_client_unlock`, world-scene's reach answered as `DISTANCE_LONG`, then
  `unlock_point` and `announce_point_unlock`), `SceneTransToPointReq` (point 0 the born spot,
  another scene only a world or a room, the world owner's unlocks, `begin_transfer` with
  `TransPoint`, then `ANY_MANUAL_TRANSPORT` to the quests; from a domain, official
  `trySettleCurDungeonBeforeTransfer`: a lone running run skips the life check, and world-dungeon's
  `leave_to` takes the player to the waypoint), `PersonalSceneJumpReq` (without open hours), the
  `GetScenePointReq` and `GetSceneAreaReq` lists of `belong_uid` (with feature-exploration, the
  city levels too), `GetMapAreaReq` from
  player-core's `map_areas` of the world owner, and player-core's `notify_all_marks` on each
  `SceneInitFinished` (official `playerEnterScene`, login and same-scene teleports included),
  player-core's `send_owner_levels` (the owner's chain levels) to a guest on co-op's
  `PlayerJoinedWorld`;
  `map_dest` and `map_reason` from player-core's transfer types to world-scene's. On
  player-core's `LoggedIn`, world-gadget's `reset_env_animal_zones` (official
  `SceneEnvAnimalComp::fromBin`'s day check). With world-gadget, `CreateVehicleReq` (official
  `onCreateVehicleReq`: the point unlocked on the world
  owner's record, else `VEHICLE_POINT_NOT_UNLOCK`, then the point's config and world-gadget's
  `check_create`, `create_player_vehicle` and `start_create_cooldown`).
- `scene_play.rs`: With world-play, feature-match and world-group, official `PlayerScenePlayComp`
  around 051's battles on the main world scene, only for a player in its own world:
  feature-match's `EnableDirectBattle` executor (an open play only),
  `on_match_succ` (an open play of the host without a battle gets a Match battle),
  `enabled_battles` for `MatchFacts`, refreshed on each `ScenePlayBattleToggled`, the login reload
  of an activated or open play's groups (`loadDynamicGroups`, the record's entry's `reviseId`; a
  relogin and a disabled entry skip it), the logout
  interrupt, `activate`, `open` and `close` (official `activateScenePlay`, `openScenePlay` and
  `closeScenePlay`; outside the own world only the record changes) for feature-activity's
  `ToggleScenePlay` (an open answered with `ScenePlayOpened`) and the GM `open_by_gm` and
  `close_by_gm`, and `battle_by_gm` (`GmBattle`); an open before the main world scene exists
  raises its `EVENT_SCENE_MP_PLAY_OPEN` on the owner's next `SceneInitFinished` there, which
  `open_by_gm` reports as `OpenEvent::Deferred`. It grants a battle's direct-to-bag drop
  (`BattleRewards`, each line cut to its stack and the cut lines listed, the drop limit of the
  schedule that activated the play, recorded on its `PlayRecord`), refuses a GM win or lose without a running battle and
  routes `ScenePlayOutofRegionNotify` to the open play's born point (an open mp play's is not
  built).
- `shop.rs`: With feature-shop, the calendar fetch in each new world and on each spawn, so
  battle pass seasons open; left to gacha's glue when feature-gacha is built in, as one fetch
  serves both. With feature-activity too, the shop's `ScheduleReads` over the activity
  calendar's entry times, so activity shop sheets list for an opening schedule. With feature-home
  too, the shop's `HomeReads` over `HomeSnapshot::level`, the realm depot's trust rank. With
  player-quest too, `ShopSoldOut` as the `SHOP_SELL_OUT` trigger and the `shop_sold_out`
  `WorldReads` over feature-shop's `is_sold_out`.
- `spring.rs`: Statues of The Seven (039): the `SpringUseReq` handler (official
  `onSpringUseReq`), the region notifies (official `onEnterTransPointRegionNotify` and its exit:
  the statue revive with `AVATAR_REVIVE_BY_STATUE`), the 1 s timer (each big world scene's pool
  refill, then official `checkAvatarState`'s revive and `autoUseSpringForMyAvatar`), the pool's
  `MAX_SPRING_VOLUME` and `CUR_SPRING_VOLUME` props on entry, change and statue unlock (the max
  cached per scene), and the region forgotten on leaving the scene.
- `tavern.rs`: With feature-gcg, world-group and world-dungeon, the card game tavern: an
  `EnteredScene` into `CONST_VALUE_GCG_TAVERN_SCENE_ID` sends the owner's tavern info
  (`tavern::on_enter_tavern`), then hands feature-gcg's
  `scene::on_enter_tavern` the scene's player count, whether the player last left the duel
  dungeon (`DungeonLeft`, counted for the next scene entry only) and whether the owner is in it; 3309 opening with someone in the
  owner's tavern reseats it; `RefreshTavernCats` fires `EVENT_GCG_TAVERN_SCENE_REFRESH` on the
  loaded tavern group, `BroadcastTavernNpcs` and `BroadcastTavernInfo` send to everyone in the
  owner's tavern scene. Any
  `EnteredScene` outside dungeon 2162 calls `duel::brief_running_duel` (official
  `onPostEnterSceneEvent`). The owner's next entry after leaving their own tavern
  (`LeftScene`) calls `tavern::on_owner_leave_tavern` unless it is into dungeon 2162. The owner
  entering dungeon 2162 and leaving it call
  `tavern::on_owner_enter_duel` and `on_owner_leave_duel`. `GCGSettleOptionReq` goes to
  `duel::on_settle_option` with whether
  the player is in dungeon 2162 (official `isInGCGDungeon`).
- `team.rs`: The `SetUpAvatarTeamReq`, `ChooseCurAvatarTeamReq`, `ChangeAvatarReq`,
  `AddBackupAvatarTeamReq` and `DelBackupAvatarTeamReq` handlers: a team set up in a tower level
  refused with `IN_TOWER_LEVEL` first (official `onSetUpAvatarTeamReq`), official
  `checkIsInSafeStateForChangeTeam` (dungeon, transfer, quest lock team, current avatar alive, a
  scene row listing specified avatars), then player-core's team requests, with avatar life from
  world-combat. Player-core's `specified::enter_scene` is world-scene's `joining` hook, and
  `may_enter_scene` its `may_enter` hook: any transfer into a scene whose row lists specified
  avatars, none of them owned, fails with `FAIL` (official `beginEnterScene`).
  `lead_with_the_entry` is its `joined` hook: a co-op entry that kept the share without the
  team's lead hands the lead to the share's lead with player-core's `replace_current`.
  `ChangeMpTeamAvatarReq` goes to player-core's `set_mp_team` with world-scene's
  `allowed_avatars` share of `field_players_counting` (a loading guest counts itself);
  `add_revived_to_share` (official `tryAddAvatarToTeamAfterUseReviveItem`) writes player-core's
  `revived_share` through `set_mp_team_after_revive`, which skips the switch cooldown, after the
  safe state check. `ChangeAvatarReq` first needs the avatar
  on the field (official `isMyAvatarInSceneTeam`, so only the co-op share, trial avatars
  included), and none during a transfer; `change_on_field_avatar` holds those checks for the
  quest exec too. `ChangeTeamNameReq` goes straight to player-core's `rename`. World-scene's
  `SceneInitFinished` and `SceneTeamChanged` run player-core's `notify_counters` for that player.
- `tower.rs`: With feature-tower and world-dungeon, `TowerEnterLevelReq` (official
  `enterTowerLevelDungeon`: 070's checks, then 050's entry from 070's `EnterTowerLevel`, whose
  refusal retcode the Rsp carries; 050's `TowerLevelPlan` takes star conditions from the level
  row, buff ids to their `TowerBuffExcelConfigData` buffs, the request's point from the spire and
  none from a level, the chosen teams, and the level config ids from the player's schedule row
  and the floor row; the first chosen team through player-core's quest team
  lock unless a quest lock is held), 050's `TowerTeamSetUp` locking the next team the same way
  then 050's `field_team`, or `keep_team` when the team was not locked or is already fielded,
  and the skill ban after it (world-ability's `set_allow_use_skill`), the `SelectTowerBuff` (lasting unless the buff row is immediate) and
  `SurrenderTowerLevel` executors, `TowerEnterFailed` to
  070's `on_enter_failed` (the team stays locked for a level still live), the unlock on
  `DungeonLeft` or on any arrival outside a tower level (a relog leaves one without
  `DungeonLeft`), which also ends 070's finished floor run, and `settle_detail`: 070's
  `TowerSettle` from
  `DungeonSettled` and 050's `tower::outcome` with the team's values read at settle, the hurt
  marks and `level_fight` (the dungeon statistic with damage taken truncated per avatar), its
  `TowerLevelEndNotify` in `DungeonSettleNotify.tower_level_end_notify`. Mirror avatars as
  state: an entry keeps the real HP and energy in 070's `OverworldAvatars` and puts the run's
  level start values on (revive or death at 0.01 HP); `DungeonLeft`, `PlayerPhase::Leaving` and
  any arrival outside a tower level put the kept values back.
- `tree.rs`: With world-gadget, `HitTreeNotify` (official `PlayerSceneComp::hitTree`): a valid
  tree type in a big world scene, player-core's `scene_progress::hit` with the hit tree consts,
  then the type's `TreeDropExcelConfigData` drop rolled once by `monster_drop.rs` at `drop_pos`
  under `HIT_TREE_DROP`; landed items add the type to `ObtainedWoodTypes` and, with
  feature-home, report `watchers::wood_obtained` with the `MATERIAL_WOOD` count; `mark_obtained`
  and `wood_count` serve `widget/hit_tree.rs` too.
- `trial_avatar.rs`: With feature-activity, the trial avatar activity (FEA-362):
  `ReceivedTrialAvatarActivityRewardReq` through feature-activity's `receive_reward` with the
  world's owner. With world-dungeon too, on joining a scene whose context is `TrialAvatar`, the
  index's battle trial avatars lent through player-core's reason 2
  `TrialGrant::TrialAvatarActivity` as the entry team (one already lent is reused; when one
  fails all are taken back and the scene loses its trial context, so a win marks nothing),
  recalled on leaving any scene; `settle_detail` puts `first_pass` of a won trial dungeon's
  creator into `DungeonSettleNotify`; a login standing in a `TrialAvatar` scene (a relogin)
  gets `TrialAvatarInDungeonIndexNotify` with its index in the login burst.
- `txn.rs`: `transact` (a check that may send only its refusal notify, then an apply that
  cannot fail) and `Rejected`; only `home_world.rs` uses it yet.
- `vintage.rs`: With world-play and feature-activity, the Vintage requests no client sends, run
  by the console's `vintage`: `VintageDecorateBoothReq` (official's scene, entity and tree checks
  in order around 062's booth checks, then world-gadget's `update_tree`) and
  `VintageHuntingStartGalleryReq` (scene 3 and official `checkCanStartGallery`, every refusal
  `FAIL` and logged at debug, then a reason 87 jump to the stage group's point whose
  `TransferFinished` checks again and starts the stage's
  gallery, or stops it after another jump); on a hunting `GalleryStarted` the
  traveller's trial (reason 12) is the team alone and the stage's bundles register, on its
  `GallerySettled` they are undone, forced, before 062's `hunting_settled`; a joining hook lends
  the trial again on a jump inside the gallery's scene.
- `watcher.rs`: World-scene's `AvatarSwitched` and feature-gcg's `GcgLeveledUp` into
  player-watcher's `on_current_avatar_changed` and `on_gcg_level_up`. Routes into player-watcher's
  `feed`, and world-gadget's `WatcherProgressAdded`
  into `add_raw` (one step): a finished quest or parent quest, a monster
  death for its killer (`MonsterKilled`), world-gadget's `BossKilledByHate` for each uid on it
  (with `MpMonsterKilled` when it lists several, then `MonsterDied` with the world's mode, the
  monster's script area read in the first hater's scene, and its describe id), a
  `MarkPlayerAction` (`GroupActionMarked`) and a finished commission (`DailyTaskFinished`), a
  scene entry (dungeon or not), an avatar death to a monster or a gadget it owns, as the
  monster's creature describe id, a successful `ChallengeFinished` (with the scene's dungeon id,
  then feature-activity's arena `report_level_won`) and a `ChestOpened` (the opener's scene, the chest's script area and its group's block area)
  to the world owner, a
  `GadgetInteracted` with an interact row as `GadgetInteractConsumed` (its script area and
  interact id),
  world-combat's `ElementEnergyItemUsed`, a `Gathered` in another player's world or dungeon as
  `MpAreaGathered` (the gather row's area) to the player and every `Gathered` as `WorldGathered`
  (group and point type) to the world owner, world-gadget's `PlatformStarted` to the world owner,
  world-gadget's `InteractEnabled` as `GadgetInteractable` to the world owner, world-gadget's
  `GeneralRewardTaken` to the taker, world-group's `GroupVariableSet` to the world owner, a
  `GadgetDied`
  with a killing ability as `GadgetKilledByAbility` to every player in its scene,
  player-quest's `TalkFinished` as `TalkCompleted`, world-scene's `ClimateAreaEntered` and
  `PointJumpStarted` (as `PointJumped`) to the player, a won `DungeonSettled` to each settled
  player as the `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` report (p0 the dungeon,
  p1 the challenge index, p2 at most the least seconds left at its finish, 0 when none),
  `VehicleEntered` and (through world-gadget's `VehicleExitHooks`, inline, so a rider leaving the
  world steps before its save) `VehicleExited` to the rider when their vehicle type has a code,
  world-gadget's `VehicleKilled` to the vehicle's owner, an `AvatarMotionChanged` leaving a
  skiff dash as `VehicleDashed` (the rider's vehicle type, the whole seconds held) before the
  stats, player-quest's `ChapterStateChanged` to `End` rerunning `FINISH_CHAPTER`'s refresh
  (installed here: chapter p0 ended),
  and with
  world-play a `GallerySettled` on `TimeUp` as `GalleryTimeUp` for a gallery player still in the
  gallery's scene, and a balloon or fall gallery's settle, to its owner alone and only when it
  launched single player, as the `GALLERY_BALLOON_REACH_SCORE` or `GALLERY_FALL_REACH_SCORE`
  report of the owner's score (p0 the gallery, p1 the least score), the owner's balloon or fall
  settle, co-op too, into feature-activity's fleur fair `minigame_settled`, and a coin collect settle to
  each settled player standing in the gallery's scene as `COIN_COLLECT_RESULT_REACH` (p0 the
  level, p1 the most ms, p2 the least coins), and a `ScenePlayBattleSettled` to each settled
  player as `ScenePlayBattleSettled` (its uid values) and then, on a win, to each
  `ScenePlayBattleSettleResult` (the owner's world level, the play's mp play watchers the player
  holds finished once every settle is fed). Installs world-play's `BattleWatchers`: a join
  removes each of the play's `MpPlayWatcherConfigData` watchers the player holds (and a dormant
  save) and adds them afresh as `MpPlay` watchers, an exit deletes them without a notify.
  Each hater also gets `WeeklyBossKilled` with the boss's group and config,
  then `KilledWithoutVehicle` when it rides no vehicle. The
  watcher stats: `AvatarSkillStarted` (energy when it is the current depot's `energySkill`),
  `CreatureDamaged` on an avatar and `AvatarFellHurt` (hurt), a critical `CreatureDamaged` on a
  monster without feature tag 9001 (the attacker's critical record), `AbilityStateChanged` adding a
  state to an avatar, and `AvatarMotionChanged` (with game time, position and whether the player
  is entering a scene) reach the owner's `stats`, as do a damaging `CreatureDamaged` on an avatar
  with its ability's name, and world-combat's `WatchedReaction` for its uid (a hit's only on a
  monster neither `MONSTER_ENV_ANIMAL` nor tagged 9001). An `AvatarDied` with an ability also
  feeds `KilledByAbility`. World-ability's `AbilityStatePassed` reaches its player's
  `ability_state_passed`; the seam installs `is_non_animal_monster` as world-ability's
  `StateTimerHooks::timed`, so only such monsters' states are timed. `QUEST_GLOBAL_VAR_EQUAL` and
  `DAILY_TASK_VAR_EQUAL` get their refreshes here, rerun on `QuestGlobalVarChanged` and
  `DailyTaskVarChanged`; `FULL_SATIATION_TEAM_AVATAR_NUM` gets its refresh too (the player's own
  `FieldAvatars` that are full), rerun on world-combat's `AvatarSatiationFull`, and
  world-ability's `ShieldSourceNumUpdated` reaches its player as `ShieldSourceNumUpdated`.
  World-combat's `AvatarSatDown` is the `SIT_DOWN_IN_POINT` report (p0 the scene, p1 its dummy
  point, sat within 10 of it), and world-gadget's `EnvAnimalCaught` reaches its catcher as
  `EnvAnimalCaught`. Player-quest's `MainCoopSaved` feeds `MAIN_COOP_SAVE_POINT_AND` (each
  save point marked) and `MAIN_COOP_SAVE_POINT_OR`, and `MainCoopVarSet` feeds
  `MAIN_COOP_VAR_EQUAL`.
- `weather_lock.rs`: The world owner's `IS_WEATHER_LOCKED` prop mirrored onto world-scene's
  `lock_weather` on each `PropChanged` and on the owner's spawn; a guest's prop is ignored.
- `widget.rs`: With feature-widget and world-gadget, `QuickUseWidgetReq`, `WidgetDoBagReq`,
  `UseWidgetCreateGadgetReq` (a bag create; official 3.4 has no handler), `AnchorPointOpReq` and
  `WidgetCaptureAnimalReq` (`widget/capture.rs`), `WidgetQuickHitTreeReq` (`widget/hit_tree.rs`):
  a non-finite location or creator location `FLOAT_ERROR`, feature-widget's player-side checks,
  the world checks (a creator: dungeon, the `gadgetConfigMap` row, player cap, avatar,
  `distanceDestroyDistance`, combat nearby, its last four restarting the group as `Fail`; a
  placed gadget: avatar, home scene, and for a gadget builder the default check distance and its
  caps, refused and never retracted; a retract: the player's creator gadget), `apply_use`, then
  the effect: `WidgetGadget`s (creator, anchor or placed) spawned in the player's scene,
  retracted with vision `DIE` (`RETRACT_AND_CREATE` the oldest first), creator gadgets with
  `WidgetGadgetDataNotify` and `WidgetGadgetDestroyNotify`, the current avatar's buff, ability
  groups, anchor transfers (reason `AnchorPoint`; the host's anchors outside a home); a paid use
  whose effect fails answers `SUCC`; a removed or expired anchor takes its gadget; anchor removal
  needs the own world; the `ApplyWidgetEffect` executor (a team server global value goes on the
  player's team entity in their scene); a player's widget gadgets go with `LeftScene`;
  `AvatarSwitched` takes a quick-use attach ability group off, so do `VehicleEntered` and
  `TransferFinished`, which also refreshes a slotted weather wizard and sends
  `OneoffGatherPointDetectorDataNotify` with every held hint; a collector's quick use
  answers its `client_collector_data`, a client detector's 7.2 detection its
  `client_detector_result`. A bag or quick use that went through raises the quest's `UseWidget`
  with its material. Permissions are not in the world, so `is_force_ignore_cd` is ignored. A
  one-off gather point detector, a camera scan and the treasure map detector go to
  `widget/detect.rs` inside the quick use; the gather detector's answer fills the Rsp's
  `detector_data`. With feature-exploration the light stone's quick use goes to
  `widget/light_stone.rs`, its result in the Rsp's `sky_crystal_detector_quick_use_result`, the
  crystal toy's to `widget/toy_crystal.rs`, and
  the world gets feature-exploration's `LightStoneLimit` over feature-widget's
  `slotted_energy_limit`. Widget gadget lifetime, on timers owned by the gadget: a placed gadget
  dies at its lasting time (a bonfire leaves with `MISS`), a fight starting closer than the
  bonfire row's `combatDestroyDistance` to the fighter's avatar takes this world's bonfires
  (`MISS`), a creator gadget goes when its owner's scene differs or the avatar is past
  `distanceDestroyDistance` (every 5 s) or starts fighting within `combatDestroyDistance`
  (`InCombat` added); anchor gadgets respawn on `TransferFinished` in the own world and go on
  `AnchorPointsExpired`; the login burst's `WidgetGadgetAllDataNotify` after
  `AllWidgetDataNotify`. With player-quest, `WidgetSlotsChanged` as the `SPECIFIC_WIDGET_ATTACHED`
  trigger and the `widget_attached` and `quick_use_widget` `WorldReads` over the player's slots, installed only with
  world-gadget as well.
  The world gets feature-widget's `WidgetPlaceRead` over `widget/place.rs`.
- `widget/avatar_capture.rs`: Linnea's own net, world-ability's `AvatarCaptureRequested` settled
  as a capture over its tags (`settle`, also the GM `widget catch`'s): `AvatarNets::check` (a
  spent week sends the refusal's `AvatarLinneaSkillCaptureNotify`),
  `can_capture_with`, `loot_with`, bag room, `avatar_net::spend`, then drops, trifles, quest's
  `AvatarCaptureAnimal`, the group capture events and `CAPTURE_DISAPPEAR`.
- `widget/capture.rs`: `WidgetCaptureAnimalReq` (official `doCapture`, `onDoCapture`; also the
  console's `capture_by_console`, with no reply sent): the
  feature's `check_capture`, the scene, the armed skill (`ITEM_IN_COOLDOWN`), the target
  (`WIDGET_CAPTURE_ANIMAL_NOT_EXIST`, no avatar `FAIL` and past the default check distance
  `DISTANCE_LONG`, which alone keep the skill armed, not a monster), `can_capture`, stock, `loot`
  rolled (each drop under its tag's limit type, the batch granted under the last one's, as
  official reuses one reason) and bag checked (`WIDGET_CAPTURE_ANIMAL_DROP_BAG_LIMIT`); then pay, drops to the bag,
  trifles at the monster (each under its tag's limit type), quest's `CaptureSucc`, the watchers' `AnimalCaptured` (with the
  match tags and the monster row's describe id), the Archive entry with feature-achievement when
  trifles at the monster (each under its tag's limit type), quest's `CaptureSucc`, with
  feature-achievement the Archive capture count and, when the widget's `enters_codex` is set,
  its entry, `EVENT_ANY_MONSTER_CAPTURE`, the monster gone
  with `CAPTURE_DISAPPEAR` and `EVENT_ANY_MONSTER_CAPTURE_AND_DISAPPEAR`.
- `widget/detect.rs`: The gather point search (official
  `searchNeareastAvailableOneoffGatherPoint`: avatar, every point of the type got against the
  main world scene 3, the Remote cells within `gridSearchRange`, the dead one-offs skipped, any
  point inside `nearbyRadius` ends it, the nearest found and its centre scattered within half the
  `hintRadius`) settled by
  feature-widget's `apply_gather_search`; the camera scan (`FAIL`, `ENTITY_NOT_EXIST`,
  `WIDGET_CAMERA_SCAN_ID_ERROR`, `GROUP_NOT_EXIST`, then `EVENT_USE_WIDGET_TOY_FOX_CAMERA` on the
  target's group at once); the treasure map detector (its refusals, `ACTIVITY_CLOSE` without an
  opening treasure map, the detector's last play team entity killed, then feature-activity's
  `detect` with the widget's probe, on a find `TreasureMapDetectorDataNotify` to the world and a
  new play team entity, and the cooldown on either outcome); the world owner's hint cleared on
  `Gathered` and `GadgetDied`.
- `widget/hit_tree.rs`: `WidgetQuickHitTreeReq` (official `widgetQuickHitTree`): feature-widget's
  `check_armed`, a big world scene, the tree limit and an avatar (each `FAIL`), `disarm`,
  `pick_trees` (none `QUICK_HIT_TREE_EMPTY_TREES`), then per tree type player-core's
  `quick_hit` on a copy of `HitTrees`, the drop's reachable items bag checked
  (`ITEM_EXCEED_LIMIT` keeps that type's trees), the drop rolled once per owed drop straight to
  the bag under `HIT_TREE_DROP`, `ObtainedWoodTypes` and the obtain wood watcher.
- `widget/light_stone.rs`: With feature-exploration, the light stone's quick use (official
  `WidgetLightStone::onQuickUse`): feature-widget's `check_charge`, the energy left set through
  feature-exploration's `set_var`, `apply_use` (the level's group as success), then from the
  detector open level the sky crystal search (official `doSkyCrystalDetector`: a held hint
  standing, every point got, the avatar, the points of the grid cells within `nearbyRadius` at
  any height, the nearest moved on x and height) settled by `settle_search`. On feature-widget's
  `LightStoneSlotChanged`, `light_stone_slot_changed` then the group effect; the light stone
  play's start and end request the slotted stone's group effect.
- `widget/miracle_ring.rs`: The miracle ring's world side (official `PlayerMiracleRingComp`,
  FEA-372): `UseMiracleRingReq` (place the ring gadget, or retract it silently, then the
  material's cooldown notify), `MiracleRingDeliverItemReq` (feature-widget's checks and value,
  the stock, the pay, state 201), `MiracleRingTakeRewardReq` (plain success), the ring's death
  hook (the tag-picked drops, the bag and ground split, `MiracleRingDropResultNotify`), and its
  destroy on the owner's combat, view exit (040's `ViewHooks`), scene leave or 100 m leash; the
  three miracle ring watchers.
- `widget/place.rs`: `widget_place`, the player's place official `checkIsWidgetActive` reads:
  own scene, scene, the city of the current level 1 area in that scene (with feature-exploration's
  `city_of_area`), the scene's running galleries (with world-play) and the regions holding the
  current avatar.
- `widget/toy_crystal.rs`: With feature-exploration, the crystal toy's quick use (official
  `WidgetToyCrystal::onQuickUse`): feature-widget's `check_energy` on its meter's value, the
  energy left set through feature-exploration's `set_var` (a refusal is
  `WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH` too), then `apply_use` starts its group.
- `widget/treasure_detector.rs`: With feature-activity, the treasure map detector's play team
  entity per detector material (official `treasure_detector_entity_wtr_`): `place` spawns it in
  the player's scene with its gadget's abilities, syncs it to the scene and arms the
  `gadgetDuration` wall timer; `kill` (official `killTreasureDetectorEntity`) deletes it and
  cancels the timer, run by the next use, the timer, the detector leaving the quick-use slot
  (`WidgetSlotsChanged`) and the player leaving the world.
- `winter_camp.rs`: With world-play and feature-activity, `WinterCampEditSnowmanCombinationReq`
  (no 7.2 command id) run by the console's `wintercamp snowman`: official's scene, entity, custom
  tree and snowman group checks in order, world-gadget's `check_tree`, 062's `edit_snowman`, then
  `update_tree` and 062's `report_snowman_edit` (official order); the node words are `vintage.rs`'s `node_arg`.
