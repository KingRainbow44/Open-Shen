# Index of `seam/`

Where world and player crates meet: the `game-seam` plugin, its event routes, intent executors
and info hooks, and the moderation callout.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `achievement.rs`: With feature-achievement, world-gadget's `BossKilledByHate` to the codex
  `record` (`CodexInput::MonsterKilled`) for each uid on it, and `SceneryViewed` to
  `CodexInput::ViewpointUnlocked` for the viewer.
  - [ ] **In-game:** defeat an Invoker Archdeacon (monster 22100101) for the first time; the
    Archive's living beings page unlocks its entry with a kill count of 1.
  - [x] **In-game:** `tp 2495 245 -1413 3` and view the Starfell Lake viewpoint (scene 3, group
    133003635, config 635001); a `CodexDataUpdateNotify` arrives and the Archive's Scenery Spots
    page lists Starfell Lake (codex 70100001), still after a relog.
- `activity.rs`: With feature-activity, the calendar fetch in each new world and on each spawn,
  so operator-scheduled activities open; left to gacha's or shop's glue when either is built in.
  With player-quest too, the activity cond and schedule `WorldReads` over the records and the
  calendar (a schedule the calendar lacks has ended once a calendar arrived), the
  `ACTIVITY_TRIGGER_UPDATE` count read and `ActivityTriggerUpdated` as its trigger,
  `ActivityTriggerFailed` as the `ACTIVITY_TRIGGER_FAILED` trigger,
  `ActivitySettled` as the `ACTIVITY_END` accept trigger, and the `SetActivityCondState`
  executor (an opening record of an activity listing the cond, then feature-activity's
  `set_cond_state`).
  With world-gadget, world-gadget's `GeneralRewardTaken` to feature-activity's
  `on_general_reward_taken`.
  - [ ] **In-game:** once `quest-report` lists main 1029 startable, on an account with 102807
    finished and 102901 not started, run
    `open-shen-cli activity calendar set activity 2013001 2013 <begin> <end>` with `<begin>` a
    day ago and `<end>` two minutes ahead (both like `2026-11-22T05:00:00Z`), stay logged in past
    `<end>`; once the activity settles, 102901 starts without a relog (its `ACTIVITY_END` on
    schedule 2013001).
- `activity_dungeon.rs`: With feature-activity and world-dungeon, `StartEffigyChallengeReq`,
  `EffigyChallengeV2EnterDungeonReq` (point 0, as official),
  `ChannellerSlabEnterLoopDungeonReq` and `MistTrialSelectAvatarAndEnterDungeonReq` (with
  `WorldState.owner`): feature-activity's start checks (the slab request also
  needs its point to be a `DungeonEntry` of the current scene listing the dungeon, as official),
  then `dungeon.rs`'s `enter_activity_dungeon`; each answer echoes the request with the retcode. The 7.2 client has
  no cmd id for the first three, so the console's `actdungeon` drives the same path; their in-game checks are
  on script-feature-activity's index; the mist trial's are on `mist_trial.rs`.
- `audit.rs`: `AuditCallout` (`[game.audit]` url, timeout, language), `http_client` (no
  redirects), the JSON audit body, `submit`, `born_action`, `PostFailure`, the
  `open_shen_game_audit_submit_failures_total` counter; `on_audit_result`, the `AuditResult`
  offline op handler.
  - [ ] **In-game:** with `[game.audit] url` set, change the signature and log out, append an
    `AuditResult` op (signature, the new text, fail) for the uid through dbgate's
    `offline_op.append`, log in; the profile shows the signature as refused.
  - [ ] **In-game:** with `[game.audit] url` pointing at a request logger, change the nickname in
    the profile page; the logger receives one `POST` with `queue_key` `hk4e_nickname` and the new
    name, and the profile shows the name as under review.
- `avatar.rs`: The `InfoHooks::team_avatar` hook: `avatar_info` from player-core, in
  multiplayer only. The `InfoHooks::entity` hook: an avatar's `PROP_LEVEL` pair; world-combat's
  hook fills the fight props. `WorldAvatarView`: the avatar's entity id and scene from world-scene's
  `InScene`, and its fill: world-combat's saved state (`saved_view`) before the first recalc, then
  its live fight props and life state, in `AvatarInfo`. Both use `appear_map`, so ability buffs
  stay out but for max HP and max energy, as official. `DamageHooks::avatar_level`: the
  avatar's level from `AvatarCore`, for world-combat's damage recompute. The
  `InfoHooks::avatar_entered` hook: player-core's `notify_skill_info` for each avatar joining a
  field on a team change or same-scene entry (official `notifySkillInfo`), to its own player
  only; on a full entry or relogin the `InfoHooks::entry_avatar_rows` hook puts it in the scene
  init rows after `PlayerGameTimeNotify` instead (official `notifySceneAndHostData`), and
  world-scene's `EnteredScene` at `PostEnterScene` sends it again for each field avatar, after
  the avatar's appear (the 7.2 client dropped the rows' copy on a relog). On
  player-core's `CostumeChanged` it defers `notify_skill_info` past the flush carrying the
  costume notify and `AvatarChangeCostumeRsp` (official `onAvatarChangeCostumeReq` order).
  - [ ] **In-game:** finish the born screen with a fresh account; the numbers on the field HP bar
    read `912/912`, the level 1 traveler's max HP, not `0/0` or blank.
  - [x] **In-game:** use Noelle's elemental skill, then enter a domain (5008) while it cools with
    more than 5 s left; after the load her skill button still shows the cooldown running.
  - [x] **In-game:** in co-op, the guest uses an elemental skill, then sets up its party without
    that avatar and back while it cools; the button shows the cooldown still running, and the
    host's skill buttons do not change.
  - [x] **In-game:** use Barbara's elemental skill and relog with more than 5 s left; after the
    load her skill button still shows the cooldown running.
  - [x] **In-game:** in co-op, the guest joins; the host's party list shows the guest's avatar
    with a full HP bar, not empty or missing, and the guest sees the host's the same way.
  - [x] **In-game:** in co-op, the guest joins; both party bars show the other player's avatar
    with its level, and opening the co-op party view shows that avatar's details.
  - [x] **In-game:** ascend the on-field avatar to ascension 1; its first passive talent shows as
    unlocked on the talents page without a relog.
  - [ ] **In-game:** take fall damage and open the character screen; it shows the avatar's
    current HP, not full. Log out and in again; the character screen shows the same HP.
