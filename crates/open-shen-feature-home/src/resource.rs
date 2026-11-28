//! The realm currency jar and companionship exp: lazy accrual by whole intervals up to a cap.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::fetter;
use open_shen_player_core::basic;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, HomeResource, HomeResourceNotify, HomeResourceTakeFetterExpReq,
    HomeResourceTakeFetterExpRsp, HomeResourceTakeHomeCoinReq, HomeResourceTakeHomeCoinRsp,
    Retcode,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType};
use tracing::warn;

use crate::snapshot::HomeSnapshot;
use crate::{OPEN_STATE, OPEN_STATE_AVATAR, now_secs, send_to, watchers};

pub(crate) const REALM_CURRENCY: ItemId = ItemId(204);
const INTERVAL: &str = "CONST_VALUE_HOME_RESOURCE_PRODUCE_INTERVAL";
const BASE_VALUE: &str = "CONST_VALUE_HOME_RESOURCE_BASE_VALUE";

/// Official `HomeResource::Resource`; nothing accrues until its open state starts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accrual {
    pub stored: u32,
    pub last_secs: u32,
    pub started: bool,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RealmResources {
    pub coin: Accrual,
    pub fetter: Accrual,
}

#[derive(Component)]
struct ResourceTimer(TimerId);

/// One resource's rate per interval, interval in seconds and store cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Terms {
    pub rate: u32,
    pub interval: u32,
    pub cap: u32,
}

/// Official `Resource::update`: whole intervals only, and a full store keeps no time.
pub fn accrue(acc: &mut Accrual, terms: Terms, now: u32) {
    if !acc.started {
        return;
    }
    if acc.stored < terms.cap && terms.interval > 0 {
        let elapsed = now.saturating_sub(acc.last_secs);
        let intervals = elapsed / terms.interval;
        if intervals > 0 {
            acc.last_secs += intervals * terms.interval;
            let gained = intervals.saturating_mul(terms.rate);
            acc.stored = acc.stored.saturating_add(gained).min(terms.cap);
        }
    } else if acc.stored >= terms.cap {
        acc.stored = terms.cap;
        acc.last_secs = now;
    }
}

/// Official `takeAndRefresh`: a store taken from full restarts its interval now.
pub fn take_all(acc: &mut Accrual, cap: u32, now: u32) -> u32 {
    let taken = std::mem::take(&mut acc.stored);
    if taken >= cap {
        acc.last_secs = now;
    }
    taken
}

/// Official `getNextRefreshTime`; `u32::MAX` while full.
pub fn next_refresh(acc: &Accrual, terms: Terms) -> u32 {
    if acc.stored >= terms.cap {
        return u32::MAX;
    }
    acc.last_secs.saturating_add(terms.interval)
}

pub fn resources(world: &World, player: Entity) -> RealmResources {
    world
        .get::<RealmResources>(player)
        .copied()
        .unwrap_or_default()
}

/// The coin and fetter terms from the current comfort level and trust rank.
pub fn terms(world: &World, player: Entity) -> (Terms, Terms) {
    let data = world.resource::<GameData>().0.clone();
    let snapshot = HomeSnapshot::of(world, player);
    let consts = &data.item().const_values;
    let home = data.home();
    let comfort = home
        .comfort_levels
        .iter()
        .filter(|row| row.comfort <= snapshot.max_comfort())
        .max_by_key(|row| row.comfort);
    let level = home.levels.get(snapshot.level());
    let coin = Terms {
        rate: comfort.map_or(0, |row| row.home_coin_produce_rate),
        interval: consts.u32_at(INTERVAL, 0).unwrap_or(0),
        cap: level.map_or(0, |row| row.home_coin_store_limit),
    };
    let fetter = Terms {
        rate: comfort.map_or(0, |row| row.companionship_exp_produce_rate),
        interval: consts.u32_at(INTERVAL, 1).unwrap_or(0),
        cap: level.map_or(0, |row| row.home_fetter_exp_store_limit),
    };
    (coin, fetter)
}

