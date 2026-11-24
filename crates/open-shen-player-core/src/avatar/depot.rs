//! Traveler elements: moving an avatar to the candidate depot of another element.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarSkillDepotChangeNotify, Retcode};
use open_shen_resources::AvatarTables;
use open_shen_types::{ElementType, Guid, SkillDepotId};

use super::{AvatarCore, AvatarDepots, info, props};
use crate::event::{PlayerEventKind, emit_player};

/// Built only by `check_change_element_to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepotPlan {
    avatar: Entity,
    depot: SkillDepotId,
}

/// Official `Avatar::changeElemType` and `changeSkillDepotId`'s checks, on the current avatar.
pub fn check_change_element_to(
    world: &World,
    player: Entity,
    element: ElementType,
) -> Result<DepotPlan, Retcode> {
    let avatar = world
        .get::<ActiveTeam>(player)
        .ok_or(Retcode::FAIL)?
        .current;
    let avatar_id = world.get::<Avatar>(avatar).ok_or(Retcode::FAIL)?.avatar_id;
    let current = world
        .get::<AvatarDepots>(avatar)
        .ok_or(Retcode::FAIL)?
        .current;
    let data = world.resource::<GameData>().0.clone();
    let row = data.avatar().avatars.get(avatar_id).ok_or(Retcode::FAIL)?;

    let depot = element_depot(data.avatar(), &row.cand_skill_depot_ids, element)?;
    if depot == current {
        return Err(Retcode::SKILL_DEPOT_IS_THE_SAME);
    }

    Ok(DepotPlan { avatar, depot })
}

impl DepotPlan {
    pub fn avatar(&self) -> Entity {
        self.avatar
    }
}

