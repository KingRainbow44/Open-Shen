//! The three save parts: shop purchases, the battle pass and recharge.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{RewardId, UnixMillis};
use tracing::warn;

use crate::battle_pass::{BattlePass, MissionStatus, RewardTag, Track};
use crate::proto::{
    BattlePassCompBin, CardBin, GoodsRecordBin, McoinBin, MissionBin, RechargeCompBin,
    RewardPlanBin, RewardTakenBin, ShopCompBin,
};
use crate::recharge::{Card, Recharge};
use crate::shop::{GoodsRecord, ShopRecords};

pub const SHOP: PersistEntry = PersistEntry {
    tag: "feature-shop/shop",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<ShopRecords>(cx),
    save: |cx, out| {
        let state = cx.root().get::<ShopRecords>().cloned().unwrap_or_default();
        shop_to_bin(&state).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let state = shop_from_bin(ShopCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(state);
        Ok(())
    },
};

pub const BATTLE_PASS: PersistEntry = PersistEntry {
    tag: "feature-shop/battle-pass",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<BattlePass>(cx),
    save: |cx, out| {
        let state = cx.root().get::<BattlePass>().cloned().unwrap_or_default();
        pass_to_bin(&state).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let state = pass_from_bin(BattlePassCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(state);
        Ok(())
    },
};

pub const RECHARGE: PersistEntry = PersistEntry {
    tag: "feature-shop/recharge",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Recharge>(cx),
    save: |cx, out| {
        let state = cx.root().get::<Recharge>().cloned().unwrap_or_default();
        recharge_to_bin(&state).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let state = recharge_from_bin(RechargeCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(state);
        Ok(())
    },
};

/// Records of goods the pack no longer has are kept; they cost nothing and may come back.
fn shop_to_bin(state: &ShopRecords) -> ShopCompBin {
    let goods = state
        .goods
        .iter()
        .map(|(&goods_id, record)| GoodsRecordBin {
            goods_id,
            bought: record.bought,
            last_buy_ms: record.last_buy.0,
            ..GoodsRecordBin::default()
        });

    ShopCompBin {
        goods: goods.collect(),
        ..ShopCompBin::default()
    }
}

fn shop_from_bin(bin: ShopCompBin) -> ShopRecords {
    let goods = bin.goods.into_iter().map(|record| {
        let goods = GoodsRecord {
            bought: record.bought,
            last_buy: UnixMillis(record.last_buy_ms),
        };
        (record.goods_id, goods)
    });

    ShopRecords {
        goods: goods.collect(),
    }
}

fn pass_to_bin(state: &BattlePass) -> BattlePassCompBin {
    let taken = state.taken.iter().map(|tag| RewardTakenBin {
        level: tag.level,
        track: tag.track.code(),
        reward_id: tag.reward_id.0,
        ..RewardTakenBin::default()
    });
    let missions = state
        .missions
        .iter()
        .map(|(&mission_id, status)| MissionBin {
            mission_id,
            status: status.code(),
            ..MissionBin::default()
        });
    let reward_plans = state
        .reward_plans
        .iter()
        .map(|(&tier, &plan)| RewardPlanBin {
            tier,
            plan,
            ..RewardPlanBin::default()
        });

    BattlePassCompBin {
        season_id: state.season_id.unwrap_or(0),
        schedule_id: state.schedule_id.unwrap_or(0),
        level: state.level,
        point: state.point,
        cycle_points: state.cycle_points,
        track: state.track.code(),
        extra_taken: state.extra_taken,
        taken: taken.collect(),
        viewed: state.viewed,
        missions: missions.collect(),
        mail_sent: state.mail_sent,
        last_refresh_ms: state.last_refresh.0,
        weekly_refresh_ms: state.weekly_refresh.0,
        cross_watchers: state.cross_watchers.iter().copied().collect(),
        reward_plans: reward_plans.collect(),
        ..BattlePassCompBin::default()
    }
}

/// Codes this build does not know are dropped with a warning, so the rest still loads.
fn pass_from_bin(bin: BattlePassCompBin) -> BattlePass {
    let mut state = BattlePass {
        season_id: (bin.season_id != 0).then_some(bin.season_id),
        schedule_id: (bin.schedule_id != 0).then_some(bin.schedule_id),
        level: bin.level,
        point: bin.point,
        cycle_points: bin.cycle_points,
        track: Track::of(bin.track).unwrap_or_default(),
        extra_taken: bin.extra_taken,
        viewed: bin.viewed,
        mail_sent: bin.mail_sent,
        last_refresh: UnixMillis(bin.last_refresh_ms),
        weekly_refresh: UnixMillis(bin.weekly_refresh_ms),
        cross_watchers: bin.cross_watchers.into_iter().collect(),
        reward_plans: bin
            .reward_plans
            .into_iter()
            .map(|entry| (entry.tier, entry.plan))
            .collect(),
        ..BattlePass::default()
    };
    for tag in bin.taken {
        let Some(track) = Track::of(tag.track) else {
            warn!("battle pass reward of unknown track {} dropped", tag.track);
            continue;
        };
        state.taken.insert(RewardTag {
            level: tag.level,
            track,
            reward_id: RewardId(tag.reward_id),
        });
    }
    for mission in bin.missions {
        let Some(status) = MissionStatus::of(mission.status) else {
            warn!(
                "battle pass mission {} of unknown status dropped",
                mission.mission_id
            );
            continue;
        };
        state.missions.insert(mission.mission_id, status);
    }

    state
}

fn recharge_to_bin(state: &Recharge) -> RechargeCompBin {
    let cards = state.cards.iter().map(|(&config_id, card)| CardBin {
        config_id,
        expire_ms: card.expire.0,
        last_reward_ms: card.last_reward.0,
        ..CardBin::default()
    });
    let mcoins = state.mcoin_bought.iter();
    let mcoins = mcoins.map(|(&config_id, &bought)| McoinBin {
        config_id,
        bought,
        ..McoinBin::default()
    });

    RechargeCompBin {
        cards: cards.collect(),
        mcoins: mcoins.collect(),
        mcoin_refreshed_ms: state.mcoin_refreshed.0,
        ..RechargeCompBin::default()
    }
}

fn recharge_from_bin(bin: RechargeCompBin) -> Recharge {
    let cards = bin.cards.into_iter().map(|card| {
        let run = Card {
            expire: UnixMillis(card.expire_ms),
            last_reward: UnixMillis(card.last_reward_ms),
        };
        (card.config_id, run)
    });
    let mcoins = bin.mcoins.into_iter();
    let mcoin_bought = mcoins.map(|mcoin| (mcoin.config_id, mcoin.bought));

    Recharge {
        cards: cards.collect(),
        mcoin_bought: mcoin_bought.collect(),
        mcoin_refreshed: UnixMillis(bin.mcoin_refreshed_ms),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    /// Goods 100001, two bought at 1000.
    const SHOP_GOLDEN: &[u8] = b"\x0a\x09\x08\xa1\x8d\x06\x10\x02\x18\xe8\x07";
    /// Season 41 of 7200, level 2 point 300 paid, level 1 free reward 50001 taken, mission
    /// 1001 finished, mail sent, refreshed at 1000.
    const PASS_GOLDEN: &[u8] = b"\x08\x29\x10\xa0\x38\x18\x02\x20\xac\x02\x30\x02\
        \x3a\x08\x08\x01\x10\x01\x18\xd1\x86\x03\x4a\x05\x08\xe9\x07\x10\x02\x50\x01\x58\xe8\x07";
    /// Card 101 to 2000, rewarded at 1000; mcoin 6 bought twice since the clear at 3000.
    const RECHARGE_GOLDEN: &[u8] =
        b"\x0a\x08\x08\x65\x10\xd0\x0f\x18\xe8\x07\x12\x04\x08\x06\x10\x02\x18\xb8\x17";

    fn shop() -> ShopRecords {
        let record = GoodsRecord {
            bought: 2,
            last_buy: UnixMillis(1000),
        };
        ShopRecords {
            goods: BTreeMap::from([(100_001, record)]),
        }
    }

    fn pass() -> BattlePass {
        let tag = RewardTag {
            level: 1,
            track: Track::Free,
            reward_id: RewardId(50001),
        };
        BattlePass {
            season_id: Some(41),
            schedule_id: Some(7200),
            level: 2,
            point: 300,
            track: Track::Paid,
            taken: BTreeSet::from([tag]),
            missions: BTreeMap::from([(1001, MissionStatus::Finished)]),
            mail_sent: true,
            last_refresh: UnixMillis(1000),
            ..BattlePass::default()
        }
    }

    fn full_pass() -> BattlePass {
        let mut state = pass();
        state.cycle_points = 700;
        state.extra_taken = true;
        state.viewed = true;
        state.weekly_refresh = UnixMillis(5000);
        state.cross_watchers = BTreeSet::from([1004, 1007]);
        state.reward_plans = BTreeMap::from([(1, 2), (2, 2)]);
        state.missions.insert(1002, MissionStatus::PointTaken);
        state.missions.insert(1004, MissionStatus::Unfinished);
        state
    }

    fn recharge() -> Recharge {
        let card = Card {
            expire: UnixMillis(2000),
            last_reward: UnixMillis(1000),
        };
        Recharge {
            cards: BTreeMap::from([(101, card)]),
            mcoin_bought: BTreeMap::from([(6, 2)]),
            mcoin_refreshed: UnixMillis(3000),
        }
    }

    fn bytes(message: impl Message) -> Vec<u8> {
        let mut out = Vec::new();
        message.encode(&mut out);
        out
    }

    #[test]
    fn each_part_round_trips() {
        let shop_bytes = bytes(shop_to_bin(&shop()));
        let pass_bytes = bytes(pass_to_bin(&full_pass()));
        let recharge_bytes = bytes(recharge_to_bin(&recharge()));

        assert_eq!(
            shop_from_bin(ShopCompBin::decode(&shop_bytes[..]).unwrap()),
            shop()
        );
        let pass_bin = BattlePassCompBin::decode(&pass_bytes[..]).unwrap();
        assert_eq!(pass_from_bin(pass_bin), full_pass());
        let recharge_bin = RechargeCompBin::decode(&recharge_bytes[..]).unwrap();
        assert_eq!(recharge_from_bin(recharge_bin), recharge());
    }

    #[test]
    fn each_part_matches_its_golden_bytes() {
        assert_eq!(bytes(shop_to_bin(&shop())), SHOP_GOLDEN);
        assert_eq!(bytes(pass_to_bin(&pass())), PASS_GOLDEN);
        assert_eq!(bytes(recharge_to_bin(&recharge())), RECHARGE_GOLDEN);
    }

    #[test]
    fn an_empty_part_loads_empty_states() {
        let pass = pass_from_bin(BattlePassCompBin::decode(&[][..]).unwrap());

        assert_eq!(pass, BattlePass::default());
        assert_eq!(
            shop_from_bin(ShopCompBin::decode(&[][..]).unwrap()),
            ShopRecords::default()
        );
    }

    #[test]
    fn a_mission_of_unknown_status_is_dropped() {
        let bin = BattlePassCompBin {
            missions: vec![MissionBin {
                mission_id: 1001,
                status: 9,
                ..MissionBin::default()
            }],
            ..BattlePassCompBin::default()
        };

        assert!(pass_from_bin(bin).missions.is_empty());
    }
}
