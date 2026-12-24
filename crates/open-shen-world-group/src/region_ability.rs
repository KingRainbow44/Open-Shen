//! The ability groups a region lends a player while its avatar stands inside.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::RegionScript;
use open_shen_world_ability::{GroupTarget, attach_ability_groups, detach_ability_groups};

use crate::region::ScriptRegion;

const TARGETS: [GroupTarget; 2] = [GroupTarget::Team, GroupTarget::Avatars];

/// A script's `ability_group_list` and `team_ability_group_list`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegionAbilityGroups {
    avatars: BTreeSet<String>,
    team: BTreeSet<String>,
}

impl RegionAbilityGroups {
    pub(crate) fn from_script(script: &RegionScript) -> Self {
        Self {
            avatars: script.ability_group_list.iter().cloned().collect(),
            team: script.team_ability_group_list.iter().cloned().collect(),
        }
    }

    fn of(&self, target: GroupTarget) -> &BTreeSet<String> {
        match target {
            GroupTarget::Avatars => &self.avatars,
            GroupTarget::Team => &self.team,
        }
    }

    fn of_mut(&mut self, target: GroupTarget) -> &mut BTreeSet<String> {
        match target {
            GroupTarget::Avatars => &mut self.avatars,
            GroupTarget::Team => &mut self.team,
        }
    }

    fn is_empty(&self) -> bool {
        self.avatars.is_empty() && self.team.is_empty()
    }
}

/// On the player, runtime only.
#[derive(Component, Debug, Default)]
pub(crate) struct LentAbilityGroups {
    /// The regions the avatar stands in, with what they list.
    regions: BTreeMap<Entity, RegionAbilityGroups>,
    /// Only what a region attached. One another system held first stays that system's.
    attached: RegionAbilityGroups,
}

pub(crate) fn lend(world: &mut World, player: Entity, region: Entity) {
    let Some(groups) = world
        .get::<ScriptRegion>(region)
        .map(|region| region.ability_groups.clone())
        .filter(|groups| !groups.is_empty())
    else {
        return;
    };

    let mut attached = RegionAbilityGroups::default();
    for target in TARGETS {
        for name in groups.of(target) {
            if attach_ability_groups(world, player, target, [name.as_str()]) {
                attached.of_mut(target).insert(name.clone());
            }
        }
    }

    let mut entity = world.entity_mut(player);
    let mut lent = entity.entry::<LentAbilityGroups>().or_default().into_mut();
    for target in TARGETS {
        let names = std::mem::take(attached.of_mut(target));
        lent.attached.of_mut(target).extend(names);
    }
    lent.regions.insert(region, groups);
}

/// A name another region around the avatar lists too stays.
pub(crate) fn take_back(world: &mut World, player: Entity, region: Entity) {
    let Some(mut lent) = world.get_mut::<LentAbilityGroups>(player) else {
        return;
    };
    let Some(groups) = lent.regions.remove(&region) else {
        return;
    };

    let LentAbilityGroups { regions, attached } = &mut *lent;
    let gone = TARGETS.map(|target| {
        let names: Vec<String> = groups
            .of(target)
            .iter()
            .filter(|name| {
                !regions
                    .values()
                    .any(|other| other.of(target).contains(*name))
            })
            .filter(|name| attached.of_mut(target).remove(*name))
            .cloned()
            .collect();

        (target, names)
    });

    for (target, names) in gone {
        detach_ability_groups(world, player, target, names.iter().map(String::as_str));
    }
}

