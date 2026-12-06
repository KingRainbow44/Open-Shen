# Release readiness

The static readiness audit of the first public playtest release, and the results table the
auditors fill. Every MAJOR component of `COMPONENTS.md` gets a static audit (below) and its smoke
path (`SMOKE.md`) on the release candidate. A SMALL component is not audited.

## Static criteria

A feature passes when all five hold. Check the feature and every in-game check and tag nested
under it in `docs/CATALOGUE.md`.

1. **Protocol.** Every client request the feature uses has a 7.2 cmd id and a server handler. In
   `docs/agents/081_MESSAGE_CATALOGUE.md`, each of its messages is `mapped`, or `partial` with
   every field the feature uses mapped; a `missing` row fails. The row's Where column names the
   handler; open it and confirm the request reaches it.
2. **Data.** The excel, BinOutput and Lua data the feature reads are in the live pack
   `7.2.0-gacha-next`: the files its loader opens exist there and the pack's `report.json` lists
   none of its keys as unresolved. A `waiting: server data` tag fails this criterion unless its
   079 entry is listed as a known issue.
3. **Code path.** The feature is ticked `[x]` (built), no `waiting: build` tag sits on it or its
   checks, and no `todo!` or `unimplemented!` lies on its path. The last is one grep over the
   workspace, empty at the snapshot:

   ```sh
   grep -rnE 'todo!\(|unimplemented!\(' --include='*.rs' src crates
   ```

4. **Unit tests.** The tests its `unit-tested:` tag names pass in the gate `.claude/rules/rust.md`
   gives (`cargo test --workspace`), run once on the release candidate's commit.
5. **Open lines.** Every `FAIL` line, `blocked:` line and `waiting: client recovery` line on the
   feature or its checks is listed in the component's Known issues cell and in
   `KNOWN_ISSUES.md`.

To print one feature with everything nested under it:

```sh
awk -v id='**ACC-17**' 'p && /^(- |#)/{p=0} /^- / && index($0, id){p=1} p' docs/CATALOGUE.md
```

The catalogue's own greps (its "How to use") list every unticked check, open failure and unbuilt
feature.

## Recording a result

- **Static**: `pass` when every feature passes; `pass, known issues` when the only failures are
  listed in `KNOWN_ISSUES.md`; `fail` otherwise, naming the failing features.
- **Smoke**: `pass`, `fail` with the step and the check ID it failed, or `not run`. A smoke run
  counts only against the release candidate, as `.claude/rules/testing.md` says for every in-game
  check.
- **Known issues**: the feature IDs whose lines went into `KNOWN_ISSUES.md`, or `none`.

## Snapshot counts

What the auditors start from, counted over the catalogue at `dfaf41239`. Not built: features still
`[ ]`. The tag columns count the lines with that tag under the component's features and their
checks.

