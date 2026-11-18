# Index of `seam/`

Where world and player crates meet: the `game-seam` plugin, its event routes and intent
executors, and the moderation callout.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `audit.rs`: `AuditCallout` (`[game.audit]` url, timeout, language), the JSON audit body,
  `submit`, `born_action`, `PostFailure`, the `open_shen_game_audit_submit_failures_total`
  counter.
  - [ ] **In-game:** with `[game.audit] url` pointing at a request logger, change the nickname in
    the profile page; the logger receives one `POST` with `queue_key` `nickname` and the new name,
    and the profile shows the name as under review.
- `intents.rs`: Intent executors: `SubmitAudit` (deferred `POST` off the world task).
- `mod.rs`: `PLUGIN` (`game-seam`), registered after world-scene and player-core.
- `routes.rs`: Event routes: `SpeedKick` and `WorldFullKick` to a kick, `PauseChanged` to
  world-scene's `set_paused`.
  - [ ] **In-game:** with `[game.world.speed_check] kick = true`, walk, sprint, swim and glide for
    two minutes; the session stays open.
  - [ ] **In-game:** with `[game.world.speed_check] kick = true`, move the avatar far faster than
    it can run (set its position a long way ahead every frame); the client shows the disconnect
    prompt.
  - [ ] **In-game:** alone in your world, open the Paimon menu and wait one in-game hour's worth
    of seconds; the clock in the time menu has not moved.
