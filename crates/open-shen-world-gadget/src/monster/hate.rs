//! The players a monster's death credits.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;
use open_shen_world_combat::LastDeath;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;

use crate::monster::alert::MonsterAlert;

/// The owners of the alert set and the players it killed last, while in its scene.
///
/// Players that only damaged it are not included.
pub fn engaged_players(world: &World, monster: Entity) -> Vec<Uid> {
    let alerted = world
        .get::<MonsterAlert>(monster)
        .into_iter()
        .flat_map(|alert| alert.0.iter())
        .filter_map(|avatar| owner_of(world, *avatar).map(|(_, uid)| uid));
    let mut engaged: BTreeSet<Uid> = alerted.collect();
    engaged.extend(killed_by(world, monster));

    engaged
        .into_iter()
        .filter(|uid| in_monster_scene(world, monster, *uid))
        .collect()
}

/// Lists who killed the monster: `LastDeath.murderer` is one owner hop, not the top owner.
fn killed_by(world: &World, monster: Entity) -> Vec<Uid> {
    let index = world.resource::<PlayerIndex>();
    let mut killed = Vec::new();
    for (uid, player) in index.iter() {
        let last = world.get::<LastDeath>(player);
        if last.is_some_and(|last| last.murderer == Some(monster)) {
            killed.push(uid);
        }
    }

    killed
}

pub(crate) fn in_monster_scene(world: &World, monster: Entity, uid: Uid) -> bool {
    let Some(in_scene) = world.get::<InScene>(monster) else {
        return false;
    };

    world
        .resource::<PlayerIndex>()
        .get(uid)
        .and_then(|player| world.get::<ScenePresence>(player))
        .is_some_and(|presence| presence.scene == in_scene.scene)
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ElementType, Vec3};
    use open_shen_world_combat::CreatureDamaged;

    use super::*;
    use crate::testing::{GUEST, HILI, Harness, OWNER};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn camp() -> (Harness, Entity, Entity) {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");

        (harness, scene, monster)
    }

    #[test]
    fn a_player_who_only_hurt_the_monster_is_not_engaged() {
        let (mut harness, scene, monster) = camp();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);

        let damaged = CreatureDamaged {
            target: monster,
            attacker: None,
            attacker_uid: Some(GUEST),
            amount: 10.0,
            element: ElementType::None,
            critical: false,
            ability: None,
        };

        emit(&mut harness.world, damaged);
        harness.settle();

        assert!(engaged_players(&harness.world, monster).is_empty());
    }

    #[test]
    fn engaged_players_leave_out_an_alerted_player_outside_the_monsters_scene() {
        let (mut harness, _, monster) = camp();
        harness.add_guest();
        let guest = harness.player(GUEST);

        let alert = MonsterAlert(BTreeSet::from([guest]));
        harness.world.entity_mut(monster).insert(alert);

        assert!(engaged_players(&harness.world, monster).is_empty());
    }

    #[test]
    fn engaged_players_include_a_player_this_monster_killed_last() {
        let (mut harness, scene, monster) = camp();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        let guest = harness.player(GUEST);
        let other = harness.world.spawn_empty().id();

        harness
            .world
            .entity_mut(guest)
            .insert(LastDeath { murderer: Some(other), ..LastDeath::default() });
        assert!(engaged_players(&harness.world, monster).is_empty());

        harness
            .world
            .entity_mut(guest)
            .insert(LastDeath { murderer: Some(monster), ..LastDeath::default() });
        assert_eq!(engaged_players(&harness.world, monster), [GUEST]);
    }
}
