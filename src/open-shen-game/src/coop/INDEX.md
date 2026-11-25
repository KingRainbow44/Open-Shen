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
  host, joins a host in a dungeon where it left the big world), `rejoin` (a held guest's relogin
  re-enters its unfinished entry, where it stands, else the host's join), `CoopReason` and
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
  - [x] **In-game:** with accounts A and B on one game server, A applies to join B from the
    co-op menu; B sees the request and accepts; B's screen reloads in place as A's loading
    ends; A's loading screen clears in B's world next to B, A's client accepts the second
    `PlayerLoginRsp`, and each sees the other's avatar move.
  - [x] **In-game:** repeat with A and B on two game servers (forced by node's chooser); same
    result, and the gate log shows A's session re-pointed to B's server.
  - [ ] **In-game:** B accepts A's request, then enters a domain before A arrives; A's client
    shows the join failure and A loads into A's own world.
  - [ ] **In-game:** A's client is killed on the loading screen into B's world; A logging in
    again within two minutes loads into B's world next to B.
  - [ ] **In-game:** with two 7.2 clients, B accepts A and A's client stays connected on the
    loading screen into B's world for five minutes without finishing it (its
    `SceneInitFinishReq` held back); B's "trying to join" notice ends then, B gets no "has
    joined" line, and A is moved to A's own world.
  - [x] **In-game:** with two 7.2 clients, host B accepts guest A; B sees "<A> is trying to join
    your world" as A starts loading and "<A> has entered the world" only once A's avatar shows in
    B's world, after B's reload on a first join; B's party list and co-op screen show A.
  - [x] **In-game:** with two 7.2 clients, host B accepts guest A; the co-op chat on both clients
    shows A's join line.
  - [x] **In-game:** with two 7.2 clients, host B accepts guest A; B's HUD co-op button shows the
    1P marker (033 open question 3 lists what may drive it).
- `apply.rs`: `PlayerApplyEnterMpReq`, `PlayerApplyEnterMpResultReq` and
  `GetPlayerMpModeAvailabilityReq` handlers, the `JoinPlayerSceneReq` ack, `Applying`,
  `ApplyBook`, the applying window and apply expiry timers, `serve_apply` (`mp.apply` on the
  host's game; a repeat apply, possible once the guest's window ends, replaces the pending one and
  asks the host again) and `deliver` (`mp.apply_result` on the guest's game, which starts the
  guest's transfer); a home kind goes to `home_apply.rs`.
  - [x] **In-game:** with two 7.2 clients, A presses Request to Join on B's card; B sees the join
    request popup, B accepts, and A loads into B's world next to B.
  - [x] **In-game:** with two 7.2 clients, B accepts A's request; the server log shows A's
    `JoinPlayerSceneReq` answered with `JoinPlayerSceneRsp` retcode 0 or arriving after A left,
    A's loading screen clears once in B's world, and no second transfer starts.
  - [x] **In-game:** A applies to join B and B lets the request run out; B's prompt closes after
    10 s with no error on B's screen (its own decline lands before the server's 15 s expiry),
    and A's client shows the refusal. (7.2: the prompt auto-rejects after 10 s.)
  - [x] **In-game:** A applies to join B and B declines; A's client shows the refusal and A stays
    in its own world.
  - [x] **In-game:** after B lets A's first request auto-decline, A applies again as soon as the
    7.2 Request to Join button is back (about 15 s); B gets a fresh request and accepting it joins
    A. The 7.2 client greys the button for about 5 s after the 10 s auto-decline, so a re-apply
    inside the server's 15 s window can't be sent.
  - [x] **In-game:** with B's co-op setting on "enter freely", A joins without B being asked.
- `availability.rs`: Prop `IS_MP_MODE_AVAILABLE` (10018) after official `PlayerMpComp`: the
  login burst send at `RANK_MP`, the refresh on a changed scene presence or quest book, sent
  only when it flips.
  - [x] **In-game:** log in fresh; the Paimon menu's Co-Op Mode button is active, with no red
    badge.
  - [ ] **In-game:** enter a story (plot) domain; the Co-Op Mode button shows the red badge, and
    after leaving the domain it is active again.
- `chat.rs`: `Hint` and `hint`, the world chat channel's enter and leave system lines (official
  `notifyEnterWorldChatChannel` and `notifyLeaveWorldChatChannel`); `WORLD_CHANNEL`, `now` and
  `world_line`, the channel's `PlayerChatNotify`.
