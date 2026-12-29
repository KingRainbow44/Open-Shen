# Index of `coop/`

Co-op: applying to and joining another player's world, the transfer target admission, leaving,
the host's kick, the dissolve, home entry, claims and saves, the co-op screen's player search,
and the world chat channel.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `admit.rs`: `AllowedGuests` (allowances and arriving slots), `Admission`, `admit` (the world a
  transfer login enters: the own world as owner, a `Target::Own` return with its own reason and
  `ArrivalFrom`, the host's or a home as guest, else the own world
  with a `JoinPlayerFailNotify` or `JoinHomeWorldFailNotify` retcode), `host_admits` (rechecks the
  host, 1275 for one in a closed scene, joins a host in a dungeon where it left the big world, and a char amusement dungeon's
  teammate inside it, refusing anyone else), `rejoin` (a held guest's relogin
  re-enters its unfinished entry, where it stands, else the host's join unless it stands in a closed scene, each as a relogin), `CoopReason` and
  `coop_reason`, `arrived` (a guest's slot filled with its nickname, the guest marked world-scene's
  `Unentered`, the others sent `PlayerPreEnterMpNotify`, and its slot opened with the 300 s timer,
  `slot_expired`, that sends the others the TIMEOUT and a guest still unentered home),
  `arrived_home` (a home visitor's arriving slot freed), `has_pre_entered` (an open slot, official
  `isHasOtherPlayerPreEnter`),
  `pre_enter` (that notify's START or TIMEOUT), `entered` (the
  world-scene joined hook at the guest's `SceneInitFinishReq`, once per arrival:
  `WorldPlayerInfoNotify` to everyone and the world chat's enter line to the guest, then the first
  guest turns the world multiplayer with `WorldDataNotify` and jumps the host in place, then
  `PlayerJoinedWorld`), `OwedLines` and `deliver_lines` (the others' enter line on `SceneEnterDone`
  or `TransferFinished`, once the guest's entry is done and the recipient's has posted),
  `left_unentered`.
- `apply/matchjoin.rs`: `pre_approve` and `set_world_mp_mode` for match joins, and the executors of
  071's `SetWorldMpMode`, `PreApproveGuests` and `JoinHostWorld` (the guest's checks, else
  `REASON_SELF_MP_UNAVAILABLE`, then its host asked over `mp.match_join`); `serve_match_join`,
  `host_answers` and `HostRefusal` (official `onPlayerApplyEnterMpAfterMatchAgreedNotify`: a pass
  allows the guest and turns the world multiplayer, a refusal is
  `REASON_TARGET_SCENE_CANNOT_ENTER`), and the guest's `answered`, which moves it on a success.
- `apply/mod.rs`: `PlayerApplyEnterMpReq`, `PlayerApplyEnterMpResultReq` and
  `GetPlayerMpModeAvailabilityReq` handlers (a blocked applicant or answering host gets 1226 with
  its block end; agreeing from a scene closed to co-op gets 1274 and refuses the guest with
  `REASON_SCENE_CANNOT_ENTER`), the `JoinPlayerSceneReq` handler (`FAIL` for a
  self target, else official's other-server branch: `JOIN_OTHER_WAIT`, then the guest's
  transfer), `Applying`,
  `ApplyBook`, the applying window and apply expiry timers, `serve_apply` (`mp.apply` on the
  host's game; a repeat apply, possible once the guest's window ends, replaces the pending one and
  asks the host again) and `deliver` (`mp.apply_result` on the guest's game, which sends the
  guest the result, refused with `REASON_PLAYER_CANNOT_ENTER_MP` when the guest is mid-transfer,
  its co-op is unavailable or it is already in co-op); a home kind goes to `home/apply.rs`.
- `apply/playstation.rs`: `PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq`, refused
  with `RET_MP_NOT_PS_PLAYER` and the target id or flag echoed, as official answers a
  non-PlayStation player; base commands only, the 7.2 client sends neither.
- `availability.rs`: Prop `IS_MP_MODE_AVAILABLE` (10018) after official `PlayerMpComp`: the
  login burst send at `RANK_MP`, the refresh on a changed scene presence, quest book, `ExecState` or `MpBlock`
  and when a block runs out, sent only when it flips; `QuestBlockUnlocked`, `unlock_quest_block` and `normal_quest_block`, the
  GM `QUEST BLOCK UNLOCK|NORMAL` that `judge.rs`'s co-op check reads.
