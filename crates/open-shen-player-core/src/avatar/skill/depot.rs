//! Traveler elements: moving an avatar to the candidate depot of another element.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarSkillDepotChangeNotify, Retcode};
use open_shen_resources::{AvatarIdentityType, AvatarTables, WorldAreaType};
use open_shen_types::{ElementType, Guid, SceneId, SceneType, SkillDepotId};

use crate::avatar::trial::TrialAvatar;
use crate::avatar::{AvatarDepots, info, open_depots, props};
use crate::event::{PlayerEventKind, emit_player};
use crate::scene_progress::is_area_unlocked;
use crate::team::facts::WorldFacts;

/// Built only by the checks here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepotPlan {
    avatar: Entity,
    depot: SkillDepotId,
}

/// A statue's level 1 area, unlocked by the world owner.
pub fn check_change_element(
    world: &World,
    player: Entity,
    scene: SceneId,
    area_id: u32,
) -> Result<DepotPlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let in_world_scene = data
        .scene()
        .scenes
        .get(scene)
        .is_some_and(|row| row.scene_type == SceneType::World);
    if WorldFacts::of(world, player).scene_id != scene || !in_world_scene {
        return Err(Retcode::FAIL);
    }

    let owner = world.resource::<WorldOwner>().uid;
    let owner = world
        .resource::<PlayerIndex>()
        .get(owner)
        .ok_or(Retcode::FAIL)?;
    if !is_area_unlocked(world, owner, scene, area_id) {
        return Err(Retcode::AREA_LOCKED);
    }

    let element = data
        .scene()
        .world_areas
        .iter()
        .find(|row| row.area_type == WorldAreaType::Level1 && row.area_id1 == area_id)
        .map_or(ElementType::None, |row| row.element_type);
    if element == ElementType::None || !current_is_master(world, player, data.avatar()) {
        return Err(Retcode::FAIL);
    }

    check_change_element_to(world, player, element)
}

/// Any but `AVATAR_IDENTITY_MASTER` is refused, though 7.2's 10000117 has candidates too.
fn current_is_master(world: &World, player: Entity, tables: &AvatarTables) -> bool {
    let avatar_id = world
        .get::<ActiveTeam>(player)
        .and_then(|team| world.get::<Avatar>(team.current))
        .map(|avatar| avatar.avatar_id);
    let row = avatar_id.and_then(|avatar_id| tables.avatars.get(avatar_id));

    row.is_some_and(|row| row.avatar_identity_type == AvatarIdentityType::Master)
}

/// The checks of an element or depot change, on the current avatar.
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

/// A lent Traveler of the team may change to any depot of its own, as a quest fight asks.
pub fn check_change_trial_depot(
    world: &World,
    player: Entity,
    depot: SkillDepotId,
) -> Result<DepotPlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let holds = |avatar: Entity| {
        let avatar_id = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
        let row = avatar_id.and_then(|avatar_id| data.avatar().avatars.get(avatar_id));
        row.is_some_and(|row| row.cand_skill_depot_ids.contains(&depot))
    };

    let team = world.get::<ActiveTeam>(player).ok_or(Retcode::FAIL)?;
    let lent = team
        .avatars
        .iter()
        .copied()
        .find(|avatar| world.get::<TrialAvatar>(*avatar).is_some() && holds(*avatar));
    let avatar = lent.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;

    let depots = world.get::<AvatarDepots>(avatar).ok_or(Retcode::FAIL)?;
    if depots.current == depot {
        return Err(Retcode::SKILL_DEPOT_IS_THE_SAME);
    }

    Ok(DepotPlan { avatar, depot })
}

impl DepotPlan {
    pub fn avatar(&self) -> Entity {
        self.avatar
    }
}

/// Changes the element past its checks.
///
/// The caller zeroes the old element's energy first.
pub fn change_element(world: &mut World, plan: DepotPlan) {
    let avatar = plan.avatar;
    let Some(mut depots) = world.get::<AvatarDepots>(avatar).cloned() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let old = depot_element(data.avatar(), depots.current);
    depots.current = plan.depot;
    world
        .entity_mut(avatar)
        .insert(depots)
        .remove::<SkillCooldowns>();
    open_depots(world, avatar, data.avatar());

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
        special_proud_skill_list: avatar_info.special_proud_skill_list,
        skill_level_map: avatar_info.skill_level_map,
        proud_skill_extra_level_map: avatar_info.proud_skill_extra_level_map,
        talent_id_list: avatar_info.talent_id_list,
        core_proud_skill_level: avatar_info.core_proud_skill_level,
        unlocked_skill_depot_id_list: avatar_info.unlocked_skill_depot_id_list,
        ..Default::default()
    };

    let recipient = match info::scene_of(world, avatar) {
        Some(scene) => Recipient::Scene { scene, except: None },
        None => Recipient::Player(owner),
    };

    send(world, recipient, notify);
    info::notify_skill_info(world, avatar);

    let changed = PlayerEventKind::ElementChanged {
        guid: Guid(avatar_info.guid),
        old,
        new: depot_element(data.avatar(), plan.depot),
    };

    emit_player(world, owner_entity, changed);
}