- `home.rs`: `HomeClaim`, the `CrossWorldTransfer` handler (only the own big world is reachable;
  from a home it quits the home), `leave_home` (`PlayerQuitFromHomeNotify` `BACK_TO_MY_WORLD`,
  then the own world as a `Target::Own` return keeping the move's reason, from the own home
  `ArrivalFrom::OwnHome`, as official `jumpToScene`), `on_drop` for `home.drop` and
  `on_conflicting_homes`, which match the claim and log that the unload is not built;
  `on_home_save_event` (the stop save's ack, or any home save meeting a newer row, releases the
  held claim under the owner's lock unless a home world or a later home save of the owner is
  here; a refused save re-dirties the home),
  `home_save_waits`, `release` (`node.home.release`), `announced_homes` for the re-announce, and
  `serve_enter` for `home.enter`.
  - [x] **In-game:** in your realm, open the map and teleport to a Teyvat waypoint; the realm
    unloads, Teyvat loads and the avatar stands on that waypoint (`TransPoint` 42, `ENTER_JUMP`).
  - [ ] **In-game:** in your realm, leave it with the realm's own leave option
    (`BackMyWorldReq`); Teyvat loads where the avatar entered the realm from (`TeamBack` 53,
    `ENTER_JUMP`, as official `backMyWorld`).
- `home_apply.rs`: With world-home and feature-home: official `NEED_CONFIRM` with the owner
  online. `ask_owner` (the home's game asks the owner's game over `mp.apply`, kind home, with
  the visitor's `PlayerApplyEnterHomeNotify`), `serve` and `owner_judges` on the owner's game
  (`HomeApplies`, 10 s), the `PlayerApplyEnterHomeResultReq` handler, and `deliver`: the home
  allows an agreed visitor (`PendingVisits`), then the visitor (`ApplyingHome`, 10 s) gets
  `PlayerApplyEnterHomeResultNotify` and moves, or `TryEnterHomeRsp` 9737 (9742 for a prior
  check).
  - [ ] **In-game:** with two 7.2 clients, B online in Teyvat with the realm set to "friends
    need my approval", A visits B's Serenitea Pot from the friend list; B gets the visit request
    popup, B accepts, and A loads into B's realm at the exterior's born point.
  - [ ] **In-game:** as above, but B declines; A's client shows the refusal and A stays where it
    was.
  - [ ] **In-game:** as above, but B lets the request run out; after 10 s B's popup closes, and an
    answer B sends later lets nobody in.
  - [ ] **In-game:** with B in B's realm in edit mode and "friends need my approval", A visits B's
    Serenitea Pot; A is refused without B seeing a popup.
- `home_entry.rs`: With world-home and feature-home: the `EnterHome` executor
  (`visitor_refusal` in official order: combat, match, dungeon, a gallery in the own world, a
  started mp-blocking quest with its ids, a pending try or a move, the friendship; then the
  `TryingHome` marker, `start_home` with the owner's facts before `apply_pending`, `judge_entry`
  on the home, and `settle` back on the visitor: only the pending try's verdict, rechecked, then
  `TryEnterHomeRsp`, the big-world spot kept as the return location, the transfer), `admit_home`
  and `home_admits` (the allowance into an `EnterHome` arrival at the exterior's born pose, main
  house or point), and `HomeVisitorKicked` sending the visitor home. `start_home` holds the
  owner's lock: a live home world is reused, else it waits for the last one to finish and
  `home_save::host` claims, loads and restores it. A home hosted on another game is judged there
  through `home.enter` (`enter_elsewhere`, `serve_enter`, `elsewhere_verdict`); `enter_request`
  carries the requested spot, the visitor's apply notify and, while the owner is online on the
  visitor's game, the owner's facts, which the hosting game applies before judging and counts as
  the owner online. Either side starts a home not live there from its owner's facts when the
  owner is online on that game. `judge_entry`'s `Entry::AskOwner` goes to `home_apply.rs`; an
  asked owner's verdict (`Entry::Asked`, `QUEUED` across games) sends no `TryEnterHomeRsp` and
  waits, as official `NEED_CONFIRM`: the owner's answer brings the only reply.
  - [ ] **In-game:** with two 7.2 clients and B's realm set to "friends need my approval", A
    visits B's Serenitea Pot and B waits five seconds before accepting; A's gate trace shows one
    `TryEnterHomeRsp`, sent after B accepts, and A's client shows no transfer starting while B
    decides.
  - [ ] **In-game:** on an account past the Serenitea Pot quest (`quest accept 1100801 --force`,
    then its talks with Tubby up to the realm choice; sub quest 1100811 opens state 1502), use
    the Serenitea Pot; the loading screen clears in the chosen realm's exterior at its born
    point, with Tubby and the realm's default furnishings in place.
  - [x] **In-game:** in your realm, place a furnishing and save, teleport out to a Teyvat
    waypoint and use the pot again within ten minutes; the furnishing is still placed.
  - [ ] **In-game:** use the pot in Teyvat, then leave the realm through Tubby's leave option
    (`BackMyWorldReq`); Teyvat loads and the avatar stands where it used the pot.
  - [x] **In-game:** use the pot, then force-close the client inside the realm and log in again;
    the login lands in Teyvat where the pot was used, not in the realm and not refused.
  - [ ] **In-game:** with B standing in B's realm and its home set to "allow friends directly",
    A visits B's Serenitea Pot from the friend list; A loads into B's realm and B's client says A
    entered.
  - [ ] **In-game:** with A visiting B's realm, B kicks A from the realm's player list; A gets
    the kicked message and loads back into A's own world where A stood before.
  - [ ] **In-game:** with two game servers, B in B's realm on one, and A on the other with B's
    home set to "allow friends directly", A visits B's Serenitea Pot from the friend list; A loads
    into B's realm at the exterior's born point and B's client says A entered.
  - [ ] **In-game:** with two game servers freshly started, B on one with a saved realm set to
    "allow friends directly", A on the other: A visits B's Serenitea Pot and goes back to A's
    world. Within ten minutes B sets the realm to "don't allow friends", A joins B's world in
    co-op, then visits B's Serenitea Pot from the friend list; A is refused with the "doesn't allow
    visits" message instead of loading into B's realm.
- `home_save.rs`: With world-home and feature-home: `HomeError`, `host` (`node.home.claim`, the
  newest queued home save else `dbgate.home.load`, no row and no owner facts is
  `HOME_TARGE_PLAYER_HAS_NO_HOME`, `restore_home` with `HomeClaim` and the save timer; a failure
  releases the claim unless a queued home save waits, whose ack releases it), `save_if_dirty`
  every `home_save_interval_ms` at the claim's version plus one, `owner_left` (052's
  `HomeOwnerLeft` saves a dirty home at once), `on_stop` (the world task's stop always saves, with
  `AfterAck::ReleaseHome`), `redirty`.
  - [x] **In-game:** in your realm, place a furnishing and save, teleport out to a Teyvat
    waypoint, wait past ten minutes with nobody in the realm (the server log shows the home world
    stopped), then use the pot again; the furnishing is still placed.
  - [x] **In-game:** in your realm, place a furnishing and save, stop the game server with
    Ctrl-C, start it, log in and use the pot; the furnishing is still placed.
  - [x] **In-game:** in your realm, place a furnishing and save, teleport out to a Teyvat
    waypoint, then within a minute kill the game server process outright (no Ctrl-C); after a
    restart, log in and use the pot; the furnishing is still placed.
