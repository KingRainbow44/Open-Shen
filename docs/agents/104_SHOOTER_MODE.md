# Human - Shooter Mode

You build the first slice of a missing system: the Traveler's SHOOTER MODE, just far enough that a
player can finish Archon main 7012 ("Gunfire in the Silent Lands").

1. Design before code: types, packets, saved state, who owns what, which parts get unit tests and
   which an in-game check. Reuse before you build.
2. The main risk is unknown wire content: which lists the client needs filled for the weapon. Settle
   as much as you can from the 7.3 client's code and mark what stays a guess; build it so that a
   guess is one line to change after the first try in the game.
3. Tests first: exec 135 gives gun and avatar once and only once; saves and loads; old saves load;
   the shooter never lands in a saved team, the avatar list's counts, co-op or the Spiral Abyss; the
   usual team comes back at the end, after a relog halfway, a death, a fall, a teleport out, a quit of
   the dungeon, a failed step.
4. The pack's rows: from the end of 701215 to 701217 the shooter must be fielded; a player who already
   stands in one of those steps from an older pack gets it too; and nobody else ever gets stuck in the
   mode: any step or place outside the quest puts the usual team back.
5. For older clients: the step must not break them worse than today.

Leave out: ammunition counting (send full stock), wearing and accessories, forced places, the
Mercenaries mode, event 5334. No stubs for them.

---

# Agent - Shooter Mode

## What the mode is

Another avatar, not a flag: 10000134 (male) or 10000135 (female), alone in the scene team, with the
pack item 224001. The hook and the gun's fire are the avatar's own abilities, run by the client.

## Who owns what