/// The current element of an avatar entity, a copy included.
pub fn element(world: &World, avatar: Entity) -> ElementType {
    let Some(depots) = world.get::<AvatarDepots>(avatar) else {
        return ElementType::None;
    };
    let data = world.resource::<GameData>().0.clone();

    depot_element(data.avatar(), depots.current)
}

/// The energy skill's element, `None` without one.
fn depot_element(tables: &AvatarTables, depot: SkillDepotId) -> ElementType {
    let skill = tables
        .skill_depots
        .get(depot)
        .and_then(|depot| tables.skills.get(depot.energy_skill));
    skill.map_or(ElementType::None, |skill| skill.cost_elem_type)
}

/// The first candidate whose energy skill costs `element`.
///
/// A candidate without rows fails it all.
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
    use open_shen_proto::game::{ActionReasonType, AvatarSkillInfoNotify};
    use open_shen_types::{MainQuestId, QuestId, SkillId, Uid};

    use super::*;
    use crate::avatar::props::depot_abilities;
    use crate::avatar::skill::TalentId;
    use crate::avatar::trial::TrialGrant;
    use crate::avatar::{AddNotify, WorldAvatarView, by_id, obtain};
    use crate::basic::born::set_born_data;
    use crate::basic::testing::{
        AETHER, AETHER_TRIAL, AETHER_WIND_DEPOT, CAND_DEPOT_AVATAR, Harness, SPECIAL_PROUD_QUEST,
        TALENTS, UID,
    };
    use crate::scene_progress::tests::{DUNGEON, OTHER_WORLD, TEYVAT};
    use crate::scene_progress::unlock_area;

    const GUEST: Uid = Uid(10_002);

    fn depot_notifies(harness: &mut Harness) -> Vec<(Recipient, AvatarSkillDepotChangeNotify)> {
        harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|out| Some((out.to, out.packet.try_into().ok()?)))
            .collect()
    }

    fn skill_infos(harness: &mut Harness) -> Vec<(Recipient, AvatarSkillInfoNotify)> {
        harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|out| Some((out.to, out.packet.try_into().ok()?)))
            .collect()
    }

    /// The shared normal attack, mid cooldown on the player clock.
    fn cooling_attack(harness: &mut Harness, avatar: Entity) {
        let now = harness
            .world
            .get::<PausableClock>(harness.player)
            .unwrap()
            .now_ms();
        let cooling = SkillCooldown { start_ms: now, full_cd_ms: [6_000].into() };
        let cooldowns = SkillCooldowns([(SkillId(90011), cooling)].into());
        harness.world.entity_mut(avatar).insert(cooldowns);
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

    /// Aether stands in Teyvat, whose area 1 holds the Wind statue.
    fn at_the_wind_statue() -> (Harness, Entity) {
        let (mut harness, avatar) = born();
        let facts = WorldFacts { scene_id: TEYVAT, ..WorldFacts::default() };
        harness.world.entity_mut(harness.player).insert(facts);

        (harness, avatar)
    }

    fn unlock_statue_area(harness: &mut Harness) {
        assert!(unlock_area(&mut harness.world, harness.player, TEYVAT, 1));
        harness.sent();
    }

    #[test]
    fn a_statue_area_moves_the_traveler_to_its_element() {
        let (mut harness, avatar) = at_the_wind_statue();
        unlock_statue_area(&mut harness);

        let plan = check_change_element(&harness.world, harness.player, TEYVAT, 1).unwrap();

        assert_eq!(plan.avatar(), avatar);
        assert_eq!(plan.depot, AETHER_WIND_DEPOT);
    }

    #[test]
    fn the_area_must_be_an_unlocked_level_one_area_of_the_world_scene_the_player_is_in() {
        let (mut harness, _) = at_the_wind_statue();
        let check = |harness: &Harness, scene, area| {
            check_change_element(&harness.world, harness.player, scene, area)
        };

        assert_eq!(check(&harness, TEYVAT, 1), Err(Retcode::AREA_LOCKED));
        unlock_statue_area(&mut harness);
        assert_eq!(check(&harness, OTHER_WORLD, 1), Err(Retcode::FAIL));
        assert_eq!(check(&harness, TEYVAT, 42), Err(Retcode::AREA_LOCKED));

        let in_dungeon = WorldFacts { scene_id: DUNGEON, ..WorldFacts::default() };
        harness.world.entity_mut(harness.player).insert(in_dungeon);
        assert_eq!(check(&harness, DUNGEON, 1), Err(Retcode::FAIL));
    }

    #[test]
    fn a_guest_resonates_with_the_areas_the_world_owner_unlocked() {
        let (mut harness, _) = at_the_wind_statue();
        let guest = harness
            .registry
            .restore_player(
                &mut harness.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        let facts = WorldFacts {
            scene_id: TEYVAT,
            in_own_world: false,
            ..WorldFacts::default()
        };

        harness.world.entity_mut(guest).insert(facts);
        assert!(unlock_area(&mut harness.world, guest, TEYVAT, 1));
        harness.settle();
        harness.sent();

        let refused = check_change_element(&harness.world, guest, TEYVAT, 1);

        assert_eq!(refused, Err(Retcode::AREA_LOCKED));
    }

    #[test]
    fn only_the_traveler_resonates_at_a_statue() {
        let (mut harness, _) = at_the_wind_statue();
        unlock_statue_area(&mut harness);
        obtain(
            &mut harness.world,
            harness.player,
            CAND_DEPOT_AVATAR,
            ActionReasonType::ADD_AVATAR,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, harness.player, CAND_DEPOT_AVATAR).unwrap();
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        harness.world.entity_mut(harness.player).insert(team);

        let refused = check_change_element(&harness.world, harness.player, TEYVAT, 1);

        assert_eq!(refused, Err(Retcode::FAIL));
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
    fn only_a_lent_traveler_changes_to_a_depot_a_quest_fight_names() {
        let (mut harness, avatar) = born();
        let player = harness.player;
        let own = check_change_trial_depot(&harness.world, player, AETHER_WIND_DEPOT);

        let grant = TrialGrant::Quest { main: MainQuestId(7037), quest: QuestId(703740) };
        let lent = TrialAvatar { trial_id: AETHER_TRIAL, grant };
        harness.world.entity_mut(avatar).insert(lent);
        let plan = check_change_trial_depot(&harness.world, player, AETHER_WIND_DEPOT);
        let foreign = check_change_trial_depot(&harness.world, player, SkillDepotId(702));
        change_element(&mut harness.world, plan.unwrap());

        assert_eq!(own, Err(Retcode::CAN_NOT_FIND_AVATAR));
        assert_eq!(foreign, Err(Retcode::CAN_NOT_FIND_AVATAR));
        let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, AETHER_WIND_DEPOT);
        let again = check_change_trial_depot(&harness.world, player, AETHER_WIND_DEPOT);
        assert_eq!(again, Err(Retcode::SKILL_DEPOT_IS_THE_SAME));
    }

    /// The special proud skills of the wind depot its owner finished `SPECIAL_PROUD_QUEST` for.
    fn wind_specials(harness: &mut Harness, avatar: Entity) -> Vec<u32> {
        harness.finish_quest(SPECIAL_PROUD_QUEST.0);
        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());

        info::avatar_info(&harness.world, avatar)
            .unwrap()
            .special_proud_skill_list
    }

    #[test]
    fn only_the_player_s_own_traveler_opens_a_special_proud_skill_at_an_element_change() {
        let (mut harness, avatar) = born();
        let own = wind_specials(&mut harness, avatar);

        let (mut harness, avatar) = born();
        let grant = TrialGrant::Quest { main: MainQuestId(7037), quest: QuestId(703740) };
        let lent = TrialAvatar { trial_id: AETHER_TRIAL, grant };
        harness.world.entity_mut(avatar).insert(lent);
        let lent = wind_specials(&mut harness, avatar);

        assert_eq!(own, [903_501]);
        assert!(lent.is_empty(), "{lent:?}");
    }

    #[test]
    fn a_depot_change_clears_every_skill_cooldown_and_sends_no_empty_skill_info() {
        let (mut harness, avatar) = born();
        cooling_attack(&mut harness, avatar);

        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());

        let cooldowns = harness.world.get::<SkillCooldowns>(avatar);
        assert!(cooldowns.is_none_or(|cooldowns| cooldowns.0.is_empty()));
        assert!(skill_infos(&mut harness).is_empty());
    }

    #[test]
    fn a_depot_change_resends_the_skill_info_of_the_new_depot() {
        let (mut harness, avatar) = born();
        cooling_attack(&mut harness, avatar);
        let mut depots = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
        let wind = depots.depots.entry(AETHER_WIND_DEPOT).or_default();
        wind.talents.insert(TalentId(TALENTS[2]));
        harness.world.entity_mut(avatar).insert(depots);

        let plan = check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        change_element(&mut harness.world, plan.unwrap());

        let infos = skill_infos(&mut harness);
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].0, Recipient::Player(UID));
        let listed: Vec<u32> = infos[0].1.skill_map.keys().copied().collect();
        assert_eq!(listed, [90032]);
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

        let scene = Recipient::Scene { scene: Entity::PLACEHOLDER, except: None };
        let recipients: Vec<Recipient> = depot_notifies(&mut harness)
            .into_iter()
            .map(|(to, _)| to)
            .collect();
        assert_eq!(recipients, [scene]);
    }
}
