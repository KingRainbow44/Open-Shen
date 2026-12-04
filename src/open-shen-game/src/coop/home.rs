//! Home worlds: the claim one holds, node's drop of it, cross-world moves and leaving a home.

use open_shen_data::DataVersion;
use open_shen_ecs::prelude::{GameData, PlayerIndex, Registrar, Resource, World, WorldKind};
use open_shen_proto::game::PlayerQuitFromHomeNotify;
use open_shen_proto::game::player_quit_from_home_notify::QuitReason;
use open_shen_transport::Context;
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{
    AnnouncedHomeBody, DropHomeNotify, HomeEnterReq, HomeEnterRsp, HomeOwnerFactsReq,
    HomeOwnerFactsRsp, ReleaseHomeNotify,
};
use open_shen_types::{SceneId, Uid, Vec3};
use open_shen_world_scene::enter::{
    ArrivalFrom, CrossWorldDest, LeavingWorld, TransferDest, TransferReason, set_return_location,
};
use open_shen_world_scene::events::CrossWorldTransfer;
use tracing::{debug, error, warn};

use super::{Return, Target, send_now};
use crate::runtime::{RuntimeEnv, WorldCx, WorldKey, defer};
use crate::save::queue::{AfterAck, AggregateKey, SaveEvent, SaveJob};
use crate::save::{LeaveReason, leave_stopping_world, leave_world};

/// The game's claim on the home its world hosts; not node's `HomeClaim` outcome.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeClaim {
    pub owner: Uid,
    pub epoch: u64,
    pub version: DataVersion,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_event(on_cross_world_transfer);
}

/// Only one's own big world is reachable by a transfer; the home path is not built yet.
pub(crate) fn reachable(uid: Uid, dest: &CrossWorldDest) -> bool {
    dest.kind == WorldKind::Big && dest.owner == uid
}

fn on_cross_world_transfer(world: &mut World, event: &CrossWorldTransfer) {
    let uid = event.uid;
    let dest = &event.dest;
    if reachable(uid, dest) {
        let (return_to, reason) = (return_location(world, &dest.dest), event.reason);
        defer(world, move |cx| {
            back_to_own_world(cx, uid, return_to, reason)
        });
        return;
    }
    match dest.kind {
        WorldKind::Home => warn!("{uid} cannot enter the home of {}: not hosted", dest.owner),
        WorldKind::Big => warn!("{uid} cannot move into the world of {}", dest.owner),
    }
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    world.entity_mut(player).remove::<LeavingWorld>();
}

/// Where `dest` stands, looked up in the scene point table for a point; `None` resumes.
fn return_location(world: &World, dest: &TransferDest) -> Option<(SceneId, Vec3, Vec3)> {
    match dest {
        TransferDest::Pos { scene_id, pos, rot } => {
            Some((*scene_id, *pos, rot.unwrap_or_default()))
        }
        TransferDest::Point { scene_id, point_id } => {
            let data = &world.resource::<GameData>().0;
            let points = data.scene().points.get(scene_id)?;
            let point = points.get(*point_id)?;
            if point.tran_pos == Vec3::ZERO {
                return Some((*scene_id, point.pos, point.rot));
            }
            Some((*scene_id, point.tran_pos, point.tran_rot))
        }
        _ => None,
    }
}

fn back_to_own_world(
    cx: &mut WorldCx<'_>,
    uid: Uid,
    at: Option<(SceneId, Vec3, Vec3)>,
    reason: TransferReason,
) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Some((scene_id, pos, rot)) = at {
        set_return_location(cx.world, player, scene_id, pos, rot);
    }
    if cx.key().kind == WorldKind::Home {
        return leave_home(cx, uid, reason);
    }
    let back = own_return(cx.key(), uid, reason);
    leave_world(cx, uid, LeaveReason::Transfer(back));
}

/// Official `quitHome`: the quit notify straight onto the session, then the own world.
pub(crate) fn leave_home(cx: &mut WorldCx<'_>, uid: Uid, reason: TransferReason) {
    quit_home(cx, uid, reason, leave_world);
}

