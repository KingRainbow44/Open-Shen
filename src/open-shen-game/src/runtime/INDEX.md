# Index of `runtime/`

The game's world runtime: one tokio task per world, the tunnel reader that routes client
packets to it, dispatch, settle and the flush back to the gates.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `clock.rs`: `RuntimeClock`, monotonic unix millis that follow paused tokio time (`real_now`)
  plus the region's admin offset, a transport `ClockOffset` shared by every clone (`now`,
  `set_offset_ms`, `offset` for `follow_clock`); `instant_at`.
- `config.rs`: `RuntimeConfig` (`[game.runtime]`) and its defaults; the `panic = "abort"` guard
  test on the root `Cargo.toml`.
- `directory.rs`: `WorldKey`, `WorldTaskId` (`get`), `WorldHandle` (`try_packet`, `try_run` within half the inbox, `run`, `shutdown`,
  `finished`), `WorldDirectory` (`get_or_start`, `handles` with sleeping worlds, `by_task`, `wait` bounded,
  naming the worlds still running), `RuntimeEnv` (with feature `plugins`, the loaded plugins), `WorldError`, `InboundError`,
  `PendingHomeCalls` (the latest call per `HomeFact` for an unloaded home, in memory),
  `HomeHosts` (the per-owner home start lock holding the last home world started, and the
  epochs node granted here until each is released, `held` for an owner's).
- `dispatch.rs`: `WorldTask::dispatch`: player lookup, `LastPing` stamped on every client packet, the plugins' to-server hooks (feature `plugins`), the frame's rtt kept as `PlayerRtt`, base decode, handler, settle, the response
  pushed behind everything the request caused.
- `flush.rs`: `resolve` (recipient to attached uids, `Scene` through `players_in_scene`), `group`
  (one `GateBatch` per tunnel, entries in outbox order, one encode per entry then the plugins'
  to-client hooks (feature `plugins`) and what they send, frames past the tunnel cap dropped and their receivers
  returned for a kick), `send` (frame or fan-out per entry).
- `guard.rs`: `PanicWindow`, `panic_message`, and the scene-entry requests whose panic kicks the
  session.
- `input.rs`: `WorldInput`, `InboundPacket`, `WorldCx` (`attach`, `detach`, `kick`, `players`,
  `settle`, `flush`), `defer` and the `Deferred` queue.
- `input_cost.rs`: Test-only, ignored unless run by name with `OPEN_SHEN_TEST_PACK`: two players
  born on the real pack, joined in the host's world at a hilichurl camp, fed a co-op input mix
  (moves, animator changes, ability invokes, AI sync, path queries, pings); prints the cost per
  input, mixed and per kind, and one authority refresh over the loaded entities. A second bench has
  the guest leave and rejoin three times and prints the longest wait of a call queued on the
  host's world for each; `OPEN_SHEN_TEST_HOST_SAVE` and `OPEN_SHEN_TEST_GUEST_SAVE`
  (`<uid>:<path>` of a `player.blob`) load saved players instead of born ones. A third logs the
  phase times of a saved player's own-world login (`OPEN_SHEN_TEST_GUEST_SAVE`), after a born
  player has warmed the startability memo.
- `laps.rs`: `Laps`, the phase lap times of one world call, for the `enter of` and `leave of`
  debug lines.
- `repeats.rs`: `ServerValueWrites`, the last value a session wrote to each server value; the reader
  drops a write of the same value again before it reaches a world's inbox.
- `sessions.rs`: `SessionTable` (`Route` per `SessionKey`, `kick`, `end_transfer`), `SessionRef`,
  `run_tunnel_reader`: `Opened`, `Frame`, `Closed` and `Lost` handling, the full-inbox kick;
  `Login` sessions go to the login driver, closed `InWorld` ones to `leave_world`.
- `stats.rs`: `WorldStats`, the `open_shen_game_*` metrics (tick time, lateness, period and overruns
  among them),
  `aoi_growth` (the `aoi_*` counters from `AoiStats`), their descriptions (player-quest's exec
  failure counter too) and `throttle`.
- `task.rs`: `WorldTask`: the world seed (with the world's `ServerCalls` and, when plugins
  loaded, their `PluginWorld`), the select loop,
  running and sleeping, idle unload, tick and timer wakes, a world call, deferred call, tick or
  timer wake slower than `slow_input_ms` warned with its own time, the AOI counter growth after each wake,
  the panic guard and schedule rebuild, deferred calls (at most `max_signals` per drain, the rest
  in a wake of their own), `supervise` (a heap trim after each stop); a lowered admin offset takes
  the world's clock, wall timers and save and ping stamps back with it, and a raised one moves the
  ping stamps forward, so the ping timeout never reads the jump; an offset moved either way queues
  `WallClockShifted`, ahead of the rewind's `WallClockRewound`; a stopping world leaves every
  present player through `leave_stopping_world`, the owner first so its dissolve sends the guests
  home, then a home world saves its home (`home::save::on_stop`); a dead one reports them to node.
- `testing.rs`: Test-only: `RuntimeEnv` builders, `test_pack`, `fixture_pack` (the resources
  crate's `pack-minimal`), `copy_dir` (to patch a copy of it), `scene_three_preset`, `unlaid_preset`, in-process gate tunnels (`Link`, `Gate`), fake
  `Dbgate` (offline op lists answered from its queue unless held until `release_lists`, rows held
  until the next list answered, parks, trims and appends left to the test, block rows written at
  once unless held and loaded a row a page, `block.load` requests counted), `Node` (a server list
  naming one multi partition), `Sdk` and `Multi` (partition 0's `mail.send`, `mail.list` and
  `mail.claim`, answered by the test, and the `push.mail`, `push.social` and `mail.global`
  publishes) services, `MpRemovals` (partition 0's `mp.status.remove`), `Briefs` (a server list
  and partition 0's `social.brief.peek` answered from the briefs a test publishes), `Homes`
  (node's home claim at `HOME_EPOCH` or `HOSTED_ELSEWHERE` and release, dbgate's home rows, saves
  held on request and answered `STALE` at or below the row's version), the login `Harness`
  (`with_world` for real plugins, `with_offline_ops` for a handler table, `start` for both,
  `multi` for the fake multi, `homes` for `Homes`, `mp_removals`, `serve_locate`, `peer` for a
  second game on the bus as `Peer`), the `LEVEL` saved test component and
  `record_avatar_changes` with `avatar_changes` (settled `CurrentAvatarChanged` pairs).
- `trim.rs`: `after_world_stop`, one glibc `malloc_trim` 5 s after the first of a run of world
  stops, so an unloaded world's pages go back to the OS.
