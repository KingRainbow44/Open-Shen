//! Official `AsterActivity::initAbilityGroup` and `clearAbilityGroup`, run for every kind.

use open_shen_ecs::prelude::*;
use open_shen_types::{AvatarId, Uid};

use crate::ids::ActivityId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityGroupChange {
    Attach,
    Detach,
}

/// The seam runs it through world-ability's avatar filter (official `addAvatarFilterAbilityGroup`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeActivityAbilityGroups {
    pub uid: Uid,
    pub change: AbilityGroupChange,
    /// The activity's rows naming both, in `index` order.
    pub groups: Vec<(AvatarId, String)>,
}

impl Intent for ChangeActivityAbilityGroups {}

pub(crate) fn attach(world: &mut World, player: Entity, activity: ActivityId) {
    change(world, player, activity, AbilityGroupChange::Attach);
}

pub(crate) fn detach(world: &mut World, player: Entity, activity: ActivityId) {
    change(world, player, activity, AbilityGroupChange::Detach);
}

fn change(world: &mut World, player: Entity, activity: ActivityId, change: AbilityGroupChange) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let groups = avatar_groups(world, activity);
    if groups.is_empty() {
        return;
    }

    let intent = ChangeActivityAbilityGroups {
        uid,
        change,
        groups,
    };
    request(world, intent);
}

/// A row without a group (7.2's Aster rows) or an avatar (fleur fair's, by index) is left out.
fn avatar_groups(world: &World, activity: ActivityId) -> Vec<(AvatarId, String)> {
    let data = world.resource::<GameData>().0.clone();
    let rows = data.activity().ability_groups.iter();
    let named = rows.filter(|row| {
        row.activity_id == activity.0 && row.avatar_id.0 != 0 && !row.ability_group.is_empty()
    });
    named
        .map(|row| (row.avatar_id, row.ability_group.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{
        BANNER, BANNER_AVATAR, BANNER_AVATAR_GROUP, BANNER_SECOND_AVATAR, BANNER_SECOND_GROUP,
        BEGIN, DAY_MS, Harness, OTHER, UID, month,
    };

    fn changes(harness: &Harness) -> Vec<(AbilityGroupChange, Vec<(AvatarId, String)>)> {
        let caught = &harness.caught().ability_groups;
        let pairs = caught.iter().map(|intent| {
            assert_eq!(intent.uid, UID);
            (intent.change, intent.groups.clone())
        });
        pairs.collect()
    }

    fn banner_groups() -> Vec<(AvatarId, String)> {
        vec![
            (BANNER_AVATAR, BANNER_AVATAR_GROUP.to_owned()),
            (BANNER_SECOND_AVATAR, BANNER_SECOND_GROUP.to_owned()),
        ]
    }

    #[test]
    fn a_start_attaches_the_rows_naming_a_group_and_an_avatar() {
        let harness = Harness::open(BANNER);
        assert_eq!(
            changes(&harness),
            [(AbilityGroupChange::Attach, banner_groups())]
        );
    }

    #[test]
    fn an_activity_without_named_rows_sends_nothing() {
        let harness = Harness::open(OTHER);
        assert!(changes(&harness).is_empty());
    }

    #[test]
    fn a_login_attaches_the_groups_of_an_opening_record_again() {
        let mut harness = Harness::open(BANNER);
        harness.relog();
        let attach = (AbilityGroupChange::Attach, banner_groups());
        assert_eq!(changes(&harness), [attach.clone(), attach]);
    }

    #[test]
    fn a_settle_detaches_the_groups() {
        let mut harness = Harness::open(BANNER);

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));

        let groups = banner_groups();
        let expected = [
            (AbilityGroupChange::Attach, groups.clone()),
            (AbilityGroupChange::Detach, groups),
        ];
        assert_eq!(changes(&harness), expected);
    }

    #[test]
    fn a_record_dropped_for_a_newer_schedule_detaches_then_attaches_again() {
        let mut harness = Harness::open(BANNER);

        harness.apply_next(vec![month(2, BANNER)]);

        let groups = banner_groups();
        let expected = [
            (AbilityGroupChange::Attach, groups.clone()),
            (AbilityGroupChange::Detach, groups.clone()),
            (AbilityGroupChange::Attach, groups),
        ];
        assert_eq!(changes(&harness), expected);
    }
}
