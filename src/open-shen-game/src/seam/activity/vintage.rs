//! With world-play and feature-activity, the Vintage booth edit and hunting galleries.

use std::collections::BTreeSet;

use open_shen_ecs::ids::PlayerUid;
use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::vintage::booth::{
    BoothDecoration, check_content_open, check_edit_group, decorate_booth,
};
use open_shen_feature_activity::activities::vintage::hunting::{
    HuntingSettled, HuntingStart, hunting_gallery_started, hunting_settled, start_hunting,
};
use open_shen_feature_activity::activities::vintage::opening_vintage;
use open_shen_feature_activity::world::group_bundle::{
    BundleTold, RegisterGroupBundle, UnregisterGroupBundle,
};
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialGrant};
use open_shen_player_core::avatar::{TrialId, by_guid, choose_avatar};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::{
    CustomGadgetTreeInfo, VintageDecorateBoothReq, VintageHuntingFirstStageSettleInfo,
    VintageHuntingSecondStageSettleInfo, VintageHuntingThirdStageSettleInfo,
    scene_gallery_vintage_hunting_settle_notify::Info,
};
use open_shen_resources::{AvatarTables, GadgetTables, HomeTables};
use open_shen_types::{AvatarId, EntityId, GadgetId, GroupId, Guid, Retcode, SceneId};
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::custom_gadget::tree::{TreeNode, TreeParts, check_tree, converts};
use open_shen_world_gadget::custom_gadget::{CustomGadgetTree, update_tree};
use open_shen_world_group::group::FromGroup;
use open_shen_world_play::gallery::kinds::vintage_hunting::{HuntingSettle, VintageHunting};
use open_shen_world_play::gallery::{find, in_running_gallery, start_for, stop};
use open_shen_world_play::{GalleryId, GallerySettled, GalleryStarted, SettleDetail, StopReason};
use open_shen_world_scene::enter::{ScenePresence, TransferReason, begin_transfer};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use super::irodori_master::{check_can_start, group_point_dest};
use crate::commands::args::ArgReader;

pub(super) const PARTS_MAX: &str = "CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM";
/// The main world scene.
const MAIN_SCENE: SceneId = SceneId(3);

pub(crate) const VINTAGE_USAGE: &str =
    "vintage booth <entity_id> [<parent_index>:<config_id>:<slot>...] | vintage hunt <stage_id>";

#[derive(Debug, PartialEq)]
enum VintageAction {
    Booth(VintageDecorateBoothReq),
    Hunt(u32),
}

/// The stage a hunting transfer will start.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct WaitingHunt(u32);

/// What a started hunting gallery lent its owner, with the trial avatar granted.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct LentHunt {
    gallery: Entity,
    scene: Entity,
    stage_id: u32,
    trial: Option<(TrialId, Guid)>,
}

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });

    r.on_event(on_transfer_finished);
    r.on_event(on_gallery_started);
    r.on_event(on_gallery_settled);
}

/// The requests the 7.2 client has no command id for, as their handlers run them.
pub(crate) fn console(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    match console_arg(args)? {
        VintageAction::Booth(req) => {
            let entity_id = req.entity_id;
            decorate(world, player, &req)
                .map_err(|retcode| format!("booth {entity_id} refused: {retcode:?}"))?;
            Ok(vec![format!("decorated booth {entity_id}")])
        }
        VintageAction::Hunt(stage_id) => {
            start_hunting_gallery(world, player, stage_id)
                .map_err(|retcode| format!("hunting stage {stage_id} refused: {retcode:?}"))?;
            Ok(vec![format!("transferring to hunting stage {stage_id}")])
        }
    }
}