- `char_amusement.rs`: With world-play, 051's char amusement trial avatars (official
  `createAvatarsAndSetToScene`, `initEnterSceneAvatar`, `recallInDungeonAvatars`): each slot's
  trial ids lent through player-core's reason 13 `TrialGrant::Activity` (a held trial avatar of
  the same avatar reused, a refused grant taking the slot's others back) and fielded alone with
  `set_scene_team`, the last level's others recalled; lent on `CharAmusementTeamSwitch` (a slot
  once) and on joining the context's scene (after `specified::enter_scene`, the lent ones again
  or the current level's); all recalled on `LeftScene`. With feature-activity, a won
  `CharAmusementEnded` goes to 062's `char_amusement::finish_stage` with its cost time.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5099001 5099
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon amusement 1`; in
    dungeon 5311 the party shows only the trial avatars 10000048 and 10000029 (level 9).
  - [ ] **In-game:** in the same run, win the football minigame; on the wait screen for level 11
    the party switches to trial avatar 10000020 alone, and the earlier two leave the party list.
  - [x] **In-game:** leave dungeon 5311 from its exit; back in the world the party is your own
    team again and the trial avatars are gone from the character list.
- `climate.rs`: With world-combat, 039's `ClimateChanged` onto player-core's four climate props
  (`CUR_CLIMATE_METER` as 100 times the meter) and the climate team buffs (official
  `refreshCurrentClimateServerBuffs`, also on `EnteredScene`), and the meter restored from the
  props on spawn, all behind `[game.world] climate_meter`. `ClimateMeterFull` moves the player
  to `trans_target` among the area's trans points (unlocks of the world owner, as official
  `Scene::isPointUnlocked`) through `begin_transfer`. With player-quest, `ClimateAreaChanged`
  re-runs the `CUR_CLIMATE` accepts (`QuestTrigger::ClimateArea`).
  - [ ] **In-game:** no 7.2 quest uses `CUR_CLIMATE`, so give one in the pack's
    `Server/QuestAccept.json` the accept cond `QUEST_COND_CUR_CLIMATE` `[1, 0]`, then walk from
    Dragonspine's foot into its cold; the quest is accepted on entering the cold area.
  - [x] **In-game:** with `climate_meter = true`, stand in Dragonspine's cold; `PlayerPropNotify`
    carries 10035 to 10038 rising each second and `ServerBuffChangeNotify` adds the cold buffs;
    relog in place and the meter resumes from its saved value.
- `craft.rs`: With feature-craft and player-quest, `RecipeUnlocked` as a quest trigger and the
  learned recipe `WorldReads`. world-ability's `AbilityCookRequested` is not routed: the cook
  request answers Escoffier's dish alone, with `FAIL` until its 7.2 rule is recovered.
- `draft.rs`: With feature-match, the `MoveToDraftPositions` executor (official
  `transferPlayerToDraftPos`): each player in turn located at, then jumped to, the next draft
  position that resolves, a `points` entry of the group's script by group id alone, in the host's
  scene. With world-play, the `RunDraftExec` executor (official `onDraftProgressFinish`): a
  `Gallery` exec starts its gallery for every player of the host's scene; other execs only log.
  - [ ] **In-game:** alone in the own world, start a gallery draft at its NPC; a loading screen
    shows and the avatar stands at the draft's first transfer point in the same scene.
  - [ ] **In-game:** alone in the own world, start a gallery draft at its NPC; after the jump to
    the draft point the gallery's countdown or score UI shows.
  - [ ] **In-game:** alone in the own world, start a gallery draft and quit the client during the
    loading screen; on relogging the avatar stands at the draft point.
  - [ ] **In-game:** once the protocol maps the draft guest replies, as host with a guest in the
    world start a gallery draft; when the guest agrees the invite, both load onto their own draft
    transfer points before the second confirm shows.
- `dungeon.rs`: With world-dungeon, the `PlayerEnterDungeonReq` handler (first official's
  `NOT_IN_SELF_SCENE` without a scene and `FAIL` for a dungeon without a row, then world-dungeon's
  `entry::dungeon_exists`, official `checkDungeonExists`, on the requester's scene and own
  quests, its roster leg from player-core's `dungeon_records::roster_dungeons`), `enter_by_gm`
  (the console's `dungeon`: the same entry without that check, point 0) and the `EnterDungeon`
  intent executor (player-core's `dungeon_records::check_enter`, world-dungeon's `check_enter`
  on the lone requester so a guest gets plot-in-MP before `MP_IN_MP_MODE`, world-dungeon's
  candidate team checks, then world-dungeon's `enter` from the player's scene and the point, a
  candidate team whole and then disbanded, each member on its way in locked to its
  `chosen_avatars` through player-core's quest team lock (a held quest lock is kept) until its
  `DungeonLeft` drops it without a preset sync (`unlock_without_sync`), so the co-op team from
  before the entry fields again; `team.rs`'s `may_enter` hook refuses each member's
  transfer), `enter_activity_dungeon` (with feature-activity: that entry, then the start's
  `ActivityDungeon` and `SceneReviseLevel` on the new scene; with world-play too, a char
  amusement start's `CharAmusementContext` for the instance's team), the `CandidateTeamChanged` route to
  `DungeonCandidateTeamInfoNotify` with each slot's avatar info, and the `DungeonSettled` route: each player's
  `dungeon_records::settle` (a co-op instance passes no first pass), then `DungeonSettleNotify`
  (result, close and use time, creator, fail conds, `tower.rs`'s tower part; no settle shows). Its in-game checks are on
  world-dungeon's and player-core's dungeon records indexes. With player-quest, a finished sub
  quest's `QuestStateChanged` to world-dungeon's `pass_input` (`PassInput::QuestFinished`).
  - [x] **In-game:** with an account below a domain's level, open its entrance and press enter;
    the client shows the level limit and nothing loads.
  - [ ] **In-game:** at adventure rank 25 or above, `tp 1710 258 -663 3`, press F at Valley of
    Remembrance (scene 3 point 42) and enter 5008; it loads. Then `tp 663 154 1168 3`, press F at
    the daily domain (point 131) and enter the day's first difficulty; it loads too.
  - [ ] **In-game:** dungeon 10953 has no known entrance (scene 51334 lists only avatars 10000134
    and 10000135): without either avatar, type `dungeon 10953 @<uid>`; the entry is refused and
    the player stays where they were.
  - [ ] **In-game:** Quest 306: enter dungeon 1001 from `tp 2137 212 -1170 3`, destroy the wind
    core, finish Amber's talk 30610; the dungeon settles and returns the player to scene 3,
    finishing 30604.
  - [x] **In-game:** with two 7.2 clients, B in A's world fielding a co-op party it set itself,
    take the matched entry into Domain 5008 at Valley of Remembrance (point 42) with B swapping
    one avatar on the domain panel, then both leave from the pause menu; back in A's world B
    fields the party it had before the domain, not its selected team's first avatars, and A
    fields its own pre-domain party.
  - [ ] **In-game:** at adventure rank 35 or above, from the 2026-11-30 reset (roster 1's first
    pool), `tp 609 228 1755 3`, press F at the weekly trial entrance (scene 3 point 271) and
    enter 110; it loads. During the empty pools (the weeks of 2026-11-16 and 2026-11-23) the
    entry is refused with `NOT_FOUND_CONFIG`.
- `dungeon_entry.rs`: The `DungeonEntryInfoReq` handler (official `onDungeonEntryInfoReq`): a
  third request within a second is `FREQUENT`, scene 0 is the main scene, and these and a scene
  not live carry no `point_id`; world-dungeon's `entry::entrance_list` (the owner's unfinished
  quests by start time, daily domains by player-core's `dungeon_records::week_day`) with
  player-core's `dungeon_records::entry_info`, both from the world owner, and the roster pools
  of player-core's `dungeon_records::roster_dungeons` at the wall clock. The
  `GetDailyDungeonEntryInfoReq`
  handler (official `onGetDailyDungeonEntryInfoReq`): world-scene's `BIG_WORLD_MAIN_SCENE` from
  any world, the home included; world-dungeon's `entry::daily_entrances` with the requester's
  level, point unlocks and finished quests, each recommendation filled by
  `dungeon_records::entry_info` for the requester, the 7.2 `is_explorable` set from the
  entrance's explore conditions and `dungeon_id_list` the entrance's dungeons of the day, whose
  reward previews the 7.2 row shows.
  - [x] **In-game:** press F at a domain entrance (scene 3 point 42, Valley of Remembrance); the
    entry panel opens listing its difficulties, and the first one can be entered.
  - [ ] **In-game:** press F at a daily domain entrance (scene 3 point 131) on a weekday; the
    panel lists that day's four difficulties.
  - [ ] **In-game:** with quest 30602 unfinished (`quest accept 30602 --force` if it is not),
    `tp 2134 208 -1167 3` and press F at Amber's domain door (scene 3 point 20); the panel lists
    the quest's domain 1001 first and selected, then Explore: Windy Cliff (4010), and entering
    1001 loads the domain and ticks the quest step.
  - [ ] **In-game:** press F at a daily domain entrance (scene 3 point 131) on a Sunday; the
    panel lists every series.
  - [x] **In-game:** at adventure rank 10 or above, open the Adventurer's Handbook, Domains tab,
    then Artifacts; each row's "Potential Rewards" shows its artifact set icons. Weapon
    Ascension and Talent Ascension rows show today's material icons.
  - [x] **In-game:** at adventure rank 10 or above, open the Adventurer's Handbook, Domains tab,
    then each of Artifacts, Weapon Ascension and Talent Ascension; each page lists its domains
    instead of staying blank. Below rank 10 with quest 35802 unfinished, only the default open
    domain (scene 3 point 48) and the trials list as open.
  - [ ] **In-game:** in the Serenitea Pot, open the Adventurer's Handbook, Domains tab; the same
    domains list as in Teyvat.
  - [ ] **In-game:** from the 2026-11-30 reset (roster 1's first pool), `tp 609 228 1755 3` and
    press F at the weekly trial entrance (scene 3 point 271); the panel lists 110 to 113. During
    the empty pools (the weeks of 2026-11-16 and 2026-11-23) it lists nothing.
- `effigy_v2.rs`: With world-play and feature-activity, 051's `GALLERY_TYPE_EFFIGY_CHALLENGE_V2`
  kind (official `EffigyChallengeV2Gallery`) on 062's `ActivityDungeon::EffigyV2`: the start reads
  the level's difficulty row (T uses), the dungeon creator as host and the room's skill (a normal
  room's paired with the gallery id, a challenge room's picked); with a skill row the host's team
  gets the overall row's T skill value and the skill's team ability group, again when the host
  enters and off when the host leaves (no T uses left; a leave that empties the room through a
  `despawning` hook, since the room is gone before `LeftScene` runs) or the room stops; the four
  score keys and the info oneof (start time on the highest difficulty only); a `LuaSuccess` stop
  calls 062's `effigy_v2::room_finished` for each gallery player in the room.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5107001 5107
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon effigy2 3 2 3`; start
    the challenge at the worktop of group 240061001. The gate trace shows a
    `ServerGlobalValueChangeNotify` for `SGV_HypostasisChallenge_T_MaxTriggerCount` on the team
    entity and `SceneGalleryInfoNotify` as monsters die; the timer and kill UI run (their 7.2
    fields stay empty until 009 maps `SceneGalleryEffigyChallengeV2Info`), and a win settles the
    room and ticks its finish challenge on the event page.
  - [ ] **In-game:** alone, start a V2 room the same way, then leave the domain mid-fight; in the
    open world the gate trace shows the team entity's ability change without the room skill's
    ability, and the skill's effect no longer triggers.
- `equip.rs`: The `WearEquipReq`, `TakeoffEquipReq` and `AvatarUpgradeReq` handlers: official
  `isCurAvatarOnScene` (`AVATAR_NOT_ON_SCENE`) and `findFormalAvatar` (`CAN_NOT_FIND_AVATAR`),
  then player-core's `equip`, and `upgrade_in_order` (the 3.4 pair when its count is set, then
  each 7.2 `item_param_list` entry, stopping at the first refusal);
  `AvatarEquipChangeNotify` to the world for each avatar whose slot changed, the weapon's entity
  id from world-scene's `OnField`; the upgrade's fight prop maps from player-core's
  `fight_prop_map`.
  - [x] **In-game:** equip a weapon and an artifact from the character screen; both show as worn,
    the weapon appears in the avatar's hand on the field, and the response carries retcode 0.
  - [x] **In-game:** feed Hero's Wit to a level 1 avatar in the character screen; it levels up
    and the books leave the bag.
  - [ ] **In-game:** once 042 sends `AvatarFightPropNotify` before the response, level an avatar
    with exp books; the level-up screen shows the old and new HP, ATK and DEF. The 7.2
    `AvatarUpgradeRsp` has no fight prop maps.
  - [x] **In-game:** after leveling, ascending or equipping, open the attributes page; the stats
    match the new level and the worn equipment.