| Crate | Part |
|---|---|
| resources | `TpsWeaponExcelConfigData`, `TpsWeaponAccessoryExcelConfigData` and `TpsAmmunitionExcelConfigData` in `WeaponTables`, all optional |
| player-core `avatar/shooter.rs` | `ShooterAvatar` (the player's shooter, a component beside `Roster`), `give`, `field`, the client check, the ammunition stock |
| player-core `item/weapon/tps.rs` | `TpsWeapon`, a bag item with a guid, its place in the hands and its accessories |
| world-scene | an entity id per gun, `GunIds`, reserved and released with the avatar's own weapon id |
| world-gadget | a hidden weapon entity per gun |
| world-ability | each gun's ability state in the scene info |
| player-quest | exec 135, the `shooter` mark of a mirror lock, a loan lent again on entry into its dungeon or place |

`ShooterAvatar` is never in `Roster`, as trial and mirror avatars aren't. Saved teams, counts,
expeditions, party setup, co-op shares, the Abyss and the Theater all resolve avatars through
`Roster`, so none of them can take it. Only `by_guid_with_trials` (what a lock may field) and the
login list name it.

## Saved state

- The avatar is an ordinary `AvatarBin` row. On load its id sends it to `ShooterAvatar` instead of
  `Roster`, so no save format changed and an older server only sees one more avatar.
- The gun is a new `TpsWeaponBin` list in the items part.
- That the mode is on isn't saved. It follows from the running step and the dungeon.

A gun's place among those carried and its unlocked accessories are fields 4 and 3 of `TpsWeaponBin`. A list without
any place is an older server's, whose first gun was carried, or that of a player who found a gun before the shooter.

## When it is on

A step's begin exec `LOCK_DUNGEON_MIRROR_AVATAR_TEAM` with the list `shooter` lends it in the dungeon
of `params[4]`. Outside that dungeon the exec waits, and an entry into the dungeon runs the locks of
every running step again. So a relog, a teleport or a quit in between loses nothing, and leaving
puts the usual team back. The same holds for the two characters 701212 to 701215 lend.

`shooter` gives gun and avatar first if they are missing, for a player whose older pack ended 701215
without them. It asks the world to revive the shooter as it takes the field: one that died before
the player left has nobody beside it to go on with.

## The wire, from the 7.3 client's code

| Field | Read by the client | Sent |
|---|---|---|
| `SceneAvatarInfo.tps_weapon_list` (31) | guid, item, gadget, entity id, affixes, level, promote level, skin, ability and renderer state | all but the skin |
| `AvatarInfo.tps_weapon_list` (37) | the same setter, links the bag item by guid | without entity id and states |
| `SceneTeamAvatar` 1758, `AvatarEnterSceneInfo` 9 | not by the handlers of either packet | no |
| `SceneWeaponInfo` 12, the magazine | without a row the gun starts with its own config's magazine | no |
| `TpsAmmunitionDataNotify` (27371) | the whole stock; a magazine never holds more than it | in the login burst, with each lend |
| `Item.tps_weapon` (10) | affixes, accessories | both |
| `AvatarTpsWeaponChangeNotify` (3267) | the setter of 31 and 37, then the character takes its guns anew; an empty list does nothing | after each change, with the entity ids |
| `WearTpsWeaponRsp` (6793), `UnlockTpsWeaponAccessoryRsp` (8405) | the retcode, the second an event for its page | yes |

7.2 has the same fields under its own keys. The client owns every count: it takes each shot off the
stock itself and tells the server so in an ability invoke (`AbilityMetaUpdateTpsWeaponAmmunition`, a
negative delta per kind). An ammunition box or a dropped pack (`TPSSupplyAmmo`) sends the same invoke
with a positive delta and `is_stock_change`, and there the client leaves its own stock alone: it grows
only with `TpsAmmunitionChangeNotify` (7080, 23833 in 7.2), whose deltas it adds with 0 as the floor
and no ceiling. A supply into the magazine, which no ability of 7.3 asks for, the client adds by itself
(a positive delta without `is_stock_change`). So `AmmunitionStock` on the player follows both, and a
supply is answered with what fits below the table's most. The stock isn't saved: the server fills it up
with each lend (so at each step and each entry into the dungeon) and on each scene entry of the shooter.

## A gun after a death

As its holder dies the client takes all modifiers off a gun, and they hold what registers the gun
with the shooter. A gun whose state says `is_inited` gets none from the client, so one sent that way
without modifiers stays at 0/0 and stops the ziplines too. `world-ability` therefore sends a gun
without modifiers as new. The avatar needs nothing: its state never says `is_inited`.

## The open world

A step's `LOCK_MIRROR_AVATAR_TEAM` with the list `shooter` names a place: the scene in `params[3]`, `x,y,z,radius` in
`params[4]`. The step runs its lock again as the player goes over the edge or ends a transfer, one within the scene
too, so nothing about it is saved. The way out is 20 m wider than the way in. A loan ends when no running step's place
holds the player, and as the player leaves the scene, before the next one sets its own team. While a transfer loads the
player is nowhere, which ends no loan.

The usual team comes back led by whoever led it before, or by its first living avatar. A team another running main lent
or locked stays: the lock looks again with each step the player takes in the place.

## The weapon page

- `WearTpsWeaponReq` (21692) names the whole new list. The client sorts it itself, and its page counts the
  slots by the same constant: at most two guns and a grenade, at least a gun.
- `UnlockTpsWeaponAccessoryReq` (8907) names a gun and an accessory. There is no request to wear one: the page knows
  locked, obtained (the material is in the bag) and unlocked, and an unlocked one is always on.
- An accessory works through its affix, at level 0 like the gun's. Most of their rows have an id that ends in 1, so a
  row is found by affix and level, as the client does.
- A gained gun goes to the bag. The client's rows mark some; those go to the hands where the slot has room.

## Food, weapon, stamina

- A dish finds the shooter and lent characters as it finds the player's own. One that revives is
  refused, as for any avatar alone in the team.
- The shooter's own weapon 10012 is a sword to the tables, so the swap with another avatar is refused.
- Not built: the shooter's stamina is its own prop 10081, the server drains the usual 10011. So its
  bar stays full. Nothing is blocked by it.

## Guesses

Each is one line to change:

1. The gun's level is 1 and its promote level 0 (`TpsWeapon` rows have neither).
2. Its affix goes out at refinement 0.
3. The ammunition stock is the table's `maxCount`, one of its two equal counts.
4. The rows' mark (`is_worn_on_gain`) means "goes to the hands"; its real name is unknown.
5. The order of the refusals of a wear request, and `FAIL` for an accessory of another gun or one unlocked before.
6. The places of the steps, each a sphere around where the step is played.

## Older clients

6.5 and 6.6 lack the avatar's row. 7.0 has it, but its codec has none of the gun's fields. For these
three the exec gives nothing, the lock fields the usual team as today's unlock does, and a shooter
earned on a newer client is left out of the login lists. 7.2 plays it as 7.3 does.

## Tests

Unit tests: the wire keys (proto), the two tables (resources), giving once, save and load, an old
save, the lists of the login burst, who can't take the shooter (player-core), ids per gun
(world-scene), the gun's entity and its abilities (world-gadget, game on a pack), lending over entry,
exit, relog, failure and end (player-quest).

In-game: whether the client draws the gun, shoots, hooks and reloads. `docs/CATALOGUE.md`, the
shooter mode of the quest area.

## Progress

- [12-29-2026] (03:20:00) Design written, protocol part done.
- [12-29-2026] (03:50:00) Built and unit-tested, the pack's rows of 7012 with it. No client has shown it
  yet: QST-336 holds the checks.
- [12-29-2026] (05:10:00) After the reviews and the first tries in the game: the gun after a death,
  food, the weapon, both shooters in one save.
- [12-29-2026] (18:50:00) The other mains by place, the weapon page and accessories: built and unit-tested. QST-337 and
  ACC-409 hold the checks. Left: the guns a step puts in hand itself, places outside a quest, counting rounds.
- [12-29-2026] (22:10:00) After the reviews: transfers within a place, co-op, who leads after a place, another quest's
  team, the next scene's team. The checks of QST-336 behind the changed code are open again.
- [12-30-2026] (07:00:00) Ammunition boxes and the achievements for accessories built and unit-tested, the checks are
  in QST-336 and ACC-409. The first note on boxes above was wrong: the client waits for the server's answer.
