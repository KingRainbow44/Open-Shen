# Scene env animals

The official server spawns most crabs, lizards, frogs, butterflies and fireflies itself, outside
any group script: every few seconds it picks a random point around each player's avatar and, if
that point lies in an animal zone of the scene, spawns an animal drawn from the zone's
environment type. No 7.2 group script places a butterfly or firefly, so without this spawner they
only appear through a script or the console `spawn` command. Open Shen runs the spawner on the
zones the pack has, so animals appear only in the places listed under "What is present"; the
rest of the map stays empty until the zone data below is filled in.

**Where official reads it:** `JsonConfigMgr::loadSceneEnvironmentZone` loads
`Scripts/Scene/<scene>/scene<scene>_environment.json` for every scene, a list of zones with
`areaId` (the level-1 area), `envType`, `eventTypeList`, `pointVec` (the zone polygon on the x/z
plane), `top`, `bottom`, `isUseHeightRange`, `animalMaxNum` and `refreshTime`.
`SceneEnvAnimalComp::randomAnimal` looks the random point up with `findConfigEnvironmentZone`
(scene, the player's level-1 area, point), keeps only `ZONE_ANIMAL` zones, and draws the animal
from the zone's `envType` row of `EnvAnimalWeightExcelConfigData`, by game hour and weather.

**What is present:** the pack's `Scripts/` carry environment files for scenes 3, 4 and 9 only.
Scene 3 has 453 zones, 350 of them `ZONE_ANIMAL`, in level-1 areas 1 to 8, 11 to 14, 17 to 20,
22 to 24, 33 to 35 and 41. Of those, 323 come from the 7.1-era script set; the rest, in areas 33,
34, 35 and 41 and one in area 8, are fitted, not official. Every `envType` they use has a 7.2
`EnvAnimalWeightExcelConfigData` row.

**Areas that moved:** the 7.2 client reports which level-1 area the player stands in from its
own map polygons (`BinOutput/Scene/WorldArea/scene3_worldArea.json`), and 42 of the 323 animal
zones lie inside a different 7.2 area than their `areaId` says: 33 zones of area 5 are now in
area 9, five of area 4 in area 3, two of area 3 in area 2, one of area 2 in area 1 and one of
area 12 in area 13. Read as written, those zones would never spawn anything. Open Shen moves each
animal zone at load to the 7.2 area whose polygon holds the middle of the zone, and keeps the
file's `areaId` only when no 7.2 area holds it.

**What is missing:**

- `ZONE_ANIMAL` zones for the other 7.2 level-1 areas of scene 3 (10, 16, 21, 25 to 32, 36 to
  40, 42 to 49, 51 to 61 and 70 to 77, `WorldAreaConfigData`; area 9 has only the moved zones).
  Official 7.2 has animal zones there: it spawns crabs and lizards outside every zone the pack
  has. Their outlines, `envType`, caps and refresh times are not known.
- Official outlines, caps and refresh times for the pack's zones in areas 33, 34, 35 and 41 and
  its later one in area 8, which are fitted, not official.
- Environment files for every scene other than 3, 4 and 9.
- Proof that the 7.1-era zones still match the 7.2 map beyond their area numbers (see "Areas
  that moved"). Nobody has checked a zone's outline against the 7.2 client.

**What a fix looks like:** a `scene<scene>_environment.json` per scene, in the shape above, holding
every 7.2 zone with its polygon, height range, `envType`, `animalMaxNum` and `refreshTime`, taken
from the official 7.2 data or inferred against the 7.2 client (where butterflies, crabs and
fireflies appear on their own). The fix belongs in the resource pack repository, which builds the
pack's `Scripts/`.
