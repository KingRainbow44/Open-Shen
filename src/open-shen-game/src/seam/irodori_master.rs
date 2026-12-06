//! With world-play and feature-activity, the Irodori master galleries: start, cutscene, settle.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::irodori_master::{
    MasterSettled, is_current_master, mark_master_cg_viewed, master_gallery_started,
    master_settled, start_master,
};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::avatar::{TrialId, by_guid, choose_avatar};
use open_shen_player_core::team::lock;
use open_shen_player_core::team::specified::{is_specified, set_scene_team};
use open_shen_proto::game::{
    GalleryStopReason, IrodoriMasterGalleryCgEndNotify, IrodoriMasterGallerySettleInfo,
    IrodoriMasterGallerySettleNotify, IrodoriMasterStartGalleryReq,
};
use open_shen_resources::IrodoriMasterLevelRow;
use open_shen_types::{ConfigId, GroupId, Guid, PointId, Retcode, SceneId, Uid};
use open_shen_world_combat::del_all_buffs;
use open_shen_world_group::api::find_or_load_group;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::dynamic::{
    DynamicGroups, Unload, register_dynamic_group, unregister_dynamic_group,
};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::load::group_script;
use open_shen_world_play::gallery::irodori_master::{IrodoriMaster, cg_end, init_detail};
use open_shen_world_play::gallery::{find, start_for, stop};
use open_shen_world_play::{Gallery, GalleryId, GallerySettled, SettleDetail, StopReason};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

use super::vintage::listed_trial;

/// Official `is_resource_guard_` and `grant_trial_avatar_guid_`, on the gallery's owner.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct LentMaster {
    gallery: Entity,
    scene: Entity,
    level_id: u32,
    arrived: bool,
    trial: Option<(TrialId, Guid)>,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_notify(start_master_gallery);
    r.on_notify(master_cg_ended);
    r.on_event(on_transfer_finished);
    r.on_event(on_gallery_settled);
}

/// Never answered: base gives its `Rsp` no command id, so a refusal is only logged.
fn start_master_gallery(world: &mut World, ctx: &HandlerCtx, req: IrodoriMasterStartGalleryReq) {
    let (level_id, difficulty) = (req.level_id, req.difficulty);
    if let Err(retcode) = start_gallery(world, ctx.player, level_id, difficulty) {
        debug!("Irodori master level {level_id} at {difficulty} refused: {retcode:?}");
    }
}

/// Official `startIrodoriMasterGallery` past its checks, then `onStart`'s jump with reason 82.
fn start_gallery(
    world: &mut World,
    player: Entity,
    level_id: u32,
    difficulty: u32,
) -> Result<(), Retcode> {
    let start = start_master(world, player, level_id, difficulty)?;
    let presence = world
        .get::<ScenePresence>(player)
        .copied()
        .ok_or(Retcode::FAIL)?;
    if presence.scene_id != start.scene_id {
        return Err(Retcode::FAIL);
    }
    check_can_start(world, player)?;
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;

    let gallery_id = GalleryId(start.gallery_id);
    let gallery = start_for(world, presence.scene, gallery_id, vec![uid]).map_err(|error| {
        debug!("Irodori master gallery {gallery_id:?} not started: {error}");
        Retcode::FAIL
    })?;
    init_detail(world, gallery, level_id, difficulty, start.is_cg_viewed);

    let lent = LentMaster {
        gallery,
        scene: presence.scene,
        level_id,
        arrived: false,
        trial: None,
    };
    world.entity_mut(player).insert(lent);

    let jumped = group_point_dest(world, start.scene_id, start.group_id, start.point_id)
        .ok_or(Retcode::NOT_FOUND_CONFIG)
        .and_then(|dest| {
            begin_transfer(world, player, dest, TransferReason::IrodoriMaster)
                .map_err(|_| Retcode::FAIL)
        });
    if let Err(retcode) = jumped {
        stop(world, gallery, StopReason::InitFailed, true);
        return Err(retcode);
    }

    master_gallery_started(world, player, level_id, difficulty, start.gallery_id);
    Ok(())
}

