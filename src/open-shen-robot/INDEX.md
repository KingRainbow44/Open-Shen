# Index of `open-shen-robot/`

Replays a recorded real-client session against a server through sdk, dispatch and gate as the client
it was recorded from, and compares the replies with the recorded ones, so a packet-only in-game
check can keep its tick across a change (plan 085). `swarm` logs thousands of such clients in at
once for load tests (plan 095).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Cargo.toml`: Binary `open-shen-robot`; `open-shen-kcp`'s `Control` as the client side of KCP.
- `src/codec/json.rs`: `read_message`, the gate log's JSON back into a `DynamicMessage`: enums by
  name, 64-bit strings, base64 bytes, payloads, maps, `_unknown` fields.
- `src/codec/mod.rs`: `encode_client` (the log's JSON body to a client version's bytes through the
  base descriptors), `decode_server`, the client frame codec and `Chunks`; round trips of logged
  bodies.
- `src/compare.rs`: `compare` and `Verdict`: watched kinds in order, then fields, minus noisy
  pushes, volatile fields (times, tokens, seeds, guids, entity ids) and the check's `IgnoreRule`s.
- `src/main.rs`: `record`, `replay`, `compare`, `hash-password`, `swarm` and `swarm-merge`;
  `REPLAY_PASSWORD`; exit 0 same, 1 diff, 2 error.
- `src/recording/log.rs`: `parse_line`, one `client packet`, `undecodable client packet` or `server
  packet` trace line with its body unescaped and its session's client version.
- `src/recording/mod.rs`: `check.toml` (`CheckFile`, its `version` `v72` when absent),
  `client.ndjson` (`Sent`, union entries nested), `golden.ndjson` and `replies.ndjson` (`Received`),
  and `extract` from log packets.
- `src/replay/client.rs`: The sdk password and combo logins, the plain cur region answer (gate,
  region pad, ticket) decoded in the client version's numbering, `client_version`, `GateSession`
  (KCP handshake, frames sealed with the region pad then the session pad, chunked frames joined, the
  gate's disconnect as `Closed`), connects resent up to 3 times, acks flushed as soon as datagrams
  arrive.
- `src/replay/mod.rs`: `run`: the recorded schedule, waits on anchor replies (token, login, scene
  entry steps), the login fields swapped, `UnionCmdNotify` rebuilt, the session pad switch.
- `src/replay/rewrite.rs`: `Rewriter`: server-assigned entity ids and `enter_scene_token` learned
  from each reply beside its golden counterpart, the client clock shifted.
- `src/swarm/merge.rs`: `merge_summaries` and `merge_timelines` (shards lined up by wall clock)
  for `swarm-merge`.
- `src/swarm/mod.rs`: `swarm`'s options (`SwarmArgs`), the runtime, one task per robot, the lag
  probe, the timeline sampler and metrics scrapes, Ctrl-C, aborted robots, the swarm's own CPU,
  the report files, `merge_run`; `SWARM_PASSWORD`.
- `src/swarm/packets.rs`: The bodies a robot sends as log JSON: login, born, scene entry steps,
  the recorded 7.2 login's request burst (`login_burst`), `PingReq`, the walk and hit unions, the
  co-op apply, agree and join, the open state chat command, `PlayerLogoutReq`.
- `src/swarm/pings.rs`: `Pings`: pings in flight by seq, timed from their planned send, late and
  lost counts (`PingCounts`).
- `src/swarm/plan.rs`: `Scenario`, `Mix`, `Ramp`, `Shard`, `parse_duration`, `check_prefix` (the
  `swarm` marker), and `plan`: scenarios interleaved by weight, co-op groups of 4 kept in one
  shard.
- `src/swarm/prom.rs`: `totals` (a Prometheus page summed by name, quantiles and ratios at their
  highest, `state` labels kept apart) and `process_label`.
- `src/swarm/report.rs`: `ServerTrack`, the mergeable `Summary` (histograms and raw totals),
  `summarize`, the text table, `clients.csv` and `timeline.csv`, the metric `keys`.
- `src/swarm/robot.rs`: One robot: sdk, dispatch, gate, token, login, born, scene entry, then its
  scenario on a fixed schedule until the end, decoding only the kinds it answers, then
  `PlayerLogoutReq` and the disconnect; `Shared`,
  `Live`, `ClientReport`, `Outcome` (server-side, swarm-side, aborted).
- `src/swarm/stats.rs`: The log-linear `Histogram`, the timeline `Sample` and `suggest_load_max`
  (windowed failures, tick time and lateness, gate busy, swarm lag).
