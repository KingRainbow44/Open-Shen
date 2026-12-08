# Index of `open-shen-robot/`

Replays a recorded real-client session against a server through sdk, dispatch and gate as the
7.2 client, and compares the replies with the recorded ones, so a packet-only in-game check can
keep its tick across a change (plan 085).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Cargo.toml`: Binary `open-shen-robot`; `open-shen-kcp`'s `Control` as the client side of KCP.
- `src/codec/json.rs`: `read_message`, the gate log's JSON back into a `DynamicMessage`: enums by
  name, 64-bit strings, base64 bytes, payloads, maps, `_unknown` fields.
- `src/codec/mod.rs`: `encode_client` (the log's JSON body to 7.2 bytes through the base
  descriptors), `decode_server`, the client frame codec and `Chunks`; round trips of logged bodies.
- `src/compare.rs`: `compare` and `Verdict`: watched kinds in order, then fields, minus noisy
  pushes, volatile fields (times, tokens, seeds, guids, entity ids) and the check's `IgnoreRule`s.
- `src/main.rs`: `record`, `replay`, `compare` and `hash-password`; `REPLAY_PASSWORD`; exit 0
  same, 1 diff, 2 error.
- `src/recording/log.rs`: `parse_line`, one `client packet`, `undecodable client packet` or `server
  packet` trace line with its body unescaped.
- `src/recording/mod.rs`: `check.toml` (`CheckFile`), `client.ndjson` (`Sent`, union entries
  nested), `golden.ndjson` and `replies.ndjson` (`Received`), and `extract` from log packets.
- `src/replay/client.rs`: The sdk password and combo logins, the plain cur region answer (gate,
  region pad, ticket) decoded in the 7.2 numbering, `GateSession` (KCP handshake, frames sealed with
  the region pad then the session pad, chunked frames joined).
- `src/replay/mod.rs`: `run`: the recorded schedule, waits on anchor replies (token, login, scene
  entry steps), the login fields swapped, `UnionCmdNotify` rebuilt, the session pad switch.
- `src/replay/rewrite.rs`: `Rewriter`: server-assigned entity ids and `enter_scene_token` learned
  from each reply beside its golden counterpart, the client clock shifted.