- `exploration.rs`: Explore points from `ChestOpened`, `Gathered`, temple `GadgetInteracted` and
  items obtained in an owned domain, `GetInvestigationMonsterReq` (with a group's next refresh,
  loaded or saved, and a boss chest's resin with the weekly boss discount), `InvestigationMonsterUpdateNotify` to a tracker on `MonsterDied` and `GroupsReplaced`,
  the `CityActionRequested` executor (official `replaceAmberWindWithNewGadgetId`: in the owner's
  world, each gadget of the old id in a loaded group of the city removed and made again from its
  config), and the `NotifyOfferingGroup`, `GroupRequest` and `BlossomReads`
  (`can_register_groups`, the scene tag read over world-scene's `active_scene_tags`) wiring; the
  blossom feeds (`SceneTagChanged` and `GroupsReplaced` to the owner's camps, world-gadget's
  `BlossomChestOpened` to its claimer's watchers) and the `GrantBlossomBagReward` executor (one
  roll to each player whose current avatar stands within `CONST_VALUE_BLOSSOM_BAG_REWARD_RADIUS`
  of the group, granted with the stack limit);
  with player-quest, `CityLevelChanged` and `AranaraStateChanged` as quest triggers, the
  `SetAranaraCollection` executor and the city, request and Aranara `WorldReads`; the
  `GroupLinkReads` (with feature-activity, the schedule of a record inside its window) and `ActivitySettled`
  unregistering the settled activity's group link bundles; with feature-activity also the
  blossom activity cond read (official `isActivityCondMeet`) and 062's `ActivityCondChanged` to
  the player's own blossoms; `PlayerJoinedWorld` sends the guest
  the host's `WorldAllRoutineTypeNotify`, `WorldOwnerBlossomBriefInfoNotify`,
  `GroupLinkAllNotify` and `DeathZoneInfoNotify`, the owner's first `SceneInitFinished` the first
  three (the 7.2 client drops the marks of bundles it hears before it knows the world's owner),
  and every `SceneInitFinished` the owner's `DeathZoneInfoNotify`; a 1 s player-clock timer per
  player walks the scene's common polygons (official `PlayerPolygonComp::updatePolygon`) and
  sends `PlayerDeathZoneNotify` when the zone stood in changes; `HuntingReads` (the
  game hour from the world clock, the climate from `PlayerWeather`) and the hunting and routine
  feeds from `MonsterDied`, `Gathered`, `ChallengeFinished` and quest gadget `GadgetInteracted`
  (`finishes_clue`). `DropBundleReward` lands a reward the bag refused as official
  `Scene::dropItems` at the current avatar in its scene, else at the hint group's place. With
  feature-activity, the `GroupBundleReads`, the `RegisterGroupBundle` executor and
  `GroupBundleFinished` to the activity kinds and conds.
  - [ ] **In-game:** run `openstate 1406 1`, `give 107010 70`, `tp 1291 300 -1049 3`, `quest
    accept 7014118 --force` and `quest finish 7014118`, then offer to the Frostbearing Tree up to
    level 8 (its `OPEN_ROUTINE`); `relog`; the routine markers show on the Dragonspine map, and
    a second account joining in co-op sees them too.
  - [ ] **In-game:** with the snow mountain routines open, defeat a kill routine's monsters and
    finish a gather routine's gathering; each routine finishes and pays its reward once.
  - [ ] **In-game:** take a bounty and walk into its region; defeating the clue monster, gathering
    the clue or using the clue gadget moves the chase on, a second monster of a clue group does not,
    and the bounty monster's death completes the bounty.
  - [ ] **In-game:** with schedule 5049 open, run `give 101582 1`, register bundle 50490101
    under activity 5049 (see `console/INDEX.md`'s `grouplink`), then `grouplink finish 50490101`;
    a second 101582 lies on the ground at the avatar and the bag still holds one.
  - [ ] **In-game:** with bundle 20160112 registered on the host (see `console/INDEX.md`'s
    `grouplink`), have a second account join the host's world in co-op; the guest's map shows
    the camp mark near `tp 2031 230 -686 3` (scene 3) before the bundle changes.
  - [ ] **In-game:** on a pack with a `Server/ConfigDeathZone.json`, close one of its zones
    through its group's `ChangeDeathZone` on the host, then have a second account join in co-op;
    the guest gets the host's `DeathZoneInfoNotify` with that zone closed on joining and on each
    scene entry.
  - [ ] **In-game:** on a pack without `Server/ConfigDeathZone.json`, log in and walk into a
    Sumeru death zone (zone 330111 around the Marana boss); the client gets
    `PlayerDeathZoneNotify` naming the zone and the first `DeathZoneInfoNotify` lists every
    matched zone closed. Marana's group 133301038 reopens 330111 on its load through its own
    script (`LF_InitLevel`, as official), so a later notify lists that zone open and its death
    field groups switch to logic state 1.
  - [ ] **In-game:** with bundle 20160112 registered (see `console/INDEX.md`'s `grouplink`), run
    `open-shen-cli activity calendar remove activity 2016001`; the camp's map mark near
    `tp 2031 230 -686 3` goes away.
  - [x] **In-game:** open the handbook's Enemies tab; the list shows, and tracking an enemy marks
    it on the map.
  - [ ] **In-game:** defeat an Enemies tab monster whose group refreshes on a timer, walk away
    until the group unloads, then open its Enemies tab entry; the respawn time still shows.
  - [ ] **In-game:** open a common chest in Mondstadt, then the city's reputation page; the
    exploration progress rose.
  - [ ] **In-game:** raise the Mondstadt statue from level 1 to 2 while standing at it; nothing
    around it disappears or flickers, and the server log's debug line for the
    `CityActionRequested` names 0 gadgets of the old id (no 7.2 script places 70220012).
  - [ ] **In-game:** `tp 1589 280 -1510 3` and interact with the temple gadget there (group
    133001328, config 328001, interact 2); Mondstadt's exploration progress rises once, and a
    relog then a second interact adds nothing.
  - [ ] **In-game:** enter dungeon 1003 (the one 7.2 `DungeonMapAreaExcelConfigData` row) and run
    `give 107001 1` inside; after leaving, Mondstadt's exploration progress for area 2 rose.
  - [ ] **In-game:** in the handbook's Enemies tab, track a Hilichurl camp's enemy and kill the
    marked monster; the map marker moves to the next live place of that enemy, or goes away.
  - [ ] **In-game:** kill a tracked world boss, then reopen the handbook's Enemies tab; it shows
    the boss as defeated with its respawn time.
  - [ ] **In-game:** in the handbook's Enemies tab, open a world weekly boss (a group the
    `CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM` row lists); it shows its boss chest's resin
    cost and, while the week's discounted claims last, the discounted cost.
- `facts.rs`: The fact writer for player-core's `WorldFacts` (player count, own world, host,
  scene, dungeon, world mp mode), feature-match's `MatchFacts` (the big world's owner, none in a
  home, the players host first then by uid, in a dungeon) and `FieldAvatars`, rewritten for every
  player on `Spawned`,
  `EnteredScene`, `LeftScene`, `SceneTeamChanged`, `SceneInitFinished`, `PlayerJoinedWorld`,
  `PlayerLeftWorld` and after `set_world_mp_mode`, written only when changed and never removed.
  World-scene's `SceneUnlockFacts` (`scene_unlock_facts`: the unlocked world scenes and each
  scene's forces of player-core's `SceneProgress`), written for the player on `Spawned` (empty
  without `SceneProgress`) and on its `SceneUnlocked`, `SceneLocked` and `ForceChanged`, only when
  changed.
  - [x] **In-game:** on an account where scene 101 is still locked, open the map; its scene
    switch shows world scene 101 locked or does not offer it. `quest accept 7514807 --force`, then
    `quest finish 7514807` (its finish exec is `UNLOCK_PLAYER_WORLD_SCENE` 101); open the map, and
    its scene switch offers world scene 101, whose map opens. Relog; the map still offers it.
  - [ ] **In-game:** as host, have a co-op match succeed and, before any guest arrives, open the
    Paimon menu; the in-world clock keeps running, and changing the world level is refused for
    co-op.
  - [x] **In-game:** alone in your own Serenitea Pot, open the Paimon menu; the in-world clock
    keeps running.
  - [ ] **In-game:** with accounts A and B, host B accepts guest A into B's world; A's party UI
    shows the co-op team (two avatars each), and A's and B's Paimon menus open without pausing
    the in-world clock.
  - [ ] **In-game:** alone in your world, open the Paimon menu and watch the clock in the time
    menu stand still; once a guest has joined, open it again and the clock keeps running; after
    the guest leaves, it stands still again.
  - [ ] **In-game:** as a guest in another player's world, try to change the world level from
    the adventure rank screen; it is refused for co-op.
- `fishing.rs`: With feature-exploration and world-gadget, the fishing requests (official
  `FishingHandler`) over world-gadget's fish pool, each step in official order:
  `EnterFishingReq` (the traveler swapped in to lead, official `changeDefaultAvatar`, the old team
  kept in `AnglerTeams` under the pool it was saved for and restored on that pool's
  `AnglerExited`, or at once by the `Leaving` hook, before the save), `StartFishingReq`, `FishCastRodReq` (the bag's bait, `set_last_rod`,
  `report_shock`), `FishBiteReq` (the bait paid), `FishBattleBeginReq`, `FishBattleEndReq`
  (official `onFishingSucc` and `tryGrantFishReward`: pure `catch_pay` reads the reward row and
  the fish's then the pool's drops, the bag checks follow, the talent bonus falls back to the
  plain reward, `Paid` fills the reply; the compound unlock with feature-craft, the `FishingSucc`
  quest trigger and the watcher reports) and `ExitFishingReq`.
  - [ ] **In-game:** `tp 1850 196 -1271 3`, lead with an avatar other than the traveler and enter
    fishing at the pond (pool 1002); the traveler leads with the rod out, and walking more than
    50 m away ends fishing and gives the old lead back.
  - [ ] **In-game:** as above, enter fishing at pool 1002, then enter a domain; the old lead and
    team are back in the domain.
  - [ ] **In-game:** as above, enter fishing at pool 1002 with another lead than the traveler,
    log out from the in-game menu while fishing and log in; the old lead and team are back.
  - [ ] **In-game:** enter fishing at pool 1002 with another lead than the traveler, switch the
    lead, enter fishing at another pond, then walk more than 50 m from it; the team screen edits
    the preset team again, not a fishing team.
  - [ ] **In-game:** at that pond cast near a fish with a bait it takes, wait for the bite and win
    the QTE; one bait is spent, the fish's reward arrives in the bag and the result screen lists
    it.
- `fungus_fighter.rs`: With world-play and feature-activity, 051's
  `GALLERY_TYPE_FUNGUS_FIGHTING_CAPTURE` kind, whose score update captures the monster its
  `group_id` and `config_id` name for the gallery owner (062's `capture`, official
  `FungusFighterCaptureGallery::updatePlayerScore`).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2017001 2017 <begin>
    <end>`, `<begin>` four days before now and `<end>` a month later (both like
    `2026-11-22T05:00:00Z`), log in, `tp -858 235 3897 3` and walk into region 512004 of group
    133301512 (scene 3); gallery 28025 starts. Startle fungus 512001 until its catch progress
    fills; the server log has no `UpdatePlayerGalleryScore` failure, and after a relog the
    fungus no longer spawns there.
- `gacha.rs`: With feature-gacha, the `AppendGachaRecords` executor (dbgate's `gacha.append`,
  fire and forget with `warn!`), the `IssueAuthkey` executor (sdk's `authkey.issue` for the
  player's account and this region, answered on the world through `on_authkey_issued`) and the
  world init and spawn hook that fetch multi's calendar into the world (`multi/calendar.rs`).
  - [ ] **In-game:** with an operator `GachaBanner` entry open, log out, remove the entry through
    admin and log back in within 20 s (the world still asleep); the wish menu no longer shows it.
  - [x] **In-game:** with a banner open, make a pull, then open the history from the wish menu;
    the page lists the pull instead of the session expired message.
- `hide_and_seek.rs`: With world-play and feature-activity, official `startHideAndSeekByGm`
  (`start_hide_and_seek`: the opening `HIDEANDSEEK` or `ACTIVITY_CLOSE`, the world owner or
  `DRAFT_NOT_IN_MY_WORLD`, a big world scene, the map row, 2 to 4 world players with the lowest
  uid as hunter, else `FAIL`; 062's counter, then 051's `start`), `running_play`, and
  `HideAndSeekEnded` clearing the owner's activity while it holds that play index and no play of
  it runs. Its in-game check is on world-play's index.
- `home.rs`: With world-home and feature-home, 052's arrangement, comfort, level and merchant
  events routed to the owner's player side (here or through the locator), 075's first realm,
  unlocks and friend option into the loaded home world or `RuntimeEnv::home_pending` (the latest
  per `HomeFact`) for `apply_pending` after a restore, the `AddHomeExp` executor (dropped with no
  home loaded), the `FurnitureMakeHelp` offline op handler (the help's own time), and
  world-scene's `WorldSceneListSent` to every player in the owner's loaded home (skipped with none,
  a list older than the last sent dropped), and in the login burst outside a home
  `HomeBasicInfoNotify` (075's snapshot with 052's `owner_shop_info`, a spot it rolls stored by
  075's `on_spot_rolled`) and the current realm's
  `HomeComfortInfoNotify`, between 075's comp info and the rest of its notifies; it registers
  033's `EnterHome` executor (`coop/home_entry.rs`), whose `start_home` runs `apply_pending`,
  and the multi glue's `BlueprintCall` executor (`multi/blueprint.rs`).
  - [ ] **In-game:** with scene 101 locked for both A and B and A's home set to "allow friends
    directly", B visits A's Serenitea Pot while A stays in Teyvat; A runs `quest accept 7514807
    --force` and `quest finish 7514807` (`UNLOCK_PLAYER_WORLD_SCENE` 101); B opens the map in the
    pot and its scene switch now offers world scene 101 (A's list, as official sends it into A's
    home).
  - [ ] **In-game:** enter your realm, place a furnishing and save, note the trust rank and adeptal
    energy on the Tubby menu, leave, then relog in Teyvat (`tp 2683 200 -1642 3`, scene 3,
    Mondstadt); without entering the realm, the client's realm screens show that trust rank, realm
    and adeptal energy, not trust rank 1 with none.
  - [ ] **In-game:** with your realm entered within the last ten minutes, collect the first make of
    a furniture item; the trust rank exp in the Tubby menu rises by the item's exp, and a second
    make adds none.
  - [ ] **In-game:** needs stage 2's `FurnitureMakeHelpReq` sender: a friend helps a running
    craft while the owner is offline; after the owner logs in the craft is sped up once, and the
    craft screen lists the friend's help at the time it was given.
- `home_world.rs`: Home requests run in the home world with the requester's player side:
  `HomeUpdateArrangementInfoReq` (the blocks the 7.2 client leaves out kept as they are, then
  052's `check_update` with the owner's furniture, avatars, suites, open state and granted blocks,
  then `apply` and 052's `HomeMarkPointNotify` to the saver), the owner's default furniture (052's `default_grant` on each entry into a scene
  of the owner's home and for every entered scene on `HomeLevelChanged`, recorded in 075),
  `HomeChangeModuleReq`, `HomePlantSeedReq` (the seeds as
  a cost), `HomeEditCustomFurnitureReq` (052's check, then its repair with the owner's item
  counts), `HomeSceneInitFinishReq` (the owner's reward events, then 052's after-init notifies,
  then 075's `HomeBlueprintInfoNotify`), `HomePreviewBlueprintReq` (075's `blueprint::preview`
  with 052's edit mode, the current realm and its unlocked exterior blocks, and the scene the
  player stands in),
  `HomeLimitedShopGoodsListReq` and `HomeLimitedShopBuyGoodsReq` (watcher
  `HomeLimitedShopBuy` for a buy in another's home); 052's `HomeBasicInfoNotify` and the comfort
  notify on a player's first home scene of the world (the owner's home open state and
  `OwnerFacts` applied first), the basic info alone on each later home scene entry (the 7.2
  client asks for the scene's arrangement on it) and both after a room change. `OwnerFacts`,
  `owner_facts` and `apply_owner_facts`: unlocks, friend option and nickname, and for a home
  without a realm the owner's current realm (else the first) at its trust rank, from the default
  save. After a successful save or realm change, `LayoutSaved` queues behind 052's facts and
  calls 075's `snapshot::on_layout`; the owner's first home scene reports 075's
  `self_home_entered`, and each entry into any home's room, a friend's included, its
  `home_room_entered`; 052's `HomePlantGathered` calls 075's `plant_gathered` for the harvester.
  `HomeUpdateFishFarmingInfoReq`: 052's `fish::check_update`, every pond's fish against the
  owner's item counts (`HOME_FISH_COUNT_NOT_ENOUGH`), then `apply_update` and the fish notify to
  the requester; the 7.2 reply has no command id yet and is dropped.
  `HomeUpdateScenePointFishFarmingInfoReq` (22050): `fish::check_point_update`, every pond's and
  scene point's fish against the owner's items, then `apply_point_update`,
  `HomeScenePointFishFarmingInfoNotify` (2070) and the reply (6433).
  - [x] **In-game:** in your realm, place the Fishpond (373601), save, open it and put in two
    owned fish; the fish stay listed in the pond after leaving and re-entering the realm.
  - [x] **In-game:** with the same pond, try to put in more of one fish than owned; the client
    or the server refuses it and the pond keeps its earlier fish.
  - [ ] **In-game:** in a realm whose exterior is scene 2005 or 2006, fill the scene's own
    fishpond with fish held in a pond as well, more than owned in total; the request is refused
    and the scene pond keeps its earlier fish.
  - [x] **In-game:** in a fresh Floating Abode realm, walk through the main house door; the
    interior's walls, floor and default furniture draw (no starfield) and the gate trace shows
    `HomeGetArrangementInfoReq` for 2202 after the jump; leave through the entrance (doors and
    stairs are still unmapped, see 052) and the exterior keeps its furniture.
  - [x] **In-game:** in your realm, place a companion and save, then change the realm layout
    from the Tubby menu; achievement 81079 (`HOME_AVATAR_IN_COUNT`) completes on the save, and
    the change is answered with the new realm loading.
  - [ ] **In-game:** with A's home set to "allow friends directly", A enters A's realm once and
    leaves, then within ten minutes friend B visits it with A offline; B's client names the
    realm after A's nickname, not a blank owner.
  - [x] **In-game:** in your realm, enter edit mode, place an owned furnishing, save;
    the save succeeds, and placing one more than owned is refused.
  - [x] **In-game:** enter the realm; the trust rank, realm and
    adeptal energy on the realm screen match the server's.
  - [x] **In-game:** in your realm, change the realm layout from the Tubby menu; the
    new realm loads.
  - [ ] **In-game:** visit a friend's home on a Saturday and buy from
    the merchant; the goods arrive and the count drops for the owner too.
  - [ ] **In-game:** enter the realm, sow a field and open the merchant's goods; the loading
    finishes, the Plant page lists the fields, the seeds are taken and the goods list.
- `hunting.rs`: With feature-exploration and world-gadget, the bounty glue: the
  `HuntingAbilityGroup` executor (world-ability's none filter), `NotifyHuntingFinal` as
  `EVENT_HUNTING_FINISH_FINAL` to the loaded final group, `PlayerJoinedWorld` to
  `hunting::on_guest_entered`, `GroupMonstersCleared` and `GroupsReplaced` to the world owner's
  chase, `LeftScene` to `hunting::on_left_scene` and the owner's `EnteredScene` into their own
  main scene to `hunting::on_entered_main_scene`.
  - [ ] **In-game:** take a Mondstadt bounty whose row has an `abilityGroup` (10001 has
    `AbilityGroup_Reputation_Hunting_BowVulnerable`); the current avatar gains that group's ability
    (`ReputationAbility_Hunting_BowVulnerable`) and loses it once the reward is claimed.
  - [ ] **In-game:** blocked as above. Take the Inazuma bounty 33009 and defeat it in final group
    133212187 (`tp -3517 202 -2790 3`); the group's `IS_BOSS_DEAD` turns 1 and its suite 6
    entities disappear.
  - [ ] **In-game:** blocked as above. In co-op, the host takes such a bounty and walks into its
    region; a guest already there and one joining afterwards both gain the group's ability, and
    both lose it when the bounty is defeated.
- `intents.rs`: Intent executors: `SubmitAudit` (deferred `POST` off the world task, tracked by
  `RuntimeEnv::audits`), `RequestSave` (save's `request_save`), `TransferPlayer` (`map_dest`,
  `map_reason`, then world-scene's `begin_transfer`), and on an avatar by guid world-combat's
  `heal`, `add_energy`, `revive` and `add_avatar_buff` for `HealAvatar`, `AddAvatarEnergy`,
  `ReviveAvatar` and `AddServerBuff`; player-core's `check_cost` and `pay` for
  `UseItemFromAbility` (at most the held count, `ACTION_REASON_ABILITY`); `DelServerBuff` has
  none yet.
  - [ ] **In-game:** in the quest that grants `Avatar_PlayerBoy_FindCatThrow`, throw holding item
    100084; one 100084 leaves the bag. Throw again holding none; the throw plays, nothing is taken.
- `interact.rs`: The `GadgetInteractReq` handler: world-gadget's `plan` and `record_distance`,
  player-core's `check_cost` (all a `Start` does, as official `interactCheck`), the reward rolled with `drop::roll` at the player's level, a chest
  roll split and landed by world-gadget's `split_drops`, then `check_loose` for a chest or
  `check_grant` for a gather point, a caught env animal (monster or gadget) or a picked trifle,
  under `OPEN_CHEST`, `GATHER`, `MONSTER_ENV_ANIMAL`, `GADGET_ENV_ANIMAL` or the trifle's own
  reason; only then `pay`, `grant` of the bag lines (a chest's one by one through
  `grant_with_stack_limit`, as official `Scene::dropItem`) with a `DropHintNotify` each (chests and
  pickups), player-core's `flush_item_notifies` (so the item notifies go out before the gadget's
  packets, as official), the chest's world drops, and world-gadget's `apply`, items first. An
  auto-pick chest grants its whole roll instead when `check_grant` passes, with no drops and no
  hint. A failed roll answers `FAIL`, and a drop that can reach an item `classify` refuses answers
  `GADGET_INTERACT_COND_NOT_MEET`, unless it is a `useOnGain` material or coin 131 or 145 landing
  on the ground, which opens the chest and waits there. A picked `useOnGain` material is used,
  not granted: an energy particle or orb goes to world-combat's `use_energy_item`. A reward statue
  takes world-dungeon's statue path first (`OPEN_STATUE`): world-gadget's `interact::reachable`
  (`ENTITY_NOT_EXIST` unseen, `DISTANCE_LONG` too far, either with interact type `NONE`),
  `statue::plan`, `check_cost` (Primogems at player-core's `resin::purchase_price`), the
  statue's drop rolled once (three times for a stand-in resin), `FAIL` on an empty roll,
  `check_loose`, then `pay` (a Primogem claim counted as the day's resin purchase), `grant` under
  `DUNGEON_STATUE_DROP`, `GadgetAutoPickDropInfoNotify` with what was granted (official's statue
  drop reason shows it) and `statue::apply`; a `Start` op only checks.
  A blossom chest takes world-gadget's `blossom_chest` path the same way (`OPEN_CHEST`):
  `reachable`, `blossom_chest::check`, open state 45 set if closed (official `interactCheck`),
  `blossom_chest::plan`, `check_cost` (any item refusal `RESIN_NOT_ENOUGH`, as official;
  Primogems as the statue's), the drop rolled once (three times for a stand-in resin), `FAIL` on an empty roll, `check_loose`,
  then `pay`, `grant` under `OPEN_BLOSSOM_CHEST` and `blossom_chest::apply`; a disabled one answers
  `GADGET_NOT_INTERACTIVE`. A boss chest outside dungeons takes world-gadget's `boss_chest` path
  (`OPEN_CHEST`): `reachable`, `boss_chest::check`, the week's takes from player-core at or above
  the script's `take_num` `BOSS_CHEST_WEEK_NUM_LIMIT`, open state 45, original resin only (the
  script's `resin`, halved by the weekly boss discount on a listed world boss), `check_cost`
  (`RESIN_NOT_ENOUGH`), then the drop at the boss's level, `FAIL` on an empty roll, `check_loose`,
  the take counted, `pay`, `grant` under `OPEN_WORLD_BOSS_CHEST`, the discount counted and
  `boss_chest::apply`. Its appear carries each qualified player's weekly discount in the scene. A
  general reward gadget takes world-gadget's `reward` path
  (`GENERAL_REWARD`): `reachable`, `reward::plan`, `check_cost` (any refusal
  `RESIN_NOT_ENOUGH`), then under `TAKE_GENERAL_REWARD` the reward id's items through
  `check_grant` and `grant`, or the `drop_id` rolls to the bag when auto-picked and they fit,
  else dropped at the gadget like a chest's, and each `drop_map` drop dropped there; then `pay`
  and `reward::apply`.
  - [ ] **In-game:** with a full team, pick up an energy particle a monster dropped; the on-field
    avatar's burst bar rises more than the off-field ones, and the particle is not in the bag.
  - [ ] **In-game:** on the 7.2.0 pack (drop and reliquary weight overlays seeded), open a
    common chest whose script names `chest_drop_id = 1002000` (Mora only in the AstaPS-Resource
    seed); it opens and the Mora falls beside it, and picking it adds it to the bag. A Mondstadt
    common chest that names only a `drop_tag` opens too, its artifacts included. A chest on
    `chest_drop_id = 1000100`, an empty row in the seed, opens with nothing, as official.
  - [ ] **In-game:** open the `autopick = true` chest at scene 3 group 133003032 config 4212
    (gadget 70211131); its loot goes straight to the bag with nothing on the ground. Fill the
    material bag to its kind limit less one and open another auto-pick chest whose loot holds
    two new materials; the full-bag notice shows and the loot falls around it instead.
  - [ ] **In-game:** with the material bag at its kind limit (lower `[game.player.bag]`), open a
    chest that drops a material you do not hold; the full-bag notice shows, the chest stays
    closed, and it opens once a material kind is freed.
  - [ ] **In-game:** pick a Windwheel Aster; it disappears and one Windwheel Aster is in the bag.
    Return after `respawn_after`; it is back.
  - [ ] **In-game:** clear a domain and claim its reward tree; the reward panel lists what reached
    the bag, with Exit and Continue challenge, and leaving warns of no unclaimed rewards.
  - [ ] **In-game:** defeat Andrius (scene 3, group 133002259) with at least 60 Original Resin;
    his chest's dialog shows the weekly discount (30 resin, discounts left), claiming takes 30
    resin and grants once, and a second claim after his next defeat that week is refused with the
    weekly limit message, charging nothing.
  - [ ] **In-game:** with less than 40 Original Resin, touch the Electro Hypostasis's chest (scene
    3, group 133001313); the resin shortage message shows and the chest stays.
- `item.rs`: The `WeaponUpgradeReq`, `CalcWeaponUpgradeReturnItemsReq`, `WeaponPromoteReq`,
  `WeaponAwakenReq`, `ReliquaryUpgradeReq`, `SetEquipLockStateReq` and `UseItemReq` handlers:
  official `isCurAvatarOnScene` (`AVATAR_NOT_ON_SCENE`), then player-core's handler, `set_lock`, or
  `check_use` on the `UseTargets` built from the field, `Life` and `satiation_full`, then
  `consume` with each `ItemEffect` applied through world-combat: `add_energy` (reason
  `ENERGY_BALL`, the item id), `change_stamina`, `heal` (reason `AddItem`) on the living targets,
  `revive` (reason `AddRevive`, `ReviveHp::Kept`), `add_team_buff`, `add_avatar_buff` and
  `add_satiation`.
  - [ ] **In-game:** with a Pyro avatar on the field and an empty burst, eat a Pyro energy dish
    (102001); the Pyro avatar's burst gauge rises and the off-field avatars get less or none.
  - [x] **In-game:** standing in the open world, level a weapon and an artifact from the bag; both
    level up, so the on-scene check lets a player on the field through.
  - [ ] **In-game:** on the quest that hands out 100145, use it from the bag; it leaves the bag
    and the response carries retcode 0 (its heal is 0 HP).
  - [x] **In-game:** revive a fallen avatar with Teyvat Fried Egg.
  - [x] **In-game:** let an avatar fall (godmode off @<uid>, spawn monster 21010101 1 60 @<uid>,
    killall @<uid> once it falls), eat a Teyvat Fried Egg on it from the bag; its HP reads
    exactly 100.
- `luminance.rs`: With world-play and feature-activity, a `GallerySettled` carrying 051's
  luminance stone settle goes to 062's `final_gallery_settled` for its player (a client quit as
  official `GALLERY_STOP_CLIENT_INTERRUPT`, home when the world's owner is that player).
  - [ ] **In-game:** with activity 5079 at its final stage, finish final gallery 19001 by time
    up in your own world with 2000 points or more; the event page shows the best score and the
    2000 point watcher (1507905) completes, and a lower score later keeps the best.
- `mist_trial.rs`: With world-play and feature-activity, 051's `GALLERY_TYPE_MIST_TRIAL` kind
  whose `on_start` is official `MistTrialGallery::onStart`: the owner's opening mist trial level
  row (062's `opening_schedule` and `level`) for the gallery's dungeon, its
  `serverGlobalValueKey` set to 1 on the owner's team entity in that scene; nothing without the
  owner, off a dungeon, or without the activity, the row or the team entity. Joining a scene
  whose context is 062's `MistTrial` lends its picks (official `checkGrantDungeonAvatars`: reason
  4 trial avatars and `MIST_TRIAL_ACTIVITY` mirrors as the scene team, all taken back when one
  fails), leaving any scene recalls them, and a settled mist trial gallery of the dungeon's
  creator goes to 062's `gallery_settled` with the lent team, the strongest blow and the avatar
  that dealt it, a success being `LuaSuccess`. The first joining enables world-combat's mist
  trial stats with the level's `statisticsIdList`; `MistTrialStatRaised` of a player in the scene
  reports 062's `DUNGEON_MIST_TRIAL_STAT`; `WatchedReaction`, `GadgetStateChanged` and
  `ChallengeFinished` feed the counts; `DungeonSettled` settles them and calls 062's
  `dungeon_settled` per settled player.
  - [x] **In-game:** with the calendar below, start level 14 from its domain entrance with two
    trial characters and one of your own; dungeon 8301 loads with exactly those three, the own one
    at its own level and gear.
  - [x] **In-game:** leave that dungeon; your own team is back and the lent trial characters and
    the copy are gone from the character list.
  - [ ] **In-game:** clear level 14's challenge; the result screen shows the clear time and team,
    and the event page then shows the level's first clear with that team.
  - [x] **In-game:** run
    `open-shen-cli activity calendar set activity 5114001 5114 2026-11-01T00:00:00Z
    2027-01-01T00:00:00Z`, then enter mist trial dungeon 8301 (scene 47201); when gallery 31001
    starts, the gate trace shows a `ServerGlobalValueChangeNotify` for `SGV_ABILITY_Mist_Level`
    with value 1 on the team entity, before any floor level rise.
  - [ ] **In-game:** clear level 14 with a Melt and a burst landed; the level's reaction and burst
    lines on the event page's challenge list count them, and the result screen and event page
    show the avatar of the biggest hit.
  - [ ] **In-game:** fail level 14 once, then clear it; a challenge line asking for a clear with
    a stat under a bound completes only when the clear meets it.
- `mod.rs`: `PLUGIN` (`game-seam`), registered last by `GameBuilder`.
- `monster_drop.rs`: The `MonsterDied` subscriber, official `Monster::dropDie`: per drop owner,
  the script `drop_id` (else its `drop_tag` row from `Server/MonsterDropTag` at the monster's
  level, rolled `dropCount` times) then the excel `kill_drop_id`, each rolled with `drop::roll` at
  the owner's level, split, refused whole by a failed `check_loose`, bag lines granted under
  `MONSTER_DIE` with `flush_item_notifies`, the rest landed by `spawn_world_drops` around the
  monster. The `MonsterHpDropped` subscriber, official `dropChangeHp`: the same per owner, under
  `MONSTER_CHANGE_HP`. The `GadgetDied` subscriber, official `Gadget::dropDie`: the script
  `drop_id` once at each owner's level under `GADGET_DIE`, the same way. The `SubfieldDropped`
  subscriber, official `subfieldDropItem`: the subfield's drop once per owner under
  `SUBFIELD_DROP`, the same way. `drop_for` returns the roll, which `tree.rs` reads.
  - [ ] **In-game:** kill a group hilichurl whose script gives only a `drop_tag` (most camps in
    Mondstadt); it drops Mora and masks.
  - [ ] **In-game:** kill a hilichurl in combat; its drops (Mora, masks, energy particles) fall
    around where it died, picking the Mora and masks adds them to the bag, and picking the
    particles fills the burst bars.
  - [ ] **In-game:** in co-op, host and guest both hit a hilichurl until it dies; each player sees
    only their own drops.
- `pathfinding.rs`: The `PathfindingEnterSceneReq` and `ToTheMoonEnterSceneReq` handlers, both
  answering `SUCC` with no nav data loaded, and `QueryPathReq` and `ToTheMoonQueryPathReq`,
  answered, once official's type and destination checks pass, with a straight line from the
  source to the first destination (`079#scene-nav-data`); the 7.2 `ToTheMoonQueryPathReq`
  option `FIRST_CAN_GO` goes to the first of `destination_pos_list`.
  - [ ] **In-game:** log in, then teleport to a waypoint in another scene; on each scene entry the
    gate trace shows `PathfindingEnterSceneRsp` on 2340 and `ToTheMoonEnterSceneRsp` on 6179
    answering the `PathfindingEnterSceneReq` on 2375 and `ToTheMoonEnterSceneReq` on 6191, with
    matching client seq.
  - [ ] **In-game:** on quest 35106, press V; the quest navigation shows, and any `QueryPathReq`
    on 2302 in the gate trace is answered by `QueryPathRsp` on 2377 with its `query_id`.
  - [ ] **In-game:** after entering a scene, pull a group of monsters; they still chase the avatar
    and path around obstacles as before, and every `QueryPathReq` on 2302 in the gate trace is
    answered by `QueryPathRsp` on 2377.
  - [ ] **In-game:** pull a flying or swimming monster; while it chases, the gate trace shows each
    `ToTheMoonQueryPathReq` on 6111 answered by `ToTheMoonQueryPathRsp` on 6156 with the same
    `query_id`, one with option 2 (`FIRST_CAN_GO`) included if the client sends any.
- `quest.rs`: Quest routes when player-quest is registered: `WorldReads` (location, the owner's
  level tags in the player's scene, a group gadget's state, the game clock, the scene whose
  scripts hold a group (`group_scene`, shared with the exploration seam), the position its
  scene block lists for a group, the current avatar on scene, a group in reach, the current dungeon, a
  scene dummy point's position, the gadget id of the vehicle ridden), `EnteredScene` (a dungeon scene's also as `EnterDungeon`; the
  owner's own home world scene as `Entered::MyHomeWorld`),
  `DungeonSettled` (`FinishDungeon` or `FailDungeon` per player), `SkillSucceeded` (not the
  caster's normal attack) and `AvatarSkillStarted` (the owner) as `Skill`,
  `LeftQuestSceneRange`, `GroupTriggerFired` (the avatar's player, its
  `TriggerExcelConfigData` id), `MonsterDied` (`KillMonster`
  to the killer, `MonsterDie` to the owner), `GadgetDied` (`GadgetDestroyed` to the owner),
  `GadgetInteracted` of a quest gadget (`InteractGadget` to its user), `VehicleEntered`
  (`EnterVehicle` to the rider), `GadgetStateChanged`, `GroupMonstersCleared`,
  `LevelTagChanged`, `GameHourPassed` and `GameTimeChanged` (the owner), and with world-play
  `SealBattleEnded` (`SealBattle` to the battle's starter) as `QuestTrigger`s; with feature-gcg,
  `register_gcg` routes `GcgExpOverflowed` as `GcgExpOverflow` and installs the
  `gcg_exp_overflow` read;
  `MonsterDied`, `GadgetDied`, `ChestOpened` and a successful `ChallengeFinished` as daily task
  events to the owner, `ChestOpened` as encounter points to the opener, the scene range intents
  to world-scene, and `raise` for the other seam files.
  - [ ] **In-game:** accept a quest that asks to enter a region and walk into it; the objective
    ticks and the next step starts.
  - [ ] **In-game:** on a quest step that asks to teleport, teleport from the map to any waypoint;
    the step finishes.
- `quest_entity.rs`: The `QuestCreateEntityReq`, `QuestDestroyEntityReq` and `QuestDestroyNpcReq`
  handlers, official `createEntityFromClient` and `destroyEntityFromClient`: an NPC becomes the
  player's quest NPC for its parent (`QuestNpc`); a monster, gadget or item must be listed under
  the quest in the parent's `Q<main>ShareConfig.lua` and the parent running, a chest gadget
  opening into the request's `chest_drop_id`, an item landing as one owner-only `QUEST_ITEM`
  trifle that never expires; a room scene places the entity in the request's room; every created entity (`QuestEntity`) leaves when its creator
  disconnects (`save::hold` calls `destroy_created`) or leaves the world. A destroy NPC request removes only a quest NPC of that id and
  parent, else answers `FAIL`.
  - [x] **In-game:** type `quest accept 1100801 --force @<uid>`, then `quest finish 1100801 @<uid>`
    and the same for 1100802, 1100803, 1100804, 1100805, 1100816, 1100812, 1100806, 1100813,
    1100815, 1100808, 1100814, 1100807, 1100809 and 1100810, in that order; then
    `tp -529 249 442 3 @<uid>`. Madame Ping (2093), created by the quest's `QuestCreateEntityReq`
    at `Q1100812Ping`, stands there, offers the 1100811 talk, and finishing it grants the
    Serenitea Pot.
  - [x] **In-game:** on main quest 355, reach step 35504 "Investigate what Paimon has found";
    Dvalin's tear appears where Paimon points, and picking it up puts it in the bag and advances
    the quest to the next step.
  - [x] **In-game:** on 35504, leave Dvalin's tear lying for over 10 minutes, then walk back to
    it; it is still there and picking it up advances the quest.
  - [x] **In-game:** on 35504 with the tear lying, drop the connection and log in again within
    two minutes; exactly one tear stands where Paimon points.
  - [ ] **In-game:** start Prologue Act I's 352 and 353 after 351 (the client sends
    `QuestDestroyNpcReq` for Paimon, 1005, at each start); the gate log shows
    `QuestDestroyNpcRsp` answered with retcode -1 and the server removes no NPC.
  - [ ] **In-game:** during 35101, only one Paimon is visible, and the quest marker shows over her
    when she stops.
  - [ ] **In-game:** in quest 379, reach step 37902 in scene 1009; the Holy Lyre (70300200) the
    client creates stays next to the avatar with no `SceneEntityDisappearNotify` for it, and the
    lyre repair page of step 37903 advances.
  - [ ] **In-game:** in quest 380, reach step 38003 by the statue (scene 3 near x 2353, z -1732);
    the chest (70211021) spawns there, opening it puts Dvalin's tear (100158) in the bag, and
    38003 finishes.
- `quest_exec.rs`: Executors of player-quest's exec intents, each in the player's own world only:
  group suite refresh and `EVENT_QUEST_START` or `EVENT_QUEST_FINISH` to a group, loaded if missing
  as official `Scene::findGroup` (a dungeon the player is in counts too), scene and level tags,
  weather areas opened and closed on their row's world or room scene, the weather and clock locks,
  and the forward-only game time set, and the daily task groups registered and unregistered through
  world-group's dynamic groups with the intent's revise level, the current avatar's energy filled to
  its max, the element change (world-combat's `zero_energy`, then player-core's `change_element`),
  the field avatars revived at the hurt revive percent and refilled by `ReviveTeam` in whatever
  world the player is in, and the talk exec's transfer to a scene point under `TALK_EXEC_TRANSFER`;
  `reaches_group` and `own_world` give the talk execs the same lookups. `RefreshGroupMonster` alone
  looks in the player's current scene, whoever owns it, loading the group (world-group's
  `refresh_all_monsters`). Quest dynamic groups register with their revise level, a
  `REGISTER_DYNAMIC_GROUP` one then refreshing the group, loaded if missing, to its init suite,
  unregister now or once out of range, and a world quest flow group, loaded if missing, takes its
  forced flow suite. The owner's login, not a relogin, queues world-group's
  `clear_unregistered_dynamic_saves` behind the registrations its quest rollbacks pushed.
  - [ ] **In-game:** on a day whose commissions include a monster commission, travel to its
    marker; its monsters spawn there, and defeating them ticks the commission.
  - [ ] **In-game:** on a quest step whose start refreshes a group suite, accept it; the suite's
    gadgets or monsters appear around the step's marker.
  - [ ] **In-game:** finish a quest step whose script waits on `EVENT_QUEST_FINISH`; the group's
    next stage plays.
  - [ ] **In-game:** on a quest step that sets the time of day, reach it; the sky changes to the
    set hour and the clock in the time menu shows it.
  - [ ] **In-game:** finish sub quest 200931 while standing in scene 3 near x -3579, z -2712; its
    finish exec opens weather area 3137 and rain starts there without a reload.
  - [ ] **In-game:** `quest clear 354`, play to 35404 at `tp 2291 213 -1124 3`; the airborne
    slime target spawns and killing it advances 35404.
  - [ ] **In-game:** `quest clear 360` far from Q360qq1, then `tp 2193 216 -1129 3`; the
    hilichurl at 2187,-1149 is there and killing it finishes 36001.
  - [ ] **In-game:** in Act III's 388, finish step 38801 (its plot after the 1062 trigger); the
    three monsters of group 133004015 (scene 3, near x 2318, z -71) appear, which its empty suite
    never spawned.
- `quest_transmit.rs`: The `QuestTransmitReq` handler (official `onQuestTransmitReq`): the quest
  row's parent must be running, the point is `quest_data[quest].transmit_points` of the parent's
  `Q<main>ShareConfig.lua` by `point_id`, and its `pos` dummy point of `scene_id` is the
  destination of a `ClientTransmit` transfer, out of a dungeon too; a point in the other world
  kind, in a dungeon scene the player is not in, or any refusal answers `FAIL`, a refused
  transfer its own retcode.
  - [x] **In-game:** with quest 35722 running (`quest clear 357 @<uid>`, then
    `quest accept 35721 @<uid>` if it did not come back, then enter Stormterror's domain, dungeon
    2004, from the entrance by the Mondstadt fountain), win the Stormterror fight by left-clicking
    wind blades at Dvalin until it leaves; the client sends `QuestTransmitReq` for 35722 point 1,
    gets `QuestTransmitRsp` retcode 0, loads into Mondstadt at `Q35707Player` (2308, 250, -764 in
    scene 3) instead of hanging in the sky, and quest 35725 finishes.
- `revive.rs`: The `AvatarDieAnimationEndReq` handler (world-combat's `after_die_animation`, then
  player-core's `replace_current` to the first living field avatar in slot order, or for a dead
  team outside a dungeon `TEAM_DEAD` to the quests, then the team
  revive or `WorldPlayerDieNotify` with the murderer's monster or gadget id, and in a
  multiplayer world `rebornTeam` 5 s later (`PendingMpRevive`, cancelled by a revive request),
  as the 7.2 co-op down screen has no revive button; in a dungeon,
  world-dungeon's `revive_by_slip` for a team with HP left, else `on_all_dead` with the last
  death and the murderer's entity id), the
  `WorldPlayerReviveReq` handler (official `rebornTeam`: world-scene's `revive_destination` over
  the world owner's unlocked points from player-core's `is_point_unlocked`, then a `Revival`
  transfer), world-combat's `ReviveHooks::set_current` (the entry revive's swap, through
  `replace_current`), world-combat's `KillHooks::monster_is_boss` (a `MONSTER_BOSS` monster
  does not drown), and the `TransferFinished` route starting the die invincibility after an
  all-dead entry.
  - [ ] **In-game:** let the whole team die to a hilichurl; the death screen names the hilichurl,
    and pressing revive loads the team at the nearest unlocked waypoint, or at the born point when
    none is unlocked, with no error.
  - [ ] **In-game:** in co-op, let the guest's whole team die to monsters; the guest's "Down"
    screen shows, and about 5 s later the guest loads at the nearest waypoint the host unlocked
    with every avatar standing. Repeat with the host's team.
  - [ ] **In-game:** after a whole-team revive, stand in a hilichurl camp; for about five seconds
    after the loading screen no hit lowers HP.
  - [ ] **In-game:** with a two-avatar team, let the current avatar die; once its die animation
    ends, the other avatar is switched in on the same spot.
  - [ ] **In-game:** unlock a waypoint, then let the whole team die to a hilichurl near it and
    press revive; the loading screen clears on that waypoint, not the born point.
  - [ ] **In-game:** once drowning kills the whole team, unlock a waypoint, bring every avatar to
    a tenth of its max HP or less and drown the team near it; the team revives at that waypoint.
  - [x] **In-game:** let the whole team die in the open world and press revive; you stand at the
    statue alive, the party portraits are in colour, and you can move and attack.
- `routes.rs`: Event routes: `SpeedKick` and `WorldFullKick` to a kick with no reconnect hold,
  `PauseChanged` to world-scene's `set_paused`, `StaminaLimitChanged` to world-combat's
  `set_limit`, and with world-gadget co-op's `PlayerJoinedWorld` and `PlayerLeftWorld` to its
  `rescale_monsters`.
  - [ ] **In-game:** with `[game.world.speed_check] kick = true`, walk, sprint, swim and glide for
    two minutes; the session stays open.
  - [ ] **In-game:** with `[game.world.speed_check] kick = true`, move the avatar far faster than
    it can run (set its position a long way ahead every frame); the client shows the disconnect
    prompt.
  - [x] **In-game:** once 054's `PlayerSetPauseReq` is handled (nothing emits `PauseChanged`
    before that), alone in your world, open the Paimon menu and wait one in-game hour's worth of
    seconds; the clock in the time menu has not moved.
