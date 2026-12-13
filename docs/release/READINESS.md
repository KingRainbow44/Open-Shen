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

What the auditors start from, counted by script over the catalogue at main `f0ad29a8d` with this
change's catalogue upkeep. Not built: features still `[ ]`. The tag columns count the lines with
that tag under the component's features and their checks.

| Component | Features | Not built | Checks ticked | Checks unticked | FAIL | blocked | waiting: build | waiting: server data | waiting: client recovery |
|---|---|---|---|---|---|---|---|---|---|
| Account, login and onboarding | 102 | 1 | 93 | 21 | 0 | 1 | 0 | 0 | 0 |
| Server platform | 292 | 8 | 110 | 111 | 8 | 9 | 0 | 13 | 2 |
| World: scenes, movement, teleports and map | 195 | 1 | 176 | 98 | 1 | 5 | 0 | 12 | 0 |
| World: groups and scripts | 112 | 0 | 75 | 78 | 5 | 2 | 0 | 10 | 1 |
| World: gadgets, monsters and NPCs | 124 | 1 | 105 | 105 | 7 | 1 | 0 | 14 | 3 |
| World play: galleries and seal battles | 23 | 0 | 9 | 18 | 3 | 2 | 0 | 1 | 0 |
| Avatars and team | 69 | 0 | 83 | 39 | 2 | 2 | 1 | 6 | 3 |
| Combat, reactions, death and revive | 192 | 2 | 179 | 88 | 10 | 4 | 2 | 16 | 5 |
| Inventory and character upgrades | 79 | 0 | 117 | 30 | 1 | 0 | 0 | 9 | 3 |
| Quests | 206 | 0 | 240 | 287 | 6 | 12 | 0 | 92 | 5 |
| Daily commissions | 21 | 0 | 23 | 11 | 0 | 0 | 0 | 2 | 0 |
| Domains, ley lines and bosses | 131 | 0 | 158 | 52 | 11 | 5 | 0 | 7 | 5 |
| Spiral Abyss | 35 | 0 | 39 | 26 | 0 | 1 | 0 | 0 | 0 |
| Card game (TCG) | 131 | 1 | 279 | 202 | 10 | 8 | 0 | 21 | 15 |
| Wishes | 37 | 1 | 46 | 14 | 1 | 0 | 0 | 5 | 1 |
| Shop, battle pass and mail | 65 | 0 | 91 | 22 | 3 | 0 | 0 | 5 | 0 |
| Exploration | 79 | 0 | 75 | 61 | 6 | 0 | 0 | 15 | 1 |
| Achievements, watchers and the Archive | 101 | 1 | 107 | 75 | 12 | 7 | 2 | 9 | 8 |
| Co-op | 79 | 1 | 96 | 40 | 0 | 3 | 0 | 1 | 0 |
| Friends and chat | 39 | 1 | 47 | 12 | 0 | 1 | 0 | 0 | 0 |
| Resin, cooking, forging and crafting | 45 | 1 | 45 | 10 | 0 | 2 | 0 | 2 | 0 |

Over every feature of catalogue sections 1 to 15 (pointer bullets left out): 2677 of 2702
built (99.1%), 1522 fully done (56.3%: built, no `partial:` tag, every check ticked and no
`FAIL`, `blocked:` or `waiting:` line), 2816 of 4725 checks ticked (59.6%), 105 `FAIL` lines
on 70 features.

## Release candidate builds

Every RC runs the release configuration on the live pack `7.2.0-gacha-next` (wave112); the pack
has not changed since RC1. The Smoke column counts these builds only.

| RC | Build | Commit | Up on 2026-12-06 |
|---|---|---|---|
| RC1 | MAIN285 | `ff1c63cc7` | 19:10Z |
| RC2 | MAIN286 | `f4349fe35` | 21:15Z |
| RC3 | MAIN287 | `e3f3ddb08` | 23:33Z |

The smoke before them and the `R-<n>` reruns below ran on the main builds of 2026-12-04, on the
live pack `7.2.0-gacha-next` and the release configuration: MAIN246 `cdd6ee806`, MAIN247
`7c73740f6`, MAIN248 `f10559134`, MAIN249 `76cf02506`, MAIN250 `fdd872067`, MAIN251
`8266b66b0`, MAIN252 `2cc5d2c9a`, MAIN253 `f49736494`, MAIN254 `5839afa9f`, MAIN255 `da18b4580`.

Artifacts, RC2 `62a6bf9cb` on the private remote, 2026-12-06: CI run 47702361758, release run
47705035451 and image run 47705035484 all passed. The Linux and Windows server archives, the
client patch and the image hold what `USER_RUNNING.md` names; the Linux quick start and the
image's `docker run`, headless, reached `game serving tunnels at`, and the image kept an account
across `docker rm` on its volume. PLT-237's two client logins are not run.

