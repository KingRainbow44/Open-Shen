//! The hate list: every player whose hits reached the monster, credited with its drops.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;
use open_shen_world_combat::{CreatureDamaged, LastDeath};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;

use crate::monster::Monster;
use crate::monster::alert::MonsterAlert;

/// Damage dealt per player, runtime only.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HateList(pub BTreeMap<Uid, f32>);

/// World-combat's `CreatureDamaged` subscriber.
pub(crate) fn on_damaged(world: &mut World, damaged: &CreatureDamaged) {
    let Some(uid) = damaged.attacker_uid else {
        return;
    };
    if world.get::<Monster>(damaged.target).is_none() {
        return;
    }
    let mut monster = world.entity_mut(damaged.target);
    let mut list = monster.entry::<HateList>().or_default().into_mut();
    *list.0.entry(uid).or_default() += damaged.amount;
}

/// Official `getEngagedPlayerOnScene`: the alert set and the players it killed last; hate too.
pub fn engaged_players(world: &World, monster: Entity) -> Vec<Uid> {
    let hated = world
        .get::<HateList>(monster)
        .into_iter()
        .flat_map(|list| list.0.keys().copied());
    let alerted = world
        .get::<MonsterAlert>(monster)
        .into_iter()
        .flat_map(|alert| alert.0.iter())
        .filter_map(|avatar| owner_of(world, *avatar).map(|(_, uid)| uid));
    let mut engaged: BTreeSet<Uid> = hated.chain(alerted).collect();
    engaged.extend(killed_by(world, monster));

    engaged
        .into_iter()
        .filter(|uid| in_monster_scene(world, monster, *uid))
        .collect()
}

/// Official `isKilledByEntity`; `LastDeath.murderer` is one owner hop, not the top owner.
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

    fn hurt(world: &mut World, target: Entity, uid: Option<Uid>, amount: f32) {
        let damaged = CreatureDamaged {
            target,
            attacker: None,
            attacker_uid: uid,
            amount,
            element: ElementType::None,
        };
        on_damaged(world, &damaged);
    }

    #[test]
    fn damage_adds_up_per_player_and_a_hit_without_a_player_is_ignored() {
        let (mut harness, _, monster) = camp();

        hurt(&mut harness.world, monster, Some(OWNER), 10.0);
        hurt(&mut harness.world, monster, Some(OWNER), 5.0);
        hurt(&mut harness.world, monster, None, 99.0);

        let list = harness.world.get::<HateList>(monster).unwrap();
        assert_eq!(list.0, BTreeMap::from([(OWNER, 15.0)]));
    }

    #[test]
    fn engaged_players_are_the_hate_list_still_in_the_monsters_scene() {
        let (mut harness, _, monster) = camp();
        harness.add_guest();
        hurt(&mut harness.world, monster, Some(OWNER), 1.0);
        hurt(&mut harness.world, monster, Some(GUEST), 1.0);

        assert_eq!(engaged_players(&harness.world, monster), [OWNER]);
    }

    #[test]
    fn engaged_players_include_a_player_this_monster_killed_last() {
        let (mut harness, scene, monster) = camp();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        let guest = harness.player(GUEST);
        let other = harness.world.spawn_empty().id();

        harness.world.entity_mut(guest).insert(LastDeath {
            murderer: Some(other),
            ..LastDeath::default()
        });
        assert!(engaged_players(&harness.world, monster).is_empty());

        harness.world.entity_mut(guest).insert(LastDeath {
            murderer: Some(monster),
            ..LastDeath::default()
        });
        assert_eq!(engaged_players(&harness.world, monster), [GUEST]);
    }

    #[test]
    fn damage_to_anything_but_a_monster_is_not_listed() {
        let (mut harness, _, _) = camp();
        let rock = harness.world.spawn_empty().id();

        hurt(&mut harness.world, rock, Some(OWNER), 1.0);

        assert!(harness.world.get::<HateList>(rock).is_none());
    }
}
