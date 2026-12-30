use open_shen_ecs::prelude::*;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneDoneRsp, EnterScenePeerNotify, EnterSceneReadyReq,
    EnterSceneReadyRsp, GuestPostEnterSceneNotify, PostEnterSceneReq, PostEnterSceneRsp,
    SceneInitFinishReq, SceneInitFinishRsp, VisionType,
};
use open_shen_types::Retcode;
use tracing::debug;

use crate::aoi::{activate_view, reset_view};
use crate::enter::ScenePresence;
use crate::enter::handshake::burst::scene_init_burst;
use crate::enter::handshake::state::{Advanced, EnterError, EnterState, EnterStep, advance};
use crate::enter::membership::{join_scene, leave_scene, place_entering};
use crate::enter::transfer::{Entering, LastEnterToken, SameScene, release_queued_transfer};
use crate::entity::{Transform, VisionContext, hide_avatar};
use crate::events::{EnteredScene, SceneEnterDone, SceneInitFinished, TransferFinished};
use crate::info::{mark_resonances_shown, run_team_changed, run_team_updated};
use crate::movement::location::{scene_locations, world_locations};
use crate::peer::{host_peer, peer_of};
use crate::scene::cutscene;
use crate::team::{current_avatar, sync_player_team};
use crate::weather::weather_notify;
use crate::world::WorldState;

/// Runs one enter step's check.
///
/// An error answers with the server's token and changes nothing.
fn step(
    world: &World,
    ctx: &HandlerCtx,
    step: EnterStep,
    got: u32,
) -> Result<(Entering, Advanced), (Retcode, u32)> {
    let Some(entering) = world.get::<Entering>(ctx.player).copied() else {
        let token = world
            .get::<LastEnterToken>(ctx.player)
            .map_or(0, |last| last.0.0);
        debug!("{:?} from {} with no transfer running", step, ctx.uid);
        return Err((EnterError::NotEntering.retcode(), token));
    };

    match advance(entering.state, entering.token, step, got) {
        Ok(advanced) => Ok((entering, advanced)),
        Err(error) => {
            debug!("{:?} from {} refused: {error}", step, ctx.uid);
            Err((error.retcode(), entering.token.0))
        }
    }
}

fn set_state(world: &mut World, player: Entity, state: EnterState) {
    if let Some(mut entering) = world.get_mut::<Entering>(player) {
        entering.state = state;
    }
}

pub(crate) fn on_enter_scene_ready(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterSceneReadyReq,
) -> EnterSceneReadyRsp {
    let rsp = |retcode: Retcode, token: u32| EnterSceneReadyRsp {
        retcode: retcode.0,
        enter_scene_token: token,
        ..EnterSceneReadyRsp::default()
    };

    let entering = match step(world, ctx, EnterStep::Ready, req.enter_scene_token) {
        Ok((entering, _)) => entering,
        Err((retcode, token)) => return rsp(retcode, token),
    };

    if world.get::<ScenePresence>(ctx.player).is_some() {
        match entering.origin.same_scene() {
            SameScene::Yes => {
                if let Some(avatar) = current_avatar(world, ctx.player) {
                    let miss = VisionContext { kind: VisionType::MISS, param: 0 };
                    hide_avatar(world, avatar, miss);
                }
                reset_view(world, ctx.player);
            }
            SameScene::No => leave_scene(world, ctx.player, entering.vision),
        }
    }

    set_state(world, ctx.player, EnterState::Ready);
    let notify = EnterScenePeerNotify {
        dest_scene_id: entering.dest.scene_id.0,
        enter_scene_token: entering.token.0,
        peer_id: peer_of(world, ctx.uid).map_or(0, |peer| peer.0),
        host_peer_id: host_peer(world).map_or(0, |peer| peer.0),
        ..EnterScenePeerNotify::default()
    };

    send(world, Recipient::Player(ctx.uid), notify);

    rsp(Retcode::SUCC, entering.token.0)
}