fn console_arg(args: &[String]) -> Result<VintageAction, String> {
    let usage = || format!("usage: {VINTAGE_USAGE}");
    let [action, entity_id, nodes @ ..] = args else {
        return Err(usage());
    };
    if action.eq_ignore_ascii_case("hunt") && nodes.is_empty() {
        let mut reader = ArgReader::new(std::slice::from_ref(entity_id));
        let stage_id = reader.u32("stage_id").map_err(|error| error.to_string())?;
        return Ok(VintageAction::Hunt(stage_id));
    }

    if !action.eq_ignore_ascii_case("booth") {
        return Err(usage());
    }

    let mut reader = ArgReader::new(std::slice::from_ref(entity_id));
    let entity_id = reader.u32("entity_id").map_err(|error| error.to_string())?;
    let nodes = nodes
        .iter()
        .map(|word| node_arg(word))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(VintageAction::Booth(VintageDecorateBoothReq {
        entity_id,
        combination_info: Some(CustomGadgetTreeInfo {
            node_list: nodes.iter().map(TreeNode::to_client).collect(),
            ..CustomGadgetTreeInfo::default()
        }),
        ..VintageDecorateBoothReq::default()
    }))
}

pub(super) fn node_arg(word: &str) -> Result<TreeNode, String> {
    let bad = || format!("node must look like <parent_index>:<config_id>:<slot>, got {word}");
    let mut parts = word.splitn(3, ':');
    let (Some(parent), Some(config), Some(slot)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };

    Ok(TreeNode {
        parent_index: parent.parse().map_err(|_| bad())?,
        config_id: config.parse().map_err(|_| bad())?,
        slot: slot.to_owned(),
    })
}

/// Runs every check in order before decorating the booth.
fn decorate(
    world: &mut World,
    player: Entity,
    req: &VintageDecorateBoothReq,
) -> Result<(), Retcode> {
    check_content_open(world, player)?;
    let booth = find_booth(world, player, req.entity_id)?;

    let from = world.get::<FromGroup>(booth).copied();
    let group_id = from.map_or(GroupId(0), |from| from.group_id);
    check_edit_group(world, player, group_id)?;

    let (nodes, parts) = booth_tree(world, booth, req)?;

    let decoration = BoothDecoration {
        group_id,
        gadget_config_id: from.map_or(0, |from| from.config_id.0),
        used_items: parts.needed,
        node_count: u32::try_from(nodes.len()).unwrap_or(u32::MAX),
    };

    decorate_booth(world, player, &decoration)?;
    update_tree(world, booth, nodes);

    Ok(())
}

/// The owner's own scene must hold a gadget of that entity id that carries a tree.
fn find_booth(world: &World, player: Entity, entity_id: u32) -> Result<Entity, Retcode> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::CUR_SCENE_IS_NULL)?
        .scene;
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if uid != Some(world.resource::<WorldState>().owner) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let booth = entity_by_id(world, scene, EntityId::from_raw(entity_id))
        .filter(|&entity| world.get::<Gadget>(entity).is_some())
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if world.get::<CustomGadgetTree>(booth).is_none() {
        return Err(Retcode::FAIL);
    }

    Ok(booth)
}

fn booth_tree(
    world: &World,
    booth: Entity,
    req: &VintageDecorateBoothReq,
) -> Result<(Vec<TreeNode>, TreeParts), Retcode> {
    let nodes: Vec<TreeNode> = req
        .combination_info
        .iter()
        .flat_map(|info| &info.node_list)
        .map(TreeNode::from_client)
        .collect();
    let data = world.resource::<GameData>().0.clone();
    let root = world
        .get::<Gadget>(booth)
        .map_or(GadgetId(0), |gadget| gadget.gadget_id);
    let max_parts = data.item().const_values.u32(PARTS_MAX).unwrap_or(0);
    let parts = check_booth_tree(data.home(), data.gadget(), max_parts as usize, root, &nodes)?;

    Ok((nodes, parts))
}

/// A failed conversion and a slot named twice both answer `FAIL`, before the slot check.
fn check_booth_tree(
    home: &HomeTables,
    gadgets: &GadgetTables,
    max_parts: usize,
    root: GadgetId,
    nodes: &[TreeNode],
) -> Result<TreeParts, Retcode> {
    if !converts(nodes) {
        return Err(Retcode::FAIL);
    }

    let mut slots = BTreeSet::new();
    if !nodes.iter().all(|node| slots.insert(node.slot.as_str())) {
        return Err(Retcode::FAIL);
    }

    check_tree(home, gadgets, max_parts, root, nodes)
        .ok_or(Retcode::GADGET_CUSTOM_COMBINATION_INVALID)
}

