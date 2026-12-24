use std::collections::{BTreeMap, BTreeSet, HashSet};

use open_shen_types::{ConfigId, GadgetId, GroupId, MonsterId, NpcId, Vec2, Vec3};
use tracing::warn;

use crate::config::extract::TableReader;
use crate::error::LuaError;

#[derive(Clone, Debug, PartialEq)]
pub struct GroupScript {
    pub id: GroupId,
    pub monsters: Vec<MonsterScript>,
    pub npcs: Vec<NpcScript>,
    pub gadgets: Vec<GadgetScript>,
    pub regions: Vec<RegionScript>,
    /// Gallery revive points among them.
    pub points: Vec<PointScript>,
    pub triggers: Vec<TriggerScript>,
    pub variables: Vec<VariableScript>,
    /// `suites[0]` is suite 1.
    pub suites: Vec<SuiteScript>,
    /// A flow group's suites, keyed by suite number as the script writes `suite_disk[n]`.
    pub suite_disk: BTreeMap<u32, SuiteDiskScript>,
    pub init_config: InitConfig,
    /// Lua `garbages.gadgets`.
    pub garbage_gadgets: Vec<GadgetScript>,
    /// Pools of the scene's `monster.pool.lua` this group may spawn from.
    pub monster_pools: Vec<GroupMonsterPool>,
    /// A member to the member whose position it takes.
    pub pos_follow: BTreeMap<ConfigId, ConfigId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonsterScript {
    pub config_id: ConfigId,
    pub monster_id: MonsterId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub level: u32,
    pub area_id: Option<u32>,
    /// Lua `room` or `room_id`: the room of a room scene it spawns in.
    ///
    /// 0 is the lobby.
    pub room: u32,
    pub drop_id: Option<u32>,
    pub drop_tag: Option<String>,
    pub pose_id: Option<u32>,
    pub affix: Vec<u32>,
    pub is_oneoff: bool, // Lua key `isOneoff`
    pub persistent: bool,
    pub disable_wander: bool,
    pub is_elite: bool,
    /// Leaves out the config abilities marked `lightWeightRemove`.
    pub is_light_config: bool,
    pub title_id: Option<u32>,
    pub special_name_id: Option<u32>,
    pub ai_config_id: Option<u32>,
    /// Overrides the `MonsterRow` level when set.
    pub vision_level: Option<u32>,
    /// A pool monster takes only group points whose tag matches this one.
    pub tag: u32,
    /// What its kill charges an energy charge seal.
    ///
    /// 0 leaves the seal's `default_kill_charge`.
    pub kill_score: u32,
    /// Bits of the drops a co-op guest gets none of.
    pub guest_ban_drop: u32,
    /// Neither the excel kill drop nor the HP drops fall.
    pub ban_excel_drop: bool,
    /// An activity drop subject.
    ///
    /// 0 without one.
    pub climate_area_id: u32,
    /// The `SGV_` values it is born with, as `GadgetScript::server_global_values`.
    pub server_global_values: BTreeMap<String, f32>,
    pub mark_flag: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GadgetScript {
    pub config_id: ConfigId,
    pub gadget_id: GadgetId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub level: u32,
    pub state: Option<i64>,
    pub area_id: Option<u32>,
    /// As `MonsterScript::room`.
    pub room: u32,
    pub drop_tag: Option<String>,
    pub drop_id: Option<u32>,
    pub chest_drop_id: Option<u32>,
    pub drop_count: Option<u32>,
    /// A `boss_chest` table with a nonzero `monster_config_id`.
    pub boss_chest: Option<BossChestConfig>,
    pub is_blossom_chest: bool,
    pub route_id: Option<u32>,
    /// Absent is true.
    pub start_route: bool,
    /// A flow disk's `platform_info`.
    ///
    /// Never a script's.
    pub flow_platform: Option<FlowPlatform>,
    pub point_type: Option<u32>,
    pub interact_id: Option<u32>,
    pub owner: Option<ConfigId>,
    pub explore: Option<Explore>,
    pub is_oneoff: bool, // Lua key `isOneoff`
    pub persistent: bool,
    pub showcutscene: bool,
    /// A chest's whole roll goes to the bag when it fits.
    pub autopick: bool,
    pub is_use_point_array: bool,
    pub mark_flag: Option<u32>,
    /// The draft a board's start opens, sent to the client.
    pub draft_id: Option<u32>,
    /// 0 without an `offering_config`.
    pub offering_id: u32,
    pub vision_level: Option<u32>,
    /// Absent is true.
    pub is_enable_interact: bool,
    pub talk_state: u32,
    pub worktop_config: Option<WorktopConfig>,
    /// Read by `GetGadgetArguments`.
    pub arguments: Vec<u32>,
    pub is_guest_can_operate: bool,
    /// A fish pool's `FishPoolExcelConfigData` id.
    pub fishing_id: Option<u32>,
    pub fishing_areas: Vec<u32>,
    /// Bits of the drops a co-op guest gets none of, as `MonsterScript::guest_ban_drop`.
    pub guest_ban_drop: u32,
    /// Only with a `progress_stage`: the play component exists only then.
    pub crucible_config: Option<CrucibleConfig>,
    /// `server_global_value_config`: the `SGV_` values it is born with.
    pub server_global_values: BTreeMap<String, f32>,
}

/// A gadget play's numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrucibleConfig {
    pub duration_s: u32,
    pub start_cd_s: u32,
    /// Stage thresholds of the play's progress.
    ///
    /// Needs a first 0 and two or more.
    pub progress_stage: Vec<u32>,
    pub mp_play_id: u32,
}

/// `life_time` and `take_num` are 0 when absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BossChestConfig {
    pub monster_config_id: ConfigId,
    pub resin: u32,
    /// 0 is a week.
    pub life_time_s: u32,
    pub take_num: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktopConfig {
    pub init_options: BTreeSet<u32>,
    /// Saved only when the gadget is `persistent` too.
    pub is_persistent: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Explore {
    pub name: String,
    pub exp: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NpcScript {
    pub config_id: ConfigId,
    pub npc_id: NpcId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub area_id: Option<u32>,
    /// As `MonsterScript::room`.
    pub room: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegionScript {
    pub config_id: ConfigId,
    pub shape: i64,
    pub pos: Vec3,
    pub radius: Option<f32>,
    pub size: Option<Vec3>,
    pub height: Option<f32>,
    pub point_array: Vec<Vec2>,
    pub area_id: Option<u32>,
    /// Group vision types inside the region.
    pub vision_type_list: Vec<u32>,
    /// Entering reloads the scene's groups.
    pub is_trigger_reload_group: bool,
    /// Ability groups the avatars hold inside.
    pub ability_group_list: Vec<String>,
    /// Ability groups the team entity holds inside.
    pub team_ability_group_list: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointScript {
    pub config_id: ConfigId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub tag: u32,
}

/// One `monster_pools` entry of a group script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupMonsterPool {
    pub pool_id: u32,
    pub rand_weight: u32,
}

/// One `pools` entry of `scene<N>_monster.pool.lua`.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterPoolScript {
    pub pool_id: u32,
    pub monsters: Vec<MonsterScript>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TriggerScript {
    pub config_id: ConfigId,
    pub name: String,
    pub event: i64,
    pub source: String,
    pub condition: Option<String>, // "" is None
    pub action: Option<String>,    // "" is None
    /// Absent is 1.
    ///
    /// 0 means unlimited.
    /// -1 wraps to `u32::MAX`.
    pub trigger_count: u32,
    pub forbid_guest: bool,
    pub tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VariableScript {
    pub config_id: ConfigId,
    pub name: String,
    pub value: i64,
    pub no_refresh: bool,
    /// 0 normal, 1 logic state.
    ///
    /// Anything else fails the group.
    pub variable_type: u32,
}

/// One `suite_disk[n]` of a flow group.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuiteDiskScript {
    pub monsters: Vec<ConfigId>,
    pub gadgets: Vec<FlowGadgetScript>,
    pub regions: Vec<ConfigId>,
    pub npcs: Vec<ConfigId>,
    pub triggers: Vec<String>,
    /// Written when the suite is entered.
    pub variables: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowGadgetScript {
    pub config_id: ConfigId,
    pub state: i64,
    /// Lua `platform_info`.
    ///
    /// Applied only for `MOVING_PLATFORM_USE_CONFIG`.
    pub platform: Option<FlowPlatform>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlowPlatform {
    pub point_id: u32,
    pub move_type: u32,
    pub route_id: u32,
    pub route_index: i32,
    pub is_started: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SuiteScript {
    pub monsters: Vec<ConfigId>,
    pub gadgets: Vec<ConfigId>,
    pub regions: Vec<ConfigId>,
    pub npcs: Vec<ConfigId>,
    pub triggers: Vec<String>,
    /// Absent is 10.
    pub rand_weight: u32,
    pub ban_refresh: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InitConfig {
    pub suite: u32,
    pub end_suite: u32,
    pub rand_suite: bool,
    /// 0 default, 1 flow.
    pub io_type: u32,
    pub sub_flow_type: SubFlowType,
}

/// Lua writes 1 for a world quest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubFlowType {
    #[default]
    Default,
    WorldQuest,
}

/// The `io_type` of a flow group.
pub const GROUP_IO_TYPE_FLOW: u32 = 1;
/// The platform type that takes its route from the config.
pub const MOVING_PLATFORM_USE_CONFIG: u32 = 1;

impl InitConfig {
    pub fn is_flow(&self) -> bool {
        self.io_type == GROUP_IO_TYPE_FLOW
    }
}

/// Reads the environment after the chunk and every `require` ran, so appended triggers count.
pub(crate) fn extract_group(id: GroupId, root: &TableReader) -> Result<GroupScript, LuaError> {
    let monsters = unique(id, "monster", read_list(root, "monsters", monster)?, |m| {
        m.config_id
    });

    let npcs = unique(id, "npc", read_list(root, "npcs", npc)?, |n| n.config_id);
    let gadgets = unique(id, "gadget", read_list(root, "gadgets", gadget)?, |g| {
        g.config_id
    });

    let regions = unique(id, "region", read_list(root, "regions", region)?, |r| {
        r.config_id
    });

    let points = unique(id, "point", read_list(root, "points", point)?, |p| {
        p.config_id
    });

    let triggers = read_list(root, "triggers", trigger)?;
    let variables = read_list(root, "variables", variable)?;
    let garbage_gadgets = match root.child("garbages")? {
        Some(garbages) => read_list(&garbages, "gadgets", gadget)?,
        None => Vec::new(),
    };

    let monster_pools = read_list(root, "monster_pools", monster_pool)?;
    let pos_follow = pos_follow(root)?;
    let init_config = init_config(root)?;

    let defined = Defined {
        group: id,
        monsters: monsters.iter().map(|m| m.config_id).collect(),
        gadgets: gadgets.iter().map(|g| g.config_id).collect(),
        regions: regions.iter().map(|r| r.config_id).collect(),
        npcs: npcs.iter().map(|n| n.config_id).collect(),
        triggers: triggers.iter().map(|t| t.name.as_str()).collect(),
    };

    let mut suites = Vec::new();
    for (index, reader) in root.list("suites")?.iter().enumerate() {
        suites.push(suite(reader, index + 1, &defined)?);
    }

    let mut suite_disk = BTreeMap::new();
    for (number, reader) in root.numbered("suite_disk")? {
        suite_disk.insert(number, disk_suite(&reader, number, &defined)?);
    }

    Ok(GroupScript {
        id,
        monsters,
        npcs,
        gadgets,
        regions,
        points,
        triggers,
        variables,
        suites,
        suite_disk,
        init_config,
        garbage_gadgets,
        monster_pools,
        pos_follow,
    })
}

/// The group's `init_config`, defaulted when it has none.
fn init_config(root: &TableReader) -> Result<InitConfig, LuaError> {
    match root.child("init_config")? {
        Some(config) => Ok(InitConfig {
            suite: config.opt("suite")?.unwrap_or_default(),
            end_suite: config.opt("end_suite")?.unwrap_or_default(),
            rand_suite: config.flag("rand_suite")?,
            io_type: config.opt("io_type")?.unwrap_or_default(),
            sub_flow_type: sub_flow_type(&config)?,
        }),
        None => Ok(InitConfig::default()),
    }
}

/// `follow_entity` is a guess at the key.
///
/// 3.4 names none.
fn pos_follow(root: &TableReader) -> Result<BTreeMap<ConfigId, ConfigId>, LuaError> {
    let mut follow = BTreeMap::new();
    for kind in ["monsters", "gadgets", "regions"] {
        for member in root.members(kind)? {
            if let Some(leader) = member.opt::<u32>("follow_entity")? {
                let follower = member.req::<u32>("config_id")?;
                follow.insert(ConfigId(follower), ConfigId(leader));
            }
        }
    }

    Ok(follow)
}

fn read_list<T>(
    root: &TableReader,
    key: &str,
    read: fn(&TableReader) -> Result<T, LuaError>,
) -> Result<Vec<T>, LuaError> {
    root.members(key)?.iter().map(read).collect()
}

fn unique<T>(group: GroupId, kind: &str, items: Vec<T>, id: fn(&T) -> ConfigId) -> Vec<T> {
    let mut seen = HashSet::new();
    let mut kept = Vec::with_capacity(items.len());
    for item in items {
        let config_id = id(&item);
        if seen.insert(config_id) {
            kept.push(item);
        } else {
            warn!("group {group}: duplicate {kind} config id {config_id}, keeping the first");
        }
    }

    kept
}

fn monster(reader: &TableReader) -> Result<MonsterScript, LuaError> {
    Ok(MonsterScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        monster_id: reader.req::<u32>("monster_id")?.into(),
        pos: reader.vec3("pos")?,
        rot: reader.vec3_or_zero("rot")?,
        level: reader.opt("level")?.unwrap_or_default(),
        area_id: reader.opt("area_id")?,
        room: reader.opt("room")?.unwrap_or_default(),
        drop_id: reader.opt("drop_id")?,
        drop_tag: reader.opt("drop_tag")?,
        pose_id: reader.opt("pose_id")?,
        affix: reader.ids("affix")?,
        is_oneoff: reader.flag("isOneoff")?,
        persistent: reader.flag("persistent")?,
        disable_wander: reader.flag("disable_wander")?,
        is_elite: reader.flag("is_elite")?,
        is_light_config: reader.flag("is_light_config")?,
        title_id: reader.opt("title_id")?,
        special_name_id: reader.opt("special_name_id")?,
        ai_config_id: reader.opt("ai_config_id")?,
        vision_level: vision_level(reader)?,
        tag: reader.opt("tag")?.unwrap_or_default(),
        kill_score: reader.opt("kill_score")?.unwrap_or_default(),
        guest_ban_drop: reader.opt("guest_ban_drop")?.unwrap_or_default(),
        ban_excel_drop: reader.flag("ban_excel_drop")?,
        climate_area_id: reader.opt("climate_area_id")?.unwrap_or_default(),
        server_global_values: server_global_values(reader)?,
        mark_flag: reader.opt("mark_flag")?.unwrap_or_default(),
    })
}

/// Negative reads as `None`, so an unknown constant (-1) keeps the group.
fn vision_level(reader: &TableReader) -> Result<Option<u32>, LuaError> {
    match reader.opt::<i64>("vision_level")? {
        Some(level) if level < 0 => Ok(None),
        Some(level) => u32::try_from(level)
            .map(Some)
            .map_err(|cause| reader.error("vision_level", cause)),
        None => Ok(None),
    }
}

fn gadget(reader: &TableReader) -> Result<GadgetScript, LuaError> {
    let explore = match reader.child("explore")? {
        Some(explore) => Some(Explore {
            name: explore.req("name")?,
            exp: explore.opt("exp")?.unwrap_or_default(),
        }),
        None => None,
    };
    let boss_chest = boss_chest(reader)?;

    Ok(GadgetScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        gadget_id: reader.req::<u32>("gadget_id")?.into(),
        pos: reader.vec3("pos")?,
        rot: reader.vec3_or_zero("rot")?,
        level: reader.opt("level")?.unwrap_or_default(),
        state: reader.opt("state")?,
        area_id: reader.opt("area_id")?,
        room: reader.opt("room")?.unwrap_or_default(),
        drop_tag: reader.opt("drop_tag")?,
        drop_id: reader.opt("drop_id")?,
        chest_drop_id: reader.opt("chest_drop_id")?,
        drop_count: reader.opt("drop_count")?,
        boss_chest,
        is_blossom_chest: reader.flag("is_blossom_chest")?,
        route_id: reader.opt("route_id")?,
        start_route: reader.opt("start_route")?.unwrap_or(true),
        flow_platform: None,
        point_type: reader.opt("point_type")?,
        interact_id: reader.opt("interact_id")?,
        owner: reader.opt::<u32>("owner")?.map(ConfigId),
        explore,
        is_oneoff: reader.flag("isOneoff")?,
        persistent: reader.flag("persistent")?,
        showcutscene: reader.flag("showcutscene")?,
        autopick: reader.flag("autopick")?,
        is_use_point_array: reader.flag("is_use_point_array")?,
        mark_flag: reader.opt("mark_flag")?,
        draft_id: reader.opt("draft_id")?,
        offering_id: offering_id(reader)?,
        vision_level: vision_level(reader)?,
        is_enable_interact: reader.opt("is_enable_interact")?.unwrap_or(true),
        talk_state: reader.opt("talk_state")?.unwrap_or_default(),
        worktop_config: worktop_config(reader)?,
        arguments: reader.ids("arguments")?,
        is_guest_can_operate: reader.flag("is_guest_can_operate")?,
        fishing_id: reader.opt("fishing_id")?,
        fishing_areas: reader.ids("fishing_areas")?,
        guest_ban_drop: reader.opt("guest_ban_drop")?.unwrap_or_default(),
        crucible_config: crucible_config(reader).unwrap_or_else(|error| {
            warn!("{error}; the gadget gets no play");
            None
        }),
        server_global_values: server_global_values(reader)?,
    })
}

fn server_global_values(reader: &TableReader) -> Result<BTreeMap<String, f32>, LuaError> {
    Ok(reader
        .opt("server_global_value_config")?
        .unwrap_or_default())
}

fn offering_id(reader: &TableReader) -> Result<u32, LuaError> {
    let Some(offering) = reader.child("offering_config")? else {
        return Ok(0);
    };

    Ok(offering.opt("offering_id")?.unwrap_or_default())
}

fn crucible_config(reader: &TableReader) -> Result<Option<CrucibleConfig>, LuaError> {
    let Some(crucible) = reader.child("crucible_config")? else {
        return Ok(None);
    };

    let progress_stage = crucible.array("progress_stage")?;
    if progress_stage.is_empty() {
        return Ok(None);
    }

    Ok(Some(CrucibleConfig {
        duration_s: crucible.opt("duration")?.unwrap_or_default(),
        start_cd_s: crucible.opt("start_cd")?.unwrap_or_default(),
        progress_stage,
        mp_play_id: crucible.opt("mp_play_id")?.unwrap_or_default(),
    }))
}

fn boss_chest(reader: &TableReader) -> Result<Option<BossChestConfig>, LuaError> {
    let Some(boss_chest) = reader.child("boss_chest")? else {
        return Ok(None);
    };

    let monster = boss_chest.opt::<u32>("monster_config_id")?.unwrap_or(0);
    if monster == 0 {
        return Ok(None);
    }

    Ok(Some(BossChestConfig {
        monster_config_id: ConfigId(monster),
        resin: boss_chest.opt("resin")?.unwrap_or_default(),
        life_time_s: boss_chest.opt("life_time")?.unwrap_or_default(),
        take_num: boss_chest.opt("take_num")?.unwrap_or_default(),
    }))
}

fn worktop_config(reader: &TableReader) -> Result<Option<WorktopConfig>, LuaError> {
    let Some(config) = reader.child("worktop_config")? else {
        return Ok(None);
    };

    Ok(Some(WorktopConfig {
        init_options: config.ids::<u32>("init_options")?.into_iter().collect(),
        is_persistent: config.flag("is_persistent")?,
    }))
}

fn npc(reader: &TableReader) -> Result<NpcScript, LuaError> {
    Ok(NpcScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        npc_id: reader.req::<u32>("npc_id")?.into(),
        pos: reader.vec3("pos")?,
        rot: reader.vec3_or_zero("rot")?,
        area_id: reader.opt("area_id")?,
        room: reader.opt("room")?.unwrap_or_default(),
    })
}

fn region(reader: &TableReader) -> Result<RegionScript, LuaError> {
    let size = reader
        .child("size")?
        .map(|size| size.as_vec3())
        .transpose()?;
    let mut point_array = Vec::new();
    for point in reader.list("point_array")? {
        point_array.push(point.as_vec2("y")?);
    }

    Ok(RegionScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        shape: reader.opt("shape")?.unwrap_or_default(),
        pos: reader.vec3("pos")?,
        radius: reader.opt("radius")?,
        size,
        height: reader.opt("height")?,
        point_array,
        area_id: reader.opt("area_id")?,
        vision_type_list: reader.ids("vision_type_list")?,
        is_trigger_reload_group: reader.flag("is_trigger_reload_group")?,
        ability_group_list: reader.array("ability_group_list")?,
        team_ability_group_list: reader.array("team_ability_group_list")?,
    })
}

fn point(reader: &TableReader) -> Result<PointScript, LuaError> {
    Ok(PointScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        pos: reader.vec3("pos")?,
        rot: reader.vec3_or_zero("rot")?,
        tag: reader.opt("tag")?.unwrap_or_default(),
    })
}

fn monster_pool(reader: &TableReader) -> Result<GroupMonsterPool, LuaError> {
    Ok(GroupMonsterPool {
        pool_id: reader.req("pool_id")?,
        rand_weight: reader.opt("rand_weight")?.unwrap_or_default(),
    })
}

/// A level 0 monster spawns at 1.
pub(crate) fn extract_pools(root: &TableReader) -> Result<Vec<MonsterPoolScript>, LuaError> {
    let mut pools = Vec::new();
    for pool in root.list("pools")? {
        let mut monsters = Vec::new();
        for entry in pool.list("monsters")? {
            let mut monster = monster(&entry)?;
            monster.level = monster.level.max(1);
            monsters.push(monster);
        }

        pools.push(MonsterPoolScript { pool_id: pool.req("pool_id")?, monsters });
    }

    Ok(pools)
}

fn trigger(reader: &TableReader) -> Result<TriggerScript, LuaError> {
    Ok(TriggerScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        name: reader.req("name")?,
        event: reader.opt("event")?.unwrap_or_default(),
        source: reader.opt("source")?.unwrap_or_default(),
        condition: function_name(reader, "condition")?,
        action: function_name(reader, "action")?,
        trigger_count: reader
            .opt::<i64>("trigger_count")?
            .map_or(1, |count| count as u32),
        forbid_guest: reader.flag("forbid_guest")?,
        tag: reader.opt("tag")?,
    })
}

fn function_name(reader: &TableReader, key: &str) -> Result<Option<String>, LuaError> {
    Ok(reader.opt::<String>(key)?.filter(|name| !name.is_empty()))
}

fn variable(reader: &TableReader) -> Result<VariableScript, LuaError> {
    Ok(VariableScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        name: reader.req("name")?,
        value: reader.req("value")?,
        no_refresh: reader.flag("no_refresh")?,
        variable_type: variable_type(reader)?,
    })
}