/// Official `checkCanStartGallery` for sword way and vintage hunting: owner alone, no team held.
pub(super) fn check_can_start(world: &World, player: Entity) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let state = world.resource::<WorldState>();
    if uid != Some(state.owner) || state.mode != WorldMode::Single {
        return Err(Retcode::FAIL);
    }
    if holds_quest_trial(world, player) {
        return Err(Retcode::IS_USING_TRIAL_AVATAR);
    }
    if lock::is_locked(world, player) {
        return Err(Retcode::IS_IN_LOCK_AVATAR_QUEST);
    }
    if is_specified(world, player) {
        return Err(Retcode::IS_IN_LOCK_AVATAR);
    }

    Ok(())
}

/// Official `getQuestTempAvatarGuidSet`: the trial avatars a quest lent.
fn holds_quest_trial(world: &World, player: Entity) -> bool {
    let trials = trial::trial_avatars(world, player);
    trials.iter().any(|(_, avatar)| {
        let grant = world.get::<TrialAvatar>(*avatar).map(|held| held.grant);
        matches!(grant, Some(TrialGrant::Quest { .. }))
    })
}

/// Official `getIrodoriMasterLevelTransferPosAndRot` and vintage hunting's: a group script's point.
pub(super) fn group_point_dest(
    world: &mut World,
    scene_id: SceneId,
    group_id: GroupId,
    point_id: PointId,
) -> Option<TransferDest> {
    let script = group_script(world, scene_id, group_id).ok()?;
    let config_id = ConfigId(point_id.0);
    let point = script
        .points
        .iter()
        .find(|point| point.config_id == config_id)?;

    Some(TransferDest::Pos {
        scene_id,
        pos: point.pos,
        rot: Some(point.rot),
    })
}

/// Official owner `onPlayerEnter`: the jump's arrival lends the level, a later entry stops it.
fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(lent) = world.get::<LentMaster>(player).copied() else {
        return;
    };

    let reason = match (lent.arrived, event.reason) {
        (false, TransferReason::IrodoriMaster) => {
            if arrive(world, player, lent).is_some() {
                return;
            }
            StopReason::InitFailed
        }
        (true, TransferReason::IrodoriMaster) => StopReason::InitFailed,
        _ => StopReason::OwnerLeaveScene,
    };
    stop(world, lent.gallery, reason, true);
}

/// The group loaded, the chosen avatar's listed trial alone, buffs dropped, the difficulty event.
fn arrive(world: &mut World, player: Entity, mut lent: LentMaster) -> Option<()> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().irodori_master_levels.get(lent.level_id)?;
    lent.arrived = true;
    world.entity_mut(player).insert(lent);
    let group = load_level_group(world, uid, lent.scene, row)?;

    let chosen = by_guid(world, player, choose_avatar(world, player)?)?;
    let avatar_id = world.get::<Avatar>(chosen)?.avatar_id;
    let trial_id = listed_trial(data.avatar(), &row.trial_avatar_list, avatar_id)?;
    let grant = TrialGrant::IrodoriMaster;
    let guid = trial::grant(world, player, trial_id, grant, GrantMode::Force).ok()??;
    lent.trial = Some((trial_id, guid));
    world.entity_mut(player).insert(lent);
    set_scene_team(world, player, &[guid]);
    del_all_buffs(world, player);

    raise_on_level_group(world, lent.gallery, group, EventType::SelectDifficulty)
}

/// Official `registerGroups`, then `findGroup`'s load, so no player has to stand near it first.
fn load_level_group(
    world: &mut World,
    uid: Uid,
    scene: Entity,
    row: &IrodoriMasterLevelRow,
) -> Option<Entity> {
    register_dynamic_group(world, uid, row.scene_id, row.group_id, 0).ok()?;
    find_or_load_group(world, scene, row.group_id)
}

fn raise_on_level_group(
    world: &mut World,
    gallery: Entity,
    group: Entity,
    kind: EventType,
) -> Option<()> {
    let held = world.get::<Gallery>(gallery)?;
    let master = world.get::<IrodoriMaster>(gallery)?;
    let evt = level_event(kind, held.id, held.owner, master);

    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
    Some(())
}

/// Official's difficulty and ready events; only the difficulty one carries the cutscene flag.
fn level_event(kind: EventType, id: GalleryId, owner: Uid, master: &IrodoriMaster) -> ScriptEvent {
    let is_cg_viewed = kind == EventType::SelectDifficulty && master.is_cg_viewed;
    ScriptEvent {
        param1: id.0.into(),
        param2: master.level_id.into(),
        param3: master.difficulty.into(),
        param4: i64::from(is_cg_viewed),
        uid: Some(owner),
        ..ScriptEvent::default()
    }
}

