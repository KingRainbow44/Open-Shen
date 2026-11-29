//! Official `MistTrialDungeonStatProxy`: a mist trial dungeon's per-player fight statistics.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActivityMistTrialStatRow, MistTrialStatType, TypeName};
use open_shen_types::{DungeonId, EntityCategory, Guid, SkillDepotId, SkillId, Uid};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::players_in_scene;
use tracing::debug;

use crate::element::ElementReactionTriggered;
use crate::hit::AcceptedHit;
use crate::hp::HpReason;
use crate::kill::top_owner;
use crate::props::notify::avatar_owner;

/// Official `GADGET_STATE_GEAR_STOP`, the state a disabled gear stat counts.
const GEAR_STOP: u32 = 202;

/// On a mist trial dungeon's scene entity from its entry, official `enableMistTrialStat`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct MistTrialStats {
    pub dungeon: DungeonId,
    /// Official `Scene::getOwnerUid`: every monster death counts for them.
    pub owner: Uid,
    focus: Focus,
    /// Official `player_stat_value_map_`: stat id to value, per player.
    pub values: BTreeMap<Uid, BTreeMap<u32, u32>>,
    /// Official `player_triggered_element_reaction_type_map_`: reactions a kind stat has seen.
    kinds_seen: BTreeMap<Uid, BTreeMap<u32, BTreeSet<u32>>>,
    /// Official `damage_beard_`: what monsters and gadgets took off the avatars, truncated.
    pub damage_borne: u32,
    /// Official `element_reaction_type_count_map_`, by reaction code.
    pub reaction_counts: BTreeMap<u32, u32>,
    pub burst_count: u32,
    /// Official `strongest_blow_once_`, truncated.
    pub strongest_blow: u32,
    /// Guid 0 until a blow lands.
    pub strongest_blow_avatar: Guid,
    /// Official `dungeon_result_` is set: only hurts and bursts still count.
    pub settled: bool,
}

/// Official `init`'s maps from a key to the stat ids it moves.
#[derive(Clone, Debug, Default, PartialEq)]
struct Focus {
    by_type: BTreeMap<MistTrialStatType, BTreeSet<u32>>,
    by_challenge: BTreeMap<u32, BTreeSet<u32>>,
    by_attack_tag: BTreeMap<String, BTreeSet<u32>>,
    by_gear: BTreeMap<u32, BTreeSet<u32>>,
    by_reaction: BTreeMap<u32, BTreeSet<u32>>,
    /// `ELEMENT_REACTION_TYPE_NUM` stats: stat id to the reactions it counts once each.
    kinds: BTreeMap<u32, BTreeSet<u32>>,
    related_reactions: BTreeSet<u32>,
}

/// Official `updatePlayerStat`'s `triggerMistTrialStatUpdate`, for `DUNGEON_MIST_TRIAL_STAT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MistTrialStatRaised {
    /// Official only reports it while the player is still in this scene.
    pub scene: Entity,
    pub uid: Uid,
    pub dungeon: DungeonId,
    pub stat_id: u32,
    pub delta: u32,
}

impl Event for MistTrialStatRaised {}

type Raised = Vec<(Uid, u32, u32)>;

impl MistTrialStats {
    /// Official `init`: a stat whose param fails to parse, or a type 3.4 lacks, is left out.
    pub fn new(dungeon: DungeonId, owner: Uid, rows: &[&ActivityMistTrialStatRow]) -> Self {
        let mut focus = Focus::default();
        for row in rows {
            let TypeName::Known(kind) = row.stat_name else {
                debug!("mist trial stat {} has a type 3.4 lacks", row.id);
                continue;
            };
            if !focus.key(row.id, kind, row.param.first()) {
                debug!("mist trial stat {} has a bad param {:?}", row.id, row.param);
                continue;
            }
            focus.by_type.entry(kind).or_default().insert(row.id);
        }

        Self {
            dungeon,
            owner,
            focus,
            ..Self::default()
        }
    }

