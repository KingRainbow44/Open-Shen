# Index of `coop/`

Co-op: applying to and joining another player's world, the transfer target admission, leaving,
the host's kick, the dissolve, and the home claim matching.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `admit.rs`: `AllowedGuests` (allowances and arriving slots), `Admission`, `admit` (the world a
  transfer login enters: the own world as owner, the host's as guest, else the own world with a
  `JoinPlayerFailNotify` retcode), `host_admits`, `CoopReason` and `coop_reason`, `arrived` (the
  first guest turns the world multiplayer and jumps the host in place).
  - [ ] **In-game:** with accounts A and B on one game server, A applies to join B from the
    co-op menu; B sees the request and accepts; B's screen reloads in place as A arrives; A's
    loading screen clears in B's world next to B, A's client accepts the second
    `PlayerLoginRsp`, and each sees the other's avatar move.
  - [ ] **In-game:** repeat with A and B on two game servers (forced by node's chooser); same
    result, and the gate log shows A's session re-pointed to B's server.
- `apply.rs`: `PlayerApplyEnterMpReq`, `PlayerApplyEnterMpResultReq` and
  `GetPlayerMpModeAvailabilityReq` handlers, `Applying`, `ApplyBook`, the applying window and
  apply expiry timers, `serve_apply` (`mp.apply` on the host's game) and `deliver`
  (`mp.apply_result` on the guest's game, which starts the guest's transfer).
  - [ ] **In-game:** A applies to join B and B lets the request run out; note how long B's prompt
    stays up and that A's client shows the refusal.
  - [ ] **In-game:** A applies to join B and B declines; A's client shows the refusal and A stays
    in its own world.
- `home.rs`: `HomeClaim`, the `CrossWorldTransfer` handler (only the own big world is reachable),
  `on_drop` for `home.drop` and `on_conflicting_homes`, which match the claim and log that the
  unload is not built.
- `judge.rs`: The official guest and host apply checks (`guest_can_apply`, `host_judges`,
  `agree_slots`), `can_kick`, `can_back`; `OPEN_STATE_MULTIPLAYER`, `MAX_WORLD_PLAYERS`.
- `leave.rs`: `BackMyWorldReq` and `SceneKickPlayerReq` handlers, `dissolve` (guests sent home
  before the host leaves), `left` (`PlayerLeftWorld`, single mode after the last guest).
  - [ ] **In-game:** as A in B's world, choose to return to your own world; A's client shows the
    quit, loads into A's world where A stood before joining, and B's world shows A gone.
  - [ ] **In-game:** as B, kick A from the co-op menu; A's client shows the kick and loads into
    A's own world.
  - [ ] **In-game:** with A in B's world, close B's client and wait two minutes; A stays in B's
    world until then, then sees the host-logout quit and loads into A's own world.
- `matchjoin.rs`: `pre_approve` and `set_world_mp_mode` for match joins.
- `service.rs`: `CoopService`, `start`: the `mp.apply`, `mp.apply_result` and `home.drop`
  subjects of this game.
- `testing.rs`: Test-only: co-op test worlds and players, the `Coop` harness (one game or two on
  one bus, a fake `player.locate`, the gate's side of a transfer).
