//! Origin owners: what a `force_clean_sub_entity` group's members spawn, cleared by config id.

use open_shen_ecs::prelude::*;
use open_shen_types::ConfigId;
use open_shen_world_scene::entity::despawn_entities;
use open_shen_world_scene::ids::InScene;
use tracing::warn;

use crate::group::{FromGroup, Group};
use crate::spawn::MISS;

/// On a sub-entity: the member of a force clean group it was spawned under, at its spawn.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OriginOwner {
    pub group: Entity,
    pub config_id: ConfigId,
}

/// Official `origin_owner_config_id_`: a force clean group's member is its own origin.
pub fn origin_owner(world: &World, entity: Entity) -> Option<OriginOwner> {
    let Some(from) = world.get::<FromGroup>(entity) else {
        return world.get::<OriginOwner>(entity).copied();
    };
    let group = world.get::<Group>(from.group)?;

    group.entry.force_clean_sub_entity.then_some(OriginOwner {
        group: from.group,
        config_id: from.config_id,
    })
}

/// Official `addSubEntityIdToOriginOwnerMap` clears an origin holding more than this first.
const MAX_ORIGIN_SUB_ENTITIES: usize = 100;

/// Official `EntityMgr` create: a groupless entity takes its owner's origin.
pub fn inherit_origin_owner(world: &mut World, entity: Entity, owner: Entity) {
    if world.get::<FromGroup>(entity).is_some() {
        return;
    }
    let Some(origin) = origin_owner(world, owner) else {
        return;
    };

    if sub_entities(world, origin).len() > MAX_ORIGIN_SUB_ENTITIES {
        warn!("origin {origin:?} holds over {MAX_ORIGIN_SUB_ENTITIES} sub-entities, clearing");
        del_sub_entities(world, origin.group, origin.config_id);
    }
    world.entity_mut(entity).insert(origin);
}

/// Official `delSubEntityIdByOriginOwnerConfigId`; a group without the flag keeps them.
pub fn del_sub_entities(world: &mut World, group: Entity, config_id: ConfigId) {
    let flagged = world.get::<Group>(group);
    if !flagged.is_some_and(|held| held.entry.force_clean_sub_entity) {
        return;
    }

    let subs = sub_entities(world, OriginOwner { group, config_id });
    despawn_entities(world, &subs, MISS);
}

/// The live entities holding `origin`, in entity id order as official's `std::set`.
fn sub_entities(world: &mut World, origin: OriginOwner) -> Vec<Entity> {
    let mut subs: Vec<(u32, Entity)> = world
        .query::<(Entity, &OriginOwner, &InScene)>()
        .iter(world)
        .filter(|(_, held, _)| **held == origin)
        .map(|(sub, _, in_scene)| (in_scene.id.raw(), sub))
        .collect();
    subs.sort_unstable();

    subs.into_iter().map(|(_, sub)| sub).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_types::{EntityCategory, Vec3};
    use open_shen_world_scene::aoi::{Visibility, VisionLevel};
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, spawn_entities};

    use super::*;
    use crate::group::GroupMembers;
    use crate::group::MemberKind;
    use crate::testing::{Harness, Setup};

    const POS: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    const REGION: &str = r#"
regions = { { config_id = 3, shape = RegionShape.SPHERE, radius = 5, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { regions = { 3 }, rand_weight = 100 } }
"#;

    /// Group 7 is force clean, 8 is not; each with its region 3 loaded.
    fn loaded() -> (Harness, Entity, [Entity; 2]) {
        let setup = Setup {
            groups: &[(7, POS, REGION), (8, POS, REGION)],
            entry_keys: &[(7, "force_clean_sub_entity = true")],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let groups = [harness.load(scene, 7), harness.load(scene, 8)];
        (harness, scene, groups)
    }

    fn member(harness: &Harness, group: Entity) -> Entity {
        let members = harness.world.get::<GroupMembers>(group).unwrap();
        members.get(MemberKind::Region, ConfigId(3)).unwrap()
    }

    fn sub_entity(harness: &mut Harness, scene: Entity, owner: Entity) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Gadget,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };
        let spawned = spawn_entities(&mut harness.world, vec![(None, spec)], MISS).unwrap()[0];
        inherit_origin_owner(&mut harness.world, spawned, owner);
        spawned
    }

    #[test]
    fn only_a_force_clean_groups_member_is_an_origin_and_its_sub_entities_inherit_it() {
        let (mut harness, scene, [clean, plain]) = loaded();
        let (owner, other) = (member(&harness, clean), member(&harness, plain));
        let origin = OriginOwner {
            group: clean,
            config_id: ConfigId(3),
        };
        assert_eq!(origin_owner(&harness.world, owner), Some(origin));
        assert_eq!(origin_owner(&harness.world, other), None);

        let child = sub_entity(&mut harness, scene, owner);
        let grandchild = sub_entity(&mut harness, scene, child);
        let stray = sub_entity(&mut harness, scene, other);
        assert_eq!(origin_owner(&harness.world, child), Some(origin));
        assert_eq!(origin_owner(&harness.world, grandchild), Some(origin));
        assert_eq!(origin_owner(&harness.world, stray), None);

        inherit_origin_owner(&mut harness.world, other, owner);
        assert_eq!(origin_owner(&harness.world, other), None);
    }

    #[test]
    fn deleting_despawns_that_members_sub_entities_and_leaves_the_member() {
        let (mut harness, scene, [clean, _]) = loaded();
        let owner = member(&harness, clean);
        let subs = [
            sub_entity(&mut harness, scene, owner),
            sub_entity(&mut harness, scene, owner),
        ];

        del_sub_entities(&mut harness.world, clean, ConfigId(9));
        assert!(
            subs.iter()
                .all(|sub| harness.world.get::<InScene>(*sub).is_some())
        );
        del_sub_entities(&mut harness.world, clean, ConfigId(3));
        assert!(
            subs.iter()
                .all(|sub| harness.world.get_entity(*sub).is_err())
        );
        assert!(harness.world.get::<InScene>(owner).is_some());
    }

    #[test]
    fn a_sub_entity_past_an_origins_hundred_clears_the_earlier_ones_first() {
        let (mut harness, scene, [clean, _]) = loaded();
        let owner = member(&harness, clean);
        let earlier: Vec<Entity> = (0..=MAX_ORIGIN_SUB_ENTITIES)
            .map(|_| sub_entity(&mut harness, scene, owner))
            .collect();
        assert!(
            earlier
                .iter()
                .all(|sub| harness.world.get::<InScene>(*sub).is_some())
        );

        let last = sub_entity(&mut harness, scene, owner);

        assert!(
            earlier
                .iter()
                .all(|sub| harness.world.get_entity(*sub).is_err())
        );
        assert!(harness.world.get::<OriginOwner>(last).is_some());
    }

    #[test]
    fn a_group_without_the_flag_deletes_nothing() {
        let (mut harness, scene, [clean, plain]) = loaded();
        let owner = member(&harness, clean);
        let sub = sub_entity(&mut harness, scene, owner);
        let forged = OriginOwner {
            group: plain,
            config_id: ConfigId(3),
        };
        harness.world.entity_mut(sub).insert(forged);

        del_sub_entities(&mut harness.world, plain, ConfigId(3));
        assert!(harness.world.get::<InScene>(sub).is_some());
    }
}
