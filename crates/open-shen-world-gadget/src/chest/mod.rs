pub mod blossom;
pub mod boss;
pub mod reward_point;

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::{Retcode, WorldChestOpenNotify};
use open_shen_resources::{ChestDropFixRow, DropTables};
use open_shen_types::{ConfigId, DropId, GadgetId, GroupId, ItemLimitType, Uid};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;
use tracing::{debug, warn};

use crate::gadget::consts::GadgetState;
use crate::gadget::state::{set_state, write_interactable};
use crate::gadget::{Gadget, GadgetStateComp, Interactable, leave_dead, report_death};
use crate::interact::{InteractReward, ItemLimit, is_guest};
use crate::loot::item_limit::{SpawnedBy, gadget_limit, in_dungeon};
use crate::monster::level::group_spawn_level;
use crate::spawn::amber_wind::CityLevelRead;

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Chest {
    /// The script's nonzero `chest_drop_id`.
    ///
    /// Its `drop_id` is the death drop, never the chest's.
    pub drop: Option<DropId>,
    pub drop_tag: Option<String>,
    /// The script's `level`, which picks the `drop_tag` row.
    pub level: u32,
    pub kind: ChestKind,
    /// The script's `autopick`: the roll goes straight to the bag when it all fits.
    pub auto_pick: bool,
    /// Resolved at spawn: the roll counts under it.
    pub item_limit: ItemLimitType,
    /// Set at spawn on group chests only, so a client can't make one to farm.
    pub fallback: Option<FallbackKind>,
}

/// The chest component kinds.
///
/// The last is `blossom`'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChestKind {
    Common,
    Boss,
    Blossom,
}

/// What a chest gives when its own drop is missing from the pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackKind {
    Common,
    Exquisite,
    Precious,
    Luxurious,
    SearchPoint,
    /// A mora chest, such as `SceneObj_Area_Nt_Property_Prop_NataCrudeChest_01`.
    Crude,
    WorldBoss,
    WeeklyBoss,
}

/// Open-world weekly bosses and their domains cost 60, world bosses 40.
const WEEKLY_BOSS_RESIN: u32 = 60;

impl FallbackKind {
    /// Bosses by resin, the rest by config name, such as `SceneObj_Chest_Locked_Lv4_V70`.
    ///
    /// Many `Chest` gadgets are conches or murals, so a name without `Chest` gets none.
    pub(crate) fn of(script: &GadgetScript, json_name: &str) -> Option<Self> {
        if let Some(boss) = script.boss_chest {
            return Some(if boss.resin >= WEEKLY_BOSS_RESIN {
                Self::WeeklyBoss
            } else {
                Self::WorldBoss
            });
        }

        if json_name.contains("SearchPoint") {
            return Some(Self::SearchPoint);
        }

        if !json_name.contains("Chest") || json_name.contains("Empty") {
            return None;
        }

        if json_name.contains("CrudeChest") {
            return Some(Self::Crude);
        }

        let kind = match json_name
            .split('_')
            .find_map(|part| part.strip_prefix("Lv"))
        {
            Some("2") => Self::Exquisite,
            Some("3" | "4") => Self::Precious,
            Some("5") => Self::Luxurious,
            _ => Self::Common,
        };

        Some(kind)
    }

    /// A 3.4 data tag of the same kind; non-boss ones are Sumeru's, which give full Primogems.
    fn tag(self) -> &'static str {
        match self {
            Self::Common => "解谜低级须弥",
            Self::Exquisite => "解谜中级须弥",
            Self::Precious => "解谜高级须弥",
            Self::Luxurious => "解谜超级须弥",
            Self::SearchPoint => "搜刮点解谜通用须弥",
            Self::Crude => "摩拉石箱须弥",
            Self::WorldBoss => "无相之雷",
            Self::WeeklyBoss => "公子",
        }
    }
}

impl Chest {
    /// A `Server/ChestDropFix` row's fields replace the script's.
    pub(crate) fn from_script(
        script: Option<&GadgetScript>,
        fix: Option<&ChestDropFixRow>,
    ) -> Self {
        let fixed_drop = fix.and_then(|fix| fix.chest_drop_id.map(|id| id.0));
        let fixed_tag = fix.and_then(|fix| fix.drop_tag.clone());

        Self {
            drop: fixed_drop
                .or_else(|| script.and_then(|script| script.chest_drop_id))
                .filter(|id| *id != 0)
                .map(DropId),
            drop_tag: fixed_tag.or_else(|| script.and_then(|script| script.drop_tag.clone())),
            // A script line without a level reads as 0, below every tag's first row.
            level: script.map_or(0, |script| script.level.max(1)),
            kind: match script {
                Some(script) if script.boss_chest.is_some() => ChestKind::Boss,
                Some(script) if script.is_blossom_chest => ChestKind::Blossom,
                _ => ChestKind::Common,
            },
            auto_pick: script.is_some_and(|script| script.autopick),
            item_limit: ItemLimitType::NONE,
            fallback: None,
        }
    }
}

/// Quest `OpenChest` and watcher.
///
/// Ids are 0 outside any group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChestOpened {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
}

impl Event for ChestOpened {}

/// The drop of a client-made chest. A gadget that is no chest ignores it.
pub fn set_chest_drop(world: &mut World, gadget: Entity, drop: DropId) {
    if let Some(mut chest) = world.get_mut::<Chest>(gadget) {
        chest.drop = Some(drop);
    }
}