fn quit_home(
    cx: &mut WorldCx<'_>,
    uid: Uid,
    reason: TransferReason,
    leave: fn(&mut WorldCx<'_>, Uid, LeaveReason),
) {
    if cx.world.resource::<PlayerIndex>().get(uid).is_none() {
        return;
    }
    let quit = PlayerQuitFromHomeNotify {
        reason: QuitReason::BACK_TO_MY_WORLD,
        ..PlayerQuitFromHomeNotify::default()
    };
    send_now(cx, uid, quit.into());
    let back = own_return(cx.key(), uid, reason);
    leave(cx, uid, LeaveReason::Transfer(back));
}

/// Official `jumpToScene` reads `cur_world_owner_uid_`: only the player's own home is a jump.
fn own_return(left: WorldKey, uid: Uid, reason: TransferReason) -> Target {
    let from = if left.kind == WorldKind::Home && left.owner == uid {
        ArrivalFrom::OwnHome
    } else {
        ArrivalFrom::Elsewhere
    };
    Target::Own(Return { uid, reason, from })
}

/// A home's save landed, failed or met a newer row; a stop save's ack or a newer row releases.
pub(crate) fn on_home_save_event(env: &RuntimeEnv, owner: Uid, event: SaveEvent) {
    match event {
        SaveEvent::Acked {
            after_ack: AfterAck::ReleaseHome,
            ..
        } => {
            let releasing = env.clone();
            env.login
                .spawn(async move { release_after_save(&releasing, owner).await });
        }
        SaveEvent::Acked { .. } => {}
        SaveEvent::Foreign { sent, stored, .. } => {
            error!(
                "dbgate holds version {} of the home of {owner}, above our {}",
                stored.0, sent.0
            );
            let releasing = env.clone();
            env.login
                .spawn(async move { release_after_save(&releasing, owner).await });
        }
        SaveEvent::Failed { version, .. } => {
            error!(
                "save of the home of {owner} version {} was refused and will not be retried",
                version.0
            );
            #[cfg(all(feature = "world-home", feature = "feature-home"))]
            super::home_save::redirty(env, owner);
        }
    }
}

/// Node's claim at any epoch, unless a home world or a later home save of the owner is here.
async fn release_after_save(env: &RuntimeEnv, owner: Uid) {
    let last = env.homes.lock(owner).await;
    if hosted(env, owner).is_some() {
        return debug!("home of {owner} runs here again, its claim stays");
    }
    // An idle home is unlisted before its stop save is queued.
    if let Some(stopping) = last.as_ref() {
        stopping.finished().await;
    }
    if home_save_waits(env, owner) {
        return debug!("a later save of the home of {owner} waits, its ack releases");
    }
    if let Some(epoch) = env.homes.held(owner) {
        release(env, owner, epoch).await;
    }
}

/// A home save of `owner` still queued or in flight, whose own ack releases the claim.
pub(super) fn home_save_waits(env: &RuntimeEnv, owner: Uid) -> bool {
    let home = |job: &&SaveJob| matches!(job.key, AggregateKey::Home(_));
    env.saves.with_latest(owner, |jobs| jobs.iter().any(home))
}

/// Publishes `R.node.home.release` and forgets the claim; the owner's lock is the caller's.
pub(crate) async fn release(env: &RuntimeEnv, owner: Uid, epoch: u64) {
    env.homes.released(owner, epoch);

    let route = env.broker.topic(&node::HOME_RELEASE);
    let notify = ReleaseHomeNotify {
        owner_uid: owner.0,
        home_epoch: epoch,
        ..ReleaseHomeNotify::default()
    };
    let context = Context::for_player(owner);
    if let Err(error) = env.broker.publish(&route, &notify, &context).await {
        warn!("home release for {owner} not published: {error}");
    }
}

/// `R.game.{id}.home.enter` from a visitor's game.
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) async fn serve_enter(env: &RuntimeEnv, req: HomeEnterReq) -> HomeEnterRsp {
    super::home_entry::serve_enter(env, req).await
}

/// Without the home plugins no home is hosted here, so every enter is refused.
#[cfg(not(all(feature = "world-home", feature = "feature-home")))]
pub(crate) async fn serve_enter(_: &RuntimeEnv, _: HomeEnterReq) -> HomeEnterRsp {
    use open_shen_transport::proto::HomeEnterOutcome;
    use open_shen_types::Retcode;

    HomeEnterRsp {
        retcode: Retcode::SUCC.0,
        outcome: HomeEnterOutcome::REFUSED,
        enter_retcode: Retcode::FAIL.0,
        ..HomeEnterRsp::default()
    }
}

/// `R.game.{id}.home.owner_facts` from a visitor's or a home's game.
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) async fn serve_owner_facts(
    env: &RuntimeEnv,
    req: HomeOwnerFactsReq,
) -> HomeOwnerFactsRsp {
    super::home_entry::serve_owner_facts(env, req).await
}

/// Without the home plugins no owner here has home facts to lend.
#[cfg(not(all(feature = "world-home", feature = "feature-home")))]
pub(crate) async fn serve_owner_facts(_: &RuntimeEnv, _: HomeOwnerFactsReq) -> HomeOwnerFactsRsp {
    HomeOwnerFactsRsp::default()
}

/// Every claim node granted here and not yet released, for the re-announce.
pub(crate) fn announced_homes(env: &RuntimeEnv) -> Vec<AnnouncedHomeBody> {
    let claims = env.homes.claims_held().into_iter();
    claims
        .map(|(owner, epoch)| AnnouncedHomeBody {
            owner_uid: owner.0,
            home_epoch: epoch,
            ..AnnouncedHomeBody::default()
        })
        .collect()
}

/// `R.game.{id}.home.drop`: only a home world whose claim names this owner and epoch is picked.
pub(crate) async fn on_drop(env: &RuntimeEnv, notify: DropHomeNotify) {
    let owner = Uid(notify.owner_uid);
    drop_home(env, owner, Some(notify.home_epoch)).await;
}

