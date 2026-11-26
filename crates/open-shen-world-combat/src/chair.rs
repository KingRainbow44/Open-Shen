//! Chairs, as official `FightHandler`: the co-op lock, then the sit-down and stand-up forwards.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    EvtAvatarLockChairReq, EvtAvatarLockChairRsp, EvtAvatarSitDownNotify, EvtAvatarStandUpNotify,
    Retcode,
};
use open_shen_types::UnixMillis;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

use crate::events::AvatarSatDown;
use crate::forward::on_to_whole_scene;

/// Official `startUnlockChairTimer`: a lock no sit-down follows frees the chair after this.
const UNLOCK_CHAIR_AFTER: Duration = Duration::from_secs(3);

/// Official `Avatar::sit_on_chair_id_`; no component is chair 0.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SitOnChair {
    chair_id: u64,
    /// Official `unlock_chair_timer_ptr_`, kept as its deadline: set by a lock, gone once seated.
    unlock_at: Option<UnixMillis>,
}

impl SitOnChair {
    fn locked(chair_id: u64, now: UnixMillis) -> Self {
        Self {
            chair_id,
            unlock_at: Some(now.saturating_add(UNLOCK_CHAIR_AFTER)),
        }
    }

    fn seated(chair_id: u64) -> Self {
        Self {
            chair_id,
            unlock_at: None,
        }
    }

    /// 0 once a lock's timer ran out, as official's timer resets the id.
    fn chair_at(self, now: UnixMillis) -> u64 {
        match self.unlock_at {
            Some(at) if now >= at => 0,
            _ => self.chair_id,
        }
    }
}

pub(crate) fn register(r: &mut Registrar) {
    r.on_request(on_lock_chair);
    r.on_notify(on_sit_down);
    r.on_notify(on_stand_up);
}

/// Official `onEvtAvatarLockChairReq`: the chair and position echoed, then the lock's verdict.
fn on_lock_chair(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EvtAvatarLockChairReq,
) -> EvtAvatarLockChairRsp {
    let avatar = current_avatar(world, ctx.player);
    let entity_id = avatar
        .and_then(|avatar| world.get::<InScene>(avatar))
        .map_or(0, |at| at.id.raw());
    let retcode = match avatar {
        Some(avatar) => lock_chair(world, ctx.player, avatar, req.chair_id),
        None => Retcode::FAIL,
    };
    EvtAvatarLockChairRsp {
        position: req.position,
        chair_id: req.chair_id,
        retcode: retcode.0,
        entity_id,
        ..EvtAvatarLockChairRsp::default()
    }
}

/// Outside co-op every lock succeeds and nothing is held; in co-op a chair has one sitter.
fn lock_chair(world: &mut World, player: Entity, avatar: Entity, chair_id: u64) -> Retcode {
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene) else {
        return Retcode::FAIL;
    };
    if !scene_in_mp(world) {
        return Retcode::SUCC;
    }

    let now = world.resource::<WallClock>().now();
    if chair_taken(world, scene, chair_id, now) {
        debug!("chair {chair_id} is taken in this scene, lock refused");
        return Retcode::FAIL;
    }

    world
        .entity_mut(avatar)
        .insert(SitOnChair::locked(chair_id, now));

    Retcode::SUCC
}

/// Official `Scene::isInMpMode`: the world's mode, always on in a home; dungeon teams not built.
fn scene_in_mp(world: &World) -> bool {
    let home = world
        .get_resource::<WorldOwner>()
        .is_some_and(|owner| owner.kind == WorldKind::Home);
    let multi = world
        .get_resource::<WorldState>()
        .is_some_and(|state| state.mode == WorldMode::Multi);
    home || multi
}

/// Official's `foreachPlayer`: the current avatar of anyone in the scene, the asker included.
fn chair_taken(world: &World, scene: Entity, chair_id: u64, now: UnixMillis) -> bool {
    let Some(mut presences) = world.try_query::<(Entity, &ScenePresence)>() else {
        return false;
    };
    presences
        .iter(world)
        .filter(|(_, at)| at.scene == scene)
        .filter_map(|(player, _)| current_avatar(world, player))
        .any(|avatar| chair_of(world, avatar, now) == chair_id)
}

fn chair_of(world: &World, avatar: Entity, now: UnixMillis) -> u64 {
    world
        .get::<SitOnChair>(avatar)
        .map_or(0, |sit| sit.chair_at(now))
}

/// Official `onEvtAvatarSitDownNotify`, which tells the watchers before the scene.
fn on_sit_down(world: &mut World, ctx: &HandlerCtx, msg: EvtAvatarSitDownNotify) {
    let Some(avatar) = current_in_scene(world, ctx.player) else {
        return;
    };
    world
        .entity_mut(avatar)
        .insert(SitOnChair::seated(msg.chair_id));
    if let Some(sat) = sat_down(world, ctx.player, &msg) {
        emit(world, sat);
    }
    on_to_whole_scene(world, ctx, msg);
}