/// Official `changeSkillDepotId` past its checks; the caller zeroes the old element's energy first.
pub fn change_element(world: &mut World, plan: DepotPlan) {
    let avatar = plan.avatar;
    let (Some(mut depots), Some(core)) = (
        world.get::<AvatarDepots>(avatar).cloned(),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let old = depot_element(data.avatar(), depots.current);
    depots.current = plan.depot;
    depots.open_current(data.avatar(), core.promote_level);
    world.entity_mut(avatar).insert(depots);

    props::rebuild_base(world, avatar);
    props::rebuild_talent(world, avatar);
    props::rebuild_depot(world, avatar);
    info::write_scene_info(world, avatar);

    let (Some(avatar_info), Some((owner_entity, owner))) =
        (info::avatar_info(world, avatar), owner_of(world, avatar))
    else {
        return;
    };
    let notify = AvatarSkillDepotChangeNotify {
        avatar_guid: avatar_info.guid,
        entity_id: info::entity_id(world, avatar),
        skill_depot_id: plan.depot.0,
        proud_skill_list: avatar_info.inherent_proud_skill_list,
        skill_level_map: avatar_info.skill_level_map,
        proud_skill_extra_level_map: avatar_info.proud_skill_extra_level_map,
        talent_id_list: avatar_info.talent_id_list,
        core_proud_skill_level: avatar_info.core_proud_skill_level,
        unlocked_skill_depot_id_list: avatar_info.unlocked_skill_depot_id_list,
        ..Default::default()
    };
    let to = match info::scene_of(world, avatar) {
        Some(scene) => Recipient::Scene {
            scene,
            except: None,
        },
        None => Recipient::Player(owner),
    };
    send(world, to, notify);

    let changed = PlayerEventKind::ElementChanged {
        guid: Guid(avatar_info.guid),
        old,
        new: depot_element(data.avatar(), plan.depot),
    };
    emit_player(world, owner_entity, changed);
}

/// Official `Avatar::getCurElementType`: the energy skill's element, `None` without one.
fn depot_element(tables: &AvatarTables, depot: SkillDepotId) -> ElementType {
    let skill = tables
        .skill_depots
        .get(depot)
        .and_then(|depot| tables.skills.get(depot.energy_skill));
    skill.map_or(ElementType::None, |skill| skill.cost_elem_type)
}

/// The first candidate whose energy skill costs `element`; a candidate without rows fails it all.
fn element_depot(
    tables: &AvatarTables,
    candidates: &[SkillDepotId],
    element: ElementType,
) -> Result<SkillDepotId, Retcode> {
    for &candidate in candidates {
        let depot = tables.skill_depots.get(candidate).ok_or(Retcode::FAIL)?;
        if depot.energy_skill.0 == 0 {
            continue;
        }
        let energy = tables.skills.get(depot.energy_skill).ok_or(Retcode::FAIL)?;
        if energy.cost_elem_type == element {
            return Ok(candidate);
        }
    }

    Err(Retcode::FAIL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::WorldAvatarView;
    use crate::avatar::props::depot_abilities;
    use crate::basic::born::set_born_data;
    use crate::basic::testing::{AETHER, AETHER_WIND_DEPOT, Harness, UID};

    fn depot_notifies(harness: &mut Harness) -> Vec<(Recipient, AvatarSkillDepotChangeNotify)> {
        harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|out| Some((out.to, out.packet.try_into().ok()?)))
            .collect()
    }

    fn born() -> (Harness, Entity) {
        let mut harness = Harness::spawned();
        set_born_data(&mut harness.world, harness.player, AETHER, "Aether").unwrap();
        harness.settle();
        harness.sent();
        let avatar = harness
            .world
            .get::<ActiveTeam>(harness.player)
            .unwrap()
            .current;
        (harness, avatar)
    }

    #[test]
    fn the_wind_depot_is_the_candidate_whose_energy_skill_costs_wind() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let candidates = [SkillDepotId(9001), AETHER_WIND_DEPOT];

        let wind = element_depot(data.avatar(), &candidates, ElementType::Wind);
        let fire = element_depot(data.avatar(), &candidates, ElementType::Fire);
        let missing = element_depot(data.avatar(), &[SkillDepotId(42)], ElementType::Wind);

        assert_eq!(wind, Ok(AETHER_WIND_DEPOT));
        assert_eq!(fire, Err(Retcode::FAIL));
        assert_eq!(missing, Err(Retcode::FAIL));
    }

    #[test]
    fn changing_to_wind_moves_the_current_avatar_and_tells_the_client() {
        let (mut harness, avatar) = born();

        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());
        let again = check_change_element_to(&harness.world, harness.player, ElementType::Wind);

        let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, AETHER_WIND_DEPOT);
        assert!(depots.depots.contains_key(&AETHER_WIND_DEPOT));
        let data = harness.world.resource::<GameData>().0.clone();
        let granted: Vec<_> = harness
            .world
            .get::<GrantedAbilities>(avatar)
            .unwrap()
            .all()
            .collect();
        assert_eq!(granted, depot_abilities(data.avatar(), AETHER_WIND_DEPOT));
        let notifies = depot_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].0, Recipient::Player(UID));
        assert_eq!(notifies[0].1.skill_depot_id, AETHER_WIND_DEPOT.0);
        assert_eq!(again, Err(Retcode::SKILL_DEPOT_IS_THE_SAME));
    }

    #[test]
    fn changing_element_tells_the_watchers_the_old_and_new_element() {
        let (mut harness, avatar) = born();
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;

        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());
        harness.settle();

        let changed = PlayerEventKind::ElementChanged {
            guid,
            old: ElementType::None,
            new: ElementType::Wind,
        };
        assert!(harness.events().contains(&changed));
    }

    #[test]
    fn the_unlocked_depot_list_names_every_depot_the_avatar_has_used() {
        let (mut harness, avatar) = born();
        let first = harness.world.get::<AvatarDepots>(avatar).unwrap().current;
        let born_info = super::info::avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(born_info.unlocked_skill_depot_id_list, [first.0]);

        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());

        let mut both = [first.0, AETHER_WIND_DEPOT.0];
        both.sort_unstable();
        let info = super::info::avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.unlocked_skill_depot_id_list, both);
        let scene = harness.world.get::<AvatarSceneInfo>(avatar).unwrap();
        assert_eq!(scene.0.unlocked_skill_depot_id_list, both);
        let notifies = depot_notifies(&mut harness);
        assert_eq!(notifies[0].1.unlocked_skill_depot_id_list, both);
    }

    #[test]
    fn an_avatar_in_a_scene_tells_that_scene_of_its_new_depot() {
        let (mut harness, _) = born();
        harness.world.insert_resource(WorldAvatarView {
            scene: Some(|_, _| Some(Entity::PLACEHOLDER)),
            ..WorldAvatarView::default()
        });

        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());

        let scene = Recipient::Scene {
            scene: Entity::PLACEHOLDER,
            except: None,
        };
        let recipients: Vec<Recipient> = depot_notifies(&mut harness)
            .into_iter()
            .map(|(to, _)| to)
            .collect();
        assert_eq!(recipients, [scene]);
    }
}
