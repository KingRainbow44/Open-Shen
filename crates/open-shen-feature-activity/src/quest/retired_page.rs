//! 7.2-client stand-in, looser than the data: the `FINISH_PLOT` of talks opening a retired page.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::event::TalkFinished;
use open_shen_player_quest::trigger::finish_plot;
use open_shen_types::TalkId;
use tracing::debug;

use crate::ActivityRules;
use crate::activities::delivery;

/// The page delivery's take-order talks open.
///
/// The delivery daily table lists those talks.
const DELIVERY_PAGE: &str = "ActivityFoodDeliveryDialog";

/// UI contexts the 7.2 client's dispatcher has no case for, with the talks whose plot step waits.
const RETIRED_PAGES: [(&str, &[u32]); 5] = [
    ("FungusFighterCultivate", &[4_009_501]),
    ("IrodoriChessEntryPage", &[7_268_501]),
    (
        "IrodoriMasterDifficultyDialog",
        &[7_269_801, 7_269_901, 7_272_001, 7_272_101],
    ),
    ("TheatreMechanicusEntryPage", &[4_000_002]),
    ("VintageCampChallengePage", &[7_368_201]),
];

/// Reports the plot the 7.2 client drops when the talk's page fails to open.
pub(crate) fn on_talk_finished(world: &mut World, event: &TalkFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let talk = event.talk_id;
    if let Some(page) = retired_page(world, player, talk) {
        debug!("talk {talk} opens retired page {page}, stand-in reports its plot");
        finish_plot(world, player, talk.0);
    }
}

/// The retired page `talk` opens, while the stand-in is switched on.
fn retired_page(world: &World, player: Entity, talk: TalkId) -> Option<&'static str> {
    let rules = world
        .get_resource::<ActivityRules>()
        .copied()
        .unwrap_or_default();
    if !rules.retired_page_stand_in {
        return None;
    }

    if delivery::lists_talk(world, player, talk) {
        return Some(DELIVERY_PAGE);
    }

    let listed = RETIRED_PAGES
        .iter()
        .find(|(_, talks)| talks.contains(&talk.0));

    listed.map(|(page, _)| *page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn open_delivery() -> Harness {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(DELIVERY_SCHEDULE, DELIVERY)]);
        harness.sent();

        harness
    }

    #[test]
    fn a_listed_talk_names_its_page_and_any_other_talk_none() {
        let harness = Harness::new();
        let page = |talk| retired_page(&harness.world, harness.player, TalkId(talk));

        assert_eq!(page(7_268_501), Some("IrodoriChessEntryPage"));
        assert_eq!(page(7_272_101), Some("IrodoriMasterDifficultyDialog"));
        assert_eq!(page(4_000_002), Some("TheatreMechanicusEntryPage"));
        assert_eq!(page(4_009_502), None);
        assert_eq!(page(DELIVERY_TALKS[0].0), None);
    }

    #[test]
    fn a_delivery_talk_names_the_delivery_page_while_the_delivery_is_open() {
        let mut harness = open_delivery();
        let late = TalkId(DELIVERY_TALKS[2].0);

        assert_eq!(
            retired_page(&harness.world, harness.player, late),
            Some(DELIVERY_PAGE)
        );
        harness.apply_next(Vec::new());
        assert_eq!(retired_page(&harness.world, harness.player, late), None);
    }

    #[test]
    fn nothing_is_retired_with_the_stand_in_switched_off() {
        let mut harness = open_delivery();
        harness.world.insert_resource(ActivityRules {
            retired_page_stand_in: false,
            ..ActivityRules::default()
        });

        let page = |talk: u32| retired_page(&harness.world, harness.player, TalkId(talk));

        assert_eq!(page(7_268_501), None);
        assert_eq!(page(DELIVERY_TALKS[0].0), None);
    }
}
