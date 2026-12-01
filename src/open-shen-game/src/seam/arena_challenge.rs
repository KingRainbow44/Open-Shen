//! With world-play and feature-activity, the 7.2 arena level check and enter requests.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::arena_challenge::{
    ArenaChallengeKey, ArenaLevel, ends_opening_level, is_arena, level_gallery, opening_arena,
};
use open_shen_feature_activity::{ActivityScheduleId, ActivitySettled};
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    CheckArenaChallengeLevelReq, CheckArenaChallengeLevelRsp, EnterArenaChallengeLevelReq,
    EnterArenaChallengeLevelRsp, StartArenaChallengeLevelReq, StartArenaChallengeLevelRsp,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{ConfigId, EntityId, Retcode, Uid, Vec3};
use open_shen_world_group::challenge::ChallengeFinished;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{FromGroup, MemberKind};
use open_shen_world_play::gallery::{raise_on_control_group, start_for, stop};
use open_shen_world_play::{Gallery, GalleryId, StopReason};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{EntityIndex, InScene};
use open_shen_world_scene::scene::{players_in_scene, scene_entity};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

/// The 7.2 preview centres sit up to a tenth of a metre off their selector gadget.
const PREVIEW_CENTER_RADIUS_M: f32 = 1.0;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(check_arena_challenge_level);
    r.on_request(enter_arena_challenge_level);
    r.on_request(start_arena_challenge_level);
    r.on_event(challenge_finished);
    r.on_event(activity_settled);
    r.on_player(PlayerPhase::Login, login);
}

/// Official `current_gallery_wtr_`: the arena gallery the player last started.
#[derive(Component, Clone, Copy, Debug)]
struct ArenaGallery(Entity);

/// What the checks found: the schedule, the main world scene, the level's gallery, its listener.
#[derive(Clone, Copy, Debug)]
struct ArenaStart {
    schedule: ActivityScheduleId,
    scene: Entity,
    gallery_id: GalleryId,
    listener: DifficultyListener,
}

/// Stands in for the entity 3.4's request carried, which neither 7.2 request has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ArenaGadget {
    id: EntityId,
    config: ConfigId,
    group: Entity,
}

/// The group that hears a level's `EVENT_SELECT_DIFFICULTY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DifficultyListener {
    ControlGroup,
    SelectorGroup,
}

/// The readiness check the 7.2 arena page sends before its loading screen.
fn check_arena_challenge_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CheckArenaChallengeLevelReq,
) -> CheckArenaChallengeLevelRsp {
    let level = ArenaLevel {
        arena_challenge_id: req.arena_challenge_id,
        arena_challenge_level: req.arena_challenge_level,
    };
    let data = world.resource::<GameData>().0.clone();
    let checked = check_start(world, ctx, level)
        .and_then(|start| preview_center(&data, start.schedule))
        .map(drop);

    CheckArenaChallengeLevelRsp {
        retcode: retcode_of(ctx, checked),
        arena_challenge_id: req.arena_challenge_id,
        arena_challenge_level: req.arena_challenge_level,
        ..CheckArenaChallengeLevelRsp::default()
    }
}

/// Official `onStartArenaChallengeLevelReq`, sent once the readiness check passed.
fn enter_arena_challenge_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterArenaChallengeLevelReq,
) -> EnterArenaChallengeLevelRsp {
    let level = ArenaLevel {
        arena_challenge_id: req.arena_challenge_id,
        arena_challenge_level: req.arena_challenge_level,
    };
    let entered = check_start(world, ctx, level).and_then(|start| {
        let data = world.resource::<GameData>().0.clone();
        let center = preview_center(&data, start.schedule)?;
        let gadget = arena_gadget(world, start.scene, center);
        let gadget = gadget.ok_or(Retcode::ENTITY_NOT_EXIST)?;
        enter(world, ctx, level, start, gadget)
    });

    EnterArenaChallengeLevelRsp {
        retcode: retcode_of(ctx, entered),
        arena_challenge_id: req.arena_challenge_id,
        arena_challenge_level: req.arena_challenge_level,
        ..EnterArenaChallengeLevelRsp::default()
    }
}