    /// Official `getStatValue`: 0 for a player or stat never moved.
    pub fn value(&self, uid: Uid, stat_id: u32) -> u32 {
        let values = self.values.get(&uid);
        values
            .and_then(|values| values.get(&stat_id))
            .copied()
            .unwrap_or(0)
    }

    /// Official `getStatMap`, empty for a player nothing moved.
    pub fn player_values(&self, uid: Uid) -> BTreeMap<u32, u32> {
        self.values.get(&uid).cloned().unwrap_or_default()
    }

    fn add(&mut self, uid: Uid, stat_id: u32, delta: u32) -> (Uid, u32, u32) {
        let value = self
            .values
            .entry(uid)
            .or_default()
            .entry(stat_id)
            .or_default();
        *value = value.saturating_add(delta);
        (uid, stat_id, delta)
    }

    fn add_typed(&mut self, uid: Uid, kind: MistTrialStatType, delta: u32) -> Raised {
        let stats = self.focus.by_type.get(&kind).cloned().unwrap_or_default();
        stats
            .into_iter()
            .map(|stat_id| self.add(uid, stat_id, delta))
            .collect()
    }

    fn add_keyed(&mut self, uids: &[Uid], stats: Option<&BTreeSet<u32>>) -> Raised {
        let Some(stats) = stats else {
            return Vec::new();
        };
        let mut raised = Vec::new();
        for uid in uids {
            raised.extend(stats.iter().map(|stat_id| self.add(*uid, *stat_id, 1)));
        }
        raised
    }

    /// Official `onCreatureHurt` on an avatar: `gear` when no monster tops the attacker.
    fn avatar_hurt(
        &mut self,
        uid: Uid,
        damage: f32,
        by_monster_or_gadget: bool,
        gear: bool,
    ) -> Raised {
        let mut raised = Vec::new();
        if gear {
            raised.extend(self.add_typed(uid, MistTrialStatType::AttackByGearCount, 1));
        }
        if damage >= 0.0 {
            raised.extend(self.add_typed(uid, MistTrialStatType::BeHurtCount, 1));
        }
        if by_monster_or_gadget {
            self.damage_borne = (self.damage_borne as f32 + damage) as u32;
        }
        raised
    }

    /// Official `onCreatureHurt` on a monster; the float compares with the kept whole blow.
    fn monster_hurt(&mut self, avatar: Guid, damage: f32) {
        if damage > self.strongest_blow as f32 {
            self.strongest_blow = damage as u32;
            self.strongest_blow_avatar = avatar;
        }
    }

    /// Official `onMonsterDie` past its result check; `killer` is the attacking avatar's player.
    fn monster_died(&mut self, killer: Option<Uid>, attack_tag: &str) -> Raised {
        let owner = self.owner;
        let mut raised = self.add_typed(owner, MistTrialStatType::KillMonsterCount, 1);
        if let Some(killer) = killer {
            let tagged = self.focus.by_attack_tag.get(attack_tag).cloned();
            raised.extend(self.add_keyed(&[killer], tagged.as_ref()));
        }
        raised
    }

    /// Official `onMonsterTriggerElementReaction` past its result check.
    fn reaction(&mut self, uid: Uid, reaction: u32) -> Raised {
        *self.reaction_counts.entry(reaction).or_default() += 1;
        if !self.focus.related_reactions.contains(&reaction) {
            return Vec::new();
        }

        let mut raised = Vec::new();
        let kinds: Vec<u32> = self
            .focus
            .kinds
            .iter()
            .filter(|(_, reactions)| reactions.contains(&reaction))
            .map(|(stat_id, _)| *stat_id)
            .collect();
        for stat_id in kinds {
            let seen = self
                .kinds_seen
                .entry(uid)
                .or_default()
                .entry(stat_id)
                .or_default();
            if seen.insert(reaction) {
                raised.push(self.add(uid, stat_id, 1));
            }
        }
        let counted = self.focus.by_reaction.get(&reaction).cloned();
        raised.extend(self.add_keyed(&[uid], counted.as_ref()));
        raised
    }

