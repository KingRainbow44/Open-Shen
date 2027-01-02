# Index of `open-shen-world-dungeon/`

The world side of dungeons (plan 050, slice A): definitions and pass rules, one instance per
dungeon scene of a world, entering, quitting and restarting, the all-dead revive and way points,
settle and its countdown.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into the crate's save messages.
- `proto/save.proto`: `PersistentDungeonsCompBin`, the `world-dungeon/persistent` save part.
- `proto/schema.lock`: The save schema lock; regenerate with `OPEN_SHEN_BLESS_LOCK=1 cargo test`.
- `src/combat_end.rs`: Official `PlayerAvatarComp`'s unfinished combat end list: `CombatEnd`,
  `trigger` (`ServerCombatEndNotify`), the resend at `TransferFinished` and
  `ClientRemoveCombatEndModifierNotify`.
- `src/config.rs`: `DungeonConfig` (`[game.dungeon]`, three switches stricter than official
  and off by default).
- `src/def.rs`: `DungeonDef` and `resolve` (017's `DungeonRow` joined with its `DungeonPassRow`),
  `DungeonKind` (`Other` for unnamed types; `runs_candidate_activity_check`), `SubKind`, `PlayType`, `Involve`,
  `ForbidMp` (7.2's scrambled forbid MP column),
  `SettleCountdowns`, `ReviveRule` (one shared pool, absent is 0), `StatueDef`, `SettleShow`,
  official `isSpecialReplayDungeon`, `PlayType::code` (official `DungeonPlayType`).
- `src/difficulty.rs`: Lower Difficulty: the player's lowered dungeons (`world-dungeon/lowered` save part), both
  requests, the type in `PlayerEnterSceneNotify`, and `SGV_DungeonDifficulty` on the team and each monster in sight.
- `src/enter/candidate.rs`: Official `DungeonCandidateTeam`: `CandidateTeam` (a world resource),
  `slot_count`, the create, invite, reply, kick, leave, ready, changing-avatar and change-avatar
  handlers, the leave hooks on `LeftScene`
  of a world scene, leaving the world from any scene (`PlayerPhase::Leaving`), `on_disconnect`
  (called from the game's leave on every disconnect) and the current avatar's `AvatarDied`; a leave that
  leaves the leader alone dismisses the team (not official);
  `team_players` (official `enterDungeon`'s team checks; another dungeon's team is no team, and
  members gone from the world drop out), `form_by_gm` (the console's `dungeonteam`, not
  official: every player an invite would reach, ready, no entrance), `chosen_avatars` (official
  `getPlayerChooseAvatarMap`, for the seam's team lock) and `disband_entered`;
  `CandidateTeamChanged` for the
  seam's info notify, then the queued leave notify; `CandidateTeamStarted` after an invite; on
  accept, `InviteAcceptMove` to the entry point (`TransferReason::DungeonInviteAccept`) from
  another scene or beyond `CONST_VALUE_DUNGEON_INVITE_NEED_TRANS_DISTANCE`; `CandidateChecks`, the
  gallery and activity hooks the create and invite ask (a refused Hachi invitee listed invalid).
- `src/enter/entry.rs`: Official `getDungeonEntryPointInfo`: `entrance_list` (the live quest
  dungeons by start time, the first recommended, then the point part, whose `dungeonIds` skip them)
  for the game seam's `DungeonEntryInfoReq`, `quest_dungeons` (official `findDungeonQuestConfigMap`
  over the sub quests' `ENTER_DUNGEON` finish contents), `dungeons_at` (an entrance's `dungeonIds`,
  then each `dungeonRandomList` id's `DailyDungeonConfigData` dungeons of the weekday, then the
  open pools of its `dungeonRosterList` from a caller's `roster`, those with a row),
  `dungeon_exists` (official `checkDungeonExists` for the seam's `PlayerEnterDungeonReq`: a live
  quest's dungeon or one `dungeons_at` lists, roster leg included) and `recommend` (official
  `getLevelDungeonRecommendDungeonId`); `daily_entrances` (the unlocked or quick challenge `isShowInAdvHandbook`
  entrances by config id, each with its `recommend` of the day, `explorable` and the day's
  `dungeons`) for its `GetDailyDungeonEntryInfoReq`; `is_explorable` (official
  `checkDungeonEntryCanBeExplore`: `isDefaultOpen`, else the level and quest conditions by
  `condComb`); `unexplorable` (official `updateDungeonEntryExploreStateOnLogin`: a scene's explore
  types, `isExploreDungeonEntry`, not yet explorable) and `newly_explorable` with `ToBeExplored`
  (official `onTriggerDungeonEntryEvent`: the held ones now explorable).
- `src/enter/mod.rs`: `EnterPlan` (with an optional arrival pos and rot), `check_enter` (official `enterDungeon`'s world checks: the
  creator's own world, an unfinished entry replaced rather than refused (`replace_rule`, also
  the console `tp`'s and quest transmit's: only an unanswered one under `refuse_unfinished_entry`), plot dungeons
  alone, `isCanMulEnter`, `CandidateChecks`' activity check for every planned player of an activity kind (official `checkEnterSpecialDungeon`), with `single_only_in_co_op` a 7.2 forbid MP dungeon alone (activity `MP_IN_MP_MODE`, plot 1118, not official), no entry into a settled run),
  `enter` (the row's type as world-group's `SceneDungeonType` on the scene; the requester
  transfers first and its refusal fails the entry, a later member's is skipped; `multi_player`
  from the candidate team's members with a chosen avatar, official `getAllowEnterPlayerCount`), `quit` (a lone player's running instance is cancelled first, failed on giving up;
  a won single-player run with a `passJumpDungeon` enters that dungeon instead, official `quitToOtherScene`,
  and an instance entered with `enter_from` goes back into the one it left),
  `enter_onward` (from inside a dungeon into the next, whose quit goes back to the exit beside an
  inner entrance, else to the first entrance),
  `way_back_into` (that exit, for an entry into the dungeon around as the minigames' pages quit),
  `quit_request` with `Departure` (official `handlePlayerQuitDungeon`: without
  `is_quit_immediately` a lone player's running run only settles and its quit countdown moves
  them; a tower level is left at once on the player's own quit, not on the die prompt's give
  up, which also comes through here),
  a quit from a dungeon scene with no run (a GM teleport) still leaves for the return point,
  `in_lone_run` and `leave_to` (official `trySettleCurDungeonBeforeTransfer`, a teleport out to a
  scene point: the transfer starts, then a lone running run settles `Cancel`; no run takes its
  pass jump or `quit_to`; after a quit the client has not answered, `is_on_the_way_out`, only the
  transfer is replaced, and a quit that comes after the teleport is refused; one asked again on the way
  to the jump or the lounge sends that entry anew),
  `set_exit_point` (a scene point, its `tranPos` when set, as the run's way out and the world
  owner's logout location),
  `restart` (official `checkRestartDungeon` and `handlePlayerReplayDungeon`'s world checks, every
  member free to transfer, then the reset on its scene; where `DungeonKind::retries_anew` holds, a
  retry or a cleared domain's restart arrives as from outside, the groups waiting for it),
  `check_restart` (those checks alone),
  `ReturnPoint`, `QuitReason`, `RestartReason` (with `Reenter`, the card game restart's entry
  into the dungeon the player is in, which checks only the base rules and refuses a special
  replay dungeon).
- `src/enter/fresh.rs`: `enter_again` (the dungeon the player stands in, as a new scene the client
  loads anew, the run keeping its `quit_to`), and the way off the old instance the tower retry shares: `Left`, `leave`, `enter_off`;
  `on_joining` (a retry's first arrival: a new mp level entity, the scene root's values and
  modifiers dropped).
- `src/enter/restart_invite.rs`: Official `onDungeonRestartReq`, `startRestartInviteFlow` and
  `onRestartGuestReply`: `request` restarts a lone run at once and asks a co-op run's players
  (`RestartInvite` on the scene, the owner agreed), `reply` tells each answer to the others, ends
  the invite on a no and restarts once all agreed; a player leaving ends it (not official).
- `src/error.rs`: `DungeonError` and its retcodes.
- `src/events.rs`: `DungeonStarted`, `DungeonLeft`, `DungeonStatueClaimed`.
- `src/handlers.rs`: The `PlayerQuitDungeonReq`, `DungeonRestartReq` (`enter/restart_invite.rs`),
  `DungeonRestartInviteReplyReq`, `DungeonDieOptionReq` and `DungeonPlayerDieReq` handlers; the last is official
  `onDungeonPlayerDieReq`, the client's own void-out report: `ABYSS` only, refused during a
  transfer, the field team down through world-combat's `all_avatar_die`.
- `src/instance/data.rs`: Official `notifyDungeonData`, `notifyReviseLevel` and
  `relaxTimeRestriction`: `DungeonDataNotify` at `SceneInitFinished` (end time, the way points, then foggy
  maze kill count and level config ids), on a counted foggy maze kill and on a relax;
  `DungeonReviseLevelNotify` on each arrival; `relax_time` (the time limit timer moved).
- `src/instance/level_config.rs`: A dungeon's level entity configs: the creation's weighted
  `levelConfigMap` roll, official `tryAddLevelConfigBeforeNotify` (`add_level_config_set`, the id
  kept only when its rows were added), `add_level_configs` for the effigy and slab picks, and
  `DroppedLevelConfigs`, a refused entry's configs that the same dungeon's next `create` keeps.
- `src/instance/mod.rs`: `DungeonScene` on the scene entity (with the creating entry's `arrival`, where a
  retry and a revive before any way point go, `start_arrival`, unless the game seam's `StoryArrivalHook`
  names where the story stands by then, official's `transaction`, entry `team`, `reset_ban`, `TowerTime`, `level_config_ids` and `ChallengeLeftTimes`, each timed
  challenge's seconds left at its finish, `least` over the groups for an index), `DungeonPhase`, `create` (world-gadget's
  `SceneReviseLevel` from the row's `levelRevise`, a dynamic level dungeon's `DungeonWorldLevel`,
  a persistent dungeon's stored groups and points), `reset` (world-group's `reset_instance_groups`
  and world-scene's `reset_instance_forces`, as official's restart builds a new scene), `start` at the
  creating `enter` and the end of `reset`, with the `InTime` timer (`schedule_time_limit`), an arrival into a closing run sent out,
  the pass inputs (`MonsterDied`, `GroupMonstersCleared`, `ChallengeFinished`, `pass_input`,
  the scene's `apply_input`),
  039's despawning hook cancelling a run nobody finished, and `scene_dungeon_id`, 041's
  `InfoHooks::dungeon_id` (official `getDungeonId`).
- `src/instance/pass.rs`: `PassRule` from a pass row, `PassCond`, `PassInput`, `PassTracker` (with
  `relax`, official `relax_secs_`), official `DungeonCondition` and `checkDungeonResult`; a
  multistage end matches group and play index, and a failed one leaves its condition unmet
  unless the row forces success.
- `src/instance/persistent.rs`: Official `PersistentDungeonScene`: `PersistentDungeons` on the world
  owner (`PERSISTENT_ENTRY`, dormant while a guest), `is_persistent` (the scene's
  `SCENE_SUB_TYPE_PERSISTENT_DUNGEON` subtype), `restore` on create and the despawning hook that
  snapshots the groups, the owner's dead groups of the scene and the points back, ahead of
  world-group's; `snapshot_live` (official `PlayerSceneComp::toBin`) does the same for a live
  instance before each save of the owner, written only on a change; `reset_scene` (official
  `resetPlayerPersistentDungeonByMuip`) drops the owner's stored scene and its world-scene state
  (tags, weather areas, location), marks a live instance of it not to be stored
  (`DungeonScene::mark_reset`, fresh on a restart) and quits the owner inside it
  (`QuitReason::Reset`).
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-dungeon`), its save entry and
  despawning hooks.
- `src/pinball.rs`: The bird pinball of a quest's dungeon: the page's level on each arrival
  (`BirdPinballStartNotify`, a settled run starting over), the client's result
  (`BirdPinballSettleReq`) settling the run, and `play_again`, the result page's entry into it again.
- `src/proto.rs`: The generated save messages.
- `src/revive/mod.rs`: `on_all_dead` (`DungeonPlayerDieNotify` with the revives used, the const
  wait and world-group's `strengthen_advice` map, `EVENT_DUNGEON_ALL_AVATAR_DIE`; a settled run
  quits with `QuitReason::AllDied` instead), the revive point's group refresh (official
  `getAndProcDungeonRevivePoint`), `revive_by_slip` (official `reviveBySlip` for a team
  with HP left: `EVENT_DUNGEON_AVATAR_SLIP_DIE`, then a `Revival` transfer to the newest way or
  slip point by activation second, the slip point on a tie, else the run's start; no prompt and
  no revive spent), `die_option` (revive at the newest way point with the hurt revive percent,
  refused after the settle on an `isBanDieOptionReviveAfterSettle` row,
  a quest's spot before any point for both,
  replay, give up with `Departure`), `revives_used`, `revives_left`, `ReviveState`,
  `DungeonDeath`, `DieOption`.
- `src/revive/points.rs`: `DungeonWayPointActivateReq` and `DungeonSlipRevivePointActivateReq`,
  `DungeonWayPointNotify` (an add to the instance, the whole list at each arrival's scene init),
  `activate_check_point` (Lua's scene-keyed activation, repeats made newest); way points from
  either are held back after a reset until an arrival; each list's newest activation second;
  `StepReviveHook`, the revive spot the player's running quest step names, asked from the game
  seam; `StoryRevive` and `set_story_revive`, the spot of a quest's transmit, ended by a newer
  point or with the visit.
- `src/settle/mod.rs`: `settle` (a `Created` or `Running` instance once; the success revive,
  `DungeonSettled`, then `EVENT_DUNGEON_SETTLE`, then the countdown that quits everyone),
  `SettleResult`, `PlayerSettle`, `PlayerStats`, `DungeonOutcome`, `FailReason`.
- `src/settle/statue.rs`: Official `StatueComp`: `is_statue` (a `RewardStatue` gadget), `plan` (the
  statue active state 401, one claim per player, the row's statue cost for one roll (twice the
  cost for two on a 7.2 double claim) or a stand-in for three, the 7.2 client's promise, where it
  replaces exactly 20 original resin: one Condensed, Fragile or Transient Resin, or the day's
  resin purchase in Primogems; a Reunion privilege claim, checked through world-gadget's
  `reunion_privilege_valid` with the dungeon's type before the cost (else `FAIL`), priced as the
  row's cost for two rolls; an op activity bonus priced as original resin, its rolls from the
  game seam's op activity pick), `apply` (world-gadget's `StatueClaims` on the gadget, `EVENT_DUNGEON_REWARD_GET` with
  the uid, `DungeonStatueClaimed`), `StatuePlan`.
- `src/testing.rs`: The test world: the real plugins, a big world, a dungeon scene and a second
  one with a slime group (a tower level, a revised daily domain and a foggy maze), players
  entering through the handshake (or its first half, `init_scene`), a Lua probe on the settle, reward and slip die events and on the refresh of a group the revive points list, a persistent dungeon variant, two never-ending
  team buffs, the seam's tower team lock, snapshot and restore of a player and its save need.
- `src/tower.rs`: Official `PlayerTowerComp`'s world half: `TowerLevelPlan`, `enter_level` (the
  next level or a retry keeps the spire `ReturnPoint`, the old level settles as a cancel, the
  team buffs are cleared, the scene takes world-gadget's `SceneReviseLevel` and the instance the
  monthly and floor level configs; a retry retires the scene the player stands in for a fresh
  instance, reinstated with its tags and dead groups on a refusal; a refusal, or an
  entry during a transfer, emits `TowerEnterFailed` with the level still live), `StarCond` and
  the pure `star_met`, `in_level` (official `isInTowerLevel`), `TowerRun`
  on the level's scene (team buffs cleared and put on again and a forced
  `TowerLevelStarCondNotify` on each arrival before the settle, a 1 s check that notifies on
  change, challenge left times frozen at finish, every buff cleared at settle), `surrender` (a cancel of the level the player heads into,
  else stands in), `add_buff` (a
  lasting pick kept for every arrival, an immediate one put on once) and `outcome` (stars at
  settle, with the hurt marks and the level's world-combat `DungeonFightStatistic`); the hurt
  marks (official `is_hurt_` and `gadget_hurt_set_`: `AvatarBeaten` of the run's player and every
  gadget's `CreatureHurt` before the settle); `count_time` (official `TowerCountTimeStatus`),
  `set_up_team` (official `forceSetUpTowerTeam`: `TowerMiddleLevelChangeTeamNotify`, the speed
  check restarted, `TowerTeamSetUp` for the seam), then the seam's `field_team` (the born point,
  the immediate pick again once the later team is on the field) or `keep_team` (no move, the
  pick again at once).
- `tests/pack.rs`: `entry` on the pack named by `OPEN_SHEN_TEST_PACK` (scene 3 points 42 and
  131, the 51 handbook entrances, quest 30602's dungeon 1001 at point 20, `dungeon_exists` at
  all three).