/// Fails the group's load on anything but 0 and 1.
fn variable_type(reader: &TableReader) -> Result<u32, LuaError> {
    match reader.opt::<u32>("variable_type")?.unwrap_or_default() {
        kind @ (0 | 1) => Ok(kind),
        other => Err(reader.error("variable_type", format!("invalid variable_type {other}"))),
    }
}

fn sub_flow_type(reader: &TableReader) -> Result<SubFlowType, LuaError> {
    match reader.opt::<u32>("sub_flow_type")? {
        Some(1) => Ok(SubFlowType::WorldQuest),
        _ => Ok(SubFlowType::Default),
    }
}

/// What a suite may name.
///
/// Anything else is dropped from it with a warning.
struct Defined<'a> {
    group: GroupId,
    monsters: HashSet<ConfigId>,
    gadgets: HashSet<ConfigId>,
    regions: HashSet<ConfigId>,
    npcs: HashSet<ConfigId>,
    triggers: HashSet<&'a str>,
}

impl Defined<'_> {
    fn keep_ids(
        &self,
        suite: usize,
        kind: &str,
        ids: Vec<ConfigId>,
        defined: &HashSet<ConfigId>,
    ) -> Vec<ConfigId> {
        let group = self.group;
        let mut kept = Vec::with_capacity(ids.len());
        for id in ids {
            if defined.contains(&id) {
                kept.push(id);
            } else {
                warn!("group {group}: suite {suite} names undefined {kind} {id}, dropped");
            }
        }

        kept
    }

    fn keep_triggers(&self, suite: usize, names: Vec<String>) -> Vec<String> {
        let group = self.group;
        let mut kept = Vec::with_capacity(names.len());
        for name in names {
            if self.triggers.contains(name.as_str()) {
                kept.push(name);
            } else {
                warn!("group {group}: suite {suite} names undefined trigger {name}, dropped");
            }
        }

        kept
    }
}

