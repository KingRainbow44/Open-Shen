# Human - Packet replay re-ticking

The brief as given, machine paths shortened to `<scratch>`:

> You are replay: you build packet-replay re-ticking for packet-only in-game checks. Human
> decision (2026-12-03 ~20:50Z, binding): "For features which are **packet-only**, you can
> re-tick with packet replays." Today, a code change behind a ticked check unticks it
> (testing.md) and it needs a live rerun; for packet-only checks a replay of recorded
> real-client traffic against the new build, with the server's replies compared to the recorded
> passing run, may keep or restore the tick. First ticks still need a live client.
>
> Design (write it first in docs/agents/ as a new plan file per docs/agents/README.md, then
> build, TDD per testing.md):
> 1. Recording: what a recorded passing run is (the C->S packets of a real client session for
>    one check, from the server's own packet log or a gate-side capture, with timing and the
>    uid/account), stored outside the repo in `<scratch>/testing/replays/<check>/`; and the S->C
>    replies of that passing run as the golden.
> 2. Replayer: a headless tool (a workspace binary, e.g. src/open-shen-replay or tools/, your
>    call per AGENTS.md's layout) that logs in as a test account through dispatch + gate exactly
>    as the client does (keys, seeds, KCP), sends the recorded C->S packets with their recorded
>    gaps (rewriting session-bound fields such as sequence numbers, client time, entity ids the
>    server assigns), and records the replies.
> 3. Comparator: compares replies with the golden by command order and fields, with a small
>    per-command ignore list for volatile fields (times, guids, random rolls), and prints per
>    check SAME/DIFF with the first difference.
> 4. Gate hook: a script the orchestrator can run after each gate
>    (`<scratch>/testing/bin/replay-all`) that replays every recorded packet-only check against a
>    running test server on a spare port and lists which keep their tick and which need a live
>    rerun.
>
> Unit-test the comparator and the field rewriting; prove the replayer end to end on 3+
> already-ticked packet-only checks, recording them from the existing server logs if the bodies
> there are complete, else ask lane A for a recording session.

---

# Agent - Packet replay re-ticking

## Scope

A ticked packet-only check (batch 19 of `docs/CHECKLIST.md`, "read the gate trace") stays ticked
across a code change when a replay of its recorded real-client session against the new build
gives the same replies. A first tick still needs a live client; a `DIFF` means a live rerun.

## Recording

A recording is one folder per check, kept outside the repository:

- `check.toml`: the check id, the catalogue line it ticks, the account name and uid, the source
  log, the session id and time window, the reply kinds the check asserts on (`watch`), and extra
  ignore rules.
- `client.ndjson`: every C->S packet of the session from its `GetPlayerTokenReq` to the window's
  end, one per line: `{"at_ms", "kind", "body", "union"}`. `at_ms` counts from the first packet;
  `union` holds the entries of a `UnionCmdNotify`, each `{"kind", "body"}`.
- `golden.ndjson`: every S->C packet of the same span, `{"at_ms", "kind", "body"}`.

Both come from the gate's own trace (`log_packets = true`): each `client packet` and `server
packet` line carries `kind`, `cmd_id` and the whole body as JSON from `Message::to_json`. A
`UnionCmdNotify` line is followed by one `union=true` line per entry; the recording keeps the
entries, so they can be re-encoded.

`open-shen-replay record --log <server.log> --session <id> --until <time> --check <ID> --out <dir>`
writes the folder; `check.toml`'s `watch` and ignore lists are then edited by hand.

## Replayer

`src/open-shen-replay`, a workspace binary next to `open-shen-cli`.

1. sdk: `mdk/shield/api/login` with the account's replay password (plain transport), then
   `combo/granter/login/v2/login` for the combo token.
2. dispatch: `query_cur_region/<region>?version=OSRELWin7.2.0` with no `key_id`, so the answer
   comes back plain; it gives the gate address, the region Ec2b (its pad) and the gate ticket.
3. gate: KCP connect handshake, then `open_shen_kcp::Control` as the client's side (ys-kcp sends
   its acks with a 28-byte header, which the gate rejects once the session is in the 32-byte form). Frames are the client codec (`0x4567` ... `0x89AB`) with a `PacketHead`, sealed
   with the region pad until `GetPlayerTokenRsp`, then with the session pad from its
   `secret_key_seed`. The token request goes with `key_id` 0, so the seed comes back plain.
   Chunked server frames are put back together before decode.
4. Each recorded C->S packet: JSON body -> `DynamicMessage` over the base descriptors ->
   base bytes -> `Packet::decode_base` -> `Version::V72.encode`. It goes out at its recorded
   `at_ms` relative to the replay's own start, plus the replay's lag.
5. Anchors: before sending a packet, the replayer waits (up to 10 s) for every login and scene
   entry reply the recording had by then (`GetPlayerTokenRsp`, `PlayerLoginRsp`,
   `PlayerEnterSceneNotify`, `EnterSceneReadyRsp`, `SceneInitFinishRsp`, `EnterSceneDoneRsp`,
   counted by occurrence). However late an anchor came is added to the lag, so a slow build
   shifts the schedule instead of sending into a scene it has not entered.
6. Replies decode under `Version::V72` and are kept as `{"at_ms", "kind", "body"}` with the same
   JSON writer the gate log uses, in `replies.ndjson` beside the golden.

### Session-bound fields

- Head `client_sequence_id`: the replayer's own counter from 1.
- `GetPlayerTokenReq`: `account_uid` and `account_token` from the replay's sdk login, `key_id` 0,
  `client_rand_key` empty, `ticket` from the replay's dispatch answer.
- `PlayerLoginReq.token`: the replay's combo token.
- Values the server hands out (`enter_scene_token`, every `*entity_id*` field and list): learned
  while replies arrive, by walking each reply beside its golden counterpart (same kind, same
  occurrence) and noting golden value -> replayed value where they differ; each outgoing body is
  rewritten through that map before encoding.
- Client clock fields (`client_time` and the like) are shifted by the replay's start minus the
  recording's start.

## Comparator

Per check:

1. Both streams are cut down to the check's `watch` kinds (all kinds when empty), minus the
   always-noisy pushes (`PingRsp`, `PlayerTimeNotify`, `PlayerGameTimeNotify`,
   `WorldPlayerRTTNotify`, `SceneTimeNotify`, ...).
2. Kind order must match; the first mismatch is the `DIFF`.
3. Each pair is compared field by field after dropping ignored fields: the global volatile names
   (times, `guid`s, random rolls, tokens, seeds, signs) and the check's own `ignore` rules
   (`Kind.path.to.field`, `*` for any kind, key or list element; a bare kind keeps only its
   order). `GetPlayerTokenRsp.key_id` is always ignored, since the replay sends none.
4. Output: one line, `SAME <check>` or `DIFF <check>: <kind> #<n> <path>: golden <a>, got <b>`.

## Gate hook

`testing/bin/replay-all [binary]` (outside the repository): copies the replay data snapshot
(`replays/_data`) to a fresh run folder, sets each recorded account's replay password in the copy,
starts the binary on spare ports with its own config (sdk and dispatch on 28080, gate on 32102,
admin on 32400, metrics on 39464, `password_transport = "rsa_or_plain"` so the replay can log in
with a plain password), waits for the gate to register, runs `open-shen-replay replay` per
check, stops the server and prints `KEEP <check>` or `RERUN <check>` lines.

## Tests

Unit tests (TDD): the log line parser (tracing's escaped body), the JSON reader against the gate
writer (round trip of real logged bodies, payloads and union entries), the field rewriting, the
comparator. The network client is wiring; it is proven end to end on already-ticked checks. No
in-game check: the tool never touches a client.

## Limits

- The data snapshot is the state at recording time, not at the passing run; stateful fields the
  check doesn't assert on go in its ignore list.
- A check that needs two clients, a console command mid-run or anything the client simulates
  (combat outcomes) can't be replayed alone.

## Progress

- [12-03-2026] (18:20:00) Tool, comparator and rewriter built test first (31 unit tests green).
  Recorded FEA-371, ACC-295, PLT-190 and ACC-245 from the live gate trace. Against the current
  live binary `replay-all` keeps FEA-371, ACC-295 and PLT-190 (same on two runs). ACC-245 is a
  `RERUN`: the build now sends `UpdateWorldWatcherNotify`, `AchievementUpdateNotify` and the
  `AvatarFightPropNotify`s after `PlayerLoginRsp`, which the check says ends the login batch.
- The replay client uses `open_shen_kcp::Control`, now exported; ys-kcp's acks carry a 28-byte
  header, so the gate dropped every ack and the session stalled once its send window filled.
