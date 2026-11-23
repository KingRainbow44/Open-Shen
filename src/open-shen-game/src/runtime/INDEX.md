# Index of `runtime/`

The game's world runtime: one tokio task per world, the tunnel reader that routes client
packets to it, dispatch, settle and the flush back to the gates.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `clock.rs`: `RuntimeClock`, monotonic unix millis that follow paused tokio time (`real_now`)
  plus the region's admin offset shared by every clone (`now`, `set_offset_ms`); `instant_at`.
- `clock_setting.rs`: `follow`, sdk's `clock/<region>` setting into the clock's offset, listed at
  start and every 60 s and taken from `G.sdk.setting.changed` between; a non-zero one logs at
  `warn!`.
  - [ ] **In-game:** type `time shift +1d` on stdin; the server log warns that the region clock
    runs +86400s, and after logging out for 30 s and back in the Spiral Abyss menu's reset
    countdown is a day shorter. `time reset`; the log says the clock is back to real time.
- `config.rs`: `RuntimeConfig` (`[game.runtime]`) and its defaults; the `panic = "abort"` guard
  test on the root `Cargo.toml`.
- `directory.rs`: `WorldKey`, `WorldTaskId`, `WorldHandle` (`try_packet`, `run`, `shutdown`,
  `finished`), `WorldDirectory` (`get_or_start`), `RuntimeEnv`, `WorldError`, `InboundError`,
  `PendingHomeCalls` (the latest call per `HomeFact` for an unloaded home, in memory),
  `HomeHosts` (the per-owner home start lock holding the last home world started, and the
  epochs node granted here until each is released, `held` for an owner's).
- `dispatch.rs`: `WorldTask::dispatch`: player lookup, base decode, handler, settle, the response
  pushed behind everything the request caused.
- `flush.rs`: `resolve` (recipient to attached uids, `Scene` through `players_in_scene`), `group`
  (one `GateBatch` per tunnel, entries in outbox order, one encode per entry, frames past the
  tunnel cap dropped and their receivers returned for a kick), `send` (frame or fan-out per entry).
  - [ ] **In-game:** (M6 co-op, M2 `ShowReminder`) host account that has not solved group
    133001004's seelie puzzle; with the guest already in the host's scene 3, one player walks into
    region 4018 near (1989, 221, -1564) for the first time since the group loaded; reminder
    1110244 shows on both clients.
- `guard.rs`: `PanicWindow`, `panic_message`, and the scene-entry requests whose panic kicks the
  session.
- `input.rs`: `WorldInput`, `InboundPacket`, `WorldCx` (`attach`, `detach`, `kick`, `players`,
  `settle`), `defer` and the `Deferred` queue.
- `sessions.rs`: `SessionTable` (`Route` per `SessionKey`, `kick`, `end_transfer`), `SessionRef`,
  `run_tunnel_reader`: `Opened`, `Frame`, `Closed` and `Lost` handling, the full-inbox kick;
  `Login` sessions go to the login driver, closed `InWorld` ones to `leave_world`.
- `stats.rs`: `WorldStats`, the `open_shen_game_*` metrics, `aoi_growth` (the `aoi_*` counters from
  `AoiStats`), their descriptions (player-quest's exec failure counter too) and `throttle`.
  - [ ] **In-game:** log in fresh and walk across a few AOI cells while reading the game's
    `/metrics`; `aoi_relocations_total`, `aoi_appears_total` and `aoi_disappears_total` grow.
- `task.rs`: `WorldTask`: the world seed (with the world's `ServerCalls`), the select loop,
  running and sleeping, idle unload, tick and timer wakes, the AOI counter growth after each wake,
  the panic guard and schedule rebuild, deferred calls, `supervise`; a stopping world leaves every
  present player through `leave_stopping_world`, the owner first so its dissolve sends the guests
  home, then a home world saves its home (`home_save::on_stop`); a dead one reports them to node.
  - [ ] **In-game:** log in fresh and walk and glide around for two minutes; no disconnect, no
    rubber-banding, and the ping display stays steady.
  - [ ] **In-game:** teleport between two unlocked waypoints ten times in a row; each loading
    screen clears and the avatar lands on the chosen waypoint every time.
  - [ ] **In-game:** log out, then log back in within ten seconds; the avatar appears where it
    stood, with the same team and HP.
- `testing.rs`: Test-only: `RuntimeEnv` builders, `test_pack`, `fixture_pack` (the resources
  crate's `pack-minimal`), `copy_dir` (to patch a copy of it), `scene_three_preset`, `unlaid_preset`, in-process gate tunnels (`Link`, `Gate`), fake
  `Dbgate` (offline op lists answered from its queue unless held until `release_lists`, rows held
  until the next list answered, parks, trims and appends left to the test, block rows written at
  once unless held and loaded a row a page, `block.load` requests counted), `Node` (a server list
  naming one multi partition), `Sdk` and `Multi` (partition 0's `mail.send`, `mail.list` and
  `mail.claim`, answered by the test, and the `push.mail`, `push.social` and `mail.global`
  publishes) services, `MpRemovals` (partition 0's `mp.status.remove`), `Homes` (node's home
  claim at `HOME_EPOCH` or `HOSTED_ELSEWHERE` and release, dbgate's home rows, saves held on
  request and answered `STALE` at or below the row's version), the login `Harness`
  (`with_world` for real plugins, `with_offline_ops` for a handler table, `start` for both,
  `multi` for the fake multi, `homes` for `Homes`, `mp_removals`, `serve_locate`, `peer` for a
  second game on the bus as `Peer`) and the `LEVEL` saved test component.