pub(crate) fn on_scene_init_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneInitFinishReq,
) -> SceneInitFinishRsp {
    let rsp = |retcode: Retcode, token: u32| SceneInitFinishRsp {
        retcode: retcode.0,
        enter_scene_token: token,
        ..SceneInitFinishRsp::default()
    };

    let entering = match step(world, ctx, EnterStep::InitFinish, req.enter_scene_token) {
        Ok((entering, _)) => entering,
        Err((retcode, token)) => return rsp(retcode, token),
    };

    let scene = match join_scene(world, ctx.player) {
        Ok(scene) => scene,
        Err(error) => {
            debug!(
                "{} could not join {}: {error}",
                ctx.uid, entering.dest.scene_id
            );
            return rsp(error.retcode(), entering.token.0);
        }
    };

    set_state(world, ctx.player, EnterState::Initialized);
    run_team_changed(world);
    let burst = scene_init_burst(world, ctx.player, entering.origin.same_scene());
    let updates_team = burst
        .iter()
        .any(|(_, packet)| matches!(packet, Packet::SceneTeamUpdateNotify(_)));
    if updates_team {
        mark_resonances_shown(world);
    }

    for (to, packet) in burst {
        world.resource_mut::<Outbox>().send_packet(to, packet);
    }

    run_team_updated(world);
    cutscene::player_entered(world, scene, ctx.uid);
    let scene_id = entering.dest.scene_id;
    emit(world, SceneInitFinished { uid: ctx.uid, scene_id });

    rsp(Retcode::SUCC, entering.token.0)
}

pub(crate) fn on_enter_scene_done(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterSceneDoneReq,
) -> EnterSceneDoneRsp {
    let rsp = |retcode: Retcode, token: u32| EnterSceneDoneRsp {
        retcode: retcode.0,
        enter_scene_token: token,
        ..EnterSceneDoneRsp::default()
    };

    let entering = match step(world, ctx, EnterStep::Done, req.enter_scene_token) {
        Ok((entering, _)) => entering,
        Err((retcode, token)) => return rsp(retcode, token),
    };

    let avatar = current_avatar(world, ctx.player);
    if let Some(avatar) = avatar {
        place_at_dest(world, ctx.player, avatar, &entering);
    }

    activate_view(
        world,
        ctx.player,
        avatar.map(|avatar| (avatar, entering.vision)),
    );
    set_state(world, ctx.player, EnterState::Done);

    let weather = weather_notify(world, ctx.player);
    send(world, Recipient::Player(ctx.uid), weather);

    if world.resource::<PlayerIndex>().len() > 1 {
        let locations = world_locations(world);
        send(world, Recipient::Player(ctx.uid), locations);

        if let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() {
            let locations = scene_locations(world, presence.scene);
            send(world, Recipient::Player(ctx.uid), locations);
        }
    }

    let scene_id = entering.dest.scene_id;
    emit(world, SceneEnterDone { uid: ctx.uid, scene_id });

    rsp(Retcode::SUCC, entering.token.0)
}

/// A client move read since init finish predates the goto.
fn place_at_dest(world: &mut World, player: Entity, avatar: Entity, entering: &Entering) {
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };

    let dest = &entering.dest;
    let transform = Transform { pos: dest.pos, rot: dest.rot };
    world.entity_mut(avatar).insert(transform);
    place_entering(world, player, scene, entering);
}

