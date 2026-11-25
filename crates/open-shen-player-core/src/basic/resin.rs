use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, BuyResinReq, BuyResinRsp, ResinChangeNotify, Retcode,
};
use open_shen_resources::ConstValues;
use open_shen_types::{ItemCount, ItemId, UnixMillis};
use tracing::error;

use super::open_state::OpenStateId;
use super::props::{self, is_open};
use crate::avatar;
use crate::event::{PlayerEvent, PlayerEventKind};
use crate::item::{
    Cost, Currency, ItemHistory, add_to_stack, check_cost, check_grant, count, grant, pay,
};

/// The official resin proxy's open state; the 7.2 row opens by default.
pub const OPEN_STATE_RESIN: OpenStateId = OpenStateId(45);

/// The regen state of original resin; the count itself is item 106 in the item map.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResinRecord {
    pub next_add_at: Option<UnixMillis>,
    pub bought_today: u32,
}

/// `CONST_VALUE_RESIN_PARAM`: hard max, regen cap, minutes per point, amount bought, prices.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct ResinRules {
    pub hard_max: u32,
    pub regen_cap: u32,
    pub regen_every: Duration,
    pub buy_amount: u32,
    /// Primogems per purchase of the day, in order.
    pub buy_costs: Vec<u32>,
}

const RESIN_PARAM: &str = "CONST_VALUE_RESIN_PARAM";

impl Default for ResinRules {
    fn default() -> Self {
        Self {
            hard_max: 2000,
            regen_cap: 200,
            regen_every: Duration::from_secs(8 * 60),
            buy_amount: 60,
            buy_costs: vec![50, 100, 100, 150, 200, 200],
        }
    }
}

impl ResinRules {
    /// `None` unless all five slots parse; the prices slot is `"50,100,..."`.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let prices = consts.get(RESIN_PARAM)?.get(4)?;
        let buy_costs = prices
            .split(',')
            .map(|price| price.trim().parse().ok())
            .collect::<Option<Vec<u32>>>()?;
        Some(Self {
            hard_max: consts.u32_at(RESIN_PARAM, 0)?,
            regen_cap: consts.u32_at(RESIN_PARAM, 1)?,
            regen_every: Duration::from_secs(u64::from(consts.u32_at(RESIN_PARAM, 2)?) * 60),
            buy_amount: consts.u32_at(RESIN_PARAM, 3)?,
            buy_costs,
        })
    }
}

/// `ResinChangeNotify` carries Unix seconds.
fn unix_secs(at: UnixMillis) -> u32 {
    u32::try_from(at.0 / 1000).unwrap_or(u32::MAX)
}

/// Resin after catching up to `now`, and the next deadline; at or over the cap nothing regens.
pub fn regen(
    value: u32,
    next_add_at: Option<UnixMillis>,
    now: UnixMillis,
    rules: &ResinRules,
) -> (u32, Option<UnixMillis>) {
    if value >= rules.regen_cap {
        return (value, None);
    }
    let Some(at) = next_add_at else {
        return (value, Some(now.saturating_add(rules.regen_every)));
    };
    let mut at = within_one_regen(at, now, rules);
    let mut value = value;
    while at <= now && value < rules.regen_cap {
        value += 1;
        at = at.saturating_add(rules.regen_every);
    }
    let next = (value < rules.regen_cap).then_some(at);
    (value, next)
}

/// A deadline over one regen away was set before the admin clock went back; it waits one regen.
fn within_one_regen(at: UnixMillis, now: UnixMillis, rules: &ResinRules) -> UnixMillis {
    at.min(now.saturating_add(rules.regen_every))
}

/// Runtime only: the regen timer at `ResinRecord.next_add_at`.
#[derive(Component)]
struct ResinTimer(TimerId);

const RESIN: ItemId = Currency::Resin.item_id();

/// Official `onAddValue`, `onSubValue` and `onResinChange`; 055 calls it on every resin change.
pub fn on_changed(world: &mut World, player: Entity) {
    if world.get::<ResinRecord>(player).is_none() {
        return;
    }
    follow_count(world, player);
    props::flush_prop_notifies(world, player);
    send_change(world, player);
}

