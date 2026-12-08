//! Extra drops from the scene owner's open activities when a monster dies.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activity_drop::find_activity_drops;
use open_shen_proto::game::{ActionReasonType, GadgetBornType};
use open_shen_resources::ActivityDropSubject;
use open_shen_world_gadget::MonsterDied;
use open_shen_world_gadget::loot::trifle::DropOrigin;

use crate::seam::monster_drop::{drop_for, player_level};

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(on_monster_died);
}

/// Drops each open activity's items once per activity drop owner.
///
/// Runs after the script and kill drops.
fn on_monster_died(world: &mut World, died: &MonsterDied) {
    if died.activity_drop_owners.is_empty() {
        return;
    }

    let owner = world.resource::<WorldOwner>().uid;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    let subjects = monster_subjects(died);
    let drops = find_activity_drops(world, owner, &subjects, died.level);

    for (drop, item_limit) in drops {
        for uid in &died.activity_drop_owners {
            let origin = DropOrigin {
                scene: died.scene,
                pos: died.pos,
                rot: died.rot,
                source: died.entity_id,
                born: GadgetBornType::MONSTER_DIE,
                owner: *uid,
                reason: ActionReasonType::ACTIVITY_MONSTER_DROP,
                item_limit,
                room: died.room,
            };

            let level = player_level(world, *uid);
            drop_for(world, &origin, drop, 1, level);
        }
    }
}

/// The keys an activity drop can match: monster id, drop tag and climate area.
///
/// The drop tag is offered only when the monster has no script drop id.
fn monster_subjects(died: &MonsterDied) -> Vec<ActivityDropSubject> {
    let mut subjects = vec![ActivityDropSubject::MonsterId(died.monster_id)];
    if died.drop.is_none()
        && let Some(tag) = died.drop_tag.as_ref().filter(|tag| !tag.is_empty())
    {
        subjects.push(ActivityDropSubject::DropTag(tag.clone()));
    }

    subjects.push(ActivityDropSubject::ClimateArea(died.climate_area));

    subjects
}

#[cfg(test)]
mod tests {
    use open_shen_types::{
        ConfigId, DropId, EntityCategory, EntityId, GroupId, ItemLimitType, MonsterId, Vec3,
    };
    use open_shen_world_gadget::MonsterKind;

    use super::*;

    fn died(drop: Option<DropId>, drop_tag: Option<&str>, climate_area: u32) -> MonsterDied {
        MonsterDied {
            scene: Entity::PLACEHOLDER,
            entity_id: EntityId::new(EntityCategory::Monster, 1).unwrap(),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            room: 0,
            killer: None,
            monster_id: MonsterId(21_010_101),
            group_id: GroupId(0),
            config_id: ConfigId(0),
            owners: Vec::new(),
            script_drop_owners: Vec::new(),
            kill_drop_owners: Vec::new(),
            activity_drop_owners: Vec::new(),
            kind: MonsterKind::Ordinary,
            drop,
            drop_tag: drop_tag.map(str::to_owned),
            drop_limit: ItemLimitType::NONE,
            level: 1,
            kill_drop: None,
            kill_score: 0,
            climate_area,
        }
    }

    #[test]
    fn a_tag_dropping_monster_offers_its_id_tag_and_climate_area() {
        let subjects = monster_subjects(&died(None, Some("丘丘人"), 1));

        assert_eq!(
            subjects,
            [
                ActivityDropSubject::MonsterId(MonsterId(21_010_101)),
                ActivityDropSubject::DropTag("丘丘人".into()),
                ActivityDropSubject::ClimateArea(1),
            ]
        );
    }

    #[test]
    fn a_monster_with_a_script_drop_id_offers_no_drop_tag() {
        let subjects = monster_subjects(&died(Some(DropId(3001)), Some("丘丘人"), 0));

        assert_eq!(
            subjects,
            [
                ActivityDropSubject::MonsterId(MonsterId(21_010_101)),
                ActivityDropSubject::ClimateArea(0),
            ]
        );
    }
}
