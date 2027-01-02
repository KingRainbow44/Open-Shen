# Index of `activity/`

With feature-activity, the game seam's activity glue in `mod.rs` and one seam per activity kind
beside it, each behind the extra features it needs.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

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
- `bounce_conjuring.rs`: With world-play and feature-activity, a bounce conjuring
  `GallerySettled` for a player still in the gallery's scene: 062's `report_score`, then
  `gallery_settled` with each player's settle info.
- `buoyant_combat.rs`: With world-play and feature-activity, `StartBuoyantCombatGalleryReq`
  (official `startBuoyantCombatGallery`: 062's checks, the own big world, the level count, the
  gallery for the player, prepared, levelled, then started, a refusal discarding the prepare; the
  ids echoed whenever the activity is opening), the activity settle's stop of its level galleries, and the gallery's settle handed
  to the owner's activity with its own world check.
- `chess.rs`: With world-play and feature-activity, 051's `ChessReads` from 062's
  `chess::opening_level`, `ChessDungeonSettled` to 062's `chess::on_dungeon_settle`,
  a `player_leaving` hook running `chess::deal_punish` for world-play's `leaves_running_play`
  (inside the leave, before a logout's save snapshot), and 071's `ChessMatchCheck` as
  `chess::check_match_dungeon`.
- `coin_collect.rs`: With world-play and feature-activity, 051's `CoinCollectChoice` reads 062's
  `coin_collect::chosen_skill` for the player; `CoinCollectChooseSkillReq` with the player's place
  (no scene, in a running coin collect gallery, free).
- `crystal_link.rs`: With world-play and feature-activity, `CrystalLinkEnterDungeonReq` (the
  opening activity, then own single world, outside a dungeon and 062's `start_crystal_link`),
  the two teams' dungeon-only copies made on joining (trials of `TrialGrant::CrystalLink`,
  snapshots of `SnapshotKind::CRYSTAL_LINK`) with the fighting team's live ones fielded, the
  `CrystalLinkDungeonInfoNotify` at each scene init finish, the `SetUpCrystalLinkTeam` switch
  (groups dropped, only the live copies fielded, led by the first at the born point), the crystal
  link gallery kind (team groups at its start, a group the pack lacks as its row's ability on the
  copies, kill scores and buff notifies, the score in its info), and the recall on leaving the
  scene or logging out.
- `drop.rs`: With feature-activity and world-gadget, the second `MonsterDied` subscriber,
  official `activityDropOnMonsterDie`: the world owner's `find_activity_drops` for the monster's
  id, drop tag (without a script `drop_id`) and climate area, each rolled once per activity drop
  owner under its limit type through `seam/monster_drop.rs`'s `drop_for` (`ACTIVITY_MONSTER_DROP`).
- `dungeon.rs`: With feature-activity and world-dungeon, `StartEffigyChallengeReq`,
  `EffigyChallengeV2EnterDungeonReq` (point 0, as official),
  `ChannellerSlabEnterLoopDungeonReq`, `EnterChessDungeonReq` (the map's entry point as the return,
  else point 0; no 7.2 command id yet), `EnterIrodoriChessDungeonReq` (the level's map entry point
  as the return the same way, feature-activity's `enter_irodori_chess` cards),
  `MistTrialSelectAvatarAndEnterDungeonReq` and
  `EnterTrialAvatarActivityDungeonReq` (the last two with `WorldState.owner`): feature-activity's start checks (the slab request also
  needs its point to be a `DungeonEntry` of the current scene listing the dungeon, as official),
  then `seam/dungeon/mod.rs`'s `enter_activity_dungeon`; a trial avatar entry that lands in no trial
  dungeon answers `FAIL` and drops its context (`trial_avatar.rs`'s `keep_trial_context`, official's
  check after the entry); a slab loop entry keeps the entering player's buff scheme of the
  made dungeon's mode (`DungeonScene.multi_player`) on the scene as feature-activity's
  `SlabLoopScheme`, and each player's `SceneInitFinished` there adds its ability groups once
  (none-filter avatar groups; those not already held are taken off on `LeftScene` or
  `Leaving`); each answer echoes the
  request with the retcode. The 7.2 client has
  no cmd id for the first three, so the `actdungeon` command drives the same path. Registers
  feature-activity's `check_enter_activity_dungeon` in world-dungeon's `CandidateChecks`, and
  world-group's `ChallengeSettleHook` as official's effigy and slab loop challenge settle
  callbacks (feature-activity's `challenge_settle_detail` on the scene's `ActivityDungeon`, with
  the group's `IS_IN_LIMIT_TIME`); `settle_detail` (on `&mut World`), the effigy, slab loop,
  crystal link and instable spray dungeon settle for `seam/dungeon/mod.rs`.
- `echo_shell.rs`: With feature-activity, the echo shell gadget's interact (the activity's check
  on both ops, then `interact_shell` and the gadget's `ShellAct`, from `seam/interact.rs`), and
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
  `select` and `use_backup`, which the `fungustrain` command runs.
- `gacha_activity.rs`: With feature-activity, feature-widget and world-gadget, world-gadget's
  `Gathered` (the gatherer, the gather row's item), `TriflePicked` (the picker, the item, as a
  gather target) and `BossKilledByHate` (each uid on it) to 062's gacha activity
  `update_target` with the player's quick-use widget (official `onGatherEvent`,
  `onTrifleEvent` and `onMonsterBeKilledByHateListEvent`).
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
- `instable_spray.rs`: With world-play and feature-activity, `InstableSprayEnterDungeonReq` (base
  915, never answered: the opening activity, own single world, outside a dungeon, then 062's
  `start_instable_spray`), the picked avatars' copies on joining, the round's
  `InstableSprayLevelFinishNotify` on scene init, the recall on leaving, and the
  `GALLERY_TYPE_INSTABLE_SPRAY` kind: level cache and team groups at start, kills and buff times,
  `InstableSprayGalleryInfoNotify`, the round end (next level or dungeon success) and its info.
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
- `ley_line/mod.rs`: With feature-activity, the Stygian Onslaught team confirm (20391): 14271
  from inside the arena and 14283 from a co-op world, then feature-activity's `start_ley_line`
  and `seam/dungeon/mod.rs`'s `enter_activity_dungeon` at point 0, answered by 28510, the run opened
  on the scene; the artifact claim (22026): feature-activity's `reliquary_claim` and
  `roll_reliquary_items`, or without a drop row the domain statue's drop through
  `seam/interact.rs`'s `reward_items` (`roll_statue_drop`), priced as the domain's statue
  (`claim_cost`, `seam/interact.rs`'s `check_claim_cost` and `pay_claim`), answered by 9785; the
  claim's resin (`claim_rolls` times the statue's) to `claim_paid`, and its extra five star artifact
  (`roll_extra_artifact`); the claim ended on every scene
  leave and on a confirmed fight (`end_reliquary_claim`).
- `ley_line/arena.rs`: With world-play too, the arena of a scene: its prepare and battle galleries,
  and the key, cage, exit, claim blossom and boss its group script places.
- `ley_line/battle.rs`: The run's battles (083 "Battles"): the round page's start, restart,
  terminate, the commit, the team change, the countdown, the boss's death, every loss, the claimed
  blossom, and
  `team_fell` for `seam/avatar/revive.rs`.
- `ley_line/context.rs`: `Run` and its `Stage` on the scene, and the context notify the client's exit
  button waits for, a bare one for an arena without a run.
- `ley_line/kept.rs`: Runs of arenas that went mid-battle, kept for their settle event.
- `ley_line/testing.rs`: Test only: a confirmed run in a scripted arena.
- `luminance.rs`: With world-play and feature-activity, a `GallerySettled` carrying 051's
  luminance stone settle goes to 062's `final_gallery_settled` for its player (a client quit as
  official `GALLERY_STOP_CLIENT_INTERRUPT`, home when the world's owner is that player).
- `mechanicus.rs`: With world-play and feature-activity, 051's `MechanicusDungeonSettled` goes to
  062's `mechanicus::dungeon_settled` for its player (the kill and difficulty watchers).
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
- `mod.rs`: With feature-activity, the calendar fetch in each new world and on each spawn,
  so operator-scheduled activities open; left to gacha's or shop's glue when either is built in.
  The `ChangeActivityAbilityGroups` executor: world-ability's avatar filter attach or detach on
  the uid's player. `ActivityGroupGate` with the pack's activity ids and the open read, and
  player-core's `relock_event_points` at each login, keeping a point while an activity of one
  of its conds is open or one of them is met. The `LockRoomScene` executor: world-scene's
  `set_room_locked`.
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
- `ranked_match.rs`: With world-play and feature-activity, every `GallerySettled` to
  feature-activity's `ranked_match_settled`, so a ranked match level's settle moves its play level
  watchers.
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
  challenge paying its coins (`room_challenge_settled`, from `dungeon.rs`'s challenge
  hook), `RogueSwitchAvatarReq` (base command 1246), the level's room doors and operators
  spawned on arrival and kept in line on `RoguelikeRoomsChanged`, and `heal_spring_room` (the
  spring heal's revive, heal and room `FINISH`; `RogueHealAvatarsReq` has no command id, so
  nothing calls it); with player-quest, `QuestTrigger::EnterRogueDungeon` on every entry of a
  run's level.
- `trial_avatar.rs`: With feature-activity, the trial avatar activity (FEA-362):
  `ReceivedTrialAvatarActivityRewardReq` through feature-activity's `receive_reward` with the
  world's owner. With world-dungeon too, on joining a scene whose context is `TrialAvatar`, the
  index's battle trial avatars lent through player-core's reason 2
  `TrialGrant::TrialAvatarActivity` as the entry team (one already lent is reused; when one
  fails all are taken back and the scene loses its trial context, so a win marks nothing),
  recalled on leaving any scene; `settle_detail` puts `first_pass` of a won trial dungeon's
  creator into `DungeonSettleNotify`; a login standing in a `TrialAvatar` scene (a relogin)
  gets `TrialAvatarInDungeonIndexNotify` with its index in the login burst. An element trial
  dungeon (DUN-127) lends its `element_trials` row's avatars the same way, under reason 3
  `TrialGrant::ElementTrial`.
- `vintage.rs`: With world-play and feature-activity, the Vintage requests no client sends, run
  by the `vintage` command: `decorate`, for `VintageDecorateBoothReq` (official's scene, entity and tree checks
  in order around 062's booth checks, then world-gadget's `update_tree`) and
  `start_hunting_gallery`, for `VintageHuntingStartGalleryReq` (scene 3 and official `checkCanStartGallery`, every refusal
  `FAIL` and logged at debug, then a reason 87 jump to the stage group's point whose
  `TransferFinished` checks again and starts the stage's
  gallery, or stops it after another jump); on a hunting `GalleryStarted` the
  traveller's trial (reason 12) is the team alone and the stage's bundles register, on its
  `GallerySettled` they are undone, forced, before 062's `hunting_settled`; a joining hook lends
  the trial again on a jump inside the gallery's scene.
- `winter_camp.rs`: With world-play and feature-activity, `WinterCampEditSnowmanCombinationReq`
  (no 7.2 command id) run by the `wintercamp snowman` command through `edit`: official's scene, entity, custom
  tree and snowman group checks in order, world-gadget's `check_tree`, 062's `edit_snowman`, then
  `update_tree` and 062's `report_snowman_edit` (official order).
