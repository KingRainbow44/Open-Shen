//! Home glue: 052's home events to the owner's player side, 075's facts and exp to the home.

use std::sync::atomic::{AtomicU64, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_feature_home::blueprint::{self, AwayOwnerCall};
use open_shen_feature_home::make::{self, HelpRecord, SendFurnitureHelp};
use open_shen_feature_home::shop::{self, DjinnSpot};
use open_shen_feature_home::unlock::HomeModuleId;
use open_shen_feature_home::{
    AddHomeExp, ArrangementFacts, FriendEnterHomeOptionChanged, HomeCreated, HomeExpReason,
    HomeSnapshot, HomeUnlocksChanged, snapshot,
};
use open_shen_proto::game::{
    HomeBasicInfo, HomeBasicInfoNotify, HomeLimitedShopInfo, PlayerApplyCreateBlueprintResultReq,
    Retcode,
};
use open_shen_transport::catalogue::multi::OFFLINE_OP_ADD;
use open_shen_transport::proto::{
    AddOfflineOpReq, AddOfflineOpRsp, FurnitureMakeHelp, OfflineOp, offline_op,
};
use open_shen_types::Uid;
use open_shen_world_home::root::{HomeOwnerCard, HomeUnlocks};
use open_shen_world_home::shop::{DjinnSpot as HomeDjinnSpot, OwnerShopCopy, owner_shop_info};
use open_shen_world_home::{
    HomeArrangementChanged, HomeComfortChanged, HomeLevelChanged, HomeShopRefreshed, add_home_exp,
    comfort, home_root, notify_basic_info,
};
use open_shen_world_scene::events::WorldSceneListSent;
use tracing::{debug, warn};

use super::home_world::owner_facts;
use crate::coop::home_entry::start_home;
use crate::login::burst::RANK_HOME;
use crate::multi::calls;
use crate::runtime::{HomeFact, WorldCx, WorldKey, defer};
use crate::save::offline::OfflineOpRejected;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(arrangement_changed);
    r.on_event(comfort_changed);
    r.on_event(level_changed);
    r.on_event(shop_refreshed);
    r.on_event(home_created);
    r.on_event(unlocks_changed);
    r.on_event(friend_option_changed);
    r.on_event(scene_list_sent);
    r.on_intent(add_exp);
    r.on_intent(send_furniture_help);
    r.on_intent(away_owner_call);
    r.on_notify(on_blueprint_apply_result);
    r.login_notify(RANK_HOME, notify_all_data);
    super::home_world::register(r);
    crate::multi::blueprint::register(r);
    crate::coop::home_entry::register(r);
    r.on_event(crate::coop::home_save::owner_left);
}

/// Runs `f` on the owner's player entity: here, else in the world the locator names.
fn on_owner(world: &mut World, owner: Uid, f: impl FnOnce(&mut World, Entity) + Send + 'static) {
    if let Some(player) = world.resource::<PlayerIndex>().get(owner) {
        return f(world, player);
    }
    defer(world, move |cx| {
        let Some(handle) = cx.env().login.locator.world_of(owner) else {
            return debug!("home event for {owner}, who is offline, dropped");
        };
        cx.env().login.spawn(async move {
            let ran = handle.run(
                move |cx| match cx.world.resource::<PlayerIndex>().get(owner) {
                    Some(player) => f(cx.world, player),
                    None => debug!("home event for {owner}, who moved on, dropped"),
                },
            );
            if let Err(error) = ran.await {
                debug!("home event for {owner} not delivered: {error}");
            }
        });
    });
}

/// 075's friend copy apply, home side: an owner on another game is not reached yet.
fn away_owner_call(world: &mut World, call: AwayOwnerCall) {
    let AwayOwnerCall {
        owner,
        requester,
        ask,
    } = call;
    defer(world, move |cx| {
        let Some(handle) = cx.env().login.locator.world_of(owner) else {
            return blueprint::owner_unreachable(cx.world, requester);
        };
        cx.env().login.spawn(async move {
            let asked = handle.run(move |cx| {
                if cx.world.resource::<PlayerIndex>().get(owner).is_some() {
                    send(cx.world, Recipient::Player(owner), ask);
                }
            });
            if let Err(error) = asked.await {
                debug!("blueprint apply to {owner} not delivered: {error}");
            }
        });
    });
}

