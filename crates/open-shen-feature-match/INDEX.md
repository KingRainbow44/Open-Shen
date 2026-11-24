# Index of `open-shen-feature-match/`

Matchmaking, player side (plan 071): the match state and its packets, the calls to multi and its
pushes, general match bans, drafts and the mp play and scene play records.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_match`.
- `proto/save.proto`: Save messages `MatchCompBin`, `PunishBin`, `PlayRecordBin`; pinned by
  `proto/schema.lock`.
- `src/draft.rs`: `DraftOwnerStartInviteReq` (official start checks, activity and island party
  execs refused as closed, an autostart gallery refused with `FAIL` until it has an executor, a
  lone owner's draft run at once), `DraftGuestReplyInviteReq` and
  `DraftGuestReplyTwiceConfirmReq` through `guest_reply`, the second round only for flagged rows,
  the result notifies, `MoveToDraftPositions` (a gallery exec's players, at the invite all-agree or
  a lone owner's start), `RunDraftExec` and `DraftExec`.
  - [ ] **In-game:** as host with a guest in the world, start a gallery draft at its NPC; the
    guest gets the invite, both confirm twice, and the gallery starts.
  - [ ] **In-game:** as host with a guest in the world, start a gallery draft and refuse on the
    guest; the host sees the refusal and the draft ends without starting the gallery.
  - [ ] **In-game:** as host with a guest in the world, start a draft whose exec is an activity
    minigame; the start is refused and no invite reaches the guest.
  - [ ] **In-game:** alone in the own world, start a gallery draft at its NPC; no invite shows and
    the gallery starts at once.
  - [ ] **In-game:** as host with a guest in the world, start a draft whose exec is
    `DRAFT_EXEC_AUTOSTART_GALLERY` with no island party sub type; the start answers `FAIL`, no
    invite reaches the guest and nobody is moved.
- `src/events.rs`: `MatchEvent` and `on_match_event`: multi's pushes into state, the confirm
  prompts, the general and card game confirm and dismiss notifies, a formed team's play started
  by its first member.
  - [ ] **In-game:** two accounts match the same domain; the single player sees the confirm prompt
    and accepts; the guest loads into the host's world, the host opens the domain team at the
    entrance and both enter together.
  - [ ] **In-game:** as the guest, decline the confirm prompt; the prompt closes and the host's
    banner keeps matching.
  - [ ] **In-game:** two accounts with valid decks start card game matching; both see the confirm
    prompt, both accept, and both load into one duel table.
- `src/facts.rs`: `MatchFacts`, the world facts the checks read; written by the seam only.
- `src/invite.rs`: `InviteFlow`, `InviteOutcome`, `ActiveInvite`, `Stage`, the deadline timer and
  a leaving guest's refusal, whatever it answered.
- `src/join.rs`: The intents `SetWorldMpMode` (a dungeon host's world only once it holds two
  players, official `onMatchIdentityNotify`), `PreApproveGuests` (360 s `SLOT`),
  `JoinHostWorld`, `StartMatchedPlay` (an mp play host's once its world holds the row's
  `minPlayers`, again for each matched guest that joins; no crate executes it yet);
  `agreed_result` for 033's join executor;
  membership reports and the 10 s unit sync timer.
  - [ ] **In-game:** with two 7.2 clients at Valley of Remembrance (`tp 1710 258 -663 3`), B
    starts matching Domain 5008 alone and cancels, then A starts matching 5008 and B starts
    again; B gets the confirm prompt for A's world instead of a host banner of its own.
- `src/lib.rs`: `PLUGIN` (`feature-match`), `MAX_WORLD_PLAYERS`, the logout cancel, the burst
  rank `RANK_SCENE_PLAY` pinned to the game's table.
- `src/match_state.rs`: `MatchState`, `MatchTarget`, `MatchReply`, `RemoveReason`, the info and
  stop notifies, the co-op setting, `on_member_joined`, `on_member_left`, `on_team_started`.
  - [ ] **In-game:** a host with one guest in the world invites the guest to the domain team while
    still matching; the matching banner disappears and the team prompt shows.
- `src/persist.rs`: The `feature-match/match` save part: bans and play records.
- `src/play.rs`: `PlayRecords`, `PlayRecord`, `PlayPhase`, `PlayKind`, `on_play_opened`,
  `on_play_closed`, the login burst's `ScenePlayInfoListNotify` (`notify_scene_plays`, sent even
  empty).
  - [ ] **In-game:** log in; the gate trace shows `ScenePlayInfoListNotify` (27732) once in the
    login burst, with no undecodable frame.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/punish.rs`: `MatchPunish`, `punish` (the force quit hook for the plays), `ban_end`,
  `refresh`, `DAILY_RECOVER`, `PlayerGetForceQuitBanInfoReq` (answered empty while hide and seek
  is stub-only).
- `src/request.rs`: `check_start` (a card game start through the game's `CardGameCheck` hook, a `CardGameCheckFn`),
  `MatchRefusal` (retcode and `punish_end_time`), `PlayerStartMatchReq` (answered before multi
  is called), `PlayerCancelMatchReq`, `PlayerConfirmMatchReq`, the intents `StartMatch`, `CancelMatch`,
  `ConfirmMatch`, `ReportMatchMember`, `SyncMatchUnit`, `MatchPlayer`, `MultiReply` and
  `on_match_reply`.
  - [ ] **In-game:** at a domain entrance choose co-op matching; the matching banner with an
    estimate shows. Cancel; the banner disappears.
  - [ ] **In-game:** start co-op matching for a domain with the world set to "enter after apply";
    the co-op setting shows "enter freely" while matching and "enter after apply" after cancelling.
    Start card game matching; the setting does not change.
- `src/testing.rs`: Test-only `Harness` over a hand-built pack, with every intent captured.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 punish rows and the
  148 drafts, 11 of them galleries.
