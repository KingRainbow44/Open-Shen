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
- `src/candidate.rs`: Official `DungeonCandidateTeam`: `CandidateTeam` (a world resource),
  `slot_count`, the create, invite, reply, kick, leave, ready, changing-avatar and change-avatar
  handlers, the leave hooks on `LeftScene`
  of a world scene, leaving the world from any scene (`PlayerPhase::Leaving`), `on_disconnect`
  (called from the game's leave on every disconnect) and the current avatar's `AvatarDied`; a leave that
  leaves the leader alone dismisses the team (not official);
  `team_players` (official `enterDungeon`'s team checks; another dungeon's team is no team, and
  members gone from the world drop out), `chosen_avatars` (official `getPlayerChooseAvatarMap`,
  for the seam's team lock) and `disband_entered`; `CandidateTeamChanged` for the
  seam's info notify, then the queued leave notify; `CandidateTeamStarted` after an invite; on
  accept, `InviteAcceptMove` to the entry point (`TransferReason::DungeonInviteAccept`) from
  another scene or beyond `CONST_VALUE_DUNGEON_INVITE_NEED_TRANS_DISTANCE`. No activity or
  gallery checks.
  - [x] **In-game:** in co-op, the host opens a domain's co-op lobby and closes it, the guest
    leaves the world, then the host enters another domain; the entry is not refused.
  - [x] **In-game:** in co-op, the host opens a co-op domain at its entrance and sends a team
    invite; the guest's invite prompt shows, accepting puts the guest on the team panel with
    their avatars, both press ready and the host's challenge button takes both players in.
  - [x] **In-game:** in co-op at Valley of Remembrance (`tp 1710 258 -663 3`, scene 3 point 42),
    the guest stands well away from the door (over 10 m) and accepts the host's team invite; a
    loading screen puts the guest at the domain entrance and the team panel shows both players.
    Accepted again within a few metres of the door, the guest is not moved.
  - [x] **In-game:** in co-op, both players pick avatars on the team panel other than their
    field party (two slots each), press ready and enter; inside, each player fields exactly
    their picks. Leaving the domain, each player's own co-op party is back.
  - [ ] **In-game:** let a candidate invite sit for more than ten seconds before accepting; the
    accept is refused as timed out.
- `src/config.rs`: `DungeonConfig` (`[game.dungeon]`, both switches stricter than official and
  off by default).
- `src/def.rs`: `DungeonDef` and `resolve` (017's `DungeonRow` joined with its `DungeonPassRow`),
  `DungeonKind` (`Other` for unnamed types), `SubKind`, `PlayType`, `Involve`,
  `SettleCountdowns`, `ReviveRule` (one shared pool, absent is 0), `StatueDef`, `SettleShow`,
  official `isSpecialReplayDungeon`.
- `src/enter.rs`: `EnterPlan` (with an optional arrival pos and rot), `check_enter` (official `enterDungeon`'s world checks: the
  creator's own world, an entry still unanswered replaced rather than refused, plot dungeons
  alone, `isCanMulEnter`, no entry into a settled run),
  `enter` (the row's type as world-group's `SceneDungeonType` on the scene; the requester
  transfers first and its refusal fails the entry, a later member's is skipped), `quit` (a lone player's running instance is cancelled first, failed on giving up;
  a won single-player run with a `passJumpDungeon` enters that dungeon instead, official `quitToOtherScene`),
  `quit_request` with `Departure` (official `handlePlayerQuitDungeon`: without
  `is_quit_immediately` a lone player's running run only settles and its quit countdown moves
  them; a tower level is left at once on the player's own quit, not on the die prompt's give
  up, which also comes through here),
  a quit from a dungeon scene with no run (a GM teleport) still leaves for the return point,
  `restart` (official `checkRestartDungeon` and `handlePlayerReplayDungeon`'s world checks, every
  member free to transfer, then the reset in place), `check_restart` (those checks alone),
  `ReturnPoint`, `QuitReason`, `RestartReason`.
  - [x] **In-game:** walk to a domain entrance, open it and enter the first difficulty; the
    loading screen clears inside the domain, the objective shows, and the party is the field
    party.
  - [x] **In-game:** quit a domain from the pause menu; the player returns to the entrance.
    Enter again, log out inside the domain and log in; the player starts at the entrance.
  - [x] **In-game:** clear a daily domain (talent books or weapon materials) and press challenge
    again on the result screen; a fresh run starts with the objective reset.
  - [ ] **In-game:** Quest 394: `quest accept 39401 --force @uid`, enter dungeon 2001 at
    `tp 2658 301 123 3`, `killall all`; the client loads straight into dungeon 2002 (39404
    finishes) without returning to Teyvat.
  - [x] **In-game:** with two 7.2 clients, A opens Domain 5008's panel at point 42 and starts
    co-op matching, B matches and confirms (A's jump in place goes out while A's panel is open),
    A forms the team, invites B, B accepts, swaps an avatar and readies, and A presses Start
    without closing the panel first; both load into the domain on the first press, with no
    `Retcode(170)` in the game log, and B fields the swapped avatar.
  - [x] **In-game:** `dungeon 4200`, then `tp 0 0.2 2 40200 @uid` into the dungeon scene, and
    quit from the pause menu; the loading screen returns the player to the big world instead of
    answering -1.
- `src/entry.rs`: Official `getDungeonEntryPointInfo`: `entrance_list` (the live quest
  dungeons by start time, the first recommended, then the point part without them) for the game
  seam's `DungeonEntryInfoReq`, `quest_dungeons` (official `findDungeonQuestConfigMap` over the
  sub quests' `ENTER_DUNGEON` finish contents), `dungeons_at` (an entrance's `dungeonIds`, then
  each `dungeonRandomList` id's `DailyDungeonConfigData` dungeons of the weekday, then the open
  pools of its `dungeonRosterList` from a caller's `roster`, those with a row), `dungeon_exists`
  (official `checkDungeonExists` for the seam's `PlayerEnterDungeonReq`: a live quest's dungeon
  or one `dungeons_at` lists, roster leg included) and `recommend` (official
  `getLevelDungeonRecommendDungeonId`); `daily_entrances` (the
  unlocked `isShowInAdvHandbook` entrances by config id, each with its `recommend` of the day,
  `explorable` and the day's `dungeons`) for its `GetDailyDungeonEntryInfoReq`; `is_explorable` (official
  `checkDungeonEntryCanBeExplore`: `isDefaultOpen`, else the level and quest conditions by
  `condComb`).
- `src/error.rs`: `DungeonError` and its retcodes.
- `src/events.rs`: `DungeonStarted`, `DungeonLeft`, `DungeonStatueClaimed`.
- `src/handlers.rs`: The `PlayerQuitDungeonReq`, `DungeonRestartReq` (`restart.rs`),
  `DungeonRestartInviteReplyReq`, `DungeonDieOptionReq` and `DungeonPlayerDieReq` handlers; the last is official
  `onDungeonPlayerDieReq`, the client's own void-out report: `ABYSS` only, refused during a
  transfer, the field team down through world-combat's `all_avatar_die`.
  - [ ] **In-game:** quest 381 step 38102, enter dungeon 10 (scene 1006), walk past the first
    slip revive point and jump off the edge of the platform; the fall stops with the team's
    death, then the team comes back at that slip revive point with no revive prompt, a tenth of
    max HP down.
  - [x] **In-game:** quit a running domain alone from the pause menu; the player stays inside for
    the row's quit countdown (3 s for dungeon 10, 30 s for daily and boss domains, 999 s for some
    activity dungeons), then the loading screen returns them to the entrance, with no hang on
    the way.
  - [ ] **In-game:** quit a daily domain (30 s quit countdown) alone from the pause menu, then a
    999 s row (a `DUNGEON_CHAR_MASTER` dungeon); record whether the 7.2 client sends
    `PlayerQuitDungeonReq` again or sets `is_quit_immediately`; the player should not wait out
    the whole countdown.
- `src/instance.rs`: `DungeonScene` on the scene entity (with official's `transaction`, entry
  `team`, `reset_ban`, `TowerTime` and `ChallengeLeftTimes`, each timed challenge's seconds left
  at its finish, `least` over the groups for an index), `DungeonPhase`, `create` (world-gadget's
  `SceneReviseLevel` from the row's `levelRevise`, a dynamic level dungeon's `DungeonWorldLevel`,
  a persistent dungeon's stored groups and points), `reset` (world-group's `reset_instance_groups`
  and world-scene's `reset_instance_forces`, as official's restart builds a new scene), the start on
  the first `TransferFinished` with the `InTime` timer, an arrival into a closing run sent out,
  the pass inputs (`MonsterDied`, `GroupMonstersCleared`, `ChallengeFinished`, `pass_input`,
  the scene's `apply_input`),
  039's despawning hook cancelling a run nobody finished, and `scene_dungeon_id`, 041's
  `InfoHooks::dungeon_id` (official `getDungeonId`).
  - [x] **In-game:** enter Valley of Remembrance I (5008); its monsters show Lv. 47.
  - [ ] **In-game:** in domain 1001 (steps under the script crate's `src/fns/force.rs`), light
    the Pyro monument, let the whole team die and pick the replay option; the wind currents are
    gone after the restart, and lighting the monument again brings them back and moves the quest
    on.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-dungeon`), its save entry and
  despawning hooks.
- `src/pass.rs`: `PassRule` from a pass row, `PassCond`, `PassInput`, `PassTracker`, official
  `DungeonCondition` and `checkDungeonResult`; a multistage end matches group and play index, and
  a failed one leaves its condition unmet unless the row forces success.
- `src/persistent.rs`: Official `PersistentDungeonScene`: `PersistentDungeons` on the world
  owner (`PERSISTENT_ENTRY`, dormant while a guest), `is_persistent` (the scene's
  `SCENE_SUB_TYPE_PERSISTENT_DUNGEON` subtype), `restore` on create and the despawning hook that
  snapshots the groups, the owner's dead groups of the scene and the points back, ahead of
  world-group's; `snapshot_live` (official `PlayerSceneComp::toBin`) does the same for a live
  instance before each save of the owner, written only on a change.
  - [ ] **In-game:** enter a persistent dungeon, open a mechanism, leave and enter again; the
    mechanism is still open.
  - [ ] **In-game:** `tp -1888 61 9002 3`, press F at the entrance (scene 3 point 1358) and enter
    persistent dungeon 1222; open a mechanism, stay inside over a minute (the 60 s save interval),
    then kill the game server process without a clean stop; after a restart and a login, enter
    1222 again and the mechanism is still open.
- `src/points.rs`: `DungeonWayPointActivateReq` and `DungeonSlipRevivePointActivateReq`,
  `DungeonWayPointNotify` (an add to the instance, the whole list on arrival),
  `activate_check_point` (Lua's scene-keyed activation, repeats made newest); way points from
  either are held back after a reset until an arrival; each list's newest activation second.
- `src/proto.rs`: The generated save messages.
- `src/restart.rs`: Official `onDungeonRestartReq`, `startRestartInviteFlow` and
  `onRestartGuestReply`: `request` restarts a lone run at once and asks a co-op run's players
  (`RestartInvite` on the scene, the owner agreed), `reply` tells each answer to the others, ends
  the invite on a no and restarts once all agreed; a player leaving ends it (not official).
  - [x] **In-game:** clear a daily domain alone, claim the reward tree and press Continue
    challenge; the gate decodes `DungeonRestartReq` (7857), a fresh run starts with the objective
    reset, and no invite dialog shows.
  - [ ] **In-game:** with two 7.2 clients, clear a daily domain in co-op, both claim, the host
    presses Continue challenge; the guest sees the invite with a countdown, accepts, and both
    load into a fresh run.
  - [ ] **In-game:** as above, the guest declines; both see the restart refused and stay on the
    result screen, and the quit countdown still takes them out.
  - [ ] **In-game:** as above, the guest leaves the domain instead of answering; the host sees
    the restart refused and no run starts.
- `src/revive.rs`: `on_all_dead` (`DungeonPlayerDieNotify` with the revives used and the const
  wait, `EVENT_DUNGEON_ALL_AVATAR_DIE`), `revive_by_slip` (official `reviveBySlip` for a team
  with HP left: `EVENT_DUNGEON_AVATAR_SLIP_DIE`, then a `Revival` transfer to the newest way or
  slip point by activation second, the slip point on a tie, else the born point; no prompt and
  no revive spent), `die_option` (revive at the newest way point with the hurt revive percent,
  replay, give up with `Departure`), `revives_used`, `revives_left`, `ReviveState`,
  `DungeonDeath`, `DieOption`.
  - [x] **In-game:** let monsters defeat the whole party in a domain; the revive prompt shows the
    remaining revives, and choosing revive brings the party back at the last activated way point with
    about a third of their HP.
  - [x] **In-game:** let monsters defeat the whole party in Valley of Remembrance I (5008) and
    pick "Abandon Challenge" (the 7.2 client sets `is_quit_immediately`); the domain settles as
    failed and the loading screen takes the player straight to the entrance, as official
    `handlePlayerQuitDungeon` does with the flag.
- `src/settle.rs`: `settle` (a `Created` or `Running` instance once; the success revive,
  `DungeonSettled`, then `EVENT_DUNGEON_SETTLE`, then the countdown that quits everyone),
  `SettleResult`, `PlayerSettle`, `PlayerStats`, `DungeonOutcome`, `FailReason`.
  - [x] **In-game:** at level 25 clear Valley of Remembrance I (dungeon 5008, door at scene 3
    point 42, `tp 1710 258 -663 3`); the challenge-complete banner and the result screen show,
    and when the row's 999 s settle countdown ends the player stands at the domain entrance.
  - [x] **In-game:** start Valley of Remembrance I's (5008) challenge and let its 300 s clock run
    out; the challenge-failed banner shows, the domain does not settle, and the start device
    offers the challenge again (official leaves this to the group's Lua, which resets it).
- `src/statue.rs`: Official `StatueComp`: `is_statue` (a `RewardStatue` gadget), `plan` (the
  statue active state 401, one claim per player, the row's statue cost for one roll (twice the
  cost for two on a 7.2 double claim) or a stand-in for three, the 7.2 client's promise, where it
  replaces exactly 20 original resin: one Condensed, Fragile or Transient Resin, or the day's
  resin purchase in Primogems), `apply` (world-gadget's `StatueClaims` on the gadget, `EVENT_DUNGEON_REWARD_GET` with
  the uid, `DungeonStatueClaimed`), `StatuePlan`.
  - [x] **In-game:** clear a domain and claim the reward tree with original resin; the reward
    list shows, resin drops by the cost, and claiming again is refused.
  - [x] **In-game:** clear a domain alone and claim the reward tree; the reward panel opens with
    Exit and Continue challenge, and exiting gives no "You have not claimed the rewards" warning.
  - [x] **In-game:** as above in co-op with two 7.2 clients; each player's own claim opens their
    reward panel.
  - [x] **In-game:** clear a domain and claim the reward tree with condensed resin; one condensed
    resin is spent and the reward list shows three times the panel's amounts, as the dialog
    promises.
  - [x] **In-game:** clear a domain with at least 40 Original Resin and pick "Use 40 Original
    Resin to claim 2 times" at the reward tree; the resin drops by 40 and the reward list shows
    twice the panel's amounts.
  - [x] **In-game:** clear a domain holding Fragile Resin (107009) and too little Original Resin;
    the reward tree's Replenish offers it, using it spends one and adds 60 Original Resin, and
    the claim with Original Resin then goes through.
  - [x] **In-game:** clear a 20-resin domain holding Transient Resin and claim with it; one
    Transient Resin is spent and the reward list shows three times the panel's amounts.
  - [x] **In-game:** clear a 20-resin domain and claim with Primogems; the day's resin price (50
    for the first) is spent, the next price shown rises, and the reward list shows three times
    the panel's amounts.
  - [x] **In-game:** clear a 20-resin domain holding Fragile Resin and claim with it, if the
    dialog offers it; one Fragile Resin is spent and the reward list shows three times the
    panel's amounts.
  - [x] **In-game:** after claiming the reward tree, the reward menu lists what was obtained and
    offers leaving (back to the domain door) and challenging again (the domain restarts).
  - [ ] **In-game:** in co-op, after the claim, challenging again unlocks after the client's
    delay; every player is asked, the domain restarts only once all accept, and one decline or
    one player leaving cancels it.
- `src/testing.rs`: The test world: the real plugins, a big world, a dungeon scene and a second
  one with a slime group (a tower level and a revised daily domain), players entering through
  the handshake, a Lua probe on the settle, reward and slip die events, a persistent dungeon variant, two never-ending
  team buffs, the seam's tower team lock, snapshot and restore of a player and its save need.
- `src/tower.rs`: Official `PlayerTowerComp`'s world half: `TowerLevelPlan`, `enter_level` (the
  next level or a retry keeps the spire `ReturnPoint`, the old level settles as a cancel, the
  team buffs are cleared, the scene takes world-gadget's `SceneReviseLevel`; a refusal, or an
  entry during a transfer, emits `TowerEnterFailed` with the level still live, and a retry refused
  after its scene was reset cancels the old level), `StarCond` and the pure `star_met`, `TowerRun`
  on the level's scene (team buffs cleared and put on again and a forced
  `TowerLevelStarCondNotify` on each arrival before the settle, a 1 s check that notifies on
  change, challenge left times frozen at finish, every buff cleared at settle), `surrender` (a cancel), `add_buff` (a
  lasting pick kept for every arrival, an immediate one put on once) and `outcome` (stars at
  settle, with the hurt marks and the level's world-combat `DungeonFightStatistic`); the hurt
  marks (official `is_hurt_` and `gadget_hurt_set_`: `AvatarBeaten` of the run's player and every
  gadget's `CreatureHurt` before the settle); `count_time` (official `TowerCountTimeStatus`),
  `set_up_team` (official `forceSetUpTowerTeam`: `TowerMiddleLevelChangeTeamNotify`, the speed
  check restarted, `TowerTeamSetUp` for the seam), then the seam's `field_team` (the born point,
  the immediate pick again once the later team is on the field) or `keep_team` (no move, the
  pick again at once).
  - [x] **In-game:** enter a Spiral Abyss chamber; the star conditions panel shows all three
    stars lit, the monsters show the chamber's level, and the blessing is on the team.
  - [x] **In-game:** let a chamber's timer run under the first star's time; that star greys out
    within about a second.
  - [x] **In-game:** clear a chamber and continue to the next; the next chamber loads, and
    leaving it returns to the spire, not to the cleared chamber.
  - [x] **In-game:** surrender in a chamber; the run ends and the player returns to the spire.
  - [x] **In-game:** pick a blessing in a chamber, then leave the Abyss; the blessing is gone
    from the party.
  - [ ] **In-game:** from the Abyss entrance (scene 3 point 45, `tp 1639 197 -2660 3`) run
    floor 1 to chamber 3, whose offers always include heal blessing 19 (lasting type immediate);
    with the party hurt, pick it, then fall off the chamber's edge; the party heals at the pick
    and not again after the fall.
  - [ ] **In-game:** on floor 9 or above, clear the first half of a chamber; the second team
    appears at the start with its skills greyed out until the second half begins, then usable.
- `tests/pack.rs`: `entry` on the pack named by `OPEN_SHEN_TEST_PACK` (scene 3 points 42 and
  131, the 51 handbook entrances, quest 30602's dungeon 1001 at point 20, `dungeon_exists` at
  all three).