| Component | Features | Not built | Checks ticked | Checks unticked | FAIL | blocked | waiting: build | waiting: server data | waiting: client recovery |
|---|---|---|---|---|---|---|---|---|---|
| Account, login and onboarding | 101 | 1 | 83 | 25 | 2 | 1 | 0 | 0 | 0 |
| Server platform | 291 | 8 | 71 | 146 | 11 | 7 | 0 | 13 | 4 |
| World: scenes, movement, teleports and map | 193 | 1 | 155 | 115 | 2 | 4 | 0 | 12 | 1 |
| World: groups and scripts | 112 | 0 | 49 | 100 | 10 | 2 | 0 | 10 | 1 |
| World: gadgets, monsters and NPCs | 120 | 1 | 77 | 126 | 6 | 2 | 0 | 13 | 4 |
| World play: galleries and seal battles | 23 | 0 | 6 | 21 | 4 | 2 | 0 | 1 | 0 |
| Avatars and team | 68 | 0 | 70 | 47 | 0 | 2 | 0 | 6 | 3 |
| Combat, reactions, death and revive | 192 | 2 | 142 | 119 | 4 | 6 | 0 | 14 | 8 |
| Inventory and character upgrades | 75 | 0 | 99 | 38 | 2 | 0 | 0 | 8 | 3 |
| Quests | 206 | 0 | 157 | 362 | 9 | 17 | 0 | 94 | 5 |
| Daily commissions | 21 | 0 | 13 | 17 | 0 | 0 | 0 | 2 | 0 |
| Domains, ley lines and bosses | 131 | 0 | 111 | 96 | 7 | 2 | 0 | 7 | 3 |
| Spiral Abyss | 35 | 0 | 18 | 40 | 1 | 2 | 0 | 0 | 0 |
| Card game (TCG) | 130 | 1 | 196 | 267 | 8 | 5 | 0 | 21 | 21 |
| Wishes | 37 | 1 | 43 | 15 | 0 | 0 | 0 | 5 | 1 |
| Shop, battle pass and mail | 64 | 0 | 73 | 36 | 3 | 0 | 0 | 5 | 0 |
| Exploration | 78 | 0 | 44 | 86 | 10 | 0 | 0 | 15 | 1 |
| Achievements, watchers and the Archive | 101 | 1 | 92 | 90 | 15 | 7 | 2 | 9 | 8 |
| Co-op | 78 | 1 | 86 | 44 | 0 | 3 | 0 | 1 | 0 |
| Friends and chat | 39 | 1 | 43 | 14 | 0 | 1 | 0 | 0 | 0 |
| Resin, cooking, forging and crafting | 44 | 1 | 33 | 21 | 0 | 2 | 0 | 2 | 0 |

## Release candidate builds

The smoke and the blocker reruns ran on these main builds of 2026-12-04, each on the live pack
`7.2.0-gacha-next` with the release configuration: MAIN246 `cdd6ee806`, MAIN247 `7c73740f6`,
MAIN248 `f10559134`, MAIN249 `76cf02506`, MAIN250 `fdd872067`, MAIN251 `8266b66b0`, MAIN252
`2cc5d2c9a`, MAIN253 `f49736494`, MAIN254 `5839afa9f`, MAIN255 `da18b4580`.

## Release blockers

The `R-<n>` failures the smoke raised, and where each stands.

| ID | Smoke path | What failed | State |
|---|---|---|---|
| R-1 | 19 | Request to Join did nothing after the host agreed. | Known, opt-in setting. The 7.2 client itself drops the join while one of the guest's `banType` quest steps runs (its "Priority quest" toast), as official; seen on MAIN248. `[game.coop] refuse_quest_banned_apply`, off by default, refuses such an apply up front (MP-10). Listed in `KNOWN_ISSUES.md`. |
| R-2 | 13 | Spiral Abyss floors 9 to 12 had no chamber scripts. | Fixed, verified in-game on MAIN251: floors 9 to 12 cleared with three stars, both halves of each chamber with the team change (DUN-117). |
| R-3 | 14 | The card game guide duel never started (12114), then stuck on an empty redraw. | Fixed, verified in-game on MAIN251: guide levels 30101, 30102, 30104 and 30105 played through and quest 7066505 finished (GCG-113). |
| R-4 | 2 | Every boot logged about 1235 `script not found` ERROR lines. | Fixed, verified on MAIN250: one WARN at boot instead. |
| R-5 | 11 | Anecdote talk 6987810 replayed at Katheryne on every visit. | Fixed, verified in-game on MAIN249 (QST-301). |
| R-6 | 11 | Katheryne offered no daily commission reward. | Fixed, verified in-game on MAIN249 (QST-118). |
| R-7 | 17 | The open Fountain of Lucine panel kept the old level after an offer. | Minor, open. Listed in `KNOWN_ISSUES.md`. |
| R-8 | 2 | Stale disconnect dialogs came back after a server restart and logged the player out. | Known, open: seen again on MAIN250. Listed in `KNOWN_ISSUES.md`. |
| R-9 | 15 | Every opening of the wish menu showed "Failed to load resources" and three banners showed "Loading failed" (filed under R-2 during path 15). | Fixed, verified in-game on MAIN253: their prefabs, `GachaShowPanel_A316` to `A318`, are not in the 7.2 client, so the game leaves those banners out, and the menu opens clean on a fresh account (FEA-15). The three banners not shown are listed in `KNOWN_ISSUES.md`. |

