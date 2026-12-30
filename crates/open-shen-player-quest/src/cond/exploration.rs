//! Accept conds on feature-exploration's records: cities, requests, Aranara states and intel.

use open_shen_resources::QuestCond;

use crate::cond::CondCx;
use crate::reads::WorldReads;

/// `params[0]` a city, `params[1]` the level it must have reached.
pub(super) fn city_level_equal_greater(cx: &CondCx, cond: &QuestCond) -> bool {
    let [city, level, ..] = cond.params[..] else {
        return false;
    };

    let Ok(city) = u32::try_from(city) else {
        return false;
    };

    let reached = (WorldReads::of(cx.world).city_level)(cx.world, cx.player, city);

    reached.is_some_and(|reached| i64::from(reached) >= level)
}

/// Only asks whether the accepting quest came from a city request.
pub(super) fn city_reputation_request(cx: &CondCx, _: &QuestCond) -> bool {
    (WorldReads::of(cx.world).reputation_request)(cx.world, cx.player, cx.quest)
}

/// Type, id and state.
///
/// An invalid type and id never holds.
pub(super) fn aranara_collection_state_eq(cx: &CondCx, cond: &QuestCond) -> bool {
    let [kind, id, state, ..] = cond.params[..] else {
        return false;
    };

    let (Ok(kind), Ok(id)) = (u32::try_from(kind), u32::try_from(id)) else {
        return false;
    };

    let read = (WorldReads::of(cx.world).aranara_state)(cx.world, cx.player, kind, id);

    read.is_some_and(|read| i64::from(read) == state)
}

/// Recovered: the piece of intel `params[0]` was bought.
pub(super) fn intelligence_shop_item_has_bought(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(goods) = cond.params.first().and_then(|&id| u32::try_from(id).ok()) else {
        return false;
    };
    (WorldReads::of(cx.world).intelligence_bought)(cx.world, cx.player, goods)
}

/// Recovered: NPC `params[0]` was scanned, by the avatar `params[1]` unless that is 0.
pub(super) fn curatorium_intelligence_finish_scan(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(npc) = cond.params.first().and_then(|&id| u32::try_from(id).ok()) else {
        return false;
    };

    let wanted = cond.params.get(1).copied().unwrap_or(0);
    let scanned_by = (WorldReads::of(cx.world).intelligence_scanned_by)(cx.world, cx.player, npc);

    scanned_by.is_some_and(|avatar_id| wanted == 0 || wanted == i64::from(avatar_id.0))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_resources::{QuestCondType, TypeName};
    use open_shen_types::{AvatarId, QuestId};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    fn holds(harness: &Harness, eval: fn(&CondCx, &QuestCond) -> bool, cond: &QuestCond) -> bool {
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };
        eval(&cx, cond)
    }

    fn with_reads(reads: WorldReads) -> Harness {
        let mut harness = Harness::new();
        harness.world.insert_resource(reads);

        harness
    }

    /// City 1 at level 3.
    ///
    /// No other city has a record.
    fn city_1_at_3(_: &World, _: Entity, city: u32) -> Option<u32> {
        (city == 1).then_some(3)
    }

    #[test]
    fn a_city_level_holds_from_its_level_and_not_for_a_city_with_no_record() {
        let harness = with_reads(WorldReads { city_level: city_1_at_3, ..WorldReads::default() });
        let at = |city, level| cond(QuestCondType::CityLevelEqualGreater, &[city, level]);
        let eval = city_level_equal_greater;

        assert!(holds(&harness, eval, &at(1, 2)));
        assert!(holds(&harness, eval, &at(1, 3)));
        assert!(!holds(&harness, eval, &at(1, 4)));
        assert!(!holds(&harness, eval, &at(2, 0)));
        let short = cond(QuestCondType::CityLevelEqualGreater, &[1]);
        assert!(!holds(&harness, eval, &short));
    }

    #[test]
    fn a_scan_cond_takes_any_avatar_for_0_and_else_only_the_one_named() {
        let harness = with_reads(WorldReads {
            intelligence_scanned_by: |_, _, npc| (npc == 670_005).then_some(AvatarId(10000122)),
            ..WorldReads::default()
        });
        let by = |npc, avatar| {
            cond(
                QuestCondType::CuratoriumIntelligenceFinishScan,
                &[npc, avatar],
            )
        };
        let eval = curatorium_intelligence_finish_scan;

        assert!(holds(&harness, eval, &by(670_005, 0)));
        assert!(holds(&harness, eval, &by(670_005, 10000122)));
        assert!(!holds(&harness, eval, &by(670_005, 10000124)));
        assert!(!holds(&harness, eval, &by(670_001, 0)));
    }

    #[test]
    fn a_reputation_request_cond_asks_about_the_accepting_quest() {
        let asked = |_: &World, _: Entity, quest: QuestId| quest == QUEST;
        let harness = with_reads(WorldReads { reputation_request: asked, ..WorldReads::default() });
        let request = cond(QuestCondType::CityReputationRequest, &[]);

        assert!(holds(&harness, city_reputation_request, &request));
        let elsewhere = |_: &World, _: Entity, quest: QuestId| quest != QUEST;
        let harness = with_reads(WorldReads {
            reputation_request: elsewhere,
            ..WorldReads::default()
        });

        assert!(!holds(&harness, city_reputation_request, &request));
    }

    #[test]
    fn an_aranara_state_cond_matches_the_state_and_fails_an_invalid_pair() {
        let state = |_: &World, _: Entity, kind: u32, id: u32| match (kind, id) {
            (1, 1) => Some(2),
            (1, 2) => Some(0),
            _ => None,
        };

        let harness = with_reads(WorldReads { aranara_state: state, ..WorldReads::default() });
        let eq =
            |kind, id, state| cond(QuestCondType::AranaraCollectionStateEq, &[kind, id, state]);
        let eval = aranara_collection_state_eq;

        assert!(holds(&harness, eval, &eq(1, 1, 2)));
        assert!(!holds(&harness, eval, &eq(1, 1, 1)));
        assert!(holds(&harness, eval, &eq(1, 2, 0)));
        assert!(!holds(&harness, eval, &eq(2, 1, 0)));
        let short = cond(QuestCondType::AranaraCollectionStateEq, &[1, 1]);
        assert!(!holds(&harness, eval, &short));
    }
}