/// The owner's answer to a friend's copy apply: in its home, else relayed there and back.
fn on_blueprint_apply_result(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerApplyCreateBlueprintResultReq,
) {
    if is_home_of(world, ctx.uid) {
        let rsp = blueprint::on_apply_result(world, ctx, req);
        return world.resource_mut::<Outbox>().respond(ctx, rsp);
    }

    let (owner, ctx) = (ctx.uid, *ctx);
    defer(world, move |cx| {
        let key = WorldKey {
            kind: WorldKind::Home,
            owner,
        };
        let Some(home) = cx.env().directory.get(key) else {
            let rsp = blueprint::apply_rsp(&req, Err(Retcode::FAIL));
            return cx.world.resource_mut::<Outbox>().respond(&ctx, rsp);
        };
        cx.env().login.spawn(async move {
            let answered = home.run(move |cx| {
                let rsp = blueprint::on_apply_result_away(cx.world, owner, req);
                on_owner(cx.world, owner, move |world, _| {
                    world.resource_mut::<Outbox>().respond(&ctx, rsp);
                });
            });
            if let Err(error) = answered.await {
                debug!("blueprint apply answer of {owner} not delivered: {error}");
            }
        });
    });
}

fn is_home_of(world: &World, owner: Uid) -> bool {
    let here = world.get_resource::<WorldOwner>();
    here.is_some_and(|here| here.kind == WorldKind::Home && here.uid == owner)
}

/// What `in_home` does when no home world of the owner is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unloaded {
    /// Kept for the restore, as 075 copies its facts into the home aggregate.
    Queue(HomeFact),
    /// Logged with `warn!`, as official `findMyHome` drops what finds no home.
    Drop,
    /// Skipped quietly, as official broadcasts skip a home that is not loaded.
    Skip,
}

/// Runs `f` in the owner's loaded home world, else queues or drops it.
fn in_home(
    world: &mut World,
    owner: Uid,
    what: &'static str,
    unloaded: Unloaded,
    f: impl FnOnce(&mut World) + Send + 'static,
) {
    if is_home_of(world, owner) {
        return f(world);
    }
    defer(world, move |cx| {
        let key = WorldKey {
            kind: WorldKind::Home,
            owner,
        };
        let Some(handle) = cx.env().directory.get(key) else {
            let fact = match unloaded {
                Unloaded::Queue(fact) => fact,
                Unloaded::Drop => return warn!("{what} for {owner} dropped: no home world loaded"),
                Unloaded::Skip => return,
            };
            debug!("{what} for {owner} queued until the home loads");
            return cx.env().home_pending.push(owner, fact, Box::new(f));
        };
        cx.env().login.spawn(async move {
            if let Err(error) = handle.run(move |cx| f(cx.world)).await {
                warn!("{what} for {owner} not delivered: {error}");
            }
        });
    });
}

/// Runs what reached the owner's home while it was unloaded; 033's `start_home` calls it last.
pub(crate) fn apply_pending(cx: &mut WorldCx<'_>) {
    let owner = cx.world.resource::<WorldOwner>().uid;
    for call in cx.env().home_pending.take(owner) {
        call(cx.world);
    }
}

fn arrangement_changed(world: &mut World, event: &HomeArrangementChanged) {
    let facts = ArrangementFacts {
        module: HomeModuleId(event.module_id),
        scene: event.scene_id,
        deployed: event.placed_avatars.clone(),
        suites: event.suites_with_avatar.clone(),
        furniture_counts: event.furniture_counts.clone(),
        room_scene: event.room_scene,
        block_comfort: event.block_comfort.clone(),
        room_comfort: event.room_comfort,
    };
    on_owner(world, event.owner, move |world, player| {
        snapshot::on_arrangement(world, player, facts);
    });
}

fn comfort_changed(world: &mut World, event: &HomeComfortChanged) {
    let modules = event
        .modules
        .iter()
        .map(|entry| (HomeModuleId(entry.module_id), entry.comfort))
        .collect();
    on_owner(world, event.owner, move |world, player| {
        snapshot::on_comfort(world, player, modules);
    });
}

fn level_changed(world: &mut World, event: &HomeLevelChanged) {
    let (level, exp) = (event.level, event.exp);
    on_owner(world, event.owner, move |world, player| {
        snapshot::on_level(world, player, level, exp);
    });
}