/// The deadline and timer the held resin calls for, nothing sent.
fn follow_count(world: &mut World, player: Entity) {
    let rules = world.resource::<ResinRules>().clone();
    let now = world.resource::<WallClock>().now();
    let value = count(world, player, RESIN);
    let Some(record) = world.get::<ResinRecord>(player).copied() else {
        return;
    };
    let next_add_at = match record.next_add_at {
        _ if value >= rules.regen_cap => None,
        None if is_open(world, player, OPEN_STATE_RESIN) => {
            Some(now.saturating_add(rules.regen_every))
        }
        kept => kept.map(|at| within_one_regen(at, now, &rules)),
    };
    if next_add_at != record.next_add_at {
        let mut record = world.get_mut::<ResinRecord>(player).expect("checked above");
        record.next_add_at = next_add_at;
    }
    reschedule(world, player, next_add_at, now);
}

/// Also the login burst's, since 031's silent stage drops the one the `Spawned` catch-up sent.
pub(crate) fn send_change(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let Some(record) = world.get::<ResinRecord>(player).copied() else {
        return;
    };
    let notify = ResinChangeNotify {
        cur_value: count(world, player, RESIN),
        next_add_timestamp: record.next_add_at.map_or(0, unix_secs),
        cur_buy_count: record.bought_today,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `onLogin`: the offline regen first, then the timer again, since timers do not persist.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    recover(world, player);
}

/// The timer was rewound with the clock but the deadline was not; both follow the new clock now.
pub(crate) fn on_clock_rewound(world: &mut World, _: &WallClockRewound) {
    let mut players = world.query_filtered::<Entity, With<ResinRecord>>();
    let players: Vec<Entity> = players.iter(world).collect();
    for player in players {
        on_changed(world, player);
    }
}

fn on_timer(world: &mut World, fired: Fired) {
    recover(world, fired.owner);
}

/// Grants what `regen` gained since the deadline; the grant's `on_changed` sends and reschedules.
fn recover(world: &mut World, player: Entity) {
    let rules = world.resource::<ResinRules>().clone();
    let now = world.resource::<WallClock>().now();
    let Some(record) = world.get::<ResinRecord>(player).copied() else {
        return;
    };
    // Official `onRefresh` drops the deadline while closed; `onLogin` keeps it, we drop it too.
    if !is_open(world, player, OPEN_STATE_RESIN) {
        if record.next_add_at.is_some() {
            let mut record = world.get_mut::<ResinRecord>(player).expect("checked above");
            record.next_add_at = None;
        }
        on_changed(world, player);
        return;
    }

    let value = count(world, player, RESIN);
    let (regened, next_add_at) = regen(value, record.next_add_at, now, &rules);
    if next_add_at != record.next_add_at {
        let mut record = world.get_mut::<ResinRecord>(player).expect("checked above");
        record.next_add_at = next_add_at;
    }
    if regened == value {
        on_changed(world, player);
        return;
    }
    let gained = [ItemCount {
        item: RESIN,
        count: regened - value,
    }];
    let report = grant(
        world,
        player,
        &gained,
        ActionReasonType::AUTO_RECOVER.into(),
    );
    // A lost grant skips `on_changed`, which would leave no timer running.
    if !report.obtained.iter().any(|item| item.item_id == RESIN) {
        on_changed(world, player);
    }
}

/// Official `PlayerItemComp::onOpenStateChange`, which reacts to the resin state opening only.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if let PlayerEventKind::OpenStateChanged { id, value } = event.kind
        && id == OPEN_STATE_RESIN
        && value != 0
    {
        on_opened(world, event.player);
    }
}

/// Official `AutoRecoverItemProxy::onOpenStateChange`: the regen cap as a gift, if it fits.
fn on_opened(world: &mut World, player: Entity) {
    let rules = world.resource::<ResinRules>().clone();
    if count(world, player, RESIN).saturating_add(rules.regen_cap) > rules.hard_max {
        return;
    }
    // Official gives it during `onLogin`, so it rides in the login data; ours is the born burst.
    if avatar::count(world, player) == 0 {
        if add_to_stack(world, player, RESIN, rules.regen_cap) {
            let mut entity = world.entity_mut(player);
            entity
                .entry::<ItemHistory>()
                .or_default()
                .into_mut()
                .0
                .insert(RESIN);
            follow_count(world, player);
        }
        return;
    }

    let gift = [ItemCount {
        item: RESIN,
        count: rules.regen_cap,
    }];
    grant(world, player, &gift, ActionReasonType::QUEST_REWARD.into());
}