fn suite(reader: &TableReader, number: usize, defined: &Defined) -> Result<SuiteScript, LuaError> {
    Ok(SuiteScript {
        monsters: defined.keep_ids(
            number,
            "monster",
            reader.ids("monsters")?,
            &defined.monsters,
        ),
        gadgets: defined.keep_ids(number, "gadget", reader.ids("gadgets")?, &defined.gadgets),
        regions: defined.keep_ids(number, "region", reader.ids("regions")?, &defined.regions),
        npcs: defined.keep_ids(number, "npc", reader.ids("npcs")?, &defined.npcs),
        triggers: defined.keep_triggers(number, reader.array("triggers")?),
        rand_weight: reader.opt("rand_weight")?.unwrap_or(10),
        ban_refresh: reader.flag("ban_refresh")?,
    })
}

fn disk_suite(
    reader: &TableReader,
    number: u32,
    defined: &Defined,
) -> Result<SuiteDiskScript, LuaError> {
    let suite = usize::try_from(number).unwrap_or(usize::MAX);
    let mut gadgets = Vec::new();
    for gadget in reader.members("gadgets")? {
        let flow = flow_gadget(&gadget)?;
        if defined.gadgets.contains(&flow.config_id) {
            gadgets.push(flow);
        } else {
            let group = defined.group;
            let id = flow.config_id;
            warn!("group {group}: suite disk {number} names undefined gadget {id}, dropped");
        }
    }

    let mut variables = BTreeMap::new();
    for variable in reader.members("variables")? {
        variables.insert(variable.req("name")?, variable.req("value")?);
    }

    let mut monsters = Vec::new();
    for monster in reader.members("monsters")? {
        monsters.push(monster.req::<u32>("config_id")?.into());
    }

    Ok(SuiteDiskScript {
        monsters: defined.keep_ids(suite, "monster", monsters, &defined.monsters),
        gadgets,
        regions: defined.keep_ids(suite, "region", reader.ids("regions")?, &defined.regions),
        npcs: defined.keep_ids(suite, "npc", reader.ids("npcs")?, &defined.npcs),
        triggers: defined.keep_triggers(suite, reader.array("triggers")?),
        variables,
    })
}