fn shop_refreshed(world: &mut World, event: &HomeShopRefreshed) {
    let refresh = event.refresh;
    let djinn = event
        .djinn
        .iter()
        .map(|(module, spot)| DjinnSpot {
            module: HomeModuleId(*module),
            scene: spot.scene_id,
            block: spot.block,
            index: spot.index,
        })
        .collect();
    on_owner(world, event.owner, move |world, player| {
        shop::on_refreshed(world, player, refresh, djinn);
    });
}

fn home_created(world: &mut World, event: &HomeCreated) {
    let module = event.module.0;
    in_home(
        world,
        event.uid,
        "first home module",
        Unloaded::Queue(HomeFact::FirstModule),
        move |world| {
            if let Err(error) = open_shen_world_home::module::choose_first_module(world, module) {
                warn!("first home module {module} refused: {error}");
            }
        },
    );
}

fn unlocks_changed(world: &mut World, event: &HomeUnlocksChanged) {
    let unlocks = HomeUnlocks {
        modules: event.modules.clone(),
        suites: event.suites.clone(),
        bgms: event.bgms.clone(),
    };
    in_home(
        world,
        event.uid,
        "home unlocks",
        Unloaded::Queue(HomeFact::Unlocks),
        move |world| {
            if let Some(root) = home_root(world) {
                world.entity_mut(root).insert(unlocks);
            }
        },
    );
}

fn friend_option_changed(world: &mut World, event: &FriendEnterHomeOptionChanged) {
    let option = event.option.0 as u32;
    in_home(
        world,
        event.owner,
        "home friend option",
        Unloaded::Queue(HomeFact::FriendOption),
        move |world| set_enter_option(world, option),
    );
}

/// On the home: the owner's friend entry option as the card shows and the entry judges it.
pub(crate) fn set_enter_option(world: &mut World, option: u32) {
    if let Some(root) = home_root(world)
        && let Some(mut card) = world.get_mut::<HomeOwnerCard>(root)
    {
        card.enter_option = option;
    }
}

/// Stamps each scene list in send order; process-wide, so a restarted big world keeps counting.
static SCENE_LIST_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Resource, Default)]
struct ShownSceneList(u64);

/// Official `broadcastPlayerWorldSceneInfoListNotify` reaches every player in the owner's home.
fn scene_list_sent(world: &mut World, event: &WorldSceneListSent) {
    let seq = SCENE_LIST_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let list = event.list.clone();
    in_home(
        world,
        event.owner,
        "scene list",
        Unloaded::Skip,
        move |world| {
            if newest_scene_list(world, seq) {
                send(world, Recipient::World { except: None }, list);
            }
        },
    );
}

/// Each list reaches the home on its own spawned task, so an older one can land last.
fn newest_scene_list(world: &mut World, seq: u64) -> bool {
    let mut shown = world.get_resource_or_init::<ShownSceneList>();
    if seq <= shown.0 {
        return false;
    }

    shown.0 = seq;
    true
}