/// Official 3.4 `onStartArenaChallengeLevelReq`: the selector gadget comes with the request.
fn start_arena_challenge_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: StartArenaChallengeLevelReq,
) -> StartArenaChallengeLevelRsp {
    let level = ArenaLevel {
        arena_challenge_id: req.arena_challenge_id,
        arena_challenge_level: req.arena_challenge_level,
    };
    let opening = opening_arena(world, ctx.player).is_ok();
    let started = check_start(world, ctx, level).and_then(|start| {
        let gadget = gadget_by_id(world, start.scene, EntityId::from_raw(req.gadget_entity_id));
        let gadget = gadget.ok_or(Retcode::ENTITY_NOT_EXIST)?;
        enter(world, ctx, level, start, gadget)
    });
    if !opening {
        return StartArenaChallengeLevelRsp {
            retcode: retcode_of(ctx, started),
            ..StartArenaChallengeLevelRsp::default()
        };
    }

    StartArenaChallengeLevelRsp {
        retcode: retcode_of(ctx, started),
        arena_challenge_id: req.arena_challenge_id,
        arena_challenge_level: req.arena_challenge_level,
        gadget_entity_id: req.gadget_entity_id,
        ..StartArenaChallengeLevelRsp::default()
    }
}

fn retcode_of(ctx: &HandlerCtx, result: Result<(), Retcode>) -> i32 {
    match result {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => {
            debug!("{} cannot start the arena level: {retcode:?}", ctx.uid);
            retcode.0
        }
    }
}

/// Official `startArenaChallengeLevel`'s checks before the gadget, in its order.
fn check_start(world: &World, ctx: &HandlerCtx, level: ArenaLevel) -> Result<ArenaStart, Retcode> {
    let opening = opening_arena(world, ctx.player)?;
    let (_, schedule) = opening;
    let state = world.resource::<WorldState>();
    in_own_single_world(*world.resource::<WorldOwner>(), state.mode, ctx.uid)?;

    let gallery_id = GalleryId(level_gallery(world, ctx.player, opening, level)?);
    let listener = difficulty_listener(&world.resource::<GameData>().0, gallery_id)?;
    let scene = state.main_scene.and_then(|id| scene_entity(world, id));
    let scene = scene.ok_or(Retcode::FAIL)?;
    let held = world.get::<ArenaGallery>(ctx.player);
    if held.is_some_and(|held| world.get::<Gallery>(held.0).is_some()) {
        return Err(Retcode::ARENA_ACTIVITY_ALREADY_STARTED);
    }

    Ok(ArenaStart {
        schedule,
        scene,
        gallery_id,
        listener,
    })
}

/// Not official: 3.4 raises on the control group, which gallery 5001 lacks; its selector listens.
fn difficulty_listener(
    data: &ResourcePack,
    gallery_id: GalleryId,
) -> Result<DifficultyListener, Retcode> {
    let row = data.dungeon().galleries.get(gallery_id.0);
    let row = row.ok_or(Retcode::FAIL)?;
    if row.control_group_id.0 != 0 {
        return Ok(DifficultyListener::ControlGroup);
    }

    debug!("arena gallery {gallery_id:?} has no control group, so its selector's group hears it");
    Ok(DifficultyListener::SelectorGroup)
}

/// The 7.2 selector's spot; without one the check refuses as the gadget lookup would.
fn preview_center(data: &ResourcePack, schedule: ActivityScheduleId) -> Result<Vec3, Retcode> {
    let preview = data.activity().arena_challenge_previews.get(schedule.0);
    preview
        .and_then(|preview| preview.center())
        .ok_or(Retcode::ENTITY_NOT_EXIST)
}