fn flow_gadget(reader: &TableReader) -> Result<FlowGadgetScript, LuaError> {
    let platform = match reader.child("platform_info")? {
        Some(platform) => Some(FlowPlatform {
            point_id: platform.opt("point_id")?.unwrap_or_default(),
            move_type: platform.opt("move_type")?.unwrap_or_default(),
            route_id: platform.opt("route_id")?.unwrap_or_default(),
            route_index: platform.opt("route_index")?.unwrap_or_default(),
            is_started: platform.flag("is_started")?,
        }),
        None => None,
    };
    Ok(FlowGadgetScript {
        config_id: reader.req::<u32>("config_id")?.into(),
        state: reader.opt("state")?.unwrap_or_default(),
        platform,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;

    use super::*;
    use crate::vm::test_vm;

    #[test]
    fn pools_read_each_monster_with_its_tag_and_level_0_as_1() {
        let source = r#"
pools = {
    { pool_id = 1004, monsters = {
        { config_id = 1004001, monster_id = 25010201, tag = 2, pos = { x = 0, y = 0, z = 0 }, rot = { x = 0, y = 0, z = 0 }, level = 1, ai_config_id = 7 },
        { config_id = 1004002, monster_id = 25030201, pos = { x = 0, y = 0, z = 0 }, level = 0 },
    } },
}
"#;
        let path = "Scene/3/scene3_monster.pool.lua";
        let pools = test_vm(&[(path, source)])
            .load_monster_pools(SceneId(3))
            .unwrap();

        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0].pool_id, 1004);
        let monsters = &pools[0].monsters;
        assert_eq!((monsters[0].tag, monsters[0].level), (2, 1));
        assert_eq!(monsters[0].ai_config_id, Some(7));
        assert_eq!((monsters[1].tag, monsters[1].level), (0, 1));
    }

    const PATH: &str = "Scene/3/scene3_group133001004.lua";

    fn load(source: &str) -> Result<std::sync::Arc<GroupScript>, LuaError> {
        load_with(source, &[])
    }

    fn load_with(
        source: &str,
        common: &[(&str, &str)],
    ) -> Result<std::sync::Arc<GroupScript>, LuaError> {
        let mut sources = vec![(PATH, source)];
        sources.extend_from_slice(common);

        test_vm(&sources).load_group(SceneId(3), GroupId(133001004))
    }

    const FULL: &str = r#"
local base_info = { group_id = 133001004 }
monsters = {
	{ config_id = 4100, monster_id = 21010101, pos = { x = 1.5, y = 2, z = 3 }, rot = { x = 0, y = 90, z = 0 }, level = 20, drop_tag = "丘丘人", isOneoff = true, affix = { 1001, 1002 }, pose_id = 9003, area_id = 1, is_light_config = true }
}
npcs = {
	{ config_id = 4200, npc_id = 1500, pos = { x = 4, y = 5, z = 6 }, rot = { x = 0, y = 0, z = 0 }, area_id = 1 }
}
gadgets = {
	{ config_id = 4001, gadget_id = 70710006, pos = { x = 1949.434, y = 208.261, z = -1524.373 }, rot = { x = 0.000, y = 258.824, z = 0.000 }, level = 1, persistent = true, area_id = 1 },
	{ config_id = 4004, gadget_id = 70211131, pos = { x = 1943.072, y = 206.447, z = -1526.152 }, rot = { x = 0.000, y = 267.569, z = 0.000 }, level = 1, drop_tag = "解谜超级蒙德", state = GadgetState.ChestLocked, showcutscene = true, isOneoff = true, persistent = true, explore = { name = "chest", exp = 1 }, area_id = 1, autopick = true }
}
regions = {
	{ config_id = 4007, shape = RegionShape.SPHERE, radius = 10, pos = { x = 1988.595, y = 221.444, z = -1564.204 }, area_id = 1 }
}
triggers = {
	{ config_id = 1004007, name = "ENTER_REGION_4007", event = EventType.EVENT_ENTER_REGION, source = "", condition = "condition_EVENT_ENTER_REGION_4007", action = "action_EVENT_ENTER_REGION_4007", trigger_count = 0 },
	{ config_id = 1004008, name = "GADGET_STATE_CHANGE_4008", event = EventType.EVENT_GADGET_STATE_CHANGE, source = "", condition = "", action = "", tag = "chest" },
	{ config_id = 1004009, name = "ANY_MONSTER_DIE_4009", event = EventType.EVENT_ANY_MONSTER_DIE, source = "4100", condition = "condition_EVENT_ANY_MONSTER_DIE_4009", action = "action_EVENT_ANY_MONSTER_DIE_4009", forbid_guest = true }
}
variables = {
	{ config_id = 1, name = "destroyed", value = 0, no_refresh = true },
	{ config_id = 2, name = "reached", value = 3, no_refresh = false }
}
init_config = {
	suite = 1,
	end_suite = 2,
	rand_suite = false
}
suites = {
	{
		monsters = { 4100 },
		gadgets = { 4001 },
		regions = { 4007 },
		triggers = { "ENTER_REGION_4007", "ANY_MONSTER_DIE_4009" },
		rand_weight = 100,
		ban_refresh = true
	},
	{
		monsters = { },
		gadgets = { 4001, 4004 },
		regions = { },
		triggers = { "GADGET_STATE_CHANGE_4008" },
		npcs = { 4200 },
		rand_weight = 100
	}
}
garbages = {
	gadgets = {
		{ config_id = 4900, gadget_id = 70220005, pos = { x = 7, y = 8, z = 9 }, rot = { x = 0, y = 0, z = 0 }, level = 1 }
	}
}
function condition_EVENT_ENTER_REGION_4007(context, evt) return true end
"#;

    #[test]
    fn a_group_reads_its_monster_pools_with_their_weights() {
        let source = "monster_pools = {
            { pool_id = 1004, rand_weight = 100 },
            { pool_id = 1005 }
        }";

        let group = load(source).unwrap();

        let pool = |pool_id, rand_weight| GroupMonsterPool { pool_id, rand_weight };
        assert_eq!(group.monster_pools, [pool(1004, 100), pool(1005, 0)]);
        assert!(load(FULL).unwrap().monster_pools.is_empty());
    }

    #[test]
    fn group_extraction_reads_gadgets_triggers_variables_suites_and_init_config() {
        let group = load(FULL).unwrap();
        assert_eq!(group.id, GroupId(133001004));

        let chest = &group.gadgets[1];
        assert_eq!(chest.config_id, ConfigId(4004));
        assert_eq!(chest.gadget_id, GadgetId(70211131));
        assert_eq!(chest.pos, Vec3::new(1943.072, 206.447, -1526.152));
        assert_eq!(chest.state, Some(101));
        assert_eq!(chest.drop_tag.as_deref(), Some("解谜超级蒙德"));
        assert!(chest.showcutscene && chest.is_oneoff && chest.persistent);
        assert!(chest.autopick && !group.gadgets[0].autopick);
        assert_eq!(
            chest.explore,
            Some(Explore { name: "chest".into(), exp: 1 })
        );
        assert_eq!(group.gadgets[0].state, None);
        assert_eq!(group.npcs[0].npc_id, NpcId(1500));
        assert_eq!(group.regions[0].shape, 1);
        assert_eq!(group.regions[0].radius, Some(10.0));

        let triggers: Vec<_> = group
            .triggers
            .iter()
            .map(|t| (t.name.as_str(), t.event))
            .collect();
        assert_eq!(
            triggers,
            [
                ("ENTER_REGION_4007", 4),
                ("GADGET_STATE_CHANGE_4008", 7),
                ("ANY_MONSTER_DIE_4009", 1)
            ]
        );
        assert_eq!(group.triggers[2].source, "4100");
        assert!(group.triggers[2].forbid_guest);
        assert_eq!(group.triggers[1].tag.as_deref(), Some("chest"));

        assert_eq!(group.variables[1].name, "reached");
        assert_eq!(group.variables[1].value, 3);
        assert!(group.variables[0].no_refresh);

        assert_eq!(group.suites.len(), 2);
        assert_eq!(group.suites[0].monsters, [ConfigId(4100)]);
        assert_eq!(
            group.suites[0].triggers,
            ["ENTER_REGION_4007", "ANY_MONSTER_DIE_4009"]
        );
        assert!(group.suites[0].ban_refresh);
        assert_eq!(group.suites[1].gadgets, [ConfigId(4001), ConfigId(4004)]);
        assert_eq!(group.suites[1].npcs, [ConfigId(4200)]);
        assert_eq!(group.suites[1].rand_weight, 100);
        assert!(!group.suites[1].ban_refresh);

        assert_eq!(
            group.init_config,
            InitConfig {
                suite: 1,
                end_suite: 2,
                rand_suite: false,
                io_type: 0,
                sub_flow_type: SubFlowType::Default,
            }
        );
        assert_eq!(group.garbage_gadgets[0].config_id, ConfigId(4900));
    }

    #[test]
    fn group_extraction_reads_points_and_region_lists() {
        let group = load(
            r#"
regions = {
	{ config_id = 213001, shape = RegionShape.CYLINDER, radius = 20, pos = { x = 2925.366, y = 269.874, z = -1281.414 }, height = 10.000, vision_type_list = { 1, 201340001 }, ability_group_list = { "Fly_Electric_Core_Play" }, team_ability_group_list = { "Firecracker_Play", "Move_Electric_Stake_Play" } },
	{ config_id = 57001, shape = RegionShape.POLYGON, pos = { x = 2552.927, y = 356.346, z = -1736.421 }, height = 47.625, point_array = { { x = 2554.280, y = -1726.399 }, { x = 2562.313, y = -1731.105 } } },
	{ config_id = 88001, shape = RegionShape.CUBIC, size = { x = 100.000, y = 50.000, z = 25.000 }, pos = { x = 378.991, y = 616.472, z = -1526.747 } }
}
points = {
	{ config_id = 250002, pos = { x = 2515.704, y = 267.611, z = -1431.277 }, rot = { x = 0.000, y = 45.000, z = 0.000 } }
}
init_config = { suite = 1 }
"#,
        )
        .unwrap();
        assert_eq!(group.regions[0].vision_type_list, [1, 201340001]);
        assert_eq!(
            group.regions[0].ability_group_list,
            ["Fly_Electric_Core_Play"]
        );
        assert_eq!(
            group.regions[0].team_ability_group_list,
            ["Firecracker_Play", "Move_Electric_Stake_Play"]
        );
        assert!(group.regions[1].team_ability_group_list.is_empty());
        assert_eq!(group.regions[0].height, Some(10.0));
        assert_eq!(
            group.regions[1].point_array,
            [
                Vec2::new(2554.28, -1726.399),
                Vec2::new(2562.313, -1731.105)
            ]
        );
        assert!(group.regions[1].vision_type_list.is_empty());
        assert_eq!(group.regions[2].size, Some(Vec3::new(100.0, 50.0, 25.0)));
        assert_eq!(group.regions[2].radius, None);
        assert_eq!(
            group.points,
            [PointScript {
                config_id: ConfigId(250002),
                pos: Vec3::new(2515.704, 267.611, -1431.277),
                rot: Vec3::new(0.0, 45.0, 0.0),
                tag: 0,
            }]
        );
    }

    #[test]
    fn triggers_appended_by_a_required_module_are_extracted() {
        let module = r#"
local Appended_Trigger = {
    { config_id = 90700001, name = "Appended_GROUP_LOAD", event = EventType.EVENT_ANY_MONSTER_DIE, source = "",
      condition = "", action = "action_Appended", trigger_count = 0 },
}

function LF_Initialize_Appended()
    for k, v in pairs(Appended_Trigger) do
        table.insert(triggers, v)
        table.insert(suites[init_config.suite].triggers, v.name)
    end
    return 0
end

function action_Appended(context, evt) return 0 end

LF_Initialize_Appended()
"#;
        let group = load_with(
            r#"
triggers = {
	{ config_id = 1004007, name = "ENTER_REGION_4007", event = EventType.EVENT_ENTER_REGION, source = "", condition = "", action = "" }
}
init_config = { suite = 1 }
suites = { { triggers = { "ENTER_REGION_4007" } } }
require "V3_0/Appended"
"#,
            &[("Common/V3_0/Appended.lua", module)],
        )
        .unwrap();
        let names: Vec<_> = group.triggers.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["ENTER_REGION_4007", "Appended_GROUP_LOAD"]);
        assert_eq!(
            group.suites[0].triggers,
            ["ENTER_REGION_4007", "Appended_GROUP_LOAD"]
        );
        assert_eq!(group.triggers[1].action.as_deref(), Some("action_Appended"));
    }

    #[test]
    fn group_extraction_reads_a_monster_vision_level_and_a_region_reload_flag_set_by_a_module() {
        let module = "monsters[1].vision_level = 3\nregions[1].is_trigger_reload_group = true";
        let group = load_with(
            r#"
monsters = {
	{ config_id = 63001, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, level = 1, vision_level = 2 },
	{ config_id = 63002, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, level = 1 }
}
regions = {
	{ config_id = 63003, shape = RegionShape.SPHERE, radius = 5, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 63004, shape = RegionShape.SPHERE, radius = 5, pos = { x = 0, y = 0, z = 0 } }
}
require "V3_0/VisionSetter"
"#,
            &[("Common/V3_0/VisionSetter.lua", module)],
        )
        .unwrap();
        assert_eq!(group.monsters[0].vision_level, Some(3));
        assert_eq!(group.monsters[1].vision_level, None);
        assert!(group.regions[0].is_trigger_reload_group);
        assert!(!group.regions[1].is_trigger_reload_group);
    }

    #[test]
    fn an_unknown_vision_level_constant_reads_as_none() {
        let group = load(
            r#"
monsters = { { config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, vision_level = VisionLevelType.VISION_LEVEL_NEARBY } }
gadgets = { { config_id = 2, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 }, vision_level = VisionLevelType.VISION_LEVEL_REMOTE } }
"#,
        )
        .unwrap();
        assert_eq!(group.monsters[0].vision_level, None);
        assert_eq!(group.gadgets[0].vision_level, None);
    }

    #[test]
    fn a_vision_level_above_u32_fails_extraction_naming_path_and_field() {
        let error = load(
            r#"
monsters = { { config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, vision_level = 4294967296 } }
"#,
        )
        .err()
        .unwrap();
        assert!(
            error
                .to_string()
                .starts_with("Scene/3/scene3_group133001004.lua: monsters[1].vision_level: "),
            "{error}"
        );
    }

    #[test]
    fn absent_fields_read_as_the_official_defaults() {
        let group = load(
            r#"
monsters = { { config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 } } }
gadgets = { { config_id = 2, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 }, explore = { name = "chest" } } }
regions = { { config_id = 3, pos = { x = 0, y = 0, z = 0 } } }
triggers = { { config_id = 4, name = "NOTHING" } }
init_config = { }
suites = { { } }
"#,
        )
        .unwrap();

        assert_eq!(group.monsters[0].level, 0);
        assert_eq!(group.gadgets[0].level, 0);
        assert!(group.gadgets[0].start_route);
        assert!(group.gadgets[0].is_enable_interact);
        assert_eq!(
            group.gadgets[0].explore.as_ref().map(|explore| explore.exp),
            Some(0)
        );
        assert_eq!(group.regions[0].shape, 0);
        assert_eq!(group.triggers[0].event, 0);
        assert_eq!(group.suites[0].rand_weight, 10);
        assert_eq!(group.init_config, InitConfig::default());
    }

    #[test]
    fn monsters_gadgets_and_npcs_read_their_room_absent_as_zero() {
        let group = load(
            r#"
monsters = {
	{ config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, room = 100401 },
	{ config_id = 2, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 } }
}
gadgets = {
	{ config_id = 3, gadget_id = 70800272, pos = { x = 0, y = 0, z = 0 }, room = 100402 },
	{ config_id = 4, gadget_id = 70800272, pos = { x = 0, y = 0, z = 0 } }
}
npcs = {
	{ config_id = 5, npc_id = 20218, pos = { x = 0, y = 0, z = 0 }, room = 100401 },
	{ config_id = 6, npc_id = 20218, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        let monsters: Vec<_> = group.monsters.iter().map(|monster| monster.room).collect();
        let gadgets: Vec<_> = group.gadgets.iter().map(|gadget| gadget.room).collect();
        let npcs: Vec<_> = group.npcs.iter().map(|npc| npc.room).collect();
        assert_eq!(monsters, [100401, 0]);
        assert_eq!(gadgets, [100402, 0]);
        assert_eq!(npcs, [100401, 0]);
    }

    #[test]
    fn monsters_and_gadgets_read_their_guest_ban_drop_absent_as_zero() {
        let group = load(
            r#"
monsters = {
	{ config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, guest_ban_drop = 63 },
	{ config_id = 2, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 } }
}
gadgets = {
	{ config_id = 3, gadget_id = 70290151, pos = { x = 0, y = 0, z = 0 }, guest_ban_drop = 3 },
	{ config_id = 4, gadget_id = 70290151, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        let monsters: Vec<_> = group
            .monsters
            .iter()
            .map(|monster| monster.guest_ban_drop)
            .collect();
        let gadgets: Vec<_> = group
            .gadgets
            .iter()
            .map(|gadget| gadget.guest_ban_drop)
            .collect();
        assert_eq!(monsters, [63, 0]);
        assert_eq!(gadgets, [3, 0]);
    }

    #[test]
    fn a_monster_reads_its_ban_excel_drop_absent_as_false() {
        let group = load(
            r#"
monsters = {
	{ config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, ban_excel_drop = true },
	{ config_id = 2, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();

        let banned: Vec<_> = group
            .monsters
            .iter()
            .map(|monster| monster.ban_excel_drop)
            .collect();
        assert_eq!(banned, [true, false]);
    }

    #[test]
    fn a_monster_reads_its_climate_area_id_absent_as_zero() {
        let group = load(
            r#"
monsters = {
	{ config_id = 1, monster_id = 28050103, pos = { x = 0, y = 0, z = 0 }, climate_area_id = 1 },
	{ config_id = 2, monster_id = 28050103, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();

        let areas: Vec<_> = group
            .monsters
            .iter()
            .map(|monster| monster.climate_area_id)
            .collect();
        assert_eq!(areas, [1, 0]);
    }

    #[test]
    fn gadget_extraction_reads_the_talk_state_absent_as_zero() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70900379, pos = { x = 0, y = 0, z = 0 }, talk_state = 6800004 },
	{ config_id = 2, gadget_id = 70900379, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        let states: Vec<_> = group
            .gadgets
            .iter()
            .map(|gadget| gadget.talk_state)
            .collect();
        assert_eq!(states, [6800004, 0]);
    }

    #[test]
    fn gadget_extraction_reads_the_worktop_config() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 }, worktop_config = { is_persistent = true, init_options = { 7, 3, 7 } } },
	{ config_id = 2, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 }, worktop_config = { init_options = { } } },
	{ config_id = 3, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        let configs: Vec<_> = group
            .gadgets
            .iter()
            .map(|gadget| gadget.worktop_config.clone())
            .collect();
        let persistent = WorktopConfig {
            init_options: BTreeSet::from([3, 7]),
            is_persistent: true,
        };
        assert_eq!(
            configs,
            [Some(persistent), Some(WorktopConfig::default()), None]
        );
    }

    #[test]
    fn a_crucible_config_is_read_only_with_a_progress_stage() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70950123, pos = { x = 12, y = 4, z = -30 }, crucible_config = { duration = 240, start_cd = 5, progress_stage = { 0, 400, 1600 }, mp_play_id = 12 } },
	{ config_id = 2, gadget_id = 70950123, pos = { x = 14, y = 4, z = -30 }, crucible_config = { duration = 240, progress_stage = {} } },
	{ config_id = 3, gadget_id = 70950123, pos = { x = 16, y = 4, z = -30 } }
}
"#,
        )
        .unwrap();

        let configs: Vec<_> = group
            .gadgets
            .iter()
            .map(|gadget| gadget.crucible_config.clone())
            .collect();
        let crucible = CrucibleConfig {
            duration_s: 240,
            start_cd_s: 5,
            progress_stage: vec![0, 400, 1600],
            mp_play_id: 12,
        };
        assert_eq!(configs, [Some(crucible), None, None]);
    }

    #[test]
    fn a_malformed_crucible_config_is_ignored_and_the_group_still_loads() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70950123, pos = { x = 12, y = 4, z = -30 }, crucible_config = 240 },
	{ config_id = 2, gadget_id = 70950123, pos = { x = 14, y = 4, z = -30 }, crucible_config = { duration = -240, progress_stage = { 0, 400 } } },
	{ config_id = 3, gadget_id = 70950123, pos = { x = 16, y = 4, z = -30 }, crucible_config = { duration = 240, progress_stage = { 0, 0.5 } } }
}
"#,
        )
        .unwrap();

        let configs: Vec<_> = group
            .gadgets
            .iter()
            .map(|gadget| gadget.crucible_config.clone())
            .collect();
        assert_eq!(configs, [None, None, None]);
    }

    #[test]
    fn gadget_extraction_reads_boss_and_blossom_chests_as_official_picks_them() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70210106, pos = { x = 0, y = 0, z = 0 }, drop_tag = "boss", boss_chest = { monster_config_id = 1001, resin = 60, life_time = 1800, take_num = 1 } },
	{ config_id = 2, gadget_id = 70210106, pos = { x = 0, y = 0, z = 0 }, boss_chest = { monster_config_id = 0 } },
	{ config_id = 3, gadget_id = 70210113, pos = { x = 0, y = 0, z = 0 }, chest_drop_id = 1000100, is_blossom_chest = true },
	{ config_id = 4, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        let kinds: Vec<_> = group
            .gadgets
            .iter()
            .map(|gadget| (gadget.boss_chest, gadget.is_blossom_chest))
            .collect();
        let boss = BossChestConfig {
            monster_config_id: ConfigId(1001),
            resin: 60,
            life_time_s: 1800,
            take_num: 1,
        };
        assert_eq!(
            kinds,
            [
                (Some(boss), false),
                (None, false),
                (None, true),
                (None, false)
            ]
        );
    }

    const FLOW: &str = r#"
