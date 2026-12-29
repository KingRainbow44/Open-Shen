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
| resources | `TpsWeaponExcelConfigData` and `TpsAmmunitionExcelConfigData` in `WeaponTables`, both optional |
| player-core `avatar/shooter.rs` | `ShooterAvatar` (the player's shooter, a component beside `Roster`), `give`, `field`, the client check, the ammunition stock |
| player-core `item/weapon/tps.rs` | `TpsWeapon`, a bag item with a guid |
| world-scene | an entity id per gun, `ShooterWeaponIds`, reserved and released with the avatar's own weapon id |
| world-gadget | a hidden weapon entity per gun |
| world-ability | each gun's ability state in the scene info |
| player-quest | exec 135, the `shooter` mark of a mirror lock, a dungeon loan lent again on entry |

`ShooterAvatar` is never in `Roster`, as trial and mirror avatars aren't. Saved teams, counts,
expeditions, party setup, co-op shares, the Abyss and the Theater all resolve avatars through
`Roster`, so none of them can take it. Only `by_guid_with_trials` (what a lock may field) and the
login list name it.

## Saved state

- The avatar is an ordinary `AvatarBin` row. On load its id sends it to `ShooterAvatar` instead of
  `Roster`, so no save format changed and an older server only sees one more avatar.
- The gun is a new `TpsWeaponBin` list in the items part.
- That the mode is on isn't saved. It follows from the running step and the dungeon.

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
| `Item.tps_weapon` (10) | affixes, accessories | affixes |

7.2 has the same fields under its own keys. The client owns every count: it takes each shot off the
stock itself and tells the server so in an ability invoke, which this slice ignores. The ammunition
boxes add to the client's stock the same way. The server only fills it up, with each lend (so at each
step and each entry into the dungeon) and on each scene entry of the shooter.

## A gun after a death

As its holder dies the client takes all modifiers off a gun, and they hold what registers the gun
with the shooter. A gun whose state says `is_inited` gets none from the client, so one sent that way
without modifiers stays at 0/0 and stops the ziplines too. `world-ability` therefore sends a gun
without modifiers as new. The avatar needs nothing: its state never says `is_inited`.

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
