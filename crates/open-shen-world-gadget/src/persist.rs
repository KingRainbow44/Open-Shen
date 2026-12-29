use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::FishStockType;
use open_shen_types::{ConfigId, DropId, ItemLimitType, RewardId, Uid};
use open_shen_world_ability::PaintBoard;
use open_shen_world_group::group::{FromGroup, Group, GroupMembers, MemberKind};
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::suite::{SuiteState, suite_script};
use open_shen_world_group::tide::pool::FromMonsterPool;
use open_shen_world_group::{member, spawn_by_config};
use tracing::{debug, warn};

use crate::chest::Chest;
use crate::chest::blossom::BlossomChest;
use crate::chest::boss::{BossChest, BossDeath, BossDeaths};
use crate::custom_gadget::CustomGadgetTree;
use crate::custom_gadget::tree::TreeNode;
use crate::fish_pool::{FishPoolSave, FishStock};
use crate::gadget::consts::GadgetType;
use crate::gadget::paint::SavedPaint;
use crate::gadget::{GadgetStateComp, Interactable, TalkState};
use crate::interact::worktop::Worktop;
use crate::loot::reward::{GeneralReward, RewardDrop};
use crate::monster::hp_drop::DroppedHpPercent;
use crate::platform::{Platform, PlatformKind, PlatformPart, PlatformRun};
use crate::proto::{
    BlossomChestPartBin, BossChestPartBin, BossDeathPartBin, CustomTreeNodePartBin,
    CustomTreePartBin, FishPoolPartBin, FishStockPartBin, GadgetPartBin, GeneralRewardPartBin,
    GroupGadgetsCompBin, GroupMonstersCompBin, MonsterPartBin, PaintPartBin, PlatformPartBin,
    RewardPartBin, WorktopPartBin,
};

pub const GADGET_PARTS: PersistEntry = PersistEntry {
    tag: "world-gadget/gadgets",
    scope: PersistScope::Group,
    schema: SchemaVersion(1),
    steps: &[],
    changed: parts_changed,
    save: save_parts,
    load: load_parts,
};

/// A saved drop percent is the percent times 100, truncated.
const HUNDREDTHS: f32 = 100.0;

pub const MONSTER_PARTS: PersistEntry = PersistEntry {
    tag: "world-gadget/monsters",
    scope: PersistScope::Group,
    schema: SchemaVersion(1),
    steps: &[],
    changed: monsters_changed,
    save: save_monsters,
    load: load_monsters,
};

/// On the group root: the parts restored at load, each taken by its member's spawn in that load.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedGadgets(pub BTreeMap<ConfigId, GadgetPart>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GadgetPart {
    pub state: u32,
    pub interact: Interactable,
    pub talk_state: u32,
    pub worktop: Option<BTreeSet<u32>>,
    pub platform: Option<PlatformPart>,
    pub blossom_chest: Option<BlossomChest>,
    pub boss_chest: Option<BossChest>,
    pub fish_pool: Option<FishPoolSave>,
    pub custom_tree: Option<Vec<TreeNode>>,
    pub general_reward: Option<GeneralReward>,
    pub paint: Option<SavedPaint>,
}

/// On the group root: each saved monster's `DroppedHpPercent`, taken like `SavedGadgets`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct SavedMonsters(pub BTreeMap<ConfigId, f32>);

/// Keeps the part of a script `persistent` gadget or chest.
pub(crate) fn keep_part(world: &World, gadget: Entity) -> Option<(ConfigId, GadgetPart)> {
    let from = world.get::<FromGroup>(gadget)?;
    let script = &world.get::<Group>(from.group)?.script;
    let persistent = script
        .gadgets
        .iter()
        .any(|entry| entry.config_id == from.config_id && entry.persistent);
    let blossom_chest = world.get::<BlossomChest>(gadget).cloned();
    if !persistent && world.get::<Chest>(gadget).is_none() && blossom_chest.is_none() {
        return None;
    }

    let part = GadgetPart {
        state: world.get::<GadgetStateComp>(gadget)?.0,
        interact: *world.get::<Interactable>(gadget)?,
        talk_state: world.get::<TalkState>(gadget).map_or(0, |talk| talk.0),
        worktop: world
            .get::<Worktop>(gadget)
            .filter(|worktop| worktop.persistent)
            .map(|worktop| worktop.options.clone()),
        platform: crate::platform::part(world, gadget),
        blossom_chest,
        boss_chest: world.get::<BossChest>(gadget).cloned(),
        fish_pool: world.get::<FishPoolSave>(gadget).cloned(),
        custom_tree: world
            .get::<CustomGadgetTree>(gadget)
            .map(|tree| tree.0.clone()),
        general_reward: world.get::<GeneralReward>(gadget).cloned(),
        paint: world.get::<SavedPaint>(gadget).cloned(),
    };

    Some((from.config_id, part))
}

/// Spawns the saved parts no suite took, as the `GroupLoadHooks::created` hook, and the rest go.
pub(crate) fn spawn_saved_outside_suites(world: &mut World, group: Entity) {
    let configs: Vec<ConfigId> = world
        .get::<SavedGadgets>(group)
        .map(|saved| saved.0.keys().copied().collect())
        .unwrap_or_default();
    for config in configs {
        if !outside_suites(world, group, config)
            || reward_point_without_reward(world, group, config)
        {
            continue;
        }
        match spawn_by_config(world, group, MemberKind::Gadget, config) {
            Ok(_) => debug!("saved gadget {config} spawned outside its suites"),
            Err(error) => debug!("saved gadget {config} dropped: {error}"),
        }
    }

    forget_parts(world, group);
}

/// Whether the config is not live, not in the main suite and not a dead one-off.
fn outside_suites(world: &World, group: Entity, config: ConfigId) -> bool {
    let (Some(held), Some(state), Some(records)) = (
        world.get::<Group>(group),
        world.get::<SuiteState>(group),
        world.get::<GroupRecords>(group),
    ) else {
        return false;
    };
    let key = (MemberKind::Gadget, config);

    member(world, group, key.0, config).is_none()
        && !suite_script(&held.script, state.main)
            .is_some_and(|main| main.gadgets.contains(&config))
        && !records.oneoff_dead.contains_key(&key)
}

/// A save from before field 104 lost the reward.
///
/// The group's trigger remakes it.
fn reward_point_without_reward(world: &World, group: Entity, config: ConfigId) -> bool {
    let unrewarded = world
        .get::<SavedGadgets>(group)
        .and_then(|saved| saved.0.get(&config))
        .is_some_and(|part| part.general_reward.is_none());
    let Some(script) = world.get::<Group>(group).and_then(|held| {
        held.script
            .gadgets
            .iter()
            .find(|entry| entry.config_id == config)
    }) else {
        return false;
    };
    let data = &world.resource::<GameData>().0;
    let row = data.gadget().gadgets.get(script.gadget_id);

    unrewarded
        && row.is_some_and(|row| {
            GadgetType::from_name(&row.gadget_type) == GadgetType::GeneralRewardPoint
        })
}

