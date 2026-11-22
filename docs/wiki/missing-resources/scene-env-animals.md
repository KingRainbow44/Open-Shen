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

**What is present:** the pack's `Scripts/` come from the 7.1-era script set, which carries
environment files for scenes 3, 4 and 9 only. Scene 3 has 426 zones, 323 of them `ZONE_ANIMAL`,
in level-1 areas 1 to 8, 11 to 14, 17 to 20 and 22 to 24. Every `envType` they use has a 7.2
`EnvAnimalWeightExcelConfigData` row.

**What is missing:**

- `ZONE_ANIMAL` zones for the other 7.2 level-1 areas of scene 3 (9, 10, 16, 21 and 25 onwards,
  `WorldAreaConfigData`). Whether 7.2 has animal zones there at all is not known.
- Environment files for every scene other than 3, 4 and 9.
- Proof that the 7.1-era zones still match the 7.2 map. Nobody has checked a zone against the
  7.2 client.

**What a fix looks like:** a `scene<scene>_environment.json` per scene, in the shape above, holding
every 7.2 zone with its polygon, height range, `envType`, `animalMaxNum` and `refreshTime`, taken
from the official 7.2 data or recorded against the 7.2 client (where butterflies, crabs and
fireflies appear on their own). The fix belongs in the resource pack repository, which builds the
pack's `Scripts/`.
