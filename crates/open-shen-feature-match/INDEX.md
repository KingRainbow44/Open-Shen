# Index of `open-shen-feature-match/`

Matchmaking, player side (plan 071): the match state and its packets, the calls to multi and its
pushes, general match bans, drafts, the mp play and scene play records and their invites.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_match`.
- `proto/save.proto`: Save messages `MatchCompBin`, `PunishBin`, `PlayRecordBin`; pinned by
  `proto/schema.lock`.
- `src/draft/invite.rs`: `InviteFlow`, `InviteOutcome`, `ActiveInvite`, `Stage`, the deadline timer
  and a leaving guest's refusal, whatever it answered.
- `src/draft/mod.rs`: `DraftOwnerStartInviteReq` (official start checks, activity and island party
  execs refused as closed, an autostart gallery refused with `FAIL` until it has an executor, a
  lone owner's draft run at once), `DraftGuestReplyInviteReq` and
  `DraftGuestReplyTwiceConfirmReq` through `guest_reply`, the second round only for flagged rows,
  the result notifies, `MoveToDraftPositions` (a gallery exec's players, at the invite all-agree or
  a lone owner's start), `RunDraftExec` and `DraftExec`.
- `src/facts.rs`: `MatchFacts`, the world facts the checks read (members, dungeon, enabled scene
  play battles); written by the seam only.
- `src/lib.rs`: `PLUGIN` (`feature-match`), `MAX_WORLD_PLAYERS`, the logout cancel, the burst
  rank `RANK_SCENE_PLAY` pinned to the game's table.
- `src/match_state/events.rs`: `MatchEvent` and `on_match_event`: multi's pushes into state, the
  confirm prompts (a general team's on multi's drawn param; a lone card game player's with the AI
  seat, named and pictured from the pack or `FALLBACK_AI_PICTURE`), the general and card game
  confirm and dismiss notifies, a formed general team's play started by its first member with the
  team's profiles, a formed card game team's stop.
- `src/match_state/join.rs`: The intents `SetWorldMpMode` (a dungeon host's world only once it holds
  two players, official `onMatchIdentityNotify`), `PreApproveGuests` (360 s `SLOT`),
  `JoinHostWorld`, `StartMatchedPlay` (an mp play host's once its world holds the row's
  `minPlayers`, again for each matched guest that joins; the game's executor gives an open scene
  play its match battle); `agreed_result` for 033's join executor; membership reports and the 10 s
  unit sync timer.
- `src/match_state/mod.rs`: `MatchState`, `MatchTarget`, `MatchReply`, `RemoveReason`, the info and
  stop notifies, the co-op setting, `on_member_joined`, `on_member_left`, `on_team_started`.
- `src/persist.rs`: The `feature-match/match` save part: bans and play records with their owed
  rewards' world levels and a scene play's source schedule.
- `src/play/mod.rs`: `PlayRecords`, `PlayRecord` (a scene play's `source_schedule` too),
  `PlayPhase`, `PlayKind`, `on_play_opened`, `on_play_closed`, `open_mp_play` and `close_mp_play`
  (official `openMpPlay` and `closeMpPlay`, `MpPlayRefusal`, `ClosedMpPlay`), the login burst's
  `ScenePlayInfoListNotify` (`notify_scene_plays`, sent even empty).
- `src/play/mp.rs`: `MpPlayOwnerCheckReq`, `MpPlayOwnerStartInviteReq` and
  `MpPlayGuestReplyInviteReq` (official `checkInviteFlowCond`, `checkSkipMatchAvailability`, a
  lone owner's match or a skip's `JumpMpPlay`, a start with guests refused until the server-only
  invite countdown is recovered), `MpPlayInvite` and its reply counting, the reply and result
  notifies.
- `src/play/mp_battle.rs`: Official `BaseMpPlay`'s battle on `PlayRecord`: `MpPlayState`,
  `MpPlayBattle`, `clear`, `jump`, `count_step`, `prepare`, `battle`, `settle`, the reward check
  and take, `revert_middle_state` (a stopped mp play match), `drop_limit_type`, and the GM's
  `clear_by_gm` (handing back each play's leftovers) and `force_match_by_gm`.
- `src/play/scene.rs`: `ScenePlayOwnerCheckReq`, `ScenePlayOwnerStartInviteReq` and
  `ScenePlayGuestReplyInviteReq` (official `checkInviteFlowCond`, a lone owner's mp play match or,
  skipping it, the `EnableDirectBattle` intent, a start with guests refused until the server-only
  invite countdown is recovered), `ScenePlayInvite`, the reply and result notifies.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/punish.rs`: `MatchPunish`, `punish` (the force quit hook for the plays), `ban_end`,
  `refresh`, `DAILY_RECOVER`, `PlayerGetForceQuitBanInfoReq` (the running hide and seek play's
  match through the game's `HideAndSeekMatch`, and the next ban's length).
- `src/request.rs`: `check_availability` (official `checkMatchAvailability`), `check_co_op` (the same, then the game's `CoOpCheck` hook, a `CoOpCheckFn`, for every match but a card game), `check_start` (a card game start through the game's `CardGameCheck` hook, a `CardGameCheckFn`; a chess dungeon through `ChessMatchCheck`, a `ChessMatchCheckFn`, else closed; an activity's general match through `ActivityMatchCheck`, an `ActivityMatchCheckFn` answering an `ActivityMatch` of the unit's params, else closed, `MP_MATCH_LIMIT` when a limited one met none),
  `MatchRefusal` (retcode and `punish_end_time`), `PlayerStartMatchReq` (answered before multi
  is called), `PlayerCancelMatchReq`, `PlayerConfirmMatchReq`, the intents `StartMatch`, `CancelMatch`,
  `ConfirmMatch`, `ReportMatchMember`, `SyncMatchUnit`, `MatchPlayer`, `MultiReply` and
  `on_match_reply`.
- `src/testing.rs`: Test-only `Harness` over a hand-built pack, with every intent captured.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 punish rows and the
  148 drafts, 11 of them galleries.