/// `ReannounceRsp.conflicting_homes`: node now names another game for each of these owners.
pub(crate) fn on_conflicting_homes(env: &RuntimeEnv, owners: &[u32]) {
    for owner in owners.iter().copied().map(Uid) {
        let dropping = env.clone();
        env.login
            .spawn(async move { drop_home(&dropping, owner, None).await });
    }
}

/// No save and no release: node now vouches for the winning game's copy.
async fn drop_home(env: &RuntimeEnv, owner: Uid, epoch: Option<u64>) {
    let _last = env.homes.lock(owner).await;
    let Some(home) = hosted(env, owner) else {
        return debug!("home drop for {owner} at epoch {epoch:?} ignored: not hosted here");
    };

    match home.run(move |cx| unload_dropped(cx, owner, epoch)).await {
        Ok(Some(claim)) => {
            env.homes.released(owner, claim.epoch);
            home.shutdown().await;
            warn!("node gave the home of {owner} to another game, unloaded without a save");
        }
        Ok(None) => debug!("home drop for {owner} at epoch {epoch:?} ignored"),
        Err(error) => debug!("home drop for {owner} not run: {error}"),
    }
}

/// On the home: a matching claim is taken away and everyone inside goes back to its own world.
pub(super) fn unload_dropped(
    cx: &mut WorldCx<'_>,
    owner: Uid,
    epoch: Option<u64>,
) -> Option<HomeClaim> {
    let claim = cx.world.get_resource::<HomeClaim>().copied();
    if !drops(claim, owner, epoch) {
        return None;
    }
    // Without its claim neither the stop nor an owner's leave saves the home.
    cx.world.remove_resource::<HomeClaim>();
    #[cfg(all(feature = "world-home", feature = "feature-home"))]
    super::home_apply::turn_away_visitors(cx.world);

    let present: Vec<Uid> = cx
        .world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    // The home stops next: a leave whose snapshot fails goes unsaved instead of being kicked.
    for uid in present {
        quit_home(cx, uid, TransferReason::TeamBack, leave_stopping_world);
    }

    claim
}

pub(super) fn hosted(env: &RuntimeEnv, owner: Uid) -> Option<crate::runtime::WorldHandle> {
    let key = WorldKey {
        kind: WorldKind::Home,
        owner,
    };
    env.directory.get(key)
}

/// A home world's claim names this owner, and the epoch when one is given.
fn drops(claim: Option<HomeClaim>, owner: Uid, epoch: Option<u64>) -> bool {
    claim
        .is_some_and(|claim| claim.owner == owner && epoch.is_none_or(|epoch| claim.epoch == epoch))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::emit;
    use open_shen_world_scene::enter::{CrossWorldDest, TransferReason};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::PlayerJoinedWorld;
    use crate::coop::testing::{self, GUEST};

    const OWNER: Uid = Uid(20001);

    fn claim(epoch: u64) -> HomeClaim {
        HomeClaim {
            owner: OWNER,
            epoch,
            version: DataVersion(3),
        }
    }

    #[test]
    fn a_home_drop_naming_another_epoch_is_ignored() {
        assert!(!drops(Some(claim(7)), OWNER, Some(8)));
        assert!(!drops(Some(claim(7)), Uid(30001), Some(7)));
        assert!(!drops(None, OWNER, Some(7)));
        assert!(drops(Some(claim(7)), OWNER, Some(7)));
    }

    #[test]
    fn a_home_lost_in_the_reannounce_reply_is_picked_whatever_its_epoch() {
        assert!(drops(Some(claim(7)), OWNER, None));
    }

    #[test]
    fn only_the_own_home_returns_to_the_own_world_as_a_jump() {
        let reason = TransferReason::TransPoint;
        let own_home = WorldKey {
            kind: WorldKind::Home,
            owner: OWNER,
        };
        let back = |from| {
            Target::Own(Return {
                uid: OWNER,
                reason,
                from,
            })
        };
        assert_eq!(
            own_return(own_home, OWNER, reason),
            back(ArrivalFrom::OwnHome)
        );
        let friends_home = WorldKey {
            owner: GUEST,
            ..own_home
        };
        assert_eq!(
            own_return(friends_home, OWNER, reason),
            back(ArrivalFrom::Elsewhere)
        );
    }

    #[test]
    fn a_cross_world_transfer_into_a_strangers_world_is_refused() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, OWNER);
        let player = testing::player(&mut world, &registry, OWNER, SceneKind::BigWorld);
        world.entity_mut(player).insert(LeavingWorld);
        let dest = CrossWorldDest {
            kind: WorldKind::Big,
            owner: GUEST,
            dest: TransferDest::Resume,
        };
        let reason = TransferReason::TransPoint;
        emit(
            &mut world,
            CrossWorldTransfer {
                uid: OWNER,
                dest,
                reason,
            },
        );
        testing::emitted::<PlayerJoinedWorld>(&mut world, &registry);
        assert!(world.get::<LeavingWorld>(player).is_none());
        assert_eq!(world.resource::<PlayerIndex>().get(OWNER), Some(player));
    }
}