monsters = { { config_id = 1, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 } } }
gadgets = {
	{ config_id = 2, gadget_id = 70350083, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 3, gadget_id = 70900379, pos = { x = 0, y = 0, z = 0 } }
}
regions = { { config_id = 4, pos = { x = 0, y = 0, z = 0 } } }
triggers = { { config_id = 5, name = "GADGET_CREATE_5", event = 1 } }
init_config = { io_type = 1, sub_flow_type = 1, suite = 1, end_suite = 2, rand_suite = false }
suite_disk = {
	[1] = {
		gadgets = {
			{ config_id = 2, state = 0 },
			{ config_id = 3, state = 201, platform_info = { point_id = 7, move_type = 1, route_id = 300100, route_index = 5, is_started = true } }
		},
		monsters = { { config_id = 1 } },
		regions = { 4 },
		triggers = { "GADGET_CREATE_5", "MISSING" },
		npcs = { },
		variables = {
			{ config_id = 1, name = "isFinished", value = 0, no_refresh = true },
			{ config_id = 2, name = "stage", value = 2, no_refresh = false }
		}
	},
	[3] = {
		gadgets = { { config_id = 2, state = 202 }, { config_id = 99, state = 0 } },
		monsters = { }, regions = { }, triggers = { }, npcs = { }, variables = { }
	}
}
"#;

    #[test]
    fn a_flow_group_reads_its_io_type_sub_flow_type_and_suite_disk() {
        let group = load(FLOW).unwrap();
        assert!(group.init_config.is_flow());
        assert_eq!(group.init_config.sub_flow_type, SubFlowType::WorldQuest);
        assert!(group.suites.is_empty());
        assert_eq!(group.suite_disk.keys().copied().collect::<Vec<_>>(), [1, 3]);

        let first = &group.suite_disk[&1];
        assert_eq!(first.monsters, [ConfigId(1)]);
        assert_eq!(first.regions, [ConfigId(4)]);
        assert_eq!(first.triggers, ["GADGET_CREATE_5"]);
        assert_eq!(
            first.variables,
            BTreeMap::from([("isFinished".to_owned(), 0), ("stage".to_owned(), 2)])
        );
        let platform = FlowPlatform {
            point_id: 7,
            move_type: MOVING_PLATFORM_USE_CONFIG,
            route_id: 300100,
            route_index: 5,
            is_started: true,
        };

        let seelie = FlowGadgetScript {
            config_id: ConfigId(3),
            state: 201,
            platform: Some(platform),
        };

        let plain = FlowGadgetScript {
            config_id: ConfigId(2),
            ..FlowGadgetScript::default()
        };

        assert_eq!(first.gadgets, [plain, seelie]);

        let third = &group.suite_disk[&3];
        assert_eq!(third.gadgets.len(), 1);
        assert_eq!(third.gadgets[0].state, 202);
    }

    #[test]
    fn a_group_without_io_type_is_not_flow() {
        let group = load(FULL).unwrap();
        assert_eq!(group.init_config.io_type, 0);
        assert!(!group.init_config.is_flow());
        assert!(group.suite_disk.is_empty());
    }

    #[test]
    fn a_variable_type_reads_absent_as_normal_and_fails_out_of_range() {
        let group = load(
            r#"variables = {
	{ config_id = 1, name = "SGV_Stone", value = 0, no_refresh = true, variable_type = 1 },
	{ config_id = 2, name = "plain", value = 0 }
}"#,
        )
        .unwrap();
        let kinds: Vec<_> = group.variables.iter().map(|v| v.variable_type).collect();
        assert_eq!(kinds, [1, 0]);
        let error =
            load(r#"variables = { { config_id = 1, name = "x", value = 0, variable_type = 2 } }"#)
                .err()
                .unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_group133001004.lua: variables[1].variable_type: invalid variable_type 2"
        );
    }

    #[test]
    fn gadget_arguments_and_the_guest_flag_read_absent_as_empty_and_false() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 }, arguments = { 0, 10, 5 }, is_guest_can_operate = true },
	{ config_id = 2, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        assert_eq!(group.gadgets[0].arguments, [0, 10, 5]);
        assert!(group.gadgets[0].is_guest_can_operate);
        assert!(group.gadgets[1].arguments.is_empty());
        assert!(!group.gadgets[1].is_guest_can_operate);
    }

    #[test]
    fn follow_entity_on_a_gadget_or_region_fills_the_follow_map() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1001, gadget_id = 77307001, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 1004, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 }, follow_entity = 1001 }
}
regions = {
	{ config_id = 1005, shape = RegionShape.SPHERE, radius = 2, pos = { x = 0, y = 0, z = 0 }, follow_entity = 1002 },
	{ config_id = 1006, shape = RegionShape.SPHERE, radius = 40, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();

        let expected = BTreeMap::from([
            (ConfigId(1004), ConfigId(1001)),
            (ConfigId(1005), ConfigId(1002)),
        ]);
        assert_eq!(group.pos_follow, expected);
    }

    #[test]
    fn follow_entity_on_a_monster_fills_the_follow_map() {
        let group = load(
            r#"
monsters = {
	{ config_id = 1007, monster_id = 21010101, pos = { x = 0, y = 0, z = 0 }, follow_entity = 1001 }
}
"#,
        )
        .unwrap();

        let expected = BTreeMap::from([(ConfigId(1007), ConfigId(1001))]);
        assert_eq!(group.pos_follow, expected);
    }

    #[test]
    fn a_fish_pool_gadget_reads_its_fishing_id_and_areas() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 108001, gadget_id = 70950099, pos = { x = 0, y = 0, z = 0 }, persistent = true, fishing_id = 23, fishing_areas = { 100025 } },
	{ config_id = 2, gadget_id = 70360001, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        assert_eq!(group.gadgets[0].fishing_id, Some(23));
        assert_eq!(group.gadgets[0].fishing_areas, [100025]);
        assert_eq!(group.gadgets[1].fishing_id, None);
        assert!(group.gadgets[1].fishing_areas.is_empty());
    }

    #[test]
    fn a_missing_variable_value_fails_extraction_naming_path_and_field() {
        let error = load(r#"variables = { { config_id = 1, name = "destroyed" } }"#)
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_group133001004.lua: variables[1].value: missing"
        );
    }

    #[test]
    fn a_suite_naming_an_undefined_trigger_drops_only_that_entry() {
        let group = load(
            r#"
gadgets = { { config_id = 1, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } } }
triggers = { { config_id = 10, name = "KNOWN", event = 1 } }
suites = { { gadgets = { 1, 2 }, triggers = { "MISSING", "KNOWN" }, rand_weight = 100 } }
init_config = { suite = 1 }
"#,
        )
        .unwrap();
        assert_eq!(group.suites[0].triggers, ["KNOWN"]);
        assert_eq!(group.suites[0].gadgets, [ConfigId(1)]);
        assert_eq!(group.suites[0].rand_weight, 100);
    }

    #[test]
    fn members_written_as_a_keyed_table_load_in_key_order() {
        let group = load(
            r#"
monsters = {
	[94009] = { config_id = 94009, monster_id = 21020101, pos = { x = 0, y = 0, z = 0 } },
	[94006] = { config_id = 94006, monster_id = 21010701, pos = { x = 0, y = 0, z = 0 } }
}
gadgets = {
	[7] = { config_id = 7, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } }
}
suites = { { monsters = { 94009, 94006 }, gadgets = { 7 } } }
"#,
        )
        .unwrap();
        let monsters: Vec<_> = group.monsters.iter().map(|m| m.config_id).collect();
        assert_eq!(monsters, [ConfigId(94006), ConfigId(94009)]);
        assert_eq!(group.suites[0].monsters, [ConfigId(94009), ConfigId(94006)]);
        assert_eq!(group.suites[0].gadgets, [ConfigId(7)]);
    }

    #[test]
    fn a_variable_added_under_its_name_loads_after_the_listed_ones() {
        let group = load(
            r#"
variables = { { config_id = 1, name = "listed", value = 0 } }
variables["added"] = { config_id = 2, name = "added", value = 1 }
variables["also"] = { config_id = 3, name = "also", value = 2 }
"#,
        )
        .unwrap();
        let names: Vec<_> = group.variables.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["listed", "added", "also"]);
    }

    #[test]
    fn a_member_that_is_not_a_table_names_its_key_in_the_path() {
        let error = load(r#"gadgets = { [5] = 70210101 }"#).err().unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_group133001004.lua: gadgets[5]: expected a table, got integer"
        );
    }

    #[test]
    fn listed_and_later_keyed_members_load_in_integer_key_order() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 2, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 9, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } }
}
gadgets[3001] = { config_id = 3001, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } }
gadgets[0] = { config_id = 7, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } }
"#,
        )
        .unwrap();
        let ids: Vec<_> = group.gadgets.iter().map(|g| g.config_id).collect();
        assert_eq!(
            ids,
            [
                ConfigId(7),
                ConfigId(1),
                ConfigId(2),
                ConfigId(9),
                ConfigId(3001)
            ]
        );
    }

    #[test]
    fn a_member_under_a_boolean_key_fails_naming_the_table() {
        let error = load(r#"gadgets = { [true] = { config_id = 1 } }"#)
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_group133001004.lua: gadgets: unexpected boolean key Boolean(true)"
        );
    }

    #[test]
    fn a_keyed_member_missing_a_field_names_its_key_in_the_path() {
        let error =
            load(r#"gadgets = { [94023] = { config_id = 94023, pos = { x = 0, y = 0, z = 0 } } }"#)
                .err()
                .unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_group133001004.lua: gadgets[94023].gadget_id: missing"
        );
    }

    #[test]
    fn a_duplicate_config_id_keeps_the_first() {
        let group = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 1, gadget_id = 70210102, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .unwrap();
        assert_eq!(group.gadgets.len(), 1);
        assert_eq!(group.gadgets[0].gadget_id, GadgetId(70210101));
    }

    #[test]
    fn a_missing_gadget_id_fails_extraction_naming_path_and_field() {
        let error = load(
            r#"
gadgets = {
	{ config_id = 1, gadget_id = 70210101, pos = { x = 0, y = 0, z = 0 } },
	{ config_id = 2, pos = { x = 0, y = 0, z = 0 } }
}
"#,
        )
        .err()
        .unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_group133001004.lua: gadgets[2].gadget_id: missing"
        );
    }

    #[test]
    fn an_absent_trigger_count_reads_as_one() {
        let group = load(FULL).unwrap();
        assert_eq!(group.triggers[0].trigger_count, 0);
        assert_eq!(group.triggers[1].trigger_count, 1);
    }

    #[test]
    fn a_trigger_count_of_minus_one_reads_as_u32_max() {
        let group = load(
            r#"triggers = { { config_id = 1, name = "FOREVER", event = 1, trigger_count = -1 } }"#,
        )
        .unwrap();
        assert_eq!(group.triggers[0].trigger_count, u32::MAX);
    }

    #[test]
    fn empty_condition_and_action_strings_read_as_none() {
        let group = load(FULL).unwrap();
        assert_eq!(group.triggers[1].condition, None);
        assert_eq!(group.triggers[1].action, None);
        assert_eq!(
            group.triggers[0].condition.as_deref(),
            Some("condition_EVENT_ENTER_REGION_4007")
        );
    }

    #[test]
    fn monster_extraction_reads_is_oneoff_from_its_camel_case_key() {
        let group = load(FULL).unwrap();
        let monster = &group.monsters[0];
        assert!(monster.is_oneoff);
        assert_eq!(monster.monster_id, MonsterId(21010101));
        assert_eq!(monster.level, 20);
        assert_eq!(monster.affix, [1001, 1002]);
        assert_eq!(monster.pose_id, Some(9003));
        assert_eq!(monster.rot, Vec3::new(0.0, 90.0, 0.0));
        assert!(!monster.persistent);
    }

    #[test]
    fn monster_extraction_reads_its_kill_score_absent_as_zero() {
        let group = load(
            r#"
monsters = {
    { config_id = 1, monster_id = 21010201, pos = { x = 0, y = 0, z = 0 }, kill_score = 20 },
    { config_id = 2, monster_id = 21010201, pos = { x = 0, y = 0, z = 0 } },
}
suites = { { } }
"#,
        )
        .unwrap();

        let scores: Vec<_> = group
            .monsters
            .iter()
            .map(|monster| monster.kill_score)
            .collect();
        assert_eq!(scores, [20, 0]);
    }

    #[test]
    fn monster_extraction_reads_is_light_config() {
        let group = load(FULL).unwrap();
        assert!(group.monsters[0].is_light_config);
        assert!(!group.monsters[0].is_elite);
    }

    #[test]
    fn member_extraction_reads_the_server_values_a_line_names() {
        let group = load(
            r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 0, y = 0, z = 0 } } }
gadgets = { { config_id = 2, gadget_id = 1, pos = { x = 0, y = 0, z = 0 },
    server_global_value_config = { ["SGV_A"] = 50, ["SGV_B"] = 0.35 } } }
suites = { { } }
"#,
        )
        .unwrap();

        let named = BTreeMap::from([("SGV_A".to_owned(), 50.0), ("SGV_B".to_owned(), 0.35)]);
        assert_eq!(group.gadgets[0].server_global_values, named);
        assert!(group.monsters[0].server_global_values.is_empty());
    }

    #[test]
    fn monster_extraction_reads_mark_flag_and_zero_without_one() {
        let group = load(
            r#"
monsters = {
    { config_id = 1, monster_id = 28023001, pos = { x = 0, y = 0, z = 0 }, mark_flag = 1 },
    { config_id = 2, monster_id = 28023001, pos = { x = 0, y = 0, z = 0 } },
}
suites = { { } }
"#,
        )
        .unwrap();

        let flags: Vec<_> = group
            .monsters
            .iter()
            .map(|monster| monster.mark_flag)
            .collect();
        assert_eq!(flags, [1, 0]);
    }
}
