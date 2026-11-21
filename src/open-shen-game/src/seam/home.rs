//! Home glue: 052's home events to the owner's player side, 075's unlocks and exp to the home.

use open_shen_ecs::prelude::*;
use open_shen_feature_home::shop::{self, DjinnSpot};
use open_shen_feature_home::unlock::HomeModuleId;
use open_shen_feature_home::{
    AddHomeExp, ArrangementFacts, EnterHome, FriendEnterHomeOptionChanged, HomeCreated,
    HomeExpReason, HomeSnapshot, HomeUnlocksChanged, snapshot,
};
use open_shen_proto::game::{Retcode, TryEnterHomeRsp};
use open_shen_types::Uid;
use open_shen_world_home::root::{HomeOwnerCard, HomeUnlocks};
use open_shen_world_home::{
    HomeArrangementChanged, HomeComfortChanged, HomeLevelChanged, HomeShopRefreshed, add_home_exp,
    home_root,
};
use tracing::{debug, warn};

use crate::runtime::{WorldKey, defer};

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
        suites: event
            .suites_with_avatar
            .iter()
            .map(|&(suite, _)| suite)
            .collect(),
    };
    on_owner(world, event.owner, move |world, player| {
        snapshot::on_arrangement(world, player, facts);
    });
}

/// The owner's current realm picks its entry; before any layout is known nothing is stored.
fn comfort_changed(world: &mut World, event: &HomeComfortChanged) {
    let modules = event.modules.clone();
    on_owner(world, event.owner, move |world, player| {
        let Some(module) = HomeSnapshot::of(world, player).cur_module else {
            return debug!("comfort before any home layout, dropped");
        };
        if let Some(entry) = modules.iter().find(|entry| entry.module_id == module.0) {
            snapshot::on_comfort(world, player, module, entry.comfort);
        }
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
