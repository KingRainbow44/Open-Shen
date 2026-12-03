//! Official `PlayerActivityComp::findActivityDrops`: the drops a player's open activities add.

use open_shen_ecs::prelude::*;
use open_shen_resources::ActivityDropSubject;
use open_shen_types::{DropId, ItemLimitType};

use crate::ids::ActivityCondId;
use crate::record::{Activities, CondState};

/// Each opening activity's rows for `subjects` at `level`, under its type's drop limit type.
pub fn find_activity_drops(
    world: &World,
    player: Entity,
    subjects: &[ActivityDropSubject],
    level: u32,
) -> Vec<(DropId, ItemLimitType)> {
    let Some(activities) = world.get::<Activities>(player) else {
        return Vec::new();
    };
    let tables = world.resource::<GameData>().0.activity();
    let now = world.resource::<WallClock>().now();

    let mut drops = Vec::new();
    for (activity, record) in activities.iter() {
        if !record.is_opening(now) || record.content_closed {
            continue;
        }

        let row = tables.activities.get(activity.0);
        let limit = row.map_or(ItemLimitType::NONE, |row| {
            tables.item_limits.drop_limit(&row.activity_type)
        });
        let is_met = |cond| record.conds.get(&ActivityCondId(cond)) == Some(&CondState::Met);
        let found = tables.drops.find(activity.0, subjects, level, is_met);
        drops.extend(found.into_iter().map(|drop| (drop, limit)));
    }

    drops
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{ActivityDropRow, ActivityDrops, NewActivityType, TypeName};
    use open_shen_types::MonsterId;

    use super::*;
    use crate::ids::ActivityId;
    use crate::record::ActivityRecord;
    use crate::testing::*;

    const BANNER_DROP: DropId = DropId(30_001_000);
    const OTHER_DROP: DropId = DropId(30_001_010);
    const COND_DROP: DropId = DropId(30_001_020);
    const BANNER_DROP_LIMIT: ItemLimitType = ItemLimitType(2_404);
    const DROP_COND: u32 = 5_072_099;

    fn monster_id() -> ActivityDropSubject {
        ActivityDropSubject::MonsterId(MonsterId(21_010_101))
    }

    fn drop_tag() -> ActivityDropSubject {
        ActivityDropSubject::DropTag("丘丘人".into())
    }

    fn row(
        activity_id: u32,
        conds: Vec<u32>,
        subject: ActivityDropSubject,
        drop_id: DropId,
    ) -> ActivityDropRow {
        ActivityDropRow {
            activity_id,
            conds,
            subjects: vec![subject],
            min_level: 1,
            drop_id,
        }
    }

    fn opened() -> Harness {
        let mut tables = activity_tables();
        tables.drops = ActivityDrops::from_rows(vec![
            row(BANNER, Vec::new(), drop_tag(), BANNER_DROP),
            row(OTHER, Vec::new(), drop_tag(), OTHER_DROP),
            row(BANNER, vec![DROP_COND], monster_id(), COND_DROP),
        ]);
        let banner = TypeName::Known(NewActivityType::GeneralBanner);
        tables.item_limits.drops.insert(banner, BANNER_DROP_LIMIT);
        let mut pack = test_pack();
        pack.set_activity(tables);

        Harness::open_in(BANNER, pack)
    }

    fn found(harness: &Harness) -> Vec<(DropId, ItemLimitType)> {
        let subjects = [monster_id(), drop_tag()];
        find_activity_drops(&harness.world, harness.player, &subjects, 30)
    }

    fn edit_banner(harness: &mut Harness, edit: impl FnOnce(&mut ActivityRecord)) {
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        edit(activities.records.get_mut(&ActivityId(BANNER)).unwrap());
    }

    #[test]
    fn an_opening_activity_drops_its_rows_under_its_drop_limit_type() {
        let harness = opened();

        assert_eq!(found(&harness), [(BANNER_DROP, BANNER_DROP_LIMIT)]);
    }

    #[test]
    fn a_row_cond_drops_only_once_the_player_has_met_it() {
        let mut harness = opened();
        edit_banner(&mut harness, |record| {
            record
                .conds
                .insert(ActivityCondId(DROP_COND), CondState::Met);
        });

        let drops = found(&harness);

        let limit = BANNER_DROP_LIMIT;
        assert_eq!(drops, [(BANNER_DROP, limit), (COND_DROP, limit)]);
    }

    #[test]
    fn a_closed_content_drops_nothing() {
        let mut harness = opened();
        edit_banner(&mut harness, |record| record.content_closed = true);

        assert!(found(&harness).is_empty());
    }
}
