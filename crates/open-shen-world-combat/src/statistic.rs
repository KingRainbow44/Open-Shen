//! Official `DungeonFightStatistic`: a scene's hit, kill and skill sums per avatar.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::AvatarSkillDepotRow;
use open_shen_types::{AvatarId, EntityCategory, SkillDepotId, SkillId};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::InScene;

use crate::hit::AcceptedHit;
use crate::hp::HpReason;
use crate::kill::{MAX_OWNER_HOPS, gadget_owner};

/// On a scene entity: the scene's hits, kills and skills count while it is there.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DungeonFightStatistic {
    pub kills: BTreeMap<AvatarId, u32>,
    /// Official `max_single_damage_pair`: the avatar of the highest hit on a monster, truncated.
    pub highest_hit: (AvatarId, u32),
    pub damage_taken: BTreeMap<AvatarId, f32>,
    /// Official `normal_skill_count_map`: the depot's `skills[1]`, the elemental skill.
    pub normal_skills: BTreeMap<AvatarId, u32>,
    pub bursts: BTreeMap<AvatarId, u32>,
}

impl DungeonFightStatistic {
    pub(crate) fn add_damage_taken(&mut self, avatar: AvatarId, reason: HpReason, damage: f32) {
        if counts(reason) {
            *self.damage_taken.entry(avatar).or_default() += damage;
        }
    }

    /// Official compares against the kept value as a float and keeps the truncated damage.
    pub(crate) fn add_damage_dealt(&mut self, avatar: AvatarId, reason: HpReason, damage: f32) {
        if counts(reason) && damage > self.highest_hit.1 as f32 {
            self.highest_hit = (avatar, damage as u32);
        }
    }

    pub(crate) fn add_kill(&mut self, avatar: AvatarId) {
        *self.kills.entry(avatar).or_default() += 1;
    }

    /// Official `initSkillDepot` types: the energy skill is a burst, `skills[1]` a normal skill.
    pub(crate) fn add_skill(
        &mut self,
        avatar: AvatarId,
        depot: &AvatarSkillDepotRow,
        skill: SkillId,
    ) {
        let counted = if skill == depot.energy_skill {
            &mut self.bursts
        } else if depot.skills.get(1) == Some(&skill) {
            &mut self.normal_skills
        } else {
            return;
        };
        *counted.entry(avatar).or_default() += 1;
    }
}

/// Official `onCreatureHurt` counts only `CHANGE_HP_SUB_AVATAR` and `CHANGE_HP_SUB_MONSTER`.
fn counts(reason: HpReason) -> bool {
    matches!(reason, HpReason::SubAvatar | HpReason::SubMonster)
}

/// Whose sum a hit moves.
enum Counted {
    Taken(AvatarId),
    Dealt(AvatarId),
}

/// Official `DungeonScene::onCreatureHurt`'s statistic, after the hit's `doHurt`.
pub(crate) fn on_hurt(world: &mut World, hit: &AcceptedHit) {
    let Some(scene) = world.get::<InScene>(hit.defender).map(|at| at.scene) else {
        return;
    };
    let Some(counted) = counted_hit(world, hit) else {
        return;
    };
    let Some(mut statistic) = world.get_mut::<DungeonFightStatistic>(scene) else {
        return;
    };

    match counted {
        Counted::Taken(avatar) => statistic.add_damage_taken(avatar, hit.reason, hit.damage),
        Counted::Dealt(avatar) => statistic.add_damage_dealt(avatar, hit.reason, hit.damage),
    }
}

fn counted_hit(world: &World, hit: &AcceptedHit) -> Option<Counted> {
    match world.get::<EntityKind>(hit.defender)?.0 {
        EntityCategory::Avatar => Some(Counted::Taken(avatar_id(world, hit.defender)?)),
        EntityCategory::Monster => Some(Counted::Dealt(attacking_avatar(world, hit.attacker?)?)),
        _ => None,
    }
}

/// Official `onMonsterDie`'s statistic: a kill by an avatar, or by a gadget it tops.
pub(crate) fn on_killed(world: &mut World, scene: Entity, killed: Entity, killer: Option<Entity>) {
    let monster = world.get::<EntityKind>(killed) == Some(&EntityKind(EntityCategory::Monster));
    let avatar = killer.and_then(|killer| attacking_avatar(world, killer));
    if let (true, Some(avatar)) = (monster, avatar)
        && let Some(mut statistic) = world.get_mut::<DungeonFightStatistic>(scene)
    {
        statistic.add_kill(avatar);
    }
}

/// Official `onSkillEvent`'s statistic: the caster's skill typed by its depot.
pub(crate) fn on_skill(world: &mut World, scene: Entity, caster: Entity, skill: SkillId) {
    if world.get::<DungeonFightStatistic>(scene).is_none() {
        return;
    }
    let Some(avatar) = avatar_id(world, caster) else {
        return;
    };
    let Some(depot) = world
        .get::<AvatarSceneInfo>(caster)
        .map(|info| info.0.skill_depot_id)
    else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().skill_depots.get(SkillDepotId(depot)) else {
        return;
    };

    if let Some(mut statistic) = world.get_mut::<DungeonFightStatistic>(scene) {
        statistic.add_skill(avatar, row, skill);
    }
}