- `chat/mod.rs`: `Hint` and `hint`, the world chat channel's enter and leave system lines (official
  `notifyEnterWorldChatChannel` and `notifyLeaveWorldChatChannel`); `WORLD_CHANNEL`, `now` and
  `world_line`, the channel's `PlayerChatNotify`.
- `chat/world.rs`: `PlayerChatReq` handler (official `onPlayerChatReq`): typed lines and icons to
  every world player on channel 0, its retcodes (798 with the end under player-core's
  `ChatBlock`), and `WorldChatPace`, common's `ChatPace` flood check per player with
  `PlayerChatCDNotify`; the 7.2 `CONST_VALUE_MP_CHAT_PARAM` limits test; a text line passes the
  `chat.send` check after its own (denied `FAIL`, a rewrite checked again) and raises
  `WorldChatSent` once sent, while a plugin listens.
- `home/apply.rs`: With world-home and feature-home: official `NEED_CONFIRM` with the owner
  online. `ask_owner` (the home's game asks the owner's game over `mp.apply`, kind home, with
  the visitor's `PlayerApplyEnterHomeNotify`), `serve` and `owner_judges` on the owner's game
  (`HomeApplies`, 10 s), the `PlayerApplyEnterHomeResultReq` handler, and `deliver`: the home
  allows an agreed visitor (`PendingVisits`), then the visitor (`ApplyingHome`, 10 s) gets
  `PlayerApplyEnterHomeResultNotify` and moves, or `TryEnterHomeRsp` 9737 (9742 for a prior
  check); `refuse_when_run_out`, beyond official and on by default, refuses a visitor whose
  wait ran out unanswered.
- `home/entry.rs`: With world-home and feature-home: the `EnterHome` executor
  (`visitor_refusal` in official order: combat, match, dungeon, a gallery in the own world, a
  started mp-blocking quest with its ids, a pending try or a move, the friendship; then the
  `TryingHome` marker, `start_home` with the owner's facts before `apply_pending`, `judge_entry`
  on the home, and `settle` back on the visitor: only the pending try's verdict, rechecked, then
  `TryEnterHomeRsp`, the big-world spot kept as the return location, the transfer), `admit_home`
  and `home_admits` (the allowance into an `EnterHome` arrival at the exterior's born pose, main
  house or point), and `HomeVisitorKicked` sending the visitor home. `start_home` holds the
  owner's lock: a live home world is reused, else it waits for the last one to finish and
  `home::save::host` claims, loads and restores it. A home hosted on another game is judged there
  through `home.enter` (`enter_elsewhere`, `serve_enter`, `elsewhere_verdict`); `enter_request`
  carries the requested spot, the visitor's apply notify and, while the owner is online, the
  owner's facts, which the hosting game applies before judging and counts as the owner online.
  For an offline owner the judging game sets the option of the owner's stored brief
  (`briefed_option`, `brief.peek`) on the started home before `judge_entry` (`judge_started`).
  `online_facts` reads them on this game, else on the game node's `player.locate` names over
  `home.owner_facts` (`facts_game`, `serve_owner_facts`); the hosting game reads them itself when
  none came. Either side starts a home not live there from those facts. `judge_entry`'s `Entry::AskOwner` goes to `home/apply.rs`; an
  asked owner's verdict (`Entry::Asked`, `QUEUED` across games) sends no `TryEnterHomeRsp` and
  waits, as official `NEED_CONFIRM`: the owner's answer brings the only reply.
- `home/mod.rs`: `HomeClaim`, the `CrossWorldTransfer` handler (only the own big world is reachable;
  from a home it quits the home), `leave_home` (`PlayerQuitFromHomeNotify` `BACK_TO_MY_WORLD`,
  then the own world as a `Target::Own` return keeping the move's reason, from the own home
  `ArrivalFrom::OwnHome`, as official `jumpToScene`), `on_drop` for `home.drop` and
  `on_conflicting_homes`, which match the claim under the owner's lock and unload the home
  without a save or a release, every player inside leaving as `leave_home` does;
  `on_home_save_event` (the stop save's ack, or any home save meeting a newer row, releases the
  held claim under the owner's lock unless a home world or a later home save of the owner is
  here; a refused save re-dirties the home),
  `home_save_waits`, `release` (`node.home.release`), `announced_homes` for the re-announce, and
  `serve_enter` and `serve_owner_facts` for `home.enter` and `home.owner_facts`.
- `home/save.rs`: With world-home and feature-home: `HomeError`, `host` (`node.home.claim`, the
  newest queued home save else `dbgate.home.load`, no row and no owner facts is
  `HOME_TARGE_PLAYER_HAS_NO_HOME`, `restore_home` with `HomeClaim` and the save timer; a failure
  releases the claim unless a queued home save waits, whose ack releases it), `save_if_dirty`
  every `home_save_interval_ms` at the claim's version plus one, `owner_left` (052's
  `HomeOwnerLeft` saves a dirty home at once), `on_stop` (the world task's stop always saves, with
  `AfterAck::ReleaseHome`), `redirty`.