/// Forgets the parts, also as the `GroupLoadHooks::cleaned` hook on a load onto another suite.
pub(crate) fn forget_parts(world: &mut World, group: Entity) {
    if let Some(mut saved) = world.get_mut::<SavedGadgets>(group)
        && !saved.0.is_empty()
    {
        saved.0.clear();
    }
    if let Some(mut saved) = world.get_mut::<SavedMonsters>(group)
        && !saved.0.is_empty()
    {
        saved.0.clear();
    }
}

fn member_gadgets(root: EntityRef) -> Vec<Entity> {
    root.get::<GroupMembers>()
        .map(|members| {
            members
                .of_kind(MemberKind::Gadget)
                .map(|(_, gadget)| gadget)
                .collect()
        })
        .unwrap_or_default()
}

/// Every component is asked on every call, so each list is recorded for the next one.
fn parts_changed(cx: &DirtyCx) -> bool {
    let members = member_gadgets(cx.save_cx().root());
    let state = changed_on_entities::<GadgetStateComp>(cx, &members);
    let interact = changed_on_entities::<Interactable>(cx, &members);
    let worktop = changed_on_entities::<Worktop>(cx, &members);
    let platform = changed_on_entities::<Platform>(cx, &members);
    let talk = changed_on_entities::<TalkState>(cx, &members);
    let blossom_chest = changed_on_entities::<BlossomChest>(cx, &members);
    let boss_chest = changed_on_entities::<BossChest>(cx, &members);
    let fish_pool = changed_on_entities::<FishPoolSave>(cx, &members);
    let custom_tree = changed_on_entities::<CustomGadgetTree>(cx, &members);
    let general_reward = changed_on_entities::<GeneralReward>(cx, &members);
    let paint = changed_on_entities::<SavedPaint>(cx, &members);
    let boss_deaths = changed_on_root::<BossDeaths>(cx);
    let moving = members
        .iter()
        .any(|gadget| moving_config_platform(cx.save_cx().world(), *gadget));

    state
        | interact
        | worktop
        | platform
        | talk
        | blossom_chest
        | boss_chest
        | fish_pool
        | custom_tree
        | general_reward
        | paint
        | boss_deaths
        | moving
}

/// Its saved index is simulated to the save, so it changes with no write to `Platform`.
fn moving_config_platform(world: &World, gadget: Entity) -> bool {
    world.get::<Platform>(gadget).is_some_and(|platform| {
        platform.kind == PlatformKind::Config && platform.run == PlatformRun::Running
    })
}

/// Saves the live members only, and the group's pending boss deaths.
fn save_parts(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let deaths = cx.root().get::<BossDeaths>().map(|deaths| &deaths.0);
    let bin = GroupGadgetsCompBin {
        gadgets: member_gadgets(cx.root())
            .into_iter()
            .filter_map(|gadget| keep_part(cx.world(), gadget))
            .map(|(config, part)| (config.0, part_bin(part)))
            .collect(),
        boss_deaths: deaths
            .into_iter()
            .flatten()
            .map(|(boss, death)| (boss.0, boss_death_bin(death)))
            .collect(),
        ..GroupGadgetsCompBin::default()
    };
    bin.encode(out);

    Ok(())
}

fn load_parts(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = GroupGadgetsCompBin::decode(bytes)?;
    let parts = bin
        .gadgets
        .into_iter()
        .map(|(config, part)| (ConfigId(config), from_bin(part)))
        .collect();
    let deaths: BTreeMap<_, _> = bin
        .boss_deaths
        .into_iter()
        .map(|(boss, death)| (ConfigId(boss), boss_death_from_bin(death)))
        .collect();

    let root = cx.root();
    let mut root = cx.world().entity_mut(root);
    root.insert(SavedGadgets(parts));
    if !deaths.is_empty() {
        root.insert(BossDeaths(deaths));
    }

    Ok(())
}

fn member_monsters(root: EntityRef) -> Vec<Entity> {
    root.get::<GroupMembers>()
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(_, monster)| monster)
                .collect()
        })
        .unwrap_or_default()
}

fn monsters_changed(cx: &DirtyCx) -> bool {
    let members = member_monsters(cx.save_cx().root());
    changed_on_entities::<DroppedHpPercent>(cx, &members)
}

/// Keeps each live non-pool monster.
///
/// One at 100 restores the default.
fn save_monsters(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let world = cx.world();
    let mut bin = GroupMonstersCompBin::default();
    for monster in member_monsters(cx.root()) {
        if world.get::<FromMonsterPool>(monster).is_some() {
            continue;
        }

        let (Some(from), Some(dropped)) = (
            world.get::<FromGroup>(monster),
            world.get::<DroppedHpPercent>(monster),
        ) else {
            continue;
        };

        let part = MonsterPartBin {
            dropped_hp_percent: (dropped.0 * HUNDREDTHS) as u32,
            ..MonsterPartBin::default()
        };

        bin.monsters.insert(from.config_id.0, part);
    }

    bin.encode(out);

    Ok(())
}

fn load_monsters(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = GroupMonstersCompBin::decode(bytes)?;
    let saved = bin
        .monsters
        .into_iter()
        .map(|(config, part)| {
            (
                ConfigId(config),
                part.dropped_hp_percent as f32 / HUNDREDTHS,
            )
        })
        .collect();
    let root = cx.root();
    cx.world().entity_mut(root).insert(SavedMonsters(saved));

    Ok(())
}

fn part_bin(part: GadgetPart) -> GadgetPartBin {
    GadgetPartBin {
        state: part.state,
        interact_disabled: !part.interact.is_enabled(),
        talk_state: part.talk_state,
        worktop: part.worktop.map(|options| WorktopPartBin {
            options: options.into_iter().collect(),
            ..WorktopPartBin::default()
        }),
        platform: part.platform.map(|platform| PlatformPartBin {
            route_id: platform.route_id,
            point_index: platform.start_index,
            running: platform.run == PlatformRun::Running,
            point_id: platform.point_id,
            ..PlatformPartBin::default()
        }),
        blossom_chest: part.blossom_chest.map(blossom_chest_bin),
        boss_chest: part.boss_chest.map(boss_chest_bin),
        fish_pool: part.fish_pool.map(fish_pool_bin),
        custom_tree: part.custom_tree.map(custom_tree_bin),
        general_reward: part.general_reward.map(general_reward_bin),
        paint: part.paint.map(paint_bin),
        ..GadgetPartBin::default()
    }
}

fn paint_bin(SavedPaint(board): SavedPaint) -> PaintPartBin {
    PaintPartBin {
        shot_list: board.shots().to_vec(),
        receiver_count_list: board.receiver_counts().to_vec(),
        ..PaintPartBin::default()
    }
}