## Results

| Component | Features | Static | Smoke | Known issues |
|---|---|---|---|---|
| 1. Account, login and onboarding | 101 | pass, known issues: 97 ready, 2 with issues, 1 not ready (ACC-17), 1 pointer | pass on MAIN246, except two halves not judged mid-prologue: no rank 2 reward entry on the adventure rank page (ACC-77), and a relog lands on the prologue's rewind point (ACC-1) | ACC-17 |
| 2. Server platform | 291 | fail: PLT-178, PLT-180, PLT-281, PLT-287, PRO-13 and PRO-15 not built (pack release and CI, map data, name sources and protocol bookkeeping, none seen by players); 262 ready, 21 with issues, 8 not ready | pass: steps 1, 2 and 4 on MAIN246, step 3 on MAIN249 and its relogin from the title on MAIN252 after the A-22 fix (ACC-11), step 5 on MAIN250 after R-4; a login during a restart waits for the game on MAIN253 (PLT-90) | ACC-42, PLT-95, PLT-238, PLT-312 |
| 3. World: scenes, movement, teleports and map | 193 | fail: PRO-45 not built (a notify the 7.2 client lacks, not seen by players); 174 ready, 18 with issues, 1 not ready; WLD-13's failure predates its pass in smoke step 3 on MAIN246, and FEA-176 fails only in scene 7, the Three Realms Gateway Offering event's | pass on MAIN246 and MAIN247, step 2 on MAIN248 on a played-through prologue | none |
| 4. World: groups and scripts | 112 | fail: WLD-178 and WLD-182 open on command setups, neither a server fault (WLD-178's check waited on an end suite's load trigger at a first load, which official never runs, and now sets the suite before a reload; two Enkanomiya points draw no map icon though the server sends official's unhide, queued as client recovery); 97 ready, 15 with issues, 0 not ready; WLD-118, WLD-174 and WLD-179 fail only on test setups, an event scene or the Serenitea Pot | pass on MAIN246, step 1 under path 10 | none |
| 5. World: gadgets, monsters and NPCs | 120 | pass, known issues: 97 ready, 22 with issues, 1 not ready (WLD-300); WLD-291, WLD-314, WLD-410 and WLD-427 fail only on test setups or the Serenitea Pot | pass on MAIN246; step 4's archer HP loss not judged (god mode on) | WLD-300 |
| 6. World play: galleries and seal battles | 23 | pass, known issues: 17 ready, 6 with issues, 0 not ready; WLD-325, WLD-326 and WLD-329 fail only on an event's board (activity 2003), WLD-333 in the Serenitea Pot | pass on MAIN246; step 3's countdown not seen (the `tp` spot is 1 m from the target) | none (events and the Serenitea Pot are outside the playtest) |
| 7. Avatars and team | 68 | pass, known issues: 51 READY, 16 with issues, 0 not ready, 1 pointer | pass on MAIN247 | ACC-129, PRO-60, ACC-150, ACC-177 |
| 8. Combat, reactions, death and revive | 192 | fail: CMB-31 and CMB-54 not built (a golden test and a payload the 7.2 client never sends, neither seen by players); 163 READY, 27 with issues | pass on MAIN247 and MAIN248 | CMB-74, CMB-99, CMB-116, CMB-164, CMB-170, CMB-171, CMB-172, CMB-173 |
| 9. Inventory and character upgrades | 75 | pass, known issues: 64 ready, 11 with issues, 0 not ready; ACC-308's failure is fixed for rerun (the pick is read from `option_idx_list`) | pass on MAIN246 | ACC-101, ACC-121, ACC-264 |
| 10. Quests | 206 | pass, known issues: 143 READY, 62 with issues, 0 not ready, 1 pointer | pass on MAIN246, step 3 on MAIN248 | QST-25, QST-26, QST-87, QST-91 to QST-96, QST-102, QST-134, QST-137, QST-232, QST-276 to QST-285, QST-297, QST-299, QST-301 |
| 11. Daily commissions | 21 | pass, known issues: 19 READY, 2 with issues, 0 not ready | pass: steps 1 to 3 and 5 on MAIN246 and MAIN247, step 4 on MAIN249 after R-5 and R-6 | QST-114 |
| 12. Domains, ley lines and bosses | 131 | pass, known issues: 115 ready, 15 with issues, 0 not ready; DUN-89, DUN-91, DUN-94, DUN-119 and PRO-98 fail only on command or test setups | pass on MAIN248; step 3's revisit half not runnable (the reward screen holds the player at the tree) | DUN-14, DUN-44, DUN-85, FEA-132, WLD-233, WLD-239 |
| 13. Spiral Abyss | 35 | pass, known issues: 32 ready, 3 with issues, 0 not ready; floors 9 to 12 chamber scripts new in pack wave99, cleared in-game on MAIN251 (DUN-117) | pass on MAIN248 on floor 1; floors 9 to 12 on MAIN251 after R-2 | none |
| 14. Card game (TCG) | 130 | pass, known issues: 107 ready, 22 with issues, 1 not ready (GCG-103) | pass: steps 2 to 5 on MAIN246, step 1 on MAIN251 after R-3 | GCG-42, GCG-45, GCG-57, GCG-65, GCG-71, GCG-80, GCG-81, GCG-102, GCG-103, GCG-104 |
| 15. Wishes | 37 | pass, known issues: 31 ready, 5 with issues, 1 not ready (FEA-7) | pass on MAIN246; the wish menu on MAIN253 after R-9 (FEA-15) | FEA-2, FEA-7, FEA-31 |
| 16. Shop, battle pass and mail | 64 | pass, known issues: 57 ready, 7 with issues, 0 not ready | pass on MAIN248 | FEA-43, FEA-74, FEA-377 |
| 17. Exploration | 78 | pass, known issues: 53 ready, 25 with issues, 0 not ready; FEA-124, FEA-143, FEA-148 and FEA-152 fail only on test setups | pass on MAIN246 and MAIN247 with R-7 at step 5; step 4's server half passed, its map percentage not seen (the Fontaine map stayed fogged) | FEA-140, FEA-153 |
| 18. Achievements, watchers and the Archive | 101 | pass, known issues: 82 ready, 18 with issues, 1 not ready (QST-181); QST-147, QST-168, QST-171, QST-175 and QST-179 fail only on command or test setups | pass on MAIN246 | QST-145, QST-148, QST-151, QST-178, QST-181, QST-235 |
| 19. Co-op | 78 | fail: MP-7 not built (co-op list conditions whose only sources are event plays, not seen by players); 71 ready, 4 with issues, 1 not ready, 2 pointers | pass: two players on MAIN246 and MAIN247 (R-1 known); four players on MAIN249, every step including the join request popup and a co-op domain; step 4's reward claim not run, and a leaving guest can land at its spot in the host's world (domain case: fix merged, in-game check pending) | MP-10 |
| 20. Friends and chat | 39 | fail: FEA-92 not built (a request the 7.2 client never sends, retired on an assumed answer the human has not confirmed); 35 ready, 2 with issues, 1 not ready, 1 pointer | pass on MAIN247 and MAIN248; step 4's unread badge not seen | MP-53, MP-56 |
| 21. Resin, cooking, forging and crafting | 44 | pass, known issues: 43 ready, 0 with issues, 1 not ready (FEA-106) | pass on MAIN248 | FEA-106 |
