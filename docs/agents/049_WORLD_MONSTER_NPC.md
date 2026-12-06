# Human - World Monster and NPC

"Official model"

"World first"

"World / player / features"

"Own resource pack repo"

"Use 7.1-era Lua for 7.2"

"Publish built packs"

"Seed server overlay from fan-made data"

---

# Agent - World Monster and NPC

## Scope

Builds `crates/open-shen-world-gadget/src/monster/` and `src/npc/`: the monster entity kind
(spawn from group scripts and monster tides, level and world-level scaling, affixes, pose and the
AI-relevant fields sent to the authority client, the alert sets the server tracks, the
death pipeline), the NPC entity kind (group NPCs, quest-scoped visibility through cached facts,
the hooks quest plans use for talk), environment animals and capture, and the monster equip part
executors. Every open-world monster comes from a group script, except that with
`[game.world] world_spawns = true` (off by default) 018's fan-made `WorldSpawns` overlay fills the
blocks whose script is missing from the pack (below).

Left to other plans: HP, fight properties, damage and the level formula's constants
(`042_WORLD_COMBAT_PROPS`, `043_WORLD_COMBAT_DAMAGE`); abilities and affix abilities at runtime
(`044`, `045`); authority assignment and appear (`040_WORLD_SCENE_AOI`); group suites, tides and
death records (`046_WORLD_GROUP`); drops rolled and granted (`032_GAME_SEAM`, `048_WORLD_GADGET`
world drops); talk content (`060_QUEST_TALK_TASKS`); fishing and fish monsters (M8 feature).

## Depends on

- `048_WORLD_GADGET` (same crate): `SpawnError`, `spawn_monster_weapon`, `spawn_world_drops`,
  the interaction module (`plan`, `InteractKind`, `InteractReward`, `ItemLimit`), `GadgetBornType`.
- `046_WORLD_GROUP`: `MemberBuilders`, `SpawnSpec`, `SpawnSource`, `FromGroup`, `raise`,
  `GroupEvent`, `GroupTarget`, `EventType`, `on_member_died`, `DeathKind`; 047's
  `challenge::on_monster_died`, `MonsterDeath`.
- `019_LUA`: `MonsterScript`, `NpcScript`.
- `020_ECS_CORE`: `emit`, `Event`, `WorldLevel` (shared seam component on the host player),
  `WorldOwner`, `PlayerIndex`, `GameData`, `Outbox`, `WorldRng`, `PlayerPhase`.
- `017_RESOURCES_TABLES`: `MonsterRow`, `MonsterCurveRow`, `MonsterAffixRow`, `NpcRow`,
  `WorldLevelRow`, `monster_base_props`; new rows under Data.
- `003_TYPES`: `MonsterId`, `NpcId`, `DropId`, `ConfigId`, `GroupId`, `Uid`, `EntityId`,
  `EntityCategory`, `Vec3`, `QuestId`.
