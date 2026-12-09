//! The battle pass products a recharge order or a Gnostic Hymn item delivers.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, check_grant};
use open_shen_proto::game::{
    ActionReasonType, BattlePassBuySuccNotify, ItemParam, Retcode as ProtoRetcode,
};
use open_shen_resources::{BattlePassScheduleRow, ItemUseOp, ProductPlayType, reward};
use open_shen_types::{ItemCount, ItemLimitType, Retcode};
use tracing::warn;

use super::Track;
use super::handlers::{current, save, send_cur_schedule, unlock_paid};
use super::points::add_points;
use crate::send_to;

const PAID_REWARD: ActionReason = ActionReason::limited(
    ActionReasonType::BATTLE_PASS_PAID_REWARD,
    ItemLimitType::BATTLE_PASS_PAID_REWARD,
);

/// Checks a purchase against the season, without the close lead 7.2's consts lack.
pub(crate) fn check_purchase(
    world: &mut World,
    player: Entity,
    schedule_id: u32,
    play_type: ProductPlayType,
) -> Result<(), Retcode> {
    let (pass, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    let data = world.resource::<GameData>().0.clone();
    let schedule = data.shop().battle_pass_schedules.get(season.schedule_id);
    let schedule = schedule.filter(|row| row.id == schedule_id);
    let schedule = schedule.ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    let paid = pass.track == Track::Paid;

    match play_type {
        ProductPlayType::BattlePassNormal if paid => Err(Retcode::BATTLE_PASS_HAS_BUYED),
        ProductPlayType::BattlePassExtra if paid || pass.extra_taken => {
            Err(Retcode::BATTLE_PASS_HAS_BUYED)
        }
        ProductPlayType::BattlePassUpgrade if !paid => Err(Retcode::FAIL),
        ProductPlayType::BattlePassUpgrade if pass.extra_taken => {
            Err(Retcode::BATTLE_PASS_HAS_BUYED)
        }
        ProductPlayType::BattlePassNormal => Ok(()),
        ProductPlayType::BattlePassExtra | ProductPlayType::BattlePassUpgrade => {
            extra_reward(world, player, schedule).map(|_| ())
        }
        ProductPlayType::BattlePassNormalDiscount
        | ProductPlayType::BattlePassExtraDiscount
        | ProductPlayType::Other => Err(Retcode::FAIL),
    }
}

/// Takes the product on the running season, refused as `check_purchase` refuses.
pub(crate) fn buy(
    world: &mut World,
    player: Entity,
    play_type: ProductPlayType,
) -> Result<(), Retcode> {
    check_running(world, player, play_type)?;
    match play_type {
        ProductPlayType::BattlePassNormal => unlock_paid(world, player),
        ProductPlayType::BattlePassExtra | ProductPlayType::BattlePassUpgrade => {
            take_extra(world, player, play_type)
        }
        ProductPlayType::BattlePassNormalDiscount
        | ProductPlayType::BattlePassExtraDiscount
        | ProductPlayType::Other => Err(Retcode::FAIL),
    }
}

/// Refuses a Gnostic Hymn item as buying the normal track is refused.
pub(crate) fn check_hymn_item(world: &mut World, player: Entity) -> Result<(), ProtoRetcode> {
    let checked = check_running(world, player, ProductPlayType::BattlePassNormal);
    checked.map_err(|code| ProtoRetcode(code.0))
}

fn check_running(
    world: &mut World,
    player: Entity,
    play_type: ProductPlayType,
) -> Result<(), Retcode> {
    let (_, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    check_purchase(world, player, season.schedule_id, play_type)
}

/// Buys the normal track for a used Gnostic Hymn item, which `check_hymn_item` let through.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, .. } = event.kind else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let hymn = ItemUseOp::UnlockPaidBattlePassNormal;
    if !row.item_use.iter().any(|item_use| item_use.use_op == hymn) {
        return;
    }

    if let Err(retcode) = buy(world, event.player, ProductPlayType::BattlePassNormal) {
        warn!("item {item} used but its paid track failed: {retcode:?}");
    }
}

/// Unlocks the extra track or upgrades from the normal one, after `check_purchase`.
fn take_extra(
    world: &mut World,
    player: Entity,
    play_type: ProductPlayType,
) -> Result<(), Retcode> {
    let (mut pass, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let schedule = tables.battle_pass_schedules.get(season.schedule_id);
    let schedule = schedule.ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    let items = reward::items(&data, schedule.extra_paid_reward_id).map_err(|_| Retcode::FAIL)?;
    let need = |level| {
        let row = tables.battle_pass_levels.get(level);
        row.map(|row| row.level_up_need_point)
    };

    pass.track = Track::Paid;
    pass.extra_taken = true;
    (pass.level, pass.point) =
        add_points(pass.level, pass.point, schedule.extra_paid_add_point, need);
    world.entity_mut(player).insert(pass);
    send_cur_schedule(world, player);

    let notify = BattlePassBuySuccNotify {
        schedule_id: season.schedule_id,
        product_play_type: play_type.code(),
        add_point: schedule.extra_paid_add_point,
        item_list: item_params(&items),
        ..BattlePassBuySuccNotify::default()
    };

    send_to(world, player, notify);

    let mail = schedule.over_limit_mail_id;
    let reward_id = schedule.extra_paid_reward_id;
    if item::check_and_record_reward(world, player, reward_id, PAID_REWARD.item_limit) {
        item::grant_or_send_mail(world, player, &items, mail, PAID_REWARD);
    }

    save(world, player);

    Ok(())
}

/// The Gnostic Chorus reward's items, once the bag is known to take them.
fn extra_reward(
    world: &mut World,
    player: Entity,
    schedule: &BattlePassScheduleRow,
) -> Result<Vec<ItemCount>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let items = reward::items(&data, schedule.extra_paid_reward_id).map_err(|_| Retcode::FAIL)?;
    check_grant(world, player, &items, PAID_REWARD).map_err(|code| Retcode(code.0))?;

    Ok(items)
}

fn item_params(items: &[ItemCount]) -> Vec<ItemParam> {
    let params = items.iter().map(|line| ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..ItemParam::default()
    });
    params.collect()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{ItemStacks, UseTargets, check_use, consume};
    use open_shen_proto::Packet;

    use super::*;
    use crate::testing::*;

    fn use_hymn(harness: &mut Harness) -> Result<(), ProtoRetcode> {
        let player = harness.player;
        let stacks = harness.world.get::<ItemStacks>(player).unwrap();
        let guid = stacks.stack(HYMN_ITEM).unwrap().guid;
        let targets = UseTargets::default();
        let plan = check_use(&mut harness.world, player, guid, 1, 0, &targets, Ok(()))?;
        consume(&mut harness.world, plan);
        harness.settle();

        Ok(())
    }

    #[test]
    fn using_the_hymn_item_unlocks_the_paid_track_as_a_purchase() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.give(HYMN_ITEM, 1);
        harness.sent();

        use_hymn(&mut harness).unwrap();

        assert_eq!(harness.pass().track, Track::Paid);
        assert_eq!(harness.count(HYMN_ITEM), 0);

        let bought = harness.sent().into_iter().find_map(|packet| match packet {
            Packet::BattlePassBuySuccNotify(bought) => Some(bought.product_play_type),
            _ => None,
        });

        assert_eq!(bought, Some(ProductPlayType::BattlePassNormal.code()));
    }

    #[test]
    fn a_hymn_item_the_pass_cannot_take_is_refused_and_kept() {
        let mut unopened = Harness::new();
        unopened.give(HYMN_ITEM, 1);

        let mut paid = Harness::new();
        paid.open_season(SEASON, SCHEDULE);
        paid.pass_mut().track = Track::Paid;
        paid.give(HYMN_ITEM, 1);

        let no_season = use_hymn(&mut unopened);
        let already_paid = use_hymn(&mut paid);

        assert_eq!(no_season, Err(ProtoRetcode::BATTLE_PASS_NO_SCHEDULE));
        assert_eq!(already_paid, Err(ProtoRetcode::BATTLE_PASS_HAS_BUYED));
        assert_eq!((unopened.count(HYMN_ITEM), paid.count(HYMN_ITEM)), (1, 1));
    }

    #[test]
    fn a_chorus_the_bag_refuses_is_mailed_under_the_schedules_over_limit_mail() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.give(GEM, 9999);
        let player = harness.player;

        let taken = take_extra(&mut harness.world, player, ProductPlayType::BattlePassExtra);
        harness.settle();

        assert_eq!(taken, Ok(()));
        assert!(harness.pass().extra_taken);
        assert_eq!(harness.count(GEM), 9999);
        let mailed = harness.overflow_mails();
        assert_eq!(mailed.len(), 1);
        assert_eq!(mailed[0].mail_config_id, OVER_LIMIT_MAIL);
        assert_eq!(mailed[0].items, [ItemCount { item: GEM, count: 7 }]);
    }
}