fn reschedule(world: &mut World, player: Entity, at: Option<UnixMillis>, now: UnixMillis) {
    if let Some(ResinTimer(id)) = world.entity_mut(player).take::<ResinTimer>() {
        cancel(world, id);
    }
    let Some(at) = at else {
        return;
    };
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: at.saturating_since(now),
        repeat: Repeat::Once,
        owner: player,
        callback: on_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(ResinTimer(id));
        }
        Err(error) => error!("resin timer for {player} not scheduled: {error}"),
    }
}

/// Today's next purchase in primogems; the 7.2 primogem claim pays this in place of buying.
pub fn purchase_price(world: &World, player: Entity) -> Result<ItemCount, Retcode> {
    let bought = world
        .get::<ResinRecord>(player)
        .map_or(0, |record| record.bought_today);
    let rules = world.resource::<ResinRules>();
    let Some(&price) = usize::try_from(bought)
        .ok()
        .and_then(|bought| rules.buy_costs.get(bought))
    else {
        return Err(Retcode::RESIN_BOUGHT_COUNT_EXCEEDED);
    };

    Ok(ItemCount {
        item: Currency::Primogem.item_id(),
        count: price,
    })
}

/// A 7.2 primogem claim spends today's next purchase, so the client's count moves on.
pub fn count_purchase(world: &mut World, player: Entity) {
    if let Some(mut record) = world.get_mut::<ResinRecord>(player) {
        record.bought_today += 1;
    }
    send_change(world, player);
}

/// Official `buyOnce`; the resin held after the purchase.
pub fn buy(world: &mut World, player: Entity) -> Result<u32, Retcode> {
    if !is_open(world, player, OPEN_STATE_RESIN) {
        return Err(Retcode::RESIN_OPENSTATE_OFF);
    }
    let price = purchase_price(world, player)?;
    let reason = ActionReasonType::BUY_RESIN;
    let token = check_cost(world, player, &Cost(vec![price]), reason)?;
    let bought_resin = [ItemCount {
        item: RESIN,
        count: world.resource::<ResinRules>().buy_amount,
    }];
    check_grant(world, player, &bought_resin, reason.into())?;
    pay(world, token);
    if let Some(mut record) = world.get_mut::<ResinRecord>(player) {
        record.bought_today += 1;
    }
    grant(world, player, &bought_resin, reason.into());
    Ok(count(world, player, RESIN))
}

