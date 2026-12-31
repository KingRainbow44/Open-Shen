# Human - Exploration Systems

The agent was given these instructions. Local-only names and machine paths that tracked files may
not carry are replaced by bracketed placeholders; nothing else is changed.

"You are "exploration". Read [feature brief] first; it is binding. Branch
feat/exploration-systems, worktree name exploration-systems."

"Players report whole exploration mechanics as dead (GitHub issue 10, read only): the Natlan
phlogiston bar never works or refills; saurian indwelling does not turn the player into the
saurian; the Dornman Port butterfly gliding mechanic does nothing; the "Go Collect" local specialty
tracking feature does nothing; world bosses take minutes to return. Much of phlogiston is built and
unit-tested (ACC-304 to ACC-306 and later in docs/CATALOGUE.md; 079 entries on phlogiston), so find
out for each claim what really happens on a live client and why."

"1. For each mechanic: trace client request, ability or notify, server handler and data. Use
docs/CATALOGUE.md and the ability code first, then the 7.2/7.3 client code. Write a table in a plan
file: works, broken (cause), missing."

"2. Fix or build what is broken or missing, most player-visible first: phlogiston gain, drain and
refill (waypoints, statues, fruit, vents), saurian indwelling (enter, skills, leave), Go Collect
(which request, which reply: the tracking needs gather point data the server can compute from
groups), then Dornman Port, then other region mechanics the catalogue lists as unbuilt (Fontaine
diving stamina and arkhe, Sumeru aranara gadgets, Natlan warriors' challenges) if they are dead."

"3. World boss respawn: 7.3 data says 300 s, players say it is 10 s after claiming and leaving
since 4.8. 26 world boss groups newer than 3.4 have no refresh_id, so they never refresh on their
timer: find how they should come back, and make every world boss return after its reward is claimed
and the player has left, with the delay as data. Cite the client data or patch notes for the
number."

"Ask for in-game checks early ([test requests]): the claims need a live look before you build much.
Clients 2 to 4 can run them."

Update from the coordinator, during the task: "Human decision: 7.3 is the only version we target;
7.2 is backwards compatibility only. Test on the 7.3 pack alone, reverse the 7.3 client first, and
use 7.2 only as a dictionary for names. Don't break 7.2's codec or version gates, but don't spend
runs on it."

---

# Agent - Exploration Systems

## Findings

Read statically from the 7.3 pack, the 7.3 client and the server; "live" marks what a 7.3 client
showed.

| Mechanic | State before | Cause, and what was done |
|---|---|---|
| Phlogiston bar shown | broken, live | `PlayerLoginRsp.is_use_ability_hash` was never set, so the client dropped every value key sent as a hash and the bar found no value to show. Fixed on its own branch (CMB-178) |
| Drain by a character | works once the bar shows, live | ACC-305 |
| Refill by a picked item | works (ACC-304), live | |
| Refill at a waypoint or statue | works at 112 of 135 points, live | A hidden gadget (70331538) on the point refills through the client. 23 points had none; the pack adds them (ACC-397) |
| Refill by an Everflame Seed, wind or fissure | works, live at a seed | ACC-305 |
| Embercore Flower | broken, live | Its gather row starts with the pick off and no dump holds the script that turns it on. The pack adds one (WLD-442) |
| A saurian's own 50 points | missing | Only a vehicle with a `Vehicle` target site held any. Built (ACC-305) |
| Any saurian's skills | broken, live | The three newer vehicle move types have obfuscated names, and a vehicle with an unknown move type got no abilities. Fixed (WLD-437) |
| Indwelling a Spiritsconce | broken, live | The seat reply left out the position and rotation, and the client stops seating the avatar halfway without them. Fixed (WLD-437) |
| Indwelling a living saurian | broken, live | No script defines the function the client calls, below. Built (WLD-437) |
| Natlan's totems, 633 | missing | They ask through the same call as a living saurian, and only a monster was answered. Built (WLD-460) |
| Go Collect | missing, live | The client's request had no name and no handler. Built (FEA-433) |
| Dornman Port moth rings | broken, live | As indwelling, through `SLC_TryOnMothSpirit`. Built (WLD-438) |
| World boss return | broken, live | 300 s, and only on a group reload. Built (WLD-439) |
| Newer world bosses' blossom | missing, live | 25 groups hold the boss alone, so a kill pays nothing. The pack gives 24 of them a blossom; the 25th is the Icewind Suite, below |
| Diving stamina | missing, live | No rule for the client's diving motion states. Built (CMB-179) |
| Resume spot after a saurian ride | broken | A saurian's ground states did not count as ground, so a rider's last valid spot stayed where they mounted, and getting off put it back there. Fixed |
| Arkhe in combat | not checked live | Ordinary client-run ability actions, nothing missing on the server |
| Fontaine's launcher cannons, 231 | missing | The group flies the player, and neither the function nor the path is in any file. Built on an inferred path (WLD-443) |
| Arkhe collectors, 6 | nothing missing found | Their functions only tell the group, and no group placed with one holds anything to open |
| Arkhe amplifiers, 8 | missing | The group switches one on (`SGV_OPAmp_On`), and it only strengthens monsters. Left off: what turns it off again is not understood |
| Spiritsconces, 159 | missing | A boarded one stayed its group's: gone when the group unloaded, never back. Fixed (WLD-444) |
| The Icewind Suite | missing | Its group held two dolls and no boss. The client's talks give the start (WLD-445) |
| Aranara gadgets in Sumeru | work as far as checked | The lyre plays, live. The sight markers (70330255) sit in a suite a quest switches on |

Warrior's challenges and the creatures in unloaded underwater groups belong to another task.

### The ability Lua calls

`SLC_Transfer_Vehicle` (indwelling) and `SLC_TryOnMothSpirit` (moth rings) are `ServerLuaCall`s
of type `FromGroup`. A modifier the player's ability puts on the saurian or the ring raises them, so
the source, and with it the group, is the saurian's own. No group script in the pack defines either
function, so nothing runs. Of the 1,473 functions 7.3's abilities call, 1,129 have no script.

The post-3.4 key `OODOCFMJLJK` (`FromSource`, `FromTarget` or unset) on 52 of the calls is not a new
`isTarget`: three calls carry both. Inferred from all 52 sites, it names the entity whose player the
call is for. A bullet hitting an avatar says `FromTarget`; a gadget aimed at its own caster says
`FromSource`; both calls above aim at the modifier's applier and say `FromTarget`. The server passes
the invoke's sender, which in co-op is whoever holds the saurian's authority, not who indwells it.

### World boss return

- Version 4.8 patch notes: open-world bosses except Andrius go "from 5 minutes to 10 seconds
  (After the respawn timer ends, Travelers need to teleport to another area and return)".
- Version 5.3 patch notes: after claiming a 40 Original Resin reward "you no longer have to
  teleport away and wait for the Boss to respawn. Bosses will respawn right away in their original
  location."
- Version 6.4 patch notes: a boss whose blossom is not claimed respawns after the blossom
  disappears.

So 7.3 brings a boss back in place once its blossom is gone, claimed or not. The 10 s stay as the
interval a group reload is judged on, counted from the kill or the end of the blossom. The client's own `RefreshPolicy` row 1003 still says 300 and
is shared with 60-odd dungeon and activity groups, so it is not edited.

## Design

1. **Whose call it is** (resources, world-ability): `LuaCallParams` reads the key above and the call's
   `uid` becomes the player of the entity it names, else the sender as before. The pack maps each
   version's spelling to one name. Unit test: a saurian's call aimed at a guest names the guest while
   the host sends it.
2. **Indwelling** (world-gadget, game seam): a `SLC_Transfer_Vehicle` whose group has no such
   function runs a built-in. It finds the target monster's saurian tag (30011 to 30016), summons the
   vehicle of that tag at the monster's place, takes the monster away without drops or a kill, and
   seats the caller. The monster returns at its place after 60 s. Unit tests: the tag picks the
   vehicle; a monster of no saurian tag, a dead one, or a caller already driving it changes nothing.
3. **Saurian meter** (world-gadget, world-ability): every saurian vehicle holds
   `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT`; an `Auto` cost takes from the ridden saurian first and
   the rest from the player. Unit tests on the split.
4. **Waypoint and statue refill** (pack): the hidden refill gadget on the 23 points that lack it.
   A server-side refill was written first and dropped, as it would have run twice at the other 112.
5. **Go Collect** (feature-exploration): `MaterialHintReq` answered by `MaterialHintRsp` and
   `MaterialHintNotify` with up to three circles over the item's living gather points; a pick
   lowers the count and an emptied circle moves on. Item 0 stops. Unit tests on the clustering.
   Waits on the protocol names. An item an animal gives (`env_animal_gathers`, entity type Monster)
   takes its spots from the scripts' monsters through `SceneGroups::sought`, whose `Standing` leaves
   out the dead and what no current suite spawns. `EnvAnimalCaught` carries the group and config, so
   a catch counts like a pick. A saved group past its `refresh_id` policy reads as its next load
   leaves it, so the animals of a day before are back. Tests on the standing, the event and the hint;
   the circles are an in-game check.
6. **World bosses** (world-gadget, world-group, pack): a boss blossom's end brings its group back
   after a configured delay; the newer groups get a blossom and a refresh entry in the pack.
7. **Moth rings** (as 2): the built-in summons vehicle 45003201 at the caller and seats them.

8. **Diving** (world-combat, game seam): the two dive dashes cost their constants on the stamina
   timer and at their start; anything else fills the meter after its wait. The meter is player-core's
   prop, reached through a hook.
9. **A refused indwelling** (world-gadget) re-enters the scene in place: the client hides the avatar
   before it asks, and only an entry shows it again.

A saurian has no stamina constant in the client's data, so its dash costs phlogiston alone, which the
client's own ability already sends. No vehicle rule was added to the stamina timer.

## Assumptions

- The wiki, not the client, gives: a saurian's meter drains before the player's; an indwelt saurian
  returns after one minute; a claimed boss is back in roughly 5 s.
- A boss's own spawn is the place of its inferred blossom.
- A player asks for a mount or a flight from at most 15 m away. The client names the player, so without
  a limit anyone could name anyone.
- A Go Collect circle takes the points within 100 m of its first one and shows 20 m more.
- The dive meter also fills on land and while the land stamina drains.
- One Spiritsconce per species is seated; the wiki names four in all.
- A cannon without a coin trail flies 57 m, the middle of the 20 flights a trail shows (28 to 146 m).
  Those 20 also give the barrel: each climbs as steeply as its cannon's back points, and its first
  coin hangs about 10 degrees above that line, so a bare flight starts that much steeper.
- What a level bank keeps is read off the abilities that fill and spend it, as no client table lists
  it: a stuff's most is where its pickup starts to refuse, its values are the `SGV_` keys named like
  it, and its ability is the one named for the bank.
- An arc light is open while the gadget at its start stands, or will stand again once a player is near:
  shutting it drops its riders. The client only knows the lights the server
  names; what else official opens them by isn't known.
- A cannon flies at 15 m/s: the client's flight state ends after 15 s.

## Progress

- [12-23-2026] (17:40:11) Findings, design and the first live check request written. No code yet.
- [12-23-2026] (18:05:00) Ability hashes switched on at login on `fix/ability-hash-login`.
- [12-23-2026] (18:50:00) Indwelling, saurian meter and skills, moth rings, boss return, Go Collect
  and diving written with their tests. Pack side: 24 boss blossoms, 23 refills and
  the Embercore Flower's script. Left: `SLC_MothTryOnCurve` (13 small rings) and leaving a saurian at
  a tribe's edge.
- [12-23-2026] (20:26:37) Launcher cannons, Spiritsconces and the Icewind Suite written. Left, with the reason:
  `SLC_MothTryOnCurve` needs the level curves of 3 small rings, and the ejection at a tribe's edge
  needs the settlements' regions; both are the server's, and few players meet either.
- [12-23-2026] (21:37:55) Level bank Lua calls and the regions' ability groups written ahead of the devices, as the
  ocean current and Natlan need both (WLD-448, WLD-449).
- [12-23-2026] (22:05:00) Level banks written (WLD-450). The graffiti skill, the arkhe seeds and the lamp
  batteries all waited on them.
- [12-23-2026] (22:40:00) Script members are born with the server values their line names (WLD-451); nothing
  read them, though 745 lines of the pack carry some. A maglev point names its line in two of them, as
  the client puts the id together from its lower and upper 16 bits.
- [12-23-2026] (23:55:00) `EnterCurve` written (WLD-159): ocean and moon currents and the small moth
  rings enter their curves through it. A maglev line is boarded without one.
- [12-24-2026] The saurian and Paint Seelie totems answered (WLD-460), after content found that nobody can
  paint. Whether official refuses a transformation in co-op isn't known, so it isn't refused.
- [12-24-2026] First rides, by testers: every ocean current held the player at its ring, as `EnterCurve`
  sent no speed and the client takes the 0 as it is. It sends 12 m/s now, the client's own. In a cannon
  flight the avatar was invisible: the 7.3 client picks a flight's look by a route template and has none
  numbered 0. Cannons send 402, `ArkheCannon`, and the scripts' old marks their successors, 10 and 11.
- [12-24-2026] A tester found no prompt at five maglev points. The client boards a line only in the state
  Unlocked, which the server sends; 30 of the 85 lines start in it by their own data. Built as WLD-461, all
  lines open.
- [12-30-2026] Arc lights are open while their gadget stands (WLD-476). A light the 7.3 client isn't told
  about stays shut: 74 of the 76 that name a gadget. It polls that every frame of a flight and lets go of
  whoever is on a light that shuts, so an unloading group shuts none.
- [12-30-2026] Go Collect marks animals too (FEA-433): Scarab, Subdetection Unit, Etherwing Moth and every
  other item a scripted animal gives. A gather point's own respawn still shows only once its group loads.