/// Official `updateHomeResource` then `checkAndSetNextTimer`.
pub fn refresh(world: &mut World, player: Entity) {
    let Some(mut res) = world.get::<RealmResources>(player).copied() else {
        return;
    };
    let (coin, fetter) = terms(world, player);
    let now = now_secs(world);
    accrue(&mut res.coin, coin, now);
    accrue(&mut res.fetter, fetter, now);
    world.entity_mut(player).insert(res);
    arm_timer(world, player, res, (coin, fetter), now);
}

fn arm_timer(
    world: &mut World,
    player: Entity,
    res: RealmResources,
    (coin, fetter): (Terms, Terms),
    now: u32,
) {
    if let Some(ResourceTimer(old)) = world.entity_mut(player).take::<ResourceTimer>() {
        cancel(world, old);
    }
    let next = [(res.coin, coin), (res.fetter, fetter)]
        .into_iter()
        .filter(|(acc, _)| acc.started)
        .map(|(acc, terms)| next_refresh(&acc, terms))
        .min()
        .unwrap_or(u32::MAX);
    // Official arms only when now < next; a zero interval would otherwise fire every second.
    if next == u32::MAX || next <= now {
        return;
    }
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(u64::from(next - now)),
        repeat: Repeat::Once,
        owner: player,
        callback: timer_fired,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(ResourceTimer(id));
        }
        Err(error) => warn!("home resource timer not scheduled: {error}"),
    }
}

/// Each store keeps the time to its next interval, as the rewound timer does, and is sent again.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    let mut stores = world.query::<(Entity, &mut RealmResources)>();
    let mut moved = Vec::new();
    for (player, mut res) in stores.iter_mut(world) {
        if !res.coin.started && !res.fetter.started {
            continue;
        }
        let res = &mut *res;
        for acc in [&mut res.coin, &mut res.fetter] {
            acc.last_secs = acc.last_secs.saturating_sub(back);
        }
        moved.push(player);
    }

    for player in moved {
        refresh(world, player);
        notify(world, player);
    }
}

/// Official `HomeResource::onTimer`.
fn timer_fired(world: &mut World, fired: Fired) {
    world.entity_mut(fired.owner).remove::<ResourceTimer>();
    refresh(world, fired.owner);
    notify(world, fired.owner);
}

fn resource_proto(acc: Accrual, terms: Terms) -> HomeResource {
    HomeResource {
        next_refresh_time: next_refresh(&acc, terms),
        store_value: acc.stored,
        store_limit: terms.cap,
        ..HomeResource::default()
    }
}