/// Official `isInMyPlayerWorld`, false in a home world, then `isInMpMode`.
pub(super) fn in_own_single_world(
    owner: WorldOwner,
    mode: WorldMode,
    uid: Uid,
) -> Result<(), Retcode> {
    if owner.uid != uid || owner.kind == WorldKind::Home {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    if mode == WorldMode::Multi {
        return Err(Retcode::MP_IN_MP_MODE);
    }

    Ok(())
}

/// The rest of official `startArenaChallengeLevel` once the gadget is found: gallery, event.
fn enter(
    world: &mut World,
    ctx: &HandlerCtx,
    level: ArenaLevel,
    start: ArenaStart,
    gadget: ArenaGadget,
) -> Result<(), Retcode> {
    let players = players_in_scene(world, start.scene);
    let gallery = start_for(world, start.scene, start.gallery_id, players).map_err(|error| {
        debug!("arena gallery {:?} not started: {error}", start.gallery_id);
        Retcode::FAIL
    })?;
    world.entity_mut(ctx.player).insert(ArenaGallery(gallery));

    let evt = ScriptEvent {
        source_eid: Some(gadget.id),
        param1: gadget.config.0.into(),
        param2: level.arena_challenge_level.into(),
        param3: level.arena_challenge_id.into(),
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };
    match start.listener {
        DifficultyListener::ControlGroup => {
            raise_on_control_group(world, gallery, EventType::SelectDifficulty, evt);
        }
        DifficultyListener::SelectorGroup => {
            let target = GroupTarget::Group(gadget.group);
            raise(
                world,
                GroupEvent::new(EventType::SelectDifficulty, target, evt),
            );
        }
    }

    Ok(())
}

/// Official `onChallengeFinishEvent`, success or fail, for a level of the opening arena.
fn challenge_finished(world: &mut World, event: &ChallengeFinished) {
    let key = ArenaChallengeKey {
        scene_id: event.scene_id,
        group_id: event.group_id,
        index: event.index.0,
    };
    for uid in &event.uids {
        let Some(player) = world.resource::<PlayerIndex>().get(*uid) else {
            continue;
        };
        if ends_opening_level(world, player, key) {
            drop_arena_gallery(world, player);
        }
    }
}

/// Official `ArenaChallengeActivity::onSettle`.
fn activity_settled(world: &mut World, event: &ActivitySettled) {
    if !is_arena(world, event.activity_id) {
        return;
    }
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        drop_arena_gallery(world, player);
    }
}

/// Official `ArenaChallengeActivity::onLogin` of an opening arena.
fn login(world: &mut World, player: Entity) {
    if opening_arena(world, player).is_ok() {
        drop_arena_gallery(world, player);
    }
}

/// Official `tryDestroyGalleryOnChallengeFinishOrLogin`; the arena Lua never stops its gallery.
fn drop_arena_gallery(world: &mut World, player: Entity) {
    if let Some(ArenaGallery(gallery)) = world.entity_mut(player).take::<ArenaGallery>() {
        stop(world, gallery, StopReason::None, false);
    }
}

/// The group gadget at the schedule's preview centre, the 3.4 client's arena selector.
fn arena_gadget(world: &mut World, scene: Entity, center: Vec3) -> Option<ArenaGadget> {
    let mut gadgets = world.query::<(&InScene, &FromGroup, &Transform)>();
    let candidates = gadgets
        .iter(world)
        .filter(|(in_scene, from, _)| in_scene.scene == scene && from.kind == MemberKind::Gadget)
        .map(|(in_scene, from, transform)| {
            let gadget = ArenaGadget {
                id: in_scene.id,
                config: from.config_id,
                group: from.group,
            };
            (transform.pos, gadget)
        });

    nearest_within(center, candidates)
}

/// Official `findEntity<Gadget>`: a group gadget of the scene by its entity id.
fn gadget_by_id(world: &World, scene: Entity, id: EntityId) -> Option<ArenaGadget> {
    let entity = world.resource::<EntityIndex>().get(scene, id)?;
    let from = world.get::<FromGroup>(entity)?;
    let gadget = ArenaGadget {
        id,
        config: from.config_id,
        group: from.group,
    };

    (from.kind == MemberKind::Gadget).then_some(gadget)
}