/// Official `onIrodoriMasterGalleryCgEnd`: the running gallery's clock starts and the duel loads.
fn master_cg_ended(world: &mut World, ctx: &HandlerCtx, notify: IrodoriMasterGalleryCgEndNotify) {
    let player = ctx.player;
    let (gallery_id, level_id) = (notify.gallery_id, notify.level_id);
    if !is_current_master(world, player, gallery_id, level_id) {
        return debug!("Irodori master cutscene of {gallery_id} level {level_id} is not running");
    }
    let Some(lent) = world.get::<LentMaster>(player).copied() else {
        return;
    };
    if find(world, lent.scene, GalleryId(gallery_id)) != Some(lent.gallery) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().irodori_master_levels.get(level_id);
    let group = row.and_then(|row| find_or_load_group(world, lent.scene, row.group_id));
    if let Some(group) = group
        && cg_end(world, lent.gallery)
    {
        raise_on_level_group(world, lent.gallery, group, EventType::IrodoriMasterReady);
    }
    mark_master_cg_viewed(world, player, level_id);
}

/// Official `onStop`: `recycleGalleryResource`, the settle notify, then the activity.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::IrodoriMaster(settle) = &event.result.detail else {
        return;
    };
    unregister_level_group(world, event.uid, settle.level_id);
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let lent = world.get::<LentMaster>(player).copied();
    if let Some(lent) = lent.filter(|lent| lent.gallery == event.gallery) {
        world.entity_mut(player).remove::<LentMaster>();
        if lent.arrived {
            recycle(world, player, lent);
        }
    }

    let notify = IrodoriMasterGallerySettleNotify {
        gallery_id: event.gallery_id.0,
        settle_info: Some(IrodoriMasterGallerySettleInfo {
            reason: GalleryStopReason(event.result.reason.code() as i32),
            difficult: settle.difficulty,
            finish_time: settle.finish_time_s,
            level_id: settle.level_id,
            is_finish: settle.is_finish,
            ..IrodoriMasterGallerySettleInfo::default()
        }),
        ..IrodoriMasterGallerySettleNotify::default()
    };
    send(world, Recipient::Player(event.uid), notify);

    let settled = MasterSettled {
        gallery_id: event.gallery_id.0,
        level_id: settle.level_id,
        difficulty: settle.difficulty,
        is_finish: settle.is_finish,
        finish_time_s: settle.finish_time_s,
        is_attempt: settle.reason.is_attempt(),
    };
    master_settled(world, player, &settled);
}

/// Official `recycleGalleryResource` forces the group out before it looks for the owner.
fn unregister_level_group(world: &mut World, uid: Uid, level_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().irodori_master_levels.get(level_id) else {
        return;
    };
    if world
        .resource::<DynamicGroups>()
        .holds(row.scene_id, row.group_id)
    {
        unregister_dynamic_group(world, uid, row.scene_id, row.group_id, Unload::Now);
    }
}

