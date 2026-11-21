//! Home glue: 052's home events to the owner's player side, 075's unlocks and exp to the home.

use open_shen_ecs::prelude::*;
use open_shen_feature_home::make::{self, HelpRecord};
use open_shen_feature_home::shop::{self, DjinnSpot};
use open_shen_feature_home::unlock::HomeModuleId;
use open_shen_feature_home::{
    AddHomeExp, ArrangementFacts, EnterHome, FriendEnterHomeOptionChanged, HomeCreated,
    HomeExpReason, HomeUnlocksChanged, snapshot,
};
use open_shen_proto::game::{Retcode, TryEnterHomeRsp};
use open_shen_transport::proto::{OfflineOp, offline_op};
use open_shen_types::Uid;
use open_shen_world_home::root::{HomeOwnerCard, HomeUnlocks};
use open_shen_world_home::{
    HomeArrangementChanged, HomeComfortChanged, HomeLevelChanged, HomeShopRefreshed, add_home_exp,
    home_root,
};
use tracing::{debug, warn};

use crate::runtime::{WorldKey, defer};
use crate::save::offline::OfflineOpRejected;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(arrangement_changed);
    r.on_event(comfort_changed);
    r.on_event(level_changed);
    r.on_event(shop_refreshed);
    r.on_event(home_created);
    r.on_event(unlocks_changed);
    r.on_event(friend_option_changed);
    r.on_intent(add_exp);
    r.on_intent(enter_home);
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

fn is_home_of(world: &World, owner: Uid) -> bool {
    let here = world.get_resource::<WorldOwner>();
    here.is_some_and(|here| here.kind == WorldKind::Home && here.uid == owner)
}

/// Runs `f` in the owner's loaded home world; none loaded drops it with `warn!`.
fn in_home(
    world: &mut World,
    owner: Uid,
    what: &'static str,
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
            return warn!("{what} for {owner} dropped: no home world loaded");
        };
        cx.env().login.spawn(async move {
            if let Err(error) = handle.run(move |cx| f(cx.world)).await {
                warn!("{what} for {owner} not delivered: {error}");
            }
        });
    });
}

fn arrangement_changed(world: &mut World, event: &HomeArrangementChanged) {
    let facts = ArrangementFacts {
        module: HomeModuleId(event.module_id),
        scene: event.scene_id,
        deployed: event.placed_avatars.clone(),
        suites: event.suites_with_avatar.clone(),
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
    let level = event.level;
    on_owner(world, event.owner, move |world, player| {
        snapshot::on_level(world, player, level);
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
    in_home(world, event.uid, "first home module", move |world| {
        if let Err(error) = open_shen_world_home::module::choose_first_module(world, module) {
            warn!("first home module {module} refused: {error}");
        }
    });
}

fn unlocks_changed(world: &mut World, event: &HomeUnlocksChanged) {
    let unlocks = HomeUnlocks {
        modules: event.modules.clone(),
        suites: event.suites.clone(),
        bgms: event.bgms.clone(),
    };
    in_home(world, event.uid, "home unlocks", move |world| {
        if let Some(root) = home_root(world) {
            world.entity_mut(root).insert(unlocks);
        }
    });
}

fn friend_option_changed(world: &mut World, event: &FriendEnterHomeOptionChanged) {
    let option = event.option.0 as u32;
    in_home(world, event.owner, "home friend option", move |world| {
        if let Some(root) = home_root(world)
            && let Some(mut card) = world.get_mut::<HomeOwnerCard>(root)
        {
            card.enter_option = option;
        }
    });
}

fn add_exp(world: &mut World, intent: AddHomeExp) {
    let reason = match intent.reason {
        HomeExpReason::FurnitureMake => open_shen_world_home::HomeExpReason::FurnitureMake,
    };
    let exp = u64::from(intent.exp);
    in_home(world, intent.owner, "home exp", move |world| {
        add_home_exp(world, exp, reason);
    });
}

/// Home worlds are not hosted yet, so every entry answers `HOME_NOT_SUPPORT` (agent).
fn enter_home(world: &mut World, intent: EnterHome) {
    debug!(
        "{} asked to enter the home of {}, not hosted",
        intent.uid, intent.owner
    );
    let rsp = TryEnterHomeRsp {
        retcode: Retcode::HOME_NOT_SUPPORT.0,
        target_uid: intent.owner.0,
        ..TryEnterHomeRsp::default()
    };
    send(world, Recipient::Player(intent.uid), rsp);
}

/// Official `FurnitureMake::onOfflineOpExec`: a friend's help speeds up every unfinished craft.
pub(crate) fn on_furniture_help(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::FurnitureMakeHelp(help)) = &op.op else {
        return Err(OfflineOpRejected("not a furniture help".to_owned()));
    };
    let now = world.resource::<WallClock>().now();
    let helper = HelpRecord {
        uid: Uid(help.helper_uid),
        name: help.helper_name.clone(),
        icon: help.helper_icon,
        time_secs: u32::try_from(now.0 / 1000).unwrap_or(u32::MAX),
    };
    make::apply_help(world, player, helper);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_data::{OfflineOpRow, OfflineOpSeq};
    use open_shen_protobuf::Message;
    use open_shen_transport::proto::FurnitureMakeHelp;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::runtime::testing::fixture_pack;
    use crate::save::offline::{self, OfflineOpHandler, OfflineOpKind, OfflineOpTable, RunStop};

    const OWNER: Uid = Uid(10001);
    const HELPER: Uid = Uid(10002);

    fn help_op() -> OfflineOp {
        let help = FurnitureMakeHelp {
            helper_uid: HELPER.0,
            helper_name: "Friend".to_owned(),
            helper_icon: 7,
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
    }
}