- `039_WORLD_SCENE_CORE`: `InScene`, `Transform`, `SceneRoot`, `spawn_entities`,
  `despawn_entities`, `SpawnSpec`, `SpawnId`, `VisionContext { kind: VisionType, param }`,
  `AuthorityRule::Viewer`, `InfoHooks::entity` (048 registers this plan's builders),
  `players_in_scene(&World, Entity) -> Vec<Uid>`.
- `040_WORLD_SCENE_AOI`: `Visibility::{Range, Quest { quest, level }}` and `ActiveParentQuests`
  (quest-scoped NPCs; 040 evaluates them, no hook here), `GroupVisionType`.
- `041_WORLD_SCENE_ENTER`: `CurrentAvatar`.
- `042_WORLD_COMBAT_PROPS`: `init_monster_props(world, entity, &MonsterRow, level, mp: MpScale)`,
  `adjust_monster_level(pack, world_level, base_level) -> u32`, `MpScale` (042's type),
  `refresh_mp_props(world, entity, MpScale)` (M6),
  `CreatureLevel`, event `HpRatioChanged { entity, ratio }`; from `043`: `CreatureDied { entity,
  scene, killer, killer_entity, reason: DieReason, attack_tag }`, `CreatureDamaged { target,
  attacker, attacker_uid, amount, element }`.
- `044_WORLD_ABILITY_RUNTIME`: `init_creature_abilities(world, entity, config: &ConfigEntity,
  extra: &[AbilityHash])` (`ConfigEntity` is 044's, in resources); `FeatureTags` is 045's
  component, inserted by that call. 045's `Executors`, `ActionCtx`, `ConfigAction` for the equip
  part executors. 042's `InCombat` and 043's `AttackTarget` are not read here.
- `022_SERVER_FACADE`: `[game.world] world_spawns`; 018's `Server/WorldSpawns` table.

## Design

### Module layout

```
crates/open-shen-world-gadget/src/monster/
  mod.rs        Monster, MonsterKind, MonsterSpawn, spawn_monster, scene_monster_info, builder
  affix.rs      affix list resolution
  alert.rs      MonsterAlert, MonsterAlertChangeNotify handler
  hate.rs       engaged_players (official `getEngagedPlayerOnScene`)
  level.rs      SceneReviseLevel, spawn level, world level scaling call, co-op scaling
  route.rs      MonsterRoute, set_monster_route (official `Monster::setupMonsterRoute`)
  death.rs      death pipeline, MonsterDied
  hp_drop.rs    hp threshold drops
  env_animal.rs EnvAnimal, capture
  equip_parts.rs the three equip part action executors (045's table)
crates/open-shen-world-gadget/src/npc/
  mod.rs        Npc, spawn_npc, scene_npc_info, builder
  (no scope.rs: quest NPCs are visible to everyone, as official groups; human, 11-26-2026)
crates/open-shen-world-gadget/src/scene_env_animal.rs
                SpawnRules, SceneEnvAnimals, the scene env animal pass
crates/open-shen-world-gadget/src/world_spawns.rs
                the `WorldSpawns` overlay builder, behind its switch
```

### Monster kind (`monster/mod.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterKind { Ordinary, Boss, Partner, EnvAnimal, Fish }   // excel `type`

#[derive(Component, Clone, Debug)]
pub struct Monster {
    pub monster_id: MonsterId,
    pub kind: MonsterKind,
    pub born: MonsterBornType,
    pub pose_id: u32,
    pub init_pose_id: u32,
    pub affixes: Vec<u32>,
    pub is_elite: bool,
    pub title_id: u32,
    pub special_name_id: u32,
    pub drop: MonsterDrop,
    pub ai: MonsterAi,
    pub weapons: Vec<Entity>,
    pub summoner: Option<Entity>,
}

#[derive(Clone, Debug, Default)]
pub struct MonsterDrop { pub drop_id: Option<DropId>, pub drop_tag: Option<String>,
                         pub kill_drop: Option<DropId>, pub hp_drops: Vec<(DropId, f32)>,
                         pub fired_hp_drops: u8 }

#[derive(Clone, Copy, Debug, Default)]
pub struct MonsterAi { pub disable_wander: bool, pub ai_config_id: u32, pub level_route_id: u32 }

pub struct MonsterSpawn<'a> {
    pub entity: Option<Entity>, pub scene: Entity, pub monster_id: MonsterId, pub pos: Vec3,
    pub rot: Vec3, pub level: u32, pub born: MonsterBornType,
    pub script: Option<&'a MonsterScript>,
    pub affixes: &'a [u32],   // official GM `-X`, joining the script's affixes (034's `spawn`)
}

/// On a scene entity: added to every group member's base level there (050's dungeon revise).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneReviseLevel(pub u32);

pub fn spawn_monster(world: &mut World, spawn: MonsterSpawn) -> Result<Entity, SpawnError>;
pub fn scene_monster_info(world: &World, monster: Entity) -> Option<SceneMonsterInfo>;
```

`spawn_monster`:

1. `MonsterRow` must exist (`SpawnError::UnknownMonster`).
2. Level (`level.rs`, below); spawn the entity with `Monster`, `CreatureLevel`, `MonsterAlert`.
3. `spawn_entities(world, vec![(Some(entity), SpawnSpec { category: Monster, visibility:
   Visibility::Range(vision level), authority: AuthorityRule::Viewer, id: SpawnId::Allocate, ..
   })], VisionContext { kind: VISION_BORN, .. })`: 039 allocates the id, picks the nearest viewer
   as authority and sends the appear notify.
4. 042 `init_monster_props` with 042's `MpScale` (below); 044 `init_creature_abilities` with the
   affix abilities.
5. Weapons: one `spawn_monster_weapon` per non-zero `equips` entry of the row (048).

The group builder (registered with 048's in `MemberBuilders`) maps a `MonsterScript`: `pose_id`,
`affix`, `is_elite`, `title_id`, `special_name_id`, `drop_id`, `drop_tag`, `ai_config_id`;
`disable_wander` is parsed but read by nothing, as official 3.4's server never reads it;
`level_policy` is `Fixed` in dungeon scenes and for groups with `is_ignore_world_level_revise`.
A non-zero `spec.vision_type` (046) is inserted as 040's `GroupVisionType` before
`spawn_monster`'s step 3. After spawning it raises `ANY_MONSTER_LIVE { param1: config_id,
param2: is_from_script, param4: monster type code, source_eid }` to the group, as official
`Group::createMonster` (`is_from_script` is 0 for suite spawns). A tide monster
(`SpawnSource::TideMonster`) is the same spawn; 046 raises the tide event.

Script spawns and born types: official sets `GroupEntityParam.is_from_script` in exactly five
callers, `ScriptLib::CreateMonster` (immediate and delayed), `CreateMonsterWithGlobalValue`,
`CreateMonsterByConfigIdByPosByBornType` (so `CreateMonsterByConfigIdByPos` too),
`CreateMonsterFaceAvatar` and `MonsterTideComp::checkAndAddTideMonster`; suite, refresh and
`spawn_by_config` spawns leave it 0. 046's `SpawnSource` carries it:

```rust
pub enum SpawnSource<'a> {
    Monster(&'a MonsterScript),
    /// A `ScriptLib` create (official `is_from_script`); `born` NONE keeps the default.
    ScriptMonster { script: &'a MonsterScript, born: MonsterBornType },
    TideMonster { script: &'a MonsterScript, tide: u32 },
    ..
}
```

The builder reads `ANY_MONSTER_LIVE.param2` as 1 for `ScriptMonster` and `TideMonster`, 0 for
`Monster`, and the monster's born type as `born` when it is not NONE, else `DEFAULT` (official
`createMonster` copies `param.monster.born_type` only when non-zero), so it reaches
`SceneMonsterInfo.born_type`. Tests: `a_script_spawn_raises_any_monster_live_from_script`, and
053's `create_monster_by_born_type_appears_with_that_born_type`.

`CreateMonsterFaceAvatar` (053, official 3.4 `ScriptLib::CreateMonsterFaceAvatar`): designed
here, built in `open-shen-script-world-gadget`'s `monster.rs`. Official reads `{entity_id, monsters = {config_id, ..}, ranges = {near, far},
angle}`, uses the scene owner's avatar when `entity_id` is 0, and for each config id draws an
angle in `[-angle/2, angle/2)` and a length in `[near, far)`; the monster's `rot.y` is the
entity's yaw plus the angle plus 180 (less 360 above 360), and its position the entity's minus
`length` along that yaw (x by sine, z by cosine), so it stands in front of the entity facing it.
Returns: -5 without a scene, group or owner, -1 for a missing `entity_id` key or entity, -3
for an `angle` outside `(0, 360]` or `ranges` without two growing entries, -2 for `monsters`
that is no list or names a config id the group lacks; a monster that then fails to spawn is
logged and skipped, and the call is 0. Each position must lie in a `ConfigEnvironmentZone` of
event type 8 (`ZONE_AMBUSH_MONSTER`) for the scene and the owner's level-1 area
(`JsonConfigMgr::findConfigEnvironmentZone`, 039's `CurrentArea.level1`); one miss fails the
whole call with -4 before anything spawns, else every monster spawns as a script spawn with born
type 2 (`RANDOM`). It needs 018 to read `Scripts/Scene/<scene>/scene<scene>_environment.json`
(the zones `docs/wiki/missing-resources/scene-env-animals.md` describes; scene 3's 7.1-era file
has 10 `ZONE_AMBUSH_MONSTER` zones). Official's zone test (`findConfigEnvironmentZone`): the
zones of that level-1 area whose `zoneBitType` has bit 8, the point inside the zone's x/z
bounding box, inside `bottom..top` when `isUseHeightRange`, then `isInSimplePolygon` on
`pointVec` (resources' `AreaPolygon::contains`). The pack's files carry `eventTypeList` but no
`zoneBitType`, the key official reads; 017's `EnvironmentZones` reads it as the OR of the list's
enum values (`ZONE_ANIMAL` 1, `ZONE_RAND_TASK` 2, `ZONE_RAND_QUEST` 4, `ZONE_AMBUSH_MONSTER` 8),
which the 7.2 client holds as the same four values (Open questions).

M2 shape (built): `Monster` holds `monster_id`, `kind`, `born`, `level` (the script level),
`pose_id`, `init_pose_id`, `affixes`, `is_elite`, `title_id`, `special_name_id` and `weapons`;
`drop`, `ai` and `summoner` arrive with their milestones. `MonsterKind` carries official 3.4
`MonsterType` codes (`Ordinary` 1 to `Partner` 6, `LittleMonster` 4, `Unknown` 0). The spawn
level is the group spawn level (below): the script level plus the group's and the scene's
`SceneReviseLevel`, then the world level adjustment, which a dungeon without a dynamic level and
`is_ignore_world_level_revise` skip; `MonsterSpawn` takes the finished level. The vision level is
the script's `vision_level` (official `MonsterScriptConfig::getVisionLevel`), else the row's, mapped
as 048 maps gadget rows. A monster carries `BornPos`, and its hook opens its AI
(`ai_info.is_ai_open`, born pos), as official `Entity::toClient` does for every entity. Weapons are
`MonsterWeapon` entities (category `Weapon`, `Visibility::Hidden`) spawned in one batch with the
monster, so a refusal spawns neither; a weapon gadget missing from `GadgetExcelConfigData` fails the
monster, as official `addWeaponGadget` failing fails `onBeforeEnterScene` (7.2: every `equips` id
has a row). A weapon's `SceneWeaponInfo` sends `entity_id`, `gadget_id` and an empty `ability_info`,
as official `WeaponGadget::toClient`. Weapons spawn `Follow(monster)` and get their props at full
HP (048's `init_weapon_props`). No `GroupVisionType` is inserted: 040 has none yet.

`scene_monster_info` fills `monster_id`, `group_id`, `config_id`, `weapon_list` (048's
`weapon_scene_info`), `authority_peer_id`, `affix_list`, `is_elite`, `owner_entity_id`
(summoner), `pose_id`, `init_pose_id`, `born_type`, `block_id`, `title_id`, `special_name_id`,
`ai_config_id`, `level_route_id`, the script's `mark_flag` and `is_light_config` (as `is_light`),
world-combat's cached `attack_target_id`, and `monster_route` from the route section below. The
cached target is never cleared, as official `cacheAttackTargetInfo` never clears it.
`summon_tag_map` and `fish_info` stay empty until their milestones.

A group member's `title_id` and `special_name_id` come from `group_names`, official
`Group::createMonster`: the describe row's `titleID` and a random name of its `specialNameLabID`,
a nonzero script value winning over either. A describe whose lab has no names refuses the spawn
(`SpawnError::EmptySpecialNameLab`), whatever names the script sets, as official
`randSpecialNameId` fails before the script values are read; no 7.2 describe has an empty or
zero lab. The describe row is official's digit rule
(`type_describe`, digits 2 to 6 of the monster id); only when that finds no row does the monster
row's own 7.2 `describeId` column name it (deviation: official has no fallback). Where the two
disagree (241 monsters in 7.2) the digit rule stays. In the 7.2 pack the column adds a row for
26050501 alone (describe 60501), whose three pool entries already set their own names; of the
other group monsters the digit rule misses, 25135301 has no `describeId` and 28020304, 28020309
and 28020315 name 28020304, an animal describe with no title, so they stay untitled.

### Monster routes (`monster/route.rs`)

Official 3.4 `Monster::setupMonsterRoute`: a script gives a monster a point array route through
053's `SetPlatformPointArray`, the client walks it, and the server only holds and shows it.

```rust
/// On a monster that a script gave a point array route; official `Monster::route_ptr_`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MonsterRoute {
    pub point_array_id: u32,
    /// One per `route` point, a `Reciprocate` route's way back included.
    pub point_ids: Vec<u32>,
    pub route: game::MonsterRoute,
}

/// 048's `PointArraySetup` gains official `PlatformRouteParam`'s `speed_level: u32` and
/// `arrive_range: f32`; only a monster route sends them, a gadget's ignores them.
pub fn set_monster_route(world: &mut World, monster: Entity, setup: PointArraySetup)
    -> Result<(), GadgetError>;
```

`set_monster_route`:

1. The entity must carry `Monster`, a `Transform` and a scene, else `GadgetError::NotAMonster`.
2. The points come from the scene's point array as in 048's `set_point_array` (shared lookup):
   an empty list, more than 1000 ids, an unknown array or point, or a `Loop` or `Reciprocate`
   route under two points is `UnknownRoute(point_array_id)`, and nothing changes.
3. The route is 048's `build_route` at the monster's position (official `current_transform`, so
   `turn_mode` puts every point there), then official `toMonsterRoutePoint`: each point also sends
   `has_reach_event`, set from the point's `is_reach_event` or, on a `OneWay` route, for its last
   point (official `is_trigger_one_way_end`, true by default); a `Reciprocate` route's mirrored
   points copy their originals' flag. `speed_level`, `route_type` and `arrive_range` go on the
   `game::MonsterRoute` (official `PlatformRoute::toClient(MonsterRoute*)`).
4. The component is replaced, with the point ids laid out as the route points (official
   `RoutePoint::point_id`, which `PLATFORM_ARRIVAL` reads by route index), then
   `MonsterPointArrayRouteUpdateNotify { entity_id, monster_route }` goes to the monster's
   viewers (official `notifyViewingPlayers`), on every call, an unchanged route included.

`scene_monster_info` sends the held route twice: in `SceneMonsterInfo.monster_route`, as
official 3.4, and in `SceneEntityAiInfo.monster_route`, where the 7.2 client reads it (field 9;
7.2's `SceneMonsterInfo` has no route field). Base gains `SceneEntityAiInfo.monster_route` under
009's base gap rule; v65 to v70 lack it and v72 lacks the other, so each client gets one copy.

Not built: the route is not simulated or saved (official keeps neither), official's monster tide
routes (`PoolMonsterTideComp`, 046's tides). 046's `PLATFORM_ARRIVAL` from
`ClientScriptEventNotify` reads this route through `MemberBuilders::arrival_point`, which
world-gadget installs (`monster::route::arrival_point`, official `onClientScriptEventNotify`): the
source must hold a `MonsterRoute` whose point at `param1` exists and has a reach event; the event
then carries `param1` the monster's config id, `param2` the point array id and `param3` the
point's id. A gadget source is dropped, as official's `Monster` cast.

### Level and scaling (`level.rs`)

Built shape: `group_spawn_level(world, group, base_level)`, official `Group::getAdjustedLevel`.
The group builder passes the member's level (the script's, or a `CreateMonster` `level`) through
042's `adjust_monster_level` at the world owner's `WorldLevel` (official
`Scene::getGroupInitWorldLevel` reads `PlayerWorld::getLevel`; 0, so the script level, while the
owner has none), unless the block entry sets `is_ignore_world_level_revise` or the group is in a
dungeon scene (official `DungeonScene::getGroupInitWorldLevel` is 0 unless `isDynamicLevel`, and
most 7.2 dungeons leave it unset). `Monster.level` and
`CreatureLevel` hold the result; `spawn_monster` called directly (the console) keeps its level.
050's dynamic-level dungeons take the created world level (official `getGroupInitWorldLevel`
with `isDynamicLevel`, `DungeonWorldLevel` on the scene).
The group's revise level (`getFinalReviseLevel`: 046's `GroupRecords::revise_level`) is added to
the base before the adjustment, and also when the group skips it, as official.
The scene's revise level (official `scene_revise_level`, set by `DungeonScene::setReviseLevel`)
is added to the base too: `SceneReviseLevel` on the scene entity, which 050 puts on every
dungeon scene with the row's `levelRevise`, and on a tower level's with the level row's
`monsterLevel` instead. It replaces the planned absolute
`SpawnLevelOverride` and `LevelPolicy`: official only adds, and the floor's
`overrideMonsterLevel` the plan read equals chamber 1's `monsterLevel` + 1 and the server never
reads it.
Not built: a nonzero `CreateMonster` `level` stays unadjusted in official (no 7.2 script passes
one), the activity growth half of `getFinalReviseLevel` (`ReviseLevelGrowExcelConfigData`, not
loaded), the activity world level limit that replaces the
owner's world level (`rely_activity_world_level_limit` when
`rely_start_world_level_limit_activity_id_` is set), and the relevel of spawned monsters on a
world level change (`Group::refreshMonsterLevel`).

```rust
/// On a scene entity: added to every group member's base level there (050's dungeon scenes).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneReviseLevel(pub u32);
```

- The world level adjustment is 042's `adjust_monster_level(pack, world_level, base_level)`, with the world level
  read from the host's `WorldLevel` component. For 042's reference, official
  `PlayerWorld::getAdjustedLevel` reads `L` = `WorldLevelExcelConfigData.monsterLevel` for the
  world level, `m`, `n`, `B` = the `WorldLevelFormulaMax`, `Min` and `City` constants, takes
  `divisor = min(L + m, B) - 1` and returns `(m - n) / divisor * (base - 1) + L + n` truncated, or
  the base level when that is not positive. Grasscutter uses `max(base, L)`. 042 ports the
  official formula and pins it with a golden test; this plan only calls it.
- Co-op: 042 applies `EntityMultiPlayerExcelConfigData` (7.2: 15 rows of HP and ATK percents per
  extra player, the ids 101-109 among them; official reads no other table for `mpPropID`) at spawn
  from 042's `MpScale { players }`, the world's `PlayerIndex` count, held guests included, clamped
  to 1..=4 (`level::mp_scale`). When the world's player count changes, every living group monster
  already in its big world scenes rescales to the new count (official
  `PlayerWorld::onPlayerCountChange` walks `SCENE_WORLD` scenes only, then
  `Group::refreshMonsterMpProp`, `Monster::refreshMpProp`), through 042's `refresh_mp_props`:
  `level::rescale_monsters`, which the game seam calls on 033's `PlayerJoinedWorld` and
  `PlayerLeftWorld`. A monster already dead and waiting for its death pipeline is skipped, so it
  keeps 0 HP (official removes it from its group at once). Built in M6 with the co-op transfer.

### Affixes (`affix.rs`)

```rust
pub fn affix_abilities(pack: &ResourcePack, row: &MonsterRow, script_affix: &[u32])
    -> Vec<AbilityHash>;   // pure, tested
```

The list is official `affix_set_`: the excel `affix` and the script's in one sorted set, the 0
padding dropped (M2: `monster::affix_list`, the plan's first-seen order was not official); each id
maps to `MonsterAffixExcelConfigData.abilityName` (7.2: 1,795 rows), hashed with
`AbilityHash::of`. An unknown affix id is skipped with a counted `warn!`. `SceneMonsterInfo` sends
the merged id list.

### Alert and engaged players (`alert.rs`, `hate.rs`)

The client runs monster AI (human ruling). The server keeps what drops and rewards need:

```rust
#[derive(Component, Default)]
pub struct MonsterAlert(pub BTreeSet<Entity>);      // avatars the monster is alert to

#[derive(Component, Default)]
pub(crate) struct AlertMonsters(pub(crate) BTreeSet<Entity>); // on the player

fn on_alert_change(world: &mut World, ctx: &HandlerCtx, notify: MonsterAlertChangeNotify);
pub fn engaged_players(world: &World, monster: Entity) -> Vec<Uid>;
```

- `MonsterAlertChangeNotify { monster_entity_list, is_alert, avatar_entity_id }`, official
  `onMonsterAlertChangeNotify`: the avatar is looked up in the sender's scene, and each listed
  monster of that scene whose `Authority` is the sender's peer (official `isAuthorityOf`) adds or
  removes it. An add to an empty set raises `MONSTER_BATTLE { param1: config_id, param4: monster
  type code, source_eid }` to the group (official `onMonsterAlertChange`), again after the set
  emptied. Official 3.4 passes the avatar entity id into a set it otherwise keys by player uid;
  the set here holds avatars and `engaged_players` reads their owners. Official also ignores the
  notify for a monster `isLogIgnored` holds for (no AI config, or `friendliness > 0`): `alert.rs`
  skips it on both paths, reading 044's `ConfigEntity::ai` through the row's `combatConfigHash`.
- `AlertMonsters`, official `alert_monster_set_` (`PlayerAvatarComp::onMonsterAlertChange`): the
  same notify inserts each monster for the avatar's owner on `is_alert` and removes it otherwise,
  so any one avatar's end clears it. A `LeftScene` removes it (official `onLeaveScene`), as does
  a `SceneInitFinished` (official `disappearInCurScene` at a same-scene `enterSceneReady`, which
  emits no `LeftScene`; here one step later, at init finish). `MonsterAlert`'s `on_discard` hook
  takes a despawning monster out of its avatars' owners' sets (official `clearAlertAvatar`).
  `player_in_alert`, the set not empty, fills 042's `StaminaHooks`.
- `engaged_players`, official `getEngagedPlayerOnScene`: owners of the alerted entities and the
  players whose `LastDeath.murderer` is this monster (`isKilledByEntity`, the murderer's top
  owner; here one owner hop), those still in the scene. Used for drop owners and
  `BossKilledByHate`, which add the killer. Damage alone engages nobody: official never reads the
  hurt map there, so the earlier hate list stand-in is gone now that both alert paths exist.
- `EntityAiSyncNotify` and `EvtAiSyncSkillCdNotify` are forwarded by 043's combat forwarding.
  Official `onEntityAiSyncNotify` also fills the alert sets from
  `local_avatar_alerted_monster_list` with no authority check: world-combat emits
  `AiSyncAlerts { player, scene, monsters }` and `alert.rs`'s `on_ai_sync_alerts` adds the
  sender's player to each listed monster's `MonsterAlert` (official keys this path by uid, so the
  set holds the player entity here) and the monster to its `AlertMonsters`, then drops from both
  every monster of `AlertMonsters` the list lacks (official `getDiffMonsterAlertSet`, which also
  ends alerts the notify path added for that player).

### Death pipeline (`death.rs`)

Triggered by 043's `CreatureDied` for a `Monster` (HP to zero, kill-self, fall), or by 046's
`RemoveMode::Kill`. The order and timing are official `Monster::onDie`:

1. 042 has already set the life state and sent `LifeStateChangeNotify`.
2. Clear `MonsterAlert` (nothing to do here: the set leaves with the entity in step 8, and
   step 3 reads it first, as official backs it up before `clearAlertAvatar`). Its `on_discard`
   hook clears the players' `AlertMonsters` then; nothing reads them in between.
3. Drop owners: `engaged_players` and the killer while in the scene, or the killer alone when
   neither is there, or the world owner when there is no killer (agent; official
   `getDropSurroundPlayers` takes the players within an unrecovered range). Emit `MonsterDied` (below): quest, watcher and the drop route
   (official sends the kill events, then `Monster::dropDie`). The seam route rolls the script
   drop, official `findDropIdCountByFallbackDropIdOrDropTag`: `drop_id` once, else the
   `drop_tag` row of 018's `Server/MonsterDropTag` at the monster's level (`dropId`, rolled
   `dropCount` times), else none; then the excel `kill_drop` on top, as official rolls both. A
   script `ban_excel_drop` (official `is_ban_txt_drop_`) leaves out the kill drop and the HP
   drops, and official `dropDie`'s three named monsters (group 133103545, configs 545001, 545009
   and 545010) roll no script drop. It
   splits each (048 `split_drops`, built) and spawns world drops at the death position
   (048 `drop_origin` gives every monster `MONSTER_DIE`; once 042's `Life` exists it must read
   `Life.state == Alive` for `MONSTER_HIT`, else an HP-threshold drop sets `origin.born` itself;
   `spawn_world_drops` one owner at a time) for the
   owners, granting the direct part. Then emit `BossKilledByHate { monster_id, group_id, uids }`,
   `uids` the engaged players and the killer while in the scene, bosses or not (official
   `Monster::onDie` raises `MonsterBeKilledByHateListEvent` with `getEngagedPlayerOnScene` for
   every death whose kill-self type is not `Disappear`).
4. Monster controller Lua `OnDie` when the monster's script defines it: `MonsterDieHooks`, run
   right after `MonsterDied`'s subscribers while the monster is still in the scene; 053 calls
   `OnDie(context, element_type, strike_type)` on `Scripts/Monster/<serverScript>.lua` (Progress,
   11-25-2026).
5. Monsters it summoned that live by their owner die (official `subCurHpToZero` with
   `CHANGE_HP_SUB_SUMMON`): each living monster whose `Summoned { summoner, alive_by_owner }`
   names it with `alive_by_owner` goes through world-combat's `kill`. Nothing writes `Summoned`
   until 045's summon action (official `summonHandler`, `alive_by_owner` from the action).
6. Challenge input: 047 `challenge::on_monster_died(world, &MonsterDeath { .. })`. Official
   records no death cause for challenges; its `UnnaturalCount` is never composed (047).
7. Raise `MONSTER_DIE_BEFORE_LEAVE_SCENE { param1: config_id, param2: killer uid, param3:
   die reason, param4: monster type code, source_eid }`, with no `uid`.
8. Leave the scene: `despawn_entities(.., VisionContext { kind: VISION_DIE, .. })` for the
   monster and its weapons (official calls its leave-scene with `VISION_DIE` here). The leave
   runs from the queued `MonsterDying` (below), with step 4 before it and step 9 after it, behind
   the death's events and with no timer. The client plays the death animation from the `Die`
   disappear; queued group events carry the entity id by value.
9. Group records and tides: 046 `on_member_died(member, Killed)` (official tide counters update
   after the monster left the scene).
10. Raise `ANY_MONSTER_DIE { param1: config_id, param2: kill_self_type, param3: die reason,
    param4: monster type code, source_eid, uid: killer }` to the group.

M2 build (`death::kill_monster(world, monster, killer)`, also `MemberBuilders::remove` for
`Kill` and `KillIfAlive`): steps 3 (`MonsterDied`, owners the killer else the world owner, no
drop fields), 7, 8, 9 and 10. Both events carry `param4`, the monster type code, as official
`onDie`; `param3`, the die reason, is 0 until 043, and so is `ANY_MONSTER_DIE`'s `param2` until
043's kill-self. Steps 1, 2, 4,
5 and 6 wait for 042, the alert set, 019's controller keys, summons and 047. M3 (built): step 2,
step 4, `BossKilledByHate`, step 5, and `param3` on both events, the `HpReason` code of
`CreatureDied`;
`kill_monster` is official `killSuiteEntity`: a monster with HP goes to zero through world-combat's
`kill` with `SubScript` (official `subCurHpToZero`), so `SPECIFIC_MONSTER_HP_CHANGE` and the HP
drops see it; one without HP runs the pipeline at once. Official runs `onDie` inside
`subCurHpToZero`, so a script kill (`kill_monster`, or `SetMonsterHp` to zero through 048's
`die_by_script`) runs it from the kill, marked `ScriptDeath` for the `CreatureDied` pass to skip:
`SPECIFIC_MONSTER_HP_CHANGE` for the killing change, then steps 3 to 10 with the challenge kill
counted at once, so a challenge its action starts next does not count it (test
`a_script_kill_before_the_challenge_its_action_starts_does_not_count_toward_it`). Step 4 and
steps 8 and 9 need the monster there and no Lua call running, so they queue as `MonsterDying`
behind `MonsterDied`; the group events queue ahead of whatever the action does next. An HP change
earlier in the same action still raises its event at the settle, after the death's. A death
through its HP (`CreatureDied`) queues `MonsterDying` the same way, so `OnDie` follows the drops
there too (test `die_hooks_run_after_the_kill_event_while_the_monster_is_in_the_scene`); only a
script kill of a monster without HP still runs steps 4, 8 and 9 inline.
As the gadget path, a one-off is recorded dead at the kill (`createMonster` then refuses it in the
same action), and `MonsterDying` passes `DeathKind::Removed` when a create in that action
refilled the slot; `records.dead` waits for the settle, so a same-action create or suite add
respawns a non-one-off, gadgets alike.
Still open: step 4 and step 6's cause. A monster already
gone is left alone, so a second kill does nothing. `Silent` removes the monster and its weapons
with `VISION_MISS` and no events. A removal of any mode leaves a monster dead and waiting for its
queued `MonsterDying` in the scene, so steps 4, 8 and 9 still run once (official ran them before
any trigger could remove it; test
`a_hit_killing_two_monsters_whose_first_trigger_refreshes_runs_both_deaths_once`). Every leave also takes the living summons alive by the monster,
with the same vision type (official `onBeforeLeaveScene`).

A kill-self of type `Disappear` skips only `BossKilledByHate` in step 3. Official's
`kill_self_type != Disappear` branch holds the per-engaged-player events
(`MonsterBeKilledByHateListEvent`, `WeeklyBossKillEvent`, the MP kill and no-vehicle watchers, all
consumers of `BossKilledByHate`) and `RoundMonsterDieEvent` to the drop-surround players, which is
not built; `MonsterDied`,
the drops (`dropDie` runs before the branch) and the summons in step 5 still run. Official bans a
kill-self's drops through the action's own `banDrop` flag (`is_ban_drop` into
`is_ban_all_drop_`): `CreatureDied.ban_drop` carries it, and such a death's `MonsterDied` names no
`drop`, `drop_tag` or `kill_drop` (WLD-422; 7.2's `FEFHBHCKEPE`, with `KKIEMHEJMHG` read as
one, 045).

HP threshold drops (`hp_drop.rs`, M3): on `HpRatioChanged`, each `hp_drops` entry whose percent
is crossed for the first time (bit in `fired_hp_drops`) emits `MonsterHpDropped { scene, pos,
drop, owners }` for the same seam route (official `Monster::dropChangeHp`). Then, official
`Monster::onChangeHp`, a group monster raises `SPECIFIC_MONSTER_HP_CHANGE { source_name:
config_id, param1: config_id, param2: old percent, param3: new percent, param4: monster type
code, source_eid }` when `percent / 10` changes, each percent whole and truncated. Both
percents come from the `old_hp`, `cur_hp` and `max_hp` that change's own `HpRatioChanged`
carries, as official: old `(int)(old_hp * 100 / max_hp)`, new `(int)(cur_hp * 100 / max_hp)`,
in f32, nothing raised when `max_hp` is zero. No per-monster state; subscribers run after a whole
hit batch, so `FightProps` would hold only the last hit. A change with
`HpChange.ban_hp_percentage_drop` (a kill-self's `banHPPercentageDrop`, official
`is_ban_hp_percetage_drop`) rolls no HP drop and leaves the watermark, as `dropChangeHp` returns
first; `HpRatioChanged` carries the flag (WLD-422).

### Environment animals and capture (`env_animal.rs`)

```rust
pub(crate) fn plan(world: &World, player: Entity, uid: Uid, monster: Entity, op: InteractOp)
    -> Result<InteractPlan, Retcode>;
pub(crate) fn capture(world: &mut World, monster: Entity);
```

- Official 3.4 `MonsterEnvAnimalComp`, which only monsters of excel type `MONSTER_ENV_ANIMAL`
  carry (60 7.2 rows: crabs, frogs, lizards, wisps, fish). Catching one is a `GadgetInteractReq`
  on the monster: 048's `interact::plan` hands a visible monster to `env_animal::plan`, which
  checks the reject distance (official checks it for every entity but pickups), then answers
  `FAIL` for any other monster (official `Monster::interact` with no component that accepts, -1).
  A `Start` op on an env animal plans nothing (its `interactCheck` is 0, with no alert or escape
  condition).
- Finish: the `EnvAnimalGatherExcelConfigData` row by (`animalId`, `Monster`), else `FAIL`; the
  reward is its `gatherItemList` without zero counts, `ItemLimit::EnvAnimal`, kind
  `InteractKind::EnvAnimal`, which answers interact type 0 (official monsters keep
  `Entity::getInteractType`). The seam checks it strictly with `check_grant` (official
  `checkAddItemBatch`) under `MONSTER_ENV_ANIMAL` and grants it.
- Apply (`capture`): out of its group's members with `DeathKind::Removed` and into
  `GroupRecords::dead`, with no group event and no one-off record (official `leaveScene` ends in
  `Group::delEntity`, whose `addDeletedEntityRecord` keeps an init-suite member out of later
  loads; unlike official `isInitConfigId`, the record covers any script member, same as the kill
  path), then the monster and its weapons leave with `VISION_PICKUP`. It stays gone through
  group reloads and relogs until its group refreshes. `apply` emits no `GadgetInteracted` for it.
- Before leaving, its viewers get `LifeStateChangeNotify` dead, as official `interact` changes
  its life state with notify; 042's `Life` is not touched, so no kill flow runs.
- The catcher gets one `DropHintNotify` of the items at the animal and `EnvAnimalCaught`
  (official `notifyDropHint`, `EnvAnimalEvent`); the seam counts the catch under
  `ITEM_LIMIT_ENV_ANIMAL`, as 048's gadget env animals. Not built: official's `MonsterDieEvent`
  after a catch (no consumer yet).
- `checkAndDisappearOnTime` (death once every player is far away) runs officially only from
  `SceneEnvAnimalComp::refreshEnvAnimal`, over the animals that scene component spawned; a group
  monster env animal never times out (human, 2026-11-19: keep official, no timeout for
  group-placed monster env animals), so it waits with the scene env animals below.
- Gadget env animals (butterflies, fireflies: gadget type `EnvAnimal`) are 048's `env_animal.rs`,
  official `GadgetEnvAnimalComp`. Crystalflies are gather points, not env animals.
- Scene-spawned env animals outside groups (official `SceneEnvAnimalComp::randomAnimal` over
  `EnvAnimalWeightExcelConfigData`, 15 rows by `envType`): milestone M8, with the leaves (human,
  2026-11-19). Blocked on data: official draws a random point around each avatar and spawns only
  inside a `ZONE_ANIMAL` zone of `Scripts/Scene/<N>/scene<N>_environment.json`, and the pack's
  7.1-era files hold those zones for scenes 3, 4 and 9 only, in scene 3 only for level-1 areas up
  to 24. `docs/wiki/missing-resources/scene-env-animals.md` lists what is missing and what a fix
  looks like. Until the spawner is built, butterflies and fireflies reach the world only through
  a script or 034's console `spawn gadget <id>`, which spawns on the avatar and so only serves
  048's catch check (see 048's gadget env animals). Built on the zones the pack has (M8, below).

### Scene env animal spawner (`scene_env_animal.rs`)

Official 3.4 `SceneEnvAnimalComp`, on every `PlayerWorldScene` (here a `BigWorld` scene).

```rust
/// `CONST_VALUE_ENV_ANIMAL_REFRESH` slots 0 (interval), 1 (max radius), 3 (min radius) and
/// 4 (scene cap), `CONST_VALUE_ENV_ANIMAL_GROUP` slots 0 (group distance) and 1 (group cap).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnRules {
    pub interval_s: u32, pub min_radius_m: u32, pub max_radius_m: u32, pub far_after_s: u32,
    pub max_in_scene: u32, pub group_distance_m: u32, pub group_max: u32,
}
impl SpawnRules { pub fn from_const_values(values: &ConstValues) -> Option<Self>; }

/// On the scene root: official `env_animal_map_`; runtime only.
#[derive(Component, Default)]
pub struct SceneEnvAnimals { animals: Vec<Tracked>, disabled: bool }
struct Tracked { entity: Entity, far_away_since_s: u64 }
pub(crate) struct ZoneCount { last_refresh_s: u64, animals: u32 }

/// On the world owner (`env_zones.rs`): official `env_zone_info_map_` of each scene; saved.
#[derive(Component, Default)]
pub struct EnvAnimalZones(BTreeMap<SceneId, BTreeMap<usize, ZoneCount>>);
pub const ENV_ANIMAL_ZONES: PersistEntry;   // `world-gadget/env-animals`, WorldOwner
/// Official `fromBin`'s day check (a later day only), run by the game on player-core's `LoggedIn`.
pub fn reset_env_animal_zones(world: &mut World, player: Entity, last: UnixMillis, now: UnixMillis);
/// On a spawned gadget, official `GadgetEnvAnimalComp::zone_index_`.
#[derive(Component)]
pub(crate) struct EnvAnimalZone(usize);

/// 048's alive-time leave: official `onEnvAnimalTimeout` on the gadget's zone.
pub(crate) fn release_zone(world: &mut World, gadget: Entity, scene: Entity);
fn release(zones: &mut HashMap<usize, ZoneCount>, index: usize);
/// Official `SwitchSceneEnvAnimal`: 2 enables, 1 stops, 0 also clears.
pub fn switch_scene_env_animals(world: &mut World, scene: Entity, kind: u32);
fn enable_scene_env_animals(world: &mut World, scene: Entity, enabled: bool);
fn clear_scene_env_animals(world: &mut World, scene: Entity);
/// Official `onWeatherChange`; 034's `weather` command runs it.
pub fn on_weather_change(world: &mut World, scene: Entity);
fn escape_excluded(world: &mut World, scene: Entity, climate_at: impl Fn(&World, Vec3) -> ClimateType);
/// Official `fireWormEscapeBlink`, from 048's fireworm pass.
pub(crate) fn fireworm_blink(world: &mut World, scene: Entity, pos: Vec3, blinks: u32);

impl ZoneCount { fn admit(&mut self, now_s: u64, refresh_time_s: u32, max: u32) -> bool; }
fn group_avatars(avatars: &[Vec3], distance_m: f32) -> Vec<Vec<usize>>;
fn count_by_group(animals: &[Vec3], groups: &[Vec<usize>], avatars: &[Vec3], radius_m: f32)
    -> Vec<u32>;
fn candidates(weights: &[EnvAnimalWeight], hour: u32, excluded: impl Fn(&EnvAnimalWeight) -> bool)
    -> Vec<((AnimalEntity, u32), u32)>;   // then `WorldRng::pick_weighted`
fn ring_point(center: Vec3, radius_m: u32, angle: f32) -> Vec3;
fn excludes(names: &str, climate: ClimateType) -> bool;
/// Official `checkEnvAnimalWeather`'s negation over the monster and gather rows of `id`.
fn weather_excludes(tables: &MonsterTables, entity: AnimalEntity, id: u32, climate: ClimateType)
    -> bool;
```

- Slots: official reads four `REFRESH` slots in `checkEnvAnimalConfig` in the order interval, max
  radius, far-away time, min radius, and caps the scene count at 200, which 7.2 puts in slot 4
  (`6, 40, 5, 5, 200`). `GROUP` is `50, 6` in 7.2, read as distance then cap from the getter
  names. A pack missing any slot, or one official `checkEnvAnimalConfig` refuses at load
  (interval 4 or less, far-away time 0, a max radius not over the min, a scene cap over 200),
  runs no spawner (logged at load). Official also refuses a missing or zero
  `CONST_VALUE_FIREWORM_ESCAPE_PARMA` slot 0 or 1; that row is not checked here. `SpawnRules` also keeps slot 2 as `far_after_s` for the
  monsters' timeout.
- Pass (official `onTimer`, `refreshEnvAnimal`): every `interval_s`, for each `BigWorld` scene
  with a current avatar in it. First the tracked animals: a gone one is dropped, a monster runs
  `checkAndDisappearOnTime` (048's far-away step with the max radius and `REFRESH` slot 2,
  official's reset quirk included) and, once due, dies (`LifeStateChangeNotify`, `VISION_DIE`)
  and is dropped. With more than `max_in_scene` left, nothing spawns. Otherwise:
  - `group_avatars`: each current avatar, in player order, joins the first group holding an
    avatar strictly within `group_distance_m`, else starts its own.
  - `count_by_group`: each animal counts for every group with an avatar strictly within
    `max_radius_m` (3D), as official's `break` leaves only the avatar loop.
  - Each group under `group_max` picks one of its avatars at random and tries one spawn there.
- Spawn (official `randomAnimal`, `createAnimal`): a whole radius in `[min, max]` and an angle in
  `[0, 360)` that official feeds to `cos`/`sin` as radians; the point keeps the avatar's height.
  It must lie in the scene's bounds (`isPosValid`) and in a `ZONE_ANIMAL` zone of the avatar's
  player's level-1 area (018's `EnvironmentZones`, its animal zones re-tagged to the 7.2
  level-1 polygons, below). The zone's count (`admit`) resets when it was
  never set or `refresh_time` is non-zero and strictly passed, and allows a spawn while it is
  under `animalMaxNum` (0 is no cap). The animal is drawn (`candidates`, then `pick_weighted`) from the zone's
  `envType` row with the scene owner's game hour and climate: a row with no hours and a weight,
  or with a weight and an hour range `[from, to)` holding the hour, minus any whose id has the
  climate in its `excludeWeathers` (gadget rows in `EnvAnimalGatherExcelConfigData`, monsters in
  `MonsterExcelConfigData`; official checks both tables for every id), then weighted. A gadget
  spawns at level 1 with no script, a monster at level 1 (official `MonsterParam`); a success
  counts in the zone and joins the tracked animals. An empty draw (no candidate at that hour or
  weather) also counts in the zone with nothing spawned, as official `createAnimal` answers 0
  for it; an `envType` with no weight row or a failed spawn does not.
- `excludeWeathers` holds the climates' Chinese names, read as 雨 rain, 雷雨 thunderstorm and 雪
  snow; `CLIMATE_` names are read too and anything else excludes nothing.
- Zone areas (deviation from official, orchestrator's pick on the 7.2 data): the 7.2 client
  reports the level-1 area from its own polygons (`BinOutput/Scene/WorldArea`), and 42 of scene
  3's 323 7.1-era animal zones name another area than the 7.2 polygon around them (33 zones of
  area 5 lie in 7.2 area 9; 4 to 3 five times, 3 to 2 twice, 2 to 1 and 12 to 13 once). Official
  matches the file's `areaId`, which would leave those zones dead, so 017's load moves every
  `ZONE_ANIMAL` zone to the level-1 polygon holding its vertex mean and keeps the file's
  `areaId` only when no polygon holds it. Ambush zones keep the file's area.
- Timeout (official `setZoneIndex`, `onEnvAnimalTimeout`): a spawned gadget carries its zone's
  file index (`EnvAnimalZone`). When 048's pass sees its alive time over, `release` takes one off
  that zone's count (never below 0) before it leaves, so the zone refills before its
  `refresh_time`. Official skips index 0, its unset value, so the file's first zone never gets a
  slot back; monsters never do (only `GadgetEnvAnimalComp` has the index).
- Switch (official `setIsEnableRefreshEnvAnimal`, `clearEnvAnimals`, behind 053's
  `SwitchSceneEnvAnimal`): `switch_scene_env_animals(world, scene, kind)` maps 2 to enabled, 1
  to disabled and 0 to disabled plus a clear. `enable_scene_env_animals` sets a flag on
  `SceneEnvAnimals` (enabled by default) and a disabled scene skips its whole pass, monster
  timeouts included. `clear_scene_env_animals` sends every tracked animal still
  there off with `VISION_MISS` (a monster with its weapons and summons) and empties the list;
  the zone counts stay, as official.
- Weather change (official `onWeatherChange`): `on_weather_change(world, scene)` sends every
  tracked gadget whose id excludes the climate at its own position (039's `climate_at` through
  the scene's weather cells, `weather_excludes` over the same rows as the draw, official
  `checkEnvAnimalWeather`) off with `VISION_GATHER_ESCAPE`, through `record_left` as 048's
  escape. Monsters stay, no zone slot comes back and the list keeps the gone ones until the next
  pass drops them, as official. Official calls it only from `WeatherArea::refreshWeatherArea`
  when a forecast changes an area's climate on the hour or an entry; 039's forecast refresh emits
  `WeatherChanged` there, which world-gadget routes to it. Official GM `WEATHER` does not call
  it; 034's `weather` command runs it on the player's scene after forcing or clearing a climate
  (agent pick, so the escape can be checked in-game).
- Fireworm blink (official `fireWormEscapeBlink`): `fireworm_blink(world, scene, pos, blinks)`
  spawns 70590008 at `pos` (level 1, state 0, no script or owner, official `GadgetParam`'s
  defaults) with `VISION_MEET` (`spawn_gadget_as`), sets its 048 `EnvAnimal` blink count to
  `blinks` and tracks it; it has no zone index, so its alive-time leave hands nothing back. A
  failed spawn is logged.
- Zone counts' save (official `SceneEnvAnimalCompBin.zone_info_map`, `EnvZoneInfoBin`): the
  counts live on the world owner's root in `EnvAnimalZones`, by scene id and zone index, and the
  pass, `release_zone` and the spawn count read and write them there, marking the owner changed
  only when a count changes. Save part `world-gadget/env-animals` (scope WorldOwner,
  `EnvAnimalZonesCompBin`: each scene's map of index to last refresh time in unix seconds and
  animal count). A scene whose owner is not in the world admits nothing. Official `fromBin`
  clears the scene's counts when the owner's last login (`getLastLoginTime`, the previous
  session's login, as player-core's `LoggedIn.last`) is not on today's day by the 4 am day start
  (`getTimeOffsetSec`) in `RefreshZone`'s time zone; the game's seam calls
  `reset_env_animal_zones` on `LoggedIn`, which clears every scene's counts of that player then.
  A last login on a later day than today, which only a clock rewind leaves, clears nothing: the
  counts hold until a login on a later day, the rule 048, 057 and 064 follow.
- A drawn animal, gadget or monster, appears with `VISION_MEET` (`spawn_animal`), as official
  `createAnimal` enters both with the meet context.
- Tests: the rules' slots, `admit`, `release`, `group_avatars`, `count_by_group`,
  `candidates`, `ring_point`, `excludes` and `weather_excludes` as plain functions; the disabled
  pass, the clear, the weather escape (`escape_excluded` with a fixed climate), the blink spawn
  and the owner's zone counts on a test world; the save part's round trip and the login reset.
  The pass, the spawns and the forecast-free weather trigger are in-game checks.

### World spawns overlay (`world_spawns.rs`)

With `[game.world] world_spawns = true` (default false), 046 loads the `Server/WorldSpawns`
entries of a block whose script is missing from the pack as script-less groups
(`GroupOrigin::Overlay`). The overlay keeps Grasscutter's `Spawns.json` shape: per entry `sceneId`,
`groupId`, `blockId`, `pos`, an optional `refreshId` and `spawns` of `{ monsterId or gadgetId,
configId, level, poseId, pos, rot }`. Members spawn through this plan's monster builder and 048's
gadget builder at the group spawn level, the world level adjustment included; such a group has no
suites, triggers or variables, so its members raise no script reactions, and its dead records and
respawn follow 046's records like any group: the entry's `refreshId` becomes the group's
`refresh_id`, and an entry without one never respawns its kills, since only a refresh clears dead
records (the seed names none). A block that has its script never reads the overlay. The switch is
read once at world creation.

Built: `overlay_groups(scripts: &SceneScripts, rows: &Table<WorldSpawnRow>, levels:
&MemberLevels, table: &VisionTable, config: &GroupLoadConfig) -> OverlayGroups` (046's types).
A row is left out when its block has any scripted group in the scene or its group id is a
scripted group's ("a block whose script is missing", agent). Each kept row becomes a group whose
built script holds its monsters and gadgets in one suite 1, with the overlay's own load mesh; a
spawn naming both a monster and a gadget is a monster (agent). A member's `pose_id` and `rot` come
from the row, and nothing else of the script is set. The game builds and inserts
`OverlayGroups` with the switch on, and asks for `Area::WorldSpawns` only then
(`preset::pack_areas`, `load_pack`).

### Monster equip parts (`equip_parts.rs`)

`init_world` registers 045's action executors `TriggerDropEquipParts`, `TriggerThrowEquipPart`
and `TriggerCreateGadgetToEquipPart` (S2), official `Monster`'s weapon gadget map: a weapon's part
is its `EquipPart`, else its gadget config's `equipment.attachTo` (017). Drop and throw take the
part's weapon out of `Monster.weapons` and leave its entity in the scene; create spawns a hidden
weapon entity on a part not yet held, held by 039's `AuthorityRule::Follow(monster)` (official
`addWeaponGadget` sets the weapon's `authority_peer_id_` to the monster's, and
`onAuthorityChangedToPeerID` moves the map's weapons with it), and sends
`TriggerCreateGadgetToEquipPartNotify` to the monster's viewers. An unknown part logs and does
nothing. A dropped or thrown weapon turns `Viewer` and stays with its holder. Like the spawned
weapons, a created one gets its props at full HP (048's `init_weapon_props`, official
`WeaponGadget::init`).

### NPC kind (`npc/`)

```rust
#[derive(Component, Clone, Debug)]
pub struct Npc { pub npc_id: NpcId, pub room_id: u32, pub parent_quest: Option<QuestId>,
                 pub block_id: BlockId }

pub fn spawn_npc(world: &mut World, spawn: NpcSpawn) -> Result<Entity, SpawnError>;
pub fn scene_npc_info(world: &World, npc: Entity) -> Option<SceneNpcInfo>;
```

- Group NPCs come from the group's `npcs` table through the builder: `NpcRow` must exist; entity
  category `Npc`; no fight properties; a non-zero `spec.vision_type` becomes 040's
  `GroupVisionType` before placement, as for monsters. `SceneNpcInfo { npc_id, room_id,
  parent_quest_id, block_id }`.
- A group's NPCs carry no parent quest, a pattern group's included: official `Group::createNpc`
  never sets `NpcParam.parent_quest_id`, and only an NPC outside any group joins the owner's quest
  NPC map (`Npc::onAfterEnterScene`). A quest's own NPC comes from 059's create request.
- 040's `Visibility::Quest { quest: parent_quest, level }` shows an NPC only to players whose
  `ActiveParentQuests` (040's cached fact) holds the quest, recomputing a player's view when that
  fact changes (mechanism 6 of 001). Official has no such sight filter; whether 059's quest NPCs
  take it is open.
- NPCs placed by the client's own scene data (not in any group) are not server entities; talks to
  them arrive as `NpcTalkReq` with the client's entity id and are 060's.
- Talk hooks: this plan supplies `npc_at(world, entity_id) -> Option<(Entity, NpcId)>` and the
  `Npc` component; the talk flow, `NpcTalkReq` and quest conditions are 060's.
- NPCs never die; removing an NPC is 046's `RemoveMode::Silent`.
- M2 build: `Npc { npc_id, block_id }` (the block from the group), `NpcSpawn`, `spawn_npc`
  (`Visibility::Range(Normal)`, `AuthorityRule::Viewer`) and `SceneNpcInfo { npc_id, block_id }`.
  `parent_quest_id` stays 0 (no M2 group names a parent quest), so `scope.rs` and `npc_at` wait
  for M5 and 060; `room_id` is the NPC's room in a room scene, its script `room` (046).

### Errors

Spawning errors are 048's `SpawnError` (`UnknownMonster`, `UnknownNpc`). The handlers here drop
bad client input with a throttled `warn!` and return nothing; there is no new error type.

## Persistence

Dead and one-off monsters are 046's `world-group/group` records; a monster's HP is not saved (an
unloaded group respawns living monsters at full HP, as official). `MONSTER_PARTS`
(`world-gadget/monsters`, scope Group) keeps official `GroupMonsterBin.dropped_hp_percent`, the
hp drop watermark in hundredths, for each live member monster with one but a pool tide's
(046's `FromMonsterPool`, official `toBin` skips them); the group's load restores
it to the monster its spawn creates and drops the rest with the gadget parts, as official
`initEntity` clears `monster_bin_map_`. A saved living monster outside the main suite comes back
through 046's `persistent_extra` (WLD-148), as official `initEntity` respawns it, before that
clear, so it takes its watermark too.

## Events and intents

Published (mechanism 1), types in this crate:

- `MonsterDied { scene: Entity, entity_id, pos: Vec3, rot: Vec3, killer: Option<Uid>,
  monster_id, group_id, config_id, owners: Vec<Uid>, kind: MonsterKind, drop: Option<DropId>,
  drop_tag: Option<String>, level: u32, kill_drop: Option<DropId> }` (M2 without `drop`, `drop_tag` and
  `level`, which M3 adds with the drop route; `drop_tag` is read at `level` only without `drop`): 032's route (quest `KillMonster`, watcher) and the drop route. 032 assumed
  `{ killer, monster_id, group_id, config_id }`; the added fields carry what the drop route needs.
  This is the kill event 059 calls `KillMonster`; there is no event of that name.
  `pos` is the monster's `BornPos` after a `SubAbyss` death, else where it stood (official
  `buildDropParamForPlayer` drops a `PLAYER_DIE_ABYSS` entity's loot at its `born_pos`).
- `MonsterHpDropped { scene, pos, drop: DropId, owners: Vec<Uid> }`: drop route (M3).
- `MonsterCaptured { uid, monster_id }`: watcher, quest. Not built: no consumer exists yet.
- `BossKilledByHate { monster_id, group_id, uids: Vec<Uid> }`: every monster death except a
  `Disappear` kill, `uids` the engaged players and the killer in the monster's scene (official
  `MonsterBeKilledByHateListEvent` for each, M3, built);
  032 routes it to the codex kill credit (067), the watcher (061) and boss reward qualification.

Consumed: 043's `CreatureDied` and `CreatureDamaged`, 042's `HpRatioChanged`. Quest-scoped
visibility reads 040's `ActiveParentQuests`, which the seam's fact writer fills.

## Packets

- Handled: `MonsterAlertChangeNotify` (`on_notify`, no response).
- Sent by 040 with this plan's data: `SceneEntityAppearNotify` carrying `SceneMonsterInfo` and
  `SceneNpcInfo`, `SceneEntityDisappearNotify` with `VISION_TYPE_DIE` for deaths. The death order
  to a player in one batch: `LifeStateChangeNotify` (042), challenge data or finish (047), the
  monster's disappear, then, in event order, the group trigger effects and the world drop
  appears.
- Capture uses 032's `GadgetInteractReq` handler and its order.
- Sent: `MonsterPointArrayRouteUpdateNotify` to a monster's viewers when a script sets its
  route (`route.rs`).

## Data

Present in animegamedata2 at 7.2:

- `MonsterExcelConfigData` (3,518 rows; `type` counts: ordinary 2,650, partner 459, boss 289,
  env animal 60, fish 60): `MonsterRow { id, type, monster_name, hp_base, attack_base,
  defense_base, prop_grow_curves, equips, affix, kill_drop_id, hp_drops, combat_config_hash,
  describe_id, is_invisible_reset }` (017 M2 fields plus `kill_drop_id`, `hp_drops`, `affix`).
- `MonsterCurveExcelConfigData`, `MonsterAffixExcelConfigData` (1,795), `WorldLevelExcelConfigData`
  (9), `EntityMultiPlayerExcelConfigData` (15), `NpcExcelConfigData` (15,494),
  `CaptureExcelConfigData` (151, partly obfuscated), `EnvAnimalGatherExcelConfigData` (64),
  `EnvAnimalWeightExcelConfigData` (15).
- `BinOutput/Monster` configs through 018's path index (abilities, AI config).
- Overlay (018's tables): `Server/MonsterDropTag` by `dropTag` and `minLevel` (official
  `findMonsterDropConfig`, the same shape as `ChestDrop`; seeded from AstaPS
  `src/main/resources/defaults/data/MonsterDrop.json`, fan-made, whose 46 tags cover every 7.2
  script tag) and `Server/DropTable` for `drop_tag`. Not used: AstaPS-Resource
  `MonsterMapping`, which names configs, not tags. Blocked without
  them: monster drops by tag. `Server/WorldSpawns` (018; seed from Grasscutter's `Spawns.json`
  and `GadgetSpawns.json`, fan-made): read only with `world_spawns` on.
- Overlay `Server/DropSubfield.json` and `Server/EntityDropSubfield.json` (017's
  `SubfieldDrops`): official subfield drops, server-side (079#subfield-drops); seeds are
  AstaPS-Resource `Server/DropSubfieldMapping.json` and `SubfieldMapping.json` (fan-made, no
  `maxCount`).
- Blocked: scene env animal zones beyond the 7.1-era set (see the env animal section); capture
  rows with obfuscated fields.

## Tests

Unit tests:

- `monster/mod.rs`: `a_group_monster_spawns_with_its_script_pose_and_affixes`,
  `an_unknown_monster_id_fails_to_spawn`, `scene_monster_info_lists_weapon_entity_ids`,
  `a_spawned_group_monster_raises_any_monster_live`,
  `a_script_spawn_raises_any_monster_live_from_script`, `a_script_vision_level_wins_over_the_row`,
  `a_silent_removal_takes_the_weapons_and_raises_no_die`, `monster_kinds_take_the_official_codes`,
  `summons_living_by_their_owner_leave_the_scene_with_it`,
  `affixes_merge_into_a_sorted_set_without_padding`.
- `route.rs` (built): `a_monster_route_is_held_and_sent_with_its_speed_level_and_arrive_range`,
  `a_one_way_route_reaches_at_its_end_and_at_reach_event_points`,
  `a_reciprocate_route_mirrors_its_reach_flags_and_a_loop_has_no_end`,
  `turn_mode_puts_every_point_at_the_monster`, `every_call_replaces_the_route_and_sends_it_again`,
  `an_unknown_point_array_or_point_changes_nothing`, `a_gadget_is_not_a_monster`,
  `the_route_rides_in_the_monster_info_and_the_ai_info`.
- `level.rs` (built): `a_group_monster_spawns_at_the_world_level_adjusted_level`,
  `world_level_zero_keeps_the_script_level`,
  `a_group_ignoring_the_world_level_keeps_the_script_level`; with 050:
  `a_scene_level_override_wins_over_the_policy`.
- `affix.rs` (with 044's `affix_abilities`): `an_unknown_affix_id_is_skipped`.
- `alert.rs` (built): `the_first_alert_raises_monster_battle_once`,
  `an_alert_from_a_client_without_authority_is_ignored`,
  `a_player_is_in_alert_while_a_monster_is_alert_to_one_of_its_avatars`,
  `an_alert_end_for_any_avatar_of_the_player_ends_its_alert`,
  `leaving_the_scene_ends_the_players_alert`,
  `entering_the_same_scene_again_ends_the_players_alert`,
  `a_despawned_monster_ends_the_players_alert`,
  `engaged_players_include_the_owners_of_alerted_avatars`; `hate.rs` (built):
  `a_player_who_only_hurt_the_monster_is_not_engaged`,
  `engaged_players_leave_out_an_alerted_player_outside_the_monsters_scene`,
  `engaged_players_include_a_player_this_monster_killed_last`.
- `death.rs` (M2, built): `a_killed_monster_raises_die_before_leave_scene_then_any_monster_die`,
  `a_killed_monster_disappears_with_its_weapons_as_a_death`,
  `a_killed_monster_is_recorded_dead_and_the_kill_event_names_its_owners`,
  `the_killer_owns_the_kill_and_rides_on_any_monster_die`,
  `kill_if_alive_kills_a_group_monster_through_the_pipeline`,
  `a_second_kill_of_the_same_monster_does_nothing`.
- `death.rs` (M3): built `drop_owners_fall_back_to_the_killer_then_the_world_owner`,
  `summons_living_by_their_owner_die_with_it`,
  `every_non_disappear_death_emits_boss_killed_by_hate_with_the_engaged_players`,
  `a_disappear_kill_emits_no_boss_killed_by_hate_but_still_drops`,
  `both_death_events_carry_the_die_reason`, `a_script_kill_takes_a_monster_with_hp_to_zero_first`;
  open `a_fall_death_is_not_natural`.
- `level.rs` (M6, built): `a_player_count_change_rescales_monsters_in_the_scene`,
  `a_player_count_change_leaves_dungeon_monsters_alone`,
  `a_player_leaving_rescales_monsters_back`, `a_dying_monster_is_not_rescaled`.
- `world_spawns.rs`: `a_block_without_a_script_loads_its_overlay_spawns_when_enabled`,
  `the_overlay_is_ignored_when_disabled_or_when_the_block_has_a_script`,
  `an_overlay_group_takes_the_refresh_id_of_its_row`,
  `find_or_load_loads_an_overlay_group_out_of_range`.
- `hp_drop.rs` (built): `each_hp_threshold_drops_once`,
  `specific_monster_hp_change_fires_on_each_ten_percent_band`,
  `hits_batched_in_one_notify_each_raise_their_own_hp_change`,
  `the_percent_matches_official_cur_times_100_over_max`; `persist.rs` (built):
  `the_hp_drop_watermark_survives_a_reload`, `a_pool_monster_is_not_saved`.
- `env_animal.rs`: `catching_an_env_animal_plans_its_gather_items`,
  `catching_an_env_animal_removes_it_with_a_pickup_and_records_no_kill`,
  `a_caught_env_animal_stays_gone_through_a_reload_until_a_refresh`,
  `a_monster_that_is_not_an_env_animal_refuses_with_fail`,
  `an_env_animal_without_a_monster_gather_row_refuses_with_fail`,
  `an_env_animal_beyond_the_reject_distance_answers_distance_long`.
- `equip_parts.rs`: `an_unknown_equip_part_does_nothing`.
- `npc/scope.rs`, if 059's quest NPCs take `Visibility::Quest`:
  `a_quest_npc_spawns_with_quest_visibility`.
- `equip_parts.rs`: `drop_equip_parts_takes_the_named_parts_out_of_the_monster_info`,
  `drop_all_equip_parts_empties_the_monster_weapons`, `throw_equip_part_takes_that_part_out`,
  `an_unknown_part_or_a_non_monster_target_changes_nothing`,
  `create_gadget_to_equip_part_adds_a_weapon_and_tells_the_viewers`,
  `create_gadget_to_equip_part_on_a_held_part_adds_nothing`,
  `a_created_equip_weapon_keeps_an_authority_after_the_monsters_holder_leaves`.

In-game checks live in `docs/CATALOGUE.md` (5, the WLD monster and NPC features) under the
feature each proves:

- `monster/mod.rs`: WLD-298, WLD-372; the world level, WLD-301.
- `monster/death.rs`: WLD-311, WLD-313; a co-op partner's drops, WLD-309.
- `monster/level.rs`: WLD-303.
- `world_spawns.rs`: WLD-324.
- Affixes (044's `grant.rs`): WLD-373.
- `monster/env_animal.rs`: WLD-285.
- Group NPCs: WLD-322, WLD-323 (quest NPCs seen by everyone, as decided; no `npc/scope.rs`).

## References

- hk4e-sources: `gameserver/src/monster/monster.cpp` (`init`, `initWithParam`,
  `refreshByWorldLevel`,
  `refreshMpProp`, `onDie`, `dropDie`, `dropChangeHp`, `onMonsterAlertChange`,
  `getEngagedPlayerOnScene`, `recordHurtByPlayerAttack`, `toClient`, `addWeaponGadget`),
  `gameserver/src/monster/monster_env_animal_comp.cpp`, `gameserver/src/npc/npc.cpp`,
  `gameserver/src/scene/scene_env_animal_comp.cpp`, `gameserver/src/scene/player_world.cpp`
  (`PlayerWorld::getAdjustedLevel`), `gameserver/src/group/group.cpp` (`getAdjustedLevel`,
  `createMonster`, `createNpc`), `gameserver/src/entity/entity_mgr.cpp` (`createMonster`,
  `createNpc`, `MonsterParam::fromConfig`).
- hk4e-sources (co-op rescale): `gameserver/src/scene/player_world.cpp`
  (`PlayerWorld::onPlayerCountChange`), `gameserver/src/scene/player_world_scene.cpp`
  (`refreshMonsterMpProp`).
- Grasscutter: `src/main/resources/defaults/data/Spawns.json`, `GadgetSpawns.json`,
  `src/main/java/emu/grasscutter/game/world/SpawnDataEntry.java`,
  `src/main/java/emu/grasscutter/game/entity/EntityMonster.java`,
  `game/entity/EntityNPC.java`, `game/world/WorldDataSystem.java` (`getMonsterLevel`).
- AstaPS: `src/main/java/emu/grasscutter/game/entity/EntityMonster.java`,
  `server/packet/recv/HandlerMonsterAlertChangeNotify.java`.
- AstaPS-Resource: `Server/MonsterMapping.json`, `Server/DropTableExcelConfigData.json`.
- animegamedata2: `ExcelBinOutput/MonsterExcelConfigData.json`, `MonsterAffixExcelConfigData.json`,
  `WorldLevelExcelConfigData.json`, `EntityMultiPlayerExcelConfigData.json`,
  `NpcExcelConfigData.json`, `CaptureExcelConfigData.json`, `EnvAnimalGatherExcelConfigData.json`.
- Starlight-Protocol: `Starlight.Protocol.Base/define.proto` (`SceneMonsterInfo`, `SceneNpcInfo`,
  `MonsterBornType`), `cmd_fight.proto` (`MonsterAlertChangeNotify`).

## Tasks

- [x] 017 rows: `MonsterRow` additions, `MonsterAffixRow`, `NpcRow`, `WorldLevelRow`,
  `EntityMultiPlayerRow` (first built as `MonsterMultiPlayerRow`; see 042's 12-01 entry), with
  parse tests.
- [x] `affix_list` (in `monster/mod.rs`): pure test, then the function.
- [x] `monster/affix.rs` `affix_abilities` (044). Built in 044 instead:
  `crates/open-shen-world-ability/src/grant.rs` `init_monster_abilities` adds the affix abilities,
  so there is no `affix.rs`.
- [x] `level.rs`: the world level adjusted group spawn level through 042's formula.
- [x] `level.rs`: 050's scene revise level, `SceneReviseLevel`, in place of `SpawnLevelOverride`
  and `LevelPolicy`.
- [x] `level.rs`: the cap at the highest monster curve level and the revise level on client
  gadgets with `levelOption` 1.
- [x] `monster/mod.rs`: spawn and scene info tests, then the builder registered with 048's.
- [x] `npc/mod.rs`: group NPC spawn.
- [x] `npc/scope.rs` (M5) dropped, decided (human, 11-26-2026; WLD-323): quest NPCs are visible
  to everyone, as official groups. Official `Group::createNpc` leaves a pattern group's NPCs at
  parent quest 0, and 059's quest-created NPCs follow the same rule, so nothing scopes them.
- [x] `alert.rs`: handler tests, then `MonsterAlertChangeNotify` and the hate list.
- [x] `alert.rs`: handler tests, then `MonsterAlertChangeNotify`.
- [x] Official's second alert path, `EntityAiSyncNotify.local_avatar_alerted_monster_list`, in
  043's forwarder (world-combat), and the killed-by-this-monster player in `engaged_players`.
- [x] Official ignores alerts on both paths for a monster whose AI config is missing or friendly
  (`isLogIgnored`): 044's `ConfigEntity` (resources `binout/entity.rs`) reads
  `aibeta.friendliness`, then `alert.rs` skips such a monster; the test harness monsters need
  configs first.
- [x] `death.rs` M2: order tests, then the pipeline without drops.
- [x] `death.rs` M3: drops, engaged player owners, `BossKilledByHate`, summons, challenge input and
  what a `Disappear` kill-self skips, copied from `Monster::onDie`, and step 4's controller
  `OnDie` (`MonsterDieHooks`, 053's call).
- [x] Ore subfields (`subfield.rs`, 017's `SubfieldDrops`, the controller `OnDie` and
  `ScriptLib.DropSubfield`).
- [ ] Subfields: the per-player daily count, blocked on server data (079 "Subfield drops": the
  `dailyMaxCount` column and the const slot). The guest ban is the box below.
- [x] The co-op guest drop ban (`guest_ban.rs`, WLD-408).
- [x] The official activity drop on death (`activityDropOnMonsterDie`, WLD-425; rows wait on
  079#activity-schedules-and-conditions).
- [x] Guest ban bit 8 on the activity drop.
- [x] `world_spawns.rs` with 046's `GroupOrigin::Overlay`.
- [x] The game builds `overlay_groups` and inserts `OverlayGroups` only with the switch on.
- [x] `WorldSpawnRow` and `Area::WorldSpawns` in 017 under its rule; tests first.
- [x] `Area::WorldSpawns` asked for only with the switch on (the game's area list).
- [x] An overlay entry's optional `refreshId` becomes its group's `refresh_id`.
- [x] M6: rescale on player count change through 042's `refresh_mp_props`.
- [x] `hp_drop.rs` (M3), with `SPECIFIC_MONSTER_HP_CHANGE` and the saved watermark.
- [x] Exact `SPECIFIC_MONSTER_HP_CHANGE` percent at a band edge, once world-combat's
  `HpRatioChanged` carries cur and max HP.
- [x] `env_animal.rs`: tests, then the catch through 048's `plan` and 032's seam.
- [x] `route.rs`: tests, then `set_monster_route`, the route in both info fields and 053's
  `SetPlatformPointArray` on a monster.
- [x] 046: `PLATFORM_ARRIVAL` from `ClientScriptEventNotify` on a monster with a route.
- [x] M8: the scene env animal spawner (`SceneEnvAnimalComp`) on the pack's 7.1-era zones.
- [x] Scene env animals: the switch behind 053's `SwitchSceneEnvAnimal`.
- [x] Scene env animals: `onWeatherChange`, the fireworm blink and the zone counts' save.
- [x] `equip_parts.rs` (S2 of 045): the three executors with their test.
- [x] Monster and equip part weapons get their props and HP at spawn (048's weapon props task).
- [x] Weapons follow their monster's authority: `spawn_monster`'s weapons start on the monster's
  peer as created ones do, and every weapon moves with the monster (official
  `Monster::onAuthorityChangedToPeerID`). Today a spawned weapon is held by the host.
- [x] Tell 059 that the kill event is `MonsterDied`. Done: `docs/agents/059_QUEST_HANDLERS.md` names
  049's `MonsterDied`.
- [x] 046's `SpawnSource::ScriptMonster`: script spawns raise `ANY_MONSTER_LIVE` with `param2`
  1 (tides too) and carry their born type; test first.
- [x] 018's environment zones and the `CreateMonsterFaceAvatar` placement, once the
  `zoneBitType` question is answered.
- [x] Monster and NPC entries in `crates/open-shen-world-gadget/INDEX.md` with the in-game items;
  full gate.
- [x] Monster spawn: insert 045's `EntityTags` from the config's `entityTags.initTags`, without
  a notify, as official `Monster` init's `changeTag(.., false)`; 044's `ConfigEntity` reads the
  field.
- [x] Monster spawn: insert 039's `AuthorityPrefs` from the config's `common` authority flags, as
  official `Monster` init.

## Open questions

- Answered (human, `053#face-avatar-zonebit`, "recover via client, then bind"):
  `CreateMonsterFaceAvatar`'s `zoneBitType` is the OR of the zone's `eventTypeList`. The 7.2
  client's zone event enum holds 1, 2, 4 and 8 for the four names, and its zone config keeps the
  list with no bit field of its own, so the OR is the only reading that tests a single bit.
1. Answered (human, 11-20-2026): verify field 9 against the 7.2 client.
   `SceneEntityAiInfo.monster_route = 9` rests on AstaPS alone: its 7.2 tree types field 9
   `MonsterRoute` but lacks the client's fields 11 and 12, and the 7.2 `SceneMonsterInfo` has no
   route field.
2. Answered (human, 2026-11-19): `PLATFORM_ARRIVAL` for a routed monster is a hook world-gadget
   installs into world-group's handler (`MemberBuilders::arrival_point`), see Progress.
3. Answered (human, 11-21-2026): the seeded `Server/EntityDropSubfield.json` rows keep each row's
   count of subfield names as `maxCount` (see Progress) until 079#subfield-drops lands. The
   fan-made seeds have none, the loader requires it, and official 0 means the entity never drops.
4. What makes the 7.2 client give monster 20020101 of group 133001112 its named top bar? Every
   `SceneMonsterInfo` field the 7.2 class carries already matches official 3.4 (see Progress), so
   the switch is client logic: the HUD bar's trigger and the source of its name and title text.
   Needs the 7.2 client.
5. Does official `getKillDropSightRange` read `CONST_VALUE_KILL_DROP_EXP_CONFIG` (63, 100 in 3.4
   and 7.2)? It is the only const row naming a kill drop, but the 3.4 decompile lacks the loader
   that binds it (079#drop-landing-and-spread-constants). A yes builds the surround drops at 100.

## Progress

- [11-17-2026] (22:14:11) 017 review knock-on: `WorldSpawnRow` and its own area,
  `Area::WorldSpawns`, are this plan's to add under 017's rule (017 and 046 now name 049).
- [11-18-2026] (19:27:56) M2 build: 017's monster, npc and world level rows; `monster/mod.rs` (spawn, weapons,
  builder with `ANY_MONSTER_LIVE`, `SceneMonsterInfo` with the AI opened), `monster/death.rs`
  (`kill_monster`, `MonsterDied`) and `npc/mod.rs`; `MemberBuilders::alive` answers for monsters
  only; the game fills `MemberLevels.monsters`. Design corrections from official 3.4: the affix
  list is a sorted set, and `MONSTER_DIE_BEFORE_LEAVE_SCENE` carries the killer uid and monster
  type. Not built: `level.rs` (042, 050), `alert.rs` (hate list and alert, M3), quest-scoped NPCs
  (M5) and the `WorldSpawns` overlay, this plan's own unbuilt work, which spans resources, the
  facade config and world-group (`GroupOrigin::Overlay` and the mesh input, per 046).
  Monsters appear with no fight props until 042, so the client may show them without HP.
- [11-18-2026] (19:47:04) Review fixes: `ANY_MONSTER_DIE` and `ANY_MONSTER_LIVE` carry the monster
  type in `param4` and only `ANY_MONSTER_DIE` carries the killer uid, as official; a suite refresh
  that removes only monsters still drops the saved gadget parts; 046's mesh fill takes a monster's
  script `vision_level` first. The `WorldSpawns` overlay is still unbuilt and waits on a scoping
  decision.
- [11-18-2026] (19:54:43) Review fix: 046's Tasks list ticks the `MonsterRow.vision_level` and
  script `vision_level` fill items, both built, and drops its stale merge waits.
- [11-18-2026] (21:40:00) In-game fix (human, 7.2 client): catching a lizard answered "This entity
  has timed out and disappeared" (`ENTITY_NOT_EXIST`). Built `monster/env_animal.rs` from
  official 3.4 `MonsterEnvAnimalComp`, which replaces the capture design: items from 017's
  `EnvAnimalGatherRow` (not `CaptureExcelConfigData`), the strict check under
  `MONSTER_ENV_ANIMAL`, no capture conditions, `VISION_PICKUP` (not `VISION_REMOVE`), no group
  event and no dead record, so the animal is back when its group loads again. Any other monster
  answers `FAIL`, official's -1. `MonsterCaptured` and official's player events are not built.
- [11-18-2026] (22:30:00) Review fix: a caught env animal goes into `GroupRecords::dead` (official
  `Group::delEntity` records it), so it stays gone through reloads until its group refreshes;
  catching gadget env animals is listed as not built; the test list matches the file.
- [11-18-2026] (22:03:19) Plan fix: the caught env animal's dead record covers any script member,
  not only init-suite ones as official; plan 046 now names `capture` as its one recording removal.
- [11-18-2026] (23:53:45) M2 sweep: v72 now maps `MonsterAlertChangeNotify` (plan 009), so the
  7.2 client's alert notify decodes; `alert.rs`, its handler and the hate list stay M3 and are not
  built. The long death animation check is on `death.rs` in the world-gadget index.
- [11-19-2026] (00:07:27) Gadget env animals built in 048's `env_animal.rs`; `capture` now records
  through the shared `gadget::record_left`. The monster timed disappear is not built: official
  `MonsterEnvAnimalComp::checkAndDisappearOnTime` has one caller, `SceneEnvAnimalComp`, for the
  scene-spawned animals only (blocked on data), so group monster env animals never time out.
- [11-18-2026] (23:39:04) `force_alert` in `monster/mod.rs` for 053's `SetMonsterBattleByGroup`:
  sends `MonsterForceAlertNotify { monster_entity_id }` to the group's viewers, as official
  `Group::notifyAllPlayer`.
- [11-19-2026] (00:05:27) Scope (human-accepted): the `WorldSpawns` overlay is out of M2 and is its
  own task, spanning 017's `WorldSpawnRow` and `Area::WorldSpawns`, 022's `[game.world]
  world_spawns` switch and 046's `GroupOrigin::Overlay`; its design and tasks above stay as written.
- [11-19-2026] (01:36:40) "Catalogue wins" (human, 2026-11-19): 002's M2 slice for this plan now
  includes a born type input on world-gadget's group monster builder and monster routes (official
  `Monster::setupMonsterRoute`), for 053's `CreateMonsterByConfigIdByPosByBornType` and
  `SetPlatformPointArray` on a monster. Neither is designed here yet.
- [11-19-2026] (00:33:28) Human answers on the env animals: the scene env animal spawner is M8,
  with the leaves, and its missing data is written up in
  `docs/wiki/missing-resources/scene-env-animals.md`. Finding: the pack is not empty here, its
  7.1-era `scene<N>_environment.json` files carry `ZONE_ANIMAL` zones for scenes 3, 4 and 9
  (scene 3 areas up to 24), every `envType` with a 7.2 weight row; the later 7.2 areas have none.
  048's butterfly catch check runs through 034's console `spawn gadget <id>`; its other checks
  need a script spawn away from the avatar.
- [11-19-2026] (02:12:00) From 042 on `fix/world-combat-login-props`: `monster/level.rs` built
  with `group_spawn_level`, official `Group::getAdjustedLevel`, called by the group builder, so a
  group monster spawns at the world owner's world level adjusted level; tests
  `a_group_monster_spawns_at_the_world_level_adjusted_level`,
  `world_level_zero_keeps_the_script_level`,
  `a_group_ignoring_the_world_level_keeps_the_script_level`. Not built: 050's override and policy,
  the group and scene revise levels, the activity world level limit, an unadjusted explicit
  `CreateMonster` level and the relevel on a world level change; monsters still send no
  `PROP_LEVEL`. In-game check recorded unticked on `monster/level.rs` in the world-gadget index;
  not run.
- [11-19-2026] (02:29:11) Review fix on `fix/world-combat-login-props`: a group in a dungeon scene keeps the
  script level (`a_dungeon_group_monster_keeps_the_script_level`, seen failing first), as
  official `DungeonScene::getGroupInitWorldLevel` for a dungeon without `isDynamicLevel`; the
  level in-game check now compares a world level 0 account with one at 2 or higher.
- [11-19-2026] (02:41:10) Second review fix on `fix/world-combat-login-props`: the
  `group_spawn_level` summary names the dungeon exemption, and 050's progress now carries the
  dynamic-level dungeon case (`isDynamicLevel`, adjusted by the created world level).
- [11-19-2026] (02:47:38) 043 knock-on: `DieReason` is not built. `CreatureDied.reason` is 042's
  `HpReason`, so step 6's `DeathCause::Unnatural` is `HpReason::SubFall` or `HpReason::SubDrawn`.
- [11-19-2026] (03:05:11) Born type and `is_from_script` (`feat/world-gadget-gear-state-time`): official sets
  `is_from_script` in `CreateMonster`, `CreateMonsterWithGlobalValue`,
  `CreateMonsterByConfigIdByPosByBornType`, `CreateMonsterFaceAvatar` and the tides; 046's new
  `SpawnSource::ScriptMonster` carries it with the born type, and the builder puts it in
  `ANY_MONSTER_LIVE.param2` and the born type (NONE keeps `DEFAULT`) in `SceneMonsterInfo`. Test
  seen failing first. `CreateMonsterFaceAvatar` designed above, not built: the pack's
  environment zones lack `zoneBitType` (Open questions).
- [11-19-2026] (02:47:00) Human answer: group-placed monster env animals keep official 3.4, with
  no `checkAndDisappearOnTime` timeout; the sweep gap is closed with nothing to build.
- [11-19-2026] (04:21:35) Design for `hp_drop.rs` (branch `feat/world-combat-energy-particles`),
  official 3.4 `Monster::dropChangeHp`: `DroppedHpPercent(f32)` on the monster, absent means 100
  (official `dropped_hp_percent_`, a watermark, not one bit per drop). On `HpRatioChanged` with
  `hp = ratio * 100 < dropped`, the excel `hp_drops` from the highest percent down fire while
  `hp <= percent`, each only below the watermark, which moves to the lowest fired percent.
  `crossed(drops, dropped, hp) -> (Vec<DropId>, f32)` is the pure part; test
  `each_hp_threshold_drops_once`. Each fired drop emits `MonsterHpDropped { scene, entity_id, pos,
  rot, born, monster_id, drop, owners }`; owners as `MonsterDied`'s with no killer (official's
  `KillDropSightRange` is not recovered), placed by 048's `drop_origin` but always born
  `MONSTER_HIT`, since official drops in `onChangeHp` before the death. The seam rolls each drop once per owner under
  `MONSTER_CHANGE_HP` through the same path as `MonsterDied`. Not built: the watermark in saves
  (official `GroupMonsterBin.dropped_hp_percent`), the ban flags, and the
  `SPECIFIC_MONSTER_HP_CHANGE` group event (official raises it on a change of ten-percent band
  with the old and new percent, which needs the old HP the event does not carry).
- [11-19-2026] (04:40:00) Monster routes built on `feat/world-gadget-monster-routes`: `route.rs`
  (`MonsterRoute`, `set_monster_route`, official `Monster::setupMonsterRoute`), 048's
  `PointArraySetup` with `speed_level` and `arrive_range`, `GadgetError::NotAMonster`, and the
  route in both info fields. Protocol: base gains `SceneEntityAiInfo.monster_route` (9) under
  009's base gap rule, and v72 maps it to 9 from AstaPS (the 7.2 `SceneMonsterInfo` has no route
  field); not read from the 7.2 client itself. In-game check recorded unticked on `route.rs`; not
  run. Not built: `PLATFORM_ARRIVAL` from a monster (046, Tasks) and tide monster routes.