fn sat_down(world: &World, player: Entity, msg: &EvtAvatarSitDownNotify) -> Option<AvatarSatDown> {
    let scene_id = world.get::<ScenePresence>(player)?.scene_id;
    let pos = msg.position.as_ref().map(from_vector).unwrap_or_default();
    Some(AvatarSatDown {
        player,
        scene_id,
        pos,
    })
}

/// Official `onEvtAvatarStandUpNotify`.
fn on_stand_up(world: &mut World, ctx: &HandlerCtx, msg: EvtAvatarStandUpNotify) {
    let Some(avatar) = current_in_scene(world, ctx.player) else {
        return;
    };
    world.entity_mut(avatar).remove::<SitOnChair>();
    on_to_whole_scene(world, ctx, msg);
}

/// Official drops a sit-down or stand-up from a player with no scene or no current avatar.
fn current_in_scene(world: &World, player: Entity) -> Option<Entity> {
    world.get::<ScenePresence>(player)?;
    current_avatar(world, player)
}

/// 039's `InfoHooks::avatar_left`: official `clearMotionState` from `Scene::entityDisappear`.
pub(crate) fn on_avatar_left(world: &mut World, avatar: Entity) {
    world.entity_mut(avatar).remove::<SitOnChair>();
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::Vector;
    use open_shen_types::{FightProp, Guid, SceneId, Uid, Vec3};
    use open_shen_world_scene::peer::{Peers, assign_peer};

    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::{GUEST, OWNER, START, Scene};

    const CHAIR: u64 = 159_989_820_782_846;

    struct Coop {
        scene: Scene,
        owner: HandlerCtx,
        guest: HandlerCtx,
        owner_avatar: Entity,
        guest_avatar: Entity,
    }

    fn ctx(uid: Uid, player: Entity) -> HandlerCtx {
        HandlerCtx {
            uid,
            player,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        }
    }

    fn world_in(scene: &mut Scene, mode: WorldMode) {
        let state = WorldState {
            owner: OWNER,
            mode,
            main_scene: None,
            root: scene.scene,
            owner_pause: ClockState::Running,
        };
        scene.world.insert_resource(state);
    }

    fn coop() -> Coop {
        let mut scene = Scene::new();
        let guest = scene.guest();
        let player = scene.player;
        world_in(&mut scene, WorldMode::Multi);
        scene.world.init_resource::<Peers>();
        assign_peer(&mut scene.world, player).unwrap();
        assign_peer(&mut scene.world, guest).unwrap();

        let props = || with_base(&[(FightProp::BaseHp, 100.0)]);
        let owner_avatar = scene.avatar(props());
        let guest_avatar = scene.avatar_with(Guid::new(GUEST, 7), props());
        scene.field(owner_avatar, 0);
        scene.field(guest_avatar, 0);

        Coop {
            owner: ctx(OWNER, player),
            guest: ctx(GUEST, guest),
            scene,
            owner_avatar,
            guest_avatar,
        }
    }

    fn by_amber() -> Vector {
        Vector {
            x: 2242.0,
            y: 216.0,
            z: -895.0,
            ..Vector::default()
        }
    }

    fn lock(scene: &mut Scene, ctx: &HandlerCtx, chair_id: u64) -> EvtAvatarLockChairRsp {
        let req = EvtAvatarLockChairReq {
            position: Some(by_amber()),
            chair_id,
            ..EvtAvatarLockChairReq::default()
        };
        on_lock_chair(&mut scene.world, ctx, req)
    }

    fn sit(scene: &mut Scene, ctx: &HandlerCtx, chair_id: u64) {
        let notify = EvtAvatarSitDownNotify {
            chair_id,
            ..EvtAvatarSitDownNotify::default()
        };
        on_sit_down(&mut scene.world, ctx, notify);
    }

    fn stand(scene: &mut Scene, ctx: &HandlerCtx, chair_id: u64) {
        let notify = EvtAvatarStandUpNotify {
            chair_id,
            ..EvtAvatarStandUpNotify::default()
        };
        on_stand_up(&mut scene.world, ctx, notify);
    }

    fn later(scene: &mut Scene, by: Duration) {
        let now = scene.world.resource::<WallClock>().now();
        scene
            .world
            .resource_mut::<WallClock>()
            .set(now.saturating_add(by));
    }

    #[test]
    fn a_lock_frees_its_chair_three_seconds_on_unless_seated() {
        let locked = SitOnChair::locked(CHAIR, START);
        let seated = SitOnChair::seated(CHAIR);
        let just_before = START.saturating_add(Duration::from_millis(2_999));
        let at_timer = START.saturating_add(UNLOCK_CHAIR_AFTER);

        assert_eq!(locked.chair_at(just_before), CHAIR);
        assert_eq!(locked.chair_at(at_timer), 0);
        assert_eq!(seated.chair_at(at_timer), CHAIR);
    }

    #[test]
    fn a_solo_lock_echoes_the_chair_and_holds_nothing() {
        let mut scene = Scene::new();
        world_in(&mut scene, WorldMode::Single);
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        scene.field(avatar, 0);
        let owner = ctx(OWNER, scene.player);

        let first = lock(&mut scene, &owner, CHAIR);
        let again = lock(&mut scene, &owner, CHAIR);

        assert_eq!(first.retcode, Retcode::SUCC.0);
        assert_eq!(first.chair_id, CHAIR);
        assert_eq!(first.position, Some(by_amber()));
        assert_eq!(first.entity_id, scene.entity_id(avatar));
        assert_eq!(again.retcode, Retcode::SUCC.0);
        assert!(scene.world.get::<SitOnChair>(avatar).is_none());
    }

    #[test]
    fn a_lock_without_a_current_avatar_fails() {
        let mut scene = Scene::new();
        world_in(&mut scene, WorldMode::Single);
        let owner = ctx(OWNER, scene.player);

        let rsp = lock(&mut scene, &owner, CHAIR);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.entity_id, 0);
        assert_eq!(rsp.chair_id, CHAIR);
    }

    #[test]
    fn in_coop_a_locked_chair_refuses_everyone_until_its_timer_runs_out() {
        let Coop {
            mut scene,
            owner,
            guest,
            owner_avatar,
            ..
        } = coop();

        assert_eq!(lock(&mut scene, &owner, CHAIR).retcode, Retcode::SUCC.0);
        let held = scene.world.get::<SitOnChair>(owner_avatar).copied();
        assert_eq!(held, Some(SitOnChair::locked(CHAIR, START)));
        assert_eq!(lock(&mut scene, &guest, CHAIR).retcode, Retcode::FAIL.0);
        assert_eq!(lock(&mut scene, &owner, CHAIR).retcode, Retcode::FAIL.0);
        assert_eq!(lock(&mut scene, &guest, CHAIR + 1).retcode, Retcode::SUCC.0);

        later(&mut scene, UNLOCK_CHAIR_AFTER);
        assert_eq!(lock(&mut scene, &guest, CHAIR).retcode, Retcode::SUCC.0);
    }

    #[test]
    fn a_sit_down_holds_the_chair_until_the_stand_up() {
        let Coop {
            mut scene,
            owner,
            guest,
            guest_avatar,
            ..
        } = coop();

        sit(&mut scene, &guest, CHAIR);
        later(&mut scene, Duration::from_secs(60));
        assert_eq!(lock(&mut scene, &owner, CHAIR).retcode, Retcode::FAIL.0);

        stand(&mut scene, &guest, CHAIR);
        assert!(scene.world.get::<SitOnChair>(guest_avatar).is_none());
        assert_eq!(lock(&mut scene, &owner, CHAIR).retcode, Retcode::SUCC.0);
    }

    #[test]
    fn a_sit_down_and_a_stand_up_reach_the_whole_scene() {
        let Coop {
            mut scene, guest, ..
        } = coop();

        sit(&mut scene, &guest, CHAIR);
        stand(&mut scene, &guest, CHAIR);

        let everyone = Recipient::Players(vec![OWNER, GUEST]);
        let sat = scene.sent::<EvtAvatarSitDownNotify>();
        assert_eq!(sat.len(), 1);
        assert_eq!(sat[0].0, everyone);
        let stood = scene.sent::<EvtAvatarStandUpNotify>();
        assert_eq!(stood.len(), 1);
        assert_eq!(stood[0].0, everyone);
    }

    #[test]
    fn a_sit_down_tells_who_sat_where_in_which_scene() {
        let Coop {
            mut scene, guest, ..
        } = coop();
        let notify = EvtAvatarSitDownNotify {
            chair_id: CHAIR,
            position: Some(by_amber()),
            ..EvtAvatarSitDownNotify::default()
        };

        on_sit_down(&mut scene.world, &guest, notify);

        let sat = AvatarSatDown {
            player: guest.player,
            scene_id: SceneId(3),
            pos: Vec3::new(2242.0, 216.0, -895.0),
        };
        assert_eq!(scene.events::<AvatarSatDown>(), [sat]);
    }

    #[test]
    fn a_sit_down_without_a_current_avatar_is_dropped() {
        let mut scene = Scene::new();
        world_in(&mut scene, WorldMode::Single);
        let owner = ctx(OWNER, scene.player);

        sit(&mut scene, &owner, CHAIR);

        assert!(scene.sent::<EvtAvatarSitDownNotify>().is_empty());
        assert!(scene.events::<AvatarSatDown>().is_empty());
    }

    #[test]
    fn an_avatar_leaving_the_scene_frees_its_chair() {
        let Coop {
            mut scene,
            owner,
            guest,
            guest_avatar,
            ..
        } = coop();

        sit(&mut scene, &guest, CHAIR);
        on_avatar_left(&mut scene.world, guest_avatar);
        assert_eq!(lock(&mut scene, &owner, CHAIR).retcode, Retcode::SUCC.0);
    }
}