/// Official `PlayerHomeComp::notifyAllData`: in a home its own info, else 075's snapshot.
fn notify_all_data(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    if world.resource::<WorldOwner>().kind == WorldKind::Home {
        if home_root(world).is_some() {
            notify_basic_info(world, Recipient::Player(uid));
            let comfort = comfort::info_notify(world);
            send(world, Recipient::Player(uid), comfort);
        }
        return;
    }

    let marks = snapshot::mark_points(world, player);
    send(world, Recipient::Player(uid), marks);

    let shop_info = outside_shop_info(world, player, uid);

    let basic = HomeBasicInfo {
        limited_shop_info: Some(shop_info),
        ..snapshot::basic_info(world, player)
    };
    let notify = HomeBasicInfoNotify {
        basic_info: Some(basic),
        ..HomeBasicInfoNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    if let Some(comfort) = snapshot::comfort_info(world, player) {
        send(world, Recipient::Player(uid), comfort);
    }
}

/// 052's merchant info from 075's copy; a spot 052 rolls goes back into the copy.
fn outside_shop_info(world: &mut World, player: Entity, uid: Uid) -> HomeLimitedShopInfo {
    let copy = shop::shop_info(world, player);
    let snapshot = HomeSnapshot::of(world, player);
    let module = snapshot.cur_module;
    let spot = copy.djinn.iter().find(|spot| Some(spot.module) == module);
    let owner_copy = OwnerShopCopy {
        last_refresh: copy.last_refresh,
        module_id: module.map(|module| module.0),
        home_level: snapshot.level(),
        spot: spot.map(|spot| HomeDjinnSpot {
            scene_id: spot.scene,
            block: spot.block,
            index: spot.index,
        }),
    };

    let (info, rolled) = owner_shop_info(world, uid, owner_copy);
    if let Some(roll) = rolled {
        let spot = DjinnSpot {
            module: HomeModuleId(roll.module_id),
            scene: roll.spot.scene_id,
            block: roll.spot.block,
            index: roll.spot.index,
        };
        shop::on_spot_rolled(world, player, roll.last_refresh, spot);
    }

    info
}

fn add_exp(world: &mut World, intent: AddHomeExp) {
    let reason = match intent.reason {
        HomeExpReason::FurnitureMake => open_shen_world_home::HomeExpReason::FurnitureMake,
    };
    let exp = u64::from(intent.exp);
    in_home(
        world,
        intent.owner,
        "home exp",
        Unloaded::Drop,
        move |world| {
            add_home_exp(world, exp, reason);
        },
    );
}

/// The console's `home level`: the owner's copy is set now, an unloaded home once started here.
pub(crate) fn set_level_by_gm(
    world: &mut World,
    player: Entity,
    level: u32,
) -> Result<(), Retcode> {
    let Some(&PlayerUid(owner)) = world.get::<PlayerUid>(player) else {
        return Err(Retcode::FAIL);
    };
    if is_home_of(world, owner) {
        set_root_level(world, owner, level);
    } else {
        let facts = owner_facts(world, player);
        if facts.module.is_none() {
            return Err(Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME);
        }
        defer(world, move |cx| {
            let env = cx.env().clone();
            cx.env().login.spawn(async move {
                let home = match start_home(&env, owner, Some(facts)).await {
                    Ok(home) => home,
                    Err(error) => {
                        return warn!("home level {level} for {owner} copy only: {error}");
                    }
                };
                let set = home.run(move |cx| set_root_level(cx.world, owner, level));
                if let Err(error) = set.await {
                    warn!("home level {level} for {owner} copy only: {error}");
                }
            });
        });
    }

    // Set apart from `HomeLevelChanged`, whose route drops a lower rank and this repeat.
    let exp = HomeSnapshot::of(world, player).exp;
    snapshot::on_level_by_gm(world, player, level, exp);

    Ok(())
}

fn set_root_level(world: &mut World, owner: Uid, level: u32) {
    if open_shen_world_home::set_level_by_gm(world, level).is_none() {
        warn!("home level {level} for {owner} refused: no such level");
    }
}

/// Official `onHelpPlayer`: queued for the owner, whose game applies it now if the owner is online.
fn send_furniture_help(world: &mut World, intent: SendFurnitureHelp) {
    let SendFurnitureHelp { ctx, owner, helper } = intent;
    let request = AddOfflineOpReq {
        uid: owner.0,
        op: Some(furniture_help_op(helper)),
        ..AddOfflineOpReq::default()
    };

    let calls = calls(world);
    let sender = calls.clone();
    calls.spawn_then(
        async move {
            sender
                .request_as(ctx.uid, owner, &OFFLINE_OP_ADD, &request)
                .await
        },
        move |cx, added| {
            let queued = help_queued(owner, added);
            if cx.world.resource::<PlayerIndex>().get(ctx.uid) != Some(ctx.player) {
                return debug!("furniture help reply for {}, who left, dropped", ctx.uid);
            }
            let root = home_root(cx.world);
            make::help_sent(cx.world, &ctx, root, owner, queued);
        },
    );
}

/// Official `onSendOfflineOpRsp` only logs a failed send.
fn help_queued(owner: Uid, added: Result<AddOfflineOpRsp, String>) -> bool {
    match added {
        Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => true,
        Ok(rsp) => {
            warn!(
                "furniture help for {owner} refused: retcode {}",
                rsp.retcode
            );
            false
        }
        Err(error) => {
            warn!("furniture help for {owner} not queued: {error}");
            false
        }
    }
}

fn furniture_help_op(helper: HelpRecord) -> OfflineOp {
    let help = FurnitureMakeHelp {
        helper_uid: helper.uid.0,
        helper_name: helper.name,
        helper_icon: helper.icon,
        time_secs: helper.time_secs,
        ..FurnitureMakeHelp::default()
    };
    OfflineOp {
        op: Some(offline_op::Op::FurnitureMakeHelp(help)),
        ..OfflineOp::default()
    }
}

/// Official `FurnitureMake::onOfflineOpExec`: the help keeps its own time, the speedup is now.
pub(crate) fn on_furniture_help(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::FurnitureMakeHelp(help)) = &op.op else {
        return Err(OfflineOpRejected("not a furniture help".to_owned()));
    };
    let now = world.resource::<WallClock>().now();
    let now_secs = u32::try_from(now.0 / 1000).unwrap_or(u32::MAX);
    let helper = HelpRecord {
        uid: Uid(help.helper_uid),
        name: help.helper_name.clone(),
        icon: help.helper_icon,
        time_secs: if help.time_secs == 0 {
            now_secs
        } else {
            help.time_secs
        },
    };
    make::apply_help(world, player, helper);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_data::{OfflineOpRow, OfflineOpSeq};
    use open_shen_protobuf::Message;
    use open_shen_types::UnixMillis;

    use std::collections::BTreeSet;

    use open_shen_ecs::world::WorldInit;
    use open_shen_proto::game::{
        FriendEnterHomeOption, FurnitureCurModuleArrangeCountNotify, HomeComfortInfoNotify,
        HomeMarkPointNotify, HomeResourceNotify, PlayerHomeCompInfoNotify,
    };
    use open_shen_resources::{HomeLevelRow, HomeTables, ResourcePack, Table};
    use open_shen_types::SceneId;
    use open_shen_world_home::{HomeLevel, HomeWeekClock};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::{LoginEpoch, OnlineEntry};
    use crate::runtime::testing::{Homes, LEVEL, big, env_on, fixture_pack, game_broker, within};
    use crate::runtime::{RuntimeConfig, RuntimeEnv, WorldHandle};
    use crate::save::offline::{self, OfflineOpHandler, OfflineOpKind, OfflineOpTable, RunStop};

    const OWNER: Uid = Uid(10001);
    const HELPER: Uid = Uid(10002);
    /// Before the apply time the test's wall clock reads.
    const HELP_SECS: u32 = 1_795_000_000;
    const HOME: WorldKey = WorldKey {
        kind: WorldKind::Home,
        owner: OWNER,
    };

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_home::PLUGIN);
        registrar.add(open_shen_feature_home::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        registrar.finish().unwrap()
    }

    fn env() -> RuntimeEnv {
        let mut env = crate::runtime::testing::env(registry());
        env.data = Arc::new(fixture_pack());
        env
    }

    /// Returns once `world` ran the calls its last input deferred.
    async fn drained(world: &WorldHandle) {
        world.run(|_| {}).await.unwrap();
    }

    /// `OWNER` online in its own big world, as login leaves it.
    async fn owner_online(env: &RuntimeEnv) -> WorldHandle {
        let world = env.directory.get_or_start(big(OWNER.0), env);
        world
            .run(|cx| {
                spawn_player(cx.world, OWNER).unwrap();
            })
            .await
            .unwrap();
        let online = OnlineEntry {
            world: world.clone(),
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: open_shen_types::AccountId(1),
            permissions: open_shen_types::PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
        };
        env.login.locator.insert(OWNER, online);
        world
    }

    /// What the login burst sends `OWNER` in a world of `kind`, with a realm in the snapshot.
    fn login_burst_in(kind: WorldKind) -> Vec<Outbound> {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_home::PLUGIN);
        registrar.add(open_shen_feature_home::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind,
            seed: 1,
            data: Arc::new(fixture_pack()),
            now: UnixMillis(1_795_003_200_000),
        };
        let preset = |world: &mut World| world.insert_resource(HomeWeekClock::default());
        let mut world = registry.new_world(&init, &preset).world;
        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        let facts = ArrangementFacts {
            module: HomeModuleId(1),
            room_scene: SceneId(2201),
            block_comfort: vec![300, 0],
            room_comfort: 450,
            ..ArrangementFacts::default()
        };
        snapshot::on_arrangement(&mut world, player, facts);
        world.resource_mut::<Outbox>().take();

        registry.run_login_burst(&mut world, player);
        world.resource_mut::<Outbox>().take()
    }

    fn of<M: TryFrom<open_shen_proto::Packet>>(sent: &[Outbound]) -> Vec<M> {
        let packets = sent.iter().map(|out| out.packet.clone());
        packets
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }

    fn position<M: TryFrom<open_shen_proto::Packet>>(sent: &[Outbound]) -> Option<usize> {
        sent.iter()
            .position(|out| M::try_from(out.packet.clone()).is_ok())
    }

    #[test]
    fn the_login_burst_outside_the_home_sends_the_basic_and_comfort_info() {
        let sent = login_burst_in(WorldKind::Big);
        let order = [
            position::<PlayerHomeCompInfoNotify>(&sent),
            position::<HomeMarkPointNotify>(&sent),
            position::<HomeBasicInfoNotify>(&sent),
            position::<HomeComfortInfoNotify>(&sent),
            position::<FurnitureCurModuleArrangeCountNotify>(&sent),
        ];
        assert!(order.iter().all(Option::is_some), "{order:?}");
        assert!(order.is_sorted(), "{order:?}");

        let [basic] = of::<HomeBasicInfoNotify>(&sent).try_into().unwrap();
        let [comfort] = of::<HomeComfortInfoNotify>(&sent).try_into().unwrap();
        let info = basic.basic_info.unwrap();
        assert_eq!((info.home_owner_uid, info.cur_module_id), (OWNER.0, 1));
        assert_eq!(info.cur_room_scene_id, 2201);
        assert_eq!(info.limited_shop_info.unwrap().uid, OWNER.0);
        let module = &comfort.module_info_list[0];
        assert_eq!(module.world_scene_block_comfort_value_list, [300, 0]);
        assert_eq!(module.room_scene_comfort_value, 450);
    }

    #[test]
    fn a_relog_inside_a_home_sends_that_homes_basic_and_comfort_info() {
        let sent = login_burst_in(WorldKind::Home);

        assert!(of::<HomeMarkPointNotify>(&sent).is_empty());
        let [basic] = of::<HomeBasicInfoNotify>(&sent).try_into().unwrap();
        let info = basic.basic_info.unwrap();
        assert_eq!(info.home_owner_uid, OWNER.0);
        assert!(info.limited_shop_info.is_some());
        assert_eq!(of::<HomeComfortInfoNotify>(&sent).len(), 1);
    }

    #[test]
    fn a_home_sends_no_scene_list_older_than_the_last_one() {
        let mut world = World::new();

        assert!(newest_scene_list(&mut world, 2));
        assert!(!newest_scene_list(&mut world, 1));
        assert!(!newest_scene_list(&mut world, 2));
        assert!(newest_scene_list(&mut world, 3));
    }

    #[tokio::test(start_paused = true)]
    async fn a_fact_sent_while_the_home_is_unloaded_reaches_the_restored_home() {
        let env = env();
        let big = env.directory.get_or_start(big(OWNER.0), &env);
        let unlocks = HomeUnlocksChanged {
            uid: OWNER,
            modules: BTreeSet::from([4]),
            suites: BTreeSet::from([31]),
            bgms: BTreeSet::new(),
        };
        big.run(move |cx| emit(cx.world, unlocks)).await.unwrap();
        drained(&big).await;

        let home = env.directory.get_or_start(HOME, &env);
        let copied = home
            .run(|cx| {
                apply_pending(cx);
                let root = home_root(cx.world).unwrap();
                cx.world.get::<HomeUnlocks>(root).cloned()
            })
            .await
            .unwrap()
            .unwrap();

        assert_eq!(copied.modules, BTreeSet::from([4]));
        assert_eq!(copied.suites, BTreeSet::from([31]));
        assert!(env.home_pending.take(OWNER).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_fact_changed_twice_while_the_home_is_unloaded_is_kept_once() {
        let env = env();
        let big = env.directory.get_or_start(big(OWNER.0), &env);
        let option = |option| FriendEnterHomeOptionChanged {
            owner: OWNER,
            option,
        };
        let (first, second) = (
            option(FriendEnterHomeOption::DIRECT),
            option(FriendEnterHomeOption::REFUSE),
        );
        big.run(move |cx| {
            emit(cx.world, first);
            emit(cx.world, second);
        })
        .await
        .unwrap();
        drained(&big).await;

        let pending = env.home_pending.take(OWNER);
        let count = pending.len();
        let home = env.directory.get_or_start(HOME, &env);
        let kept = home
            .run(move |cx| {
                pending.into_iter().for_each(|call| call(cx.world));
                let root = home_root(cx.world).unwrap();
                cx.world.get::<HomeOwnerCard>(root).unwrap().enter_option
            })
            .await
            .unwrap();

        assert_eq!(count, 1);
        assert_eq!(kept, FriendEnterHomeOption::REFUSE.0 as u32);
    }

    #[tokio::test(start_paused = true)]
    async fn add_home_exp_without_a_loaded_home_is_dropped() {
        let env = env();
        let big = owner_online(&env).await;
        let exp = AddHomeExp {
            owner: OWNER,
            exp: 60,
            reason: HomeExpReason::FurnitureMake,
        };
        big.run(move |cx| request(cx.world, exp)).await.unwrap();
        drained(&big).await;

        assert!(env.home_pending.take(OWNER).is_empty());
        let home = env.directory.get_or_start(HOME, &env);
        let level = home
            .run(|cx| {
                apply_pending(cx);
                let root = home_root(cx.world).unwrap();
                cx.world.get::<HomeLevel>(root).copied()
            })
            .await
            .unwrap();
        assert_eq!(level, Some(HomeLevel::default()));
    }

    #[tokio::test(start_paused = true)]
    async fn home_level_changed_reaches_the_owner_in_another_world() {
        let env = env();
        let big = owner_online(&env).await;
        let home = env.directory.get_or_start(HOME, &env);
        let changed = HomeLevelChanged {
            owner: OWNER,
            level: 4,
            exp: 10,
        };

        home.run(move |cx| emit(cx.world, changed)).await.unwrap();
        drained(&home).await;

        let level = within(async {
            loop {
                let level = big
                    .run(|cx| {
                        let player = cx.world.resource::<PlayerIndex>().get(OWNER).unwrap();
                        HomeSnapshot::of(cx.world, player).trust_level
                    })
                    .await
                    .unwrap();
                if level != 0 {
                    return level;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;
        assert_eq!(level, 4);
    }

    /// The fixture pack with trust ranks 9 and 10 and no other home rows.
    fn ranks_pack() -> ResourcePack {
        let rank = |level| HomeLevelRow {
            level,
            ..HomeLevelRow::default()
        };
        let mut pack = fixture_pack();
        pack.set_home(HomeTables {
            levels: Table::from_rows("levels", vec![rank(9), rank(10)]).unwrap(),
            ..HomeTables::default()
        });
        pack
    }

    /// Node's claims and dbgate's home rows served, so a home can start here.
    async fn hosting() -> (RuntimeEnv, Homes) {
        let (bus, broker) = game_broker();
        let homes = Homes::serve(&bus).await;
        let config = RuntimeConfig::default();
        let (mut env, _events) = env_on(registry(), config, broker, LoginSaveConfig::default());
        env.data = Arc::new(ranks_pack());
        (env, homes)
    }

    fn trust_level(world: &World) -> u32 {
        let player = world.resource::<PlayerIndex>().get(OWNER).unwrap();
        HomeSnapshot::of(world, player).trust_level
    }

    fn home_level(world: &World) -> Option<HomeLevel> {
        let root = home_root(world)?;
        world.get::<HomeLevel>(root).copied()
    }

    #[tokio::test(start_paused = true)]
    async fn a_gm_level_in_the_owners_home_lowers_the_home_and_the_owners_copy_once() {
        let mut env = env();
        env.data = Arc::new(ranks_pack());
        let home = env.directory.get_or_start(HOME, &env);

        let (set, copy, level, notifies) = home
            .run(|cx| {
                let player = spawn_player(cx.world, OWNER).unwrap();
                snapshot::on_level(cx.world, player, 10, 0);
                let root = home_root(cx.world).unwrap();
                cx.world
                    .entity_mut(root)
                    .insert(HomeLevel { level: 10, exp: 0 });
                cx.world.resource_mut::<Outbox>().take();

                let set = set_level_by_gm(cx.world, player, 9);
                cx.settle();

                let sent = cx.world.resource_mut::<Outbox>().take();
                let notifies = of::<HomeResourceNotify>(&sent).len();
                (set, trust_level(cx.world), home_level(cx.world), notifies)
            })
            .await
            .unwrap();

        assert_eq!(set, Ok(()));
        assert_eq!(copy, 9);
        assert_eq!(level.map(|level| level.level), Some(9));
        assert_eq!(notifies, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_gm_level_outside_the_home_lowers_the_owners_copy_at_once_and_starts_the_home() {
        let (env, _homes) = hosting().await;
        let big = owner_online(&env).await;

        let (set, copy) = big
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(OWNER).unwrap();
                let realm = ArrangementFacts {
                    module: HomeModuleId(1),
                    ..ArrangementFacts::default()
                };
                snapshot::on_arrangement(cx.world, player, realm);
                snapshot::on_level(cx.world, player, 10, 0);
                let set = set_level_by_gm(cx.world, player, 9);
                (set, trust_level(cx.world))
            })
            .await
            .unwrap();
        assert_eq!(set, Ok(()));
        assert_eq!(copy, 9);

        let level = within(async {
            loop {
                let level = match env.directory.get(HOME) {
                    Some(home) => home.run(|cx| home_level(cx.world)).await.unwrap(),
                    None => None,
                };
                if let Some(level @ HomeLevel { level: 9, .. }) = level {
                    return level;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;
        let copy = big.run(|cx| trust_level(cx.world)).await.unwrap();
        assert_eq!((level.level, copy), (9, 9));
    }

    #[tokio::test(start_paused = true)]
    async fn a_gm_level_for_a_player_with_no_realm_starts_no_home() {
        let (env, _homes) = hosting().await;
        let big = owner_online(&env).await;

        let set = big
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(OWNER).unwrap();
                set_level_by_gm(cx.world, player, 9)
            })
            .await
            .unwrap();
        drained(&big).await;

        assert_eq!(set, Err(Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME));
        assert!(env.directory.get(HOME).is_none());
    }

    fn help_op() -> OfflineOp {
        let help = FurnitureMakeHelp {
            helper_uid: HELPER.0,
            helper_name: "Friend".to_owned(),
            helper_icon: 7,
            time_secs: HELP_SECS,
            ..FurnitureMakeHelp::default()
        };
        OfflineOp {
            op: Some(offline_op::Op::FurnitureMakeHelp(help)),
            ..OfflineOp::default()
        }
    }

    #[test]
    fn the_furniture_help_kind_is_three() {
        let op = help_op();

        let field = op.encode_to_vec()[0] >> 3;

        assert_eq!(field, 3);
        let kind = OfflineOpKind::of(op.op.as_ref().unwrap());
        assert_eq!(kind, OfflineOpKind::FurnitureMakeHelp);
        assert_eq!(kind as u32, 3);
    }

    #[test]
    fn the_help_offline_op_applies_once() {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<Outbox>();
        world.insert_resource(GameData(Arc::new(fixture_pack())));
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        let player = spawn_player(&mut world, OWNER).unwrap();
        let table = OfflineOpTable::from([(
            OfflineOpKind::FurnitureMakeHelp,
            on_furniture_help as OfflineOpHandler,
        )]);
        let rows = [OfflineOpRow {
            seq: OfflineOpSeq(1),
            kind: OfflineOpKind::FurnitureMakeHelp as u32,
            payload: help_op().encode_to_vec(),
            created_at: UnixMillis(1_000),
        }];

        let mut apply = |row: &OfflineOpRow| offline::apply(&mut world, player, &table, row);
        let (cursor, first) = offline::run(OfflineOpSeq(0), &rows, &mut apply);
        let (again, second) = offline::run(cursor, &rows, &mut apply);

        assert_eq!((first, second), (RunStop::Done, RunStop::Done));
        assert_eq!((cursor, again), (OfflineOpSeq(1), OfflineOpSeq(1)));
        let [helped] = make::making(&world, player).helped_by.try_into().unwrap();
        assert_eq!(
            (helped.uid, helped.name.as_str(), helped.icon),
            (HELPER, "Friend", 7)
        );
        assert_eq!(helped.time_secs, HELP_SECS);
    }

    #[test]
    fn a_sent_help_applies_as_the_owner_s_offline_op() {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<Outbox>();
        world.insert_resource(GameData(Arc::new(fixture_pack())));
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        let player = spawn_player(&mut world, OWNER).unwrap();
        let sent = HelpRecord {
            uid: HELPER,
            name: "Friend".to_owned(),
            icon: 7,
            time_secs: HELP_SECS,
        };

        let op = furniture_help_op(sent.clone());
        on_furniture_help(&mut world, player, &op).unwrap();

        let [helped] = make::making(&world, player).helped_by.try_into().unwrap();
        assert_eq!(helped, sent);
    }
}
