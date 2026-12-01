//! The battle pass products a recharge order delivers, official `takePlayProduct`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason, check_grant};
use open_shen_proto::game::{ActionReasonType, BattlePassBuySuccNotify, ItemParam};
use open_shen_resources::{BattlePassScheduleRow, ProductPlayType, reward};
use open_shen_types::{ItemCount, ItemLimitType, Retcode};

use super::Track;
use super::handlers::{current, save, send_cur_schedule, unlock_paid};
use super::points::add_points;
use crate::send_to;

const PAID_REWARD: ActionReason = ActionReason::limited(
    ActionReasonType::BATTLE_PASS_PAID_REWARD,
    ItemLimitType::BATTLE_PASS_PAID_REWARD,
);

/// Official `checkCanBuyBattlePass`, less the purchase close lead that 7.2's consts lack.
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

/// Official `takePlayProduct` on the running season, refused as `check_purchase` refuses.
pub(crate) fn buy(
    world: &mut World,
    player: Entity,
    play_type: ProductPlayType,
) -> Result<(), Retcode> {
    let (_, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    check_purchase(world, player, season.schedule_id, play_type)?;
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

/// Official `extraUnlockPaidBattlePass` and `upgradeFromNormalToExtra`, after `check_purchase`.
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
    use super::*;
    use crate::testing::*;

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
        assert_eq!(
            mailed[0].items,
            [ItemCount {
                item: GEM,
                count: 7
            }]
        );
    }
}