fn paint_from_bin(bin: PaintPartBin) -> Option<SavedPaint> {
    let board = PaintBoard::new(bin.shot_list, bin.receiver_count_list);
    if board.is_none() {
        warn!("a saved paint board is past the limits, dropped");
    }

    board.map(SavedPaint)
}

/// Builds each qualified player's reward and drop, with `drop` already folded in.
fn general_reward_bin(reward: GeneralReward) -> GeneralRewardPartBin {
    let reward_bin = |uid: &Uid| {
        let drop = reward.player_drops.get(uid).or(reward.drop.as_ref());
        let drop = drop.cloned().unwrap_or_default();

        RewardPartBin {
            drop_id: drop.drop_id,
            reward_id: reward.reward_id.0,
            drop_num: drop.drop_num,
            drop_map: drop.drop_map.into_iter().collect(),
            ..RewardPartBin::default()
        }
    };

    GeneralRewardPartBin {
        resin: reward.resin,
        dead_time: reward.dead_time_s,
        remain_uid_list: reward.remaining.iter().map(|uid| uid.0).collect(),
        qualify_info_map: reward
            .qualified
            .iter()
            .map(|uid| (uid.0, reward_bin(uid)))
            .collect(),
        destroy_cd: reward.destroy_cd_s,
        item_limit_type: reward.item_limit.0,
        ..GeneralRewardPartBin::default()
    }
}

/// Every drop comes back as its taker's own, which a take reads the same as a shared one.
fn general_reward_from_bin(bin: GeneralRewardPartBin) -> GeneralReward {
    let reward_id = bin
        .qualify_info_map
        .values()
        .next()
        .map_or(0, |reward| reward.reward_id);
    let mut player_drops = BTreeMap::new();
    for (uid, reward) in &bin.qualify_info_map {
        let drop = RewardDrop {
            drop_id: reward.drop_id,
            drop_num: reward.drop_num,
            drop_map: reward
                .drop_map
                .iter()
                .map(|(id, num)| (*id, *num))
                .collect(),
        };
        if drop != RewardDrop::default() {
            player_drops.insert(Uid(*uid), drop);
        }
    }

    GeneralReward {
        reward_id: RewardId(reward_id),
        drop: None,
        player_drops,
        qualified: bin.qualify_info_map.keys().copied().map(Uid).collect(),
        remaining: bin.remain_uid_list.into_iter().map(Uid).collect(),
        resin: bin.resin,
        dead_time_s: bin.dead_time,
        destroy_cd_s: bin.destroy_cd,
        item_limit: ItemLimitType(bin.item_limit_type),
    }
}

fn custom_tree_bin(nodes: Vec<TreeNode>) -> CustomTreePartBin {
    let node_bin = |node: TreeNode| CustomTreeNodePartBin {
        parent_index: node.parent_index,
        config_id: node.config_id,
        slot_identifier: node.slot,
        ..CustomTreeNodePartBin::default()
    };

    CustomTreePartBin {
        node_list: nodes.into_iter().map(node_bin).collect(),
        ..CustomTreePartBin::default()
    }
}

fn custom_tree_from_bin(bin: CustomTreePartBin) -> Vec<TreeNode> {
    let node = |bin: CustomTreeNodePartBin| TreeNode {
        parent_index: bin.parent_index,
        config_id: bin.config_id,
        slot: bin.slot_identifier,
    };

    bin.node_list.into_iter().map(node).collect()
}

fn fish_pool_bin(save: FishPoolSave) -> FishPoolPartBin {
    let stock_bin = |(stock_type, stock): (FishStockType, FishStock)| FishStockPartBin {
        stock_type: stock_type.code(),
        gen_fish_num: stock.gen_num,
        max_num: stock.max_num,
        ..FishStockPartBin::default()
    };

    FishPoolPartBin {
        fish_stock_list: save.stocks.into_iter().map(stock_bin).collect(),
        today_fish_num: save.today,
        last_refresh_today_fish_time: save.today_refreshed_s,
        cached_fish_map: save
            .cached
            .into_iter()
            .filter(|(_, count)| *count != 0)
            .collect(),
        ..FishPoolPartBin::default()
    }
}

fn fish_pool_from_bin(bin: FishPoolPartBin) -> FishPoolSave {
    let stock = |bin: FishStockPartBin| {
        let stock = FishStock { gen_num: bin.gen_fish_num, max_num: bin.max_num };
        (FishStockType::from_code(bin.stock_type), stock)
    };

    FishPoolSave {
        stocks: bin.fish_stock_list.into_iter().map(stock).collect(),
        today: bin.today_fish_num,
        today_refreshed_s: bin.last_refresh_today_fish_time,
        cached: bin.cached_fish_map.into_iter().collect(),
    }
}

fn blossom_chest_bin(chest: BlossomChest) -> BlossomChestPartBin {
    let uids = |set: BTreeSet<Uid>| set.into_iter().map(|uid| uid.0).collect();

    BlossomChestPartBin {
        blossom_chest_id: chest.blossom_chest_id,
        drop_id: chest.drop.0,
        dead_time: chest.dead_time,
        qualify_uid_list: uids(chest.qualify),
        remain_uid_list: uids(chest.remain),
        refresh_id: chest.refresh_id,
        ..BlossomChestPartBin::default()
    }
}

fn blossom_chest_from_bin(bin: BlossomChestPartBin) -> BlossomChest {
    let uids = |list: Vec<u32>| list.into_iter().map(Uid).collect();

    BlossomChest {
        blossom_chest_id: bin.blossom_chest_id,
        drop: DropId(bin.drop_id),
        refresh_id: bin.refresh_id,
        qualify: uids(bin.qualify_uid_list),
        remain: uids(bin.remain_uid_list),
        dead_time: bin.dead_time,
    }
}

fn boss_chest_bin(chest: BossChest) -> BossChestPartBin {
    let uids = |set: BTreeSet<Uid>| set.into_iter().map(|uid| uid.0).collect();

    BossChestPartBin {
        remain_uid_list: uids(chest.remain),
        dead_time: chest.dead_time,
        dead_level: chest.dead_level,
        qualify_uid_list: uids(chest.qualify),
        ..BossChestPartBin::default()
    }
}

fn boss_chest_from_bin(bin: BossChestPartBin) -> BossChest {
    let uids = |list: Vec<u32>| list.into_iter().map(Uid).collect();

    BossChest {
        qualify: uids(bin.qualify_uid_list),
        remain: uids(bin.remain_uid_list),
        dead_time: bin.dead_time,
        dead_level: bin.dead_level,
    }
}

fn boss_death_bin(death: &BossDeath) -> BossDeathPartBin {
    BossDeathPartBin {
        surround_uid_list: death.surround.iter().map(|uid| uid.0).collect(),
        dead_time: death.scene_s,
        dead_level: death.level,
        ..BossDeathPartBin::default()
    }
}

fn boss_death_from_bin(bin: BossDeathPartBin) -> BossDeath {
    BossDeath {
        scene_s: bin.dead_time,
        level: bin.dead_level,
        surround: bin.surround_uid_list.into_iter().map(Uid).collect(),
    }
}