## Release blockers

The `R-<n>` failures the smoke raised, and where each stands. The smoke on RC1 to RC3 failed no
step; the steps it could not run are in the Smoke column.

| ID | Smoke path | What failed | State |
|---|---|---|---|
| R-1 | 19 | Request to Join did nothing after the host agreed. | Known, opt-in setting. The 7.2 client itself drops the join while one of the guest's `banType` quest steps runs (its "Priority quest" toast), as official; seen on MAIN248. `[game.coop] refuse_quest_banned_apply`, off by default, refuses such an apply up front (MP-10). Listed in `KNOWN_ISSUES.md`. |
| R-2 | 13 | Spiral Abyss floors 9 to 12 had no chamber scripts. | Fixed, verified in-game on MAIN251: floors 9 to 12 cleared with three stars, both halves of each chamber with the team change (DUN-117). |
| R-3 | 14 | The card game guide duel never started (12114), then stuck on an empty redraw. | Fixed, verified in-game on MAIN251: guide levels 30101, 30102, 30104 and 30105 played through and quest 7066505 finished (GCG-113). |
| R-4 | 2 | Every boot logged about 1235 `script not found` ERROR lines. | Fixed, verified on MAIN250: one WARN at boot instead. |
| R-5 | 11 | Anecdote talk 6987810 replayed at Katheryne on every visit. | Fixed, verified in-game on MAIN249 (QST-301). |
| R-6 | 11 | Katheryne offered no daily commission reward. | Fixed, verified in-game on MAIN249 (QST-118). |
| R-7 | 17 | The open Fountain of Lucine panel kept the old level after an offer. | Minor, open. Listed in `KNOWN_ISSUES.md`. |
| R-8 | 2 | Stale disconnect dialogs came back after a server restart and logged the player out. | Fixed in the client patch, verified in-game on the local server (PLT-370, ACC-34): the client no longer logs in again on its own under the disconnect prompt. Players need the next client patch. |
| R-9 | 15 | Every opening of the wish menu showed "Failed to load resources" and three banners showed "Loading failed" (filed under R-2 during path 15). | Fixed, verified in-game on MAIN253: their prefabs, `GachaShowPanel_A316` to `A318`, are not in the 7.2 client, so the game leaves those banners out, and the menu opens clean on a fresh account (FEA-15). The three banners not shown are listed in `KNOWN_ISSUES.md`. |

## Results

The ready, with issues and not ready counts in the Static column are recounted at main
`f0ad29a8d` with this change's catalogue upkeep: a feature is with issues when it is built and a
`FAIL`, `blocked:` or `waiting:` line sits on it or one of its checks.

