# Human - Shelved Items

New shelved-items document in docs/agents/ following docs/agents/README.md (its naming and format
rules). First entry: the per-candidate site guard for the client patch's server key site, shelved
by the human (077#guard: "No guard. Keep this 'shelved', so maybe a document/file explaining this
so we can come back to it later."). Read plan 077 (read-only for you) to describe what the guard
was, why it was considered, and what would bring it back. Add the doc to docs/agents' index if one
exists.

---

# Agent - Shelved Items

Designs the human looked at and set aside on purpose. Nothing here is built or planned. Each entry
says what was proposed, why it came up, why it was shelved and what would bring it back, so a later
agent can pick it up without redoing the research. An entry leaves this file when the human revives
it (the design moves into its plan) or drops it for good.

Entry format: a `##` heading naming the item, then `Plan`, `Shelved`, `What it was`, `Why it was
considered`, `Why it was shelved` and `What brings it back`.

## `ServerKeyLoad` per-candidate site guard

- **Plan:** `077_CLIENT.md` (`src/open-shen-client`), `sites.rs` and `scan.rs`.
- **Shelved:** 11-17-2026, by the human: "No guard. Keep this 'shelved', so maybe a document/file
  explaining this so we can come back to it later."

### What it was

`ServerKeyLoad` is the one client patch site hooked in the middle of a function rather than at its
entry. The 7.2 client's native RSA routine rebuilds a key's DER from a length-prefixed body, checks
it against a root key, then runs the requested RSA operation. The hook point is `+0x2bf2` into that
routine (`0x575aa2` in the 7.2 client), after the root check and before the operation, where `rdi`
holds the DER buffer and `rbx` its length. A `RawDetour` to a hand-written register stub sits there,
relocating a 4-byte and a 3-byte instruction, and `on_server_key` swaps in our 268-byte key body.

The site is located by `resolve`: the routine's first 80 bytes are the pattern, and the fixed
`Signature.offset` (`0x2bf2`) is added to the match. `offset` is one value per `Signature`, shared
by every candidate pattern in it, and the two registers are not in the table at all: they are the
module-level constants `SERVER_KEY_BUFFER` (`Gpr::Rdi`) and `SERVER_KEY_LEN` (`Gpr::Rbx`) in
`sites.rs`, named once for every candidate.

The guard would have made each candidate carry its own offset, its own registers and a second
pattern for the site's own bytes (`41 8B 04 24 83 C0 9C` in the 7.2 client). `resolve` would accept
a candidate only when that site pattern also matches at `start + offset`; otherwise the candidate
counts as missing and the patch takes its failure path (message box and exit).

### Why it was considered

The review of the first client patch build found that a later client build which keeps the
routine's first 80 bytes but changes its body still resolves `ok`. The detour would then be written
at `+0x2bf2` into whatever instruction sits there now, usually mid-instruction: the client crashes
instead of reaching the failure path. A new candidate for such a build cannot fix that today,
because it cannot carry an offset or registers of its own. The existing test
`server_key_load_is_never_hooked_at_the_function_entry` only stops an offset of 0, not a stale one.

### Why it was shelved

The human's answer, in full: "No guard. Keep this 'shelved', so maybe a document/file explaining
this so we can come back to it later." No other reason was given.

Context (agent, not the human's reasoning): the patch targets the 7.2 client only, where `scan`
reports the site `ok` with the expected relocatable instructions, so the risk exists only for a
client build nobody is patching yet.

### What brings it back

- A new client build is added to `077`'s `SIGNATURES`, and its `ServerKeyLoad` routine keeps the
  7.2 prologue but moves the site, its registers or its instructions.
- `scan` on a new build reports `ServerKeyLoad` as `ok` while the instruction lengths it prints at
  the site differ from the 7.2 ones (a 4-byte and a 3-byte instruction).
- A crash at the server key site in any in-game run, rather than the patch's failure box.

When revived: move `offset` from `Signature` onto each candidate, replace the module-level
`SERVER_KEY_BUFFER` and `SERVER_KEY_LEN` constants with register fields on each `ServerKeyLoad`
candidate (and have `on_server_key` in `win/security.rs` read them from the resolved candidate),
add the site byte pattern to each `ServerKeyLoad` candidate, make `resolve` require it at
`start + offset`, and add a `resolve` test where the prologue matches but the site bytes do not
(expected `Missing`).