- `scene.rs`: The `UnlockTransPointReq` handler (official `onUnlockTransPointReq`: own world only,
  player-core's `check_client_unlock`, world-scene's reach answered as `DISTANCE_LONG`, then
  `unlock_point` and `announce_point_unlock`), `SceneTransToPointReq` (point 0 the born spot,
  another scene only a world or a room, the world owner's unlocks, `begin_transfer` with
  `TransPoint`, then `ANY_MANUAL_TRANSPORT` to the quests; refused in a dungeon), `PersonalSceneJumpReq` (without open hours), the
  `GetScenePointReq` and `GetSceneAreaReq` lists of `belong_uid` (with feature-exploration, the
  city levels too), `GetMapAreaReq` from
  player-core's `map_areas` of the world owner, and player-core's `notify_all_marks` on each
  `SceneInitFinished` (official `playerEnterScene`, login and same-scene teleports included);
  `map_dest` and `map_reason` from player-core's transfer types to world-scene's. With
  world-gadget, `CreateVehicleReq` (official `onCreateVehicleReq`: the point unlocked on the world
  owner's record, else `VEHICLE_POINT_NOT_UNLOCK`, then the point's config and world-gadget's
  `create_player_vehicle`; no distance or cooldown check, their const slots are unrecovered).
  - [ ] **In-game:** at the Waverider waypoint 1003 (`tp 4887 440 4703 3`) before unlocking it,
    summon a Waverider; the client shows the not-unlocked refusal. Unlock it and summon again; the
    boat appears.
  - [x] **In-game:** add a custom map pin, relog, then open the map; the pin is still there
    without adding it again, and it still shows after teleporting into a domain and back out.
  - [x] **In-game:** add a custom map pin, then teleport to a waypoint in the same scene; the pin
    still shows on the map afterwards.
  - [x] **In-game:** walk to a locked waypoint near Mondstadt and activate it; it unlocks, then
    teleport to it from the map; the loading screen clears on the waypoint. Ordinary waypoints
    only: nothing unlocks a Statue of The Seven yet.
  - [ ] **In-game:** open the map and try a waypoint never activated; the client shows it as
    locked and nothing moves.
  - [x] **In-game:** log in, open the map and the waypoint list; both open without hanging, and
    waypoints unlocked before the relog still show unlocked.
  - [ ] **In-game:** in co-op, the guest opens the map; it shows the host's unlocked waypoints, and
    the guest can teleport to one of them.
  - [ ] **In-game:** open the map on a fresh account; it opens without hanging and the map areas
    the data marks `MistOpen` show uncovered.