    /// Official `triggerEnergySkillEvent`.
    fn burst(&mut self, uid: Uid) -> Raised {
        self.burst_count += 1;
        self.add_typed(uid, MistTrialStatType::ElementBurstCount, 1)
    }
}

impl Focus {
    /// Keys a stat by its `param[0]` list; false when the list is missing or fails to parse.
    fn key(&mut self, stat_id: u32, kind: MistTrialStatType, param: Option<&String>) -> bool {
        use MistTrialStatType as T;
        let keyed = matches!(
            kind,
            T::FinishChallengeCount
                | T::KillMonsterByAttackTag
                | T::KillShieldCount
                | T::DisableGearCount
                | T::ElementReactionTypeNum
                | T::ElementReactionCount
        );
        if !keyed {
            return true;
        }
        let Some(param) = param else {
            return false;
        };
        let pieces: Vec<&str> = param.split(',').filter(|piece| !piece.is_empty()).collect();

        if kind == T::KillMonsterByAttackTag {
            for tag in pieces {
                let stats = self.by_attack_tag.entry(tag.to_owned()).or_default();
                stats.insert(stat_id);
            }
            return true;
        }
        let ids: Option<Vec<u32>> = pieces.iter().map(|piece| piece.parse().ok()).collect();
        let Some(ids) = ids else {
            return false;
        };

        let key_each = |map: &mut BTreeMap<u32, BTreeSet<u32>>| {
            for id in &ids {
                map.entry(*id).or_default().insert(stat_id);
            }
        };
        match kind {
            T::FinishChallengeCount => key_each(&mut self.by_challenge),
            T::DisableGearCount => key_each(&mut self.by_gear),
            T::ElementReactionCount => {
                key_each(&mut self.by_reaction);
                self.related_reactions.extend(&ids);
            }
            T::ElementReactionTypeNum => {
                self.related_reactions.extend(&ids);
                self.kinds.insert(stat_id, ids.iter().copied().collect());
            }
            // Keyed by monster weapon gadgets, whose deaths nothing reports yet.
            _ => {}
        }
        true
    }
}

/// Official `enableMistTrialStat` with the level's `statisticsIdList`; a missing row is skipped.
pub fn enable(world: &mut World, scene: Entity, dungeon: DungeonId, owner: Uid, stat_ids: &[u32]) {
    let data = world.resource::<GameData>().0.clone();
    let stats = &data.activity().mist_trial_stats;
    let mut rows = Vec::with_capacity(stat_ids.len());
    for id in stat_ids {
        match stats.get(*id) {
            Some(row) => rows.push(row),
            None => debug!("mist trial stat {id} of dungeon {dungeon} has no row"),
        }
    }

    let stats = MistTrialStats::new(dungeon, owner, &rows);
    world.entity_mut(scene).insert(stats);
}

/// Official `DungeonScene::settle` setting its result; the values stay for the settle to read.
pub fn settle(world: &mut World, scene: Entity) {
    if let Some(mut stats) = world.get_mut::<MistTrialStats>(scene) {
        stats.settled = true;
    }
}

/// Official `onChallengeFinish`: a won challenge's stats move for every player in the scene.
pub fn on_challenge_finished(world: &mut World, scene: Entity, index: u32, success: bool) {
    let uids = players_in_scene(world, scene);
    update(world, scene, |stats| {
        if stats.settled || !success {
            return Vec::new();
        }
        let keyed = stats.focus.by_challenge.get(&index).cloned();
        stats.add_keyed(&uids, keyed.as_ref())
    });
}

/// Official `onGagdetStateChange`: a gear stopping moves its stats for every player in the scene.
pub fn on_gadget_state(world: &mut World, scene: Entity, gadget_id: u32, state: u32) {
    let uids = players_in_scene(world, scene);
    update(world, scene, |stats| {
        if stats.settled || state != GEAR_STOP {
            return Vec::new();
        }
        let keyed = stats.focus.by_gear.get(&gadget_id).cloned();
        stats.add_keyed(&uids, keyed.as_ref())
    });
}

