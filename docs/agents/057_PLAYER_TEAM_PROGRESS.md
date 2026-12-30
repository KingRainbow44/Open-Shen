# Human - Player Teams and Progress

"As proposed"

"World / player / features"

"One entity, components from both sides"

"Pure logic, outbox + events"

"Official transfer"

"Own schema, modelled on official"

"World first"

"Unlock map"

- The map mark limit: "This value is server-sided. 350 is the client maximum. You can hardcode this value as a constant."

---

# Agent - Player Teams and Progress

## Scope

Builds `crates/open-shen-player-core/src/team/`, `src/scene_progress/`, `src/dungeon_records/`
and `src/team/facts.rs`: team presets with the backup and 7.2 custom teams, and the choice of active
team (the request side; putting the team
into a scene is 041's `sync_scene_team`), the co-op team and scene teams, elemental
resonance, the scene progression the player owns (unlocked scenes, teleport points, areas, map
areas, map marks, forces), quest team locks, the team counter notifies, dungeon entry and pass
records, the cached world facts this side reads, and collection hooks that only emit events.

Left to other plans: field truncation in co-op and the scene team entity (041); teleport
execution (032, 041); scene tags and `PlayerWorldSceneInfoListNotify` (039: the world owns scene
tags, as the official world data does, and reads this plan's scene lock and force records through
a 032 cached fact); dungeon
instances and statues (050); city reputation and exploration percentages (069);
the codex itself (a leaf, 069 or later).

## Depends on

- 054_PLAYER_BASIC: `PlayerEvent`, `PlayerEventKind`, `emit_player`, `cond::{CondKind, eval,
  register_cond}`, `open_state::recheck`, `DailyRefresh`, `born::set_born_data` (calls
  `team::init_first_team`).
- 055_PLAYER_ITEM: `grant`, `Cost`, `check_cost`, `pay`, `ActionReason`.
- 056_PLAYER_AVATAR: `RosterKind`, `AvatarExpedition`, `Roster`, `avatar::by_id`,
  `talent_cfg::OpenConfigTable`, `trial::grant`, `TrialId`.
- 020_ECS_CORE: `ActiveTeam { avatars, current }`, `Avatar`, `PropSources`, `PropSource::Team`,
  `GrantedAbilities`, `GrantedTalents`, `AbilitySource::TeamResonance`, `GuidIndex`, `PlayerIndex`, `Outbox`.
  021: `PersistEntry`, `changed_on_root`. 015: string tags `player-core/teams`,
  `player-core/scene-progress`, `player-core/dungeon-records`.
- 032_GAME_SEAM: the team and teleport crossings, the fact writers for `WorldFacts` and
  `FieldAvatars`. 032 calls `dungeon_records::settle(world, player, dungeon_id, outcome, mode)`;
  player-core cannot name 050's types, so the seam converts them to `DungeonOutcome` and
  `RunMode` defined here.
- 041_WORLD_SCENE_ENTER: reads `ActiveTeam` and truncates it per player count (`allowed_avatars`);
  its `SceneInitFinished` reaches `team::notify_counters` through a 032 route. 034 asks for
  `team::current_avatars`; this plan names it `team::active_avatars`. 034's `unlockmap` calls
  `scene_progress::unlock_all` and `map_area::open_all`.
- 003_TYPES (assumed): `SceneId`, `PointId`, `DungeonId`, `Guid`, `Uid`, `Vec3`, `UnixMillis`.
- 008_PROTO_REPO and 009_PROTO_V72: the 7.2 ids of the backup team messages
  (`AddBackupAvatarTeamReq`, `DelBackupAvatarTeamReq`, their responses and
  `AvatarTeamAllDataNotify`). 7.2 has no custom team messages; its custom teams are the backup
  teams (11-19).

## Design

### Module layout

```
src/team/facts.rs            WorldFacts, FieldAvatars
src/team/mod.rs              register, TeamId, TeamPreset, Teams, init_first_team
src/team/presets.rs          check_setup, set_team, rename, add_backup, del_backup
src/team/active.rs           TeamMode, check_switch, switch_current, choose,
                             active_avatars, current_avatar, write_active, on_avatar_removed,
                             fill_avatar_data
src/team/lock.rs             TeamLockBy, lock, unlock, is_locked
src/team/counters.rs         TeamCounterAvatars, counter_levels (pure), notify_counters
src/team/resonance.rs        active_resonances (pure), rebuild
src/team/talents.rs          rebuild (team passives)
src/team/persist.rs          TEAMS entry
src/scene_progress/mod.rs    SceneProgress, ScenePoints, is_point_unlocked, record_point,
                             lock_point, unlock_point, set_point_hidden, is_area_unlocked,
                             unlock_area, unlock_scene, lock_scene, set_force, unlock_all
src/scene_progress/marks.rs  MapMarks, mark_map
src/scene_progress/map_area.rs  MapAreas, set_map_area, open_all
src/scene_progress/persist.rs   SCENE_PROGRESS entry
src/dungeon_records/mod.rs   DungeonRecords, check_enter, can_multi_enter, settle, weekly boss
src/dungeon_records/entry.rs entry_info
src/dungeon_records/persist.rs  DUNGEON_RECORDS entry
```

### World facts (`team/facts.rs`)

The world facts player-core needs, copied in by fact writers the game registers (032,
mechanism 6), never read from world components directly:

```rust
/// On each player entity; written by the seam, read by player-core.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldFacts {
    pub scene_id: SceneId,
    pub players: u32,          // players in this world, the player included
    pub in_own_world: bool,
    pub is_host: bool,
    pub in_dungeon: bool,
    pub world_mp: bool,        // a home world, or a world in `WorldMode::Multi`
}
/// World resource: every avatar on the field, all players, from 041's `OnField`.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FieldAvatars(pub Vec<Entity>);
```

Defaults before the first write: own world, one player, host, scene 0, so single-player logic
works in tests without a world. The seam never removes `WorldFacts`: when co-op ends it writes
`players: 1`, since 054's pause follows `Changed<WorldFacts>` and a removal would go unseen.
`in_mp()` is official `PlayerMpComp::isInMpMode`: `world_mp`, more than one player, or not in
one's own world.

### Team presets (`team/mod.rs`, `presets.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TeamId(pub u32);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamPreset { pub avatars: Vec<Guid>, pub name: String, pub last_current: Option<Guid> }

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Teams {
    pub presets: BTreeMap<TeamId, TeamPreset>,
    pub current: TeamId,
    pub backup_order: Vec<TeamId>,
    pub mp: Option<TeamPreset>,
    pub locks: Vec<TeamLockBy>,
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct TeamRules { pub team_size: usize, pub default_teams: u32, pub max_teams: u32,
    pub name_max_chars: usize }   // 4, 4, 20, CONST_VALUE_TEAMNAME_MAX_LENGTH 16

pub fn init_first_team(world: &mut World, player: Entity, main: Guid);
pub fn check_setup(world: &World, player: Entity, team: TeamId, avatars: &[Guid],
    current: Option<Guid>) -> Result<SetupPlan, Retcode>;
pub fn set_team(world: &mut World, plan: SetupPlan);
pub fn rename(world: &mut World, player: Entity, team: TeamId, name: &str)
    -> Result<String, Retcode>;
pub fn add_backup(world: &mut World, player: Entity) -> Result<TeamId, Retcode>;
pub fn del_backup(world: &mut World, player: Entity, team: TeamId) -> Result<(), Retcode>;
```

- First login: presets 1 to `default_teams` exist, team 1 holds the born traveler and is current.
  Backup ids start at `default_teams + 1` and are listed in `backup_order`. `default_teams` 4 and
  `max_teams` 20 (the 7.x limit, human answer; official 3.4 holds 10), set in
  `[game.player.teams]`: the preset inserts it as `TeamLimits`, which `init_world` lays over the
  7.2 constants in `TeamRules`. Config load refuses a `default_teams` other than 4 (official
  `isFormalTeam` is `team_id <= 4`, and saves keep the presets made at first login) and a
  `max_teams` below it.
- `check_setup` rules: the team exists (`CAN_NOT_FIND_TEAM`); 1 to `team_size` guids
  (`FAIL`; base has no count retcode); no duplicates (`DUPLICATE_AVATAR`); each a formal avatar
  of this player (`CAN_NOT_FIND_AVATAR`); none on an
  expedition (`TEAM_AVATAR_IN_EXPEDITION`); `current` in the list. Trial avatars never go in a
  preset. World checks (switch locked, in a domain) are 032's `can_change_team`.
- `set_team` replaces the preset. When it is the selected team and no scene team or lock is active,
  `write_active` runs, so 041's `sync_scene_team` places the avatars. Sends
  `AvatarTeamUpdateNotify { avatar_team_map, temp_avatar_guid_list }`. 032 sends the response
  last.
- `rename` (official `onChangeTeamNameReq`): the team must exist (`CAN_NOT_FIND_TEAM`); the
  trimmed name is checked by official `checkStrUtf8Len`: empty is `FAIL`, a control char or a
  4-byte char `NICKNAME_UTF8_ERROR`, past `name_max_chars` `NICKNAME_TOO_LONG`. It answers the
  trimmed name and sends no notify. `TEAM_NAME_ILLEGAL` comes only from the word filter, not built.
- Deleting the selected backup team is `BACKUP_TEAM_IS_CUR_TEAM`.
- `add_backup` takes the lowest free id from `default_teams + 1`; at `max_teams` it is
  `FULL_BACKUP_TEAM`. `del_backup` of an id that is not a backup team is
  `BACKUP_TEAM_ID_NOT_VALID`.
- Custom teams are the 7.2 client's name for backup teams, and 7.2 uses the backup team
  messages for them: `AddBackupAvatarTeamReq` calls `add_backup` and `DelBackupAvatarTeamReq`
  `del_backup`. Each change sends `AvatarTeamAllDataNotify`, then the response. At login the
  teams and the backup order ride in `AvatarDataNotify`; no team notify of its own is sent.

### Active team (`active.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamMode { Preset(TeamId), Mp, QuestLock, Specified }

pub fn mode(world: &World, player: Entity) -> TeamMode;
pub fn active_avatars(world: &World, player: Entity) -> Vec<Entity>;
/// The guid of `ActiveTeam.current`; None before the first team is written.
pub fn current_avatar(world: &World, player: Entity) -> Option<Guid>;
pub fn check_switch(world: &World, player: Entity, guid: Guid) -> Result<SwitchPlan, Retcode>;
pub fn switch_current(world: &mut World, plan: SwitchPlan);
pub fn check_choose(world: &World, player: Entity, team: TeamId) -> Result<ChoosePlan, Retcode>;
pub fn choose(world: &mut World, plan: ChoosePlan);
pub fn set_mp_team(world: &mut World, player: Entity, avatars: &[Guid], current: Guid)
    -> Result<(), Retcode>;
pub fn on_avatar_removed(world: &mut World, player: Entity, guid: Guid);
pub fn fill_avatar_data(world: &World, player: Entity, out: &mut AvatarDataNotify);
```

Mode resolution, in priority order:

1. `Specified`: the scene team, a scene's specified avatars or a lent team (`specified.rs`).
2. `QuestLock`: a quest's lock team (`lock.rs`).
3. `Mp` when `WorldFacts.players > 1` and `Teams.mp` is set.
4. `Preset(current)`, its trial avatars appended.

`write_active` resolves the mode and writes 020's `ActiveTeam { avatars, current }` with entities
from 056's `avatar::by_guid` (this player's avatars, those 056 hides left out); it runs after every
change above and on `WorldFacts` changes, and skips the write when the value is equal, so
`Changed<ActiveTeam>` means a real change. The team written is the full list; 041 cuts it to the
co-op share (one to four per player). `avatar_team_map` lists the same shown guids; a hidden
avatar stays in its preset and in the save.

On `Spawned`, each preset first drops guids that are no longer an avatar of this player, repeats
and guids past `team_size` (agent: nothing official checks these on load). Then the official
`PlayerAvatarComp::init` rules: no preset at all gives team 1 holding the born avatar (056's
`ChooseAvatar`), a current team that does not exist falls back to the lowest team id, and a
current team showing no avatar gets the born avatar. Last, each of teams 1 to `default_teams`
the save lacks comes back empty, as official `onLogin` puts back teams 1 to 4; a player not yet
born keeps team 0 selected until `init_first_team`, which writes nothing over a player whose
presets already hold an avatar.

- `ChangeAvatarReq { guid }`: `check_switch` needs the guid in the active list
  (`AVATAR_NOT_EXIST_IN_TEAM`) and not current (`AVATAR_IS_SAME_ONE`); death checks
  (`CUR_AVATAR_NOT_ALIVE`) are 043's through 032.
  `switch_current` updates `ActiveTeam.current` and the preset's `last_current`; emits
  `CurrentAvatarChanged`; 041 swaps the entity and 032 replies.
- `ChooseCurAvatarTeamReq { team_id }` is a crossing like `SetUpAvatarTeamReq` (asked of 032;
  agent): the new current is the preset's
  `last_current` or its first avatar. Response `{ cur_team_id }` after the scene team notifies.
- `ChangeMpTeamAvatarReq { avatar_guid_list, cur_avatar_guid }`: same checks as a preset; stored
  in `Teams.mp`; only allowed in co-op (`FAIL` otherwise; agent).
- No override stack: official 3.4 has none. Trial avatars join the selected team (11-20
  02:40). Avatars an activity lends are the scene's team: official `Player::initEnterSceneAvatar`
  takes the dungeon's list (mist trial and team chain `initEnterDungeonAvatar`), and the rogue
  calls `setSceneTeamAndAddToScene`; here both are `specified::set_scene_team`, which the next
  scene entry replaces. Nothing is popped when the activity settles: `mirror::remove_kind` takes
  the mirrors off whatever team holds them.
- `on_avatar_removed` (trial removal, 056): drops the guid from presets and the co-op team; a
  preset left empty gets the main traveler.

Events: `TeamEdited { team_id }`, `ActiveTeamChanged { mode }`, `CurrentAvatarChanged`.

### Quest team locks (`lock.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamLockBy { Quest(MainQuestId) }

pub fn lock(world: &mut World, player: Entity, by: TeamLockBy);
/// False when `by` held no lock.
pub fn unlock(world: &mut World, player: Entity, by: TeamLockBy) -> bool;
pub fn is_locked(world: &World, player: Entity) -> bool;
```

- Quest exec `LOCK_AVATAR_TEAM` and its trial variants (059) call `lock`; `UNLOCK_AVATAR_TEAM`
  and the parent's end call `unlock` with the same `TeamLockBy`, so two quests locking at once
  each release only their own lock.
- While `is_locked`, `check_setup`, `check_choose` and `ChangeMpTeamAvatarReq` refuse with
  `TEAM_AVATAR_IS_LOCKED`; switching the current avatar inside the team stays allowed (agent,
  official `isLockTeam` blocks only team edits).

### Team counter notifies (`counters.rs`)

```rust
/// From a `Server/` overlay table seeded from fan-made data: the avatars each counter counts.
#[derive(Resource, Clone, Debug, Default)]
pub struct TeamCounterAvatars {
    pub moon_phase: BTreeSet<AvatarId>,
    /// A Hexenzirkel avatar counts only once its quest opened this passive.
    pub hexenzirkel: BTreeSet<ProudSkillId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CounterLevels { pub moon_phase: u32, pub hexenzirkel: u32 }
/// Pure: how many of `team` each counter lists, the Hexenzirkel ones up to 2.
pub fn counter_levels(lists: &TeamCounterAvatars, team: &[CounterMember]) -> CounterLevels;
pub fn notify_counters(
    world: &mut World,
    player: Entity,
    field: &[Entity],
    blessing: Blessing,
) -> TeamCounters;
```

`notify_counters` sends `TeamMoonPhaseChangeNotify { moon_phase_type, moon_phase_level }`, then
`TeamHexenzirkelChangeNotify { info { hexenzirkel_level } }` with the hexenzirkel level, for the
player's active team. It runs from 032's route of 041's `SceneInitFinished` (so both arrive after
burst row 14, as 041 orders them) and on every scene team change (041's `SceneTeamChanged`). The
7.2 and 7.3 clients sum the info's two counts against a config threshold, so the single level fills
the first and the second stays unset (009's 11-27 14:40 entry). `moon_phase_type` is
`MOON_PHASE_CONST_VALUE_MOON_PHASE_TEAM_ID` (10000, AstaPS). The caller, the game seam's
`avatar/moon_phase.rs`, puts the returned levels on the team entity as global values.

`fill_avatar_data` fills `avatar_team_map`, `cur_avatar_team_id`, `choose_avatar_guid`,
`backup_avatar_team_order_list`, `temp_avatar_guid_list` (trial guids) of 056's
`AvatarDataNotify`. `choose_avatar_guid` is 056's `ChooseAvatar`, the born avatar, never the
current one: official `setChooseAvatarGuid` is called only from `setBornAvatar`. `AvatarTeamAllDataNotify` is not sent at login: the same fields are in
`AvatarDataNotify` (agent, in-game check).

### Elemental resonance (`resonance.rs`)

```rust
/// Pure: resonance ids active for the elements of the field avatars, one per group, the highest
/// level that holds. Nothing below four field avatars.
pub fn active_resonances(rows: &[ResonanceRow], elements: &[ElementType]) -> Vec<u32>;
pub fn rebuild(world: &mut World);
```

- A row holds when every `<element>AvatarCount` it lists is met by the field avatars, or for
  `cond == TEAM_RESONANCE_COND_ALL_DIFFERENT` when all four differ (7.2 has 8 rows).
- `rebuild` runs in a react system on `Changed<FieldAvatars>`: each field avatar's owning player
  side writes `PropSources[Team]` from the rows' `addProps`, `GrantedAbilities[TeamResonance]`
  and `GrantedTalents[TeamResonance]` from the `openConfig` (056's `talent_cfg`), and sends
  `TeamResonanceChangeNotify { info_list }` to the world. In co-op the field avatars of every
  player count, as the official `TeamResonance` uses the scene team.

### Team passives (`talents.rs`)

```rust
/// Official `TalentComp::onSceneTeamChange` for every field avatar.
pub fn rebuild(world: &mut World);
```

- A proud skill is a team talent when official `ProudSkill::isTeamTalent` holds:
  `proudSkillType` is `PROUD_SKILL_CORE` (1) or `effectiveForTeam` is set (017's
  `ProudSkillRow::is_team_talent`). 7.2 marks 26 rows, all inherent passives (Xiao's climbing
  stamina, Childe's party normal attack level, the map specialty passives) plus
  `Talent_EnergyDisk`; none is core.
- Official clones each team talent of a field avatar onto every other avatar of the same player's
  scene team (`foreachMyAvatarInSceneTeam`, trial avatars included), keyed by the source's guid
  and the talent id, and enables it there. Here `rebuild` writes those talents' open configs into
  `GrantedTalents[TeamTalent]` and their `AddAbility` abilities into
  `GrantedAbilities[TeamTalent]`, ordered by (source guid, proud skill id) as official's
  `team_talent_map_`. The owner keeps its own copy under `Talent` (056). An avatar off the field,
  or one with no current depot, owner or guid, holds none; another player's avatars in co-op get
  nothing.
- It runs with the resonance: the react system on `FieldAvatars` or a field avatar's depot or
  promote change, and the game seam's team hook before the scene team update. When it changes a
  grant it asks for one more react pass, so world-ability's `Phase::World` grant sync sends the
  mates' abilities in the same settle.
- `filterConds` is not read: every 7.2 row lists only `TALENT_FILTER_NONE`, so official
  `checkProudSkillCond` passes every avatar.
- `AddTalentExtraLevel` in a team talent (Childe's `Tartaglia_PermanentSkill_3` and
  `Talent_EnergyDisk`) raises the mate's skill at that `talentIndex`, as official
  `TalentAddExtraLevelMixin::enable` on the clone `tryEnableTeamTalent` makes for the mate, then
  `changeExtraLevel`. 056's extra levels count the talents, the inherent proud skills (so the
  owner's own passive raises its own skill once) and `GrantedTalents[TeamTalent]`. When `rebuild`
  changes a member's team talents it rebuilds that avatar's `Talent` source (the raised level
  proud skill), its scene info (`proud_skill_extra_level_map`) and sends
  `ProudSkillExtraLevelNotify` to the scene team for each skill whose total moved, 0 when it
  leaves.

### Scene progression (`scene_progress/`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneProgress(BTreeMap<SceneId, ScenePoints>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenePoints {
    pub unlocked: bool,
    pub points: BTreeSet<PointId>,
    pub locked_points: BTreeSet<PointId>,
    pub hidden: BTreeSet<PointId>,
    pub unhidden: BTreeSet<PointId>,
    pub areas: BTreeSet<u32>,
    pub forces: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointVisibility { Shown, Hidden }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceState { Locked, Unlocked }

pub fn is_point_unlocked(world: &World, player: Entity, scene: SceneId, point: PointId) -> bool;
pub fn record_point(world: &mut World, player: Entity, scene: SceneId, point: PointId) -> bool;
pub fn is_area_unlocked(world: &World, player: Entity, scene: SceneId, area: u32) -> bool;
pub fn unlock_area(world: &mut World, player: Entity, scene: SceneId, area: u32) -> bool;
pub fn unlock_scene(world: &mut World, player: Entity, scene: SceneId) -> bool;
pub fn lock_scene(world: &mut World, player: Entity, scene: SceneId) -> bool;
pub fn set_point_hidden(world: &mut World, player: Entity, scene: SceneId, point: PointId,
    visibility: PointVisibility);
/// A locked point stays recorded but cannot be teleported to until `unlock_point`.
pub fn lock_point(world: &mut World, player: Entity, scene: SceneId, point: PointId) -> bool;
pub fn unlock_point(world: &mut World, player: Entity, scene: SceneId, point: PointId) -> bool;
pub fn set_force(world: &mut World, player: Entity, scene: SceneId, force: u32,
    state: ForceState);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unlocked { pub scene: SceneId, pub points: Vec<PointId>, pub areas: Vec<u32> }
impl Unlocked { pub fn events(&self) -> Vec<PlayerEventKind>; }
/// Unlocks `scene`, every point of its point config but the doors a quest owns, and every area
/// those points open; one notify of each kind, the events left to the caller. For 034's
/// `unlockmap`.
pub fn unlock_all(world: &mut World, player: Entity, scene: SceneId) -> Unlocked;
/// Drops the unlock records of `points` (repeats count once), back to the config's lock, with
/// one notify of the list; Ok counts the records dropped, Err names a point with no config or
/// one the config opens. For 034's `lockpoint`.
pub fn relock_points(world: &mut World, player: Entity, scene: SceneId, points: &[PointId])
    -> Result<usize, PointId>;
```

- `record_point` is called by 032 once world-scene checked the player is near the point
  (`UnlockTransPointReq`, the official `unlockTransPoint` distance check). Already unlocked is
  `false` (the seam answers `POINT_ALREAY_UNLOCKED`). It sends
  `ScenePointUnlockNotify { scene_id, point_list }` and emits `PointUnlocked`. A point that opens
  an area (`areaId` in the scene's point config, 017's scene point table) also calls
  `unlock_area`, which sends `SceneAreaUnlockNotify` and emits `AreaUnlocked`.
- Quest execs (059) call these functions directly; player-quest depends on player-core, so no
  intent is needed. `is_point_unlocked` is false for a point in `locked_points`.
- `lock_scene` and `unlock_scene` emit `SceneLocked` and `SceneUnlocked`; `set_force` emits
  `ForceChanged { scene_id, force_id, state }`. 032 copies them into 039's scene unlock fact,
  and 039 sends `PlayerWorldSceneInfoListNotify`, `SceneForceUnlockNotify` and
  `SceneForceLockNotify`.
- `GetScenePointReq { scene_id, belong_uid }` and `GetSceneAreaReq` answer from the records of
  `belong_uid` when that player is in this world, else from the requester. In co-op the client
  asks for the host's points on the host's map, so a guest sees and teleports to the host's
  unlocked points, while the guest's own unlocks still record on the guest's save.
  `unhide_point_list` mirrors `unlocked_point_list` (agent, Starlight (kitkat-multiverse)).
- `unlock_all` is the bulk unlock, after Starlight (kitkat-multiverse) `MapModule.cs`: one
  `ScenePointUnlockNotify` with the scene's whole point list, then one `SceneAreaUnlockNotify`,
  so a few thousand points cost two notifies. It emits no event itself: `Unlocked::events` lists
  `PointUnlocked` for each point, then `AreaUnlocked` for each area, and 034 emits each in its
  own deferred call, as a whole map at once (thousands of events and their watcher fan-out)
  trips the world's settle guard of 800 signals, which drops the rest (official
  `unlockAllPointByGm` raises none; the events are kept so achievements and quests move live). It also takes the points marked `forbidSimpleUnlock` (238 in scene 3
  on 7.2), which Starlight's default unlock skips, because the human asked for every waypoint.
  It leaves out the doors a quest owns: a `DungeonEntry` with `dungeonIds` and no
  `dungeonRandomList` that some step's begin, finish or fail exec `QUEST_EXEC_LOCK_POINT`s, or
  whose every dungeon is a story one (`DungeonRow::is_story`: `DUNGEON_BIGWORLD_MIRROR` or a
  type naming `PLOT` or `QUEST`) or the dungeon of some step's `QUEST_CONTENT_ENTER_DUNGEON`
  finish cond. Resources' `QuestTables::locks_point` and `enters_dungeon` index both at load. On
  7.2 that is 335 doors in 62 scenes, 221 of them in scene 3: the Fatui hideout's 113, 262 and
  1862, the mirror doors such as 1307 (dungeon 1213, opened by 500103 and locked by 500119),
  the `DUNGEON_SORUSH_PLOT`, `*_QUEST` and Golden Apple `DUNGEON_DREAMLAND` doors. A door that
  also lists an open-world dungeon (`[PLOT, FIGHT]`) stays in. Official `unlockAllPointByGm`
  unlocks all of them, and the 7.2 client then offers every story quest's domain at that door
  (the human entered Eula's 1116 there out of order). Leaving one out only means it waits for
  its quest: quest execs still open it through `unlock_point`, and a few (a mirror door and
  Imaginarium Theater's rest door among them) stay open after their quest as official leaves
  them.
- `relock_points` is the console's repair for an account `unlockmap` already reached: it only
  removes the points from `points`, so `is_point_unlocked` falls back to the config flag, and
  sends their ids, each once, in `locked_point_list` so the client drops them before the next
  login. Ok counts the unlock records it dropped, so a point never unlocked counts 0. It does
  not add them to `locked_points`, as official `lockPoint` does: 262 has no quest
  `UNLOCK_POINT` and no script unlock, so the client presumably shows it from Eula's running
  `ENTER_DUNGEON` step (1012204), and whether a locked point would still show there is a client
  question. Point 113 is opened by 37706 and locked for good by 2010151, so it belongs in the
  repair unless 37706 is finished and 2010151 is not; once 2010151 is done no step enters 1009
  any more, so the config lock shows the same as official's permanent one.
- Scene 3 (Teyvat) is unlocked on first login (agent; every other scene unlocks through quests).
- Teleport (`SceneTransToPointReq`, `PersonalSceneJumpReq`) is 032's: it checks
  `is_point_unlocked` and pushes `TransferPlayer` with `TransferDest::Point`.

### Map areas and marks

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MapAreas(BTreeSet<u32>);   // open map area ids (the fog of MapAreaConfigData)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapAreaState { Closed, Open }
/// Quest exec `CHANGE_MAP_AREA_STATE`; sends `MapAreaChangeNotify` on a change.
pub fn set_map_area(world: &mut World, player: Entity, map_area: u32, state: MapAreaState);
/// Opens every `MapAreaConfigData` row (the map fog) with one `MapAreaChangeNotify`; returns
/// how many opened. For 034's `unlockmap`.
pub fn open_all(world: &mut World, player: Entity) -> u32;

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct MapMarks(Vec<MapMark>);
#[derive(Clone, Debug, PartialEq)]
pub struct MapMark { pub scene_id: SceneId, pub name: String, pub pos: Vec3, pub kind: u32,
    pub monster_id: u32, pub from: u32, pub quest_id: u32, pub map_layer_id: u32 }

pub fn mark_map(world: &mut World, player: Entity, op: MarkOp) -> Result<(), Retcode>;
pub enum MarkOp { Add(MapMark), Modify { old: MapMark, new: MapMark }, Delete(MapMark), Get }
```

- `MapAreaConfigData` rows open when their `scenePointID` is unlocked (agent: the 7.2 rows pair
  each fog area with one point); `MapAreaChangeNotify` on change, `GetMapAreaRsp` on request.
- `MarkMapReq`: names up to `CONST_VALUE_MAP_MARK_MAX_LENGTH` (100) chars (`MARK_NAME_TOO_LONG`);
  at most `MAX_MAP_MARKS` marks (`MARK_OVERFLOW`), the named constant
  `pub const MAX_MAP_MARKS: usize = 350;` in `marks.rs` (human: the limit is server-side and 350
  is the client's maximum); a mark is matched for modify and delete by scene, position and kind
  (`MARK_NOT_EXISTS`). `Get` and every change send `AllMarkPointNotify { mark_list }`.

### Gadget chains (`scene_progress/chains.rs`)

Official `PlayerSceneComp`'s `gadget_chain_level_map_`, beside the scene points.

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GadgetChains(pub BTreeMap<u32, u32>);

/// Official `findGadgetChainLevel`; `None` for a chain without a record.
pub fn chain_level(world: &World, player: Entity, chain_id: u32) -> Option<u32>;
/// Official `setGadgetChainLevel`: clamped to `maxLevel`; `None` without a record or row.
pub fn set_chain_level(world: &mut World, player: Entity, chain_id: u32, level: u32,
    notify: ChainNotify) -> Option<u32>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainNotify { Send, Silent }
```

- On `Login`, official `initGagdetChain`: every `GadgetChainExcelConfigData` row (017) without a
  record gets one at its `initLevel` (0 when absent), and a record whose row is gone is dropped.
- The login burst at `RANK_SCENE` (600) sends `GadgetChainLevelUpdateNotify` with every record
  (official `notifyAllGadgetChainData`).
- `set_chain_level` writes `min(level, maxLevel)`; with `ChainNotify::Send` it sends the player
  `GadgetChainLevelChangeNotify` carrying every record, as official. It then emits
  `PlayerEventKind::GadgetChainLevelChanged { chain_id, old_level, level }` (official's
  `GadgetChainSetLevelEvent` and `EVENT_GADGET_CHAIN_LEVEL_CHANGE`), on every call, also when
  the level does not move.
- Saved as `SceneProgressCompBin.gadget_chains` (field 4) in `player-core/scene-progress`.
- Callers: 053's `GetChainLevel` and `SetChainLevel`, 069's `SET_GADGET_CHAIN_LEVEL` offering
  action and 055's `ADD_GADGET_CHAIN_LEVEL` item effect. 048's
  `INTERACT_ACTION_SET_GADGET_CHAIN_BUFF` (`gadget_interact_comp`) reads the scene owner's level
  through `chain_buff`. Official has more readers: 072's `WidgetWeatherWizard`
  (`onGadgetChainSetLevelEvent` sets the team value for chain 100005 that the shelter worktop
  check reads) and `WidgetLightStone` (reads a level); each reads `chain_level` or observes
  `GadgetChainLevelChanged`.
- 7.2 only: `SceneOwnerGadgetChainLevelNotify` (7.2 29077, recovered from the client: the level
  map at 11, `is_enter_world` at 3). `send_owner_levels(world, owner, guest)` sends the owner's
  levels with `is_enter_world` set; the game seam calls it on co-op's `PlayerJoinedWorld`, a
  guest's first scene init in the owner's world. The 7.2 client stores the map, and with the flag
  unset compares it against each scene gadget's chain and fires a level change; official 3.4 has
  no such message, so a resend to guests on an owner's level change is not built.
- Tests (`chains.rs`): `login_seeds_every_row_at_its_init_level_and_drops_removed_chains`,
  `set_chain_level_clamps_notifies_and_emits_the_change`,
  `set_chain_level_without_a_record_or_row_changes_nothing`,
  `the_login_burst_sends_every_chain_level`, and in `persist.rs`
  `gadget_chains_round_trip`.

### Dungeon records (`dungeon_records/`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct DungeonRecords {
    pub passed: BTreeSet<DungeonId>,
    pub daily: BTreeMap<DungeonId, u32>,          // enters today, reset by DailyRefresh
    pub weekly_boss: WeeklyBoss,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeeklyBoss { pub discounts_used: u32, pub last_discount: UnixMillis }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonOutcome { Success, Fail, Cancel }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode { Single, Multi }                 // official is_mp_mode of the run
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstPass { Yes, No }
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SettleRewards { pub first_pass: Vec<ItemCount> }

pub fn check_enter(world: &World, player: Entity, dungeon: DungeonId) -> Result<(), Retcode>;
/// Official `isCanMulEnter`; 071's matching and 050's candidate team answer `FAIL` on false.
pub fn can_multi_enter(world: &World, player: Entity, dungeon: DungeonId) -> bool;
pub fn settle(world: &mut World, player: Entity, dungeon: DungeonId, outcome: DungeonOutcome,
    mode: RunMode) -> SettleRewards;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeeklyBossRules {
    pub discount_claims: u32,                        // [0], 3
    pub discount_ratio: f32,                         // [1], 0.5
    pub world_groups: BTreeSet<(SceneId, GroupId)>,  // [2], "3:133002259"
    pub dungeons: BTreeSet<DungeonId>,               // dungeons of DUNGEON_ENTRY_TYPE_TRIAL entries
}
impl WeeklyBossRules { pub fn from_pack(data: &ResourcePack) -> Self; }
/// Pure: whether a boss chest in `dungeon` (or in the open world at `scene` and `group`) takes
/// the weekly discount.
pub fn is_weekly_boss_chest(rules: &WeeklyBossRules, dungeon: Option<DungeonId>, scene: SceneId,
    group: GroupId) -> bool;
pub struct WeeklyBossCost { pub resin: u32, pub discounted: bool }
pub fn weekly_boss_cost(world: &World, player: Entity, rules: &WeeklyBossRules,
    original_resin: u32) -> WeeklyBossCost;
pub fn count_weekly_discount(world: &mut World, player: Entity);
/// Official `fillDungeonEntryInfo` for each dungeon, in order.
pub fn entry_info(world: &World, player: Entity, rules: &WeeklyBossRules, dungeons: &[DungeonId])
    -> Vec<DungeonEntryInfo>;
/// Official `getTimeWeekDay(now, time offset)`: Monday 1 to Sunday 7, days start at the reset.
pub fn week_day(at: UnixMillis, rules: DailyRules) -> u32;
/// Official `getDungeonSetByRosterID`: the roster's pool for `now`, ascending; empty off a row.
pub fn roster_dungeons(data: &ResourcePack, roster_id: u32, now: UnixMillis, rules: DailyRules)
    -> BTreeSet<DungeonId>;
```

- `roster_dungeons` (`roster.rs`, for 053's `GetOpeningDungeonListByRosterId`): nothing for a
  missing row, an empty `rosterPool`, a `cycleTime` of 0 or a `now` before `openTimeStr` (read in
  `DailyRules`' zone); else pool `(whole cycles of cycleTime minutes since the open) % pools`,
  every id of it. `cycleType` is not read, as official.

- `check_enter`: the row exists (`FAIL`); `limitLevel` against the player level
  (`DUNGEON_ENTER_LEVEL_LIMIT`); `passCond` conds through 054's `cond::eval`; a positive
  `dayEnterCount` not reached (`DUNGEON_ENTER_EXCEED_DAY_COUNT`); `enterCostItems` payable is the
  seam's `check_cost`.
- `can_multi_enter` (official `PlayerDungeonComp::isCanMulEnter`, a predicate, so callers pick
  the retcode; official match and candidate team answer `FAIL`): false for an unknown dungeon;
  true for `involveType` `INVOLVE_ONLY_MULTIPLE` or `INVOLVE_SINGLE_MULTIPLE`; for
  `INVOLVE_DYNAMIC_MULTIPLE` true once the player passed it; false otherwise. 7.2 rows use only
  `INVOLVE_ONLY_SINGLE` and `INVOLVE_SINGLE_MULTIPLE`. Unit tested; no in-game check of its own,
  071's matched entry carries one.
- `settle` (Success only gives rewards): first pass inserts into `passed` and grants
  `firstPassRewardPreviewID` through 017's `reward::items` with `DUNGEON_FIRST_PASS`; emits
  `DungeonFinished { dungeon_id, outcome, first_pass }`. Statue drops are 050 and the seam.
- Weekly boss, the official rule (`PlayerSceneComp::fillWeeklyBossResinDiscountInfo`,
  `BossChestComp::isWeeklyBossChest`): the first `CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM[0]`
  (3) claims a week cost `ceil(base * [1])` (0.5, so 30 of 60 resin). `[2]` is a `;`-separated list
  of `scene_id:group_id` pairs naming the open-world weekly bosses (`isWorldWeeklyBossGroup`; 7.2
  lists scene 3, group 133002259). A boss chest takes the discount when its dungeon is under a
  `DUNGEON_ENTRY_TYPE_TRIAL` entry (`isWeeklyBossDungeon`), or, outside dungeons, when its scene and
  group are in that list: `is_weekly_boss_chest`, which 050 and 048 call through the seam for their
  boss chests. The week starts Monday at the daily reset time (`DailyRules`). A claim stamps the
  later of its old stamp and now, so a claim at a rewound clock counts for the later week.
- `entry_info` fills `DungeonEntryInfoRsp` per dungeon; the world part (which dungeons sit at the
  point) is 050's. 7.2's `DungeonEntryInfo` keeps only `dungeon_id`, `is_passed`,
  `next_refresh_time` and `weekly_boss_resin_discount_info`, so `left_times`, the start and end
  times and the boss chest numbers are not sent. As official: every entry carries its id and
  `is_passed`; a `DUNGEON_BOSS` row whose `serialId` names a `DungeonSerialConfigData` row adds
  `next_refresh_time` (the next Monday daily reset, in seconds); a weekly boss dungeon
  (`WeeklyBossRules::dungeons`) adds the discount info: the week's claims used, the claim limit,
  `ceil(takeCost * ratio)` (even once the claims run out) and `takeCost`. The seam passes the
  world owner, as official fills from the scene's owner. Unit tests on fixture rows: a passed and
  an unpassed dungeon, a boss dungeon's refresh time, a weekly boss's discount after one claim,
  a boss row without a serial row and a non-boss row (neither refreshes).
- World boss chest takes (M8, for 048's "World boss chests"; official `PlayerSceneComp`
  `scene_boss_chest_map_` and `total_boss_chest_take_num_`): `DungeonRecords::boss_chests`, per
  scene the time of its last take and the takes of each `(group, config)` chest, plus the total.
  `boss_chest_takes(world, player, scene, group, config)` is 0 once the scene's last take is in
  an earlier week (official `refreshAndGetBossChestTakeNum`, `isSameWeek` at the daily reset; a
  take stamped in a later week, which only a clock rewind leaves, holds through its own week);
  `count_boss_chest_take` clears a stale week, adds one, stamps the later of the old stamp and
  now (a take at a rewound clock keeps the later week's stamp), raises the total and emits
  `PlayerEventKind::BossChestTaken` (official `BossChestTakeEvent`, the open world's only). Saved
  in `DungeonRecordsCompBin` fields 5 and 6. Tests: the week reset, the total and event, the
  golden bytes and round trip.

### Collection hooks

Unlocks that a codex, achievement or watcher counts are `PlayerEvent`s and nothing else:
`SceneUnlocked`, `PointUnlocked`, `AreaUnlocked`, `MapAreaOpened`, `DungeonFinished`, plus 055's
`ItemsObtained` and 056's `AvatarObtained`. player-core keeps no codex state.

## Persistence

Three tags, scope `Player`, schema 1, each `changed_on_root` of its components:
`player-core/teams` (`Teams`), `player-core/scene-progress` (`SceneProgress`, `MapAreas`,
`MapMarks`) and `player-core/dungeon-records` (`DungeonRecords`). `player-core/scene-progress`
skips the points of a transient dungeon (017's `SceneRow::is_transient_dungeon`), which
official keeps on the dungeon instance.

```proto
message TeamCompBin {
  map<uint32, TeamPresetBin> presets = 1;
  uint32 current = 2;  repeated uint32 backup_order = 3;
  TeamPresetBin mp = 4;
  repeated uint32 lock_main_quests = 6;
}
message TeamPresetBin { repeated fixed64 avatars = 1; string name = 2; fixed64 last_current = 3; }
message SceneProgressCompBin {
  map<uint32, ScenePointsBin> scenes = 1;  repeated uint32 map_areas = 2;
  repeated MapMarkBin marks = 3;
}
message ScenePointsBin { repeated uint32 points = 1; repeated uint32 locked_points = 2;
  repeated uint32 areas = 3; bool unlocked = 4; repeated uint32 hidden = 5;
  repeated uint32 unhidden = 6; repeated uint32 forces = 7; }
message MapMarkBin { uint32 scene_id = 1; string name = 2; float x = 3; float y = 4; float z = 5;
  uint32 kind = 6; uint32 monster_id = 7; uint32 from = 8; uint32 quest_id = 9;
  uint32 map_layer_id = 10; }
message DungeonRecordsCompBin {
  repeated uint32 passed = 1;  map<uint32, uint32> daily = 2;
  uint32 weekly_discounts_used = 3;  fixed64 last_weekly_discount_ms = 4;
}
```

Official placement differs: points live per scene in the host-owned `SceneBin` inside `WorldBin`.
Here they belong to the player, since the human chose player-side progression and the guest's
points must survive visiting a host (agent). A guid in a preset that no longer resolves is dropped
on `Spawned` with a `warn!`. New fields get their lines in the crate's lock file (007, 010).

## Events and intents

Publishes `PlayerEvent` variants `TeamEdited`, `ActiveTeamChanged`, `CurrentAvatarChanged`,
`SceneUnlocked`, `SceneLocked`, `ForceChanged`, `PointUnlocked`, `AreaUnlocked`, `MapAreaOpened`,
`DungeonFinished` (mechanism 1; 032 copies the scene lock and force variants into 039's scene unlock
fact, mechanism 6). Consumes 041's `SceneInitFinished` through a 032 route to `notify_counters`
(mechanism 1). Writes shared `ActiveTeam`, `PropSources[Team]`, `GrantedAbilities[TeamResonance]`,
`GrantedTalents[TeamResonance]` (mechanism 3). Reads `WorldFacts`, `FieldAvatars` (mechanism 6,
written by 032). `check_setup`/`set_team`, `check_switch`/`switch_current`, `check_choose`/`choose`,
`is_point_unlocked`, `record_point`, `check_enter`, `settle` are steps of 032 transactions
(mechanism 5). Pushes no intents; teleports are pushed by 032.

## Packets

Handled here: `ChangeTeamNameReq`, `AddBackupAvatarTeamReq`, `DelBackupAvatarTeamReq` (the 7.2
custom teams), `ChangeMpTeamAvatarReq`, `GetScenePointReq`, `GetSceneAreaReq`, `GetMapAreaReq`,
`MarkMapReq`.
Handled by 032 with functions here: `SetUpAvatarTeamReq`, `ChangeAvatarReq`,
`ChooseCurAvatarTeamReq`, `UnlockTransPointReq`, `SceneTransToPointReq`, `PersonalSceneJumpReq`,
`DungeonEntryInfoReq`, `PlayerEnterDungeonReq`.
`SetUpAvatarTeamReq` in a Spiral Abyss level is refused with `IN_TOWER_LEVEL` (1531) before
the safe state check, as official `onSetUpAvatarTeamReq` (world-dungeon's `tower::in_level`,
official `isInTowerLevel`). Official `onChooseCurAvatarTeamReq` checks it after the safe state,
whose dungeon refusal (158) always comes first there, so that check is not built.

Sent: `AvatarTeamUpdateNotify`, `TeamResonanceChangeNotify`, `ScenePointUnlockNotify`,
`SceneAreaUnlockNotify`, `MapAreaChangeNotify`, `AllMarkPointNotify`, `TeamMoonPhaseChangeNotify`,
`TeamHexenzirkelChangeNotify`, `AvatarTeamAllDataNotify`. Login burst (after 056):
`AllMarkPointNotify`; the teams ride in 056's `AvatarDataNotify`; map areas are not
pushed, the client asks with `GetMapAreaReq` (agent). `PlayerWorldSceneInfoListNotify` is 039's.
Scene init: `TeamMoonPhaseChangeNotify`, then `TeamHexenzirkelChangeNotify`, as
`SceneInitFinished` subscribers (041 orders them).

Team change order (with 041 and 032): `AvatarTeamUpdateNotify`, `SceneTeamUpdateNotify`, entity
replace notifies, `TeamResonanceChangeNotify`, then `SetUpAvatarTeamRsp` (agent;
scene-team-before-replace follows Starlight (kitkat-multiverse) and AstaPS; to verify in-game).

## Data

Rows for 017, named in the 7.2 dump unless marked:

- `TeamResonanceExcelConfigData` (8 rows): `teamResonanceId`, `teamResonanceGroupId`, `level`,
  `<element>AvatarCount`, `cond`, `addProps`, `openConfig`, `paramList`.
- `MapAreaConfigData` (181 rows): `id`, `sceneID`, `scenePointID`, `areaID1`, `mapAreaState`.
- `DungeonEntryExcelConfigData` `type` (`DUNGEON_ENTRY_TYPE_TRIAL` names the weekly boss
  dungeons).
- `DungeonExcelConfigData` (2,426 rows): `id`, `sceneId`, `type`, `involveType`, `limitLevel`,
  `passCond`, `dayEnterCount`, `enterCostItems`, `firstPassRewardPreviewID`, `serialId`,
  `passRewardPreviewID`, `statueCostID`, `statueCostCount`; about 25 obfuscated keys not read.
- `DungeonPassExcelConfigData`, `DungeonEntryExcelConfigData` (`isDefaultOpen`, `satisfiedCond`).
- `DungeonSerialConfigData`: `maxTakeNum`, `takeCost` (the weekly boss original resin).
- Scene point configs (`BinOutput/Scene/Point`, 017's scene point table) for `areaId`, `tranPos`
  and `forbidSimpleUnlock` (present in 7.2).
- `ConstValueExcelConfigData`: `CONST_VALUE_TEAMNAME_MAX_LENGTH`, `CONST_VALUE_INIT_TEAM_AVATAR`,
  `CONST_VALUE_MAP_MARK_MAX_LENGTH`, `CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM` (all three
  values). The mark limit is the code constant, not `CONST_VALUE_MAP_MARK_PARAM`.
- `WorldAreaConfigData` (`elementType` for 056's traveler switch).
- `TeamCounterAvatars`: the moon phase avatars and Hexenzirkel passives come from 7.2 client
  tables (`TeamCounterAvatars::from_tables`, see the 11-19 22:18 progress line), no overlay.

## Tests

- `team/mod.rs`: `a_first_login_has_four_teams_with_the_traveler_in_team_one`,
  `the_first_team_is_not_written_over_an_existing_team`.
- `team/presets.rs`: `a_custom_team_takes_the_lowest_free_id`, `removing_a_team_that_is_not_a_backup_is_refused`,
  `a_team_of_five_is_refused`, `a_team_with_a_duplicate_avatar_is_refused`,
  `an_avatar_on_an_expedition_cannot_join_a_team`, `a_trial_avatar_cannot_join_a_preset`,
  `backups_take_the_lowest_free_id_up_to_twenty_teams`,
  `the_selected_backup_team_cannot_be_deleted`, `a_team_name_over_sixteen_chars_is_refused`.
- `team/active.rs`: `editing_the_selected_team_rewrites_active_team`,
  `editing_another_team_leaves_active_team_unchanged`,
  `the_co_op_team_applies_only_with_two_players`,
  `switching_to_the_current_avatar_is_refused`, `switching_updates_the_preset_last_current`,
  `an_equal_active_team_is_not_rewritten`, `current_avatar_is_the_guid_of_the_active_current`,
  `the_avatar_data_notify_carries_every_team_and_the_current_avatar`,
  `the_preset_last_current_is_the_active_current`,
  `an_avatar_missing_from_the_pack_is_kept_in_the_team_but_not_shown`,
  `choose_avatar_guid_stays_the_born_avatar_after_a_switch`,
  `an_unknown_current_team_falls_back_to_the_first`, `an_empty_current_team_gets_the_born_avatar`,
  `no_team_at_all_gives_team_one_with_the_born_avatar`,
  `repeated_and_surplus_guids_leave_the_team_on_spawn`,
  `a_player_without_avatars_has_no_active_team`,
  `a_preset_guid_that_no_longer_resolves_is_dropped_on_spawn`.
- `team/lock.rs`: `a_locked_team_refuses_setup_with_team_avatar_is_locked`,
  `unlock_releases_only_the_lock_of_its_own_quest`, `a_locked_team_still_allows_switching`.
- `team/counters.rs`: `counter_levels_count_only_listed_team_avatars`,
  `an_empty_overlay_gives_zero_for_both_counters`.
- `team/resonance.rs`: `two_pyro_avatars_activate_the_fire_resonance`,
  `four_different_elements_activate_protective_canopy`, `three_avatars_activate_nothing`,
  `one_resonance_per_group_is_active`.
- `scene_progress/mod.rs`: `recording_a_point_twice_returns_false_the_second_time`,
  `a_point_with_an_area_unlocks_the_area`, `get_scene_point_uses_the_belong_uid_records`,
  `a_locked_point_is_not_unlocked_until_unlock_point`, `lock_scene_emits_scene_locked`,
  `set_force_twice_with_one_state_emits_once`, `unhide_points_mirror_unlocked_points`,
  `unlock_all_includes_forbid_simple_unlock_points`, `unlock_all_sends_points_before_areas`,
  `unlock_all_leaves_a_door_listing_only_plot_dungeons_to_its_quest`,
  `a_quest_door_is_one_a_step_locks_or_whose_every_dungeon_is_story_or_a_step_goal`,
  `relock_points_counts_the_dropped_unlocks_and_announces_each_point_once`,
  `relock_points_changes_nothing_for_an_unknown_point_or_one_open_from_the_start`.
- `scene_progress/map_area.rs`: `open_all_opens_every_row_with_one_notify`.
- `scene_progress/marks.rs`: `a_mark_name_over_one_hundred_chars_is_refused`,
  `the_three_hundred_fifty_first_mark_is_refused`,
  `modify_and_delete_match_by_scene_position_and_kind`.
- `dungeon_records/mod.rs`: `the_first_pass_reward_is_granted_once`,
  `a_failed_run_records_nothing`, `the_daily_enter_count_resets_on_daily_refresh`,
  `the_first_three_weekly_boss_claims_cost_half`, `weekly_boss_cost_rounds_up`,
  `a_trial_entry_dungeon_chest_is_a_weekly_boss_chest`,
  `an_open_world_chest_in_a_listed_group_is_a_weekly_boss_chest`,
  `the_discount_group_list_parses_scene_and_group_pairs`, `the_weekly_counter_resets_on_monday`,
  `claims_at_a_later_clock_hold_through_their_own_week_after_a_rewind`,
  `a_dungeon_above_the_player_level_cannot_be_entered`.
- `persist.rs` files: `team_comp_bin_encodes_to_the_golden_bytes`,
  `teams_round_trip_with_their_active_team`, `an_empty_blob_loads_no_teams`,
  `scene_progress_round_trips_every_set`, `dungeon_records_round_trip`.

In-game checks live in `docs/CATALOGUE.md` (1, Account, login and the player, and 13, Co-op and
multiplayer) under the feature each proves:

- `team/`: ACC-180, ACC-181, ACC-182, ACC-183, ACC-187, ACC-190, ACC-191; the co-op share MP-22.
- `scene_progress/`: ACC-192, ACC-195, ACC-197; `unlockmap` ACC-229.
- `dungeon_records/`: ACC-204, ACC-205.

## References

- hk4e-sources: `gameserver/src/player/avatar/avatar_team.cpp`,
  `gameserver/src/player/avatar/player_avatar_comp.cpp` (`setUpAvatarTeam`,
  `checkAvatarTeamCanSetUp`, `checkAndAddBackupAvatarTeam`, `checkAndDelBackupAvatarTeam`,
  `getAvatarTeamWithTempAvatar`, `notifyTempAvatarTeam`),
  `gameserver/src/talent/team_resonance.cpp`,
  `gameserver/src/scene/player_scene_comp.cpp` (points, areas, marks, map areas),
  `gameserver/src/dungeon/player_dungeon_comp.cpp` (`enterDungeon`, `fillDungeonEntryInfo`,
  `getDungeonDailyRecord`, `getDungeonDurableRecord`, `getDungeonEnterCount`),
  `gameserver/src/scene/player_scene_comp.cpp` (`fillWeeklyBossResinDiscountInfo`,
  `refreshAndGetWeeklyBossResinDiscountNum`, `addWeeklyBossResinDiscountNum`),
  `gameserver/src/gadget/boss_chest_comp.cpp` (`isWeeklyBossChest`),
  `hk4e_data/src/txt_data_manual/ConstValueExcelConfig.cpp` (`rewriteWeeklyBossResinDiscountParam`,
  `isWorldWeeklyBossGroup`), `hk4e_data/src/txt_data_manual/DungeonEntryExcelConfig.cpp`
  (`isWeeklyBossDungeon`),
  `hk4e_proto/src/server_only/bin.server.pb.cc` (`AvatarTeamBin`, `PlayerSceneCompBin`,
  `SceneBin`, `PlayerDungeonCompBin`, `PlayerDungeonRecordBin`).
- Grasscutter: `src/main/java/emu/grasscutter/game/player/TeamManager.java`,
  `src/main/java/emu/grasscutter/game/player/TeamInfo.java`,
  `src/main/java/emu/grasscutter/game/player/PlayerProgressManager.java` (`unlockTransPoint`).
- AstaPS: `src/main/java/emu/grasscutter/game/player/TeamManager.java` (default and backup team
  counts, temporary and trial teams, `addNewCustomTeam`, `removeCustomTeam`),
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerAddCustomTeamReq.java`,
  `HandlerRemoveCustomTeamReq.java`, `src/main/java/emu/grasscutter/server/packet/send/
  PacketCustomTeamListNotify.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_avatar.proto`, `cmd_scene.proto`,
  `cmd_dungeon.proto`.
- animegamedata2: `ExcelBinOutput/TeamResonanceExcelConfigData.json`,
  `ExcelBinOutput/MapAreaConfigData.json`, `ExcelBinOutput/DungeonExcelConfigData.json`.

## Tasks

- [x] 017 rows for resonance (with the Hexenzirkel topics and `isAllowMapMarkPoint`).
- [x] 017 rows for dungeon (`dayEnterCount`, `enterCostItems`, `firstPassRewardPreviewID`) and
  dungeon entry.
- [x] 017 rows for map area and the constants above.
- [x] `team/facts.rs`: `WorldFacts` and `FieldAvatars` are built; hand 032 the fact writer
  contract for both.
- [x] `team/presets.rs`: tests, then presets, `init_first_team`, rename and backups; at M4 the
  custom team requests and `CustomTeamListNotify` once their messages are in base. Built:
  `crates/open-shen-player-core/src/team/presets.rs` and `team/mod.rs`; 7.2 has no custom team
  messages, its custom teams are the backup teams (11-19).
- [x] `team/active.rs`: tests, then mode resolution and the co-op team.
- [x] `team/active.rs`: overrides; hand 032 `check_choose` and `choose`. Built as `TeamMode` in
  `crates/open-shen-player-core/src/team/active.rs` (specified, quest lock, co-op, preset) with
  trial avatars appended, not an override stack (11-20); `src/open-shen-game/src/seam/team.rs` calls
  `choose_team`.
- [x] `team/resonance.rs`: pure tests, then `rebuild` (needs 056's `talent_cfg`).
- [x] `team/lock.rs`, `team/counters.rs`: tests, then code.
- [x] Insert `TeamCounterAvatars::from_tables` in `init_world`.
- [x] `scene_progress/`: tests, then marks and `MarkMapReq`, `open_all`, forces and the world
  scene lock.
- [x] `scene_progress/`: `AllMarkPointNotify` on every scene entry, login and same-scene
  teleports included (official `playerEnterScene`; the seam's `scene.rs` on `SceneInitFinished`).
- [x] `dungeon_records/`: tests, then records, `settle`, weekly boss with `WeeklyBossRules` and
  `is_weekly_boss_chest`; the predicate and `weekly_boss_cost` are public for 048.
- [x] `dungeon_records/`: `entry_info` for 032's `DungeonEntryInfoReq`, with 017's
  `DungeonSerialConfigData` rows and `DungeonRow::serial_id`.
- [x] `dungeon_records/`: 048 calls the weekly boss predicate and cost once its boss chest is
  built.
- [x] `dungeon_records/mod.rs`: `can_multi_enter` for 071.
- [x] `scene_progress/chains.rs`: tests, then gadget chain levels for 053's chain bindings.
- [x] Gadget chains: 069's `SET_GADGET_CHAIN_LEVEL` offering action and 055's
  `ADD_GADGET_CHAIN_LEVEL` item effect call `set_chain_level`.
- [x] Gadget chains: 048's `INTERACT_ACTION_SET_GADGET_CHAIN_BUFF` reads `chain_level`.
- [x] Gadget chains: 072's `WidgetWeatherWizard` (team value for chain 100005) reads
  `chain_level` and observes `GadgetChainLevelChanged`.
- [x] Gadget chains: 072's `WidgetLightStone` reads a level. Built: `light_stone::level` in
  feature-widget reads gadget chain 100003's `chain_level` (FEA-204).
- [x] Gadget chains: send `SceneOwnerGadgetChainLevelNotify` to a guest entering the world, once
  its 7.2 cmd id and fields are recovered from the client binary. Built: `send_owner_levels` in
  `crates/open-shen-player-core/src/scene_progress/chains.rs`, called from the game seam's
  `scene.rs`.
- [x] Persist entries with golden tests; record the in-game items.
- [x] M8 world boss chest takes ("Dungeon records"): `boss_chests`, its two functions, the event
  and fields 5 and 6; tests first.
- [x] `scene_progress/mod.rs`: `unlock_all` leaves plot doors out; `relock_points` for 034's
  `lockpoint`.
- [x] `scene_progress/mod.rs`: `unlock_all` leaves every quest door out (a step locks it, or each
  dungeon is a story one or a step's `ENTER_DUNGEON` goal); `relock_points` dedupes and counts
  the records it drops.

## Open questions

None.

## Progress

- [11-18-2026] (03:08:16) From 039 (world-scene core): stop sending
  `PlayerWorldSceneInfoListNotify`; 039 sends it once the 017 rows (`SceneTagRow` and the scene
  type, on `feat/resources-player-rows`) exist, and its `SceneUnlockFacts` writer waits for them.
- [11-18-2026] (03:52:10) M1 slice "active team only" built test-first, inside the crate only:
  `team/mod.rs` (`TeamId` with `FIRST`, the official `INIT_TEAM_ID`; `TeamPreset` with `avatars`
  and `last_current`; `Teams` with `presets` and `current`; `TeamRules` with `default_teams`
  only, default 4; `init_first_team`), `team/active.rs` (`active_avatars`, `write_active` for
  `Preset` mode only, `fill_avatar_data`, the `Spawned` drop of guids that no longer name an
  avatar of this player), `team/persist.rs` (`TEAMS`; `TeamPresetBin` fields 1 and 3,
  `TeamCompBin` fields 1 and 2). The active current is the preset's `last_current`, else its
  first avatar; `choose_avatar_guid` is the active current. The login burst needs no team packet
  of its own in M1: the team fields ride in `AvatarDataNotify`, and `CustomTeamListNotify` and
  `AllMarkPointNotify` wait for M4 and the scene progress part. Not built: `facts.rs`, modes
  other than `Preset` (co-op, overrides), events (`TeamEdited`, `ActiveTeamChanged`,
  `CurrentAvatarChanged`), preset names, backups, locks, counters, resonance, scene progress and
  dungeon records. In-game checks recorded unticked in `src/team/INDEX.md`.
- [11-18-2026] (04:29:42) Review fixes on the M1 slice, written into the design above. Correction to the
  entry above: `choose_avatar_guid` is not the active current but 056's `ChooseAvatar`, the born
  avatar, as official. Built: `write_active` and `avatar_team_map` resolve through 056's
  `by_guid`, so avatars the pack lacks and other players' guids never reach `ActiveTeam` or the
  client; the `Spawned` cleanup drops repeated guids and guids past the new `TeamRules.team_size`
  (4), then applies the official `init` fallbacks (no preset, unknown current team, a current team
  showing no avatar); `init_first_team` refuses to write over a team. `TeamRules` is not read from
  `[game.player.teams]` yet; its doc no longer says so. In-game: no new check, since the fallbacks
  need a hand-edited save.
- [11-18-2026] (12:13:57) From 041 (world-scene enter): the counter notifies arrive after the
  burst's last row (14, `SyncScenePlayTeamEntityNotify`) as `SceneInitFinished` subscribers, not
  between burst items 10 and 11 as the counter section says.
- [11-18-2026] (13:11:45) From 031 (`feat/game-seam-login`): `init_first_team` runs inside `set_born_data` before
  the scene entry, so `ActiveTeam` is set before `EnterSceneReadyReq`. The seam's `FieldAvatars`
  and `SceneUnlockFacts` writers wait for this plan's `FieldAvatars`, `SceneLocked`,
  `SceneUnlocked` and `ForceChanged`.
- [11-18-2026] (15:32:36) From 054's M1 slice: `team/facts.rs` built (`WorldFacts` with its
  single-player default, `of` and `in_mp`, and `FieldAvatars`); the module path above changed
  from `src/facts.rs` to match. No writer yet: 032 owns them, and must write `players: 1` when
  co-op ends instead of removing the component.
- [11-18-2026] (15:55:00) From 039 (`feat/world-scene-area-weather`): `GetScenePointReq` and
  `GetSceneAreaReq` are answered in world-scene's `area.rs` (official `SceneHandler`), not here:
  `belong_uid` the sender or a player in the world (0 means the sender only for the area request,
  as official), else `FAIL`; both answers echo `scene_id` and list nothing, since
  `scene_progress/` is not built. Once it is, the lists come from its records of `belong_uid`
  (official `getAllUnlockedPoint`, `getAllUnlockedArea`), through a fact or a seam function, and
  the Packets section's "Handled here" for these two moves to world-scene.
- [11-18-2026] (18:30:00) From 039's review fixes: a force removed from the scene unlock fact now
  goes out as `SceneForceLockNotify`, as official `lockForce`, not as an unlock notify.
- [11-19-2026] (04:57:06) M4 on `feat/player-team-progress`, waypoints and teleport first, then
  teams and map areas, all against official 3.4. Built:
  - 017: `ScenePoint` gains `area_id`, `gadget_id`, `unlocked`, `forbid_simple_unlock` and its
    trans point `type` (`TransPointType`); `MapAreaRow` with `MapAreaState` (`MistOpen`).
  - `scene_progress/`: `SceneProgress` per scene (points, locked points, level 1 areas),
    `is_point_unlocked` (official `Scene::isPointUnlocked`), `check_client_unlock` (official
    `unlockPointFromClient`), `unlock_point`, `unlock_area`, `unlock_all`, the
    `GetScenePointRsp` and `GetSceneAreaRsp` fills and `map_areas`; persisted as
    `player-core/scene-progress`.
  - `team/presets.rs`: `set_up_team`, `choose_team`, `change_avatar` (official
    `checkChangeCurAvatar` with the `CONST_VALUE_CHANGE_AVATAR_CD` cooldown), `add_backup` and
    `del_backup` with `AvatarTeamAllDataNotify`; `Teams.backup_order` is saved (field 3) and sent
    in `AvatarDataNotify`.
  - The seam answers `UnlockTransPointReq`, `SceneTransToPointReq`, `PersonalSceneJumpReq`,
    `GetScenePointReq`, `GetSceneAreaReq` (moved out of world-scene's `area.rs`),
    `GetMapAreaReq` and the five team requests; avatar life comes from world-combat.
  - Protocol: 7.2 ids for `AddBackupAvatarTeamReq`/`Rsp` and `GetMapAreaReq`, and
    `AvatarTeamAllDataNotify.cur_avatar_team_id`.

  Corrections to the design above, from official 3.4:
  - Areas never unlock from a point's `areaId`; quests, GM and `TransPointReward` do.
  - Map areas start from `mapAreaState == MistOpen`, not from `scenePointID`; only quest exec
    `CHANGE_MAP_AREA_STATE` changes them.
  - Statues (`TOWER` points) refuse `UnlockTransPointReq` (-1) and unlock through quests.
  - The 7.2 custom teams are the backup team messages; there is no `AddCustomTeamReq`,
    `RemoveCustomTeamReq` or `CustomTeamListNotify`. Official holds at most 10 teams (backup ids
    5 to 10, `generateBackupTeamId`), not AstaPS's 20.
  - `ChooseCurAvatarTeamReq` fields the team's first avatar that passes `checkChangeCurAvatar`,
    not `last_current`, and sends no `AvatarTeamUpdateNotify`.
  - Team checks take avatar life as a closure from the seam rather than 043 through 032, and the
    check/commit pairs are single calls.

  Not built:
  - `ChangeTeamNameReq`: `TeamNameMaxLength` has no 7.2 constant.
  - `MarkMapReq` and `AllMarkPointNotify`: official keeps a set per scene allowed by the scene
    row's map mark flag, refuses 514 for an illegal or empty-name add, 519 past
    `CONST_VALUE_MAP_MARK_MAX_LENGTH` (100), 516 at the total count limit (350 per the human
    note), 515 for a repeat, 517 for a missing mark, 552 for a scene without marks, 518 for an
    unknown op, and answers with every mark after a success.
  - Map area changes and `MapAreaChangeNotify` (no quest exec calls them yet), `open_all` and
    034's `unlockmap`.
  - The co-op team, overrides, quest team locks, trial avatars, team counters, resonance,
    dungeon records, waypoint rewards, statue healing, personal jump open hours, the dungeon
    quit point and `ChangeAvatarReq.is_move`.
  - In co-op, set up and choose rewrite `ActiveTeam` like solo; official leaves the scene team
    alone and switches only inside the on-field share.
- [11-19-2026] (05:33:45) Review fixes on the M4 build, all against official 3.4 unless marked:
  - `SceneTransToPointReq` into another scene needs a world or room scene (official
    `jumpToScene`); point 0 there is its born spot, a dungeon is `FAIL`.
  - A waypoint out of reach answers `DISTANCE_LONG` (520), not world-scene's `POINT_TOO_FAR`.
  - `GetScenePointRsp.belong_uid` names the owner of the list: with 0 the 7.2 client draws no
    waypoint or statue (AstaPS, from live 7.2 sessions; 3.4 leaves it unset).
  - `AvatarTeamAllDataNotify.cur_avatar_team_id` carries the current team (3.4 has no such
    field; AstaPS sets it on 7.2).
  - `choose_team` passes over preset guids the pack hides, as `write_active` does.
  - `ChangeAvatarReq` needs the avatar on the field (official `isMyAvatarInSceneTeam`), so a
    co-op player switches only inside their share.
  - Built `ChangeTeamNameReq`, `rename` and `TeamPresetBin.name` (field 2), with
    `TeamRules.name_max_chars` from `CONST_VALUE_TEAMNAME_MAX_LENGTH` (16 in 7.2). Correction to
    the entry above: the constant is in the 7.2 const values.
  - `ScenePointsBin` is numbered `points` 1, `locked_points` 2, `areas` 3, as built; the
    Persistence section now gives the unbuilt fields 4 to 7.
  - `LastAvatarChange` stays unsaved: official saves it (`PlayerAvatarCompBin`), but a relog
    outlasts the one-second cooldown.

  Not built:
  - Statues of The Seven: `TOWER` points refuse `UnlockTransPointReq` as official, and nothing
    else unlocks them yet (official: quests and `GadgetInteractComp::interact`), so the seam
    teleport check covers ordinary waypoints only.
  - In co-op, set up and choose still rewrite `ActiveTeam`; official stores the team and leaves
    the scene team alone while in MP mode. Nothing sets the world to MP mode yet, and the resync
    when co-op ends is undecided, so it waits for the co-op team.
  - `PointUnlocked` has no consumer, so the quest contents `QUEST_CONTENT_UNLOCK_TRANS_POINT` and
    `QUEST_CONTENT_UNLOCK_ANY_TRANS_POINT` never advance (player-quest).
- [11-19-2026] (06:24:30) From 032 and 043 on `fix/game-revive-team-switch`: `replace_current`
  in `team/presets.rs`, official `replaceWithAliveAvatar`'s switch. It sets the current preset's
  `last_current` and rewrites `ActiveTeam` with no life check and no `LastAvatarChange`, since
  official sets `cur_avatar_ptr_` without `last_change_avatar_time_`; an avatar off the active
  team is `FAIL`. The seam uses it after a death with others alive and for the entry revive's
  swap.
- [11-19-2026] (15:05:17) On `feat/script-m5-scene-calls` for 053's scene point bindings: `set_point_hidden`
  (`PointVisibility`, official `hidePoint` and `unhidePoint`: the point leaves the other set,
  then `ScenePointUnlockNotify` with `hide_point_list` or `unhide_point_list` to the world),
  `lock_point` (official `PlayerSceneComp::lockPoint`: false without a point config, else the
  unlock record gives way to a lock and `locked_point_list` goes out, which 7.2 drops) and
  `unfreeze_group_limit` (official `Scene::unfreezeGroupLimit`: false without a point config,
  `UnfreezeGroupLimitNotify` to the player only the first time). `ScenePoints` gains `hidden`,
  `unhidden` and `group_unlimit`, saved as `ScenePointsBin` fields 4 to 6 (official `SceneBin`
  17, 18 and 11), and `GetScenePointRsp` lists all three. Tests seen failing on `todo!()`.
- [11-19-2026] (15:31:01) On `feat/script-m5-scene-calls`, review fix: the `player-core/scene-progress` save
  leaves out the `ScenePoints` of a transient dungeon scene (test
  `a_transient_dungeons_points_are_not_saved`, seen failing first). They stay in memory until
  logout, so a second run of that dungeon in one login still sees them; clearing them when the
  dungeon despawns needs a world-scene despawn hook from a crate above both (not built).
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the
  `TeamCounterAvatars` lists. Moon phase avatars are the groups `FeatureTagGroupExcelConfigData`
  tags with 2001 (`MOON_PHASE_CONST_VALUE_FEATURE_TAG_ID`), Hexenzirkel avatars the twelve
  `HexenzirkelTopicExcelConfigData` `avatarId`s (044's line). Both notifies still lack a 7.2 cmd id,
  a protocol gap (009's line).
- [11-20-2026] (00:45:10) Human answer applied on `fix/player-core-answer-batch`: the backup team
  limit is 20 teams in all (7.x), not official 3.4's 10; `TeamRules.max_teams` defaults to 20, so
  backup ids run 5 to 20. The 04:57:06 correction's 10-team limit is replaced. Test
  `backups_take_the_lowest_free_id_up_to_twenty_teams`; no new in-game check.
- [11-20-2026] (01:35:37) Review fix on `fix/player-core-answer-batch`: `[game.player.teams]` is
  read. Design: player-core gains `TeamLimits { default_teams, max_teams }` (4 and 20); the
  game's `WorldPreset` inserts it from the section, and `init_world` builds `TeamRules` from the
  7.2 constants with those two limits laid over them; `load_config` refuses `default_teams` 0 and
  `max_teams` below `default_teams`. Tests
  `a_world_takes_the_pack_constants_under_the_preset_team_limits`,
  `a_preset_world_carries_the_team_limits` and
  `the_team_section_refuses_no_formal_team_and_fewer_teams_than_formal`, seen failing on
  `todo!()`. The 20-team in-game check is now recorded on `presets.rs` in `src/team/INDEX.md`, and
  a `max_teams = 10` check on `preset.rs` in the game's index.
- [11-20-2026] (01:47:08) Review fix on `fix/player-core-answer-batch`: `load_config` refuses a
  `default_teams` other than 4, since official `isFormalTeam` fixes the formal teams at 4 and saves
  are never migrated. Test
  `the_team_section_refuses_other_than_four_formal_teams_and_fewer_teams_than_formal`, seen
  failing first. The team-limit in-game checks now expect 16 custom teams (20 in all) and, at
  `max_teams = 10`, six custom teams accepted and the seventh refused. The backup retcodes above
  now match `presets.rs`.
- [11-20-2026] (02:31:16) `scene_progress::lock_points` locks a list in order and sends one
  `ScenePointUnlockNotify` with `locked_point_list`, nothing when a point lacks a config (official
  `PlayerSceneComp::lockPoint(scene, list, is_notify)`); `lock_point` is its one-point form. The
  quest `LOCK_POINT` exec calls it.
- [11-20-2026] (02:40:00) Trial team design on `feat/player-core-trial-avatars`, official 3.4
  (`getAvatarTeamWithTempAvatar`, `notifyTempAvatarTeam`, `syncCurAvatarTeamToSceneTeam`),
  correcting `OverrideSource::Trial` above: official appends the temp (trial) avatars to the
  selected team instead of pushing an override. `write_active` writes the preset's avatars,
  minus those sharing an avatar id with a trial avatar, then the trial avatars in guid order;
  the current avatar is the preset's `last_current` when it is in that list, else the first.
  Granting sets `last_current` to the trial avatar (official sync with the trial as target);
  a `last_current` naming a trial avatar is dropped on `Spawned` with the other strays.
  `fill_avatar_data` fills `temp_avatar_guid_list`; `change_avatar` and the seam's field check
  find trial avatars too, so the player can switch to one. Presets still take formal avatars
  only. Not built: `TeamMode`, the co-op team and other overrides, the quest lock team.
- [11-20-2026] (02:51:05) Trial team built as designed above on `feat/player-core-trial-avatars`:
  `write_active` appends the trial avatars, `lead_with` makes a granted one current,
  `fill_avatar_data` fills `temp_avatar_guid_list`, and `change_avatar` with the game seam's
  field check accept a trial avatar. `TeamMode` stays unbuilt; nothing needs it yet.
- [11-20-2026] (03:38:02) Trial team review fixes on `feat/player-core-trial-avatars`: `set_up_team`'s
  `AvatarTeamUpdateNotify` and every `AvatarTeamAllDataNotify` carry
  `temp_avatar_guid_list` (official `notifyAvatarTeam` and `notifyAvatarTeamAllData`);
  `set_up_team` finds a trial current avatar and lets it lead a current team it is not listed
  in (official `setUpAvatarTeam` with `temp_avatar_guid_set_`); a removed leading trial
  avatar's `last_current` moves to the new lead, the team's first (`write_active_without`).
- [11-20-2026] (06:36:32) From 056 (`feat/player-core-gain-avatar-on-use`): `presets.rs` has
  `takes_new_avatar` and `append_to_current`, official `addAvatar`'s `enter_saved_team`. When
  `lock.rs` is built, `is_locked` (and the trial lock team) must make `takes_new_avatar` answer
  false, as official skips the join while `quest_lock_team_avatar_guid_vec_` or
  `lock_team_avatar_guid_vec_` holds anyone.
- [11-20-2026] (06:58:34) Map areas for 059's `CHANGE_MAP_AREA_STATE`, as official `changeMapAreaInfo`
  and `initMapAreaInfoOnLogin`, each test seen failing first: `MapAreas` holds only the areas a
  quest changed, saved as `SceneProgressCompBin.map_areas` (field 2); `map_areas` lays them over
  the `MistOpen` rows for login and `GetMapAreaRsp` (the world owner's, so a guest sees the
  host's map); `change_map_area` needs a `MapAreaConfigData` row and sends `MapAreaChangeNotify`
  to the world. `set_points_hidden` moves a list of points with one `ScenePointUnlockNotify` for
  `HIDE_SCENE_POINT` and `UNHIDE_SCENE_POINT`. `open_all` is still not built.
  Contract changes against the design above, for this plan's owner to fold in: `MapAreas` is
  `BTreeMap<u32, bool>` in `mod.rs` (no `map_area.rs`), holding only quest-changed areas;
  `set_map_area(.., MapAreaState)` is `change_map_area(world, player, area: u32, open: bool) ->
  bool` (a row needed, notified even when unchanged); `set_points_hidden(world, player, scene,
  &[PointId], PointVisibility)` sits beside `set_point_hidden`.
- [11-20-2026] (16:32:47) From 032 (`feat/game-seam-world-facts`): the seam's `facts.rs` now
  writes `WorldFacts` and `FieldAvatars`; `FieldAvatars` follows world-scene's `SceneTeamChanged`
  (and `SceneInitFinished`), not `ActiveTeamChanged` or `CurrentAvatarChanged`. `WorldFacts`
  gained `world_mp`, folded into `in_mp()`, so a home owner or a matched host alone reads co-op.
- [11-20-2026] (17:30:00) Design on `feat/player-core-team-scene-progress`, each part official 3.4
  unless marked, correcting the design above where they differ:
  - 017 (`excel/scene.rs`, `SceneTables`): `TeamResonanceRow` (`teamResonanceId`,
    `teamResonanceGroupId`, `level`, the seven `<element>AvatarCount`, `cond` as
    `TeamResonanceCond`, `openConfig`, `paramList`, `minTotalPromoteLevel`, absent in 7.2 so 0);
    `HexenzirkelTopicRow` keyed by `avatarId`; `SceneRow.is_allow_map_mark_point`
    (`isAllowMapMarkPoint`, 12 rows in 7.2). 7.2 rows carry no `addProps`, so resonance writes
    no `PropSources[Team]`.
  - `team/resonance.rs`: `active_resonances(rows, field)` is official
    `getSatisfiedTeamResonances`: elementless avatars do not count, fewer than four counted
    gives none, a group holds when every listed count is met (and, for
    `TEAM_RESONANCE_COND_ALL_DIFFERENT`, no element twice), and the group's row is the highest
    `minTotalPromoteLevel` at or under the field's summed promote levels. `rebuild` runs in the
    react schedule when `FieldAvatars` changes: every field avatar gets
    `GrantedTalents[TeamResonance]` (open config and `paramList`) and
    `GrantedAbilities[TeamResonance]` (the config's `AddAbility` names), every other avatar loses
    them. An avatar's element is its current depot's energy skill `costElemType`.
    `TeamResonanceChangeNotify` is not sent: the 7.2 dump's `AvatarTeamResonanceInfo` lacks the
    add and del lists (protocol gap).
  - `team/lock.rs`, replacing `TeamLockBy`: official keeps one quest lock team per player,
    unsaved (`quest_lock_team_avatar_guid_vec_` is in no bin). `QuestTeamLock(Vec<Guid>)`;
    `lock_avatar_ids(world, player, &[AvatarId])` is `lockTeamAvatarByQuest` (each id names the
    formal avatar, the player's trial avatar of that id when there is no formal one or it
    outweighs it, else the born avatar; repeats dropped; none is `FAIL`), `lock_guids` the
    trial grants' form, `unlock(world, player) -> bool` (`unlockTeamAvatarByQuest`, false
    without a lock) and `is_locked`. While locked, `ActiveTeam` is the lock team led by its first
    avatar; the dead are not revived (no `ReviveAvatar` executor yet).
  - `team/active.rs`: `TeamMode { Preset(TeamId), Mp, QuestLock }` and `mode`, in that
    priority: quest lock, then the co-op team while `WorldFacts::in_mp`, then the preset.
    Official stores no co-op team; `ChangeMpTeamAvatarReq` writes the scene team share. Here
    `MpTeam(Vec<Guid>)`, unsaved, is that share: `set_mp_team(world, player, guids, current,
    allowed, alive)` is `onChangeMpTeamAvatarReq` (not in co-op or more than `min(allowed, 4)`
    is `FAIL`, a current avatar not listed `AVATAR_NOT_EXIST_IN_TEAM`, then the formal, field and
    switch checks of `presets.rs`); a moved lead starts the switch cooldown, as official
    `changeCurAvatar` does. Leaving co-op drops `MpTeam`. Each mode keeps its own lead
    (the 18:45:28 review fixes below).
  - `team/counters.rs`: `TeamCounterAvatars` from 7.2 tables (moon phase: avatar ids whose
    feature tag group holds 2001; Hexenzirkel: the topic rows' avatars), inserted by
    `init_world`, and `counter_levels`. No notify: neither has a 7.2 cmd id.
  - `scene_progress/`: `ScenePoints.unlocked` and `forces` (unlocked force ids), saved as
    `ScenePointsBin` 7 and 8. `unlock_scene` and `lock_scene` (`unlockPlayerWorldScene`,
    `lockPlayerWorldScene`): a `SCENE_WORLD` row is needed and scene 3, the main world scene,
    cannot be locked, else false; the same state again is true and emits nothing; a change
    emits `SceneUnlocked` or `SceneLocked`. `set_forces(.., &[u32], ForceState)` (`lockForce`,
    `unlockForce` over the list) emits `ForceChanged` per change; the force config check is not
    built, the 7.2 pack has no scene config. `open_all` opens every `MapAreaConfigData` row not
    open with one `MapAreaChangeNotify` and returns how many.
  - `scene_progress/marks.rs`: `MapMarks(Vec<MapMark>)`, saved as
    `SceneProgressCompBin.marks` (3, `MapMarkBin`); `mark_map(world, player, MarkOp)` is
    `onMarkMapReq` without the word filter: an add or modify name past
    `CONST_VALUE_MAP_MARK_MAX_LENGTH` is `MARK_NAME_TOO_LONG`, a bad char `MARK_NAME_ILLEGAL`
    (an empty name passes, as official); a scene whose row does not allow marks is
    `MARK_INVALID_SCENE_ID`; an add at `MAX_MAP_MARKS` (350) is `MARK_OVERFLOW`, an exact repeat
    `MARK_ALREADY_EXISTS`; delete and modify match the whole mark exactly (official compares the
    serialised message), else `MARK_NOT_EXISTS`; success answers every mark in `MarkMapRsp`.
    `notify_all_marks` sends `AllMarkPointNotify`; official sends it on every scene entry, login
    included (`playerEnterScene`). `isDeleteMapMarkPoint` is
    obfuscated in 7.2 and not read.
  - Tests: resonance (`two_pyro_avatars_activate_the_fire_resonance`,
    `four_different_elements_activate_protective_canopy`, `three_avatars_activate_nothing`,
    `one_resonance_per_group_is_active`, `rebuild_grants_the_resonance_talent_to_field_avatars_only`),
    lock (`a_quest_lock_team_replaces_the_active_team`, `unlock_restores_the_selected_team`,
    `a_lock_id_without_an_avatar_takes_the_born_avatar`, `a_locked_team_still_allows_switching`),
    active (`the_co_op_team_applies_only_in_co_op`, `a_co_op_team_past_the_share_is_refused`,
    `leaving_co_op_drops_the_co_op_team`), counters
    (`counter_levels_count_only_listed_team_avatars`,
    `the_counter_lists_come_from_the_feature_tags_and_topics`), scene progress
    (`lock_scene_emits_scene_locked`, `the_main_world_scene_cannot_be_locked`,
    `set_force_twice_with_one_state_emits_once`, `open_all_opens_every_row_with_one_notify`,
    `scene_progress_round_trips_every_set`), marks
    (`a_mark_name_over_one_hundred_chars_is_refused`, `the_three_hundred_fifty_first_mark_is_refused`,
    `modify_and_delete_match_the_whole_mark`, `a_scene_without_marks_is_refused`), the seam's
    quest lock refusal. In-game: resonance, team lock, co-op team, map pins, scene lock.
- [11-20-2026] (17:46:02) Built as designed above on `feat/player-core-team-scene-progress`, with
  these differences:
  - `TeamCounterAvatars` is not inserted by `init_world`: nothing reads it yet, and building it
    needs the ability area, which the player-core test worlds lack. Left as an open task.
  - `ChangeMpTeamAvatarReq` is handled in the seam's `team.rs` with world-scene's
    `allowed_avatars`; official runs no safe state check for it. `check_safe_state` refuses a
    quest lock with `IS_IN_LOCK_AVATAR_QUEST` after the transfer check; `IS_IN_LOCK_AVATAR` (the
    other lock team) is not built. The seam's quest lock refusal has no unit test (the seam has
    no team harness); it is an in-game check.
  - `scene_points` and `lock::locked_guids` are public for 059's exec tests.
  - The save proto gains `ScenePointsBin.unlocked` (7), `unlocked_forces` (8) and
    `SceneProgressCompBin.marks` (3, `MapMarkBin`).
  - Not built, outside this change: the seam's `SceneUnlockFacts` writer for `SceneUnlocked`,
    `SceneLocked` and `ForceChanged`; `AllMarkPointNotify` on scene entry; the parent cancel
    unlock (`ParentQuest::setIsLockTeam`); reviving dead lock avatars (no `ReviveAvatar`
    executor); `takes_new_avatar`'s quest lock check in `presets.rs`; the co-op wiring under
    `coop/`.
- [11-20-2026] (18:45:28) Review fixes on `feat/player-core-team-scene-progress`, official 3.4,
  replacing the lead and mark notes above:
  - Leads: `QuestTeamLock { guids, lead }` and `MpTeam { avatars, lead }` keep their own lead;
    locking and `set_mp_team` no longer touch the preset's `last_current`. `change_avatar` and
    `replace_current` go through `set_lead` (official `changeCurAvatar`): the lock or co-op lead,
    plus the preset's `last_current` when the preset or the trials list the avatar, never in
    co-op. `unlock` leads with the first preset or trial avatar passing `check_change_current`
    (official `unlockTeamAvatarByQuest`, without its revive) and writes it as `last_current`.
  - Co-op: `mode` is `Mp` whenever `WorldFacts::in_mp`; co-op starts on a snapshot of the
    selected team (`follow_world_facts`), so `set_up_team` and `choose_team` leave the field
    alone, as official `setUpAvatarTeam` and `onChooseCurAvatarTeamReq` skip
    `syncCurAvatarTeamToSceneTeam` in mp mode.
  - A lock or co-op list with no avatar left (its trial removed) falls back to the selected
    team with its trials, as official `delTrialAvatar`; the lock itself stays until unlocked.
  - Resonance: trial avatars are neither counted nor granted (official skips
    `AVATAR_TYPE_TRIAL`); `rebuild` also runs when a field avatar's `AvatarDepots` or
    `AvatarCore` changes (official `changeSkillDepotId` and the promote paths); the active ids
    sit in `TeamResonances` and fill `team_resonance_list` of `AvatarInfo` and
    `SceneAvatarInfo` (scope widened to `avatar/info.rs` for this).
  - Marks: `MapMark` compares positions by bits, as official's serialised compare, so a NaN pin
    matches; the seam's `scene.rs` sends `AllMarkPointNotify` on every `SceneInitFinished`
    (the 19:37:57 fixes below).
  - Outside the brief: `a11fdd24` left world-scene's test fixture without the new `SceneRow`
    column; `e403cb07` defaults it in `crates/open-shen-world-scene/src/testing.rs`.
- [11-20-2026] (19:37:57) Second review fixes on `feat/player-core-team-scene-progress`, official
  3.4:
  - Co-op sync: official `unlockTeamAvatarByQuest`, `setUpTrialAvatarInTeam` and
    `delTrialAvatar` call `syncCurAvatarTeamToSceneTeam` without an mp check. `lead_with` (trial
    grants) and `unlock` now replace `MpTeam` in co-op with the selected team and its trials,
    led by the target, so the co-op lead never names a guid outside its list. `delTrialAvatar`'s
    co-op sync is not built.
  - Resonance: `rebuild` requests one more react pass when a list changes, and world-scene's
    `sync_team_resonance` resends `SceneTeamUpdateNotify` to the world when an on-field avatar's
    `team_resonance_list` differs from `ShownResonances` (scope widened to world-scene's
    `info.rs` and `plugin.rs`). Official also sends `TeamResonanceChangeNotify`, left unsent
    because the 7.2 message is trimmed.
  - Marks: `AllMarkPointNotify` follows `SceneInitFinished`, so same-scene teleports get it too,
    as official `sceneInitFinish` runs `playerEnterScene` on every `SceneInitFinishReq`.
- [11-21-2026] (00:46:17) `dungeon_records/` built after official 3.4 over the plan: `settle` counts a daily
  success only, grants the first pass outside co-op only (`RunMode`), and enforces neither
  `dayEnterCount` nor `enterCostItems` (3.4 reads neither); `check_enter` is the level limit.
  `WeeklyBossRules::from_pack` builds on demand (the pack cannot say whether the dungeon area is
  loaded), and `weekly_boss_cost` takes the resin count and returns `WeeklyBossCost`. No 7.2
  first pass reward has a reward row
  ([079#dungeon-first-pass-rewards](079_SERVER_DATA.md#dungeon-first-pass-rewards)).
  `on_statue_claimed` is not built: official counts a weekly discount in `BossChestComp`, never
  on a statue claim, so 048's boss chest calls `count_weekly_discount`. `can_multi_enter`, the
  `passCond` conds and `entry_info` are not built.
- [11-21-2026] (02:01:25) The dungeon records sketch and the `DungeonRecordsCompBin` sketch above
  now match the built code (`last_discount`, `Cancel`, `RunMode`, no stats, no statue claim or
  `entry_info`); the weekly boss in-game check is on `weekly_boss.rs` in the dungeon records index.
- [11-21-2026] (02:25:57) The sketch keeps the unbuilt `can_multi_enter` (071) and `entry_info`
  (waits for `DungeonEntryInfoReq`'s 7.2 id) signatures, each marked not built.
- [11-21-2026] (03:05:43) `dungeon_records/entry.rs` built: `entry_info(world, player, rules, dungeons)` takes the
  `WeeklyBossRules` like `weekly_boss_cost`; tests on fixture rows for the pass flag, a boss
  dungeon's next Monday reset, a weekly boss's discount after one claim and the rows that
  refresh nothing. `can_multi_enter` stays unbuilt: 071 does not exist yet, so what it needs is
  not settled.
- [11-21-2026] (03:45:28) `dungeon_records::week_day` (official `getTimeWeekDay` with the daily
  reset as the time offset, `DailyRules`' UTC offset as `gmtoff`), which picks the day's daily
  domains for 050's `entry::dungeons_at`; tests at the Monday reset, the minute before it, a
  Saturday noon and a UTC+8 region.
- [11-21-2026] (19:38:25) From 032 (`fix/game-scene-unlock-facts`): the seam's `SceneUnlockFacts`
  writer, listed above as not built, is built in `seam/facts.rs`. It copies `SceneProgress`
  through the new `SceneProgress::iter` on `Spawned`, `SceneUnlocked`, `SceneLocked` and
  `ForceChanged`.
- [11-21-2026] (19:44:39) Scene specified avatars, designed in 044's 19:20:00 line: `team/specified.rs`
  holds `SpecifiedTeam` (unsaved) as `TeamMode::Specified`, ranked above `QuestLock`, set at
  `SceneInitFinishReq` before the field is placed. A quest lock or unlock after entry drops it, as
  official replaces the scene team at once; the seam refuses team changes with 159 while the
  current scene row lists specified avatars.
- [11-21-2026] (21:58:07) On `feat/script-dungeon-tower-bindings`: `dungeon_records::roster_dungeons`
  (`roster.rs`, official `getDungeonSetByRosterID`) for 053's `GetOpeningDungeonListByRosterId`;
  three tests seen failing on `todo!()` first.
- [11-21-2026] (22:38:13) From 058 (`fix/resources-statue-quest-accept`): statue `TOWER` points now
  unlock through main 303's quest finish execs (`QUEST_EXEC_UNLOCK_POINT`, `UNLOCK_AREA`) once
  35205 is finished, which the "Not built" note above predates (058's and 079's 11-21-2026
  entries).
- [11-21-2026] (23:31:17) On `feat/script-world-records-bindings`: gadget chain levels (`scene_progress/chains.rs`,
  official `PlayerSceneComp`'s chain map) as designed under "Gadget chains": the `Login` seeding,
  the login burst notify at 600, `set_chain_level` with its notify and `GadgetChainLevelChanged`,
  and `SceneProgressCompBin.gadget_chains`; five tests seen failing on `todo!()` first.
- [11-22-2026] (04:23:02) Design, for 051's char amusement lending
  (`feat/script-multistage-char-amusement-bindings`): `specified::set_scene_team(world, player,
  guids)` is official `setSceneTeamAndAddToScene` for guids already held (trial ones included): a
  non-empty list becomes `SpecifiedTeam` led by its first guid, an empty one drops it, then
  `write_active`. World-scene's `joining` hook runs `enter_scene` first, so the seam's own hook
  sets it again after a char amusement entry. Test: the team holds exactly the list, then the
  preset after an empty one.
- [11-22-2026] (04:36:32) `specified::set_scene_team` built as designed above; its test seen
  failing on `todo!()` first.
- [11-22-2026] (11:11:42) Task boxes synced with main: `team/presets.rs` and the `team/active.rs`
  overrides ticked (`crates/open-shen-player-core/src/team/{presets,active}.rs`). Left open: the
  017 task, since `MapAreaRow` is built (`crates/open-shen-resources/src/excel/scene.rs`) but
  nothing reads `CONST_VALUE_INIT_TEAM_AVATAR`;
  `TeamCounterAvatars::from_tables` is still never inserted; 048 does not call the weekly boss
  predicate; `can_multi_enter` is not built; the gadget chain consumers (only 053's `fns/chain.rs`
  calls `set_chain_level`); the persist and full gate task. Docs only.
- [11-22-2026] (17:42:19) On `feat/player-core-team-override-stack`, for 062's settle pop: not
  built, since official 3.4 has no team override stack. Mist trial and team chain hand their
  mirrors to `Player::initEnterSceneAvatar` as the dungeon's enter list, the rogue calls
  `setSceneTeamAndAddToScene`, and settle only deletes the informal avatars
  (`delInformalAvatarOrSnapshotBatch`). Here that is `specified::set_scene_team` and
  `mirror::remove_kind`, both built. The design above drops `Override`, `OverrideSource`,
  `push_override`, `pop_override`, `Teams.overrides`, `OverrideBin` and the three override tests,
  and gives `TeamMode` and the mode order as built. A kind that fields mirrors must first make
  `write_active` resolve them, as it resolves trial avatars; nothing fields one yet. Docs only.
- [11-22-2026] (19:27:38) `dungeon_records::can_multi_enter` built on
  `feat/player-core-can-multi-enter` as official `isCanMulEnter`: a predicate, not the sketch's
  `Result`, since official callers pick the retcode (`FAIL` in matching and the candidate team).
  Tests on fixture rows of each involve type and a dynamic one before and after its pass.
- [11-22-2026] (19:58:06) `unlock_all` leaves out plot doors (every listed dungeon
  `DUNGEON_PLOT`, no random list), and `relock_points` drops unlock records for 034's new
  `lockpoint`, on `fix/world-dungeon-plot-entry-visibility`. The human saw three F options at
  the Fatui hideout door after `unlockmap`: scene 3 points 113 (1009, Chasing Shadows), 262 (1116,
  Eula's story quest) and 1862 (1302, For a Reunion Without Tears), all `DungeonEntry` with
  `forbidSimpleUnlock`. Official 3.4 `unlockAllPointByGm` would unlock them too: its
  `isPointCanBeUnlocked` holds back only a `not_explored_set` entry, which takes only the
  `DungeonEntryExcelConfigData` types 1 to 6, and 113 is `NORMAL` while 262 and 1862 have no row.
  Which title reads "Continue infiltrating" is in the 7.2 client's text table, not recovered.
  Tests seen failing on `todo!()` stubs, then passing; full gate green; in-game check added
  unticked on the scene progress index, not run.
- [11-22-2026] (21:45:00) Review fixes on `fix/player-core-plot-door-review`: `unlock_all` now
  leaves out every door a quest owns (a step `LOCK_POINT`s it, or each dungeon is a story type or
  a step's `ENTER_DUNGEON` goal; 335 doors on 7.2, up from 204 plot-only ones), over resources'
  new `QuestTables::locks_point`, `enters_dungeon` and `DungeonRow::is_story`; `relock_points`
  lists each point once and returns the count of records it dropped. The 113 repair rule and a
  mirror door check are on the indexes. New tests seen failing on `todo!()` stubs, then passing;
  fmt and clippy green; workspace tests green but `the_real_pack_vision_rows_match_the_seed` (the
  real pack's vision overlay, untouched here). In-game checks unticked, not run.
- [11-23-2026] (08:45:27) For 050's candidate team stand-in (`fix/game-tester3-findings`):
  `lock.rs` gains `unlock_without_sync`, which drops a `QuestTeamLock` and rewrites the active
  team, without `unlock`'s preset sync into the co-op team or its preset lead. The quest unlock is
  unchanged. Test in `active.rs`:
  `unlocking_without_sync_in_co_op_fields_the_co_op_team_held_before_the_lock`.
- [11-23-2026] (15:58:10) `unlockmap` on a fresh account left achievement 80031 at 0/23 until a
  relog: `unlock_all` emitted 1,803 `PointUnlocked` in one call and the settle guard dropped
  3,245 signals. `unlock_all` now returns `Unlocked` and leaves the events to 034, which defers
  each one (`fix/game-ingame-r01-r03-fails`). Test:
  `unlock_all_leaves_its_events_to_the_caller_points_first`.
- [11-24-2026] (14:15:29) M8 world boss chest takes on `feat/m8-sweep-e-batch-3`:
  `dungeon_records/boss_chest.rs` (`boss_chest_takes`, `count_boss_chest_take` with the scene's
  week reset and `BossChestTaken`), save fields 5 and 6 with golden bytes, and `discount_info`
  made public for 048's boss chest appear. Tests seen failing on `todo!()` first.
- [11-25-2026] (07:40:00) A tester expected the host's field to return to its selected team when
  the last guest leaves. Official 3.4 does not: `SceneTeam::onPlayerLeave` only drops the guest,
  the world keeps `is_in_mp_mode_` (so `onChangeMpTeamAvatarReq` still answers) and nothing
  resyncs the team; only `changeMyWorldToSingleMode` ends co-op, through `internalQuitMpMode`'s
  `PlayerQuitFromMpNotify` (`HOST_NO_OTHER_PLAYER`) and `ClientReconnectNotify` (`QUIT_MP`), and
  the reconnect brings back the selected team. A kick ends co-op no more than a leave does. The
  build already matches, so no code changed; the team index gains a check for this path.
- [11-25-2026] (19:17:45) ACC-200 on `feat/world-gadget-chain-items`, designed here first:
  - `chain_buff(world, owner, chain_id) -> Option<u32>` in `chains.rs`, official
    `INTERACT_ACTION_SET_GADGET_CHAIN_BUFF`: the owner's level picks `buffList[level - 1]` of the
    chain row (resources' `GadgetChainRow.buff_list`, new), none at level 0, past the list or
    without a record. World-gadget's `InteractPlan.chain_buff` carries the gadget row's
    `chainId` (resources' `GadgetRow.chain_id`, new) on a Finish whose interact row lists the
    action; the seam adds the buff with `add_team_buff(.., 0)` to the interacting player, read
    from the world owner as official reads `Scene::getOwnPlayer`, after the cost is paid. Every
    miss only logs, as official.
  - `ITEM_USE_ADD_GADGET_CHAIN_LEVEL` (055's item use, `ItemUseOp::AddGadgetChainLevel`):
    official 3.4 has no such op, so it is 7.2 only. Agent pick: param 0 is the chain, param 1
    the levels each use adds (times the count), set through `set_chain_level` with the
    `GadgetChainLevelChangeNotify`, clamped at `maxLevel`. No 7.2 item reaches it through
    `UseItemReq`: 121615 to 121620 carry no `maxUseCount` and pair it with the unbuilt 7.2-only
    `ITEM_USE_UPGRADE_ITEM`, so they still answer before the op runs.
  - Tests seen failing on `todo!()` stubs first:
    `the_chain_buff_is_the_levels_entry_and_none_at_0_or_past_the_list`,
    `a_chain_item_raises_its_chain_by_its_levels_and_tells_the_player`,
    `a_chain_item_stops_at_its_chains_max_level`, world-gadget's
    `a_chain_buff_row_sets_its_state_and_names_the_gadgets_chain_on_finish`. In-game checks on
    ACC-200 unticked, not run.
- [11-25-2026] (19:40:19) `SceneOwnerGadgetChainLevelNotify` recovered from the 7.2 client
  (29077; the map at 11, `is_enter_world` at 3) and sent to a guest on its world enter
  (`send_owner_levels`, the seam's `PlayerJoinedWorld` route); test seen failing on a `todo!()`
  stub first (`feat/proto-v72-item-recoveries`).
- [11-25-2026] (21:30:00) on `fix/clock-rewind-weekly-boss-and-wood`: the weekly boss discount
  count and the boss chest takes restarted whenever their stamp's week differed from now's, so a
  `time reset` after a `time shift` into a later week paid the discount and the weekly take again.
  `weekly_boss::this_week_or_later` replaces `same_week` for both: a stamp in a later week holds
  through its own week, the rule 048, 064 and 074 follow. Tests
  `claims_at_a_later_clock_hold_through_their_own_week_after_a_rewind` and
  `takes_at_a_later_clock_hold_through_their_own_week_after_a_rewind`, seen failing first.
  In-game checks under ACC-205 and ACC-206, not run.
- [11-25-2026] (21:14:30) On `feat/proto-v72-preview-and-session-recoveries` (ACC-200): the 7.2 client never uses the six access cards; the server
  upgrades the held card when an `ITEM_USE_NOTIFY_UPGRADE_ITEM` material (121622, 121630) is
  obtained, a rule official 3.4 lacks (`079#access-card-upgrades`). Not built; ACC-200's check
  stays blocked on that entry.
- [11-25-2026] (21:33:54) on `fix/clock-rewind-keep-later-stamps`: after a rewind, a weekly boss
  discount claim or a boss chest take stamped the rewound now over a later week's stamp, so once
  real time reached that later week the count restarted and its claims counted twice.
  `count_weekly_discount` and `count_boss_chest_take` now keep the later of the old stamp and now.
  Tests `a_claim_at_a_rewound_clock_counts_for_the_later_week_it_holds` and
  `a_take_at_a_rewound_clock_counts_for_the_later_week_it_holds`, seen failing first. In-game
  checks under ACC-205 and ACC-206, not run.
- [11-26-2026] (08:30:00) On `feat/resources-named-key-readers`: `SceneRow` reads
  `isDeleteMapMarkPoint` (018's name; 77 7.2 scenes, 4, 7 and 9 among them). As official 3.4:
  `onMarkMapReq` refuses an add, modify or delete whose mark is on such a scene with
  `MARK_INVALID_SCENE_ID` (552), after the name check and before the op's own checks (a `Get`
  carries no mark here), and `clearDeprecatedSceneMarkPoint` drops every saved mark on such a
  scene at login (`scene_progress::marks::clear_deleting_scenes`, a `Login` hook; official skips
  a relogin, where nothing can have been added since). Official clears them at login, not on
  leaving the scene. Tests `a_scene_whose_row_deletes_marks_refuses_every_op_on_them`,
  `login_clears_the_marks_saved_on_a_scene_that_deletes_them`,
  `a_scene_row_reads_whether_it_deletes_map_marks`,
  `the_real_pack_deletes_map_marks_on_scenes_4_7_and_9`. In-game checks under ACC-197, unticked.
- [11-26-2026 (15:54:30)] `CurrentAvatarChanged { old, new }` on `feat/player-core-cur-avatar-changed-event`, for
  059's element accept conds. Official 3.4 runs their accept checks only in `changeCurAvatar`
  (`ChangeAvatarReq` and `setSceneTeamAndAddToScene` when the lead differs), not in
  `replaceWithAliveAvatar` (the death swap) nor in `initEnterSceneAvatar` (scene entry):
  - `write_active` raises it when an existing current avatar is replaced by another, so never
    for the first team; `place_active` is the same write without it, used by `replace_current`
    and `set_specified` (the scene entry list).
  - Agent: `old` is a plain `Guid`, not 054's `Option<Guid>`, as official never raises it
    without a current avatar. `TeamEdited` and `ActiveTeamChanged` stay unbuilt.
  - Known gap: the seam's mist trial team, set on scene entry through `set_scene_team`, raises
    it where official `initEnterDungeonAvatar` does not.
  - Tests `the_first_team_raises_no_current_avatar_change`,
    `a_switch_raises_current_avatar_changed_and_a_death_swap_does_not`,
    `a_scene_team_raises_current_avatar_changed_and_a_scene_entry_does_not`; the last two seen
    failing first. No in-game check: nothing the client shows follows from the event.
- [11-26-2026 (16:14:20)] Scene entry teams without `CurrentAvatarChanged` on
  `fix/game-mist-trial-entry-team-quiet`, closing the known gap above. `set_entry_team` is
  `set_scene_team` written through `place_active`, for the seam's lent teams of official
  `initEnterSceneAvatar` and `initEnterDungeonAvatar`; `set_scene_team` and `set_scene_team_led`
  keep raising it, as official `setSceneTeamAndAddToScene` calls `changeCurAvatar`.
  - The mist trial's entry lend and the char amusement entry (both branches) use it; the char
    amusement switch (`createAvatarsAndSetToScene`), both recalls and fishing keep
    `set_scene_team`, since official reaches `setSceneTeamAndAddToScene` there.
  - Tests `an_entry_team_fields_the_lent_avatars_without_a_current_avatar_change` (player-core),
    `the_entry_lends_the_team_without_a_current_avatar_change` (game, mist trial),
    `entry_fields_the_lent_team_without_a_current_avatar_change` and
    `a_switch_raises_a_current_avatar_change_to_the_lent_lead` (game, char amusement), seen
    failing first except the last. No in-game check: nothing the client shows follows from the
    event.
- [11-26-2026] (17:36:24) On `fix/world-scene-single-team-update-with-resonance` (041, 11-26
  entry): `resonance::rebuild` is public; the game seam also runs it from world-scene's
  `team_changed` hook, after refreshing `FieldAvatars`, so a team change's one
  `SceneTeamUpdateNotify` carries the new `team_resonance_list` (official `onSceneTeamChange`).
  The react system still covers depot and promote changes.
- [11-26-2026] (22:55:00) From 009 (`fix/proto-v72-ida-queue-blocked-commands`):
  `TeamMoonPhaseChangeNotify` is in base and mapped on 7.2 (29960: type 7, level 5, the free moon
  phase flag 6), so `notify_counters` can send it. The Hexenzirkel notify stays unmapped: the 7.2
  candidate (25838) carries two counts the client adds against a config threshold, not one level.
- [11-26-2026] (23:58:00) ACC-191 on `feat/player-core-avatar-element-change`: `counters::insert_lists`
  (an `init_world` hook) builds `TeamCounterAvatars::from_tables` from the pack, skipped when the
  ability area is absent (player-core's test packs; resources gains `try_ability`), and
  `notify_counters` sends `TeamMoonPhaseChangeNotify` with type 10000 and the active team's moon
  phase count. The game seam's `team.rs` runs it on 041's `SceneInitFinished` and
  `SceneTeamChanged`, as AstaPS sends it at scene init and on every team update. The Hexenzirkel
  notify stays unsent. Tests seen failing on `todo!()` stubs first; in-game check under ACC-191,
  not run.
- [11-27-2026] (14:40:00) ACC-191 on `fix/proto-v72-combat-avatar-activity-fields`: 25838 is
  mapped as `TeamHexenzirkelChangeNotify` (009's entry). Every 7.2 reader of it reduces its two
  counts to their sum, so 057's single level fits. `notify_counters` now sends it after the moon
  phase notify with the active team's Hexenzirkel avatar count. Test
  `the_hexenzirkel_notify_counts_the_active_team_s_hexenzirkel_avatars`, seen failing first;
  in-game check under ACC-191, not run.
- [11-27-2026] (21:40:00) FEA-362 on `feat/feature-activity-trial-avatar`: `set_lead` writes the
  preset's `last_current` for a trial only when a quest lent it. Official `changeCurAvatar` checks
  `temp_avatar_guid_set_`, which only `setUpTrialAvatarInTeam` fills; a dungeon's lent trial
  (`addTrialAvatar`) is never in it, so official's recall leads with the lead from before the
  entry. Shared by the mist trial and the trial avatar activity. Test
  `leading_with_a_dungeon_lent_trial_keeps_the_preset_lead_for_the_recall`, seen failing first;
  in-game checks under FEA-250 and FEA-362, not run.
- [11-28-2026] (08:31:42) Coverage sweep of the 17 open items against main
  (`docs/plan-sweep-074-041-055-054-076-057`). No item is a GAP, so no code changed.
  - STALE, the 13 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-180 to ACC-229 and MP-22, where their state lives (most are ticked there).
    The weekly boss copy no longer waits on boss chests: ACC-205's Andrius claim is ticked. The
    list now names the catalogue features per module.
  - DONE: the 017 rows (`MapAreaRow` in `open-shen-resources` `excel/scene.rs`; the team name,
    map mark and weekly boss constants read from `ConstValues` in `team/mod.rs`, `marks.rs` and
    `excel/item.rs`; `CONST_VALUE_INIT_TEAM_AVATAR` is read only by official's test robot, so
    nothing here reads it); the weekly boss predicate and cost at the boss chest
    (`a_weekly_boss_chest_costs_half_for_the_weeks_first_three_claims` in the game seam's
    `interact.rs`); `WidgetWeatherWizard` on chain levels
    (`only_the_wizards_own_chain_moves_its_value` in feature-widget `weather_wizard.rs`); the
    persist entries (`team_comp_bin_encodes_to_the_golden_bytes`,
    `scene_progress_comp_bin_encodes_to_the_golden_bytes`,
    `dungeon_records_comp_bin_encodes_to_the_golden_bytes`).
  - STALE, dropped from the persist task: "run the full gate": every branch runs it before it
    merges.
  - BLOCKED, kept open: `WidgetLightStone` (079 "Death zone and regional play configs", FEA-204).
- [11-28-2026] (11:27:00) ACC-186 on `fix/player-core-mp-team-over-quest-lock` (041's L25-4 entries):
  official 3.4's `initEnterSceneAvatar` checks a scene's specified avatars (and the dungeon and
  activity teams) first, then in mp mode the player's scene team share when it is not empty, then
  the quest lock, then the selected team. `lockTeamAvatarByQuest` has no mp check and writes the
  lock into the scene team through `setSceneTeamAndAddToScene`, `onChangeMpTeamAvatarReq` does not
  check the lock, and a host's world scene team survives the start of mp. A quest lock can start
  in mp: only the gallery lock (`lockTeamAvatar`, `lock_team_avatar_guid_vec_`) blocks mp mode,
  the quest side blocks it only for quests in `mp_block_quest_set_`, and in mp only the world
  owner's quests that are not single-mode progress. So `mode` now ranks `Mp` above `QuestLock` while `MpTeam` is
  held; `lock_guids` in co-op also writes the lock as `MpTeam` and keeps the share it replaced,
  which `unlock_without_sync` (the seam's candidate team stand-in) puts back; a player whose own
  world turns co-op (the host, or `world_mp`) starts on a held lock instead of the preset
  snapshot. `Specified` stays first, as official: the scene
  teams `set_scene_team` writes are dropped by `specified::enter_scene` before an entry places
  the field, and what is left at an entry is a specified scene or a lent activity team.
  Tests `a_quest_lock_taken_in_co_op_becomes_the_share` (replacing
  `a_quest_lock_wins_over_the_co_op_team`), `a_co_op_team_set_over_a_quest_lock_is_fielded` and
  `a_quest_lock_held_when_co_op_starts_is_the_share` were seen failing first. Not built: official
  `syncCurAvatarTeamToSceneTeam` and `lockTeamAvatarByQuest` write no scene team while the player
  is between scenes (`getCurScene` is empty from `playerLeaveScene` to `Scene::playerEnter`), so
  a trial made lead or a lock taken then leaves the share and the current avatar as they were;
  here `lead_with` and `lock_guids` replace `MpTeam` at once, as player-core has no
  between-scenes signal. Not run in-game.
- [11-28-2026] (12:40:00) ACC-186 review fixes on `fix/player-core-mp-team-over-quest-lock`:
  switching in co-op while a lock is held now also leads the lock when it lists the avatar, as
  official `initEnterSceneAvatar` keeps the current avatar when it is in the entering list, so
  leaving co-op no longer jumps back to the lock's first avatar
  (`switching_inside_a_co_op_lock_keeps_the_avatar_once_co_op_ends`, seen failing first). Tests
  now pin the share a lock replaced: a relock keeps the first lock's share and
  `unlock_without_sync` puts it back in co-op
  (`a_relock_in_co_op_still_brings_back_the_share_from_before_the_first_lock`), and nothing after
  co-op ended (`unlocking_without_sync_after_co_op_ends_puts_no_co_op_team_back`); both fail with
  the put-back or its co-op check removed. `unlock` in co-op with no avatar free to lead leaves the
  lock as the share, as official `unlockTeamAvatarByQuest` skips its sync then
  (`unlocking_in_co_op_with_no_avatar_free_to_lead_keeps_the_lock_as_the_share`). Not built:
  - A guest joining co-op loses a held quest lock: `QuestTeamLock` is unsaved and the join moves
    the player through its save, as does the return home. Official keeps
    `quest_lock_team_avatar_guid_vec_` on the player and seeds the guest's share from it.
  - `lockTeamAvatarByQuest` revives dead picks and refuses a lock `checkAvatarTeamCanJoinSceneTeam`
    rejects (all dead: 102, none switchable: -1); `lock_guids` does neither, so in co-op a lock
    of dead avatars also becomes the share.
  - A quest lock taken inside a dungeon over the candidate team stand-in keeps the stand-in's
    replaced share, and `DungeonLeft`'s `unlock_without_sync` drops the quest lock with it, as
    the seam does not track which lock is held.
  Not run in-game (ACC-186).
- [11-28-2026] (12:45:00) PLT-153 follow-up on `feat/player-core-mp-team-saved`: the in-game run saw
  a guest's co-op share lost over logout and rejoin, rebuilt from the selected team. That is
  official 3.4: `PlayerAvatarCompBin` saves only `team_map`, `cur_team_id`, `cur_avatar_guid` and
  the temp list, and `PlayerMpCompBin` only the mp settings, so no bin holds the share.
  `onChangeMpTeamAvatarReq` writes it to the host world's `SceneTeam` alone, `onPlayerLeave` erases
  the guest's entry, and on the next entry `initEnterSceneAvatar` finds the entry empty and takes
  `getCurAvatarTeamWithTempAvatar`, which `resizeAvatarTeam` cuts to the share. A login alone
  enters the selected team. `onSetUpAvatarTeamReq` is allowed in co-op and writes `team_map`, so a
  selected team edited as a guest is saved, as is `cur_team_id` from `onChooseCurAvatarTeamReq`
  (which skips the scene team sync in co-op). Here `MpTeam` is unsaved and `follow_world_facts`
  seeds it from the selected team at co-op start, which matches; no code changed. The PLT-153
  check is reworded to the official behaviour (still unticked).
- [11-29-2026] (05:17:55) `fix/player-map-mark-field-8`: map marks lost the 7.2 client's
  `MapMarkPoint` field 8 on every echo, as base did not map it. It is `map_layer_id` (uint32):
  the 7.2 writer (0x1536F68F0) emits the uint32 at 0x28 under tag 8 after the other seven, the
  map page's add sender (0x14D60D6E0) fills 0x28 from its last argument, and the client's mark
  compare (0x14D60DB00) checks 0x28 with the other fields, so a mark echoed without it is
  another mark to the client. The version dump gives it the obfuscated name of
  `GroupLinkBundle.map_layer_id`, and Starlight-Protocol's 6.6 and 7.0 schemas and AstaPS name
  8 the same. Official 3.4's `MapMarkPoint` stops at 7; its server keeps and compares the whole
  serialised mark, so the field rides along as any other.
  - Design: base `MapMarkPoint.map_layer_id = 8` (shared `define.proto`, so every version);
    `MapMark.map_layer_id: u32`, read and written by `from_point` and `to_point`, part of the
    whole-mark match; saved as `MapMarkBin.map_layer_id` (10, new). Unit tests: a mark with the
    layer set comes back with it from add, modify, the save and `AllMarkPointNotify`, and a
    delete naming the mark without its layer misses (`MARK_NOT_EXISTS`); proto-v72 golden test
    `v72_map_mark_point_carries_the_map_layer_at_8`. In-game check under ACC-197.
- [11-30-2026] (03:48:41) ACC-204 on `feat/account-items-mail`: the first pass grant reads
  official's server column `first_pass_reward_id` as the dungeon row's `firstPassRewardId`
  (`DungeonRow::first_pass_reward`) and falls back on the client's `firstPassRewardPreviewID`
  only on a row without it. The 7.2.0 pack lacks the column, so the next pack seeds it from 3.4
  (079#dungeon-first-pass-rewards). Tests seen failing first: player-core
  `the_server_first_pass_reward_is_granted_over_the_client_preview`; resources
  `the_server_first_pass_reward_wins_over_the_preview_and_the_preview_stands_in`.
- [12-01-2026] (13:52:08) `feat/world-scene-map-tips-seen-monster`: two requests the 7.2 client
  sends in normal play went unanswered.
  - ACC-295, `GetMapMarkTipsReq` (20856, sent on every map open), official 3.4
    `SceneHandler::onGetMapMarkTipsReq`: one `MapMarkTipsInfo` of type
    `DUNGEON_ELEMENT_TRIAL`, sent even when empty, listing once each the entrance point of every
    dungeon in `DungeonElementChallengeExcelConfigData` (official
    `getElementTrialDungeonIdVec`). A dungeon's entrance is official
    `DungeonJsonConfig::entry_point_id`, built at load from each `DungeonExit` point's
    `entryPointId`: the `DungeonEntry` of the same scene it names, for every dungeon that entry
    lists; a trial with none is skipped (official logs it). Design: resources
    `ScenePoint::entry_point_id`, `dungeon_entrances` filling `SceneTables::dungeon_entrances`,
    `DungeonElementChallengeRow` in the optional `DungeonTables::element_trials`; player-core
    `scene_progress/mark_tips.rs` with `element_trial_points` and the handler. The 7.2 pack holds
    both files (client data, no 079 entry); its eight trials 4022 to 4029 all enter at scene 3's
    point 22. Unit tests on a hand-built pack and the handler on the harness, seen failing on
    `todo!()` stubs first, and real-pack tests in resources and player-core. In-game check under
    ACC-295.
  - QST-293, `SeeMonsterReq` (1882), official `PlayerSceneComp::addSeenMonster`: a monster id
    without a `MonsterExcelConfigData` row answers `RET_FAIL`; a seen id answers 0 with nothing
    sent; a new one is kept in `SeenMonsters` (official `monster_seen_set_`, saved as
    `SceneProgressCompBin.seen_monsters`, field 8, official `monster_seen_list`), raises
    `PlayerEventKind::MonsterSeen` (official `SeeAnimalEvent`, whose only 3.4 consumer is the
    codex; 067's `CodexInput::AnimalSeen`) and sends `AddSeenMonsterNotify` (4537). Official
    `notifyAllData` sends `AllSeenMonsterNotify` (22409) first of the scene component's burst,
    every id ascending and also when empty, so it is registered at the scene rank before the
    gadget chains. Both notify ids come with the version dump's names. Unit tests: the add, the
    request retcodes and the login notify (seen failing on `todo!()` stubs) and the save round
    trip in player-core; 067's end-to-end request test in feature-achievement. In-game checks
    under QST-293.
- [12-01-2026] `feat/player-core-team-passive-talents` (ACC-298): team passives, design under
  "Team passives". 017 reads `proudSkillType` and `effectiveForTeam` (an int in 7.2) into
  `ProudSkillRow`; 056's `talent_rows` marks the team rows and `team_talents` lists them;
  `team/talents.rs` `rebuild` grants them to the same player's other field avatars under the new
  `AbilitySource::TeamTalent`, which world-ability turns into embryos and talent overrides as for
  any other source. Tests seen failing first on `todo!()` stubs: resources
  `a_proud_skill_is_a_team_talent_by_its_flag_or_the_core_type`; player-core
  `a_team_passive_reaches_the_owners_other_field_avatars_only`,
  `a_team_passive_grants_its_abilities_to_the_mate`,
  `another_players_field_avatar_gets_no_team_passive`,
  `leaving_the_field_drops_the_team_passive_from_both_sides`,
  `a_new_team_passive_on_a_field_avatar_reaches_its_mates_on_settle`. Not built: the team
  `AddTalentExtraLevel` (see the design). In-game checks under ACC-298, not run. Review fixes:
  `rebuild` asks for another react pass when it changed a grant and clears a field avatar that is
  no member, and `effectiveForTeam` reads a bool too; tests seen failing first: player-core
  `a_new_team_passive_reaches_the_world_phase_in_the_same_settle`,
  `a_field_avatar_that_stops_being_a_member_loses_its_team_passive`; resources
  `a_team_flag_reads_as_a_bool_too`.
- [12-02-2026] `fix/player-core-promote-hp-team-talents` (ACC-298): team talents'
  `AddTalentExtraLevel` raises the mates' and the owner's skill levels, with the raised level
  proud skill, `proud_skill_extra_level_map` and `ProudSkillExtraLevelNotify`; tests
  `a_team_level_passive_raises_the_mates_skill_and_tells_the_team`,
  `a_team_level_passive_raises_its_owners_own_skill_once`,
  `leaving_the_field_takes_the_mates_extra_level_back`. In-game check under ACC-298, not run.
- [12-03-2026] (02:08:07) Stale line on `docs/stale-plan-and-blocker-lines`, docs only:
  `WidgetLightStone` reads its level from the gadget chain (feature-widget `light_stone::level`,
  FEA-204); the task is ticked.
- [12-05-2026] `fix/avatar-team-release-audit`: on `Spawned`, a missing team 1 to
  `default_teams` comes back empty (official `onLogin`); `SetUpAvatarTeamReq` in a tower level is
  refused with 1531 first. Tests `a_missing_default_team_comes_back_empty_on_spawn` and game
  `a_team_set_up_in_a_tower_level_is_refused_before_the_dungeon_check`, each failing first
  against a `todo!()` stub. In-game check under ACC-179, not run.
- [12-29-2026] ACC-191: the Hexenzirkel level never reached the team entity, so no ability asking
  for `SGV_HexenzirkelLevel` 2 on the team fired, and it counted every topic avatar.
  - `HexenzirkelTopicExcelConfigData.skillId` is the passive the avatar's own quest opens
    (`specialProudSkillOpens`, all twelve); an avatar without it does not count, and
    `HexenzirkelOverallExcelConfigData` caps the level at 2.
  - The seam writes it beside the moon phase, and again when a finished quest opens a passive
    (`open_special_prouds` now says whether one did).
  - `SGV_HexenzirkelLevel_Temp`, the second key of that row, is read by no ability and stays
    unset. In-game checks under ACC-191, not run.
  - The 7.3 notify (3454) went out with an empty info: `TeamHexenzirkelInfo` had no named field in
    `v73`. Its tag 8 is now `hexenzirkel_level`; the 7.3 client reads tags 8 and 4 only as a sum.
  - Inferred, not seen: a trial avatar never counts, and a fallen one on the field still does, as
    for the moon phase.