- `shop.rs`: With feature-shop, the calendar fetch in each new world and on each spawn, so
  battle pass seasons open; left to gacha's glue when feature-gacha is built in, as one fetch
  serves both.
- `tavern.rs`: With feature-gcg, world-group and world-dungeon, the card game tavern: an
  `EnteredScene` into `CONST_VALUE_GCG_TAVERN_SCENE_ID` hands feature-gcg's
  `scene::on_enter_tavern` the scene's player count, whether the player last left the duel
  dungeon (`DungeonLeft`) and whether the owner is in it; 3309 opening with someone in the
  owner's tavern reseats it; `RefreshTavernCats` fires `EVENT_GCG_TAVERN_SCENE_REFRESH` on the
  loaded tavern group, `BroadcastTavernNpcs` sends to everyone in the owner's tavern scene. Any
  `EnteredScene` outside dungeon 2162 calls `duel::brief_running_duel` (official
  `onPostEnterSceneEvent`).
  - [ ] **In-game:** with 3309 open, enter the tavern alone twice, 15 s apart; after each
    reseat the cats of group 201076002 stand where the new seating's `catSuiteIndex` suite puts
    them.
  - [ ] **In-game:** in co-op, the guest enters the host's tavern while the host is in it; both
    see the same seats and nobody moves.
