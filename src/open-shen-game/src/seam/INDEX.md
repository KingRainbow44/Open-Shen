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
  `RuntimeEnv::audits`), `RequestSave` (save's `request_save`).
- `interact.rs`: The `GadgetInteractReq` handler: world-gadget's `plan` and `record_distance`,
  player-core's `check_cost`, the reward rolled with `drop::roll` at the player's level, then
  `check_loose` for a chest or `check_grant` for a gather point or a caught env animal, under
  `OPEN_CHEST`, `GATHER` or `MONSTER_ENV_ANIMAL`;
  only then `pay`, world-gadget's `apply` and `grant`. A failed roll answers `FAIL` and a drop
  that can reach an item `classify` refuses (an artifact the pack's weights cannot roll, a
  `useOnGain` material) answers `GADGET_INTERACT_COND_NOT_MEET`, so the chest stays closed. Every
  item goes to the bag until world drops exist.
  - [ ] **In-game:** with a pack whose `Server/DropTable.json` is seeded, open a common chest
    whose script names `chest_drop_id = 1002000` (Mora only in the AstaPS-Resource seed); it
    opens and the Mora reaches the bag. On the 7.2.0 pack, which has no drop overlay yet, the
    same chest refuses and stays closed. Chests that name only a `drop_tag` refuse until a chest
    drop mapping exists, and chests whose drop can roll an artifact refuse every time unless the
    pack holds the reliquary weight overlays. A chest
    on `chest_drop_id = 1000100`, an empty row in the seed, opens with nothing, as official.
  - [ ] **In-game:** with the material bag at its kind limit (lower `[game.player.bag]`), open a
    chest that drops a material you do not hold; the full-bag notice shows, the chest stays
    closed, and it opens once a material kind is freed.
  - [ ] **In-game:** pick a Windwheel Aster; it disappears and one Windwheel Aster is in the bag.
    Return after `respawn_after`; it is back.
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