| Component | Features | Static | Smoke | Known issues |
|---|---|---|---|---|
| 1. Account, login and onboarding | 102 | pass, known issues: 100 ready, 0 with issues, 1 not ready (ACC-17), 1 pointer | pass on RC1: steps 1 to 4 on a fresh account; step 7's spot once the prologue's quest 35100 was finished (a login while it runs lands on its rewind point). Not runnable on a prologue account: step 5 (the co-op screen does not open yet), step 6's banner and claim and step 7's check of the claim (the rank rose without a relog, but the banner was not caught and the adventure rank page does not open yet) | ACC-17 |
| 2. Server platform | 292 | fail: PLT-178, PLT-180, PLT-281, PLT-287, PRO-13 and PRO-15 not built (pack release and CI, map data, name sources and protocol bookkeeping, none seen by players); 266 ready, 18 with issues, 8 not ready | pass: step 1 across the restart into RC2, steps 2, 4 and 5 on RC1. Step 3 not run: it needs a second client on account A, and none was free | ACC-42, PLT-95, PLT-238, PLT-312 |
| 3. World: scenes, movement, teleports and map | 195 | fail: PRO-45 not built (a notify the 7.2 client lacks, not seen by players); 183 ready, 11 with issues, 1 not ready; WLD-13's failure predates its pass in smoke step 3, and FEA-176 fails only in scene 7, the Three Realms Gateway Offering event's | pass on RC1; step 2's entities loading ahead of a glide not judged, and step 4's traveler has no element on a prologue account | none |
| 4. World: groups and scripts | 112 | pass, known issues: 99 ready, 13 with issues, 0 not ready; WLD-174 and WLD-179 fail only on an event scene or the Serenitea Pot | pass on RC1: steps 2 to 5, step 1 under path 10 | none |
| 5. World: gadgets, monsters and NPCs | 124 | pass, known issues: 107 ready, 16 with issues, 1 not ready (WLD-300); WLD-314 and WLD-410 fail only on test setups or the Serenitea Pot | pass: steps 1, 2, 4 and 6 on RC1, step 4's archer on RC2, step 5's particles under path 8 step 3. Not run: step 1's berry half, step 2's relog and step 3 (tree wood) | WLD-300, WLD-430 |
| 6. World play: galleries and seal battles | 23 | pass, known issues: 18 ready, 5 with issues, 0 not ready; WLD-325, WLD-326 and WLD-329 fail only on an event's board (activity 2003) | pass on RC1; step 3's distance tracked live walking away, its countdown on an approach not judged (an RC2 try ended the gallery on a `tp` hop) | none (events and the Serenitea Pot are outside the playtest) |
| 7. Avatars and team | 69 | pass, known issues: 59 ready, 9 with issues, 0 not ready, 1 pointer | pass on RC1 | ACC-129, ACC-150, ACC-173, ACC-177, PRO-60 |
| 8. Combat, reactions, death and revive | 192 | fail: CMB-31 and CMB-54 not built (a golden test and a payload the 7.2 client never sends, neither seen by players); 170 ready, 20 with issues | pass on RC1 | CMB-74, CMB-99, CMB-116, CMB-164, CMB-170, CMB-171, CMB-172, CMB-173 |
| 9. Inventory and character upgrades | 79 | pass, known issues: 69 ready, 10 with issues, 0 not ready | pass on RC2 | ACC-101, ACC-121, ACC-264 |
| 10. Quests | 206 | pass, known issues: 151 ready, 54 with issues, 0 not ready, 1 pointer; PRO-164's failure is its check's forced accept, reworded for rerun | pass on RC1 | QST-25, QST-26, QST-87, QST-91 to QST-96, QST-102, QST-134, QST-137, QST-232, QST-276 to QST-285, QST-297, QST-299, QST-301 |
| 11. Daily commissions | 21 | pass, known issues: 19 ready, 2 with issues, 0 not ready | pass on RC1 | QST-114 |
| 12. Domains, ley lines and bosses | 131 | pass, known issues: 112 ready, 18 with issues, 0 not ready; DUN-89, DUN-94 and PRO-98 fail only on command or test setups | pass on RC1 on a post-prologue account (a fresh one is held back from the domain by the prologue's area lock); step 3's revisit on RC2 | DUN-14, DUN-44, DUN-85, FEA-132, WLD-233, WLD-239 |
| 13. Spiral Abyss | 35 | pass, known issues: 34 ready, 1 with issues, 0 not ready | pass on RC1 on a post-prologue account | none |
| 14. Card game (TCG) | 131 | pass, known issues: 108 ready, 22 with issues, 1 not ready (GCG-103) | pass on RC3, all five steps, step 3 on a tavern week guest | GCG-42, GCG-45, GCG-57, GCG-65, GCG-71, GCG-74, GCG-78, GCG-80, GCG-102, GCG-103, GCG-104 |
| 15. Wishes | 37 | pass, known issues: 30 ready, 6 with issues, 1 not ready (FEA-7) | pass on RC1 | FEA-2, FEA-7, FEA-13, FEA-31 |
| 16. Shop, battle pass and mail | 65 | pass, known issues: 58 ready, 7 with issues, 0 not ready | pass on RC1 | FEA-43, FEA-74, FEA-377, FEA-399 |
| 17. Exploration | 79 | pass, known issues: 60 ready, 19 with issues, 0 not ready; FEA-124, FEA-143 and FEA-152 fail only on test setups | pass on RC1: steps 2, 3 and 5. Not runnable: step 1 (no statue prompt while the prologue's quests run) and step 4 (the test accounts past the prologue had every waypoint unlocked by command, and a fresh account is held back from Sumeru by the prologue's area lock) | FEA-140, FEA-153 |
| 18. Achievements, watchers and the Archive | 101 | pass, known issues: 87 ready, 13 with issues, 1 not ready (QST-181); QST-147, QST-168, QST-171, QST-175 and QST-179 fail only on command or test setups | pass on RC1 | QST-145, QST-148, QST-151, QST-178, QST-181, QST-235 |
| 19. Co-op | 79 | fail: MP-7 not built (co-op list conditions whose only sources are event plays, not seen by players); 74 ready, 2 with issues, 1 not ready, 2 pointers | pass on RC2, step 4's claims by both players, and step 5 also after a co-op domain, by Leave Team and by a kick | MP-10 |
| 20. Friends and chat | 39 | fail: FEA-92 not built (a request the 7.2 client never sends, retired on an assumed answer the human has not confirmed); 37 ready, 0 with issues, 1 not ready, 1 pointer | pass on RC2; step 1's Server contact is drawn below a friend once one is added (the client's own sort), and step 4's line showed unread in the recent chat list | MP-53, MP-56 |
| 21. Resin, cooking, forging and crafting | 45 | pass, known issues: 44 ready, 0 with issues, 1 not ready (FEA-106) | pass on RC1 | FEA-106 |