/// The hunting checks, then the jump to the stage.
fn start_hunting_gallery(world: &mut World, player: Entity, stage_id: u32) -> Result<(), Retcode> {
    let start = start_hunting(world, player, stage_id)?;
    jump_to_stage(world, player, start)
}

/// The scene checks, then the jump to the stage group's point.
///
/// The arrival starts the gallery.
fn jump_to_stage(world: &mut World, player: Entity, start: HuntingStart) -> Result<(), Retcode> {
    let stage_id = start.stage_id;
    check_scene(world, player, GalleryId(start.gallery_id))?;

    let Some(dest) = group_point_dest(world, MAIN_SCENE, start.group_id, start.point_id) else {
        let (group_id, point_id) = (start.group_id, start.point_id);
        debug!("hunting stage {stage_id} refused: no point {point_id:?} in group {group_id:?}");
        return Err(Retcode::FAIL);
    };
    if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::VintageHunting) {
        debug!("hunting stage {stage_id} refused: the transfer answered {retcode:?}");
        return Err(Retcode::FAIL);
    }

    world.entity_mut(player).insert(WaitingHunt(stage_id));

    Ok(())
}

/// The owner's own world, scene 3, then the shared start check.
fn check_scene(world: &World, player: Entity, gallery_id: GalleryId) -> Result<(), Retcode> {
    let refuse = |reason: &str| -> Result<(), Retcode> {
        debug!("hunting gallery {gallery_id:?} refused: {reason}");
        Err(Retcode::FAIL)
    };

    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player) != Some(&PlayerUid(owner)) {
        return refuse("not in the player's own world");
    }

    let Some(presence) = world.get::<ScenePresence>(player) else {
        return refuse("in no scene");
    };

    if presence.scene_id != MAIN_SCENE {
        return refuse(&format!("in scene {:?}, not scene 3", presence.scene_id));
    }

    let data = &world.resource::<GameData>().0;
    if data.dungeon().galleries.get(gallery_id.0).is_none() {
        return refuse("no gallery row");
    }

    if in_running_gallery(world, presence.scene, owner) {
        return refuse("already in a running gallery of scene 3");
    }

    // Answers `FAIL`, not the start check's own retcode.
    match check_can_start(world, player) {
        Ok(()) => Ok(()),
        Err(retcode) => refuse(&format!("checkCanStartGallery answered {retcode:?}")),
    }
}

/// The hunting jump starts its gallery, another transfer stops it.
fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let Some(WaitingHunt(stage_id)) = world.entity_mut(player).take::<WaitingHunt>() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().vintage_hunts.get(stage_id) else {
        return;
    };

    let gallery_id = GalleryId(row.gallery_id);
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return;
    };

    if presence.scene_id != MAIN_SCENE {
        return debug!(
            "{} left scene 3 before hunting stage {stage_id} began",
            event.uid
        );
    }

    if event.reason != TransferReason::VintageHunting {
        if let Some(gallery) = find(world, presence.scene, gallery_id) {
            stop(world, gallery, StopReason::OwnerLeaveScene, true);
        }
        return;
    }

    if let Err(retcode) = check_can_start(world, player) {
        return debug!("hunting stage {stage_id} did not start: {retcode:?}");
    }

    match start_for(world, presence.scene, gallery_id, vec![event.uid]) {
        Ok(_) => hunting_gallery_started(world, player, stage_id),
        Err(error) => debug!("hunting stage {stage_id} did not start: {error}"),
    }
}