/// The candidate closest to `center`, when one stands within `PREVIEW_CENTER_RADIUS_M` of it.
fn nearest_within<T>(center: Vec3, candidates: impl IntoIterator<Item = (Vec3, T)>) -> Option<T> {
    let mut best: Option<(f32, T)> = None;
    for (pos, candidate) in candidates {
        let distance = pos.distance(center);
        let closer = best.as_ref().is_none_or(|(closest, _)| distance < *closest);
        if distance <= PREVIEW_CENTER_RADIUS_M && closer {
            best = Some((distance, candidate));
        }
    }

    best.map(|(_, candidate)| candidate)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        ActivityTables, ArenaChallengePreviewRow, DungeonTables, GalleryRow, Table,
    };
    use open_shen_types::GroupId;

    use super::*;

    #[test]
    fn only_the_requesters_own_big_world_out_of_co_op_starts_a_level() {
        let owner = |uid, kind| WorldOwner {
            uid: Uid(uid),
            kind,
        };
        let start = |owned, mode| in_own_single_world(owned, mode, Uid(1));

        assert_eq!(start(owner(1, WorldKind::Big), WorldMode::Single), Ok(()));
        let not_own = Err(Retcode::NOT_IN_SELF_SCENE);
        assert_eq!(start(owner(1, WorldKind::Home), WorldMode::Single), not_own);
        assert_eq!(start(owner(2, WorldKind::Big), WorldMode::Single), not_own);
        let co_op = start(owner(1, WorldKind::Big), WorldMode::Multi);
        assert_eq!(co_op, Err(Retcode::MP_IN_MP_MODE));
    }

    #[test]
    fn a_schedule_without_a_preview_center_refuses_as_a_missing_gadget() {
        let preview = |schedule_id, center_pos_list| ArenaChallengePreviewRow {
            schedule_id,
            center_pos_list,
        };
        let previews = vec![
            preview(1, vec![-2188.0, 200.4, -3479.0]),
            preview(2, Vec::new()),
        ];
        let mut data = ResourcePack::for_tests("7.2.0");
        data.set_activity(ActivityTables {
            arena_challenge_previews: Table::from_rows("previews", previews).unwrap(),
            ..ActivityTables::default()
        });
        let center_of = |schedule| preview_center(&data, ActivityScheduleId(schedule));

        assert_eq!(center_of(1), Ok(Vec3::new(-2188.0, 200.4, -3479.0)));
        assert_eq!(center_of(2), Err(Retcode::ENTITY_NOT_EXIST));
        assert_eq!(center_of(3), Err(Retcode::ENTITY_NOT_EXIST));
    }

    #[test]
    fn a_gallery_without_a_control_group_is_heard_by_its_selectors_group() {
        let gallery = |id, control_group_id| GalleryRow {
            id,
            control_group_id,
            ..GalleryRow::default()
        };
        let galleries = vec![
            gallery(5001, GroupId(0)),
            gallery(5006, GroupId(133_209_014)),
        ];
        let mut data = ResourcePack::for_tests("7.2.0");
        data.set_dungeon(DungeonTables {
            galleries: Table::from_rows("galleries", galleries).unwrap(),
            ..DungeonTables::default()
        });

        let listener = |gallery| difficulty_listener(&data, GalleryId(gallery));

        assert_eq!(listener(5006), Ok(DifficultyListener::ControlGroup));
        assert_eq!(listener(5001), Ok(DifficultyListener::SelectorGroup));
    }

    #[test]
    fn a_gallery_without_a_row_refuses_the_level() {
        let mut data = ResourcePack::for_tests("7.2.0");
        data.set_dungeon(DungeonTables::default());

        let listener = difficulty_listener(&data, GalleryId(5002));

        assert_eq!(listener, Err(Retcode::FAIL));
    }

    #[test]
    fn dropping_the_arena_gallery_lets_go_of_one_already_gone() {
        let mut world = World::new();
        let gone = world.spawn_empty().id();
        let player = world.spawn(ArenaGallery(gone)).id();

        drop_arena_gallery(&mut world, player);
        drop_arena_gallery(&mut world, player);

        assert!(world.get::<ArenaGallery>(player).is_none());
    }

    #[test]
    fn the_arena_gadget_is_the_closest_one_within_a_metre_of_the_preview_center() {
        let center = Vec3::new(-2188.0, 200.4, -3479.0);
        let selector = Vec3::new(-2187.972, 200.425, -3479.096);
        let near = Vec3::new(-2187.5, 200.4, -3479.0);
        let far = Vec3::new(-2184.93, 198.658, -3493.47);

        let picked = nearest_within(center, [(far, 14040), (near, 1), (selector, 29001)]);
        assert_eq!(picked, Some(29001));
        assert_eq!(nearest_within(center, [(far, 14040)]), None);
    }
}