/// Official `onMonsterTriggerElementReaction`; the server's own hit reactions reach only watchers.
pub(crate) fn on_reaction(world: &mut World, triggered: &ElementReactionTriggered) {
    let Some(uid) = triggered.source_uid.filter(|_| triggered.by_avatar) else {
        return;
    };
    let Some(scene) = world.get::<InScene>(triggered.target).map(|at| at.scene) else {
        return;
    };

    update(world, scene, |stats| {
        if stats.settled {
            return Vec::new();
        }
        stats.reaction(uid, triggered.reaction.0)
    });
}

/// Official `onCreatureHurt`, after the hit's `doHurt`; a settled dungeon still counts it.
pub(crate) fn on_hurt(world: &mut World, hit: &AcceptedHit) {
    if !matches!(
        hit.reason,
        HpReason::SubAvatar | HpReason::SubMonster | HpReason::SubGear
    ) {
        return;
    }
    let Some(scene) = world.get::<InScene>(hit.defender).map(|at| at.scene) else {
        return;
    };
    if world.get::<MistTrialStats>(scene).is_none() {
        return;
    }

    match world.get::<EntityKind>(hit.defender).map(|kind| kind.0) {
        Some(EntityCategory::Avatar) => {
            let Some((_, uid)) = avatar_owner(world, hit.defender) else {
                return;
            };
            let attacker_kind = hit
                .attacker
                .and_then(|attacker| world.get::<EntityKind>(attacker))
                .map(|kind| kind.0);
            let by_monster_or_gadget = matches!(
                attacker_kind,
                Some(EntityCategory::Monster | EntityCategory::Gadget)
            );
            let gear = hit.reason == HpReason::SubGear
                && hit
                    .attacker
                    .is_some_and(|attacker| !monster_tops(world, attacker));
            update(world, scene, |stats| {
                stats.avatar_hurt(uid, hit.damage, by_monster_or_gadget, gear)
            });
        }
        Some(EntityCategory::Monster) => {
            let avatar = hit
                .attacker
                .and_then(|attacker| attacking_avatar(world, attacker));
            let Some((guid, _)) = avatar.and_then(|avatar| avatar_owner(world, avatar)) else {
                return;
            };
            if let Some(mut stats) = world.get_mut::<MistTrialStats>(scene) {
                stats.monster_hurt(Guid(guid), hit.damage);
            }
        }
        _ => {}
    }
}

/// Official `DungeonScene::onMonsterDie`, before the result is set.
pub(crate) fn on_killed(
    world: &mut World,
    scene: Entity,
    killed: Entity,
    killer: Option<Entity>,
    attack_tag: Option<&str>,
) {
    if world.get::<EntityKind>(killed).map(|kind| kind.0) != Some(EntityCategory::Monster) {
        return;
    }
    let avatar = killer.and_then(|killer| attacking_avatar(world, killer));
    let killer_uid = avatar
        .and_then(|avatar| avatar_owner(world, avatar))
        .map(|(_, uid)| uid);

    update(world, scene, |stats| {
        if stats.settled {
            return Vec::new();
        }
        stats.monster_died(killer_uid, attack_tag.unwrap_or_default())
    });
}

/// Official `Avatar::onChangeHp`'s `onAvatarHeal`: a rise of an owned avatar's HP, truncated.
pub(crate) fn on_heal(world: &mut World, avatar: Entity, delta: f32) {
    if delta <= 0.0 {
        return;
    }
    let Some(scene) = world.get::<InScene>(avatar).map(|at| at.scene) else {
        return;
    };
    let Some((_, uid)) = avatar_owner(world, avatar) else {
        return;
    };

    update(world, scene, |stats| {
        if stats.settled {
            return Vec::new();
        }
        stats.add_typed(uid, MistTrialStatType::RecoverHpCount, delta as u32)
    });
}

