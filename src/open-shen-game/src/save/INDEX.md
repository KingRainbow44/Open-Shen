# Index of `save/`

Saving players: the one leave path, the save cadence, the saver task and its per-aggregate state,
the save-wait cache, the shutdown flush, the envelope and the offline op runner.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cadence.rs`: `LastSave`, the per-player wall timer, `check`: `before_save`, then a dirty save
  once the interval passed (the owner's dirty blocks alone for a clean player), then the ping timeout. `request_save`, the `RequestSave` executor.
- `envelope.rs`: `encode_player`, `decode_player` (runs the envelope format steps),
  `seal_player`, `open_player`, `BlockGroups` and `encode_block`, `decode_block`, `seal_block`,
  `open_block`, `HOME_FORMAT` and `encode_home`, `decode_home`, `seal_home`, `open_home`,
  `EnvelopeError`.
- `mod.rs`: `leave_world`, `leave_stopping_world`, `LeaveReason`, `save_now` (after
  `before_save`: world-dungeon's `persistent::snapshot_live`), `save_blocks`,
  `SaveVersions` (player and block row versions), the owner's dirty block saves with every save
  and leave (a leave settles what its `Leaving` hooks queued first), `enter_save_wait` (every block of the owner's big world in the entry), a disconnect leaving the dungeon candidate team and stopping the current avatar's stamina timer first, held or not, the reconnect hold (quest entities the player created removed first, the co-op directory told the session is gone), the aborted leave (peer back and scene re-entry, held
  again once with no client, then unsaved and reported lost, a kick goes ahead unsaved) and its
  retry in a stopping world, the `PlayerLogoutReq` handler, the `PlayerForceExitReq` handler
  (answered, then the candidate team left as a disconnect and the same `Logout` leave), the
  co-op directory removal of a listed player once its leave is certain (not for a transfer); a
  `Transfer` leave keeps the session `Transferring` for the login's transfer and dissolves a
  host's world first.
  - [ ] **In-game:** log in, then stop the game server with Ctrl-C; the client shows the server
    shutdown prompt, the log names no player lost, and after a restart the avatar spawns where it
    stood.
  - [ ] **In-game:** walk somewhere new, close the client, log in within five seconds; the avatar is
    where it stood and the server log shows a rebind, not a load.
  - [ ] **In-game:** walk somewhere new, close the client, wait three minutes, log in; the avatar is
    where it stood and the server log shows a load, not a rebind.
  - [ ] **In-game:** pick an apple and investigate a search point, stop the game server with
    Ctrl-C, start it and log in; the apple and the search point are both still gone.
  - [x] **In-game:** with two 7.2 clients on two game servers, A joins B's world, then B picks
    Exit to Login Interface from the Paimon menu; the game log shows "player <B> left: Logout"
    and A is sent home at once with `KICK_BY_HOST_LOGOUT`, not after the two-minute hold.
  - [ ] **In-game:** with two 7.2 clients, A and B form a co-op domain candidate team with B not
    the leader, then B picks Exit to Login Interface; A gets
    `DungeonCandidateTeamPlayerLeaveNotify` with `TPLR_DISCONNECT` and B leaves A's team panel.
- `offline.rs`: Offline ops: `OfflineOpKind` (`is_handoff`), `OfflineOpCursor` and its
  `OFFLINE_OP_CURSOR` part, `OfflineOpHandler`, `OfflineOpTable`, the runner (`pending`, `run`,
  `apply`, `OpOutcome::Handoff` and `RunStop::Relay` for `SendMail`), the login list and its
  `catch_up` once attached, the driver (park through dbgate or relay a mail to multi after the
  flush, a 60 s retry while held, nothing applied on the born screen), `apply_through` and
  `deliver_offline_ops` for pushes, `after_ack` and `trim` (asked by every save until dbgate
  confirms it), the `GrantItems` and `ChargeBack` handlers, the `open_shen_game_offline_op*`
  counters.
  - [ ] **In-game:** with the player logged out, append a `GrantItems` op of 100 Mora (item 202)
    for its uid through dbgate's `offline_op.append`, log in; the Mora counter shows 100 more than
    before, and a relog does not add it again.
  - [ ] **In-game:** with the player logged out holding 50 primogems, append a `ChargeBack` op of
    100 primogems (currency 201) for its uid through dbgate's `offline_op.append`, log in; the
    primogem counter reads 0 with 50 owed, and after a grant of 80 primogems it reads 30.
  - [ ] **In-game:** with the player logged out, grant 100 Mora through the admin CLI, log in; the
    Mora counter shows 100 more than before, and a relog does not add it again.
  - [ ] **In-game:** with the player logged in, grant 10 Fragile Resin through the admin CLI; the
    item appears in the bag without a relog.
  - [ ] **In-game:** with the player logged out, grant an item id the pack does not have through the
    admin CLI, log in; the login succeeds, and the admin dead-letter list shows the op with its
    reason. Discard it; the list is empty and a relog adds nothing.
- `queue.rs`: `SaveQueue`, `SaveJob`, `SaveBody`, `AfterAck`, `SaveEvent`, `AckOutcome` (only
  `Written` trims, `ReleaseHome` releases), `AggregateKey` (the player, each block row on its
  own, and an owner's home), `SaveEvent::key`, the saver task sealing and sending `player.save`,
  `block.save` and `home.save`, `report_lost` for state dropped unsaved
  until a later save lands, `open_shen_game_save_sealed_bytes`, `open_shen_game_saves_total` (an
  ack labelled by its `AckOutcome`).
- `retired.rs`: `RETIRED_TAGS`, save tags never to be registered again.
- `shutdown.rs`: `flush`: cuts save backoffs every second, waits up to `save_drain_timeout_ms`
  for every queued save and reports those left, refused or lost.
  - [ ] **In-game:** open a chest, then stop the game server with Ctrl-C at once; start it and log
    in; the chest is opened and its rewards are in the bag.
- `state.rs`: `AggregateState`: one job in flight and one queued, stale and foreign replies, the
  retry backoff.
- `wait.rs`: `SaveWaitCache`, `SaveWaitEntry`, `WaitingBlock`, `BlockCoverage`: left players
  whose player or block saves are not all acknowledged yet, with their blocks; a home ack
  completes nothing.