/// The rest of `recycleGalleryResource`: the team back, the trial gone.
fn recycle(world: &mut World, player: Entity, lent: LentMaster) {
    set_scene_team(world, player, &[]);
    if let Some((trial_id, _)) = lent.trial {
        trial::remove(world, player, trial_id, DelNotify::Send);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
    use open_shen_resources::{ActivityTables, Table};
    use open_shen_types::{GroupId, MainQuestId, PointId, QuestId, SceneId, UnixMillis, Vec3};
    use open_shen_world_group::group::{GroupIndex, GroupKey};
    use open_shen_world_group::load::GroupLoadConfig;
    use open_shen_world_group::scripts::{MemberLevels, SceneScripts, load_scene_scripts};
    use open_shen_world_group::vm::ScriptInputs;
    use open_shen_world_play::GalleryResult;
    use open_shen_world_play::gallery::irodori_master::{MasterSettle, MasterSettleReason};
    use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
    use open_shen_world_scene::scene::get_or_spawn_scene;

    use super::*;
    use crate::runtime::testing::{first_team, fixture_pack};

    const OWNER: Uid = Uid(1);
    const MAIN_SCENE: SceneId = SceneId(3);
    pub(in crate::seam) const LEVEL_GROUP: GroupId = GroupId(133_209_075);
    pub(in crate::seam) const LEVEL_POINT: u32 = 75_001;
    const LEVEL: u32 = 1;
    /// The minimal pack's only trial row.
    const TRIAL: TrialId = TrialId(1);

    const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

    const BLOCK_1: &str = "groups = { { id = 133209075, dynamic_load = true, \
                           pos = { x = 150, y = 0, z = 150 } } }";

    /// The level's point is the group's own, unknown to the scene's point table.
    const LEVEL_SCRIPT: &str = "
points = {
    { config_id = 75001, pos = { x = 151, y = 2, z = 152 }, rot = { x = 0, y = 90, z = 0 } },
}
init_config = { suite = 1 }
suites = { { rand_weight = 100 } }
";

    fn level_row() -> IrodoriMasterLevelRow {
        IrodoriMasterLevelRow {
            id: LEVEL,
            scene_id: MAIN_SCENE,
            group_id: LEVEL_GROUP,
            point_id: PointId(LEVEL_POINT),
            gallery_id: 17_001,
            trial_avatar_list: Vec::new(),
        }
    }

    fn scene_scripts(cache: &Arc<ScriptCache>) -> SceneScripts {
        let spec = |grid_width_m, range_m| VisionSpec {
            grid_width_m,
            range_m,
        };
        let vision = VisionTable::from_rows(&[
            (VisionLevel::Normal, spec(100, 250)),
            (VisionLevel::LittleRemote, spec(250, 500)),
            (VisionLevel::Remote, spec(500, 1000)),
            (VisionLevel::Super, spec(1000, 4000)),
            (VisionLevel::Nearby, spec(20, 40)),
            (VisionLevel::SuperNearby, spec(10, 20)),
        ])
        .unwrap();
        let sandbox = SandboxSpec {
            constants: open_shen_world_group::consts::SANDBOX_TABLES.to_vec(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();

        let levels = MemberLevels::default();
        let config = GroupLoadConfig::default();
        load_scene_scripts(&mut startup, &[MAIN_SCENE], &levels, &vision, &config)
    }

    /// The owner alone in its big world, its first team fielded, scene 3's level group scripted.
    pub(in crate::seam) fn world() -> (World, Entity) {
        let files = [
            ("Scene/3/scene3.lua", SCENE_3),
            ("Scene/3/scene3_block1.lua", BLOCK_1),
            ("Scene/3/scene3_group133209075.lua", LEVEL_SCRIPT),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ];
        let files = files
            .into_iter()
            .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()));
        let cache = ScriptCache::preload(files);
        let scripts = scene_scripts(&cache);
        let inputs = ScriptInputs {
            cache,
            limits: VmLimits::default(),
        };

        let mut pack = fixture_pack();
        pack.set_activity(ActivityTables {
            irodori_master_levels: Table::from_rows("levels", vec![level_row()]).unwrap(),
            ..ActivityTables::default()
        });
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_group::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: UnixMillis(0),
        };
        let mut world = registry
            .new_world(&init, &|world| {
                world.insert_resource(inputs.clone());
                world.insert_resource(scripts.clone());
                world.insert_resource(GroupLoadConfig::default());
            })
            .world;

        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        first_team(&mut world, player);
        (world, player)
    }

    #[test]
    fn only_the_world_owner_alone_with_no_quest_avatar_or_held_team_may_start() {
        let (mut world, player) = world();
        let formal = first_team_guid(&world, player);
        let set_state = |world: &mut World, owner: Uid, mode: WorldMode| {
            let mut state = world.resource_mut::<WorldState>();
            (state.owner, state.mode) = (owner, mode);
        };

        let alone = check_can_start(&world, player);
        set_state(&mut world, OWNER, WorldMode::Multi);
        let in_co_op = check_can_start(&world, player);
        set_state(&mut world, Uid(2), WorldMode::Single);
        let as_guest = check_can_start(&world, player);
        set_state(&mut world, OWNER, WorldMode::Single);

        let quest = TrialGrant::Quest {
            main: MainQuestId(1),
            quest: QuestId(101),
        };
        trial::grant(&mut world, player, TRIAL, quest, GrantMode::Force).unwrap();
        let quest_trial = check_can_start(&world, player);
        trial::remove(&mut world, player, TRIAL, DelNotify::Skip);
        lock::lock_guids(&mut world, player, &[formal]).unwrap();
        let quest_lock = check_can_start(&world, player);
        lock::unlock(&mut world, player);
        set_scene_team(&mut world, player, &[formal]);
        let team_lock = check_can_start(&world, player);

        assert_eq!(alone, Ok(()));
        assert_eq!(
            (in_co_op, as_guest),
            (Err(Retcode::FAIL), Err(Retcode::FAIL))
        );
        assert_eq!(quest_trial, Err(Retcode::IS_USING_TRIAL_AVATAR));
        assert_eq!(quest_lock, Err(Retcode::IS_IN_LOCK_AVATAR_QUEST));
        assert_eq!(team_lock, Err(Retcode::IS_IN_LOCK_AVATAR));
    }

    fn first_team_guid(world: &World, player: Entity) -> Guid {
        let lead = world.get::<ActiveTeam>(player).unwrap().avatars[0];
        world.get::<ObjectGuid>(lead).unwrap().0
    }

    #[test]
    fn the_jump_lands_on_the_level_groups_own_point() {
        let (mut world, _) = world();
        let dest = |world: &mut World, point_id| {
            group_point_dest(world, MAIN_SCENE, LEVEL_GROUP, PointId(point_id))
        };

        let known = dest(&mut world, LEVEL_POINT);
        let unknown = dest(&mut world, LEVEL_POINT + 1);

        let expected = TransferDest::Pos {
            scene_id: MAIN_SCENE,
            pos: Vec3::new(151.0, 2.0, 152.0),
            rot: Some(Vec3::new(0.0, 90.0, 0.0)),
        };
        assert_eq!(known, Some(expected));
        assert_eq!(unknown, None);
    }

    #[test]
    fn the_level_group_loads_on_arrival_with_no_player_near_it() {
        let (mut world, _) = world();
        let scene = get_or_spawn_scene(&mut world, MAIN_SCENE).unwrap();

        let group = load_level_group(&mut world, OWNER, scene, &level_row());

        let key = GroupKey {
            scene,
            group: LEVEL_GROUP,
        };
        assert!(group.is_some());
        assert_eq!(group, world.resource::<GroupIndex>().get(key));
    }

    #[test]
    fn a_settle_unregisters_the_level_group_of_an_owner_already_gone() {
        let (mut world, _) = world();
        let scene = get_or_spawn_scene(&mut world, MAIN_SCENE).unwrap();
        let gone = Uid(9);
        register_dynamic_group(&mut world, gone, MAIN_SCENE, LEVEL_GROUP, 0).unwrap();
        let settle = MasterSettle {
            level_id: LEVEL,
            difficulty: 1,
            is_finish: false,
            finish_time_s: 0,
            reason: MasterSettleReason::Fail,
        };
        let settled = GallerySettled {
            scene,
            gallery: world.spawn_empty().id(),
            gallery_id: GalleryId(17_001),
            uid: gone,
            result: GalleryResult {
                reason: StopReason::OwnerLeaveScene,
                success: false,
                score: 0,
                duration: Duration::ZERO,
                detail: SettleDetail::IrodoriMaster(settle),
            },
        };

        on_gallery_settled(&mut world, &settled);

        let groups = world.resource::<DynamicGroups>();
        assert!(!groups.holds(MAIN_SCENE, LEVEL_GROUP));
    }

    #[test]
    fn only_the_difficulty_event_carries_the_cutscene_flag() {
        let mut master = IrodoriMaster::default();
        master.level_id = LEVEL;
        master.difficulty = 2;
        master.is_cg_viewed = true;
        let id = GalleryId(17_001);

        let difficulty = level_event(EventType::SelectDifficulty, id, OWNER, &master);
        let ready = level_event(EventType::IrodoriMasterReady, id, OWNER, &master);

        let params = |evt: &ScriptEvent| (evt.param1, evt.param2, evt.param3, evt.param4, evt.uid);
        assert_eq!(params(&difficulty), (17_001, 1, 2, 1, Some(OWNER)));
        assert_eq!(params(&ready), (17_001, 1, 2, 0, Some(OWNER)));
    }
}