/// Official `DungeonScene::onSkillEvent`'s `onEnergySkillEvent`: the caster's depot burst.
pub(crate) fn on_skill(world: &mut World, scene: Entity, caster: Entity, skill: SkillId) {
    if world.get::<MistTrialStats>(scene).is_none() {
        return;
    }
    let Some((_, uid)) = avatar_owner(world, caster) else {
        return;
    };
    let Some(depot) = world
        .get::<AvatarSceneInfo>(caster)
        .map(|info| info.0.skill_depot_id)
    else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let is_burst = data
        .avatar()
        .skill_depots
        .get(SkillDepotId(depot))
        .is_some_and(|row| row.energy_skill == skill);
    if !is_burst {
        return;
    }

    update(world, scene, |stats| stats.burst(uid));
}

/// Runs `change` on the scene's stats, then raises what it moved.
fn update(world: &mut World, scene: Entity, change: impl FnOnce(&mut MistTrialStats) -> Raised) {
    let Some(mut stats) = world.get_mut::<MistTrialStats>(scene) else {
        return;
    };
    let dungeon = stats.dungeon;
    let raised = change(&mut stats);

    for (uid, stat_id, delta) in raised {
        let event = MistTrialStatRaised {
            scene,
            uid,
            dungeon,
            stat_id,
            delta,
        };
        emit(world, event);
    }
}

/// The gear branch counts unless a monster tops the attacker.
fn monster_tops(world: &World, attacker: Entity) -> bool {
    top_owner(world, attacker).is_some_and(|top| {
        world.get::<EntityKind>(top) == Some(&EntityKind(EntityCategory::Monster))
    })
}

