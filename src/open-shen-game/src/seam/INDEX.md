# Index of `seam/`

Where world and player crates meet: the `game-seam` plugin, its event routes, intent executors
and info hooks, and the moderation callout.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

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
  multiplayer only. The `InfoHooks::entity` hook: an avatar's `PROP_LEVEL` pair and player-core's
  `fight_prop_map` totals.
  - [ ] **In-game:** finish the born screen with a fresh account; the numbers on the field HP bar
    read `912/912`, the level 1 traveler's max HP, not `0/0` or blank.
  - [ ] **In-game:** in co-op, the guest joins; the host's party list shows the guest's avatar
    with a full HP bar, not empty or missing, and the guest sees the host's the same way.
  - [ ] **In-game:** in co-op, the guest joins; both party bars show the other player's avatar
    with its level, and opening the co-op party view shows that avatar's details.
- `intents.rs`: Intent executors: `SubmitAudit` (deferred `POST` off the world task, tracked by
  `RuntimeEnv::audits`).
- `mod.rs`: `PLUGIN` (`game-seam`), registered last by `GameBuilder`.
- `routes.rs`: Event routes: `SpeedKick` and `WorldFullKick` to a kick with no reconnect hold,
  `PauseChanged` to world-scene's `set_paused`.
  - [ ] **In-game:** with `[game.world.speed_check] kick = true`, walk, sprint, swim and glide for
    two minutes; the session stays open.
  - [ ] **In-game:** with `[game.world.speed_check] kick = true`, move the avatar far faster than
    it can run (set its position a long way ahead every frame); the client shows the disconnect
    prompt.
  - [ ] **In-game:** once 054's `PlayerSetPauseReq` is handled (nothing emits `PauseChanged`
    before that), alone in your world, open the Paimon menu and wait one in-game hour's worth of
    seconds; the clock in the time menu has not moved.