/// Lends the trial, team lock and bundles.
///
/// Any of them failing stops it `INIT_FAILED`.
fn on_gallery_started(world: &mut World, event: &GalleryStarted) {
    let Some(stage_id) = world
        .get::<VintageHunting>(event.gallery)
        .map(|held| held.stage_id)
    else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.owner) else {
        return stop(world, event.gallery, StopReason::InitFailed, true);
    };

    let lent = LentHunt {
        gallery: event.gallery,
        scene: event.scene,
        stage_id,
        trial: None,
    };

    world.entity_mut(player).insert(lent);
    if lend_hunt(world, player, stage_id).is_none() {
        stop(world, event.gallery, StopReason::InitFailed, true);
    }
}

fn lend_hunt(world: &mut World, player: Entity, stage_id: u32) -> Option<()> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let activity = opening_vintage(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().vintage_hunts.get(stage_id)?;
    let chosen = by_guid(world, player, choose_avatar(world, player)?)?;
    let avatar_id = world.get::<Avatar>(chosen)?.avatar_id;
    let trial_id = listed_trial(data.avatar(), &row.trial_avatar_id_list, avatar_id)?;

    let grant = TrialGrant::VintageHunting;
    let guid = trial::grant(world, player, trial_id, grant, GrantMode::Force).ok()??;
    if let Some(mut lent) = world.get_mut::<LentHunt>(player) {
        lent.trial = Some((trial_id, guid));
    }

    set_scene_team(world, player, &[guid]);

    for &bundle_id in &row.group_bundle_id_list {
        let register = RegisterGroupBundle {
            uid,
            bundle_id,
            activity_id: activity.0,
            told: BundleTold::Nobody,
        };
        request(world, register);
    }

    Some(())
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let Some(lent) = world.get::<LentHunt>(player).copied() else {
        return;
    };

    let Some((_, guid)) = lent.trial else {
        return;
    };

    if scene_entity(world, scene_id) == Some(lent.scene) {
        set_entry_team(world, player, &[guid]);
    }
}

/// The first listed trial that lends the avatar.
pub(super) fn listed_trial(
    avatars: &AvatarTables,
    trials: &[u32],
    avatar_id: AvatarId,
) -> Option<TrialId> {
    let of_avatar = |id: &&u32| {
        let row = avatars.trials.get(**id);
        row.is_some_and(|row| row.avatar_id() == avatar_id)
    };
    trials.iter().find(of_avatar).copied().map(TrialId)
}

/// Recycles the gallery's resources, then settles the activity.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::VintageHunting { stage_id, settle } = &event.result.detail else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let lent = world.get::<LentHunt>(player).copied();
    if let Some(lent) = lent.filter(|lent| lent.gallery == event.gallery) {
        world.entity_mut(player).remove::<LentHunt>();
        recycle(world, player, lent);
    }

    hunting_settled(world, player, &settled(*stage_id, settle));
}

/// The bundles forced out, the team back, the trial gone.
fn recycle(world: &mut World, player: Entity, lent: LentHunt) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let bundles = data.activity().vintage_hunts.get(lent.stage_id);
    for &bundle_id in bundles
        .map(|row| row.group_bundle_id_list.as_slice())
        .unwrap_or_default()
    {
        let unregister = UnregisterGroupBundle { uid, bundle_id, force: true };
        request(world, unregister);
    }

    set_scene_team(world, player, &[]);
    if let Some((trial_id, _)) = lent.trial {
        trial::remove(world, player, trial_id, DelNotify::Send);
    }
}