/// Official: the attacker as an avatar, else its top owner as one.
fn attacking_avatar(world: &World, attacker: Entity) -> Option<Entity> {
    if world.get::<Avatar>(attacker).is_some() {
        return Some(attacker);
    }
    top_owner(world, attacker).filter(|top| world.get::<Avatar>(*top).is_some())
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ElementType, FightProp};

    use super::*;
    use crate::element::ReactionType;
    use crate::hit::{PendingHits, apply_pending_hits};
    use crate::props::testing::with_base;
    use crate::testing::{GUID, OWNER, Scene};

    const GUEST: Uid = Uid(10002);

    fn row(id: u32, kind: MistTrialStatType, param: &str) -> ActivityMistTrialStatRow {
        ActivityMistTrialStatRow {
            id,
            stat_name: TypeName::Known(kind),
            param: vec![param.to_owned(), String::new(), String::new()],
        }
    }

    /// 7.2's schedule 5022001 and 5054001 rows, one of each type the dungeons count.
    fn rows() -> Vec<ActivityMistTrialStatRow> {
        use MistTrialStatType as T;
        vec![
            row(1, T::FinishChallengeCount, "1,2,3,101"),
            row(2, T::AttackByGearCount, ""),
            row(3, T::KillMonsterByAttackTag, "FallingAttack"),
            row(5, T::RecoverHpCount, ""),
            row(9, T::KillMonsterByAttackTag, "ExtraAttack,NormalAttack_01"),
            row(11, T::BeHurtCount, ""),
            row(16, T::DisableGearCount, "70350215,70350216"),
            row(17, T::ElementReactionTypeNum, "1,2,8"),
            row(20, T::ElementReactionCount, "2,7"),
            row(22, T::ElementBurstCount, ""),
            row(24, T::KillMonsterCount, ""),
        ]
    }

    fn stats() -> MistTrialStats {
        let rows = rows();
        let rows: Vec<&ActivityMistTrialStatRow> = rows.iter().collect();
        MistTrialStats::new(DungeonId(7100), OWNER, &rows)
    }

    #[test]
    fn init_keys_each_stat_by_its_param() {
        let stats = stats();

        assert_eq!(stats.focus.by_challenge[&101], BTreeSet::from([1]));
        assert_eq!(
            stats.focus.by_attack_tag["ExtraAttack"],
            BTreeSet::from([9])
        );
        assert_eq!(stats.focus.by_gear[&70350216], BTreeSet::from([16]));
        assert_eq!(stats.focus.by_reaction[&7], BTreeSet::from([20]));
        assert_eq!(stats.focus.kinds[&17], BTreeSet::from([1, 2, 8]));
        assert_eq!(stats.focus.related_reactions, BTreeSet::from([1, 2, 7, 8]));
        assert_eq!(
            stats.focus.by_type[&MistTrialStatType::KillMonsterCount],
            BTreeSet::from([24])
        );
    }

    #[test]
    fn a_bad_param_a_missing_param_or_a_newer_type_is_left_out() {
        let bad = row(4, MistTrialStatType::FinishChallengeCount, "1,x");
        let missing = ActivityMistTrialStatRow {
            param: Vec::new(),
            ..row(8, MistTrialStatType::DisableGearCount, "")
        };
        let newer = ActivityMistTrialStatRow {
            stat_name: TypeName::Unknown("MIST_TRIAL_STAT_TYPE_HIT_MONSTER_BY_ATTACK_TAG".into()),
            ..row(33, MistTrialStatType::None, "ExtraAttack")
        };

        let stats = MistTrialStats::new(DungeonId(9702), OWNER, &[&bad, &missing, &newer]);

        assert!(stats.focus.by_type.is_empty());
        assert!(stats.focus.by_challenge.is_empty());
        assert!(stats.focus.by_attack_tag.is_empty());
    }

    #[test]
    fn an_avatar_hurt_counts_the_hit_the_gear_and_what_monsters_took() {
        let mut stats = stats();

        let raised = stats.avatar_hurt(OWNER, 120.7, true, false);
        stats.avatar_hurt(OWNER, 30.6, true, true);
        stats.avatar_hurt(OWNER, 500.0, false, false);

        assert_eq!(raised, [(OWNER, 11, 1)]);
        assert_eq!(stats.value(OWNER, 11), 3);
        assert_eq!(stats.value(OWNER, 2), 1);
        assert_eq!(stats.damage_borne, 150);
    }

    #[test]
    fn the_strongest_blow_takes_a_hit_over_the_kept_whole_blow() {
        let mut stats = stats();
        let other = Guid::new(OWNER, 8);

        stats.monster_hurt(GUID, 1500.9);
        stats.monster_hurt(other, 1500.0);
        let kept = (stats.strongest_blow, stats.strongest_blow_avatar);
        stats.monster_hurt(other, 1500.5);

        assert_eq!(kept, (1500, GUID));
        assert_eq!(
            (stats.strongest_blow, stats.strongest_blow_avatar),
            (1500, other)
        );
    }

    #[test]
    fn a_monster_death_counts_for_the_owner_and_by_the_killing_tag() {
        let mut stats = stats();

        stats.monster_died(Some(GUEST), "NormalAttack_01");
        stats.monster_died(None, "");
        stats.monster_died(Some(GUEST), "Elemental_Burst");

        assert_eq!(stats.value(OWNER, 24), 3);
        assert_eq!(stats.value(GUEST, 9), 1);
        assert_eq!(stats.value(GUEST, 24), 0);
        assert_eq!(stats.player_values(GUEST), BTreeMap::from([(9, 1)]));
    }

    #[test]
    fn a_kind_stat_counts_each_reaction_once_and_a_count_stat_every_time() {
        let mut stats = stats();

        for reaction in [2, 2, 7, 8, 12] {
            stats.reaction(OWNER, reaction);
        }

        assert_eq!(stats.value(OWNER, 17), 2);
        assert_eq!(stats.value(OWNER, 20), 3);
        assert_eq!(stats.value(GUEST, 17), 0);
        assert_eq!(
            stats.reaction_counts,
            BTreeMap::from([(2, 2), (7, 1), (8, 1), (12, 1)])
        );
    }

    #[test]
    fn a_burst_counts_for_its_player_and_the_dungeon() {
        let mut stats = stats();

        let raised = stats.burst(OWNER);
        stats.burst(GUEST);

        assert_eq!(raised, [(OWNER, 22, 1)]);
        assert_eq!(stats.burst_count, 2);
    }

    /// An avatar and a 500 HP monster in a mist trial dungeon.
    fn dungeon() -> (Scene, Entity, Entity) {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));
        let stage = scene.scene;
        scene.world.entity_mut(stage).insert(stats());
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

    fn held(scene: &Scene) -> MistTrialStats {
        scene
            .world
            .get::<MistTrialStats>(scene.scene)
            .cloned()
            .unwrap()
    }

    #[test]
    fn hits_and_a_kill_in_the_dungeon_reach_its_stats() {
        let (mut scene, avatar, monster) = dungeon();

        hit(&mut scene, monster, avatar, HpReason::SubMonster, 80.0);
        hit(&mut scene, avatar, monster, HpReason::SubAvatar, 600.0);

        let stats = held(&scene);
        assert_eq!(stats.value(OWNER, 11), 1);
        assert_eq!(stats.damage_borne, 80);
        assert_eq!(
            (stats.strongest_blow, stats.strongest_blow_avatar),
            (600, GUID)
        );
        assert_eq!(stats.value(OWNER, 24), 1);
        let raised = scene.events::<MistTrialStatRaised>();
        let moved: Vec<u32> = raised.iter().map(|event| event.stat_id).collect();
        assert_eq!(moved, [11, 24]);
        assert!(raised.iter().all(|event| event.dungeon == DungeonId(7100)));
    }

    #[test]
    fn a_settled_dungeon_counts_hurts_but_no_kill_heal_gear_or_challenge() {
        let (mut scene, avatar, monster) = dungeon();
        let stage = scene.scene;
        settle(&mut scene.world, stage);

        hit(&mut scene, monster, avatar, HpReason::SubMonster, 80.0);
        on_heal(&mut scene.world, avatar, 50.0);
        on_gadget_state(&mut scene.world, stage, 70350215, GEAR_STOP);
        on_challenge_finished(&mut scene.world, stage, 1, true);
        hit(&mut scene, avatar, monster, HpReason::SubAvatar, 600.0);

        let stats = held(&scene);
        assert_eq!(stats.player_values(OWNER), BTreeMap::from([(11, 1)]));
    }

    fn reported(target: Entity, source: Entity, by_avatar: bool) -> ElementReactionTriggered {
        ElementReactionTriggered {
            target,
            source,
            reaction: ReactionType::STREAM,
            source_uid: Some(OWNER),
            by_avatar,
        }
    }

    #[test]
    fn a_reported_reaction_counts_for_the_triggering_avatars_player() {
        let (mut scene, avatar, monster) = dungeon();

        on_reaction(&mut scene.world, &reported(monster, avatar, true));

        let stats = held(&scene);
        assert_eq!(
            stats.player_values(OWNER),
            BTreeMap::from([(17, 1), (20, 1)])
        );
        assert_eq!(stats.reaction_counts, BTreeMap::from([(2, 1)]));
    }

    #[test]
    fn a_reaction_a_monster_triggered_counts_nothing() {
        let (mut scene, _, monster) = dungeon();
        let other = scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));

        on_reaction(&mut scene.world, &reported(monster, other, false));

        assert_eq!(held(&scene), stats());
    }

    #[test]
    fn a_stopped_gear_a_won_challenge_and_a_heal_count_for_the_players_in_the_scene() {
        let (mut scene, avatar, _) = dungeon();
        let stage = scene.scene;

        on_gadget_state(&mut scene.world, stage, 70350215, GEAR_STOP);
        on_gadget_state(&mut scene.world, stage, 70350216, 201);
        on_challenge_finished(&mut scene.world, stage, 101, true);
        on_challenge_finished(&mut scene.world, stage, 2, false);
        on_heal(&mut scene.world, avatar, 49.9);

        let stats = held(&scene);
        assert_eq!(
            stats.player_values(OWNER),
            BTreeMap::from([(1, 1), (5, 49), (16, 1)])
        );
    }
}