- `judge.rs`: The official guest and host apply checks (`guest_can_apply`, `host_judges`,
  `agree_slots`, `host_takes_guests`), `can_kick`, `can_back` (a multiplayer host's `BackMyWorldReq`
  asks for single mode; anyone in a home quits it), `quit_mp` and `QuitMp` (official
  `changeMyWorldToSingleMode`'s checks), `mp_mode_available` and its `MpRefusal` (official
  `checkMpModeAvailability` as far as built: a started `isMpBlock` sub quest refuses with the quest
  ids, then a plot, dreamland or `isBanMpModeDungeon` dungeon with its id), `blocking_quests`
  (those started sub quests, which the home entry refuses on too);
  `OPEN_STATE_MULTIPLAYER`, `MAX_WORLD_PLAYERS`.
- `leave.rs`: `BackMyWorldReq` (in a home, `home.rs`'s quit) and `SceneKickPlayerReq` handlers,
  `dissolve` (guests sent home before the host leaves), `to_single` (the host's single mode: at
  once when alone, with `WorldDataNotify`, `PlayerQuitFromMpNotify` and `ClientReconnectNotify`;
  else every guest is kicked first and the quit ends with the last one out), `left`
  (`PlayerLeftWorld` and the world chat's leave line, or for a guest gone before its world enter
  the facts refresh and the monster rescale, its TIMEOUT left to the slot timer; then every field
  grown back; the world stays multiplayer until the host asks or leaves it for good).
  - [x] **In-game:** with two 7.2 clients, A in B's world returns to its own world; B's co-op
    screen shows B alone with "Return to Single-Player", and B's chat shows A's leave line.
  - [x] **In-game:** with B alone in its co-op world, B presses "Return to Single-Player"; B's
    client reconnects and loads into single-player with its full team, and B's co-op screen
    shows the search page.
  - [x] **In-game:** with A in B's world, B presses "Return to Single-Player"; A is sent home with
    the host-left message, then B reconnects into single-player as above.
  - [x] **In-game:** after A has left B's world, B logs out and straight back in; B's co-op screen
    shows the search page, not the co-op player list.
  - [x] **In-game:** with two 7.2 clients, A in B's world returns home; B's party bar grows back to
    B's preset members.
  - [x] **In-game:** as A in B's world, choose to return to your own world; A's client shows the
    quit, loads into A's world where A stood before joining, and B's world shows A gone.
  - [x] **In-game:** as B, kick A from the co-op menu; A's client shows the kick and loads into
    A's own world.
  - [ ] **In-game:** with A in B's world, A opens the co-op menu, browses it and closes it without
    pressing a leave button; A stays in B's world and the gate trace shows no `BackMyWorldReq`
    (6686) from A.
  - [ ] **In-game:** with A in B's world, close B's client and wait two minutes; A stays in B's
    world for those two minutes, then sees the host-logout quit and loads into A's own world.
  - [x] **In-game:** with A in B's world, B logs out; A sees the host-left message and loads into
    A's own world; B logs in again into B's own world alone.
  - [ ] **In-game:** with A in B's world, A's client is killed; B still sees A's avatar for about
    two minutes, and A logging in again within that time lands back in B's world.
  - [ ] **In-game:** with two 7.2 clients, B accepts A and A's client is killed on the loading
    screen into B's world; B's "trying to join" notice ends five minutes after A started loading
    (not at the two minute hold), B gets no "has joined" or leave line, and B can still edit its
    team.
- `matchjoin.rs`: `pre_approve` and `set_world_mp_mode` for match joins, and the executors of
  071's `SetWorldMpMode`, `PreApproveGuests` and `JoinHostWorld` (the guest's checks, else
  `REASON_SELF_MP_UNAVAILABLE`, then its host asked over `mp.match_join`); `serve_match_join`,
  `host_answers` and `HostRefusal` (official `onPlayerApplyEnterMpAfterMatchAgreedNotify`: a pass
  allows the guest and turns the world multiplayer, a refusal is
  `REASON_TARGET_SCENE_CANNOT_ENTER`), and the guest's `answered`, which moves it on a success.
  - [ ] **In-game:** with A and B on two game servers, B hosting a domain match and A matched in,
    A accepts; A gets the agreed result, loads into B's world next to B, and the gate log shows
    A's session re-pointed to B's server.
  - [ ] **In-game:** B starts a domain match from the co-op matching screen and A is matched in;
    B's screen reloads in place when the match succeeds, A arrives in B's world, and neither is
    sent into the domain until B opens the candidate team at the entrance.
  - [ ] **In-game:** A is offered to B's domain match, enters a domain of its own, then accepts;
    A's prompt closes with the "cannot join" notice and A stays in its domain.