/// World-play's settle in the activity's shape: the stage oneof and the counts it leaves out.
fn settled(stage_id: u32, settle: &HuntingSettle) -> HuntingSettled {
    let mut settled = HuntingSettled {
        stage_id,
        info: Info::ThirdStageInfo(VintageHuntingThirdStageSettleInfo::default()),
        capture_no_battle_num: 0,
        capture_type_num: 0,
        boss_weak_times: 0,
    };
    settled.info = match settle {
        HuntingSettle::First(first) => Info::FirstStageInfo(VintageHuntingFirstStageSettleInfo {
            score: first.score,
            timid_cnt: first.timid_cnt,
            brutal_cnt: first.brutal_cnt,
            elite_cnt: first.elite_cnt,
            ..VintageHuntingFirstStageSettleInfo::default()
        }),
        HuntingSettle::Second {
            capture_animal_num,
            total_num,
            animal_count_map,
            capture_no_battle_num,
            capture_type_num,
        } => {
            settled.capture_no_battle_num = *capture_no_battle_num;
            settled.capture_type_num = *capture_type_num;
            Info::SecondStageInfo(VintageHuntingSecondStageSettleInfo {
                capture_animal_num: *capture_animal_num,
                total_num: *total_num,
                animal_count_map: animal_count_map.clone().into_iter().collect(),
                ..VintageHuntingSecondStageSettleInfo::default()
            })
        }
        HuntingSettle::Third { left_time_s, boss_weak_times, is_success } => {
            settled.boss_weak_times = *boss_weak_times;
            Info::ThirdStageInfo(VintageHuntingThirdStageSettleInfo {
                left_time: *left_time_s,
                is_success: *is_success,
                ..VintageHuntingThirdStageSettleInfo::default()
            })
        }
    };

    settled
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::team::specified::{enter_scene, is_specified};
    use open_shen_resources::{
        ActivityTables, CustomConfigRow, CustomSlotRow, GadgetConfigs, GadgetRow, Table,
        TrialAvatarRow, VintageHuntingRow,
    };
    use open_shen_types::{ItemId, MainQuestId, PointId, QuestId, Uid, UnixMillis, Vec3};
    use open_shen_world_scene::enter::Entering;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::get_or_spawn_scene;
    use open_shen_world_scene::world::WorldMode;

    use super::*;
    use crate::runtime::testing::{first_team, fixture_pack};
    use crate::seam::activity::irodori_master;

    const BOOTH: GadgetId = GadgetId(70_800_253);
    const SHED: u32 = 10_092;
    const DECO: u32 = 374_702;

    /// The booth's `Shed` slot takes the shed, whose `Deco1` slot takes booth furniture.
    fn tables() -> (HomeTables, GadgetTables) {
        let slot = |slot_id, optional: Vec<u32>| CustomSlotRow {
            slot_id,
            optional_parts: optional,
            ..CustomSlotRow::default()
        };

        let config = |config_id, gadget_id| CustomConfigRow {
            config_id,
            gadget_id: GadgetId(gadget_id),
            item_id: ItemId(config_id),
        };

        let home = HomeTables {
            custom_slots: Table::from_rows(
                "slots",
                vec![slot(41, vec![SHED]), slot(51, vec![DECO])],
            )
            .unwrap(),
            custom_configs: Table::from_rows(
                "configs",
                vec![config(SHED, 70_800_254), config(DECO, 70_800_255)],
            )
            .unwrap(),
            ..HomeTables::default()
        };

        let gadget = |id, kind: &str, json_name: &str| GadgetRow {
            id: GadgetId(id),
            gadget_type: kind.to_owned(),
            json_name: json_name.to_owned(),
            ..GadgetRow::default()
        };

        let rows = vec![
            gadget(BOOTH.0, "CustomGadget", "Booth"),
            gadget(70_800_254, "CustomGadget", "Shed"),
            gadget(70_800_255, "Gadget", "Deco"),
        ];
        let gadgets = GadgetTables {
            gadgets: Table::from_rows("gadgets", rows).unwrap(),
            configs: GadgetConfigs::default()
                .with_custom_slots("Booth", &[("Shed", 41)])
                .with_custom_slots("Shed", &[("Deco1", 51)]),
            ..GadgetTables::default()
        };

        (home, gadgets)
    }

    fn node(parent_index: i32, config_id: u32, slot: &str) -> TreeNode {
        TreeNode { parent_index, config_id, slot: slot.to_owned() }
    }

    fn check(nodes: &[TreeNode]) -> Result<TreeParts, Retcode> {
        let (home, gadgets) = tables();
        check_booth_tree(&home, &gadgets, 20, BOOTH, nodes)
    }

    #[test]
    fn a_booth_tree_is_refused_by_the_tree_checks_in_order() {
        let shed = node(-1, SHED, "Shed");

        let unconverted = check(&[node(1, DECO, "Deco1"), shed.clone()]);
        let twice = check(&[shed.clone(), node(0, DECO, "Shed")]);
        let wrong_part = check(&[shed.clone(), node(0, SHED, "Deco1")]);
        let decorated = check(&[shed, node(0, DECO, "Deco1")]);

        assert_eq!(unconverted, Err(Retcode::FAIL));
        assert_eq!(twice, Err(Retcode::FAIL));
        assert_eq!(wrong_part, Err(Retcode::GADGET_CUSTOM_COMBINATION_INVALID));
        let needed = decorated.unwrap().needed;
        let expected = [(ItemId(SHED), 1), (ItemId(DECO), 1)];
        assert_eq!(needed.into_iter().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_console_line_reads_the_booth_entity_and_its_nodes() {
        let args = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();

        let parsed = console_arg(&args("booth 33554433 -1:10092:Shed 0:374702:Deco1"));

        let nodes = [node(-1, SHED, "Shed"), node(0, DECO, "Deco1")];
        let expected = VintageDecorateBoothReq {
            entity_id: 33_554_433,
            combination_info: Some(CustomGadgetTreeInfo {
                node_list: nodes.iter().map(TreeNode::to_client).collect(),
                ..CustomGadgetTreeInfo::default()
            }),
            ..VintageDecorateBoothReq::default()
        };

        assert_eq!(parsed, Ok(VintageAction::Booth(expected)));
        assert!(console_arg(&args("booth 1 -1:x:Shed")).is_err());
        assert!(console_arg(&args("booth")).is_err());
        assert!(console_arg(&args("paint 1")).is_err());
        assert_eq!(console_arg(&args("hunt 2")), Ok(VintageAction::Hunt(2)));
        assert!(console_arg(&args("hunt two")).is_err());
        assert!(console_arg(&args("hunt 2 3")).is_err());
    }

    #[test]
    fn the_lent_trial_is_the_listed_one_of_the_chosen_avatar() {
        let trial = |trial_avatar_id, avatar_id: u32| TrialAvatarRow {
            trial_avatar_id,
            trial_avatar_param_list: vec![avatar_id, 80],
            ..TrialAvatarRow::default()
        };

        let rows = vec![trial(10_002, 10_000_005), trial(10_003, 10_000_007)];
        let avatars = AvatarTables {
            trials: Table::from_rows("trials", rows).unwrap(),
            ..AvatarTables::default()
        };

        let listed = [10_002, 10_003];

        let lumine = listed_trial(&avatars, &listed, AvatarId(10_000_007));
        let other = listed_trial(&avatars, &listed, AvatarId(10_000_021));

        assert_eq!((lumine, other), (Some(TrialId(10_003)), None));
    }

    /// The minimal pack's only trial row, lending the fixture avatar.
    const TRIAL: TrialId = TrialId(1);
    const OTHER_SCENE: SceneId = SceneId(1001);
    const OWNER: Uid = Uid(1);
    /// The minimal pack's only gallery row, in scene 3.
    const HUNT_GALLERY: GalleryId = GalleryId(9001);

    /// The owner alone in its big world, with its first team.
    fn owner() -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(fixture_pack()),
            now: UnixMillis(0),
        };

        let mut world = registry.new_world(&init, &|_| {}).world;

        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        first_team(&mut world, player);

        (world, player)
    }

    /// The owner with its first team, holding a hunt in scene 3 that lent `TRIAL` alone.
    fn hunting() -> (World, Entity, Guid) {
        let (mut world, player) = owner();
        let scene = get_or_spawn_scene(&mut world, MAIN_SCENE).unwrap();
        let grant = TrialGrant::VintageHunting;
        let guid = trial::grant(&mut world, player, TRIAL, grant, GrantMode::Force);
        let guid = guid.unwrap().unwrap();
        let lent = LentHunt {
            gallery: world.spawn_empty().id(),
            scene,
            stage_id: 1,
            trial: Some((TRIAL, guid)),
        };

        world.entity_mut(player).insert(lent);
        set_scene_team(&mut world, player, &[guid]);

        (world, player, guid)
    }

    fn stand_in(world: &mut World, player: Entity, scene_id: SceneId) {
        let presence = ScenePresence {
            scene: get_or_spawn_scene(world, scene_id).unwrap(),
            scene_id,
            kind: SceneKind::BigWorld,
        };
        world.entity_mut(player).insert(presence);
    }

    #[test]
    fn a_hunting_start_outside_scene_3_or_the_owners_solo_world_or_with_a_team_held_fails() {
        let (mut world, player) = owner();
        stand_in(&mut world, player, MAIN_SCENE);
        let lead = world.get::<ActiveTeam>(player).unwrap().avatars[0];
        let formal = world.get::<ObjectGuid>(lead).unwrap().0;
        let set_mode = |world: &mut World, mode: WorldMode| {
            world.resource_mut::<WorldState>().mode = mode;
        };

        let alone = check_scene(&world, player, HUNT_GALLERY);
        set_mode(&mut world, WorldMode::Multi);
        let in_co_op = check_scene(&world, player, HUNT_GALLERY);
        set_mode(&mut world, WorldMode::Single);
        let quest = TrialGrant::Quest { main: MainQuestId(1), quest: QuestId(101) };
        trial::grant(&mut world, player, TRIAL, quest, GrantMode::Force).unwrap();
        let quest_trial = check_scene(&world, player, HUNT_GALLERY);
        trial::remove(&mut world, player, TRIAL, DelNotify::Skip);
        set_scene_team(&mut world, player, &[formal]);
        let team_held = check_scene(&world, player, HUNT_GALLERY);
        set_scene_team(&mut world, player, &[]);
        stand_in(&mut world, player, OTHER_SCENE);
        let elsewhere = check_scene(&world, player, HUNT_GALLERY);

        assert_eq!(alone, Ok(()));
        let refused = [in_co_op, quest_trial, team_held, elsewhere];
        assert_eq!(refused, [Err(Retcode::FAIL); 4]);
    }

    #[test]
    fn a_hunting_start_by_a_guest_in_a_running_gallery_or_without_its_gallery_row_fails() {
        let (mut world, player) = owner();
        stand_in(&mut world, player, MAIN_SCENE);
        let scene = world.get::<ScenePresence>(player).unwrap().scene;

        let no_row = check_scene(&world, player, GalleryId(1));
        world.resource_mut::<WorldState>().owner = Uid(2);
        let guest = check_scene(&world, player, HUNT_GALLERY);
        world.resource_mut::<WorldState>().owner = OWNER;
        start_for(&mut world, scene, HUNT_GALLERY, vec![OWNER]).unwrap();
        let running = check_scene(&world, player, HUNT_GALLERY);

        assert_eq!([no_row, guest, running], [Err(Retcode::FAIL); 3]);
    }

    #[test]
    fn a_hunting_arrival_the_checks_refuse_starts_nothing_and_one_they_pass_starts_it() {
        let (mut world, player) = owner();
        let mut pack = fixture_pack();
        let stage = VintageHuntingRow {
            id: 1,
            gallery_id: HUNT_GALLERY.0,
            ..VintageHuntingRow::default()
        };

        pack.set_activity(ActivityTables {
            vintage_hunts: Table::from_rows("hunts", vec![stage]).unwrap(),
            ..ActivityTables::default()
        });

        world.resource_mut::<GameData>().0 = Arc::new(pack);
        stand_in(&mut world, player, MAIN_SCENE);
        let scene = world.get::<ScenePresence>(player).unwrap().scene;
        let arrived = TransferFinished {
            uid: OWNER,
            scene_id: MAIN_SCENE,
            reason: TransferReason::VintageHunting,
        };

        world.resource_mut::<WorldState>().mode = WorldMode::Multi;
        world.entity_mut(player).insert(WaitingHunt(1));
        on_transfer_finished(&mut world, &arrived);
        let refused = find(&world, scene, HUNT_GALLERY);
        let waiting = world.get::<WaitingHunt>(player).copied();
        let lent = world.get::<LentHunt>(player).copied();
        world.resource_mut::<WorldState>().mode = WorldMode::Single;
        world.entity_mut(player).insert(WaitingHunt(1));
        on_transfer_finished(&mut world, &arrived);

        assert_eq!((refused, waiting, lent), (None, None, None));
        assert!(find(&world, scene, HUNT_GALLERY).is_some());
    }

    #[test]
    fn a_hunting_start_jumps_to_its_group_point_and_one_missing_from_the_group_fails() {
        let (mut world, player) = irodori_master::tests::world();
        stand_in(&mut world, player, MAIN_SCENE);
        let start = HuntingStart {
            stage_id: 1,
            gallery_id: HUNT_GALLERY.0,
            group_id: irodori_master::tests::LEVEL_GROUP,
            point_id: PointId(irodori_master::tests::LEVEL_POINT),
        };

        let unknown = HuntingStart {
            point_id: PointId(irodori_master::tests::LEVEL_POINT + 1),
            ..start
        };

        let missing = jump_to_stage(&mut world, player, unknown);
        let nothing = world.get::<WaitingHunt>(player).copied();
        let unmoved = world.get::<Entering>(player).is_none();
        let jumped = jump_to_stage(&mut world, player, start);

        assert_eq!(
            (missing, nothing, unmoved),
            (Err(Retcode::FAIL), None, true)
        );
        assert_eq!(jumped, Ok(()));
        assert_eq!(world.get::<WaitingHunt>(player), Some(&WaitingHunt(1)));
        let entering = world.get::<Entering>(player).unwrap();
        let landing = (entering.dest.scene_id, entering.dest.pos, entering.dest.rot);
        let point = (
            MAIN_SCENE,
            Vec3::new(151.0, 2.0, 152.0),
            Vec3::new(0.0, 90.0, 0.0),
        );
        assert_eq!(
            (landing, entering.reason),
            (point, TransferReason::VintageHunting)
        );
    }

    #[test]
    fn a_jump_inside_the_hunting_scene_lends_the_trial_again_and_one_out_does_not() {
        let (mut world, player, guid) = hunting();
        let trial = trial::by_guid(&world, player, guid);

        enter_scene(&mut world, player, OTHER_SCENE);
        on_joining(&mut world, player, OTHER_SCENE);
        let elsewhere = is_specified(&world, player);
        enter_scene(&mut world, player, MAIN_SCENE);
        on_joining(&mut world, player, MAIN_SCENE);

        assert!(!elsewhere);
        let team = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(team.avatars, Vec::from_iter(trial));
    }

    #[test]
    fn each_stage_settle_reaches_the_activity_in_its_notify_shape() {
        let second = HuntingSettle::Second {
            capture_animal_num: 4,
            total_num: 9,
            animal_count_map: [(28_020_310, 4)].into(),
            capture_no_battle_num: 1,
            capture_type_num: 2,
        };

        let third = HuntingSettle::Third {
            left_time_s: 30,
            boss_weak_times: 2,
            is_success: true,
        };

        let second = settled(2, &second);
        let third = settled(3, &third);

        let Info::SecondStageInfo(info) = &second.info else {
            panic!("{second:?}");
        };

        assert_eq!((info.capture_animal_num, info.total_num), (4, 9));
        assert_eq!(info.animal_count_map[&28_020_310], 4);
        assert_eq!(
            (second.capture_no_battle_num, second.capture_type_num),
            (1, 2)
        );
        let Info::ThirdStageInfo(info) = &third.info else {
            panic!("{third:?}");
        };

        assert_eq!(
            (info.left_time, info.is_success, third.boss_weak_times),
            (30, true, 2)
        );
    }
}