/// Official `onBuyResinReq`: the resin held goes back on success only.
pub(crate) fn on_buy_resin(world: &mut World, ctx: &HandlerCtx, _: BuyResinReq) -> BuyResinRsp {
    match buy(world, ctx.player) {
        Ok(cur_value) => BuyResinRsp {
            cur_value,
            ..Default::default()
        },
        Err(retcode) => BuyResinRsp {
            retcode: retcode.0,
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::basic::guid::GuidSeq;
    use crate::basic::open_state::{self, OpenStates};
    use crate::basic::testing::{Harness, NOW};
    use crate::event::PlayerEventKind;
    use crate::team::tests::born;

    const MINUTE: u64 = 60_000;
    const START: UnixMillis = UnixMillis(1_000_000);

    fn at(minutes: u64) -> UnixMillis {
        UnixMillis(START.0 + minutes * MINUTE)
    }

    #[test]
    fn regen_adds_one_per_interval_and_stops_at_the_cap() {
        let rules = ResinRules::default();
        assert_eq!(regen(10, Some(at(8)), at(7), &rules), (10, Some(at(8))));
        assert_eq!(regen(10, Some(at(8)), at(8), &rules), (11, Some(at(16))));
        assert_eq!(regen(10, Some(at(8)), at(23), &rules), (12, Some(at(24))));
        assert_eq!(regen(10, Some(at(8)), at(24), &rules), (13, Some(at(32))));
        assert_eq!(regen(199, Some(at(8)), at(100), &rules), (200, None));
    }

    #[test]
    fn regen_after_eight_hours_offline_adds_sixty() {
        let rules = ResinRules::default();
        let (value, next) = regen(20, Some(at(8)), at(8 * 60 + 7), &rules);
        assert_eq!(value, 80);
        assert_eq!(next, Some(at(8 * 61)));
    }

    #[test]
    fn a_deadline_set_before_the_clock_went_back_waits_one_regen_from_now() {
        let rules = ResinRules::default();
        let week_ahead = at(7 * 24 * 60);
        assert_eq!(
            regen(10, Some(week_ahead), at(0), &rules),
            (10, Some(at(8)))
        );
        assert_eq!(
            regen(10, Some(week_ahead), at(8), &rules),
            (10, Some(at(16)))
        );
    }

    #[test]
    fn resin_over_the_cap_never_regens() {
        let rules = ResinRules::default();
        assert_eq!(regen(200, None, at(1_000), &rules), (200, None));
        assert_eq!(regen(1_500, Some(at(8)), at(1_000), &rules), (1_500, None));
    }

    #[test]
    fn spending_below_the_cap_starts_a_deadline() {
        let rules = ResinRules::default();
        assert_eq!(regen(180, None, at(0), &rules), (180, Some(at(8))));
    }

    const PRIMOGEM: ItemId = Currency::Primogem.item_id();

    fn give(harness: &mut Harness, item: ItemId, count: u32) {
        let player = harness.player;
        let items = [ItemCount { item, count }];
        grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::GM.into(),
        );
    }

    fn record(harness: &Harness) -> ResinRecord {
        *harness.world.get::<ResinRecord>(harness.player).unwrap()
    }

    fn no_timer(harness: &Harness) -> bool {
        harness.world.get::<ResinTimer>(harness.player).is_none()
    }

    fn resin(harness: &Harness) -> u32 {
        count(&harness.world, harness.player, RESIN)
    }

    fn after(minutes: u64) -> UnixMillis {
        UnixMillis(NOW.0 + minutes * MINUTE)
    }

    fn secs(at: UnixMillis) -> u32 {
        u32::try_from(at.0 / 1000).unwrap()
    }

    fn resin_changes(harness: &mut Harness) -> Vec<ResinChangeNotify> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::ResinChangeNotify)
            .map(|packet| ResinChangeNotify::try_from(packet).unwrap())
            .collect()
    }

    fn change(cur_value: u32, next: Option<UnixMillis>, cur_buy_count: u32) -> ResinChangeNotify {
        ResinChangeNotify {
            cur_value,
            next_add_timestamp: next.map_or(0, secs),
            cur_buy_count,
            ..Default::default()
        }
    }

    /// Opens the resin state without the event, so no opening gift lands, and starts the regen.
    fn open_quietly(harness: &mut Harness) {
        let player = harness.player;
        let mut states = harness.world.get_mut::<OpenStates>(player).unwrap();
        states.0.insert(OPEN_STATE_RESIN, 1);
        on_changed(&mut harness.world, player);
    }

    fn with_resin(value: u32) -> Harness {
        let mut harness = Harness::spawned();
        open_quietly(&mut harness);
        give(&mut harness, RESIN, value);
        harness.settle();
        harness.sent();
        harness
    }

    #[test]
    fn the_regen_timer_adds_a_point_and_sends_the_change() {
        let mut harness = with_resin(20);
        assert_eq!(record(&harness).next_add_at, Some(after(8)));
        assert_eq!(next_deadline(&harness.world), Some(after(8)));

        harness.set_now(after(8));
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(resin(&harness), 21);
        assert_eq!(record(&harness).next_add_at, Some(after(16)));
        assert_eq!(next_deadline(&harness.world), Some(after(16)));
        harness.settle();
        assert!(harness.events().contains(&PlayerEventKind::ItemsObtained {
            items: vec![crate::item::ObtainedItem {
                item_id: RESIN,
                count: 1,
                guid: None,
                new: false,
                by_overflow_transform: false,
            }],
            reason: ActionReasonType::AUTO_RECOVER,
        }));
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let prop = kinds
            .iter()
            .position(|kind| *kind == MessageKind::PlayerPropNotify);
        let change_at = kinds
            .iter()
            .position(|kind| *kind == MessageKind::ResinChangeNotify);
        assert!(prop.unwrap() < change_at.unwrap());
        let notify = ResinChangeNotify::try_from(sent[change_at.unwrap()].clone()).unwrap();
        assert_eq!(notify, change(21, Some(after(16)), 0));
    }

    #[test]
    fn a_clock_set_back_resends_the_deadline_within_one_regen_and_keeps_regenerating() {
        let mut harness = with_resin(0);
        harness.set_now(after(24 * 60));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
        harness.sent();
        assert_eq!(record(&harness).next_add_at, Some(after(8 * 181)));

        rewind_wall_clock(&mut harness.world, after(3));
        harness.settle();

        assert_eq!(record(&harness).next_add_at, Some(after(11)));
        assert_eq!(next_deadline(&harness.world), Some(after(11)));
        assert_eq!(
            resin_changes(&mut harness),
            [change(180, Some(after(11)), 0)]
        );
        harness.set_now(after(11));
        fire_due(&mut harness.world, &mut |_| {});
        harness.set_now(after(19));
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(resin(&harness), 182);
    }

    #[test]
    fn a_regen_grant_that_cannot_land_still_schedules_the_next_timer() {
        let mut harness = with_resin(0);
        let player = harness.player;
        harness.world.entity_mut(player).insert(GuidSeq(u32::MAX));
        harness.set_now(after(8));
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(resin(&harness), 0);
        assert_eq!(next_deadline(&harness.world), Some(after(16)));
    }

    #[test]
    fn spawn_catches_up_the_offline_regen_and_schedules_the_timer() {
        let mut harness = with_resin(20);
        let envelope = harness.snapshot();
        let mut harness = Harness::restored(&envelope, after(8 * 60 + 7), false);
        assert_eq!(resin(&harness), 80);
        assert_eq!(record(&harness).next_add_at, Some(after(8 * 61)));
        assert_eq!(next_deadline(&harness.world), Some(after(8 * 61)));
        harness.settle();
        let recovered = harness.events().into_iter().any(|event| {
            matches!(event, PlayerEventKind::ItemsObtained { items, reason }
                if reason == ActionReasonType::AUTO_RECOVER && items[0].count == 60)
        });
        assert!(recovered);
    }

    #[test]
    fn the_login_burst_sends_the_restored_deadline_and_buy_count_after_the_store() {
        let mut harness = with_resin(20);
        let player = harness.player;
        harness
            .world
            .get_mut::<ResinRecord>(player)
            .unwrap()
            .bought_today = 2;
        let envelope = harness.snapshot();
        let mut harness = Harness::restored(&envelope, after(16), false);
        let player = harness.player;
        harness.registry.run_login_burst(&mut harness.world, player);
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let store_at = kinds
            .iter()
            .position(|kind| *kind == MessageKind::PlayerStoreNotify);
        let change_at = kinds
            .iter()
            .position(|kind| *kind == MessageKind::ResinChangeNotify);
        assert!(store_at.unwrap() < change_at.unwrap());
        let notify = ResinChangeNotify::try_from(sent[change_at.unwrap()].clone()).unwrap();
        assert_eq!(notify, change(22, Some(after(24)), 2));
    }

    #[test]
    fn a_grant_to_the_cap_stops_the_timer_and_a_payment_restarts_it() {
        let mut harness = with_resin(20);
        give(&mut harness, RESIN, 180);
        assert_eq!(record(&harness).next_add_at, None);
        assert!(no_timer(&harness));
        assert_eq!(resin_changes(&mut harness), [change(200, None, 0)]);

        harness.set_now(after(3));
        let player = harness.player;
        let cost = Cost(vec![ItemCount {
            item: RESIN,
            count: 40,
        }]);
        let token = check_cost(&harness.world, player, &cost, ActionReasonType::NONE).unwrap();
        pay(&mut harness.world, token);
        assert_eq!(record(&harness).next_add_at, Some(after(11)));
        assert_eq!(next_deadline(&harness.world), Some(after(11)));
        assert_eq!(
            resin_changes(&mut harness),
            [change(160, Some(after(11)), 0)]
        );
    }

    #[test]
    fn a_closed_resin_state_starts_no_regen() {
        let mut harness = Harness::spawned();
        give(&mut harness, RESIN, 20);
        assert_eq!(record(&harness).next_add_at, None);
        assert!(no_timer(&harness));
        assert_eq!(resin_changes(&mut harness), [change(20, None, 0)]);
    }

    #[test]
    fn a_timer_fired_after_the_state_closed_stops_the_regen() {
        let mut harness = with_resin(20);
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 0);
        harness.settle();
        harness.sent();

        harness.set_now(after(8));
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(resin(&harness), 20);
        assert_eq!(record(&harness).next_add_at, None);
        assert!(no_timer(&harness));
        assert_eq!(resin_changes(&mut harness), [change(20, None, 0)]);
    }

    #[test]
    fn a_login_while_the_state_is_closed_catches_nothing_up() {
        let mut harness = with_resin(20);
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 0);
        let envelope = harness.snapshot();

        let harness = Harness::restored(&envelope, after(60), false);
        assert_eq!(resin(&harness), 20);
        assert_eq!(record(&harness).next_add_at, None);
        assert!(no_timer(&harness));
    }

    #[test]
    fn opening_the_resin_state_grants_the_regen_cap_as_a_quest_reward() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        give(&mut harness, RESIN, 5);
        harness.settle();
        harness.sent();

        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 1);
        harness.settle();
        assert_eq!(resin(&harness), 205);
        assert_eq!(record(&harness).next_add_at, None);
        let gift = harness.events().into_iter().any(|event| {
            matches!(event, PlayerEventKind::ItemsObtained { items, reason }
                if reason == ActionReasonType::QUEST_REWARD && items[0].count == 200)
        });
        assert!(gift);
        assert_eq!(resin_changes(&mut harness), [change(205, None, 0)]);
    }

    #[test]
    fn opening_before_the_born_burst_adds_the_gift_without_a_notify() {
        let mut harness = with_resin(0);
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 0);
        harness.settle();
        harness.sent();
        assert_eq!(record(&harness).next_add_at, Some(after(8)));

        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 1);
        harness.settle();
        assert_eq!(resin(&harness), 200);
        assert_eq!(record(&harness).next_add_at, None);
        assert!(no_timer(&harness));
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::OpenStateChangeNotify]);
        let history = harness.world.get::<ItemHistory>(player);
        assert!(history.is_some_and(|history| history.0.contains(&RESIN)));
    }

    #[test]
    fn opening_grants_nothing_past_the_hard_max_less_the_cap() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, RESIN, 1_801);
        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 1);
        harness.settle();
        assert_eq!(resin(&harness), 1_801);

        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 0);
        let cost = Cost(vec![ItemCount {
            item: RESIN,
            count: 1,
        }]);
        let token = check_cost(&harness.world, player, &cost, ActionReasonType::NONE).unwrap();
        pay(&mut harness.world, token);
        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 1);
        harness.settle();
        assert_eq!(resin(&harness), 2_000);
    }

    fn funded(primogems: u32) -> Harness {
        let mut harness = with_resin(0);
        give(&mut harness, PRIMOGEM, primogems);
        harness.settle();
        harness.sent();
        harness
    }

    #[test]
    fn buying_charges_the_next_price_in_the_list() {
        let mut harness = funded(1_000);
        let player = harness.player;
        assert_eq!(buy(&mut harness.world, player), Ok(60));
        assert_eq!(count(&harness.world, player, PRIMOGEM), 950);
        assert_eq!(buy(&mut harness.world, player), Ok(120));
        assert_eq!(count(&harness.world, player, PRIMOGEM), 850);
        assert_eq!(record(&harness).bought_today, 2);
        let changes = resin_changes(&mut harness);
        assert_eq!(changes.last(), Some(&change(120, Some(after(8)), 2)));
    }

    #[test]
    fn the_buy_request_answers_the_resin_held_on_success_only() {
        let mut harness = funded(1_000);
        let ctx = harness.ctx();
        let rsp = on_buy_resin(&mut harness.world, &ctx, BuyResinReq::default());
        let bought = BuyResinRsp {
            cur_value: 60,
            ..Default::default()
        };
        assert_eq!(rsp, bought);

        for _ in 1..6 {
            on_buy_resin(&mut harness.world, &ctx, BuyResinReq::default());
        }
        let rsp = on_buy_resin(&mut harness.world, &ctx, BuyResinReq::default());
        let refused = BuyResinRsp {
            retcode: Retcode::RESIN_BOUGHT_COUNT_EXCEEDED.0,
            ..Default::default()
        };
        assert_eq!(rsp, refused);
    }

    #[test]
    fn buying_past_the_daily_limit_is_refused() {
        let mut harness = funded(1_000);
        let player = harness.player;
        for _ in 0..6 {
            buy(&mut harness.world, player).unwrap();
        }
        let refused = buy(&mut harness.world, player);
        assert_eq!(refused, Err(Retcode::RESIN_BOUGHT_COUNT_EXCEEDED));
        assert_eq!(count(&harness.world, player, PRIMOGEM), 200);
        assert_eq!(resin(&harness), 360);
    }

    #[test]
    fn a_counted_purchase_moves_the_price_on_and_tells_the_client() {
        let mut harness = funded(1_000);
        let player = harness.player;
        let price = |harness: &Harness| purchase_price(&harness.world, player);
        let primogems = |count| {
            Ok(ItemCount {
                item: PRIMOGEM,
                count,
            })
        };
        assert_eq!(price(&harness), primogems(50));

        count_purchase(&mut harness.world, player);

        assert_eq!(price(&harness), primogems(100));
        assert_eq!(record(&harness).bought_today, 1);
        assert_eq!(count(&harness.world, player, PRIMOGEM), 1_000);
        let changes = resin_changes(&mut harness);
        assert_eq!(changes.last().map(|change| change.cur_buy_count), Some(1));
    }

    #[test]
    fn no_purchase_is_priced_past_the_daily_limit() {
        let mut harness = funded(1_000);
        let player = harness.player;
        for _ in 0..6 {
            count_purchase(&mut harness.world, player);
        }

        let refused = purchase_price(&harness.world, player);

        assert_eq!(refused, Err(Retcode::RESIN_BOUGHT_COUNT_EXCEEDED));
    }

    #[test]
    fn buying_needs_the_resin_open_state() {
        let mut harness = funded(1_000);
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_RESIN, 0);
        assert_eq!(
            buy(&mut harness.world, player),
            Err(Retcode::RESIN_OPENSTATE_OFF)
        );
        assert_eq!(count(&harness.world, player, PRIMOGEM), 1_000);
    }

    #[test]
    fn buying_past_the_hard_max_is_refused_and_charges_nothing() {
        let mut harness = funded(1_000);
        let player = harness.player;
        give(&mut harness, RESIN, 1_950);
        let refused = buy(&mut harness.world, player);
        assert_eq!(refused, Err(Retcode::RESIN_EXCEED_LIMIT));
        assert_eq!(count(&harness.world, player, PRIMOGEM), 1_000);
        assert_eq!(record(&harness).bought_today, 0);
    }

    #[test]
    fn a_short_purchase_is_refused_with_hcoin_not_enough() {
        let mut harness = funded(49);
        let player = harness.player;
        assert_eq!(
            buy(&mut harness.world, player),
            Err(Retcode::HCOIN_NOT_ENOUGH)
        );
        assert_eq!(resin(&harness), 0);
        assert_eq!(record(&harness).bought_today, 0);
    }

    #[test]
    // Not needless: 017 rows gain fields on another branch.
    #[allow(clippy::needless_update)]
    fn rules_read_the_7_2_const_values() {
        let row = ConstValueRow {
            name: RESIN_PARAM.to_owned(),
            value: ["2000", "200", "8", "60", "50,100,100,150,200,200", ""]
                .map(str::to_owned)
                .to_vec(),
            ..Default::default()
        };
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap();
        assert_eq!(
            ResinRules::from_consts(&consts),
            Some(ResinRules::default())
        );
    }
}