- `team.rs`: The `SetUpAvatarTeamReq`, `ChooseCurAvatarTeamReq`, `ChangeAvatarReq`,
  `AddBackupAvatarTeamReq` and `DelBackupAvatarTeamReq` handlers: official
  `checkIsInSafeStateForChangeTeam` (dungeon, transfer, quest lock team, current avatar alive, a
  scene row listing specified avatars), then player-core's team requests, with avatar life from
  world-combat. Player-core's `specified::enter_scene` is world-scene's `joining` hook, and
  `may_enter_scene` its `may_enter` hook: any transfer into a scene whose row lists specified
  avatars, none of them owned, fails with `FAIL` (official `beginEnterScene`).
  `ChangeMpTeamAvatarReq` goes to player-core's `set_mp_team` with world-scene's
  `allowed_avatars` share of `field_players_counting` (a loading guest counts itself). `ChangeAvatarReq` first needs the avatar
  on the field (official `isMyAvatarInSceneTeam`, so only the co-op share, trial avatars
  included). `ChangeTeamNameReq` goes straight to player-core's `rename`.
  - [ ] **In-game:** with two avatars owned, open the party setup screen, put both in team one
    and confirm; both join the field and the chosen one leads.
  - [x] **In-game:** switch a party member with the number keys; the avatar on the field changes,
    and a second press within a second is refused.
  - [x] **In-game:** set up team two, then pick it on the party setup screen; its first avatar
    takes the field, and the choice survives a relog.
  - [x] **In-game:** add a backup team from the party setup screen, then delete it; the screen
    shows it appear and go.
  - [ ] **In-game:** in co-op with a guest, as the host with four avatars in the team, press
    the number key of an avatar outside your two on the field; nothing switches.
  - [x] **In-game:** rename a team on the party setup screen; the new name shows there, also
    after a relog, and a name of seventeen characters is refused.
  - [ ] **In-game:** reach a quest step that locks the team (11102 step 1110204); the party
    setup screen refuses a change with the quest lock message until the quest unlocks it.
  - [ ] **In-game:** in co-op, change your co-op team from the party screen; your share of the
    field shows the picked avatars led by the picked lead.
  - [x] **In-game:** with a full team, `tp -4.25 -0.3 46.14 1005` (scene 1008's jump point into
    room scene 1005); the party shows only the traveler, and picking another team on the party
    setup screen is refused (159) with the field unchanged.
  - [x] **In-game:** on an account with the traveler, `tp -4.25 -0.3 46.14 1005`; the room
    loads and only the traveler fields (the `may_enter` hook lets an owner of a listed avatar in).
  - [x] **In-game:** without avatars 10000134 and 10000135, `tp 0 0 0 51334`; the console reports
    the teleport refused and the player stays where they were.