- `judge.rs`: The official guest and host apply checks (`guest_can_apply`, `host_judges`,
  `agree_slots`, `host_takes_guests`; `host_judges` refuses `HOST_IS_BLOCKED` after the
  blacklist, and a host in a closed scene as one outside its main world), `guest_can_still_join` (the matched recheck,
  without the blacklist), `in_mp_mode` (official `isInMpMode`), `can_kick` (a guest a reward point holds is
  `MP_GUEST_HAS_REWARD_REMAINED`), `quit_mp_valid_time`, `can_back` (a multiplayer host's
  `BackMyWorldReq` or `ChangeWorldToSingleModeReq` asks for single mode; anyone in a home quits it),
  `quit_mp` and `QuitMp` (official `changeMyWorldToSingleMode`'s checks), `mp_mode_available` and
  its `MpRefusal` (official `checkMpModeAvailability` as far as built: an operator `MpBlock` refuses
  with its end, a started `isMpBlock` sub quest with the quest ids, a scene closed to co-op with 1274, then a plot, dreamland or `isBanMpModeDungeon` dungeon with its
  id), `blocking_quests` (those started sub quests, which the home entry refuses on too),
  `in_match` (official `isInMatch`, the host's `REASON_HOST_IN_MATCH` here and in the home apply);
  `MpBlock`, its saved part `MP_BLOCK` (`game/mp-block`) and `mp_block_end` (the operator co-op
  block); `OPEN_STATE_MULTIPLAYER`, `MAX_WORLD_PLAYERS`.
- `leave.rs`: `BackMyWorldReq` and `ChangeWorldToSingleModeReq` (both through `can_back`; in a home,
  `home/mod.rs`'s quit; a refusal carries `quit_mp_valid_time`), `QuitMpAndTransToPointReq`
  (the same leave, returning at a point) and `SceneKickPlayerReq` handlers,
  `dissolve` (guests sent home before the host leaves), `to_single` (the host's single mode: at once
  when alone, with `WorldDataNotify`, `PlayerQuitFromMpNotify` and `ClientReconnectNotify`; else
  every guest is kicked first and the quit ends with the last one out; a started crucible play then
  stops as a loss), `left` (`PlayerLeftWorld` and the world chat's leave line, or for a guest gone
  before its world enter the facts refresh and the monster rescale, its TIMEOUT left to the slot
  timer; then every field grown back from its selected team and kept as the co-op share; the world
  stays multiplayer until the host asks or leaves it for good), `kick_by_play` (world-scene's
  transfer guard kick: `checkKickPlayer`, then `KICK_BY_PLAY`), `mp_block` (the `mpblock` command,
  official `onServerBlockPlayerMpNotify`).
- `search.rs`: `GetWorldMpInfoReq` (in co-op from the world mode, with `quit_mp_valid_time`), and
  `GetOnlinePlayerInfoReq` and `GetOnlinePlayerListReq`, answered from multi's co-op directory
  (`mp.status.get`, `mp.status.list`), or 1226 with the end for a blocked requester: the target's
  retcode in official order and the
  `OnlinePlayerInfo` card built from a listing.
- `service.rs`: `CoopService`, `start`: the `mp.apply`, `mp.apply_result`, `mp.match_join`,
  `home.drop`, `home.enter` and `home.owner_facts` subjects of this game.
- `testing.rs`: Test-only: co-op test worlds and players, `into_dungeon`, the queued packets
  (`sent`, `mp_flags`), the `Coop` harness (one game or two on one bus, a fake `player.locate`,
  the gate's side of a transfer; `launch_on` over a harness of the caller's, `born_as` with
  another hero).