pub(crate) fn on_post_enter_scene(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PostEnterSceneReq,
) -> PostEnterSceneRsp {
    let rsp = |retcode: Retcode, token: u32| PostEnterSceneRsp {
        retcode: retcode.0,
        enter_scene_token: token,
        ..PostEnterSceneRsp::default()
    };

    let entering = match step(world, ctx, EnterStep::Post, req.enter_scene_token) {
        Ok((entering, _)) => entering,
        Err((retcode, token)) => return rsp(retcode, token),
    };

    world.entity_mut(ctx.player).remove::<Entering>();
    release_queued_transfer(world, ctx.player);

    // `sync_scene_team` skipped team changes while the entry ran.
    sync_player_team(world, ctx.player);

    let dest = entering.dest;
    let owner_uid = world.resource::<WorldState>().owner;

    if entering.origin.same_scene() == SameScene::No {
        let entered = EnteredScene {
            uid: ctx.uid,
            scene_id: dest.scene_id,
            kind: dest.kind,
            owner_uid,
            enter_type: entering.enter_type,
        };
        emit(world, entered);
    }

    let finished = TransferFinished {
        uid: ctx.uid,
        scene_id: dest.scene_id,
        reason: entering.reason,
    };

    emit(world, finished);
    if ctx.uid != owner_uid {
        let notify = GuestPostEnterSceneNotify {
            scene_id: dest.scene_id.0,
            uid: ctx.uid.0,
            ..GuestPostEnterSceneNotify::default()
        };
        send(world, Recipient::Player(owner_uid), notify);
    }

    rsp(Retcode::SUCC, entering.token.0)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        DelTeamEntityNotify, EnterType, MotionState, PlayerEnterSceneInfoNotify,
        PlayerEnterSceneNotify, SceneAreaWeatherNotify, SceneEntityAppearNotify,
        SceneEntityDisappearNotify, SceneTeamUpdateNotify,
    };
    use open_shen_types::{EntityCategory, SceneId, Uid, Vec3};

    use super::*;
    use crate::aoi::{PlayerView, Visibility};
    use crate::config::WorldSceneConfig;
    use crate::enter::{
        ConsoleTeleport, LoginEnter, LoginEnterKind, TransferDest, TransferReason, TransferStart,
        begin_transfer, begin_transfer_anew,
    };
    use crate::entity::Transform;
    use crate::events::LeftScene;
    use crate::ids::InScene;
    use crate::info::InfoHooks;
    use crate::movement::location::PlayerLocation;
    use crate::team::entities::team_entity;
    use crate::team::{OnField, on_field};
    use crate::testing;

    fn here(pos: Vec3) -> TransferDest {
        TransferDest::Pos { scene_id: SceneId(3), pos, rot: None }
    }

    #[test]
    fn a_login_shows_the_own_avatar_then_the_rest_on_done() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        assert!(harness.sent::<SceneEntityAppearNotify>().is_empty());

        harness.done_and_post(harness.owner);

        let shown = harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(shown.len(), 1);
        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        assert_eq!(shown[0].1.entity_list[0].entity_id, id);
        assert_eq!(shown[0].1.appear_type, VisionType::MEET);
        assert!(harness.world.get::<Entering>(owner).is_none());
        assert_eq!(harness.events::<EnteredScene>().len(), 1);
    }

    #[test]
    fn a_same_scene_transfer_emits_neither_left_nor_entered_scene() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.transfer(
            owner,
            here(Vec3::new(50.0, 0.0, 50.0)),
            TransferReason::TransPoint,
        );

        assert!(harness.events::<LeftScene>().is_empty());
        assert_eq!(harness.events::<EnteredScene>().len(), 1);
    }

    #[test]
    fn a_transfer_anew_into_its_own_scene_arrives_with_new_entities_as_from_outside() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };
        harness.transfer(owner, dungeon.clone(), TransferReason::DungeonEnter);
        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let team = team_entity(&harness.world, harness.owner, scene).unwrap();
        let team_id = harness.world.get::<InScene>(team).unwrap().id.raw();
        harness.clear_sent();

        begin_transfer_anew(
            &mut harness.world,
            owner,
            dungeon,
            TransferReason::DungeonEnter,
        )
        .unwrap();
        harness.ready_and_init(harness.owner);

        let presence = harness.world.get::<ScenePresence>(owner).unwrap();
        assert_eq!(presence.scene, scene);
        assert!(harness.world.get_entity(team).is_err());
        let (_, notify) = harness.sent::<PlayerEnterSceneNotify>().remove(0);
        assert_eq!(notify.r#type, EnterType::ENTER_DUNGEON);
        let (_, dropped) = harness.sent::<DelTeamEntityNotify>().remove(0);
        assert_eq!(dropped.del_entity_id_list, [team_id]);
        let (_, info) = harness.sent::<PlayerEnterSceneInfoNotify>().remove(0);
        assert_ne!(info.team_enter_info.unwrap().team_entity_id, team_id);
    }

    #[test]
    fn a_same_scene_transfer_runs_the_avatar_hidden_hooks_on_the_current_avatar() {
        #[derive(Resource, Default)]
        struct Hidden(Vec<(Entity, Option<Visibility>)>);

        fn record(world: &mut World, avatar: Entity) {
            let visibility = world.get::<Visibility>(avatar).copied();
            world.resource_mut::<Hidden>().0.push((avatar, visibility));
        }

        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        harness.world.init_resource::<Hidden>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .avatar_hidden
            .push(record);

        let to = here(Vec3::new(50.0, 0.0, 50.0));
        harness.transfer(owner, to, TransferReason::TransPoint);

        let hidden = &harness.world.resource::<Hidden>().0;
        assert_eq!(hidden, &[(avatar, Some(Visibility::Hidden))]);
    }

    #[test]
    fn a_same_scene_transfer_keeps_avatar_weapon_and_team_entity_ids() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let ids = |harness: &testing::Harness| {
            let mut ids: Vec<u32> = on_field(&harness.world, owner)
                .into_iter()
                .flat_map(|avatar| {
                    let field = harness.world.get::<OnField>(avatar).unwrap();
                    let id = harness.world.get::<InScene>(avatar).unwrap().id;
                    [id.raw(), field.weapon_id.raw()]
                })
                .collect();
            let team = team_entity(&harness.world, harness.owner, scene).unwrap();
            ids.push(harness.world.get::<InScene>(team).unwrap().id.raw());

            ids
        };

        let before = ids(&harness);

        let to = Vec3::new(50.0, 0.0, 50.0);
        harness.transfer(owner, here(to), TransferReason::TransPoint);

        assert_eq!(ids(&harness), before);
        let avatar = current_avatar(&harness.world, owner).unwrap();
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
    }

    #[test]
    fn done_puts_the_current_avatar_back_on_the_destination_after_a_stale_move() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let from = harness.world.get::<Transform>(avatar).unwrap().pos;
        let to = Vec3::new(50.0, 0.0, 50.0);
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, here(to), reason).unwrap();
        harness.ready_and_init(harness.owner);
        harness.walk(harness.owner, avatar, from, MotionState::DROP);
        harness.clear_sent();

        harness.done_and_post(harness.owner);

        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
        let location = harness.world.get::<PlayerLocation>(owner).unwrap();
        assert_eq!((location.pos, location.last_valid_pos), (to, to));
        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        let shown = harness.sent::<SceneEntityAppearNotify>();
        let appeared = shown
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find(|info| info.entity_id == id)
            .unwrap();
        let pos = appeared.motion_info.as_ref().unwrap().pos.as_ref().unwrap();
        assert_eq!((pos.x, pos.z), (to.x, to.z));
    }

    fn last_valid_after_a_console_tp(keep: bool) -> Vec3 {
        let mut harness = testing::harness();
        let config = WorldSceneConfig {
            keep_last_valid_across_console_tp: keep,
            ..WorldSceneConfig::default()
        };
        harness.world.insert_resource(config);
        let owner = harness.entered_owner();
        let valid = Vec3::new(20.0, 1.0, 10.0);
        let mut location = harness.world.get_mut::<PlayerLocation>(owner).unwrap();
        location.last_valid_pos = valid;

        let to = here(Vec3::new(50.0, -90.0, 50.0));
        let started = begin_transfer(&mut harness.world, owner, to, TransferReason::Gm).unwrap();
        let TransferStart::Started(token) = started else {
            panic!("a same-scene teleport starts here");
        };
        harness
            .world
            .entity_mut(owner)
            .insert(ConsoleTeleport(token));
        harness.ready_and_init(harness.owner);
        harness.done_and_post(harness.owner);

        harness
            .world
            .get::<PlayerLocation>(owner)
            .unwrap()
            .last_valid_pos
    }

    #[test]
    fn a_console_teleport_makes_its_destination_the_last_valid_position_as_official() {
        assert_eq!(
            last_valid_after_a_console_tp(false),
            Vec3::new(50.0, -90.0, 50.0)
        );
    }

    #[test]
    fn the_keep_switch_holds_the_last_valid_position_across_a_console_teleport() {
        assert_eq!(
            last_valid_after_a_console_tp(true),
            Vec3::new(20.0, 1.0, 10.0)
        );
    }

    #[test]
    fn a_same_scene_ready_misses_the_current_avatar_then_the_rest_of_the_view() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let pos = harness.world.get::<Transform>(avatar).unwrap().pos;
        let gadget = harness.spawn_in(scene, EntityCategory::Gadget, pos);
        harness.tick();
        let view = harness.world.get::<PlayerView>(owner).unwrap();
        assert!(view.visible.contains_key(&gadget));
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, here(Vec3::ZERO), reason).unwrap();
        harness.clear_sent();

        let ctx = harness.ctx(harness.owner);
        let token = harness.world.get::<Entering>(owner).unwrap().token.0;
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        on_enter_scene_ready(&mut harness.world, &ctx, ready);

        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 2);
        assert_eq!(gone[0].1.entity_list, [id]);
        let gadget_id = harness.world.get::<InScene>(gadget).unwrap().id.raw();
        assert!(gone[1].1.entity_list.contains(&gadget_id));
        assert!(!gone[1].1.entity_list.contains(&id));
        assert!(
            gone.iter()
                .all(|(_, notify)| notify.disappear_type == VisionType::MISS)
        );
        let view = harness.world.get::<PlayerView>(owner).unwrap();
        assert!(view.visible.is_empty());
        assert!(harness.world.get::<ScenePresence>(owner).is_some());
        assert!(harness.world.get::<InScene>(avatar).is_some());
        assert_eq!(harness.sent::<EnterScenePeerNotify>().len(), 1);
    }

    #[test]
    fn a_peer_sees_a_same_scene_mover_missed_off_scene_then_transported() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let guest = Uid(20);
        harness.add_player(guest);
        harness.arrive_until_init(guest);
        harness.done_and_post(guest);

        let avatar = current_avatar(&harness.world, owner).unwrap();
        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        let to = harness.world.get::<Transform>(avatar).unwrap().pos + Vec3::new(1.0, 0.0, 0.0);
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, here(to), reason).unwrap();
        harness.clear_sent();

        harness.ready_and_init(harness.owner);

        let to_guest = Recipient::Player(guest);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert!(gone.iter().any(|(to, notify)| *to == to_guest
            && notify.entity_list == [id]
            && notify.disappear_type == VisionType::MISS));

        let team = harness.sent::<SceneTeamUpdateNotify>();
        let mover = team[0]
            .1
            .scene_team_avatar_list
            .iter()
            .find(|entry| entry.entity_id == id)
            .unwrap();
        assert!(mover.is_player_cur_avatar);
        assert!(!mover.is_on_scene);
        harness.clear_sent();

        harness.done_and_post(harness.owner);

        let shown = harness.sent::<SceneEntityAppearNotify>();
        assert!(shown.iter().any(|(to, notify)| *to == to_guest
            && notify.appear_type == VisionType::TRANSPORT
            && notify.entity_list.iter().any(|info| info.entity_id == id)));

        let team = crate::team::notify::scene_team_update(&harness.world);
        let mover = team
            .scene_team_avatar_list
            .iter()
            .find(|entry| entry.entity_id == id)
            .unwrap();
        assert!(mover.is_on_scene);
    }

    #[test]
    fn every_finished_transfer_emits_transfer_finished() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.transfer(owner, here(Vec3::ZERO), TransferReason::TransPoint);
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };

        harness.transfer(owner, dungeon, TransferReason::DungeonEnter);

        let finished: Vec<(SceneId, TransferReason)> = harness
            .events::<TransferFinished>()
            .into_iter()
            .map(|event| (event.scene_id, event.reason))
            .collect();
        assert_eq!(
            finished,
            [
                (SceneId(3), TransferReason::Login),
                (SceneId(3), TransferReason::TransPoint),
                (testing::DUNGEON, TransferReason::DungeonEnter),
            ]
        );
        assert_eq!(harness.events::<LeftScene>().len(), 1);
    }

    #[test]
    fn a_failed_step_answers_with_the_server_token_and_changes_nothing() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.set_layout(SceneId(3), testing::layout());
        harness.give_team(harness.owner);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        let token = crate::enter::begin_login_enter(&mut harness.world, owner, login).unwrap();
        let ctx = harness.ctx(harness.owner);

        let wrong = EnterSceneReadyReq {
            enter_scene_token: token.0 + 1,
            ..EnterSceneReadyReq::default()
        };

        let rsp = on_enter_scene_ready(&mut harness.world, &ctx, wrong);
        assert_eq!(rsp.retcode, Retcode::ENTER_SCENE_TOKEN_INVALID.0);
        assert_eq!(rsp.enter_scene_token, token.0);
        let early = SceneInitFinishReq {
            enter_scene_token: token.0,
            ..SceneInitFinishReq::default()
        };

        let rsp = on_scene_init_finish(&mut harness.world, &ctx, early);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.enter_scene_token, token.0);
        assert_eq!(
            harness.world.get::<Entering>(owner).unwrap().state,
            EnterState::Notified
        );
        assert!(harness.world.get::<ScenePresence>(owner).is_none());
    }

    #[test]
    fn done_sends_the_player_its_weather() {
        let mut harness = testing::harness();
        harness.initialized_owner();
        harness.clear_sent();

        harness.done_and_post(harness.owner);

        let weather = harness.sent::<SceneAreaWeatherNotify>();
        assert_eq!(weather.len(), 1);
        assert_eq!(weather[0].0, Recipient::Player(harness.owner));
    }

    #[test]
    fn a_guest_post_enter_notifies_the_owner() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.clear_sent();

        harness.done_and_post(Uid(20));

        let sent = harness.sent::<GuestPostEnterSceneNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(harness.owner));
        assert_eq!((sent[0].1.scene_id, sent[0].1.uid), (3, 20));
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());
    }
}
