//! Sandrone's tea table goes once the party has begun.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::state::QuestState;
use open_shen_resources::TeaPartyOverallRow;
use open_shen_types::{GadgetId, QuestId};

use super::{end_after, owned_of};

/// No table names it. The avatar has stood up by then.
const LEAVES_AFTER: Duration = Duration::from_secs(1);

pub(super) fn party_began(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(table) = table_of(&data.quest().tea_party_rules, event.quest_id) else {
        return;
    };

    for (entity, _) in owned_of(world, event.uid, table) {
        end_after(world, entity, LEAVES_AFTER);
    }
}

/// `None` for a step no party begins at.
fn table_of(rules: &TeaPartyOverallRow, step: QuestId) -> Option<GadgetId> {
    rules
        .seating_steps
        .contains(&step)
        .then_some(rules.gadget_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_step_a_party_begins_at_takes_the_table() {
        let rules = TeaPartyOverallRow {
            gadget_id: GadgetId(73177007),
            seating_steps: vec![QuestId(7618003), QuestId(7011402)],
            ..TeaPartyOverallRow::default()
        };

        assert_eq!(table_of(&rules, QuestId(7011402)), Some(GadgetId(73177007)));
        assert_eq!(table_of(&rules, QuestId(7011403)), None);
    }
}