fn avatar_id(world: &World, entity: Entity) -> Option<AvatarId> {
    world.get::<Avatar>(entity).map(|avatar| avatar.avatar_id)
}

/// Official: the attacker as an avatar, else its top owner as one.
fn attacking_avatar(world: &World, attacker: Entity) -> Option<AvatarId> {
    if let Some(avatar) = avatar_id(world, attacker) {
        return Some(avatar);
    }

    let mut top = gadget_owner(world, attacker)?;
    for _ in 0..MAX_OWNER_HOPS {
        match gadget_owner(world, top) {
            Some(owner) => top = owner,
            None => return avatar_id(world, top),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ElementType, FightProp};

    use super::*;
    use crate::hit::{PendingHits, apply_pending_hits};
    use crate::props::testing::with_base;
    use crate::testing::{AVATAR_ID, Scene};

    const KEQING: AvatarId = AvatarId(10000042);
    const BENNETT: AvatarId = AvatarId(10000032);

    #[test]
    fn only_avatar_and_monster_hits_count() {
        let mut statistic = DungeonFightStatistic::default();

        statistic.add_damage_taken(KEQING, HpReason::SubMonster, 120.5);
        statistic.add_damage_taken(KEQING, HpReason::SubAvatar, 10.0);
        statistic.add_damage_taken(KEQING, HpReason::SubFall, 500.0);
        statistic.add_damage_dealt(KEQING, HpReason::SubGear, 9000.0);

        assert_eq!(statistic.damage_taken, BTreeMap::from([(KEQING, 130.5)]));
        assert_eq!(statistic.highest_hit, (AvatarId(0), 0));
    }

    #[test]
    fn the_highest_hit_takes_a_bigger_hit_truncated() {
        let mut statistic = DungeonFightStatistic::default();

        statistic.add_damage_dealt(KEQING, HpReason::SubAvatar, 1500.9);
        statistic.add_damage_dealt(BENNETT, HpReason::SubMonster, 1500.0);
        statistic.add_damage_dealt(BENNETT, HpReason::SubAvatar, 900.0);
        let kept = statistic.highest_hit;
        statistic.add_damage_dealt(BENNETT, HpReason::SubAvatar, 2000.0);

        assert_eq!(kept, (KEQING, 1500));
        assert_eq!(statistic.highest_hit, (BENNETT, 2000));
    }

    #[test]
    fn the_burst_and_the_second_skill_count_and_the_normal_attack_does_not() {
        let depot = AvatarSkillDepotRow {
            skills: vec![SkillId(10421), SkillId(10422), SkillId(0)],
            energy_skill: SkillId(10425),
            ..AvatarSkillDepotRow::default()
        };
        let mut statistic = DungeonFightStatistic::default();

        for skill in [10421, 10422, 10425, 10425, 0] {
            statistic.add_skill(KEQING, &depot, SkillId(skill));
        }

        assert_eq!(statistic.normal_skills, BTreeMap::from([(KEQING, 1)]));
        assert_eq!(statistic.bursts, BTreeMap::from([(KEQING, 2)]));
    }

    /// An avatar and a 500 HP monster in a scene that counts.
    fn counting_scene() -> (Scene, Entity, Entity) {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));
        let stage = scene.scene;
        scene
            .world
            .entity_mut(stage)
            .insert(DungeonFightStatistic::default());
        (scene, avatar, monster)
    }

    fn hit(scene: &mut Scene, attacker: Entity, defender: Entity, reason: HpReason, damage: f32) {
        let hit = AcceptedHit {
            defender,
            attacker: Some(attacker),
            attacker_uid: None,
            reason,
            damage,
            element: ElementType::None,
            critical: false,
            source: Default::default(),
        };
        scene.world.resource_mut::<PendingHits>().0.push(hit);
        apply_pending_hits(&mut scene.world);
    }

    fn statistic(scene: &Scene) -> DungeonFightStatistic {
        scene
            .world
            .get::<DungeonFightStatistic>(scene.scene)
            .cloned()
            .unwrap()
    }

    #[test]
    fn hits_in_a_counting_scene_reach_the_statistic() {
        let (mut scene, avatar, monster) = counting_scene();

        hit(&mut scene, monster, avatar, HpReason::SubMonster, 80.0);
        hit(&mut scene, avatar, monster, HpReason::SubAvatar, 120.0);

        let statistic = statistic(&scene);
        assert_eq!(statistic.damage_taken, BTreeMap::from([(AVATAR_ID, 80.0)]));
        assert_eq!(statistic.highest_hit, (AVATAR_ID, 120));
    }

    #[test]
    fn a_monster_killed_by_an_avatar_counts_a_kill() {
        let (mut scene, avatar, monster) = counting_scene();

        hit(&mut scene, avatar, monster, HpReason::SubAvatar, 600.0);

        assert_eq!(statistic(&scene).kills, BTreeMap::from([(AVATAR_ID, 1)]));
    }
}