- [11-19-2026] (05:04:39) Review fixes: `MonsterRoute.point_ids` holds one point id per route point
  (a `Reciprocate` route's way back included) for `PLATFORM_ARRIVAL`'s route index; the reciprocate
  test mirrors a reach event point; 053's `speed_level` and `arrive_range` keep their default on a
  wrong type, as official; the two decisions this build raised are under Open questions.
- [11-19-2026] (05:18:50) From `fix/m2-resweep2-gaps`: a caught env animal sends
  `LifeStateChangeNotify` dead before it leaves; `SceneMonsterInfo` sends the script's
  `ai_config_id` (7.2 sets it only in the monster pool) and `level_route_id` 0, which nothing in
  official 3.4 sets. Tests seen failing first; in-game checks on the index, not run.
- [11-19-2026] (04:44:35) Drop tags on `feat/world-combat-gadget-hp-drop-tags`: `Monster` keeps the
  script `drop_tag`; `MonsterDied` carries it with the monster's level. The seam resolves `drop_id`
  once, else the tag's `Server/MonsterDropTag` row at that level with its `dropCount`, as official
  `findDropIdCountByFallbackDropIdOrDropTag`, then the excel `kill_drop_id` on top. The poly-drop
  overload (`getCurrentMonsterDropTag` through `MonsterRelationship`) is not built. Each owner's
  roll now takes `check_loose` first. Pack overlay seeded with 1,150 rows over 46 tags.
- [11-19-2026] (09:53:23) Design for `feat/world-gadget-monster-alert-death`, copied from official
  3.4 `Monster::onDie`, `onMonsterAlertChange`, `getEngagedPlayerOnScene` and `onChangeHp`:
  - `alert.rs`: `MonsterAlert(BTreeSet<Entity>)`, the alerted avatars. `on_alert_change` handles
    `MonsterAlertChangeNotify`: the avatar is looked up in the sender's scene, each listed monster
    must be a `Monster` whose `Authority` is the sender's peer (official `isAuthorityOf`), and
    `is_alert` adds or removes the avatar. An add to an empty set raises `MONSTER_BATTLE
    { param1: config_id, param4: monster type code, source_eid }` to the group, again after the
    set emptied. `engaged_players` adds the owners of the alerted avatars to the hate list, both
    only while in the monster's scene. Official keys this set by player uid and fills it from
    `EntityAiSyncNotify.local_avatar_alerted_monster_list` too; that path is world-combat's
    forwarder and stays unbuilt here.
  - `death.rs`: `BossKilledByHate { monster_id, group_id, uids }` after `MonsterDied`, `uids` the
    engaged players plus the killer while in the scene, for every death but a `Disappear`
    kill-self. Official skips only this step on `Disappear`: drops (`dropDie`), summons and the
    group events still run. Both death events carry `param3`, the `HpReason` code; `kill_monster`
    (a group kill, official `killSuiteEntity`) passes `SubScript`. Step 5: `Summoned { summoner,
    alive_by_owner }` on a summoned monster; the death kills each living one alive by its owner
    through world-combat's `kill` with `SubSummon`. Nothing writes `Summoned` until 045's summon
    action.
  - `hp_drop.rs`: `SPECIFIC_MONSTER_HP_CHANGE { source_name: config_id, param1: config_id,
    param2: old percent, param3: new percent, param4: monster type code, source_eid }` to the
    group when the whole percent's tens digit changes; old `(int)(old_hp * 100 / max_hp)` and
    new `(int)(cur_hp * 100 / max_hp)` from the event, skipped when `max_hp` is zero.
  - `persist.rs`: `MONSTER_PARTS` (`world-gadget/monsters`) saves each live member's
    `DroppedHpPercent` in hundredths, as official `GroupMonsterBin.dropped_hp_percent`; the group's
    initial spawn restores it and the leftovers go with the gadget parts.
  - Tests: `the_first_alert_raises_monster_battle_once`,
    `an_alert_from_a_client_without_authority_is_ignored`,
    `engaged_players_include_the_owners_of_alerted_avatars`,
    `every_non_disappear_death_emits_boss_killed_by_hate_with_the_engaged_players`,
    `a_disappear_kill_emits_no_boss_killed_by_hate_but_still_drops`,
    `both_death_events_carry_the_die_reason`, `summons_living_by_their_owner_die_with_it`,
    `drop_owners_fall_back_to_the_killer_then_the_world_owner`,
    `specific_monster_hp_change_fires_on_each_ten_percent_band`,
    `the_hp_drop_watermark_survives_a_reload`. In-game: an alerted co-op guest who never hits
    gets the drop credit; the camp's `MONSTER_BATTLE` trigger fires.
- [11-19-2026] (10:00:03) Built the design above on `feat/world-gadget-monster-alert-death`. Each
  new test was seen failing first except `drop_owners_fall_back_to_the_killer_then_the_world_owner`,
  which pins fallbacks the M2 build already had. In-game checks on `alert.rs`, `hp_drop.rs` in the
  world-gadget index, unticked and not run. Not built, outside this crate: `CreatureDied` lacks the
  `KillSelf` action's `banDrop`, so a kill-self that bans its drops still drops.
- [11-19-2026] (10:28:52) Review fixes on `feat/world-gadget-monster-alert-death`: the
  `SPECIFIC_MONSTER_HP_CHANGE` percent comes from each change's own ratio, so a hit batch raises
  one event per change; `kill_monster` goes through world-combat's `kill` (`SubScript`) for a
  monster with HP, as official `killSuiteEntity`; living summons alive by a monster leave the scene
  with it (official `onBeforeLeaveScene`). The `isLogIgnored` alert gate and `RoundMonsterDieEvent`
  are recorded as not built. New tests seen failing first; in-game checks unticked, not run.
- [11-19-2026] (10:40:08) Second review fixes on `feat/world-gadget-monster-alert-death`: a
  script kill through HP records a one-off dead at the kill and the deferred pipeline passes
  `DeathKind::Removed` for a refilled slot, as the gadget path; the HP change percent is worded as
  near official with the exact form a task. New tests seen failing first; no new in-game checks.
- [11-19-2026] (12:05:30) 042 knock-on on `fix/world-combat-small-gaps`: `alert.rs` fills
  world-combat's `StaminaHooks::in_monster_alert` with `player_in_alert` (a monster in the
  player's scene has one of its avatars in `MonsterAlert`), and `gadget.rs` fills
  `KillHooks::gadget_type` for 043's `SubEnvir`. Test
  `a_player_is_in_alert_while_a_monster_of_its_scene_is_alert_to_its_avatar`.
- [11-19-2026] (12:23:24) Review fix on `fix/world-combat-small-gaps`: `player_in_alert` reads
  the new per-player `AlertMonsters` (official `alert_monster_set_`) instead of the monsters' sets,
  cleared on `LeftScene` and by `MonsterAlert`'s `on_discard` hook; the Alert section says how.
  The old scene-filtered test is replaced by the four in the `alert.rs` Tests line, seen failing
  on `todo!()` stubs first.
- [11-19-2026] (13:10:00) Review fix on `fix/world-combat-small-gaps`: a `SceneInitFinished`
  also clears `AlertMonsters` (official `disappearInCurScene` on a same-scene entry), test
  `entering_the_same_scene_again_ends_the_players_alert` seen failing on a `todo!()` stub first.
- [11-19-2026] (16:22:15) On `feat/world-group-daily-revise`: `group_spawn_level` adds the group's
  `GroupRecords::revise_level` to the base level before the world level adjustment, and to the
  base a skipping group or dungeon keeps, as official `Group::getFinalReviseLevel` and the create
  paths feeding `getAdjustedLevel`; gadgets take the same level. 046 fills the record from a
  daily task registration (060's `findGroupReviseLevel`) or `RefreshGroup`'s
  `refresh_level_revise`. Tests `the_group_revise_level_is_added_before_the_world_level_adjusts_it`
  and `a_group_ignoring_the_world_level_still_takes_its_revise_level`, seen failing on a
  `todo!()` stub first. In-game check recorded unticked on `monster/level.rs` (commission 10106 at
  adventure rank 12 to 15); not run.
- [11-19-2026] (18:10:00) M6 on `feat/world-gadget-mp-rescale`: `level::rescale_monsters`
  rescales the group monsters of big world scenes through 042's `refresh_mp_props` at
  `mp_scale`, `PlayerIndex`'s count clamped to 1..=4 that `spawn_monster` now reads too; the game
  seam's `routes.rs` calls it on 033's `PlayerJoinedWorld` and `PlayerLeftWorld` when world-gadget
  is registered. Corrections from official 3.4 `PlayerWorld::onPlayerCountChange`: only
  `SCENE_WORLD` scenes and only group members rescale, so dungeon and non-group monsters keep their
  spawn scale. Official's per-group skip when the count is unchanged (`init_param_.mp_players`) is
  not kept: each event follows a real join or leave. Tests
  `a_player_count_change_rescales_monsters_in_the_scene` and
  `a_player_count_change_leaves_dungeon_monsters_alone`, seen failing on a `todo!()` stub first.
  In-game check on `monster/level.rs` (a guest joins, the HP bar shows the rescaled maximum)
  recorded unticked; not run.
- [11-19-2026] (19:56:00) Review fixes on `feat/world-gadget-mp-rescale`: `rescale_monsters`
  skips a monster whose `Life` is not `Alive`, so one killed but not yet through the death
  pipeline no longer comes back at 1 HP; tests `a_dying_monster_is_not_rescaled` (seen failing
  first) and `a_player_leaving_rescales_monsters_back` (the leave path, passes on the built code).
  The co-op paragraph names one count, `mp_scale`'s, for spawn and rescale. Plans 032 and 042 got
  Progress lines for their in-place edits, 033 one for the extra subscriber.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#scene-environment-zones`, `079#gadget-and-monster-controllers`, `079#monster-drop-tags`,
  `079#drop-landing-and-spread-constants`.
- [11-20-2026] (00:49:48) Open question 2 answered by the human ("hook from world-gadget into
  world-group's handler"): `monster::route::arrival_point` is 046's
  `MemberBuilders::arrival_point`, a point with a reach event at the client's index only. Test
  `an_arrival_names_the_array_and_point_of_a_reach_event_index_only`, seen failing on a `todo!()`
  stub. In-game check recorded unticked on `monster/route.rs`; not run.
- [11-20-2026] (02:03:32) Review fix: `MONSTER_PARTS` leaves out a pool tide's monster (046's
  `FromMonsterPool`), as official `Group::toBin` skips a monster with a pool id. Test
  `a_pool_monster_is_not_saved`, seen failing before the fix.
- [11-20-2026] (05:46:36) 059's quest entity requests: `Npc` and `NpcSpawn` carry
  `parent_quest: MainQuestId` (0 for group NPCs), and `SceneNpcInfo` sends it as
  `parent_quest_id`, with `room_id` read from the room sight's placement.
- [11-20-2026] (06:45:52) Official gate adopted on `fix/world-group-dead-record-gate`: the dead
  record of a kill, of `capture` and of 048's `record_left` now goes through world-group's
  `record_deleted` (official `addDeletedEntityRecord` with `isInitConfigId`), so only a member of
  the group's current suite stays dead. This replaces the 11-18-2026 (22:03:19) "any script
  member" choice and the matching text under Apply; a caught env animal outside the current suite
  is back when its group loads again.
- [11-20-2026] (11:47:15) Step 6's `DeathCause` dropped: 047 traced `UnnaturalCount` to an
  official condition no challenge type composes, so the death carries no cause for challenges.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `SceneEntityAiInfo.monster_route` at 9 is confirmed: the field's type is the client's
  monster route class, and `MonsterPointArrayRouteUpdateNotify` carries the same field.
- [11-20-2026] (12:17:05) Design for ore subfields, branch `feat/world-ability-ore-and-phlogiston`
  (human: "ability follow-up task"), official 3.4 `Creature::internalDropSubfield`:
  - Path: a 7.2 ore vein (gadget 70520001, `SceneObj_Gather_Default_Ore`) breaks when its
    `Gather_Ore` shield runs `KillSelf`; official `Gadget::onDie` then runs the controller's
    `OnDie(context, element_type, strike_type)`, and `SubfieldDrop_Ore_Dig` (017's
    `Server/GadgetController.json`) calls `ScriptLib.DropSubfield(context, {subfield_name =
    "Ore_Dig"})`. The ability action `DropSubfield` (official `dropSubfieldHandler`, 35 7.2 sites:
    `ElementBall`, `MoraDrop`, `NodKraiMine` and others) reaches the same function on its target,
    a gadget or a monster only.
  - 017 (`server/subfield.rs`): two optional overlays, server-side (079#subfield-drops), read into
    `DropTables::subfields` (`SubfieldDrops`). `Server/DropSubfield.json`, official
    `DropSubfieldExcelConfig`: `{"id": 101, "maxLevel": 1000, "dropId": 21000400}`;
    `drop_id(id, level)` is the first row of that id by ascending `maxLevel` with the level at or
    below it. `Server/EntityDropSubfield.json`, official `EntityDropSubfieldExcelConfig`:
    `{"entityType": "Gadget", "entityId": 70520001, "maxCount": 1, "subfields": [{"name":
    "Ore_Dig", "dropSubfieldId": 101}]}`; `entity(kind, id)`; an entity listed twice for its kind
    fails the load, as official's `[CONFIG_ERROR]`.
  - World-gadget (`subfield.rs`): `drop_subfield(world, entity, name) -> Result<(),
    SubfieldError>`. No row for the entity's kind and id, its `SubfieldDropCount` at `maxCount`,
    or a name the row lacks refuses. Else the drop id at the entity's `CreatureLevel` (1 without
    one) is emitted as `SubfieldDropped { origin, drop, owners }`, reason `SUBFIELD_DROP` and born
    from 048's `drop_origin`; a level with no row drops nothing but still counts, as official.
    Owners: every player in the entity's scene, gadget or monster (official
    `getDropSurroundPlayers`, whose range is unrecovered, 079#drop-landing-and-spread-constants);
    none in the scene drops and counts nothing, as official's empty `player_vec`. The `DropSubfield`
    executor runs it on a gadget or monster target. `GadgetDieHooks` run in `death.rs` after
    `GadgetDied` and before the dead gadget leaves, as official runs `OnDie` before `VISION_DIE`.
  - Script-world-gadget: a die hook runs the controller's `OnDie` with element and strike type 0
    (no hurt context is kept); `ScriptLib.DropSubfield` on the context gadget, 0 or -1 as
    official. Game seam: `SubfieldDropped` rolled once per owner at that owner's level, as
    `MonsterHpDropped`.
  - Not built: the per-player daily count (official `refreshAndGetSubfieldDropNum`, a saved
    player counter; `daily_max_count` 0 takes a const whose 7.2 row is unconfirmed, likely
    `CONST_VALUE_DROP_SUBFIELD_PARAM`, 9999 in the 7.2.0 client data), the guest ban (`GADGET_GUEST_BAN_SUBFIELD`,
    `MONSTER_GUEST_BAN_SUBFIELD`: no script field is read), ban drop, the activity drop, a
    monster controller's `OnDie`.
  - Tests, each seen failing on a `todo!()` stub first: resources `subfield.rs`
    `a_subfield_drop_takes_the_lowest_band_at_or_above_the_level`,
    `an_entity_row_is_found_by_kind_and_id`, `an_entity_listed_twice_fails_the_load`, and the
    fixture pack load; world-gadget `subfield.rs` `an_ore_vein_drops_its_subfield_up_to_its_max_count`,
    `an_entity_without_a_row_or_a_listed_name_drops_nothing`,
    `the_drop_follows_the_entity_level_band`,
    `the_drop_subfield_action_drops_from_a_gadget_or_monster_target_only`, `death.rs`
    `die_hooks_run_while_the_dead_gadget_is_still_there`; script-world-gadget
    `a_dead_gadget_runs_its_controller_on_die_without_a_group` and
    `drop_subfield_drops_from_the_context_gadget_up_to_its_max_count`.
  - In-game (unticked, on world-gadget's `subfield.rs`): strike an iron chunk ore vein with a
    claymore until it breaks; the iron chunks drop. Waits on the pack carrying both overlays.
- [11-20-2026] (12:29:21) Ore subfields built as the 12:17:05 design. Every new test was seen
  failing on a `todo!()` stub first, except the fixture pack load assertion, written with the
  stubbed loader but first run after it. The level fallback for a gadget without
  `CreatureLevel` is 1. The die context gets no group, as official's `OnDie` `ScriptContext`
  sets only the scene. In-game check recorded unticked on world-gadget's `src/subfield.rs`; not
  run, and it waits on a pack carrying both overlays.
- [11-20-2026] (12:52:25) Review fixes: subfield owners are every player in the entity's scene for
  gadgets and monsters, the nearest superset of official `getDropSurroundPlayers` (079), and an
  empty scene drops and counts nothing; the fixture pack load assertion was seen failing with the
  subfield read stubbed to `SubfieldDrops::default()`, then passing restored; Open question 3
  asks for the seeded `maxCount`. The loader and executor are built but inert on the 7.2 pack,
  which carries neither `Server/DropSubfield.json` nor `Server/EntityDropSubfield.json`.
- [11-20-2026] (16:52:10) The resource pack now seeds `Server/DropSubfield.json` (37 rows) and
  `Server/EntityDropSubfield.json` (58 rows, format 2.4). Each row's `maxCount` is its number of
  subfield names, so a death that drops two names drops both; Open question 3 stays open. Ore vein
  70520001 drops `Ore_Dig` through subfield 101, drop 21000400 (Iron Chunk).
- [11-20-2026] (13:43:14) On `feat/script-level-tag-and-reminders` (053's follow-up batch):
  `CreateMonsterFaceAvatar` built as designed above, on 017's `EnvironmentZones` (zone bits the
  OR of `eventTypeList`, Open questions answered). Tests in `monster.rs`, seen failing on a
  `todo!()` stub first; the in-game check (group 133001145's region 145004 in scene 3) is on
  `crates/open-shen-script-world-gadget/INDEX.md`, unticked.
- [11-20-2026] (16:24:32) On `feat/world-combat-element-share-cd`: world-combat's `HpRatioChanged`
  carries `old_hp`, `cur_hp` and `max_hp`, so `hp_drop.rs` computes both percents as official
  `Monster::onChangeHp` (`(int)(hp * 100 / max)` in f32, old from the change itself) and the drop
  rate as `dropChangeHp`, with its `max_hp` guard. `LastHpPercent` is removed. Test
  `a_band_edge_percent_truncates_as_official` (just below 900 of 1000 HP reads 89, where the old
  ratio with its slack read 90), seen failing first. Not run in-game.
- [11-20-2026] (18:33:55) 045 knock-on, open task: monster spawn inserts the config's
  `entityTags.initTags` into `EntityTags` without a notify.
- [11-20-2026] (21:11:13) On `feat/world-group-followups`: 017's `WorldSpawnRow` and
  `Area::WorldSpawns` (`Server/WorldSpawns.json`, required once the area is asked for; the 7.2
  pack's seed loads 3194 rows) and `world_spawns.rs`'s `overlay_groups` over 046's new
  `GroupOrigin::Overlay`, tests seen failing on a `todo!()` first. The `[game.world]
  world_spawns` switch already existed in the config; the game wiring is open. `npc/scope.rs`
  stays open behind 046's pattern groups. In-game check recorded on `world_spawns.rs`; not run.
- [11-20-2026] (21:50:37) Review fixes on `feat/world-group-followups`: `WorldSpawnRow` takes an optional
  `refreshId` that `overlay_groups` copies into the group's `refresh_id`; the game asks for
  `Area::WorldSpawns`, builds `OverlayGroups` and inserts it into each world with `[game.world]
  world_spawns` on; 046's `find_or_load_group` finds overlay groups. Tests seen failing first.
  Not run in-game.
- [11-20-2026] (22:15:12) Second review on `feat/world-group-followups`: `npc/scope.rs` is not
  built for pattern groups, since official `Group::createNpc` gives a group NPC no parent quest;
  the NPC section and its task now say so, and quest visibility for 059's quest NPCs stays open.
- [11-20-2026] (21:15:32) Design for `equip_parts.rs` (S2 of 045), branch
  `feat/world-gadget-monster-gaps`, official 3.4 `AbilityComp::triggerDropEquipPartsHandler`,
  `triggerThrowEquipPartHandler`, `triggerCreateGadgetToEquipPartHandler` and `Monster`'s
  `addWeaponGadget`, `delWeaponGadget` and `delAllWeaponGadgets`:
  - 017 (`binout/gadget.rs`): `GadgetConfigs::attach_point(json_name)`, the config's
    `equipment.attachTo` (every 7.2 monster `equips` gadget carries one, `equip01` to `equip03`),
    kept for every config whatever its `combat.property`; an empty one is left out.
  - `Monster.weapons` stands in for official `weapon_gadget_map_` keyed by attach point. A weapon's
    part is its `EquipPart` (set by `TriggerCreateGadgetToEquipPart`), else its gadget config's
    attach point.
  - `TriggerDropEquipParts` on a monster target (anything else does nothing): `dropAll` empties
    `Monster.weapons`, else each listed part takes its weapon out (a missing part logs).
    `TriggerThrowEquipPart` takes out its one part. The weapon entity stays in the scene, as
    official never clears it (`is_clear_entity` false): it leaves `SceneMonsterInfo.weapon_list`
    and the monster's leave set, and lingers until the scene goes (agent: official keeps the
    gridless entity too, and the client still names it in the thrown part's hits).
  - `TriggerCreateGadgetToEquipPart` on a monster target: the part is the action's `equipPart`, else
    the gadget config's attach point; none, a gadget the excel lacks, or a part already held logs
    and spawns nothing (agent: official enters the new entity before its map insert fails, which
    leaves a hidden entity nobody sees). Else a hidden `Weapon` entity with `MonsterWeapon` and
    `EquipPart`, the monster's authority, `VISION_MEET`, joins `Monster.weapons`, and
    `TriggerCreateGadgetToEquipPartNotify { entity_id, gadget_entity_id, gadget_id, equip_part }`
    goes to the monster's viewers.
  - Tests: resources `a_gadget_config_reads_its_equipment_attach_point` and the real-pack count;
    world-gadget `drop_equip_parts_takes_the_named_parts_out_of_the_monster_info`,
    `drop_all_equip_parts_empties_the_monster_weapons`, `throw_equip_part_takes_that_part_out`,
    `an_unknown_part_or_a_non_monster_target_changes_nothing`,
    `create_gadget_to_equip_part_adds_a_weapon_and_tells_the_viewers`,
    `create_gadget_to_equip_part_on_a_held_part_adds_nothing`. In-game on `src/equip_parts.rs`.
- [11-20-2026] (21:21:57) `equip_parts.rs` built as the 21:15:32 design, with 017's
  `GadgetConfigs::attach_point`. Every new test was seen failing on a `todo!()` stub first; the
  real-pack test finds an attach point on all 170 monster `equips` gadgets. Agent picks: a create
  on a held part spawns nothing (official enters the entity first, then drops it from its map),
  and a dropped weapon entity lingers until the scene goes. The weapon entity takes the monster's
  position and no abilities, as `spawn_monster`'s weapons do. Not run in-game.
- [11-20-2026] (21:50:10) Design and build of the second alert path on
  `feat/world-gadget-monster-gaps`, official 3.4 `FightHandler::onEntityAiSyncNotify`,
  `PlayerAvatarComp::getDiffMonsterAlertSet`, `Monster::getEngagedPlayerOnScene` and
  `isKilledByEntity`. World-combat's `on_entity_ai_sync` emits `AiSyncAlerts` (exported from its
  `lib.rs`, since world-combat cannot reach world-gadget) for any sender in a scene, an empty list
  included, before forwarding as before; world-gadget's `on_ai_sync_alerts` applies it as the
  alert section says (a sender no longer in that scene changes nothing, and `MONSTER_BATTLE` is
  raised by the existing add-to-empty rule); `engaged_players` adds the players whose
  `LastDeath.murderer` is the monster. Agent picks: AI sync alerts key `MonsterAlert` by the
  player entity, and `LastDeath.murderer` (one owner hop) stands in for official's top owner.
  Not built: `isLogIgnored` (open task: `ConfigEntity` in resources `binout/entity.rs` does not read
  `aibeta.friendliness`, which 296 of the 7.2 pack's 1,429 monster configs set to 1 and 3 to 2).
  Tests, each seen failing on a `todo!()` stub first: world-combat
  `an_ai_sync_hands_its_alert_list_to_subscribers` (and the outside-scene test checks no event);
  world-gadget `an_ai_sync_alert_adds_the_monster_to_both_sets_and_raises_monster_battle_once`,
  `a_monster_missing_from_the_next_ai_sync_leaves_both_sets`,
  `an_ai_sync_needs_no_authority_over_the_monster`,
  `an_ai_sync_drops_a_monster_the_notify_path_added`,
  `engaged_players_include_a_player_alerted_through_ai_sync` and
  `engaged_players_include_a_player_this_monster_killed_last`. In-game checks recorded unticked on
  `monster/alert.rs` and `monster/hate.rs`; not run.
- [11-20-2026] (21:50:10) Subfield daily count and guest ban (open task) stay unbuilt on
  `feat/world-gadget-monster-gaps`. Official 3.4 `Creature::internalDropSubfield` drops a player
  whose `PlayerSceneComp::refreshAndGetSubfieldDropNum(entity_type, id)` reached the row's
  `daily_max_count` (a saved per-player map by entity kind and id, cleared on a new day by
  `isSameDay` with the time offset; `addSubfieldDropNum` after each drop), and with `is_ban_guest`
  drops only for the world owner, nothing at all when the owner is not among the players.
  `Gadget::dropSubfield` sets `is_ban_guest` from the script's `guest_ban_drop & 2`
  (`GADGET_GUEST_BAN_SUBFIELD`), `Monster::dropSubfield` from `& 0x20`
  (`MONSTER_GUEST_BAN_SUBFIELD`). Blocked: the daily count needs a player-scope save part, the
  day rule player-core owns, and the server-only `dailyMaxCount` column the seeds lack (a 0 takes
  `ConstValueExcelConfigMgr::getSubfieldDropDailyLimit`, likely `CONST_VALUE_DROP_SUBFIELD_PARAM`,
  9999 in the 7.2 client, slot unconfirmed; 079#subfield-drops); the guest ban needs the Lua group
  parser to read `guest_ban_drop` (79 7.2 group files set it, on monsters mostly 63 and on 18
  gadgets 63, 1 or 3) and gadget and monster spawn to keep it, both outside world-gadget's
  `subfield.rs`.
- [11-20-2026] (22:26:41) Review fixes on `feat/world-gadget-monster-gaps`: `engaged_players`
  drops the hate list, as official `getEngagedPlayerOnScene` never reads the hurt map, and
  `HateList` with its `CreatureDamaged` subscriber goes, having no other reader; the two death
  tests that seeded it now seed `MonsterAlert` (`drop_owners_are_the_hate_list_in_the_scene_before_the_killer`
  renamed `drop_owners_are_the_engaged_players_in_the_scene_before_the_killer`). New test
  `a_player_who_only_hurt_the_monster_is_not_engaged`, seen failing first. A created equip part
  weapon spawns `Viewer` like the spawned ones, not on the monster's holder's `Owner` rule, so it
  keeps an authority when that player leaves (`a_created_equip_weapon_keeps_an_authority_after_the_monsters_holder_leaves`,
  seen failing first). The `hate.rs` in-game check now needs the host to revive outside the camp's
  alert range without hitting it, so only the killed-by path can credit the drop. Open task: weapon
  props and HP at spawn (048).
- [11-20-2026] (22:41:11) Second review fixes on `feat/world-gadget-monster-gaps`: a created
  equip part weapon is forced to the monster's authority peer after its spawn, as official
  `addWeaponGadget`; the 22:26:41 "`Viewer` like the spawned ones" held it by the host, since a
  hidden entity has no viewers (test renamed
  `a_created_equip_weapon_starts_on_the_monsters_holder_and_outlives_its_leaving`, now asserting
  the guest holds it before leaving, seen failing first). Drop owners add the killer in the scene
  to the engaged players, which the hate list did before it went
  (`drop_owners_are_the_engaged_players_and_the_killer_in_the_scene`, seen failing first). New open
  task: weapons following the monster's authority.
- [11-21-2026] (03:21:29) Tower slice: `SceneReviseLevel` on a scene adds to every group member's
  base level, official `DungeonScene::setReviseLevel`; 050 sets it to a dungeon's `levelRevise`
  and a tower level's `monsterLevel`. `SpawnLevelOverride` and `LevelPolicy` are dropped as not official.
- [11-21-2026] (04:12:34) Plan text: `MonsterSpawn` shows the built shape with
  `SceneReviseLevel` in place of `LevelPolicy`, the spawn level and overlay prose follow the built
  group spawn level, and the floor override is worded as chamber 1's `monsterLevel` + 1.
- [11-21-2026] (19:57:56) Scene env animal spawner (`feat/world-gadget-env-animal-spawn`, from
  048's blocked butterfly checks): `scene_env_animal.rs` builds official `SceneEnvAnimalComp`'s
  pass on the zones the pack has (scenes 3, 4 and 9, 7.1-era), with 017's
  `EnvAnimalWeightExcelConfigData` and `excludeWeathers` reads and its zone `envType`, cap and
  refresh time. Scene-spawned monsters now time out (`checkAndDisappearOnTime`); group-placed
  ones still never do. The 7.2 const slots are read as the design says (scene cap in `REFRESH`
  slot 4, `GROUP` distance then cap). Nine spawner tests, seen failing first, and pack load
  assertions for the new reads. In-game checks recorded,
  not run.
- [11-21-2026] (20:43:15) Scene env animal review fixes: each animal counts for every group in
  range; the rules refuse what official `checkEnvAnimalConfig` refuses; a timed-out gadget frees
  its zone slot (`EnvAnimalZone`, `release`); 017's load moves animal zones to the 7.2 level-1
  polygon around them (42 of scene 3's zones disagreed); `enable_scene_env_animals` and
  `clear_scene_env_animals` back 053's `SwitchSceneEnvAnimal`, now bound in
  `open-shen-script-world-gadget`. Checks moved to butterfly zone 165 and Inazuma crab zone 260;
  the rain check waits on a weather command. Tests seen failing first; in-game checks recorded,
  not run.
- [11-21-2026] (22:10:00) The 0/1/2 switch mapping moved into `switch_scene_env_animals` with
  a test of each type; the unchecked fireworm escape row is noted. Test seen failing first.
- [11-21-2026] (21:22:24) The env animal rain check in `crates/open-shen-world-gadget/INDEX.md`
  now has steps through 034's `weather` command (butterfly zone 165 forced to rain, then
  cleared); 048 has no copy of it. Still unticked, not run.
- [11-22-2026] (00:20:34) Monster title and special name (`fix/game-monster-title-name`): a group
  monster whose script sets neither `title_id` nor `special_name_id` reached the client with both
  0, and the client showed its placeholder name. Official `Group::createMonster` (both overloads)
  takes `titleID` from the `MonsterDescribeExcelConfigData` row of the monster type id (digits 2
  to 6 of the monster id, `getMonsterTypeId`), a random `specialNameID` of the describe's
  `specialNameLabID` (`randSpecialNameId`), then lets a nonzero script value win.
  - Design: 017 adds `MonsterSpecialNameRow { special_name_id, special_name_lab_id }`, loaded as
    `MonsterTables::special_names: MultiTable` keyed by lab, and
    `MonsterTables::type_describe(MonsterId) -> Option<&MonsterDescribeRow>` (official
    `getMonsterTypeId` then `findMonsterDescribeExcelConfig`; `creature_describe_id` shares the
    digit rule). `monster::group_names(&MonsterTables, MonsterId, Option<&MonsterScript>, pick)
    -> MonsterNames` returns the pair, `pick(len)` choosing the lab index from `WorldRng`;
    `spawn_monster` uses it for group members only, as official. A lab with no names leaves the
    special name 0 with a warning instead of official's refused spawn.
  - Unit tests: the describe row by type id, the lab rows, `group_names` (describe title and lab
    pick, script values winning, no describe giving 0). In-game: the Eye of the Storm at the
    Windwail Highland statue shows its name.
- [11-22-2026] (11:08:38) Task boxes synced with main: the affix abilities task (built in
  `crates/open-shen-world-ability/src/grant.rs` `init_monster_abilities`, no `monster/affix.rs`) and
  the 059 `MonsterDied` note ticked. Left open: `death.rs` M3, since
  `crates/open-shen-world-gadget/src/monster/death.rs` still has no monster controller `OnDie` (step
  4); the level cap, `aibeta.friendliness`, subfield limits, weapon props and authority, and
  `entityTags.initTags`, none built. Docs only.
- [11-22-2026] (20:32:14) Eye of the Storm with no boss bar (`fix/world-entity-elite-boss-bar`):
  the 7.2 client showed only a red HP bar with "Lv. 22" over monster 20020101 of group 133001112
  (config 544, raised by `CreateMonster`), with no name or title. No server change; open question 4.
  - Sent on appear: `title_id` 1201 (describe 201's `titleID`) and `special_name_id` 2120101, the
    only row of special name lab 1201. Official `Group::createMonster` picks the same pair. The
    group sets no `isElite`, so official `Monster::toClient` sends `is_elite` false as well.
  - Numbering: the dump and AstaPS both give `title_id` 15 and `special_name_id` 16, and the 7.2
    writer emits tags 1 to 22 (no 18) and 50/51 (009 Progress, 11-22-2026). Group 133002114's Eye
    of the Storm gets the same pair and already shows "Eye of the Storm" with its special name
    overhead (ticked check), so 15 and 16 reach the client the right way round.
  - Official sends nothing the 7.2 client could read that is missing here: `kill_num` (base 23)
    has no 7.2 field. The other gaps are `SceneEntityInfo.name` ("Monster_" plus the monster
    id) and an empty `entity_client_data`, neither tied to names.
  - Seen in the same log, not chased: this monster's appear has no `authority_peer_id` and no
    `EntityAuthorityChangeNotify` follows; the other monsters in the same scene entry burst match.
- [11-22-2026] (21:15:45) `fix/world-scene-group-member-room`: group monsters and NPCs spawn in their script
  `room` (046's `spawn_member`), so `SceneNpcInfo.room_id` reports it. Not built: official
  `Monster::checkPosition` zeroes a non-boss monster's HP (`CHANGE_HP_SUB_ABYSS`) when a move or
  force sync takes it out of the scene; here it is only refused.
- [11-23-2026] (12:53:28) Monster titles: a group monster the digit rule leaves without a
  describe row falls back to its row's 7.2 `describeId` column (`name_describe` in
  `monster/mod.rs`), the digit rule still first; see the naming paragraph under the M2 shape. Of
  the five group monsters that sent title 0 (25135301, 26050501, 28020304, 28020309, 28020315),
  only 26050501 has a describe row through the column, and its pool entries set their own title,
  so nothing changes on screen with the 7.2 pack. Test:
  `a_monster_the_digit_rule_misses_falls_back_to_its_describe_id_column`. No in-game check: no
  7.2 spawn shows the difference.
- [11-23-2026] (12:53:28) An empty special name lab refuses the monster's spawn, as official
  `Group::createMonster` does when `randSpecialNameId` fails (a lab missing from the name table,
  lab 0 included), instead of spawning it with special name 0. `group_names` returns
  `Result<MonsterNames, SpawnError>` and picks the lab name before the script values, as official
  does, so a scripted name no longer skips the pick; the new `SpawnError::EmptySpecialNameLab`
  reaches 046 as a missing `MonsterSpecialNameExcelConfigData` row, which the suite loader
  logs. Every 7.2 describe names a lab with names, so nothing changes on screen. Tests:
  `an_empty_special_name_lab_refuses_the_spawn_whatever_the_script_names` and
  `a_monster_without_any_describe_keeps_zero` (split from the old zero test). No in-game check:
  bad data only.
- [11-24-2026] (22:20:00) Monster controllers, read for `feat/resources-extracted-overlays` and
  not built: official 3.4 does run them server-side. `LuaConfigMgr::loadAllMonsterScript` loads
  each monster row's `server_script`, `Monster::getScript` finds it, and `Monster::onDie` calls
  its `OnDie(context, element_type, strike_type)` when the script has one, after the death drops
  and the multistage and scene play hooks; nothing else calls a monster script. The pack now
  carries `Server/MonsterController.json` (11 rows, `{"monsterId", "serverController"}`, a
  server-only overlay table) and `Scripts/Monster/` (`SubFieldDrop_LightBall`,
  `SubFieldDrop_Mimik_Ice`, `Test_Mole_MoraDrop`), each `OnDie` a single
  `ScriptLib.DropSubfield(context, {subfield_name = ...})`. Building it needs, beyond a loader
  like `GadgetController`'s: a monster chunk key in `open-shen-lua`, a monster call frame in
  `open-shen-script` (the context's target the monster, the scene and owner uid set), the `OnDie`
  call from this plan's death step, and the `ScriptLib.DropSubfield` binding (053), which no
  crate has yet. Left for its own branch.
- [11-25-2026] (20:31:25) WLD-288 on `feat/world-env-animal-escape`, official 3.4 `SceneEnvAnimalComp`
  `onWeatherChange`, `fireWormEscapeBlink`, `fromBin` and `toBin`, as the spawner section now
  describes: `on_weather_change` (the climate at each tracked gadget's spot through the scene's
  weather cells, `weather_excludes` shared with the draw), `fireworm_blink`, and the zone counts
  moved from `SceneEnvAnimals` to the world owner's `EnvAnimalZones` (`env_zones.rs`, save part
  `world-gadget/env-animals`, `reset_env_animal_zones` on `LoggedIn` through the game's seam).
  Finding: official calls `onWeatherChange` only from `WeatherArea::refreshWeatherArea` when a
  forecast changes the climate (039's forecast refresh, not built), never from GM `WEATHER`; the
  console `weather` runs it here (agent pick, see 034). Tests seen failing on `todo!()` stubs
  first. In-game checks under WLD-288, not run.
- [11-25-2026] (21:12:44) On `feat/world-weather-forecast-refresh`: 039's forecast refresh is
  built, and world-gadget's `on_weather_changed` runs `on_weather_change` on each
  `WeatherChanged` it emits (official `refreshWeatherArea`'s `onWeatherChange` call, World
  scenes, hour and entry refreshes only). Wiring only, no new test; in-game check under WLD-288,
  not run.
- [11-25-2026] (22:30:00) on `fix/world-gadget-env-zone-later-day`: `reset_env_animal_zones`
  cleared the zone counts whenever the last login's day differed from now's, so a relog after
  `time reset` (the last login stamped at a `time shift`) refilled every zone again. Only a login
  on a later day than the last clears them now. Test
  `a_relog_after_a_rewind_to_an_earlier_day_keeps_every_count`, seen failing first. In-game check
  under WLD-288, not run.
- [11-25-2026] (23:08:27) Design for `feat/world-monster-alert-friendly-and-controller-die`
  (WLD-310, WLD-318), copied from official 3.4 `Monster::isLogIgnored`, `getJsonAIConfig`,
  `getScript`, `LuaConfigMgr::loadAllMonsterScript` and `Monster::onDie`:
  - 044's `ConfigEntity` reads `aibeta.friendliness` as `ai: ConfigAiBeta { friendliness: i32 }`
    (0 when the block or the key is absent, as official's embedded default). `alert.rs` skips a
    monster on both alert paths when its row's `combatConfigHash` names no config (official
    `getJsonConfig` null) or the config's friendliness is above 0: no `MonsterAlert`, no
    `AlertMonsters`, no `MONSTER_BATTLE`. Tests: `both_alert_paths_ignore_a_monster_without_an_ai_config`,
    `both_alert_paths_ignore_a_friendly_monster`; the harness's `HILI` gets a config.
  - Step 4, the controller `OnDie`: official reads the monster excel's `server_script`, trims it
    and runs `<monster_lua_base_dir><name>.lua`. The 7.2 `MonsterExcelConfigData` still carries
    `serverScript` (11 rows), so 017's `MonsterRow` reads it (`server_script`, `controller()`
    trimmed, none when blank); the pack's `Scripts/Monster/<name>.lua` holds the script. The
    `Server/MonsterController.json` overlay names the same 11 rows and stays unread (agent pick:
    the excel column is official's source). world-gadget's `MonsterDieHooks` run right after
    `MonsterDied`'s subscribers, while the monster is still in the scene, before
    `BossKilledByHate`'s and the leave (official: after `dropDie` and the play hooks, before the
    `MonsterDieEvent` and the hate list event). Each hook gets the monster and the killing hit's
    element: world-combat's `HpChange` and `CreatureDied` carry `hit_element`, set only by a hit.
    053's hook calls `OnDie(context, element_type, strike_type)`: the hit's element and strike 0
    (the hit's strike type is a server attack property never recovered, as `OnBeHurt`), or
    official's no-hurt defaults 0 and 5 for any other death. The context is a monster frame
    (`FrameSource::Monster`, `ChunkKey::Monster`, the scene and owner uid, no group or uid, as
    official `setSceneAndOwnerUid`), and `ScriptLib.DropSubfield` takes the context gadget, else
    the context monster, as official. Tests: resources
    `a_monster_controller_is_its_trimmed_server_script_and_a_blank_one_is_none`; world-combat
    `a_killing_hit_names_its_element_on_creature_died`; world-gadget
    `die_hooks_run_after_the_kill_event_while_the_monster_is_in_the_scene`; script-world-gadget
    `a_monster_controllers_on_die_runs_in_the_scene_and_one_without_runs_nothing`,
    `on_die_takes_the_killing_hits_element_or_the_no_hurt_defaults`. In-game: a friendly
    creature's notice engages nobody; a weasel's death drops its Mora with the pack's controller.
- [11-26-2026] (00:57:05) Design for `feat/world-gadget-weapon-spawn-props` (WLD-306, WLD-270,
  WLD-302), copied from official 3.4 `Monster::addWeaponGadget`, `WeaponGadget::init`,
  `Monster::onAuthorityChangedToPeerID`, `Group::createMonster` (both overloads),
  `AbilityComp::getDungeonReviseLevel` and `FightHandler::onEvtCreateGadgetNotify`:
  - Weapon props (WLD-306): every weapon gadget runs `WeaponGadget::init`, so `calcProp` then
    `setCurHpFull`. Its level is `Creature`'s default 1 (no caller sets one) and its owner the
    monster (`setOwner`), so `Gadget::assignProp` reads the prop row at level 1, else the config
    `combat.property`, else copies the owner. 048's `weapon.rs` gains
    `init_weapon_props(world, weapon, gadget_id, owner)`, 042's `init_gadget_props` at level 1
    with the owner as creator; `spawn_monster`'s weapons and `create_gadget_to_equip_part`'s call
    it before their spawn. In 7.2 no weapon gadget has a prop row and every one has a config
    property (`MonEquip_*` 10 HP, locked or invincible as the config says). Official
    `WeaponGadget::onChangeHp` is empty, so nothing else changes. Test (`equip_parts.rs`):
    `monster_weapons_spawn_with_their_config_props_at_full_hp`.
  - Authority (WLD-270): 039 gains `AuthorityRule::Follow(Entity)`, held wherever the named
    entity is held: at spawn its `Authority`, on every refresh after the leaders moved (same
    `EntityAuthorityChangeNotify`), and `force_authority` on the leader takes its followers along
    in the same notify. `spawn_monster`'s and the created equip part weapons spawn
    `Follow(monster)` (official `setAuthorityPeerId(monster's)`), so the created one no longer
    needs `force_authority`. A dropped or thrown weapon leaves `weapon_gadget_map_` and stops
    following: its rule becomes `Viewer`, which keeps its holder while that player is in the
    scene. Tests: world-scene `a_follower_starts_on_its_leaders_holder`,
    `a_follower_moves_with_its_leader_in_the_same_notify`,
    `forcing_a_leader_takes_its_followers_along`; world-gadget
    `a_spawned_monster_weapon_follows_its_monster_to_another_holder`,
    `a_dropped_weapon_stops_following_its_monster`.
  - Level cap (WLD-302): official `Group::createMonster` caps the monster level, adjusted or
    explicit, at `max_monster_curve_level`, the highest level of `MonsterCurveExcelConfigData`
    (200 in 7.2); gadgets are not capped. `level.rs` gains `monster_spawn_level`, the group spawn
    level capped there, for the monster builder only. Agent pick: a pack without monster curves
    leaves the level uncapped (official would cap at 0). Test:
    `a_group_monster_level_caps_at_the_highest_monster_curve_level`.
  - `levelOption` 1 (WLD-302): official reads the sender's current dungeon, else keeps the config
    `level`; `getDungeonReviseLevel` is the scene revise level plus 1, adjusted by the created world
    level in a dynamic level dungeon. `level.rs` gains `dungeon_revise_level(world, scene)`, from
    `SceneReviseLevel` and `DungeonWorldLevel`, none outside a dungeon scene; 048's
    `client_gadget_level` takes it for `DungeonLevel`. Tests: `level.rs`
    `the_dungeon_revise_level_is_the_scene_revise_plus_one`,
    `a_dynamic_dungeon_adjusts_its_revise_level_by_its_world_level`,
    `outside_a_dungeon_there_is_no_dungeon_revise_level`; `client.rs`
    `the_dungeon_level_option_takes_the_dungeon_revise_level`.
  - In-game only: the co-op mitachurl club (WLD-270), a weapon's props on the gate trace
    (WLD-306), a level cap no 7.2 world level reaches, the dungeon `levelOption` gadget (WLD-302).
- [11-26-2026] (01:11:44) Initial monster tags (`feat/world-gadget-monster-tags-and-auto-enter-bag`,
  WLD-305), official 3.4 `Monster::initWithParam`, which adds each of `getJsonConfig()`'s
  `entity_tags.init_tags` with `changeTag(.., false)` before `init`'s abilities: design, test
  first. `monster::insert_init_tags` reads the config through the excel row's
  `combatConfigHash` and 018's path index (as `init_monster_abilities` does) and adds the tags
  to 045's `EntityTags` with no `EntityTagChangeNotify`, after `init_monster_abilities` and
  before the spawn, so the appear's `tag_list` carries them; a config without tags inserts no
  component. The tag write is 048's `gadget::insert_config_tags`, shared with gadgets. Unit test:
  a group monster's appear info and no notify, seen failing on a `todo!()` stub first. No 7.2
  monster config lists `entityTags`, so it changes nothing on today's data; the in-game check
  under WLD-305 waits on such a config.
- [11-26-2026] (01:26:34) 048's `monster/summon.rs` now writes `Summoned` (045's `Summon`
  action, official `summonHandler`), so the step 5 summon kill and the leave are reached through
  it; `Summoned` moved there and gained the tag, master id and born slot. A dying summon frees its
  summoner's slot (official `onSummonMonsterDie`) right after its own summons die. The 7.2 key of
  `aliveByOwner` is still obfuscated, so no 7.2 summon is alive by its owner yet (WLD-304, WLD-317
  blocked on client recovery). Test `a_summon_alive_by_its_summoner_dies_with_it`.
- [11-26-2026] (02:08:55) 045's `Summon` now reads 7.2's `ODMJLJOHHCN` as `aliveByOwner`
  (orchestrator assumption q162, pending the human; it matches the official 3.4 Summon rows), so
  a Cryo Cicin Mage's cicins are alive by her: WLD-304 and WLD-317 are no longer blocked, their
  in-game checks not run.
- [11-27-2026] (19:48:49) CAT-3 (WLD-288's `+1d` crab check, MAIN73): crab zones 260 and 290
  each gave four crabs from a fresh count and none after, cap five. Statically the pass matches
  official 3.4 `refreshEnvAnimal` and `randomAnimal`: the avatar stood still at -2785,-4618, where
  94% of ring points land in zone 260, the group held three crabs (cap six) and a butterfly of
  zone 259 still came at 21:32:38, so the pass ran and zone 260 refused. In both zones the first
  pass after the teleport showed nothing, so one admit was likely counted with no crab seen; the
  log cannot tell which. Each admit now logs the zone's count, cap and refresh stamp at debug, and
  each draw what it drew and the new count. Next: rerun the check and read those lines for zone
  260 from the teleport on.
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445` (009): open question 1 is closed: the version dump names every field of the
  route and route point types `SceneEntityAiInfo` 9 carries, all at base's numbers, so WLD-321
  waits only on its in-game checks.
- [11-28-2026] (09:05:00) Coverage sweep of the open items against main
  (`docs/plan-sweep-049-047-039-027-024-059`). No code changed.
  - STALE, the 11 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-285, WLD-298, WLD-301, WLD-303, WLD-309, WLD-311, WLD-313, WLD-323, WLD-324,
    WLD-372 and WLD-373, where their state lives (some are ticked there, none was run here). The
    list now names the catalogue features per file. The `npc/scope.rs` check is gone with the
    module: WLD-323 checks that a guest sees the quest NPC too.
  - STALE, the three `npc/scope.rs` task items: one was a truncated copy of the ticked alert path
    item, and the human answer of 11-26 keeps `scope.rs` unbuilt, so the item is now a plain note
    and its unconditional test name is gone from the Tests list.
  - BLOCKED, kept open, server data: the subfield per-player daily count (079 "Subfield drops":
    the seeds carry no `dailyMaxCount`, and the const slot a 0 falls back to is unconfirmed).
  - GAP, not built: the subfield guest ban. Medium: the Lua group reader (`open-shen-lua`
    `GroupScript`) has to read `guest_ban_drop` on monsters and gadgets, spawn has to keep it,
    and `drop_subfield` to keep only the world owner. Official's monster bits also ban the death,
    Lua, excel, activity and HP drops for guests (`MonsterGuestBanDrop` 1 to 16), which no drop
    path here reads either, so the subfield bit alone would be a partial build; worth one change
    across the drop paths, and the subfield drops themselves wait on 079.
- [11-28-2026] (09:53:22) Co-op guest drop ban (`feat/world-monster-guest-drop-ban`), the
  11-20-2026 (21:50:10) guest ban half; the daily count stays blocked (079#subfield-drops).
  Design, test first. Official 3.4 group Lua sets `guest_ban_drop` on monsters and gadgets (79
  7.2 group files: monsters mostly 63, gadgets 63, 1 or 3; 19 monsters write 1000100: of the bits
  official tests (2, 4, 8, 16, 32), only 4 and 32 are set). `Group::createMonster` and `createGadget` copy it into
  the param, then `guest_ban_drop_`; a pool tide's fresh `MonsterParam` and every non-group spawn
  carry 0. Bits, official `MonsterGuestBanDrop`: `DIE_EXP` 1 (no reader), `DIE_LUA` 2
  (`dropDie`'s script `drop_id` or `drop_tag` roll), `DIE_EXCEL` 4 (`dropDie`'s excel
  `killDropId`), `DIE_ACTIVITY` 8 (`activityDropOnMonsterDie`), `DROP_HP` 16 (`dropChangeHp`),
  `SUBFIELD` 32 (`Monster::dropSubfield`); `GadgetGuestBanDrop`: `DIE_LUA` 1 (`Gadget::dropDie`'s
  `drop_id`), `SUBFIELD` 2 (`Gadget::dropSubfield`). A set bit swaps that drop's players for
  `owner_player_vec`: the world owner when among the surround players (here: in the entity's
  scene, the stand-in for the unrecovered range), else nobody. A chest's `chest_drop_id`
  ignores it.
  - 019: `MonsterScript::guest_ban_drop` and `GadgetScript::guest_ban_drop`, `u32`, absent 0.
    Pool tide candidates clear it with the drop.
  - world-gadget `guest_ban.rs`: `GuestBanDrop(u32)` on a monster or gadget spawned with a
    nonzero script value, the six read bits as constants, and `drop_players(world, entity, bit,
    players)`, official's swap.
  - `MonsterDied` keeps `owners` (boss chest, quests) and gains `script_drop_owners` (bit 2) and
    `kill_drop_owners` (bit 4); the seam rolls each drop for its own list, the script drops first
    as official. `MonsterHpDropped.owners` takes bit 16 and an empty list emits nothing (the
    watermark still moves, as official). `GadgetDied.owners` takes gadget bit 1.
    `drop_subfield` takes bit 32 or 2 by kind; nobody left drops and counts nothing, as official
    returns before `++subfield_drop_num_`.
  - Not built: bit 8 (no activity drop yet), the Lua `MonsterGuestBanDrop` and
    `GadgetGuestBanDrop` tables (no 7.2 script reads them).
  - Tests: lua `monsters_and_gadgets_read_their_guest_ban_drop_absent_as_zero`; world-gadget
    `each_guest_ban_bit_keeps_its_own_death_drop_to_the_world_owner`,
    `a_guest_killed_banned_monster_drops_for_the_idle_world_owner_beside_it`,
    `a_guest_banned_death_drop_with_the_world_owner_out_of_the_scene_goes_to_nobody`,
    `a_guest_banned_hp_drop_goes_to_the_world_owner_even_when_only_the_guest_is_engaged`,
    `a_guest_banned_gadget_drop_goes_to_the_world_owner_only`,
    `a_guest_banned_subfield_drops_for_the_world_owner_only`,
    `a_guest_banned_subfield_without_the_world_owner_drops_and_counts_nothing`. Single player
    is the unchanged older tests. In-game under WLD-408.
- [11-28-2026] (10:45:15) Guest ban review fix (`feat/world-monster-guest-drop-ban`): official
  picks the owner from the drop's surround players, so an idle host beside the entity still gets
  a banned drop. `drop_players` now gives a set bit's drop to the world owner whenever he is in
  the entity's scene, whatever the engaged or killer list holds; the gadget death, monster death
  and HP drop tests flip to the owner. New: world-group
  `pool_candidates_leave_the_pool_rows_guest_ban_off`; game
  `a_guest_banned_kill_drop_lands_for_the_owner_while_both_roll_the_script_drop`.
- [11-28-2026] (11:08:36) Drop surround range recheck (`fix/world-gadget-drop-surround-range`):
  official `getDropSurroundPlayers` still has no recovered range, so nothing is built and the
  stand-ins stay: `drop_owners` (engaged players and the killer) for death and HP drops, the
  killer else the world owner for gadget deaths, the scene for subfield drops and the guest ban
  owner check. Official feeds every one of those, banned or not, from the same list of players
  whose current avatar is within the range. One candidate row, unconfirmed (Open question 5);
  details and the owner-in-simulation shortcut under 079#drop-landing-and-spread-constants.
- [11-28-2026] (17:05:00) WLD-300 (open question 4) on `feat/world-ability-client-recovery`:
  not reached statically in this batch; the name and title rows are real-named in the pack, so no
  dump token leads to the HUD code that reads them. Live trace wanted: with both Eye of the Storm
  monsters spawned (group 133002114's, which shows its name, and 133001112's, which does not),
  find each monster's entity object by its entity id from the appear, snapshot both and diff
  their components; a field that differs beyond ids, position and HP is the bar's trigger. Then
  trace the readers of that field to the server value that sets it.
- [11-28-2026] (18:14:00) Live trace result, WLD-300 (a runtime trace of the 7.2 client on
  MAIN101-OPT): uid 9 near group 133002114's Eye of the Storm (config 290) sees the named top bar
  "Eye of the Storm, Restless Pure Elemental"; uid 12 fighting 133001112's (config 544) sees only
  the overhead bar. Both appears carry the same `title_id` 1201, `special_name_id` 2120101, affix
  3015 and born type, and differ only in group, config, level, block and position. Each client
  monster entity (`GHADAKGCNPJ`, reached from its collision helper) was snapshotted at depth 2 next
  to the player and diffed: beyond ids, position, tick level of detail and AI state only a few
  counters differ (`KKJOHALMHMM` 1535332 against 1001004, two dictionary entries), none of them a
  bar flag. Conclusion: not settled; no server-sent field separates the two, so the trigger is
  client-side (by group or config, or in the HUD) and the HUD's reader is the next place to trace.
  Static difference: 133002114's region raises `ShowReminder` 1003, 133001112's creates the monster
  with a camera look. Log and shots (session scratch `agents/trace632/`): wld300-diff2.txt,
  c2-28.png, c1-34.png.
- [11-28-2026] (20:35:29) Live trace result, WLD-300 (a runtime trace of the 7.2 client on
  MAIN104-OPT, HUD reader side): the named top bar is `BossHPBar(Clone)` (`MonoCombatBars`), filled
  by the HUD page `BFIFKIIDFKN` (0x148A29650) from its boss list (`FMMPMKOLAHN`, offset 0x478).
  Entries join that list through `OLMCOLHEOBC.ANANENBIIJL(entityId, CIPDMGDJEDH)`, called on monster
  ready (0x14F739B10) only when the monster's `CIPDMGDJEDH.AMNJIIIALIG` (bool, 0x16D) is set. Seen:
  group 133002114's monster (config 290) passed with the flag set and got the bar; a GM spawn of
  20020101 near the ruins made no boss list entry and showed no named bar (c2-w4.png). The flag is
  written in `CIPDMGDJEDH.FOCDBPDGOEJ` (0x15116BBB0) from an override row (`INIMJOBCFNK`, sub-object
  at 0xE0, byte 444) that 0x1483E0570 looks up in a static client table
  (`IMFEBCHPLOE.EDAOOGFHFCF`, 27833 rows keyed by scene, group and config id); a missing row leaves
  the flag untouched. The table holds no row for 133002114 or 133001112, and the lookup returned
  null every frame for the GM spawn and the monsters around it. Conclusion: not settled; the bar
  is decided entirely on the client, but not by that override table for this monster, so the flag's
  other writer (set before ready, likely from the monster's own config) is the next thing to trace.
  Nothing the server sends was seen to touch it. Shots and key dump (session scratch
  `agents/trace665/`): c2-w1.png to c2-w4.png, dictkeys.txt.
- [11-29-2026] (01:44:39) ACC-101 on `feat/player-item-limit-type-sources`: `Monster::drop_limit`
  holds the item limit type the script drop counts under, official `getMonsterItemLimitType`
  resolved at spawn (world-gadget `item_limit::monster_limit`); a drop tag's type is its
  `MonsterRelationshipExcelConfigData` rarity's (`MonsterTables::drop_tag_limits`, 017). The
  excel kill drop and the HP drops count under `MONSTER_EXCEL_DROP` (055).
- [11-29-2026] (12:25:26) L29-6 (WLD-286): no butterfly came back within 3 minutes of `weather
  clear` in zone 165 (cap 5, `refreshTime` 600). Not a server bug: official 3.4 `createAnimal`
  answers 0 for an empty draw, so every rain pass that lands in the zone counts one against its
  cap, and `onWeatherChange`'s `VISION_GATHER_ESCAPE` never reaches `onEnvAnimalTimeout`, so the
  flown-off butterflies give no slot back. The zone stays full until its refresh resets it, up to
  600 s after the clear; the spawner already does both. WLD-286's check now waits for that.
- [11-30-2026] WLD-300 (open question 4) on `feat/client-recovery-gameplay-readers`, build-first
  sprint, static reads of the 7.2 data only, not built.
  - No file of the 7.2.0 pack's `BinOutput`, `ExcelBinOutput` or `Server` names group 133001112
    or 133002114, so the flag's other writer reads no per-group row the pack carries.
  - Both groups' 7.2 scripts match their 3.4 ones (one position written with decimals). They
    differ in how the monster comes: 133002114 spawns it in its first suite (level 9, area 3),
    133001112 raises it with `CreateMonster` from a region enter (level 22, area 2, `isOneoff`).
  - The 7.2 client's code was not readable in this pass, so the writers of
    `CIPDMGDJEDH.AMNJIIIALIG` (0x16D) other than `FOCDBPDGOEJ` stay untraced. Nothing the server
    sends is known to set the flag, so there is nothing to build on a guess; the feature stays
    open on client recovery. Static trace wanted: every write of that byte, and what the monster
    ready path (0x14F739B10) checks before it.
- [12-01-2026] Drop roll audit (ACC-101, `feat/world-drop-output-limits`): a kill rolls as many
  drops as official 3.4 `dropDie`, one script roll (its tag row's `dropCount` as the roll count)
  and one kill drop roll per drop owner, each counted once under its limit type, and one roll per
  HP threshold crossed. Two extra rolls found and fixed: a script `ban_excel_drop` (official
  `is_ban_txt_drop_`, which 7.2 group scripts set) now drops neither the kill drop nor the HP
  drops, and official's three hardcoded monsters of group 133103545 drop no script drop. Still not
  built: official `isBanLootByOneoff` (a one-off monster whose group's one-off version the player
  passed drops nothing) and the activity drops on death. Tests seen failing first: lua
  `a_monster_reads_its_ban_excel_drop_absent_as_false`, world-gadget
  `a_ban_excel_drop_monster_names_its_script_drop_but_no_kill_drop`,
  `a_ban_excel_drop_monster_drops_nothing_as_its_hp_falls`, game
  `the_three_monsters_official_bans_roll_only_their_kill_drop`. In-game check under WLD-315, not
  run.
- [12-01-2026] Poly drop (`MonsterRelOverloadExcelConfigData`, WLD-411), design: official 3.4
  `getCurrentMonsterDropTag` gives a monster whose type (digits 2 to 6 of its id) has a
  relationship row with `is_poly_drop` (7.2 `LOLEANKNHEC`) the drop tag its overload row picks
  when it dies: the listened ability value (`MONSTER_POLY_DROP_GV`, key `PMBGKPBBFKO`) truncated to
  an integer, first drop entry whose `paramList` holds it (`LHLKAEFEFNK`, tag `OIMJONFKJDG`), else
  the relationship's own `tagStr`; only a monster holding a drop tag, and its item limit type then
  follows that tag when it has no `drop_id`. Resources: `MonsterRelOverloadRow`,
  `PolyMonsterDrop`, `MonsterPolyDrops::from_rows` (official `checkMonsterRelationshipExcelConfig`:
  a poly type without an overload row fails the load), `drop_tag`,
  `MonsterDropTagLimits::add_overloads` (official `rewriteMonsterRelOverloadExcelConfig`: each
  overload tag takes its rarity's limit type, a tag given two fails), `MonsterTables::poly_drop_tag`.
  World-gadget: `item_limit::death_drop` over the dying `Monster`, read in `kill_monster_as`. Unit
  tests for the row reads, the pick, the load checks and `death_drop`, seen failing first; the
  drop itself is an in-game check (WLD-411), not run.
- [12-01-2026] (19:23:18) Poly drop review fixes (WLD-411): `MonsterPolyDrops::check_overloads`
  adds official `checkMonsterRelOverloadExcelConfig` to the monster load (an overload row without
  its relationship row, of a listen type other than `MONSTER_POLY_DROP_GV`, or listing a value
  twice across its drops fails it). WLD-411 now says a fungus whose group script gives it another
  drop tag dies with the fungus tag and its rarity limit, as official. Tests on a `todo!()` stub
  failed first.
- [12-02-2026] (08:31:21) Environment zones (WLD-205, WLD-286): official 7.2 spawns groupless
  crabs and lizards in scene 3 outside the 7.1-era zones, so the later level-1 areas have animal
  zones whose outlines are missing (079#scene-environment-zones). No server change: the spawner
  already reads any scene's environment file, groupless fish are fish pool spawns and
  `CreateMonsterFaceAvatar` places group monsters, so neither is a zone. WLD-286 gains an unticked
  check for the later areas, waiting on the zones.
- [12-03-2026] `feat/world-scene-boss-move`: `MonsterDied::pos` is the monster's `BornPos` after
  a `SubAbyss` death (official `buildDropParamForPlayer`), so its drops land where it spawned.
  Test seen failing first. In-game check under CMB-176, not run.
- [12-03-2026] (02:08:04) Saved monsters outside the init suite: already built as 046's
  `persistent_extra` (`respawn_saved_monsters`, WLD-148), which runs before the load's created
  hooks forget the monster parts; the Persistence section no longer lists it as not built.
- [12-03-2026] (02:39:06) Kill-self `banDrop` (WLD-422) on `fix/world-gadget-entity-death-gaps`:
  045's `KillSelf` reads it into `HpChange.ban_drop`, world-combat carries it on `CreatureDied`,
  and `kill_monster_as` then names no drop, drop tag or kill drop, as official `dropDie` skips
  everything under `is_ban_all_drop_`; a gadget's `GadgetDied` names no drop either (official
  `is_ban_drop_`). Tests seen failing first: world-gadget
  `a_ban_drop_kill_self_names_no_drop_for_the_dying_monster`,
  `a_ban_drop_kill_self_after_its_duration_still_bans_the_drop`,
  `a_ban_drop_kill_self_names_no_drop_for_the_dying_gadget`. In-game check under WLD-422, not run.
- [12-03-2026] (03:37:20) Kill-self review fixes (WLD-422): `KKIEMHEJMHG` bans the die drops as
  `banDrop` (`FEFHBHCKEPE`) does, an agent pick (045); a change with `ban_hp_percentage_drop` rolls
  no HP drop. Tests: world-gadget `a_ban_drop_kill_self_spares_no_drop_without_the_ban`,
  `a_ban_hp_percentage_drop_kill_self_rolls_no_hp_threshold_drop`,
  `a_kill_self_without_the_hp_ban_rolls_every_remaining_hp_threshold_drop`. In-game check under
  WLD-422, not run.
- [12-03-2026] (06:36:06) Scene env animal appear (WLD-286): a drawn gadget or monster now enters
  with `VISION_MEET` through `spawn_animal`, as official `createAnimal`. Test
  `a_drawn_gadget_or_monster_appears_met`, seen failing on a `todo!()` stub first. In-game check
  under WLD-286, not run.
- [12-03-2026] (06:40:09) Monster env animal drop hint (WLD-285): see 048's entry of the same time.
- [12-03-2026] (02:27:30) Activity drop on death and guest ban bit 8
  (`feat/world-gadget-activity-monster-drops`, WLD-425, WLD-408). Design, test first, as official
  3.4 `Monster::dropDie` then `activityDropOnMonsterDie`: after the script and kill drops, the
  scene owner's opening activities (`PlayerActivityComp::findActivityDrops`, skipping a closed
  content) each add the drops of their `NewActivityDropExcelConfig` rows whose subjects the
  monster all has (`findSubjectKey`: its id, its current drop tag when the script gives no
  `drop_id`, its script `climate_area_id`), at or above the row's `minLevel` by the monster's
  level, with no conds or one the owner has met; each drop rolls once per drop owner under the
  activity type's `dropItemLimitType` with `ACTION_REASON_ACTIVITY_MONSTER_DROP`. Bit 8 swaps
  those owners for the world owner; a ban drop kill drops none.
  - lua: `MonsterScript::climate_area_id`, absent 0. world-gadget: `ClimateArea` on the monster,
    `MonsterDied::climate_area` and `activity_drop_owners`. resources: `ActivityDrops` from the
    optional `Server/NewActivityDrop.json` (a later row on the same subject set replaces one, as
    official's index tree). feature-activity: `activity_drop::find_activity_drops`. Game seam:
    `activity_drop.rs`, the second `MonsterDied` subscriber.
  - Not built: the monster tag subject (`NEW_ACTIVITY_DROP_TYPE_MONSTER_TAG`, official
    `findMonsterSubTagHash` over the relationship rows; no official row uses it), Dragonspine's
    `banned_drop_subject_set_` (activity 3001's own drop override), and the gather and subfield
    activity drops (`activityDropOnGather`, `activityDropOnSubfieldDrop`), which read the same
    table.
  - Data: the pack's `Server/NewActivityDrop.json` holds official 3.4's rows, which name
    activities 2002 and 3001 only (079#activity-schedules-and-conditions).
  - Tests, each seen failing first: lua `a_monster_reads_its_climate_area_id_absent_as_zero`;
    resources `a_row_drops_when_the_creature_has_all_its_subjects`,
    `a_row_drops_only_at_or_above_its_min_level_and_for_its_own_activity`,
    `a_row_with_conds_drops_once_any_of_them_is_met`,
    `a_later_row_on_the_same_subjects_replaces_the_earlier_one`,
    `a_row_without_subjects_or_with_drop_id_zero_drops_nothing`,
    `a_numeric_subject_with_a_non_numeric_param_fails_naming_file_and_row`; feature-activity
    `an_opening_activity_drops_its_rows_under_its_drop_limit_type`,
    `a_row_cond_drops_only_once_the_player_has_met_it`, `a_closed_content_drops_nothing`;
    world-gadget `the_activity_bit_keeps_the_activity_drop_to_the_world_owner`,
    `a_dying_monster_names_its_script_climate_area_or_zero`; game
    `a_tag_dropping_monster_offers_its_id_tag_and_climate_area`,
    `a_monster_with_a_script_drop_id_offers_no_drop_tag`. In-game checks under WLD-425 and
    WLD-408, not run.
- [12-03-2026] (17:10:00) WLD-422 on `fix/world-combat-client-recovery`, static read of the 7.2
  client, docs only. The 7.2 `KillSelf` class (`BCDPLMJAAJD`) reads none of its bools in its own
  methods (045's 11-29 reading: the client reads only the hide flag, the die state and the
  duration), so `KKIEMHEJMHG` is a server-only flag and no read of the 7.2 client, static or at
  run time, tells its meaning. The agent pick (a drop ban) stays; the blocker moves to server
  data: an official kill of a creature that ends itself, as the Magbeast gecko fleeing, would
  show whether it drops (079 "Kill-self creature flag").
- [12-03-2026] (17:10:00) PRO-37 / WLD-307 on `fix/world-combat-client-recovery`, static read of
  the 7.2 client: the 7.2 client builds no `MonsterAlertChangeNotify`. The 1568 class
  (`KNOJNCCBNKB`) has a writer and no parser, and its type is referred to only by its own methods
  and the command registry's id table; no generic method is instantiated over it. A monster's
  alert reaches the server only through the AI sync list, which WLD-307 already reads, so the
  notify handler stays for older clients and nothing changes.
- [12-06-2026] (10:50:00) WLD-285 on `fix/world-solo-revive-after-coop`: a caught Tokoyo wisp
  (monster 28050105) put Crystal Core 100085 in the bag where its gather row lists 101689. That
  is official 3.4, so no code changed: `MonsterEnvAnimalComp::interact` grants the
  `EnvAnimalGather` row's items (the 3.4 row also lists 101689), and 101689 is a `useOnGain` chest
  whose drop 212000002 gives one 100085 at weight 10000 (ACC-303); the capture row's drop is for
  net and ability captures, not a hand catch. The drop hint names 101689, as official. In-game:
  one WLD-285 check, unticked.
- [12-06-2026] WLD-300 (open question 4) on `docs/client-recovery-12-06-1`, client recovery by
  static read of the 7.2 client, not built.
  - Every byte write at offset 0x16D in the 7.2 binary was listed: in `CIPDMGDJEDH` only its
    reset (0x1511746A0, clears the flag) and `FOCDBPDGOEJ` (0x15116BBB0) write
    `AMNJIIIALIG`. So the bar flag has no writer outside the latter.
  - `FOCDBPDGOEJ` sets the flag in one of two branches by the owner entity's class. For one class
    it reads a bool of the row 0x14FAA41F0 finds (the entity's id at 0x3D4, row field 94); for a
    monster it reads the bool of the override row 0x1483E0570 finds (row field 246, the native
    row's byte 444), and a missing row leaves the flag clear. That lookup takes the client's own
    record of the entity (the table at manager offset 42224, keyed by the entity's 0x3D4 value),
    then asks 0x1476FD920 with the current scene and the record's values at 0x174 and 0x12C.
  - So 11-28's reading stands with one change: the monster's flag comes from that table only, and
    the 133002114 monster that got the bar must have had a row there under whatever key the two
    record values make. Which server-sent values become them is the next read, at runtime: trace
    0x1476FD920's arguments and result near both Eyes of the Storm. If the ruins monster's key
    differs from the row's only by a value the server sends (its group or config id), the server
    is to send what official sends; if no row exists for it, the bar is client data and WLD-300
    is done as official.