- `tower.rs`: With feature-tower and world-dungeon, `TowerEnterLevelReq` (official
  `enterTowerLevelDungeon`: 070's checks, then 050's entry from 070's `EnterTowerLevel`, whose
  refusal retcode the Rsp carries; 050's `TowerLevelPlan` takes star conditions from the level
  row, buff ids to their `TowerBuffExcelConfigData` buffs, the request's point from the spire and
  none from a level, and the chosen teams; the first chosen team through player-core's quest team
  lock unless a quest lock is held), 050's `TowerTeamSetUp` locking the next team the same way
  then 050's `field_team`, or `keep_team` when the team was not locked or is already fielded,
  and the skill ban after it (world-ability's `set_allow_use_skill`), the `SelectTowerBuff` (lasting unless the buff row is immediate) and
  `SurrenderTowerLevel` executors, `TowerEnterFailed` to
  070's `on_enter_failed` (the team stays locked for a level still live), the unlock on
  `DungeonLeft`, and `settle_detail`: 070's `TowerSettle` from
  `DungeonSettled` and 050's `tower::outcome` with the team's values read at settle, the hurt
  marks and `level_fight` (the dungeon statistic with damage taken truncated per avatar), its
  `TowerLevelEndNotify` in `DungeonSettleNotify.tower_level_end_notify`. Mirror avatars as
  state: an entry keeps the real HP and energy in 070's `OverworldAvatars` and puts the run's
  level start values on (revive or death at 0.01 HP); `DungeonLeft`, `PlayerPhase::Leaving` and
  any arrival outside a tower level put the kept values back. In-game checks are on
  world-dungeon's and feature-tower's indexes.
  - [ ] **In-game:** pick two teams for floor 9 and enter chamber 1; the first team is on the
    field, and quitting the Abyss gives back the normal party.
  - [x] **In-game:** press enter on a chamber twice in quick succession; the chamber loads once,
    and finishing it still records its stars and opens the next chamber.
- `tree.rs`: With world-gadget, `HitTreeNotify` (official `PlayerSceneComp::hitTree`): a valid
  tree type in a big world scene, player-core's `scene_progress::hit` with the hit tree consts,
  then the type's `TreeDropExcelConfigData` drop rolled once by `monster_drop.rs` at `drop_pos`
  under `HIT_TREE_DROP`; landed items add the type to `ObtainedWoodTypes` and, with
  feature-home, report `watchers::wood_obtained` with the `MATERIAL_WOOD` count.
  - [x] **In-game:** attack a birch or pine tree near Mondstadt in the open world; one wood log
    drops at the tree and goes to the bag, and a second hit within half a second drops nothing.
- `txn.rs`: `transact` (a check that may send only its refusal notify, then an apply that
  cannot fail) and `Rejected`; only `home_world.rs` uses it yet.
- `watcher.rs`: Routes into player-watcher's `feed`, and world-gadget's `WatcherProgressAdded`
  into `add_raw` (one step): a finished quest or parent quest, a monster
  death for its killer (`MonsterKilled`), world-gadget's `BossKilledByHate` for each uid on it
  (with `MpMonsterKilled` when it lists several, then `MonsterDied` with the world's mode, the
  monster's script area read in the first hater's scene, and its describe id), a
  `MarkPlayerAction` (`GroupActionMarked`) and a finished commission (`DailyTaskFinished`), a
  scene entry (dungeon or not), an avatar death to a monster or a gadget it owns, as the
  monster's creature describe id, a successful `ChallengeFinished` (with the scene's dungeon id)
  and a `ChestOpened` (the opener's scene, the chest's script area) to the world owner, a
  `GadgetInteracted` with an interact row as `GadgetInteractConsumed` (its script area),
  world-combat's `ElementEnergyItemUsed`, and a `Gathered` in another player's world or dungeon as
  `MpAreaGathered` (the gather row's area) to the player, a won `DungeonSettled` to each settled
  player as the `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` report (p0 the dungeon,
  p1 the challenge index, p2 at most the least seconds left at its finish, 0 when none),
  `VehicleEntered` and (through world-gadget's `VehicleExitHooks`, inline, so a rider leaving the
  world steps before its save) `VehicleExited` to the rider when their vehicle type has a code,
  and with
  world-play a `GallerySettled` on `TimeUp` as `GalleryTimeUp` for a gallery player still in the
  gallery's scene, and a balloon or fall gallery's settle, to its owner alone and only when it
  launched single player, as the `GALLERY_BALLOON_REACH_SCORE` or `GALLERY_FALL_REACH_SCORE`
  report of the owner's score (p0 the gallery, p1 the least score), and a coin collect settle to
  each settled player standing in the gallery's scene as `COIN_COLLECT_RESULT_REACH` (p0 the
  level, p1 the most ms, p2 the least coins). Each hater also gets `WeeklyBossKilled` with the boss's group and config. The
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
  `DailyTaskVarChanged`. Player-quest's `MainCoopSaved` feeds `MAIN_COOP_SAVE_POINT_AND` (each
  save point marked) and `MAIN_COOP_SAVE_POINT_OR`, and `MainCoopVarSet` feeds
  `MAIN_COOP_VAR_EQUAL`.
  - [ ] **In-game:** with achievement 84100 (`MAIN_COOP_SAVE_POINT_AND`, hangout 103201, save
    point 201) open, reach save point 201 in that hangout; the achievement completes.
  - [ ] **In-game:** with the coin collect activity open, finish level 1 (gallery 33001) with at
    least 20 coins; activity watcher 1511201 counts one, and 1511203 only with 30 or more.
  - [ ] **In-game:** with achievement 84506 (`QUEST_GLOBAL_VAR_EQUAL` var 40001 at 3) open, play
    until quest global var 40001 reaches 3; 84506 completes with no relog.
  - [ ] **In-game:** in co-op as the guest, pick a gather point whose row has area 2 (item
    100028, gadget 70520018) in the host's world; the `STEAL_FOOD_TIMES` achievements' progress
    rises by one, and the same pick in your own world does not move it.
  - [ ] **In-game:** with the mist trial schedule whose watchers name dungeon 7100 open, clear
    7100 with more than 360 seconds left on its challenge 999; that watcher's line on the event
    page completes.
  - [ ] **In-game:** with achievement 82041 (`MAX_CRITICAL_DAMAGE` 5000) open, land a critical
    hit above 5000 on a boar; 82041 does not move. Land one on a hilichurl; 82041 completes, and
    after a relog a smaller critical hit leaves 82042's progress at the larger one.
  - [ ] **In-game:** with achievement 84519 (`DAILY_TASK_VAR_EQUAL` task 24800, var 1 at 1) open,
    take commission 24800 and reach its var; 84519 completes.
  - [ ] **In-game:** in co-op, defeat the open-world weekly boss of scene 3 group 133002259
    (config 954) with battle pass mission 73020 open on both players; each mission counts one.
  - [ ] **In-game:** in co-op, the guest runs `tp -3815 336 -3096 3` in the host's world and
    defeats monster 25100101 of group 133213151 within 30 seconds; the host's achievement 81120
    completes and the guest's does not.
  - [ ] **In-game:** once 067 adds achievements, defeat monster 21011501 in co-op; achievement
    82055 (`BATTLE_FOR_MONSTER_DIE_OR`) progresses for both players.
  - [ ] **In-game:** once 067 adds achievements, kill one of monsters 26040101 to 26040104,
    relog, then kill the rest; achievement 82091 (`BATTLE_FOR_MONSTER_DIE_AND`) completes.
  - [ ] **In-game:** with battle pass mission 73004 (`MONSTER_DIE` 29020101 or 29020102,
    co-op allowed) open, defeat Stormterror in its domain; the mission completes. In co-op, the
    guest's mission moves too.
  - [ ] **In-game:** finish quest 7104409 (global row 1138, a `FINISH_QUEST_AND` watcher on it);
    tip 1138 enters the tips list with no relog.
  - [ ] **In-game:** waits on a 7.2 activity listing one of watchers 1503201 to 1503204
    (`BOUNCE_CONJURING_FINISH_COUNT` on gallery 7006; no 7.2 activity lists them): with it
    scheduled, start gallery 7006 (scene 4, group 144003005) and let its 180 s run out; the
    watcher counts one. Interrupt a second run instead; it counts nothing.
  - [ ] **In-game:** waits on the `FleurFair_BalloonShoot` common module body and
    activity-loaded dynamic groups (051's Stage A kinds): with activity 2003 scheduled and alone
    in the world, start balloon gallery 1001 of group 133003788 (scene 3, `tp 2887 260 -1841 3`)
    and score at least 1000 before it ends; watcher 1200311 shows finished on the event page, and
    a co-op run scores nothing toward it.
  - [ ] **In-game:** waits on the `FleurFair_Parachute` common module body, as above: with
    activity 2003 scheduled, glide through fall gallery 2001 of group 133001591 (scene 3,
    `tp 1813 200 -1549 3`) and land with at least 1000; watcher 1200323 shows finished.
  - [ ] **In-game:** board a Sorush (gadget 45002001 to 45002003,
    vehicle type 3); hidden achievement 81335 (`ENTER_VEHICLE` type 3) completes.
- `widget.rs`: With feature-widget and world-gadget, `QuickUseWidgetReq`, `WidgetDoBagReq`,
  `UseWidgetCreateGadgetReq` (a bag create; official 3.4 has no handler), `AnchorPointOpReq` and
  `WidgetCaptureAnimalReq` (`widget/capture.rs`):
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
  answers its `client_collector_data`. A bag or quick use that went through raises the quest's `UseWidget`
  with its material. Permissions are not in the world, so `is_force_ignore_cd` is ignored. A
  one-off gather point detector, a camera scan and the treasure map detector go to
  `widget/detect.rs` inside the quick use; the gather detector's answer fills the Rsp's
  `detector_data`. Widget gadget lifetime, on timers owned by the gadget: a placed gadget dies at
  its lasting time (a bonfire leaves with `MISS`), a fight starting closer than the bonfire row's
  `combatDestroyDistance` to the fighter's avatar takes this world's bonfires (`MISS`), a
  creator gadget goes when its owner's scene differs or the avatar is past
  `distanceDestroyDistance` (every 5 s) or starts fighting within `combatDestroyDistance`
  (`InCombat` added); anchor gadgets respawn on `TransferFinished` in the own world and go on
  `AnchorPointsExpired`; the login burst's `WidgetGadgetAllDataNotify` after
  `AllWidgetDataNotify`.
  - [ ] **In-game:** on uid 100000005 at `tp -529 249 442 3`, open the bag (B), Gadget tab,
    Serenitea Pot, Place; the teapot appears in front of the avatar; walk to it and press F; the
    realm choice (or the realm) opens.
  - [x] **In-game:** with the teapot placed, walk 20 m away and Place it again after 5 s; the old
    teapot vanishes and the new one stands in front of the avatar.
  - [x] **In-game:** Place the teapot twice within 5 s; the second is refused and the gadget's
    cooldown ring counts down.
  - [x] **In-game:** with the teapot placed, enter a domain and leave it; the teapot is gone, and
    Place inside the domain is refused.
  - [ ] **In-game:** `give 220028 1`, then use the buff toy from the gadget bag; the buff icon
    shows on the current character.
  - [x] **In-game:** `give 220017 2`, slot the gadget builder in quick use, use it, wait out the
    cooldown and use it again; the first gadget is gone and the second stands where aimed.
  - [ ] **In-game:** once the portable waypoint's kind is recovered, place a portable waypoint,
    then remove it from the map; the waypoint gadget vanishes with it.
  - [x] **In-game:** `give 220006 1`, use the stove from the gadget bag (7.2 offers no quick-use slot);
    it stands where aimed and burns, and after its 300 s lasting time it fades out (`MISS`) instead
    of dying.
  - [x] **In-game:** place a bonfire, `spawn monster 21010101 1` within 40 m of it and attack;
    when the character enters combat the bonfire vanishes.
  - [x] **In-game:** `give 220014 1`, then equip the seelie into the attach-avatar slot from the
    gadget bag; the seelie follows the active character, and unequipping it removes it.
  - [x] **In-game:** Place the teapot, then walk more than 80 m away from it; within 5 s the
    teapot vanishes.
  - [x] **In-game:** Place the teapot, `spawn monster 21010101 1` within 40 m of it and attack;
    when the character enters combat the teapot vanishes.
  - [x] **In-game:** `give 220017 1`, slot the gadget builder in quick use, use it once and wait
    6 s; the gadget vanishes without another use.
  - [x] **In-game:** relog; the gate trace shows `WidgetGadgetAllDataNotify` right after
    `AllWidgetDataNotify`.
  - [x] **In-game:** once the portable waypoint's kind is recovered, place one, enter a domain
    and leave it; the waypoint gadget stands again where it was placed.
  - [ ] **In-game:** `give 220027 1`, slot it in quick use and use it, then summon and board a
    Waverider at waypoint 1003 (`tp 4887 440 4703 3`); the serve ability comes off on boarding.
  - [x] **In-game:** with a Geoculus Resonance Stone hint up, teleport to a waypoint; the gate
    trace shows `OneoffGatherPointDetectorDataNotify` carrying the hint after the scene entry.
- `widget/capture.rs`: `WidgetCaptureAnimalReq` (official `doCapture`, `onDoCapture`): the
  feature's `check_capture`, the scene, the armed skill (`ITEM_IN_COOLDOWN`), the target
  (`WIDGET_CAPTURE_ANIMAL_NOT_EXIST`, no avatar `FAIL` and past the default check distance
  `DISTANCE_LONG`, which alone keep the skill armed, not a monster), `can_capture`, stock, `loot`
  rolled and bag checked (`WIDGET_CAPTURE_ANIMAL_DROP_BAG_LIMIT`); then pay, drops to the bag,
  trifles at the monster, quest's `CaptureSucc`, `EVENT_ANY_MONSTER_CAPTURE`, the monster gone
  with `CAPTURE_DISAPPEAR` and `EVENT_ANY_MONSTER_CAPTURE_AND_DISAPPEAR`.
  - [ ] **In-game:** slot a capture net, fire its skill at a crab within reach and catch it; the
    crab vanishes, its loot reaches the bag, and a second catch before the skill fires again is
    refused.
- `widget/detect.rs`: The gather point search (official
  `searchNeareastAvailableOneoffGatherPoint`: avatar, every point of the type got against the
  main world scene 3, the Remote cells within `gridSearchRange`, the dead one-offs skipped, any
  point inside `nearbyRadius` ends it, the nearest found and its centre scattered within half the
  `hintRadius`) settled by
  feature-widget's `apply_gather_search`; the camera scan (`FAIL`, `ENTITY_NOT_EXIST`,
  `WIDGET_CAMERA_SCAN_ID_ERROR`, `GROUP_NOT_EXIST`, then `EVENT_USE_WIDGET_TOY_FOX_CAMERA` on the
  target's group at once); the treasure map detector's refusal, `ACTIVITY_CLOSE` last; the world
  owner's hint cleared on `Gathered` and `GadgetDied`.
  - [ ] **In-game:** `give 220002 2`, slot the detector near Liyue Harbor and use it; a hint
    circle appears on the map. Use it again after the cooldown; it is refused and the same circle
    stays.
  - [ ] **In-game:** use the Geoculus Resonance Stone; a hint circle appears on the map and
    minimap around the nearest uncollected Geoculus.
  - [ ] **In-game:** gather the point the hint circle marks; the circle clears.
  - [ ] **In-game:** scan a scannable gadget with the camera 220036; the scan quest step completes.