fn from_bin(bin: GadgetPartBin) -> GadgetPart {
    GadgetPart {
        state: bin.state,
        interact: Interactable::from_enabled(!bin.interact_disabled),
        talk_state: bin.talk_state,
        worktop: bin
            .worktop
            .map(|worktop| worktop.options.into_iter().collect()),
        platform: bin.platform.map(|platform| PlatformPart {
            route_id: platform.route_id,
            start_index: platform.point_index,
            run: if platform.running {
                PlatformRun::Running
            } else {
                PlatformRun::Stopped
            },
            point_id: platform.point_id,
        }),
        blossom_chest: bin.blossom_chest.map(blossom_chest_from_bin),
        boss_chest: bin.boss_chest.map(boss_chest_from_bin),
        fish_pool: bin.fish_pool.map(fish_pool_from_bin),
        custom_tree: bin.custom_tree.map(custom_tree_from_bin),
        general_reward: bin.general_reward.map(general_reward_from_bin),
        paint: bin.paint.and_then(paint_from_bin),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use open_shen_types::{GadgetId, GroupId, Vec3};
    use open_shen_world_group::api::spawn_by_config_with;
    use open_shen_world_group::load::{GroupLoadHooks, UnloadReason, unload_group};
    use open_shen_world_group::spawn::RemoveMode;
    use open_shen_world_group::suite::{
        ChestRecords, add_extra_suite, remove_extra_suite, set_suite,
    };
    use open_shen_world_group::{remove_by_config, spawn_by_config};
    use open_shen_world_scene::entity::Transform;

    use open_shen_world_group::persist::{collect_dirty_blocks, insert_loaded_blocks};
    use open_shen_world_group::records::GroupRecords;

    use super::*;
    use crate::gadget::consts::GadgetState;
    use crate::gadget::state::{set_interactable, set_state, set_talk_state};
    use crate::gather::GatherConfig;
    use crate::interact::{InteractOp, apply, plan};
    use crate::platform::{PointArraySetup, RecordMode, RouteType};
    use crate::proto::SCHEMA_LOCK;
    use crate::testing::{
        CHEST, FLOWER, GEAR, HILI, Harness, OWNER, PLAIN, PLATFORM, POINT_ARRAY, REWARD_POINT,
        ROUND_ROUTE, SEARCH_POINT, SEELIE_ROUTE, SLIME, WORKTOP,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, SCHEMA_LOCK);
    }

    fn source() -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, persistent = true }},\n\
               {{ config_id = 2, gadget_id = {WORKTOP}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1, persistent = true, worktop_config = {{ is_persistent = true }} }},\n\
               {{ config_id = 4, gadget_id = {WORKTOP}, pos = {{ x = 153, y = 0, z = 150 }}, \
                  level = 1, persistent = true, worktop_config = {{ init_options = {{ 1 }} }} }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, \
                  level = 1 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3, 4 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn reload(harness: &mut Harness, scene: Entity, group: Entity) -> Entity {
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        harness.load(scene, 7)
    }

    #[test]
    fn persistent_gadget_parts_round_trip() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gear = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 2).unwrap();

        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        set_interactable(&mut harness.world, gear, Interactable::Disabled).unwrap();
        set_talk_state(&mut harness.world, gear, 6800101).unwrap();
        crate::interact::worktop::set_options(&mut harness.world, worktop, &[7, 3]).unwrap();

        let group = reload(&mut harness, scene, group);
        let gear = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 2).unwrap();

        assert_eq!(
            harness.world.get::<GadgetStateComp>(gear).unwrap().0,
            GadgetState::GEAR_START
        );
        assert_eq!(
            harness.world.get::<Interactable>(gear),
            Some(&Interactable::Disabled)
        );
        assert_eq!(
            harness.world.get::<TalkState>(gear),
            Some(&TalkState(6800101))
        );
        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options.iter().copied().collect::<Vec<_>>(), [3, 7]);
    }

    #[test]
    fn a_persistent_object_comes_back_with_its_paint_and_any_other_without() {
        let source = format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, persistent = true }},\n\
               {{ config_id = 2, gadget_id = {GEAR}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let board = PaintBoard::new(vec![0x01EC_1800, 0x01FB_F7E7], vec![1, 1]);
        let paint = SavedPaint(board.expect("two receivers with a shot each"));
        for config in [1, 2] {
            let gadget = harness.gadget(group, config).unwrap();
            harness.world.entity_mut(gadget).insert(paint.clone());
        }

        let group = reload(&mut harness, scene, group);
        let held = [1, 2].map(|config| {
            let gadget = harness.gadget(group, config).unwrap();
            harness.world.get::<SavedPaint>(gadget).cloned()
        });
        assert_eq!(held, [Some(paint), None]);
    }

    #[test]
    fn a_persistent_platform_round_trips_its_route_index_and_run_state() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLATFORM}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, route_id = 7, \
               start_route = false, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();

        crate::platform::set_route(&mut harness.world, platform, 8).unwrap();
        crate::platform::start(&mut harness.world, platform).unwrap();
        // No reach point on the route, so only the save's own simulation finds point 1.
        harness.advance(Duration::from_secs(10));

        let group = reload(&mut harness, scene, group);
        let platform = harness.gadget(group, 1).unwrap();

        let held = harness.world.get::<Platform>(platform).unwrap();
        assert_eq!(
            (held.route_id, held.start_index, held.run),
            (8, 1, PlatformRun::Running)
        );
        assert_eq!(held.start_scene_ms, 0);
        assert!(harness.world.get::<PlatformPart>(platform).is_none());
    }

    #[test]
    fn a_running_platform_saved_early_comes_back_where_it_was_at_unload() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLATFORM}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, route_id = 8, \
               start_route = false, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();
        crate::platform::start(&mut harness.world, platform).unwrap();
        collect_dirty_blocks(&mut harness.world).unwrap();
        harness.advance(Duration::from_secs(10));

        let group = reload(&mut harness, scene, group);
        let platform = harness.gadget(group, 1).unwrap();
        let held = harness.world.get::<Platform>(platform).unwrap();
        assert_eq!((held.start_index, held.run), (1, PlatformRun::Running));
    }

    #[test]
    fn a_restored_platform_comes_back_at_its_saved_point() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLATFORM}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, route_id = {SEELIE_ROUTE}, \
               start_route = false, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();

        harness
            .world
            .get_mut::<Platform>(platform)
            .unwrap()
            .start_index = 2;

        let group = reload(&mut harness, scene, group);
        let platform = harness.gadget(group, 1).unwrap();
        let at = Vec3::new(170.0, 0.0, 150.0);

        assert_eq!(harness.world.get::<Transform>(platform).unwrap().pos, at);
        let held = harness.world.get::<Platform>(platform).unwrap();
        assert_eq!((held.start_index, held.from), (2, at));
    }

    fn restored_at_point_one(route_id: u32) -> (Transform, Platform) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLATFORM}, \
               pos = {{ x = 150, y = 0, z = 150 }}, rot = {{ x = 0, y = 30, z = 0 }}, level = 1, \
               route_id = {route_id}, start_route = false, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();
        harness
            .world
            .get_mut::<Platform>(platform)
            .unwrap()
            .start_index = 1;

        let group = reload(&mut harness, scene, group);
        let platform = harness.gadget(group, 1).unwrap();
        let transform = *harness.world.get::<Transform>(platform).unwrap();
        let held = harness.world.get::<Platform>(platform).unwrap().clone();

        (transform, held)
    }

    #[test]
    fn a_restored_rot_round_platform_comes_back_turned_to_its_saved_point() {
        let (transform, held) = restored_at_point_one(ROUND_ROUTE);
        let facing = Vec3::new(0.0, 90.0, 0.0);
        assert_eq!(transform.pos, Vec3::new(170.0, 0.0, 150.0));
        assert_eq!((transform.rot, held.from_rot), (facing, facing));
    }

    #[test]
    fn a_restored_platform_off_a_rot_round_route_keeps_its_script_rotation() {
        let (transform, held) = restored_at_point_one(SEELIE_ROUTE);
        let script = Vec3::new(0.0, 30.0, 0.0);
        assert_eq!(transform.pos, Vec3::new(160.0, 0.0, 150.0));
        assert_eq!((transform.rot, held.from_rot), (script, script));
    }

    fn persistent_seelie() -> (Harness, Entity, Entity, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLATFORM}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, route_id = {SEELIE_ROUTE}, \
               start_route = false, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();

        (harness, scene, group, platform)
    }

    fn reloaded_platform(harness: &mut Harness, scene: Entity, group: Entity) -> (Platform, Vec3) {
        let group = reload(harness, scene, group);
        let platform = harness.gadget(group, 1).unwrap();
        let pos = harness.world.get::<Transform>(platform).unwrap().pos;

        (
            harness.world.get::<Platform>(platform).unwrap().clone(),
            pos,
        )
    }

    #[test]
    fn a_platform_saved_on_its_way_to_its_start_point_comes_back_as_the_script_placed_it() {
        let (mut harness, scene, group, platform) = persistent_seelie();
        for _ in 0..2 {
            crate::platform::set_route_index_to_next(&mut harness.world, platform).unwrap();
        }

        crate::platform::start(&mut harness.world, platform).unwrap();
        harness.advance(Duration::from_secs(1));

        let (held, pos) = reloaded_platform(&mut harness, scene, group);
        assert_eq!((held.start_index, held.run), (0, PlatformRun::Stopped));
        assert_eq!(pos, AT);
    }

    #[test]
    fn a_platform_saved_before_its_second_point_comes_back_as_the_script_placed_it() {
        let (mut harness, scene, group, platform) = persistent_seelie();
        crate::platform::start(&mut harness.world, platform).unwrap();
        harness.advance(Duration::from_millis(500));

        let (held, pos) = reloaded_platform(&mut harness, scene, group);
        assert_eq!((held.start_index, held.run), (0, PlatformRun::Stopped));
        assert_eq!(pos, AT);
    }

    #[test]
    fn a_point_array_platform_comes_back_at_its_saved_point_id() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, is_use_point_array = true, \
               persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();
        let setup = PointArraySetup {
            point_array_id: POINT_ARRAY,
            point_ids: vec![1, 2],
            route_type: RouteType::Loop,
            turn_mode: false,
            speed_level: 0,
            arrive_range: 0.0,
            record_mode: RecordMode::None,
        };

        crate::platform::set_point_array(&mut harness.world, platform, setup).unwrap();
        harness.advance(Duration::from_secs(6));
        crate::platform::stop(&mut harness.world, platform).unwrap();

        let (held, _) = reloaded_platform(&mut harness, scene, group);
        assert_eq!((held.point_id, held.route_id), (2, 0));
    }

    /// Saved a second into the leg towards point 2 of points 2 and 3, before reaching either.
    fn point_id_saved_mid_leg(record_mode: RecordMode) -> u32 {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, is_use_point_array = true, \
               persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let platform = harness.gadget(group, 1).unwrap();
        let setup = PointArraySetup {
            point_array_id: POINT_ARRAY,
            point_ids: vec![2, 3],
            route_type: RouteType::OneWay,
            turn_mode: false,
            speed_level: 0,
            arrive_range: 0.0,
            record_mode,
        };

        crate::platform::set_point_array(&mut harness.world, platform, setup).unwrap();
        harness.advance(Duration::from_secs(1));

        reloaded_platform(&mut harness, scene, group).0.point_id
    }

    #[test]
    fn a_prereach_point_array_platform_saves_its_last_point() {
        assert_eq!(point_id_saved_mid_leg(RecordMode::Prereach), 3);
    }

    #[test]
    fn a_reach_point_array_platform_saves_its_first_point() {
        assert_eq!(point_id_saved_mid_leg(RecordMode::Reach), 2);
    }

    #[test]
    fn a_point_array_platform_without_a_record_mode_saves_the_point_last_reached() {
        assert_eq!(point_id_saved_mid_leg(RecordMode::None), 0);
    }

    #[test]
    fn a_worktop_without_is_persistent_comes_back_with_its_init_options() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        let worktop = harness.gadget(group, 4).unwrap();
        crate::interact::worktop::set_options(&mut harness.world, worktop, &[7]).unwrap();
        set_state(&mut harness.world, worktop, GadgetState::GEAR_START).unwrap();

        let group = reload(&mut harness, scene, group);
        let worktop = harness.gadget(group, 4).unwrap();

        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options, &BTreeSet::from([1]));
        assert_eq!(
            harness.world.get::<GadgetStateComp>(worktop).unwrap().0,
            GadgetState::GEAR_START
        );
    }

    fn outside_suites(gadget: GadgetId, oneoff: bool) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true, \
               isOneoff = {oneoff} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ rand_weight = 100 }} }}\n"
        )
    }

    fn spawned_outside_suites(oneoff: bool) -> (Harness, Entity, Entity) {
        let source = outside_suites(GEAR, oneoff);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        spawn_by_config(&mut harness.world, group, MemberKind::Gadget, ConfigId(1)).unwrap();
        harness.settle();
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();

        (harness, scene, group)
    }

    fn saved_left(harness: &Harness, group: Entity) -> usize {
        harness
            .world
            .get::<SavedGadgets>(group)
            .map_or(0, |saved| saved.0.len())
    }

    #[test]
    fn a_saved_gadget_no_suite_holds_spawns_at_load_with_its_part() {
        let (mut harness, scene, group) = spawned_outside_suites(false);
        let group = reload(&mut harness, scene, group);
        assert_eq!(gear_state(&harness, group), GadgetState::GEAR_START);
        assert_eq!(saved_left(&harness, group), 0);
    }

    #[test]
    fn a_saved_part_of_a_dead_one_off_is_dropped_at_load() {
        let (mut harness, scene, group) = spawned_outside_suites(true);
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(1)), 0);
        let group = reload(&mut harness, scene, group);
        assert!(harness.gadget(group, 1).is_none());
        assert_eq!(saved_left(&harness, group), 0);
    }

    /// Group 7's gadget 1, outside every suite, made with `reward` as a script creator does.
    fn rewarded_outside_suites(reward: GeneralReward) -> (Harness, Entity, Entity) {
        let source = outside_suites(REWARD_POINT, false);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let (kind, config) = (MemberKind::Gadget, ConfigId(1));
        spawn_by_config_with(&mut harness.world, group, kind, config, reward).unwrap();
        harness.settle();

        (harness, scene, group)
    }

    fn reward_after_reload(reward: GeneralReward) -> Option<GeneralReward> {
        let (mut harness, scene, group) = rewarded_outside_suites(reward);
        let group = reload(&mut harness, scene, group);
        let gadget = harness.gadget(group, 1)?;

        harness.world.get::<GeneralReward>(gadget).cloned()
    }

    #[test]
    fn a_general_reward_left_untaken_comes_back_with_its_takers_after_a_reload() {
        let reward = GeneralReward {
            item_limit: ItemLimitType::ACTIVITY_CHANNELLER_SLAB,
            ..GeneralReward::for_players(RewardId(3_031_008), BTreeSet::from([OWNER]))
        };
        assert_eq!(reward_after_reload(reward.clone()), Some(reward));
    }

    #[test]
    fn a_general_reward_drop_comes_back_as_each_takers_own_drop() {
        let drop = RewardDrop {
            drop_id: 7,
            drop_num: 2,
            drop_map: BTreeMap::from([(8, 3)]),
        };

        let reward = GeneralReward::for_drop(drop.clone(), BTreeSet::from([OWNER]));

        let restored = reward_after_reload(reward).unwrap();
        assert_eq!(restored.drop, None);
        assert_eq!(restored.player_drops, BTreeMap::from([(OWNER, drop)]));
    }

    #[test]
    fn a_restored_general_reward_with_a_dead_time_goes_when_it_passes() {
        let (mut harness, scene, group) = rewarded_outside_suites(GeneralReward::for_players(
            RewardId(1),
            BTreeSet::from([OWNER]),
        ));
        let gadget = harness.gadget(group, 1).unwrap();
        let dead_time_s = crate::gadget::now_s(&harness.world) + 5;
        let mut reward = harness.world.get_mut::<GeneralReward>(gadget).unwrap();
        reward.dead_time_s = dead_time_s;

        let group = reload(&mut harness, scene, group);
        harness.advance(Duration::from_secs(3));
        assert!(harness.gadget(group, 1).is_some());
        harness.advance(Duration::from_secs(3));
        assert!(harness.gadget(group, 1).is_none());
    }

    #[test]
    fn a_general_reward_point_saved_without_its_reward_is_left_for_its_creator_at_load() {
        let source = outside_suites(REWARD_POINT, true);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        spawn_by_config(&mut harness.world, group, MemberKind::Gadget, ConfigId(1)).unwrap();
        harness.settle();

        let group = reload(&mut harness, scene, group);
        assert!(harness.gadget(group, 1).is_none());
        assert_eq!(saved_left(&harness, group), 0);
    }

    /// Saved in suite 2 with the gear started, then unloaded.
    fn saved_in_suite_two() -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {GEAR}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ rand_weight = 100 }}, \
               {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        harness.settle();
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        (harness, scene)
    }

    /// A target alone keeps a stored suite until its refresh, so none is stored here.
    fn pick_suite_one_afresh(world: &mut World, group: Entity) {
        let mut state = world.get_mut::<SuiteState>(group).unwrap();
        (state.main, state.target) = (0, 1);
    }

    #[test]
    fn a_load_that_picks_another_suite_drops_the_saved_parts() {
        let (mut harness, scene) = saved_in_suite_two();
        let mut hooks = harness.world.resource_mut::<GroupLoadHooks>();
        hooks.restored.push(pick_suite_one_afresh);

        let group = harness.load(scene, 7);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
        assert!(harness.gadget(group, 1).is_none());
        assert_eq!(saved_left(&harness, group), 0);
    }

    #[test]
    fn a_load_that_keeps_the_saved_suite_keeps_the_saved_parts() {
        let (mut harness, scene) = saved_in_suite_two();
        let group = harness.load(scene, 7);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        assert_eq!(gear_state(&harness, group), GadgetState::GEAR_START);
    }

    fn lose_the_saved_suite(world: &mut World, group: Entity) {
        world.get_mut::<SuiteState>(group).unwrap().main = 5;
    }

    #[test]
    fn a_load_whose_saved_suite_the_script_lacks_drops_the_saved_parts() {
        let (mut harness, scene) = saved_in_suite_two();
        let mut hooks = harness.world.resource_mut::<GroupLoadHooks>();
        hooks.restored.push(lose_the_saved_suite);

        let group = harness.load(scene, 7);
        assert!(harness.gadget(group, 1).is_none());
        assert_eq!(saved_left(&harness, group), 0);
    }

    #[test]
    fn a_flow_gadget_comes_back_in_its_disk_state_after_a_reload() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {GEAR}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true }} }}\n\
             init_config = {{ io_type = 1, suite = 1 }}\n\
             suite_disk = {{ [1] = {{ gadgets = {{ {{ config_id = 1, state = 0 }} }} }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();

        let group = reload(&mut harness, scene, group);
        assert_eq!(gear_state(&harness, group), GadgetState::DEFAULT);
    }

    #[test]
    fn a_non_persistent_gadget_is_not_saved() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let plain = harness.gadget(group, 3).unwrap();
        set_state(&mut harness.world, plain, GadgetState::GEAR_START).unwrap();
        let group = reload(&mut harness, scene, group);
        let plain = harness.gadget(group, 3).unwrap();
        assert_eq!(
            harness.world.get::<GadgetStateComp>(plain).unwrap().0,
            GadgetState::DEFAULT
        );
    }

    fn gear_state(harness: &Harness, group: Entity) -> u32 {
        let gear = harness.gadget(group, 1).unwrap();
        harness.world.get::<GadgetStateComp>(gear).unwrap().0
    }

    #[test]
    fn a_gadget_removed_and_created_again_takes_its_script_state() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gear = harness.gadget(group, 1).unwrap();

        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        let (kind, config) = (MemberKind::Gadget, ConfigId(1));
        remove_by_config(&mut harness.world, group, kind, config, RemoveMode::Silent);
        harness.settle();
        spawn_by_config(&mut harness.world, group, kind, config).unwrap();
        harness.settle();

        assert_eq!(gear_state(&harness, group), GadgetState::DEFAULT);
    }

    #[test]
    fn a_gadget_back_with_its_extra_suite_takes_its_script_state() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {GEAR}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ rand_weight = 100 }}, {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        add_extra_suite(&mut harness.world, group, 2).unwrap();
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        remove_extra_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();

        assert_eq!(gear_state(&harness, group), GadgetState::DEFAULT);
    }

    #[test]
    fn an_extra_suite_comes_back_at_load_with_its_saved_gadgets_only() {
        let source = format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, persistent = true }},\n\
               {{ config_id = 2, gadget_id = {PLAIN}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ rand_weight = 100 }}, {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        let (kind, plain) = (MemberKind::Gadget, ConfigId(2));
        remove_by_config(&mut harness.world, group, kind, plain, RemoveMode::Kill);
        harness.settle();

        let group = reload(&mut harness, scene, group);
        assert_eq!(gear_state(&harness, group), GadgetState::GEAR_START);
        assert!(harness.gadget(group, 2).is_none());
        assert_eq!(saved_left(&harness, group), 0);
    }

    #[test]
    fn a_saved_part_applies_to_the_first_spawn_after_a_reload_only() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gear = harness.gadget(group, 1).unwrap();

        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        let group = reload(&mut harness, scene, group);
        assert_eq!(gear_state(&harness, group), GadgetState::GEAR_START);

        let (kind, config) = (MemberKind::Gadget, ConfigId(1));
        remove_by_config(&mut harness.world, group, kind, config, RemoveMode::Kill);
        harness.settle();
        spawn_by_config(&mut harness.world, group, kind, config).unwrap();
        harness.settle();

        assert_eq!(gear_state(&harness, group), GadgetState::DEFAULT);
    }

    #[test]
    fn a_chest_saved_in_a_start_state_its_script_dropped_starts_anew() {
        let source = |state: u32| {
            format!(
                "gadgets = {{ {{ config_id = 1, gadget_id = {CHEST}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1, state = {state}, \
                   persistent = true }} }}\n\
                 init_config = {{ suite = 1 }}\n\
                 suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
            )
        };
        let after_reload = |script: u32, saved: u32| {
            let source = source(script);
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let scene = harness.big_world();
            let group = harness.load(scene, 7);
            let chest = harness.gadget(group, 1).unwrap();
            set_state(&mut harness.world, chest, saved).unwrap();
            let group = reload(&mut harness, scene, group);

            gear_state(&harness, group)
        };

        assert_eq!(after_reload(0, 202), GadgetState::DEFAULT);
        assert_eq!(after_reload(101, 103), GadgetState::CHEST_TRAP);
        assert_eq!(after_reload(202, 202), 202);
        assert_eq!(after_reload(101, 0), GadgetState::DEFAULT);
        assert_eq!(after_reload(103, 101), GadgetState::CHEST_LOCKED);
    }

    /// Official group 133213149: opening one of its three free chests shuts the others in 103.
    #[test]
    fn the_chests_a_pick_one_group_shut_stay_shut_after_a_reload() {
        let chest = |config: u32, x: u32| {
            format!(
                "{{ config_id = {config}, gadget_id = {CHEST}, \
                   pos = {{ x = {x}, y = 0, z = 150 }}, level = 1, persistent = true }}"
            )
        };
        let source = format!(
            "gadgets = {{ {}, {}, {} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3 }}, rand_weight = 100 }} }}\n",
            chest(1, 148),
            chest(2, 150),
            chest(3, 152),
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        for shut in [2, 3] {
            let chest = harness.gadget(group, shut).unwrap();
            set_state(&mut harness.world, chest, GadgetState::CHEST_TRAP).unwrap();
        }

        let group = reload(&mut harness, scene, group);

        for shut in [2, 3] {
            let chest = harness.gadget(group, shut).unwrap();
            let state = harness.world.get::<GadgetStateComp>(chest).unwrap().0;
            assert_eq!(state, GadgetState::CHEST_TRAP);
        }
    }

    #[test]
    fn a_suite_refresh_drops_the_saved_parts() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {CHEST}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }}, {{ rand_weight = 100 }} }}\n"
        );

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let chest = harness.gadget(group, 1).unwrap();

        set_state(&mut harness.world, chest, GadgetState::CHEST_LOCKED).unwrap();
        let group = reload(&mut harness, scene, group);

        set_suite(&mut harness.world, group, 2, ChestRecords::Clear).unwrap();
        set_suite(&mut harness.world, group, 1, ChestRecords::Clear).unwrap();
        harness.settle();

        let chest = harness.gadget(group, 1).unwrap();
        assert_eq!(
            harness.world.get::<GadgetStateComp>(chest).unwrap().0,
            GadgetState::DEFAULT
        );
    }

    #[test]
    fn a_refresh_removing_only_monsters_still_drops_the_saved_parts() {
        let source = format!(
            "monsters = {{ {{ config_id = 2, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 155 }}, level = 1 }} }}\n\
             gadgets = {{ {{ config_id = 1, gadget_id = {GEAR}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 2 }}, rand_weight = 100 }}, \
               {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let part = GadgetPart {
            state: GadgetState::GEAR_START,
            interact: Interactable::Disabled,
            talk_state: 0,
            worktop: None,
            platform: None,
            blossom_chest: None,
            boss_chest: None,
            fish_pool: None,
            custom_tree: None,
            general_reward: None,
            paint: None,
        };

        let saved = SavedGadgets(BTreeMap::from([(ConfigId(1), part)]));
        harness.world.entity_mut(group).insert(saved);
        set_suite(&mut harness.world, group, 2, ChestRecords::Clear).unwrap();
        harness.settle();
        assert_eq!(gear_state(&harness, group), GadgetState::DEFAULT);
    }

    fn picked_and_searched() -> String {
        picked_and_searched_with("")
    }

    fn picked_and_searched_with(fields: &str) -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {FLOWER}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, point_type = 1001{fields} }},\n\
               {{ config_id = 2, gadget_id = {SEARCH_POINT}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1, chest_drop_id = 1000100{fields} }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn interact(harness: &mut Harness, gadget: Entity) {
        let player = harness.player(OWNER);
        let id = harness.entity_id(gadget);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();
    }

    /// Picks and searches both under `before`, then restarts on `after` a gather period later.
    fn restarted_after_looting(before: &str, after: &str) -> (Harness, Entity) {
        let mut harness = Harness::new(&[(7, AT, before)]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        for config in [1, 2] {
            let gadget = harness.gadget(group, config).unwrap();
            interact(&mut harness, gadget);
        }

        let saved = collect_dirty_blocks(&mut harness.world).unwrap();
        let rows = saved
            .into_iter()
            .map(|dirty| (dirty.block, dirty.groups))
            .collect();

        let mut restarted = Harness::new(&[(7, AT, after)]);
        insert_loaded_blocks(&mut restarted.world, rows);
        let mut clock = restarted.world.resource_mut::<WallClock>();
        let later = clock
            .now()
            .saturating_add(GatherConfig::default().respawn_after);
        clock.set(later);
        let scene = restarted.big_world();
        restarted.enter(OWNER, scene, AT);
        let group = restarted.group(scene, 7).expect("loaded around the anchor");

        (restarted, group)
    }

    #[test]
    fn loot_taken_before_its_script_said_oneoff_stays_gone_past_its_respawn() {
        let plain = picked_and_searched();
        let oneoff = picked_and_searched_with(", isOneoff = true");

        let (still_plain, group) = restarted_after_looting(&plain, &plain);
        assert!(still_plain.gadget(group, 1).is_some());
        let (now_oneoff, group) = restarted_after_looting(&plain, &oneoff);
        assert!(now_oneoff.gadget(group, 1).is_none());

        let records = now_oneoff.world.get::<GroupRecords>(group).unwrap();
        let looted = [1, 2].map(|config| (MemberKind::Gadget, ConfigId(config)));
        assert!(
            looted
                .iter()
                .all(|key| records.oneoff_dead.contains_key(key))
        );
    }

    #[test]
    fn a_picked_gather_point_and_an_opened_search_point_stay_gone_after_a_restart() {
        let source = picked_and_searched();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        for config in [1, 2] {
            let gadget = harness.gadget(group, config).unwrap();
            interact(&mut harness, gadget);
        }

        let saved = collect_dirty_blocks(&mut harness.world).unwrap();
        let rows = saved
            .into_iter()
            .map(|dirty| (dirty.block, dirty.groups))
            .collect();

        let mut restarted = Harness::new(&[(7, AT, source.as_str())]);
        insert_loaded_blocks(&mut restarted.world, rows);
        let scene = restarted.big_world();
        restarted.enter(OWNER, scene, AT);
        let group = restarted.group(scene, 7).expect("loaded around the anchor");
        assert!(restarted.gadget(group, 1).is_none());
        assert!(restarted.gadget(group, 2).is_none());
        let records = restarted.world.get::<GroupRecords>(group).unwrap();
        assert!(records.gather_refresh.contains_key(&ConfigId(1)));
        assert!(records.opened_chests.contains(&ConfigId(2)));
    }

    #[test]
    fn a_pool_monster_is_not_saved() {
        use std::sync::Arc;

        use open_shen_lua::{MonsterPoolScript, MonsterScript};
        use open_shen_world_group::persist::GROUP_STATE;
        use open_shen_world_group::proto::GroupStateCompBin;
        use open_shen_world_group::tide::pool::{
            MonsterPools, PointFilter, PoolFill, PoolTideSpec, start_pool_tide,
        };

        let source = "points = { { config_id = 21, pos = { x = 150, y = 0, z = 150 }, tag = 2 } }\n\
             init_config = { suite = 1 }\n\
             suites = { { rand_weight = 100 } }\n";
        let mut harness = Harness::new(&[(7, AT, source)]);
        let slime = MonsterScript {
            config_id: ConfigId(1),
            monster_id: SLIME,
            pos: AT,
            rot: Vec3::ZERO,
            level: 1,
            area_id: None,
            room: 0,
            drop_id: None,
            drop_tag: None,
            pose_id: None,
            affix: Vec::new(),
            is_oneoff: false,
            persistent: false,
            disable_wander: false,
            is_elite: false,
            is_light_config: false,
            title_id: None,
            special_name_id: None,
            ai_config_id: None,
            vision_level: None,
            tag: 2,
            kill_score: 0,
            guest_ban_drop: 0,
            ban_excel_drop: false,
            climate_area_id: 0,
            server_global_values: BTreeMap::new(),
            mark_flag: 0,
        };

        let pool = MonsterPoolScript { pool_id: 5, monsters: vec![slime] };
        let pools = MonsterPools(Arc::new(BTreeMap::from([(5, pool)])));
        harness.world.insert_resource(pools);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let spec = PoolTideSpec {
            pool: 5,
            affix: Vec::new(),
            filter: PointFilter::Tag(2),
            ordered: false,
            total: 1,
            min_alive: 1,
            max_alive: 1,
            values: BTreeMap::new(),
            fill: PoolFill::OnDeath,
        };

        start_pool_tide(&mut harness.world, group, 1, spec).unwrap();
        harness.settle();
        let monster = harness.monster(group, 21).unwrap();
        harness
            .world
            .entity_mut(monster)
            .insert(DroppedHpPercent(75.0));

        let blocks = collect_dirty_blocks(&mut harness.world).unwrap();

        let envelope = &blocks[0].groups[&GroupId(7)];
        let part = |tag: &str| envelope.components[tag].data.clone();
        let monsters = GroupMonstersCompBin::decode(&part(MONSTER_PARTS.tag)[..]).unwrap();
        let state = GroupStateCompBin::decode(&part(GROUP_STATE.tag)[..]).unwrap();
        assert!(monsters.monsters.is_empty());
        assert!(state.persistent_extra.is_empty());
    }

    #[test]
    fn the_hp_drop_watermark_survives_a_reload() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).unwrap();
        harness
            .world
            .entity_mut(monster)
            .insert(DroppedHpPercent(75.0));

        let group = reload(&mut harness, scene, group);

        let monster = harness.monster(group, 1).unwrap();
        let restored = harness.world.get::<DroppedHpPercent>(monster);
        assert_eq!(restored, Some(&DroppedHpPercent(75.0)));
        let saved = harness.world.get::<SavedMonsters>(group);
        assert!(saved.is_none_or(|saved| saved.0.is_empty()));
    }

    #[test]
    fn a_fish_pool_part_round_trips_its_stocks_daily_count_and_owed_fish() {
        let stock = FishStock { gen_num: 3, max_num: 7 };
        let save = FishPoolSave {
            stocks: BTreeMap::from([(FishStockType::Day, stock)]),
            today: 12,
            today_refreshed_s: 1_700_000_000,
            cached: BTreeMap::from([(1, 2), (5, 0)]),
        };

        let bin = fish_pool_bin(save.clone());
        assert_eq!(bin.fish_stock_list[0].stock_type, 2);
        assert_eq!(bin.cached_fish_map.len(), 1);
        let back = fish_pool_from_bin(bin);
        assert_eq!(back.stocks, save.stocks);
        assert_eq!((back.today, back.today_refreshed_s), (12, 1_700_000_000));
        assert_eq!(back.cached, BTreeMap::from([(1, 2)]));
    }

    #[test]
    fn a_custom_tree_part_round_trips_its_nodes_in_order() {
        let node = |parent_index, config_id, slot: &str| TreeNode {
            parent_index,
            config_id,
            slot: slot.to_owned(),
        };

        let tree = vec![node(-1, 10092, "Shed"), node(0, 374702, "Deco2")];

        let bin = custom_tree_bin(tree.clone());

        assert_eq!(bin.node_list[1].parent_index, 0);
        assert_eq!(bin.node_list[1].slot_identifier, "Deco2");
        assert_eq!(custom_tree_from_bin(bin), tree);
    }
}