/// GM only: a common chest's drop becomes `tag`'s row at `level`, or at its own level for `None`.
pub fn set_chest_drop_tag(
    world: &mut World,
    gadget: Entity,
    tag: String,
    level: Option<u32>,
) -> bool {
    let Some(mut chest) = world.get_mut::<Chest>(gadget) else {
        return false;
    };

    if chest.kind != ChestKind::Common {
        return false;
    }

    chest.drop = None;
    chest.drop_tag = Some(tag);
    // A typo or a level below the tag's rows has to answer FAIL, not open into the fallback.
    chest.fallback = None;
    if let Some(level) = level {
        chest.level = level;
    }

    true
}

/// A quest-made chest's roll counts under the scene's one-off limit.
pub fn set_by_quest(world: &mut World, gadget: Entity) {
    let Some(scene) = world.get::<InScene>(gadget).map(|in_scene| in_scene.scene) else {
        return;
    };

    let dungeon = in_dungeon(world, scene);
    let data = world.resource::<GameData>().0.clone();
    if let Some(mut chest) = world.get_mut::<Chest>(gadget) {
        let (tag, level) = (chest.drop_tag.as_deref(), chest.level);
        chest.item_limit = gadget_limit(
            SpawnedBy::Quest,
            tag,
            level,
            &data.drops().chest_drops,
            dungeon,
        );
    }
}

