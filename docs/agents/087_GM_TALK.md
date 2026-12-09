# GM talk

You are implementing the server side of an in-game GM tool for Open Shen, a Rust game server.

The game client has unused built-in GM talk packets: `GmTalkReq { string msg }` (client -> server)
and `GmTalkRsp { string retmsg; string msg; int32 retcode }` (server -> client). A client-side mod
sends requests through `GmTalkReq` over the player's already-logged-in session and reads
`GmTalkRsp`. Make the game server answer them.

The contract is in open-shen-tools' `docs/protocol.md`; implement it exactly (JSON field names, op
names, error codes, shapes). If something in it is impossible or wrong for this codebase, make the
closest sane choice and say so precisely in your final report (field-level), because the client is
built against that document.

1. Base proto: `GmTalkReq` has no `(open_shen.command)` option, while `GmTalkRsp` has 783. Make
   `GmTalkReq` decodable by the gate for a 7.2 session and routable to the game like any other
   client request.
2. Game: a handler for `GmTalkReq` from a logged-in player, replying `GmTalkRsp` to that player.
   Plain-text `msg` (not starting with `{`) runs as one console line as the player; JSON `msg`
   runs the ops `hello`, `run`, `avatars`, `items` and `quests` per the doc. Long work must not
   block a world tick. Run the request only for the session's own uid; never trust a uid inside
   the JSON.
3. Tests per `testing.md`: JSON request parsing and dispatch, the plain-text path, a golden-ish
   encode of a response.
4. Docs: the feature in `docs/CATALOGUE.md` with its in-game checks left unticked.

---

# Agent

## Design

- Proto: base `GmTalkReq` becomes command 2351, the next unused base id (`schema.lock`). The v72
  crate already pairs it by name with 7.2's 5773 (`extra.proto`), so the gate decodes it and
  forwards it like any routed client packet; `GmTalkRsp` was already 783 <-> 28826.
- Game: `gm_talk.rs`, registered by login's plugin with `on_notify`. The handler defers,
  then answers on `env.audits` (as chat does) and responds on the player's current world with the
  request's seq, dropping the answer when the login epoch changed.
  - Plain text: `Console::outcome` then `render`, the same as `Console::execute`, so `Ok` is
    "ran" (retcode 0) and any `AdminError` is "refused" (1).
  - JSON: `parse_request` (bad JSON, a wrong `v`, an unknown op or a bad field are `bad_request`
    with the id echoed when readable), `check` (`quests` needs `command.quest`), `run_op`. Player
    state is read in one `world.run`; the item search runs on `spawn_blocking` first, then the
    page's owned counts are read in the world. `quests` copies the book, the random rows and the
    global vars off the world, then builds the list on `spawn_blocking`.
  - At most 4 requests per player are in flight; past that the request is answered at once with
    "busy: wait for the last answer" (retcode 1 for plain text, `internal` for JSON).
- Unit tests: parsing and dispatch errors, the quest permission gate, the reply encoding, the item
  search over a hand-built pack, the plain line against the stock commands. Everything sent to a
  real client is an in-game check (ACC-347).

## Where the server differs from `protocol.md`

- `avatars`: `element` and `weapon` are `"None"` for rows the pack gives no element or one of the
  five weapon types (the travelers' row depots, test rows).
- `items`: furniture `quality` is 0 (the furniture rows carry no rank). The id match is exact;
  the name match is a case-insensitive substring. An unnamed item's `name` is `""`.
- `quests`: `type` can also be `FQ` (festival). Each finish and fail entry carries an extra
  `count` (the content's target). `vars` holds all 40 quest vars. Steps of a finished parent come
  from its recorded child states, with empty `finish` and `fail`. `global_vars` lists every row
  of the pack's global var table with the player's value (its default when never written). Sub
  quest titles are `""`: the pack names main quests only.
- A JSON reply over 4 MiB is answered `internal`, and plain-text output past 4 MiB is cut with a
  `... (truncated)` line, since the tunnel kicks the player past 8 MiB.
- A fifth request in flight gets the busy answer above; the document has no busy code.
- `retmsg` is always empty, the plain-text path included.
- `hello` lists the game's local command registry only, not commands served by other processes.
- `run` `success` (and the plain-text retcode) is also false for a console timeout or internal
  error, not only a refusal. A player who left the world mid-request gets `internal`.
- `not_found` is never sent. `[game.console] chat = false` does not turn GM talk off.

## Progress

- [12-09-2026] (10:56:03) The GM talk replies are full sentences now; the design above still
  quotes the old texts.
  - Busy (plain text and JSON): "Too many requests are waiting for an answer. Wait for an answer,
    then send this request again."
  - `permission`: "You do not have the permission command.quest, which this request needs."
  - `bad_request`: "The request is not valid: <serde error>." for bad JSON, an unknown op, a bad
    field or an unknown `names` kind, and "The request uses protocol version <v>, but the game
    takes version 1. Use a panel built for protocol version 1." for a wrong `v`. The `names` kind's
    serde error is itself a sentence (`No lookup kind is called "<name>".`), so that reply ends in
    two periods.
  - `internal`: "The reply is <n> bytes, over the limit of 4,194,304 bytes. Narrow the request."
    for a JSON reply over 4 MiB; "The player is not in a world right now.", "The world stopped
    before the request finished." or "The request failed in the world." when the player's world
    could not be read; "The search failed on the server." for a failed item, quest or name search;
    "The game is not accepting requests right now." for `names` before the console is attached.
    The task error goes to the server log, never into the reply.
  - A plain-text line or `run` before the console is attached: "The game is not accepting
    commands right now. Wait until the game is running, then try again."
- [12-09-2026] (12:35:50) Each `names` row gains `unique` (additive, still `v: 1`): the name,
  inserted as completion inserts it (quoted where needed), resolves to this row alone in the
  request's language with the same kind, `args` and `target`, by the rule completion uses
  (`Candidate::reads_back`). A decimal name, one shaped like any command's named parameter, one
  shared with a row the kind leaves out, or one another language claims for another row, is
  false. Player rows follow the same rule against the online table (`OnlinePlayer::reads_back`;
  an `@` nickname is false too). A caller without `.others` is checked against the table as last
  fetched, never waiting on node, so their row is false before the first fetch. The panel
  inserts the quoted name when `unique`, else the id.