- `search.rs`: `GetWorldMpInfoReq` (in co-op from the world mode), and `GetOnlinePlayerInfoReq`
  and `GetOnlinePlayerListReq`, answered from multi's co-op directory (`mp.status.get`,
  `mp.status.list`): the target's retcode in official order and the `OnlinePlayerInfo` card built
  from a listing.
  - [x] **In-game:** A opens the Paimon menu's co-op screen alone, then again with B in A's
    world; the screen sets up both times, and the server log shows a `GetWorldMpInfoRsp` each
    time.
  - [x] **In-game:** with accounts A and B online, A opens the Paimon menu's co-op screen and
    searches B's UID; B's card shows with B's name, level, head image and the join button.
  - [x] **In-game:** A searches a UID that is offline, then one no account has; each shows the
    client's player-not-found message.
  - [x] **In-game:** B logs in fresh, so B's world is in single-player mode with no guest since,
    and B's co-op setting is on anything but "no entry"; A refreshes the co-op screen's list of
    nearby players and B is listed. B enters a domain alone; within a few seconds A's search
    for B shows the not-found message and B is gone from A's refreshed list.
  - [x] **In-game:** A joins B's world and goes back to A's own world, leaving B alone in
    co-op mode; B enters a domain. A's search for B still shows B's card and B stays in A's
    list, as official skips the domain check while the world is in co-op mode.
  - [ ] **In-game:** with B online but co-op not yet unlocked (below its adventure rank or
    quest), A searches B's UID; A sees the not-found message, and B is not in A's nearby list.
- `service.rs`: `CoopService`, `start`: the `mp.apply`, `mp.apply_result`, `mp.match_join`,
  `home.drop` and `home.enter` subjects of this game.
- `testing.rs`: Test-only: co-op test worlds and players, `into_dungeon`, the queued packets
  (`sent`, `mp_flags`), the `Coop` harness (one game or two on one bus, a fake `player.locate`,
  the gate's side of a transfer; `launch_on` over a harness of the caller's, `born_as` with
  another hero).
- `world_chat.rs`: `PlayerChatReq` handler (official `onPlayerChatReq`): typed lines and icons to
  every world player on channel 0, its retcodes, and `ChatPace`, the per-player flood check with
  `PlayerChatCDNotify`; the 7.2 `CONST_VALUE_MP_CHAT_PARAM` limits.
  - [x] **In-game:** with A in B's world, A types a message and an emoji in the co-op chat; both
    clients show it under A's name, and B's reply shows on both.
  - [x] **In-game:** with A in B's world, A sends a line holding a system-keyboard emoji; the send
    fails (130) and B sees nothing.