pub(crate) fn notify(world: &mut World, player: Entity) {
    let res = resources(world, player);
    let (coin, fetter) = terms(world, player);
    let notify = HomeResourceNotify {
        home_coin: Some(resource_proto(res.coin, coin)),
        fetter_exp: Some(resource_proto(res.fetter, fetter)),
        ..HomeResourceNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `onHomeStateOpen` and `onHomeAvatarStateOpen`.
pub(crate) fn on_open_state(world: &mut World, player: Entity, id: OpenStateId) {
    let now = now_secs(world);
    let mut res = resources(world, player);
    if id == OPEN_STATE && !res.coin.started {
        let data = world.resource::<GameData>().0.clone();
        let base = data.item().const_values.u32(BASE_VALUE).unwrap_or(0);
        res.coin = Accrual {
            stored: base,
            last_secs: now,
            started: true,
        };
    } else if id == OPEN_STATE_AVATAR && !res.fetter.started {
        res.fetter = Accrual {
            stored: 0,
            last_secs: now,
            started: true,
        };
    } else {
        return;
    }
    world.entity_mut(player).insert(res);
    refresh(world, player);
    notify(world, player);
}

/// A pot opened while this plugin was off never saw its open state change.
pub(crate) fn start_open(world: &mut World, player: Entity) {
    for id in [OPEN_STATE, OPEN_STATE_AVATAR] {
        if basic::is_open(world, player, id) {
            on_open_state(world, player, id);
        }
    }
}

/// Official `isInHomeWorld`: any home world, a friend's included.
fn in_a_home_world(world: &World) -> bool {
    let owner = world.get_resource::<WorldOwner>();
    owner.is_some_and(|owner| owner.kind == WorldKind::Home)
}

/// Official `onTakeHomeCoin`: all or nothing, as `checkAddItem` refuses a partial grant.
pub fn take_coin(world: &mut World, player: Entity) -> Result<HomeResource, Retcode> {
    if !in_a_home_world(world) {
        return Err(Retcode::FAIL);
    }
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    refresh(world, player);
    let mut res = resources(world, player);
    if res.coin.stored == 0 {
        return Err(Retcode::FAIL);
    }
    let coin = [ItemCount {
        item: REALM_CURRENCY,
        count: res.coin.stored,
    }];
    let reason = ActionReason::limited(
        ActionReasonType::HOME_COIN_COLLECT,
        ItemLimitType::HOME_RESOURCE,
    );
    item::check_grant(world, player, &coin, reason)?;
    let (terms, _) = terms(world, player);
    take_all(&mut res.coin, terms.cap, now_secs(world));
    world.entity_mut(player).insert(res);
    item::grant(world, player, &coin, reason);
    refresh(world, player);
    // Not official: the 7.2 Trust Rank page reads only the last notify, never the reply.
    notify(world, player);

    Ok(resource_proto(res.coin, terms))
}

/// Official `onTakeFetterExp`: every deployed companion gets the whole store, none loses it.
pub fn take_fetter(world: &mut World, player: Entity) -> Result<HomeResource, Retcode> {
    if !in_a_home_world(world) {
        return Err(Retcode::FAIL);
    }
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    refresh(world, player);
    let mut res = resources(world, player);
    if res.fetter.stored == 0 {
        return Err(Retcode::FAIL);
    }
    let deployed = HomeSnapshot::of(world, player).deployed;
    let (_, terms) = terms(world, player);
    let exp = take_all(&mut res.fetter, terms.cap, now_secs(world));
    world.entity_mut(player).insert(res);
    fetter::add_exp_for(world, player, &deployed, exp);
    watchers::fetter_taken(world, player);
    refresh(world, player);
    // Not official: the 7.2 Trust Rank page reads only the last notify, never the reply.
    notify(world, player);

    Ok(resource_proto(res.fetter, terms))
}

pub(crate) fn on_take_coin(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeResourceTakeHomeCoinReq,
) -> HomeResourceTakeHomeCoinRsp {
    match take_coin(world, ctx.player) {
        Ok(home_coin) => HomeResourceTakeHomeCoinRsp {
            home_coin: Some(home_coin),
            ..HomeResourceTakeHomeCoinRsp::default()
        },
        Err(retcode) => HomeResourceTakeHomeCoinRsp {
            retcode: retcode.0,
            ..HomeResourceTakeHomeCoinRsp::default()
        },
    }
}

pub(crate) fn on_take_fetter(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeResourceTakeFetterExpReq,
) -> HomeResourceTakeFetterExpRsp {
    match take_fetter(world, ctx.player) {
        Ok(fetter_exp) => HomeResourceTakeFetterExpRsp {
            fetter_exp: Some(fetter_exp),
            ..HomeResourceTakeFetterExpRsp::default()
        },
        Err(retcode) => HomeResourceTakeFetterExpRsp {
            retcode: retcode.0,
            ..HomeResourceTakeFetterExpRsp::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::{self, AvatarFetter};
    use open_shen_proto::game::AvatarFetterDataNotify;
    use open_shen_types::{AvatarId, SceneId};

    use super::*;
    use crate::snapshot::{self, ArrangementFacts};
    use crate::testing::*;
    use crate::unlock::HomeModuleId;

    const TERMS: Terms = Terms {
        rate: 4,
        interval: 3600,
        cap: 20,
    };

    fn started(stored: u32, last_secs: u32) -> Accrual {
        Accrual {
            stored,
            last_secs,
            started: true,
        }
    }

    #[test]
    fn accrual_counts_only_whole_intervals() {
        let mut acc = started(0, 1000);

        accrue(&mut acc, TERMS, 1000 + 2 * 3600 + 1800);

        assert_eq!(acc, started(8, 1000 + 2 * 3600));
        assert_eq!(next_refresh(&acc, TERMS), 1000 + 3 * 3600);
    }

    #[test]
    fn accrual_stops_at_the_store_cap() {
        let mut acc = started(0, 0);

        accrue(&mut acc, TERMS, 100 * 3600);

        assert_eq!(acc.stored, TERMS.cap);
        assert_eq!(next_refresh(&acc, TERMS), u32::MAX);
    }

    #[test]
    fn time_spent_full_is_not_banked() {
        let mut acc = started(0, 0);
        accrue(&mut acc, TERMS, 100 * 3600);
        accrue(&mut acc, TERMS, 101 * 3600);

        let taken = take_all(&mut acc, TERMS.cap, 101 * 3600 + 10);
        accrue(&mut acc, TERMS, 102 * 3600);

        assert_eq!(taken, TERMS.cap);
        assert_eq!(acc.stored, 0);
        accrue(&mut acc, TERMS, 102 * 3600 + 10);
        assert_eq!(acc.stored, TERMS.rate);
    }

    #[test]
    fn an_unstarted_store_never_accrues() {
        let mut acc = Accrual::default();

        accrue(&mut acc, TERMS, 100 * 3600);

        assert_eq!(acc, Accrual::default());
    }

    #[test]
    fn a_rate_change_applies_the_old_rate_up_to_now() {
        let mut acc = started(0, 0);
        let faster = Terms { rate: 8, ..TERMS };

        accrue(&mut acc, TERMS, 2 * 3600);
        accrue(&mut acc, faster, 3 * 3600);

        assert_eq!(acc.stored, 2 * 4 + 8);
    }

    #[test]
    fn a_clock_set_back_keeps_the_jar_its_interval_and_resends_it() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        let opened = harness.now_secs();
        harness.sent();

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(
            &mut harness.world,
            now.saturating_sub(Duration::from_secs(1800)),
        );
        harness.settle();
        let [resent] = harness.sent_of::<HomeResourceNotify>().try_into().unwrap();
        harness.advance_secs(HOUR_SECS);

        let next = resent.home_coin.unwrap().next_refresh_time;
        assert_eq!(next, opened - 1800 + HOUR_SECS as u32);
        let res = resources(&harness.world, harness.player);
        assert_eq!(res.coin.stored, COIN_BASE + COIN_RATE[0]);
    }

    #[test]
    fn opening_the_pot_seeds_the_jar_with_the_base_value() {
        let mut harness = Harness::new();

        harness.open(crate::OPEN_STATE);

        let res = resources(&harness.world, harness.player);
        assert_eq!(res.coin, started(COIN_BASE, harness.now_secs()));
        assert!(!res.fetter.started);
    }

    #[test]
    fn taking_coin_grants_the_whole_store_and_empties_it() {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE);
        harness.advance_secs(HOUR_SECS);

        let taken = take_coin(&mut harness.world, harness.player).unwrap();

        assert_eq!(harness.count(REALM_CURRENCY), COIN_BASE + COIN_RATE[0]);
        assert_eq!(taken.store_value, 0);
        assert_eq!(taken.store_limit, COIN_CAP[0]);
        let empty = take_coin(&mut harness.world, harness.player);
        assert_eq!(empty, Err(Retcode::FAIL));
    }

    #[test]
    fn each_take_resends_the_emptied_store_in_a_resource_notify() {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE);
        harness.open(crate::OPEN_STATE_AVATAR);
        harness.advance_secs(HOUR_SECS);
        harness.sent();

        take_coin(&mut harness.world, harness.player).unwrap();
        let after_coin = harness.sent_of::<HomeResourceNotify>();
        take_fetter(&mut harness.world, harness.player).unwrap();
        let after_fetter = harness.sent_of::<HomeResourceNotify>();

        let stored = |notify: &HomeResourceNotify| {
            let coin = notify.home_coin.as_ref().unwrap();
            let fetter = notify.fetter_exp.as_ref().unwrap();
            (coin.store_value, coin.store_limit, fetter.store_value)
        };
        assert_eq!(after_coin.len(), 1);
        let (coin, cap, fetter) = stored(&after_coin[0]);
        assert_eq!((coin, cap), (0, COIN_CAP[0]));
        assert!(fetter > 0);

        assert_eq!(after_fetter.len(), 1);
        assert_eq!(stored(&after_fetter[0]), (0, COIN_CAP[0], 0));
    }

    #[test]
    fn obtained_realm_currency_moves_the_home_coin_watcher() {
        let mut harness = Harness::new();
        let config = open_shen_player_watcher::WatcherConfig {
            trigger: open_shen_resources::TypeName::Known(
                open_shen_resources::WatcherTriggerType::HomeCoin,
            ),
            params: ["", "", "", "", ""].map(Box::from),
            progress: 1000,
        };
        let id = open_shen_player_watcher::WatcherId::new(
            open_shen_player_watcher::WatcherKind::Achievement,
            1,
        );
        open_shen_player_watcher::add(&mut harness.world, harness.player, id, &config);

        harness.give(REALM_CURRENCY, 30);
        harness.give(PINE, 5);

        let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
        assert_eq!(progress.unwrap().cur, 30);
    }

    #[test]
    fn taking_coin_before_the_pot_opens_is_refused() {
        let mut harness = Harness::at_home();

        let result = take_coin(&mut harness.world, harness.player);

        assert_eq!(result, Err(Retcode::OPEN_STATE_NOT_OPEN));
    }

    #[test]
    fn taking_either_store_outside_a_home_world_is_refused() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        harness.open(crate::OPEN_STATE_AVATAR);
        harness.advance_secs(HOUR_SECS);

        let coin = take_coin(&mut harness.world, harness.player);
        let fetter = take_fetter(&mut harness.world, harness.player);

        assert_eq!(coin, Err(Retcode::FAIL));
        assert_eq!(fetter, Err(Retcode::FAIL));
        assert_eq!(harness.count(REALM_CURRENCY), 0);

        let res = resources(&harness.world, harness.player);
        assert!(res.coin.stored > 0);
        assert!(res.fetter.stored > 0);
    }

    #[test]
    fn taking_fetter_exp_gives_each_deployed_companion_the_whole_store() {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE);
        harness.open(crate::OPEN_STATE_AVATAR);
        let facts = ArrangementFacts {
            module: HomeModuleId(FREE_MODULE),
            scene: SceneId(2001),
            deployed: vec![COMPANION, RETURNER],
            ..ArrangementFacts::default()
        };
        snapshot::on_arrangement(&mut harness.world, harness.player, facts);
        harness.advance_secs(3 * HOUR_SECS);
        harness.sent();

        let taken = take_fetter(&mut harness.world, harness.player).unwrap();

        assert_eq!(taken.store_value, 0);
        let exp = |id: AvatarId| {
            let avatar = avatar::by_id(&harness.world, harness.player, id).unwrap();
            harness.world.get::<AvatarFetter>(avatar).unwrap().exp
        };
        assert_eq!(
            (exp(COMPANION), exp(RETURNER)),
            (3 * FETTER_RATE, 3 * FETTER_RATE)
        );
        assert_eq!(harness.sent_of::<AvatarFetterDataNotify>().len(), 1);
    }

    #[test]
    fn taking_fetter_exp_with_nobody_deployed_loses_the_store() {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE);
        harness.open(crate::OPEN_STATE_AVATAR);
        harness.advance_secs(HOUR_SECS);

        let taken = take_fetter(&mut harness.world, harness.player).unwrap();

        assert_eq!(taken.store_value, 0);
        assert_eq!(resources(&harness.world, harness.player).fetter.stored, 0);
    }

    #[test]
    fn a_pot_opened_without_its_jar_starts_it_on_spawn() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        harness.open(crate::OPEN_STATE_AVATAR);
        harness
            .world
            .entity_mut(harness.player)
            .remove::<RealmResources>();

        crate::on_spawned(&mut harness.world, harness.player);

        let res = resources(&harness.world, harness.player);
        assert_eq!(res.coin, started(COIN_BASE, harness.now_secs()));
        assert_eq!(res.fetter, started(0, harness.now_secs()));
    }

    #[test]
    fn a_refresh_already_due_arms_no_timer() {
        let mut harness = Harness::new();
        let res = RealmResources {
            coin: started(0, harness.now_secs()),
            ..RealmResources::default()
        };
        let no_interval = Terms {
            interval: 0,
            ..TERMS
        };

        let now = harness.now_secs();
        arm_timer(
            &mut harness.world,
            harness.player,
            res,
            (no_interval, no_interval),
            now,
        );

        assert!(harness.world.get::<ResourceTimer>(harness.player).is_none());
    }
}