/// Checks the open: any state but `Default` is locked, and guests never open.
pub(crate) fn check(world: &World, uid: Uid, gadget: Entity, chest: &Chest) -> Result<(), Retcode> {
    let state = world
        .get::<GadgetStateComp>(gadget)
        .map_or(0, |state| state.0);
    if state != GadgetState::DEFAULT {
        return Err(Retcode::CHEST_IS_LOCKED);
    }

    if is_guest(world, uid) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    if city_locked(world, gadget) {
        return Err(Retcode::CHEST_IS_LOCKED);
    }

    // Boss chests would open free at the wrong level; blossom chests claim through the seam.
    if chest.kind != ChestKind::Common {
        debug!("{:?} chest refused: not built", chest.kind);
        return Err(Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }

    Ok(())
}

/// Locked below Liyue's (city 2, the group's area 6) statue level 10.
const CITY_LOCKED_CHESTS: [(GroupId, ConfigId); 3] = [
    (GroupId(133_104_622), ConfigId(622_005)),
    (GroupId(133_104_622), ConfigId(622_018)),
    (GroupId(133_104_622), ConfigId(622_019)),
];
const LIYUE: u32 = 2;
const CITY_UNLOCK_LEVEL: u32 = 10;

fn city_locked(world: &World, gadget: Entity) -> bool {
    let Some(from) = world.get::<FromGroup>(gadget) else {
        return false;
    };

    if !CITY_LOCKED_CHESTS.contains(&(from.group_id, from.config_id)) {
        return false;
    }

    let Some(read) = world.get_resource::<CityLevelRead>() else {
        return false;
    };

    (read.0)(world, LIYUE).is_none_or(|level| level < CITY_UNLOCK_LEVEL)
}

/// Rolls the chest's own drop, else its fallback kind's at `fallback_level`.
pub(crate) fn reward(
    chest: &Chest,
    fallback_level: u32,
    drops: &DropTables,
) -> Result<InteractReward, Retcode> {
    if let Some((drop, count)) = own_drop(chest, drops) {
        return Ok(chest_roll(drop, count, chest.item_limit));
    }

    let Some(kind) = chest.fallback else {
        debug!("chest has no drop in the pack and no fallback");
        return Err(Retcode::FAIL);
    };

    let Some((drop, count, limit)) = fallback_drop(kind, fallback_level, drops) else {
        debug!(
            "{kind:?} chest fallback {:?} has no drop in the pack",
            kind.tag()
        );
        return Err(Retcode::FAIL);
    };

    static FALLBACKS: AtomicU32 = AtomicU32::new(0);
    let count_so_far = FALLBACKS.fetch_add(1, Ordering::Relaxed) + 1;
    debug!(
        "{kind:?} chest has no drop, falling back to {:?} at level {fallback_level} \
         ({count_so_far} so far)",
        kind.tag()
    );

    Ok(chest_roll(drop, count, limit))
}

/// The script's `chest_drop_id`, else its `drop_tag` row, whichever the drop tables hold first.
fn own_drop(chest: &Chest, drops: &DropTables) -> Option<(DropId, u32)> {
    let by_id = chest.drop.map(|drop| (drop, 1));
    let by_tag = chest
        .drop_tag
        .as_deref()
        .and_then(|tag| drops.chest_drops.find(tag, chest.level))
        .map(|row| (row.drop_id, row.drop_count));

    // A common chest opens empty on an empty row, as official; the boss claim refuses one.
    let usable = |&(drop, _): &(DropId, u32)| {
        drops
            .drops
            .get(drop)
            .is_some_and(|row| chest.kind != ChestKind::Boss || !row.entries.is_empty())
    };

    [by_id, by_tag].into_iter().flatten().find(usable)
}

/// The roll counts under its drop row's source type, or the output check refuses it.
fn fallback_drop(
    kind: FallbackKind,
    level: u32,
    drops: &DropTables,
) -> Option<(DropId, u32, ItemLimitType)> {
    let row = drops.chest_drops.find(kind.tag(), level.max(1))?;
    let source_type = drops.drops.get(row.drop_id)?.source_type;

    Some((row.drop_id, row.drop_count, source_type))
}

fn chest_roll(drop: DropId, count: u32, limit: ItemLimitType) -> InteractReward {
    InteractReward::Drop { drop, count, owner_items: ItemLimit::Chest(limit) }
}

/// The script level lifted by the owner's world level, as the chest's group spawns it.
pub(crate) fn fallback_level(world: &World, gadget: Entity, chest: &Chest) -> u32 {
    world.get::<FromGroup>(gadget).map_or(chest.level, |from| {
        group_spawn_level(world, from.group, chest.level)
    })
}

/// Opens the chest in order: die event, `ChestOpened`, state 102, then dead and gone.
pub(crate) fn open(world: &mut World, gadget: Entity, uid: Uid) {
    let gadget_id = world
        .get::<Gadget>(gadget)
        .map_or(GadgetId(0), |held| held.gadget_id);
    let from = world.get::<FromGroup>(gadget).copied();
    if let Some(from) = from {
        let source_eid = world.get::<InScene>(gadget).map(|in_scene| in_scene.id);
        report_death(world, gadget, from, source_eid, None);
    }

    let opened = ChestOpened {
        uid,
        gadget_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
    };

    emit(world, opened);
    announce_opened(world, gadget, &opened);

    write_interactable(world, gadget, Interactable::Disabled);
    if let Err(error) = set_state(world, gadget, GadgetState::CHEST_OPENED) {
        warn!("chest {gadget} not set opened: {error}");
    }

    if let Some(from) = from
        && let Some(mut records) = world.get_mut::<GroupRecords>(from.group)
    {
        records.opened_chests.insert(from.config_id);
    }

    leave_dead(world, gadget);
}

/// The client takes the chest's Deshret obelisk mark off the map on this.
fn announce_opened(world: &mut World, gadget: Entity, opened: &ChestOpened) {
    let in_scene = world.get::<InScene>(gadget);
    let scene_id = in_scene
        .and_then(|in_scene| world.get::<SceneRoot>(in_scene.scene))
        .map_or(0, |root| root.id.0);
    let notify = WorldChestOpenNotify {
        scene_id,
        group_id: opened.group_id.0,
        config_id: opened.config_id.0,
        ..WorldChestOpenNotify::default()
    };

    send(world, Recipient::World { except: None }, notify);
}

/// A recorded opened chest outranks script and saved state, so a refresh never closes it.
pub(crate) fn opened_start(
    world: &World,
    group: Entity,
    config: ConfigId,
    start: (u32, Interactable),
) -> (u32, Interactable) {
    let opened = world
        .get::<GroupRecords>(group)
        .is_some_and(|records| records.opened_chests.contains(&config));
    if opened {
        (GadgetState::CHEST_OPENED, Interactable::Disabled)
    } else {
        start
    }
}

#[cfg(test)]
mod tests {
    use open_shen_lua::{BossChestConfig, ChunkKey, SandboxSpec, ScriptCache, Vm, VmLimits};
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{
        GadgetBornType, GadgetStateNotify, SceneEntityDisappearNotify, VisionType,
    };
    use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig, scene_meta_scripts};
    use open_shen_types::{SceneId, SceneType, Vec3};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::suite::{ChestRecords, set_suite};

    use super::*;
    use crate::gadget::consts::GadgetType;
    use crate::gadget::{GadgetSpawn, spawn_gadget};
    use crate::interact::{InteractEffect, InteractOp, apply, plan};
    use crate::testing::{
        AUDIO_SEARCH_POINT, CHEST, CRUDE_CHEST, FIXED_GROUP, GUEST, Harness, OWNER, pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const OPENABLE: &str = ", chest_drop_id = 1000100";
    /// The `sourceType` of the test pack's `low chest` rows.
    const BIG_WORLD_CHEST: ItemLimitType = ItemLimitType::BIG_WORLD_CHEST;

    fn source(level: u32, fields: &str) -> String {
        source_for(CHEST, level, fields)
    }

    fn source_for(gadget: GadgetId, level: u32, fields: &str) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = {level}{fields} }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }}, \
             {{ config_id = 12, name = \"state\", \
               event = EventType.EVENT_GADGET_STATE_CHANGE, source = \"\", \
               action = \"action_state\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\", \"state\" }}, \
               rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n\
             function action_state(context, evt) Record(context, \"state \" .. evt.param1) end\n"
        )
    }

    fn harness(fields: &str) -> (Harness, Entity, Entity) {
        harness_at(1, fields)
    }

    fn harness_at(level: u32, fields: &str) -> (Harness, Entity, Entity) {
        let source = source(level, fields);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let chest = harness.gadget(group, 1).unwrap();
        harness.log();
        harness.sequence();

        (harness, group, chest)
    }

    fn try_open(harness: &Harness, uid: Uid, chest: Entity) -> Result<InteractEffect, Retcode> {
        let player = harness.player(uid);
        let id = harness.entity_id(chest);

        plan(&harness.world, player, id, InteractOp::Finish).map(|plan| plan.effect)
    }

    #[test]
    fn a_locked_chest_answers_chest_is_locked() {
        let (harness, _, chest) = harness(", state = GadgetState.ChestLocked");
        assert_eq!(
            try_open(&harness, OWNER, chest),
            Err(Retcode::CHEST_IS_LOCKED)
        );
    }

    #[test]
    fn a_guest_cannot_open_the_hosts_chest() {
        let (mut harness, _, chest) = harness("");
        harness.add_guest();
        let scene = harness.world.get::<InScene>(chest).unwrap().scene;
        harness.enter(GUEST, scene, AT);
        assert_eq!(
            try_open(&harness, GUEST, chest),
            Err(Retcode::NOT_IN_SELF_SCENE)
        );
    }

    #[test]
    fn the_three_liyue_chests_stay_locked_until_liyue_s_statue_reaches_level_ten() {
        for config in [622_005, 622_018, 622_019] {
            let source = format!(
                "gadgets = {{ {{ config_id = {config}, gadget_id = {CHEST}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1{OPENABLE} }} }}\n\
                 init_config = {{ suite = 1 }}\n\
                 suites = {{ {{ gadgets = {{ {config} }}, rand_weight = 100 }} }}\n"
            );
            let mut harness = Harness::new(&[(133_104_622, AT, source.as_str())]);
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);

            let group = harness.group(scene, 133_104_622).unwrap();
            let chest = harness.gadget(group, config).unwrap();
            let mut open_at = |read: CityLevelRead| {
                harness.world.insert_resource(read);
                try_open(&harness, OWNER, chest)
            };

            let below = open_at(CityLevelRead(|_, city| {
                assert_eq!(city, 2);
                Some(9)
            }));

            let no_statue = open_at(CityLevelRead(|_, _| None));
            let reached = open_at(CityLevelRead(|_, _| Some(10)));

            let locked = || Err(Retcode::CHEST_IS_LOCKED);
            assert_eq!(
                (below, no_statue, reached),
                (locked(), locked(), Ok(InteractEffect::OpenChest)),
                "config {config}"
            );
        }
    }

    #[test]
    fn another_chest_ignores_liyue_s_statue_level() {
        let (mut harness, _, chest) = harness(OPENABLE);
        harness.world.insert_resource(CityLevelRead(|_, _| Some(1)));

        assert_eq!(
            try_open(&harness, OWNER, chest),
            Ok(InteractEffect::OpenChest)
        );
    }

    #[test]
    fn opening_a_chest_records_it_and_raises_any_gadget_die() {
        let (mut harness, group, chest) = harness(", chest_drop_id = 1000100");
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        assert_eq!(planned.effect, InteractEffect::OpenChest);
        harness.sent::<GadgetStateNotify>();
        apply(&mut harness.world, planned);
        harness.settle();
        let sent = harness.sent::<GadgetStateNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.gadget_state, GadgetState::CHEST_OPENED);
        assert!(!sent[0].1.is_enable_interact);
        assert_eq!(harness.log(), ["7 died 1", "7 state 102"]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.opened_chests.contains(&ConfigId(1)));
        assert!(records.dead.contains(&(MemberKind::Gadget, ConfigId(1))));
        let opened = ChestOpened {
            uid: OWNER,
            gadget_id: CHEST,
            group_id: GroupId(7),
            config_id: ConfigId(1),
        };

        assert_eq!(harness.events::<ChestOpened>(), [opened]);
    }

    #[test]
    fn an_opened_chest_stays_opened_through_kept_refreshes() {
        let (mut harness, group, chest) = harness(OPENABLE);
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();
        for _ in 0..2 {
            set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
            harness.tick();
        }

        let again = harness
            .gadget(group, 1)
            .expect("respawned by the first refresh");
        assert_eq!(
            harness.world.get::<GadgetStateComp>(again),
            Some(&GadgetStateComp(GadgetState::CHEST_OPENED))
        );
        assert_eq!(
            try_open(&harness, OWNER, again),
            Err(Retcode::GADGET_NOT_INTERACTIVE)
        );
    }

    #[test]
    fn a_clear_refresh_after_a_kept_one_closes_the_opened_chest_again() {
        let (mut harness, group, chest) = harness(OPENABLE);
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);

        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.tick();
        set_suite(&mut harness.world, group, 1, ChestRecords::Clear).unwrap();
        harness.tick();

        let again = harness.gadget(group, 1).expect("kept by the refresh");
        assert_eq!(
            try_open(&harness, OWNER, again),
            Ok(InteractEffect::OpenChest)
        );
    }

    /// The common fallback's level 1 roll, under its drop row's source type.
    fn common_fallback() -> InteractReward {
        chest_roll(DropId(52040000), 1, BIG_WORLD_CHEST)
    }

    #[test]
    fn a_chest_whose_drop_tag_has_no_rows_falls_back() {
        let (harness, _, chest) = harness(", drop_tag = \"puzzle\"");
        assert_eq!(planned_reward(&harness, chest), common_fallback());
    }

    #[test]
    fn a_chest_whose_drop_the_pack_lacks_falls_back() {
        for fields in [", chest_drop_id = 3999", ", drop_tag = \"gone chest\""] {
            let (harness, _, chest) = harness(fields);
            assert_eq!(
                planned_reward(&harness, chest),
                common_fallback(),
                "{fields}"
            );
        }
    }

    #[test]
    fn a_chest_drop_id_the_pack_lacks_gives_way_to_the_drop_tag_row() {
        let fields = ", chest_drop_id = 3999, drop_tag = \"low chest\"";
        let (low, _, low_chest) = harness_at(1, fields);
        let (high, _, high_chest) = harness_at(6, fields);

        let low_row = chest_roll(DropId(3001), 1, BIG_WORLD_CHEST);
        let high_row = chest_roll(DropId(3006), 2, BIG_WORLD_CHEST);
        assert_eq!(planned_reward(&low, low_chest), low_row);
        assert_eq!(planned_reward(&high, high_chest), high_row);
    }

    #[test]
    fn fallback_kinds_follow_the_boss_resin_then_the_config_name() {
        let boss = |resin| GadgetScript {
            boss_chest: Some(BossChestConfig {
                monster_config_id: ConfigId(1),
                resin,
                life_time_s: 0,
                take_num: 1,
            }),
            ..crate::testing::gadget_script()
        };
        let script = crate::testing::gadget_script();
        let names = [
            ("SearchPoint_OnWater", Some(FallbackKind::SearchPoint)),
            ("SceneObj_Chest_Default_Lv1", Some(FallbackKind::Common)),
            (
                "SceneObj_Chest_Locked_Lv2_V70",
                Some(FallbackKind::Exquisite),
            ),
            (
                "SceneObj_Chest_Locked_Lv3_V70",
                Some(FallbackKind::Precious),
            ),
            ("SceneObj_Chest_Default_Lv4", Some(FallbackKind::Precious)),
            (
                "SceneObj_Chest_Locked_Lv5_UnderWater",
                Some(FallbackKind::Luxurious),
            ),
            (
                "SceneObj_Area_Nt_Property_Prop_NataCrudeChest_01",
                Some(FallbackKind::Crude),
            ),
            (
                "SceneObj_Area_Fd_Property_Ani_Prop_FontaineCrudeChest_02",
                Some(FallbackKind::Crude),
            ),
            ("SceneObj_Area_Common_Property_Ani_Prop_BGM_01", None),
            ("SceneObj_Chest_Empty", None),
            ("", None),
        ];

        assert_eq!(
            FallbackKind::of(&boss(40), "SearchPoint"),
            Some(FallbackKind::WorldBoss)
        );
        assert_eq!(
            FallbackKind::of(&boss(60), ""),
            Some(FallbackKind::WeeklyBoss)
        );
        for (name, kind) in names {
            assert_eq!(FallbackKind::of(&script, name), kind, "{name:?}");
        }
    }

    #[test]
    fn each_fallback_kind_rolls_its_3_4_tag_under_the_tag_drops_source_type() {
        let pack = pack();
        let expected = [
            (FallbackKind::Common, 52040000, 19),
            (FallbackKind::Exquisite, 52042000, 19),
            (FallbackKind::Precious, 52043000, 19),
            (FallbackKind::Luxurious, 52044000, 19),
            (FallbackKind::SearchPoint, 20000300, 24),
            (FallbackKind::Crude, 8100300, 19),
            (FallbackKind::WorldBoss, 401000000, 34),
            (FallbackKind::WeeklyBoss, 453000000, 35),
        ];

        for (kind, drop, source_type) in expected {
            let chest = Chest {
                fallback: Some(kind),
                ..Chest::from_script(None, None)
            };
            let rolled = reward(&chest, 1, pack.drops());
            let roll = chest_roll(DropId(drop), 1, ItemLimitType(source_type));
            assert_eq!(rolled, Ok(roll), "{kind:?}");
        }
    }

    #[test]
    fn every_fallback_tag_rolls_from_level_one_in_the_real_pack() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = open_shen_resources::ResourcesConfig { path: path.into() };
        let areas = [open_shen_resources::Area::Drop];
        let pack = open_shen_resources::ResourcePack::load(&config, &areas).unwrap();
        let kinds = [
            FallbackKind::Common,
            FallbackKind::Exquisite,
            FallbackKind::Precious,
            FallbackKind::Luxurious,
            FallbackKind::SearchPoint,
            FallbackKind::Crude,
            FallbackKind::WorldBoss,
            FallbackKind::WeeklyBoss,
        ];

        for kind in kinds {
            for level in [1, 120] {
                let drop = fallback_drop(kind, level, pack.drops());
                assert!(drop.is_some(), "{kind:?} at {level}");
            }
        }
    }

    /// The common chests of one scene, in groups its blocks list.
    fn placed_chests(vm: &mut Vm, data: &ResourcePack, scene: SceneId) -> Vec<(GroupId, Chest)> {
        let is_dungeon = data
            .scene()
            .scenes
            .get(scene)
            .is_some_and(|row| row.scene_type == SceneType::Dungeon);
        let Ok(meta) = vm.load_scene(scene) else {
            return Vec::new();
        };

        let blocks = meta.blocks.into_iter();
        let entries: Vec<GroupId> = blocks
            .filter_map(|block| vm.load_block(scene, block).ok())
            .flat_map(|block| block.groups.into_iter().map(|entry| entry.id))
            .collect();

        let mut chests = Vec::new();
        for group in entries {
            let Ok(script) = vm.load_group(scene, group) else {
                continue;
            };

            vm.unload(&ChunkKey::Group(group));
            for member in &script.gadgets {
                let Some(row) = data.gadget().gadgets.get(member.gadget_id) else {
                    continue;
                };
                if GadgetType::from_name(&row.gadget_type) != GadgetType::Chest {
                    continue;
                }

                let fix = data
                    .drops()
                    .chest_drop_fixes
                    .get(scene, group, member.config_id);
                let mut chest = Chest::from_script(Some(member), fix);
                let spawned_by = SpawnedBy::Script { is_oneoff: member.is_oneoff };
                chest.item_limit = gadget_limit(
                    spawned_by,
                    chest.drop_tag.as_deref(),
                    chest.level,
                    &data.drops().chest_drops,
                    is_dungeon,
                );
                chest.fallback = FallbackKind::of(member, &row.json_name);
                chests.push((group, chest));
            }
        }

        chests
    }

    #[test]
    fn every_placed_chest_of_the_real_pack_rolls_a_drop_its_limit_admits() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: path.into() }).unwrap();
        let data =
            ResourcePack::load_from(&pack, &[Area::Drop, Area::Gadget, Area::Scene]).unwrap();
        let sandbox = SandboxSpec {
            constants: [
                open_shen_world_group::consts::SANDBOX_TABLES,
                crate::SANDBOX_TABLES,
            ]
            .concat(),
        };
        let limits = VmLimits { memory_bytes: 1 << 30, ..VmLimits::default() };
        let scripts = pack.read_scripts().unwrap();
        let scenes = scene_meta_scripts(&scripts);
        let cache = ScriptCache::preload(scripts);
        let mut vm = Vm::new(cache, &sandbox, limits).unwrap();

        let mut rolled = 0;
        let mut refused = Vec::new();
        for scene in scenes {
            for (group, chest) in placed_chests(&mut vm, &data, scene.scene) {
                let Ok(InteractReward::Drop { drop, owner_items, .. }) =
                    reward(&chest, chest.level, data.drops())
                else {
                    continue;
                };
                let ItemLimit::Chest(limit) = owner_items else {
                    continue;
                };

                rolled += 1;
                let source = data.drops().drops.get(drop).unwrap().source_type;
                if !source.admits(limit) {
                    refused.push(format!("{group}: drop {drop} of {source} under {limit}"));
                }
            }
        }

        eprintln!("{rolled} placed chests roll a drop");
        assert!(rolled > 0);
        assert!(refused.is_empty(), "{} refused: {refused:?}", refused.len());
    }

    #[test]
    fn a_search_point_without_a_drop_opens_into_the_search_point_fallback() {
        let source = source_for(AUDIO_SEARCH_POINT, 1, "");
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let point = harness.gadget(group, 1).unwrap();
        let player = harness.player(OWNER);
        let id = harness.entity_id(point);

        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        let roll = chest_roll(DropId(20000300), 1, ItemLimitType(24));
        assert_eq!(planned.effect, InteractEffect::OpenChest);
        assert_eq!(planned.reward, roll);
        apply(&mut harness.world, planned);
        harness.settle();

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.opened_chests.contains(&ConfigId(1)));
    }

    #[test]
    fn a_crude_chest_without_a_drop_opens_into_the_mora_chest_fallback() {
        let source = source_for(CRUDE_CHEST, 1, "");
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let chest = harness.gadget(group, 1).unwrap();

        let mora_chest = chest_roll(DropId(8100300), 1, BIG_WORLD_CHEST);
        assert_eq!(planned_reward(&harness, chest), mora_chest);
    }

    #[test]
    fn a_fallback_rolls_at_the_level_the_owners_world_level_lifts_the_chest_to() {
        let source = source(1, "");
        let open_at = |world_level| {
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let player = harness.player(OWNER);
            harness
                .world
                .entity_mut(player)
                .insert(WorldLevel(world_level));
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);
            let group = harness.group(scene, 7).unwrap();
            let chest = harness.gadget(group, 1).unwrap();

            planned_reward(&harness, chest)
        };

        let level_26_band = chest_roll(DropId(52040500), 1, BIG_WORLD_CHEST);
        assert_eq!(open_at(0), common_fallback());
        assert_eq!(open_at(8), level_26_band);
    }

    fn planned_reward(harness: &Harness, chest: Entity) -> InteractReward {
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);

        plan(&harness.world, player, id, InteractOp::Finish)
            .unwrap()
            .reward
    }

    #[test]
    fn a_drop_tag_chest_plans_the_tag_row_at_the_highest_min_level_not_above_its_level() {
        for (level, drop, count) in [(1, 3001, 1), (5, 3001, 1), (6, 3006, 2), (40, 3006, 2)] {
            let (harness, _, chest) = harness_at(level, ", drop_tag = \"low chest\"");
            let expected = InteractReward::Drop {
                drop: DropId(drop),
                count,
                owner_items: ItemLimit::Chest(BIG_WORLD_CHEST),
            };
            assert_eq!(planned_reward(&harness, chest), expected, "level {level}");
        }
    }

    #[test]
    fn a_client_made_chest_outside_any_group_opens_into_its_given_drop() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: CHEST,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::IN_AIR,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let chest = spawn_gadget(&mut harness.world, spawn).unwrap();
        assert_eq!(try_open(&harness, OWNER, chest), Err(Retcode::FAIL));

        set_chest_drop(&mut harness.world, chest, DropId(1000100));
        let expected = InteractReward::Drop {
            drop: DropId(1000100),
            count: 1,
            owner_items: ItemLimit::Chest(ItemLimitType::NONE),
        };

        assert_eq!(planned_reward(&harness, chest), expected);

        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();
        let opened = ChestOpened {
            uid: OWNER,
            gadget_id: CHEST,
            group_id: GroupId(0),
            config_id: ConfigId(0),
        };

        assert_eq!(harness.events::<ChestOpened>(), [opened]);
        assert!(harness.world.get_entity(chest).is_err());
    }

    #[test]
    fn a_quest_made_chest_counts_under_the_scenes_one_off_limit() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: CHEST,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::IN_AIR,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let chest = spawn_gadget(&mut harness.world, spawn).unwrap();

        set_by_quest(&mut harness.world, chest);

        let limit = harness.world.get::<Chest>(chest).unwrap().item_limit;
        assert_eq!(limit, ItemLimitType::ONEOFF_BIG_WORLD_DROP);
    }

    #[test]
    fn a_chest_drop_id_wins_over_the_drop_tag() {
        let (harness, _, chest) = harness_at(6, ", chest_drop_id = 2000, drop_tag = \"low chest\"");
        let expected = InteractReward::Drop {
            drop: DropId(2000),
            count: 1,
            owner_items: ItemLimit::Chest(BIG_WORLD_CHEST),
        };
        assert_eq!(planned_reward(&harness, chest), expected);
    }

    #[test]
    fn boss_and_blossom_chests_refuse_to_open_until_their_kinds_are_built() {
        let boss =
            ", drop_tag = \"low chest\", boss_chest = { monster_config_id = 1001, resin = 60 }";
        for fields in [boss, ", chest_drop_id = 2000, is_blossom_chest = true"] {
            let (harness, _, chest) = harness_at(6, fields);
            let player = harness.player(OWNER);
            let id = harness.entity_id(chest);
            assert_eq!(
                try_open(&harness, OWNER, chest),
                Err(Retcode::GADGET_INTERACT_COND_NOT_MEET),
                "{fields}"
            );
            assert_eq!(
                plan(&harness.world, player, id, InteractOp::Start).map(|plan| plan.effect),
                Err(Retcode::GADGET_INTERACT_COND_NOT_MEET),
                "{fields}"
            );

            let locked = format!("{fields}, state = GadgetState.ChestLocked");
            let (harness, _, chest) = harness_at(6, &locked);
            assert_eq!(
                try_open(&harness, OWNER, chest),
                Err(Retcode::CHEST_IS_LOCKED),
                "{locked}"
            );
        }
    }

    #[test]
    fn a_gm_drop_tag_replaces_the_chest_drop_and_a_level_below_its_rows_fails() {
        let (mut harness, _, chest) = harness_at(6, OPENABLE);
        let tag = || "low chest".to_owned();

        let at_own_level = set_chest_drop_tag(&mut harness.world, chest, tag(), None);
        let reward = planned_reward(&harness, chest);
        let below = set_chest_drop_tag(&mut harness.world, chest, tag(), Some(0));

        assert!(at_own_level && below);
        assert!(
            matches!(
                reward,
                InteractReward::Drop { drop: DropId(3006), count: 2, .. }
            ),
            "{reward:?}"
        );
        assert_eq!(try_open(&harness, OWNER, chest), Err(Retcode::FAIL));
    }

    #[test]
    fn a_gm_drop_tag_leaves_a_boss_chest_alone() {
        let boss = ", chest_drop_id = 2000, boss_chest = { monster_config_id = 1001, resin = 60 }";
        let (mut harness, _, chest) = harness_at(6, boss);

        let set = set_chest_drop_tag(&mut harness.world, chest, "low chest".to_owned(), Some(0));

        assert!(!set);
        let held = harness.world.get::<Chest>(chest).unwrap();
        assert_eq!(
            (held.drop, held.drop_tag.as_deref()),
            (Some(DropId(2000)), None)
        );
    }

    #[test]
    fn a_chest_without_a_level_pays_its_drop_tag_at_level_one() {
        let (harness, _, chest) = harness_at(0, ", drop_tag = \"low chest\"");
        let level_one = chest_roll(DropId(3001), 1, BIG_WORLD_CHEST);
        assert_eq!(planned_reward(&harness, chest), level_one);
    }

    #[test]
    fn an_opened_chest_leaves_the_scene_as_a_death() {
        let (mut harness, group, chest) = harness(OPENABLE);
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);

        harness.sent::<SceneEntityDisappearNotify>();
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);

        assert!(harness.world.get_entity(chest).is_err());
        assert!(harness.gadget(group, 1).is_none());

        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn an_opened_chest_dies_for_its_viewers_before_it_disappears() {
        let (mut harness, _, chest) = harness(OPENABLE);
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);
        harness.sent::<SceneEntityDisappearNotify>();
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.assert_died_then_left(id);
    }

    #[test]
    fn a_chest_takes_only_its_chest_drop_id_never_the_death_drop_id() {
        let script = |chest_drop_id, drop_id, drop_tag: Option<&str>| GadgetScript {
            chest_drop_id,
            drop_id,
            drop_tag: drop_tag.map(str::to_owned),
            ..crate::testing::gadget_script()
        };

        let both = Chest::from_script(Some(&script(Some(1), Some(2), Some("tag"))), None);
        assert_eq!(both.drop, Some(DropId(1)));
        let death_drop = Chest::from_script(Some(&script(None, Some(2), Some("tag"))), None);
        assert_eq!(death_drop.drop, None);
        let zero = Chest::from_script(Some(&script(Some(0), None, Some("tag"))), None);
        assert_eq!(zero.drop, None);
        let tag_only = Chest::from_script(Some(&script(None, None, Some("tag"))), None);
        assert_eq!(tag_only.drop, None);
        assert_eq!(tag_only.drop_tag.as_deref(), Some("tag"));
        assert_eq!(tag_only.level, 1);
        assert_eq!(tag_only.kind, ChestKind::Common);
    }

    #[test]
    fn a_chest_drop_fix_replaces_only_the_fields_it_gives() {
        let script = GadgetScript {
            chest_drop_id: Some(1),
            drop_tag: Some("script tag".to_owned()),
            ..crate::testing::gadget_script()
        };

        let fix = |chest_drop_id: Option<u32>, drop_tag: Option<&str>| ChestDropFixRow {
            chest_drop_id: chest_drop_id.map(DropId),
            drop_tag: drop_tag.map(str::to_owned),
            ..ChestDropFixRow::default()
        };

        let tagged = Chest::from_script(Some(&script), Some(&fix(None, Some("fixed"))));
        assert_eq!(tagged.drop, Some(DropId(1)));
        assert_eq!(tagged.drop_tag.as_deref(), Some("fixed"));
        let dropped = Chest::from_script(Some(&script), Some(&fix(Some(9), None)));
        assert_eq!(dropped.drop, Some(DropId(9)));
        assert_eq!(dropped.drop_tag.as_deref(), Some("script tag"));
        let bare = GadgetScript { level: 5, ..crate::testing::gadget_script() };
        let both = Chest::from_script(Some(&bare), Some(&fix(Some(9), Some("fixed"))));
        assert_eq!(both.drop, Some(DropId(9)));
        assert_eq!(both.drop_tag.as_deref(), Some("fixed"));
        assert_eq!(both.level, 5);
        let cleared = Chest::from_script(Some(&script), Some(&fix(Some(0), Some("fixed"))));
        assert_eq!(cleared.drop, None, "a fixed id of 0 clears the script's");
        assert_eq!(cleared.drop_tag.as_deref(), Some("fixed"));
    }

    #[test]
    fn a_chest_its_script_left_without_a_drop_opens_with_its_fix() {
        let source = source(5, "");
        let mut harness = Harness::new(&[(FIXED_GROUP, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, FIXED_GROUP).unwrap();
        let chest = harness.gadget(group, 1).unwrap();

        let expected = InteractReward::Drop {
            drop: DropId(3001),
            count: 1,
            owner_items: ItemLimit::Chest(BIG_WORLD_CHEST),
        };

        assert_eq!(planned_reward(&harness, chest), expected);
    }

    #[test]
    fn a_chest_carries_its_scripts_autopick() {
        let script = |autopick| GadgetScript { autopick, ..crate::testing::gadget_script() };
        assert!(Chest::from_script(Some(&script(true)), None).auto_pick);
        assert!(!Chest::from_script(Some(&script(false)), None).auto_pick);
        assert!(!Chest::from_script(None, None).auto_pick);
    }

    #[test]
    fn a_boss_chest_table_wins_over_the_blossom_flag() {
        let boss_chest = BossChestConfig {
            monster_config_id: ConfigId(1),
            resin: 40,
            life_time_s: 600,
            take_num: 1,
        };

        let script = |is_boss_chest: bool, is_blossom_chest| GadgetScript {
            boss_chest: is_boss_chest.then_some(boss_chest),
            is_blossom_chest,
            ..crate::testing::gadget_script()
        };

        let kind = |boss, blossom| Chest::from_script(Some(&script(boss, blossom)), None).kind;
        assert_eq!(kind(true, true), ChestKind::Boss);
        assert_eq!(kind(false, true), ChestKind::Blossom);
        assert_eq!(kind(false, false), ChestKind::Common);
    }

    #[test]
    fn a_chest_drop_id_plans_a_count_of_one_whatever_the_drop_count() {
        let (harness, _, chest) = harness(", chest_drop_id = 2000, drop_count = 3");
        let expected = InteractReward::Drop {
            drop: DropId(2000),
            count: 1,
            owner_items: ItemLimit::Chest(ItemLimitType::DAILY_BIG_WORLD_DROP),
        };
        assert_eq!(planned_reward(&harness, chest), expected);
    }

    #[test]
    fn a_chest_without_a_chest_drop_id_or_drop_tag_falls_back() {
        for fields in ["", ", drop_id = 2000, drop_count = 3"] {
            let (harness, _, chest) = harness(fields);
            assert_eq!(
                planned_reward(&harness, chest),
                common_fallback(),
                "{fields:?}"
            );
        }
    }

    #[test]
    fn an_opened_chest_is_named_to_the_whole_world() {
        let (mut harness, _, chest) = harness(OPENABLE);
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();

        let sent = harness.sent::<WorldChestOpenNotify>();
        let [(to, notify)] = &sent[..] else {
            panic!("one notify, not {sent:?}");
        };
        assert_eq!(*to, Recipient::World { except: None });
        let named = (notify.scene_id, notify.group_id, notify.config_id);
        assert_eq!(named, (3, 7, 1));
    }

    #[test]
    fn opening_a_chest_follows_the_official_event_and_packet_order() {
        let (mut harness, _, chest) = harness(OPENABLE);
        let player = harness.player(OWNER);
        let id = harness.entity_id(chest);
        harness.sent_kinds();
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();

        let packets = harness.sent_kinds();
        let order = [
            MessageKind::WorldChestOpenNotify,
            MessageKind::GadgetStateNotify,
            MessageKind::LifeStateChangeNotify,
            MessageKind::SceneEntityDisappearNotify,
        ];
        assert_eq!(packets, order);

        let events = [
            "7 died 1",
            "ChestOpened",
            "7 state 102",
            "GadgetStateChanged",
            "GadgetInteracted",
        ];
        assert_eq!(harness.sequence(), events);
    }
}