/// A despawned region raises no leave.
pub(crate) fn drop_gone_regions(world: &mut World) {
    let Some(mut holders) = world.try_query::<(Entity, &LentAbilityGroups)>() else {
        return;
    };

    let gone: Vec<(Entity, Entity)> = holders
        .iter(world)
        .flat_map(|(player, lent)| lent.regions.keys().map(move |region| (player, *region)))
        .filter(|(_, region)| world.get::<ScriptRegion>(*region).is_none())
        .collect();
    for (player, region) in gone {
        take_back(world, player, region);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;
    use open_shen_world_ability::AbilityGroups;
    use open_shen_world_scene::entity::despawn_entities;

    use super::*;
    use crate::group::MemberKind;
    use crate::spawn::MISS;
    use crate::testing::{Harness, OWNER, SOURCE_GROUP, Setup, TEAM_GROUP};

    const OUTSIDE: Vec3 = Vec3::new(100.0, 0.0, 100.0);
    const IN_THE_FIRST: Vec3 = Vec3::new(500.0, 0.0, 500.0);
    const IN_BOTH: Vec3 = Vec3::new(508.0, 0.0, 500.0);
    const IN_THE_SECOND: Vec3 = Vec3::new(520.0, 0.0, 500.0);

    fn script() -> String {
        format!(
            r#"
regions = {{
    {{ config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = {{ x = 500, y = 0, z = 500 }},
      ability_group_list = {{ "{SOURCE_GROUP}" }}, team_ability_group_list = {{ "{TEAM_GROUP}" }} }},
    {{ config_id = 2, shape = RegionShape.SPHERE, radius = 10, pos = {{ x = 515, y = 0, z = 500 }},
      team_ability_group_list = {{ "{TEAM_GROUP}" }} }},
}}
init_config = {{ suite = 1 }}
suites = {{ {{ regions = {{ 1, 2 }}, rand_weight = 100 }} }}
"#
        )
    }

    struct Stage {
        harness: Harness,
        group: Entity,
        player: Entity,
        avatar: Entity,
    }

    fn stage() -> Stage {
        let source = script();
        let setup = Setup {
            groups: &[(7, IN_THE_FIRST, &source)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let player = harness.enter(OWNER, scene, OUTSIDE);
        let avatar = harness.avatar(OWNER, scene, OUTSIDE);
        let group = harness.load(scene, 7);
        harness.tick();

        Stage { harness, group, player, avatar }
    }

    impl Stage {
        /// The team's groups, then the avatars'.
        fn held(&self) -> [Vec<String>; 2] {
            TARGETS.map(|target| {
                let groups = self.harness.world.get::<AbilityGroups>(self.player);
                groups.map_or_else(Vec::new, |groups| {
                    groups.held(target).iter().cloned().collect()
                })
            })
        }
    }

    #[test]
    fn a_regions_ability_groups_are_held_only_inside() {
        let mut stage = stage();
        assert_eq!(stage.held(), [vec![], vec![]] as [Vec<String>; 2]);

        stage.harness.walk(stage.avatar, IN_THE_FIRST);
        assert_eq!(stage.held(), [vec![TEAM_GROUP], vec![SOURCE_GROUP]]);

        stage.harness.walk(stage.avatar, OUTSIDE);
        assert_eq!(stage.held(), [vec![], vec![]] as [Vec<String>; 2]);
    }

    #[test]
    fn a_group_two_regions_list_stays_until_the_last_is_left() {
        let mut stage = stage();
        stage.harness.walk(stage.avatar, IN_THE_FIRST);
        stage.harness.walk(stage.avatar, IN_BOTH);

        stage.harness.walk(stage.avatar, IN_THE_SECOND);
        assert_eq!(stage.held()[0], [TEAM_GROUP]);
        assert!(stage.held()[1].is_empty());

        stage.harness.walk(stage.avatar, OUTSIDE);
        assert!(stage.held()[0].is_empty());
    }

    #[test]
    fn a_group_held_before_the_region_outlives_it() {
        let mut stage = stage();
        let world = &mut stage.harness.world;
        attach_ability_groups(world, stage.player, GroupTarget::Team, [TEAM_GROUP]);

        stage.harness.walk(stage.avatar, IN_THE_FIRST);
        stage.harness.walk(stage.avatar, OUTSIDE);

        assert_eq!(stage.held(), [vec![TEAM_GROUP], vec![]]);
    }

    #[test]
    fn a_despawned_region_takes_its_groups_back() {
        let mut stage = stage();
        stage.harness.walk(stage.avatar, IN_THE_FIRST);
        let region = stage
            .harness
            .member(stage.group, MemberKind::Region, 1)
            .unwrap();

        despawn_entities(&mut stage.harness.world, &[region], MISS);
        stage.harness.tick();

        assert_eq!(stage.held(), [vec![], vec![]] as [Vec<String>; 2]);
    }
}
