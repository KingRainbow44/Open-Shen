//! Deaths: `kill`, the kill events, the die records late hits resolve through, die invincible.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MotionState;
use open_shen_resources::{ConfigAbility, ConstValues, KillSelfType};
use open_shen_types::{
    ElementType, EntityCategory, EntityId, Guid, PlayerDieType, Retcode, Uid, UnixMillis,
};
use open_shen_world_scene::entity::{EntityKind, PlayerOwned};
use open_shen_world_scene::events::{AvatarOutOfBounds, MonsterOutOfBounds};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::{current_avatar, on_field};
use tracing::debug;

use crate::drown::is_boss;
use crate::energy::zero_energy;
use crate::hp::{HpChange, HpOutcome, HpReason, change_hp, die_info, forced_die_type};
use crate::life::{is_alive, set_dead_keeping_hp};
use crate::mist_trial;
use crate::props::FightProps;
use crate::props::notify::avatar_owner;
use crate::satiation::reset_satiation;
use crate::stamina::StaminaMotion;
use crate::statistic;

/// Official `clearDieCreatureRecord` forgets a death a second after it.
const DIE_RECORD_LIFETIME: Duration = Duration::from_secs(1);
const DIE_INVINCIBLE: &str = "CONST_VALUE_DIE_INVINCIBLE_CONFIG";
/// Official `EntityType` 39, the excel's `Lightning` gadgets.
const ENVIR_GADGET_TYPE: u32 = 39;

/// A creature that just died, so a hit or invoke it sent before dying still resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DieRecord {
    pub scene: Entity,
    pub entity_id: EntityId,
    pub owner: Option<Uid>,
    /// What a late hit from it counts as.
    pub hit_reason: HpReason,
    pub died_at: UnixMillis,
    /// The modifiers it carried, through `KillHooks::dead_modifiers`.
    pub modifiers: Vec<DeadModifier>,
}

impl DieRecord {
    pub fn modifier_applier(
        &self,
        server_buff: bool,
        instanced_modifier_id: u32,
    ) -> Option<EntityId> {
        self.modifiers
            .iter()
            .find(|modifier| {
                modifier.server_buff == server_buff
                    && modifier.instanced_modifier_id == instanced_modifier_id
            })
            .map(|modifier| modifier.applier)
    }
}

/// A modifier on a creature when it died, keyed as an `AbilityIdentifier` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadModifier {
    pub server_buff: bool,
    pub instanced_modifier_id: u32,
    pub applier: EntityId,
}

/// Official `Scene::die_creature_record_map_`, oldest first.
#[derive(Resource, Debug, Default)]
pub struct DieRecords(VecDeque<DieRecord>);

impl DieRecords {
    pub fn find(&self, scene: Entity, entity_id: EntityId, now: UnixMillis) -> Option<&DieRecord> {
        self.0.iter().rev().find(|record| {
            record.scene == scene && record.entity_id == entity_id && !expired(record, now)
        })
    }

    /// A record stamped after this death was left by a clock set back, and would block the front.
    fn push(&mut self, record: DieRecord) {
        let now = record.died_at;
        self.0
            .retain(|kept| !expired(kept, now) && kept.died_at <= now);
        self.0.push_back(record);
    }
}

fn expired(record: &DieRecord, now: UnixMillis) -> bool {
    now > record.died_at.saturating_add(DIE_RECORD_LIFETIME)
}

/// Every creature death through `change_hp`; world-gadget runs the monster and gadget pipelines.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureDied {
    pub entity: Entity,
    pub scene: Entity,
    /// Official `findOriginalPlayer` of the killer.
    pub killer: Option<Uid>,
    pub killer_entity: Option<Entity>,
    pub reason: HpReason,
    pub attack_tag: Option<String>,
    pub kill_self_type: KillSelfType,
    /// The killing change's `ban_drop`: no die drop, as official `is_ban_all_drop_`.
    pub ban_drop: bool,
    /// The killing hit's element; `None` for a death by anything but a hit.
    pub hit_element: Option<ElementType>,
    /// The killing change's ability, official `ChangeHpContext::ability_wtr`.
    pub ability: Option<Arc<ConfigAbility>>,
}

impl Event for CreatureDied {}

#[derive(Clone, Debug, PartialEq)]
pub struct AvatarDied {
    pub uid: Uid,
    pub avatar: Guid,
    pub die_type: PlayerDieType,
    pub scene: Entity,
    pub killer: Option<Entity>,
    /// The killing change's ability, for official `triggerKilledBySpecificAbility`.
    pub ability: Option<Arc<ConfigAbility>>,
    /// Official `isAllAvatarDead` right after this death: a wipe sets it on its last death only.
    pub team_wiped: bool,
}

impl Event for AvatarDied {}

/// On the player: how its last avatar died (official `die_type_` and `murderer_entity_id_`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastDeath {
    pub die_type: PlayerDieType,
    pub murderer: Option<Entity>,
}

/// Official `findTopOwner` gives up past this many owners.
pub(crate) const MAX_OWNER_HOPS: usize = 10;

/// The `Gadget` and `Monster` fields this crate can't read; unset, a gadget names no murderer.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct KillHooks {
    pub gadget_owner: Option<fn(&World, Entity) -> Option<Entity>>,
    /// The official `EntityType` code of the gadget's excel `type`.
    pub gadget_type: Option<fn(&World, Entity) -> Option<u32>>,
    /// The monster's excel `type` is `MONSTER_BOSS` or it has none; unset, no monster is one.
    pub monster_is_boss: Option<fn(&World, Entity) -> bool>,
    /// The dying creature's modifiers and their appliers; unset, a die record keeps none.
    pub dead_modifiers: Option<fn(&World, Entity) -> Vec<DeadModifier>>,
}

/// Official `getDieInfoFromAttacker`: a monster kills as itself, a gadget as its owner, if any.
pub(crate) fn attacker_die_info(
    world: &World,
    attacker: Entity,
) -> (PlayerDieType, Option<Entity>) {
    match world.get::<EntityKind>(attacker).map(|kind| kind.0) {
        Some(EntityCategory::Monster) => (PlayerDieType::KillByMonster, Some(attacker)),
        Some(EntityCategory::Gadget) => match gadget_owner(world, attacker) {
            Some(owner) => (PlayerDieType::KillByMonster, Some(owner)),
            None => (PlayerDieType::KillByGear, None),
        },
        _ => (PlayerDieType::None, None),
    }
}

pub(crate) fn gadget_owner(world: &World, gadget: Entity) -> Option<Entity> {
    let owner = world.get_resource::<KillHooks>()?.gadget_owner?;
    owner(world, gadget)
}

/// Official `findTopOwner`: up the gadget owners, none for an entity nobody owns.
pub(crate) fn top_owner(world: &World, entity: Entity) -> Option<Entity> {
    let mut top = gadget_owner(world, entity)?;
    for _ in 0..MAX_OWNER_HOPS {
        match gadget_owner(world, top) {
            Some(owner) => top = owner,
            None => return Some(top),
        }
    }
    None
}

/// HP to zero under `reason`, as official `subCurHpToZero`; limbo and godmode still apply.
pub fn kill(
    world: &mut World,
    entity: Entity,
    reason: HpReason,
    killer: Option<Entity>,
) -> HpOutcome {
    let hp = world
        .get::<FightProps>(entity)
        .map_or(0.0, FightProps::cur_hp);
    let change = HpChange {
        source: killer,
        ..HpChange::new(-hp, reason)
    };
    change_hp(world, entity, change)
}

/// Official `Creature::onDie` after `changeLifeState(LIFE_DEAD)`; `change` is the killing one.
pub(crate) fn on_killed(world: &mut World, entity: Entity, change: &HpChange) {
    let Some(in_scene) = world.get::<InScene>(entity).copied() else {
        return;
    };
    let died_at = world.resource::<WallClock>().now();
    let modifiers = world
        .get_resource::<KillHooks>()
        .and_then(|hooks| hooks.dead_modifiers)
        .map_or_else(Vec::new, |dead_modifiers| dead_modifiers(world, entity));
    let record = DieRecord {
        scene: in_scene.scene,
        entity_id: in_scene.id,
        owner: original_player(world, entity),
        hit_reason: attacker_reason(world, entity),
        died_at,
        modifiers,
    };
    world.resource_mut::<DieRecords>().push(record);

    let killer = change
        .source
        .and_then(|source| original_player(world, source));
    let died = CreatureDied {
        entity,
        scene: in_scene.scene,
        killer,
        killer_entity: change.source,
        reason: change.reason,
        attack_tag: change.attack_tag.clone(),
        kill_self_type: change.kill_self_type,
        ban_drop: change.ban_drop,
        hit_element: change.hit_element,
        ability: change.ability.clone(),
    };
    emit(world, died);
    statistic::on_killed(world, in_scene.scene, entity, change.source);
    let tag = change.attack_tag.as_deref();
    mist_trial::on_killed(world, in_scene.scene, entity, change.source, tag);

    if let Some((guid, uid)) = avatar_owner(world, entity) {
        let die_type = world
            .get::<crate::life::Life>(entity)
            .map_or(PlayerDieType::None, |life| life.die_type);
        let team_wiped =
            owner_of(world, entity).is_some_and(|(player, _)| all_avatars_dead(world, player));
        let died = AvatarDied {
            uid,
            avatar: Guid(guid),
            die_type,
            scene: in_scene.scene,
            killer: change.source,
            ability: change.ability.clone(),
            team_wiped,
        };
        emit(world, died);
        if let Some((player, _)) = owner_of(world, entity) {
            let murderer = change
                .source
                .filter(|_| forced_die_type(change.reason).is_none())
                .and_then(|source| attacker_die_info(world, source).1);
            let last = LastDeath { die_type, murderer };
            world.entity_mut(player).insert(last);
        }
        zero_energy(world, entity);
        reset_satiation(world, entity);
        if let Some(mut motion) = world.get_mut::<StaminaMotion>(entity) {
            motion.state = MotionState::STANDBY;
        }
    }
}

/// Official `isAllAvatarDead`: no field avatar alive; none on the field counts as dead.
pub fn all_avatars_dead(world: &World, player: Entity) -> bool {
    on_field(world, player)
        .into_iter()
        .all(|avatar| !is_alive(world, avatar))
}

/// Official `allAvatarDie`: each living field avatar dead with its HP kept, `reason`'s die type.
pub fn all_avatar_die(world: &mut World, player: Entity, reason: HpReason) -> Result<(), Retcode> {
    let current = current_avatar(world, player);
    if current.is_none_or(|current| world.get::<InScene>(current).is_none()) {
        return Err(Retcode::FAIL);
    }
    let living: Vec<Entity> = on_field(world, player)
        .into_iter()
        .filter(|avatar| is_alive(world, *avatar))
        .collect();
    if living.is_empty() {
        return Ok(());
    }

    let die_type = forced_die_type(reason).unwrap_or_default();
    // Official's context has reason `NONE`, which `HpReason` lacks.
    let change = HpChange {
        die_type,
        ..HpChange::new(0.0, reason)
    };
    for avatar in living {
        let info = die_info(world, avatar, &change);
        if set_dead_keeping_hp(world, avatar, info).is_ok() {
            on_killed(world, avatar, &change);
        }
    }

    let last = LastDeath {
        die_type,
        murderer: None,
    };
    world.entity_mut(player).insert(last);

    Ok(())
}

/// Official `Avatar::checkPosition`: an avatar moved out of the scene takes its team down.
pub(crate) fn on_avatar_out_of_bounds(world: &mut World, event: &AvatarOutOfBounds) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if let Err(retcode) = all_avatar_die(world, player, HpReason::SubAbyss) {
        debug!(
            "{} fell out of the scene with no current avatar in it: {retcode:?}",
            event.uid
        );
    }
}

/// Official `Monster::checkPosition`: a living monster out of the scene dies, a boss only logs.
pub(crate) fn on_monster_out_of_bounds(world: &mut World, event: &MonsterOutOfBounds) {
    if !is_alive(world, event.monster) {
        return;
    }
    if is_boss(world, event.monster) {
        debug!(
            "boss {:?} moved out of the scene, left alive",
            event.monster
        );
        return;
    }

    kill(world, event.monster, HpReason::SubAbyss, None);
}

/// Official `Creature::findOriginalPlayer`: up the gadget owners, then an owned uid or `ChildOf`.
pub fn original_player(world: &World, entity: Entity) -> Option<Uid> {
    let mut current = entity;
    for _ in 0..=MAX_OWNER_HOPS {
        if let Some(owned) = world.get::<PlayerOwned>(current) {
            return Some(owned.0);
        }
        match gadget_owner(world, current) {
            Some(owner) => current = owner,
            None => return owner_of(world, current).map(|(_, uid)| uid),
        }
    }
    None
}

/// Official `getAttackerChangeHpReason`: a gadget by its type, else by its owner's kind.
pub(crate) fn attacker_reason(world: &World, attacker: Entity) -> HpReason {
    let kind = |entity| world.get::<EntityKind>(entity).map(|kind| kind.0);
    let category = match kind(attacker) {
        Some(EntityCategory::Gadget) if gadget_type(world, attacker) == Some(ENVIR_GADGET_TYPE) => {
            return HpReason::SubEnvir;
        }
        Some(EntityCategory::Gadget) => gadget_owner(world, attacker).and_then(kind),
        other => other,
    };
    match category {
        Some(EntityCategory::Avatar) => HpReason::SubAvatar,
        Some(EntityCategory::Monster) => HpReason::SubMonster,
        _ => HpReason::SubGear,
    }
}

fn gadget_type(world: &World, gadget: Entity) -> Option<u32> {
    let gadget_type = world.get_resource::<KillHooks>()?.gadget_type?;
    gadget_type(world, gadget)
}

/// On the player: until when, in its game time (`PausableClock`), no hit hurts its avatars.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DieInvincible {
    pub until_ms: u64,
}

/// `CONST_VALUE_DIE_INVINCIBLE_CONFIG`, 5000 ms in 7.2.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DieInvincibleWindow(pub Duration);

impl Default for DieInvincibleWindow {
    fn default() -> Self {
        Self(Duration::from_millis(5000))
    }
}

impl DieInvincibleWindow {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let ms = consts.u32(DIE_INVINCIBLE)?;
        Some(Self(Duration::from_millis(ms.into())))
    }
}

/// Official `dieInvincible`, which `postEnterScene` runs after an entry with the whole team dead.
pub fn start_die_invincible(world: &mut World, player: Entity) {
    let Some(now_ms) = world
        .get::<PausableClock>(player)
        .map(PausableClock::now_ms)
    else {
        return;
    };
    let window = world.resource::<DieInvincibleWindow>().0;
    let until_ms = now_ms.saturating_add(window.as_millis() as u64);
    world.entity_mut(player).insert(DieInvincible { until_ms });
}

/// Official `isDieInvincible`.
pub fn is_die_invincible(world: &World, player: Entity) -> bool {
    let (Some(invincible), Some(clock)) = (
        world.get::<DieInvincible>(player),
        world.get::<PausableClock>(player),
    ) else {
        return false;
    };
    invincible.until_ms > clock.now_ms()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{ChangeEnergyReason, EntityFightPropChangeReasonNotify};
    use open_shen_types::{FightProp, LifeState};

    use super::*;
    use crate::guard::{GmInvincible, HpGuards, PileSlot};
    use crate::life::Life;
    use crate::props::testing::with_base;
    use crate::testing::{GUID, OWNER, Scene};

    fn props() -> FightProps {
        with_base(&[(FightProp::BaseHp, 100.0)])
    }

    fn advance(scene: &mut Scene, by: Duration) {
        let now = scene.world.resource::<WallClock>().now();
        scene
            .world
            .resource_mut::<WallClock>()
            .set(now.saturating_add(by));
    }

    #[test]
    fn kill_ignores_invincible_and_lock_hp() {
        let mut scene = Scene::new();
        let monster = scene.monster(props());
        let mut guards = scene.world.get_mut::<HpGuards>(monster).unwrap();
        guards.invincible.set(PileSlot::Base, true);
        guards.lock_hp.set(PileSlot::Base, true);

        let outcome = kill(&mut scene.world, monster, HpReason::SubScript, None);

        assert_eq!(outcome, HpOutcome::Killed { real_delta: -100.0 });
        let life = scene.world.get::<Life>(monster).unwrap();
        assert_eq!(life.state, LifeState::Dead);
    }

    #[test]
    fn kill_spares_a_godmode_avatar() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(props());
        scene.world.entity_mut(scene.player).insert(GmInvincible);

        kill(&mut scene.world, avatar, HpReason::SubKillSelf, None);

        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Alive);
    }

    #[test]
    fn a_killing_hit_emits_creature_died_naming_the_killers_player() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(props());
        let monster = scene.monster(props());

        kill(&mut scene.world, monster, HpReason::SubAvatar, Some(avatar));

        let died = scene.events::<CreatureDied>();
        assert_eq!(
            died,
            [CreatureDied {
                entity: monster,
                scene: scene.scene,
                killer: Some(OWNER),
                killer_entity: Some(avatar),
                reason: HpReason::SubAvatar,
                attack_tag: None,
                kill_self_type: KillSelfType::None,
                ban_drop: false,
                hit_element: None,
                ability: None,
            }]
        );
    }

    #[test]
    fn creature_died_carries_the_killing_change_s_ability() {
        let mut scene = Scene::new();
        let monster = scene.monster(props());
        let ability = crate::reaction::tests::ability("SwordDamage");
        let change = HpChange {
            ability: Some(ability.clone()),
            ..HpChange::new(-100.0, HpReason::SubAvatar)
        };

        change_hp(&mut scene.world, monster, change);

        let died = scene.events::<CreatureDied>();
        assert_eq!(died[0].ability, Some(ability));
    }

    #[test]
    fn the_killer_uid_follows_an_owned_gadget_to_its_player() {
        let mut scene = Scene::new();
        let monster = scene.monster(props());
        let gadget = scene
            .world
            .spawn((EntityKind(EntityCategory::Gadget), PlayerOwned(OWNER)))
            .id();

        kill(&mut scene.world, monster, HpReason::SubAvatar, Some(gadget));

        let died = scene.events::<CreatureDied>();
        assert_eq!(died[0].killer, Some(OWNER));
    }

    #[test]
    fn the_original_player_walks_a_gadgets_owners_up_to_the_avatar() {
        let mut scene = Scene::new();
        hooked(&mut scene);
        let avatar = scene.avatar(props());
        let monster = scene.monster(props());
        let field = gadget(&mut scene, 19, Some(avatar));
        let bullet = gadget(&mut scene, 19, Some(field));
        let arrow = gadget(&mut scene, 19, Some(monster));

        assert_eq!(original_player(&scene.world, bullet), Some(OWNER));
        assert_eq!(original_player(&scene.world, arrow), None);
    }

    #[derive(Component)]
    struct TestKind(u32);

    fn hooked(scene: &mut Scene) {
        scene.world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            gadget_type: Some(|world, gadget| world.get::<TestKind>(gadget).map(|kind| kind.0)),
            ..KillHooks::default()
        });
    }

    fn gadget(scene: &mut Scene, kind: u32, owner: Option<Entity>) -> Entity {
        let mut gadget = scene
            .world
            .spawn((EntityKind(EntityCategory::Gadget), TestKind(kind)));
        if let Some(owner) = owner {
            gadget.insert(TestOwner(owner));
        }
        gadget.id()
    }

    #[test]
    fn a_lightning_gadget_attacks_as_the_environment() {
        let mut scene = Scene::new();
        hooked(&mut scene);
        let avatar = scene.avatar(props());
        let lightning = gadget(&mut scene, 39, Some(avatar));

        assert_eq!(attacker_reason(&scene.world, lightning), HpReason::SubEnvir);
    }

    #[test]
    fn a_gadget_attacks_as_its_owners_kind() {
        let mut scene = Scene::new();
        hooked(&mut scene);
        let avatar = scene.avatar(props());
        let monster = scene.monster(props());
        let gear = gadget(&mut scene, 25, None);
        let owned = scene
            .world
            .spawn((EntityKind(EntityCategory::Gadget), PlayerOwned(OWNER)))
            .id();

        let reason = |scene: &mut Scene, owner| {
            let attacker = gadget(scene, 19, owner);
            attacker_reason(&scene.world, attacker)
        };
        assert_eq!(reason(&mut scene, Some(avatar)), HpReason::SubAvatar);
        assert_eq!(reason(&mut scene, Some(monster)), HpReason::SubMonster);
        assert_eq!(reason(&mut scene, Some(gear)), HpReason::SubGear);
        assert_eq!(reason(&mut scene, None), HpReason::SubGear);
        assert_eq!(attacker_reason(&scene.world, owned), HpReason::SubGear);
    }

    #[test]
    fn an_avatar_death_also_emits_avatar_died_with_its_die_type() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(props());

        kill(&mut scene.world, avatar, HpReason::SubFall, None);

        let died = scene.events::<AvatarDied>();
        assert_eq!(
            died,
            [AvatarDied {
                uid: OWNER,
                avatar: GUID,
                die_type: PlayerDieType::Fall,
                scene: scene.scene,
                killer: None,
                ability: None,
                team_wiped: true,
            }]
        );
    }

    #[test]
    fn an_avatar_death_clears_its_energy() {
        let mut scene = Scene::new();
        let mut charged =
            with_base(&[(FightProp::BaseHp, 100.0), (FightProp::MaxFireEnergy, 60.0)]);
        charged.set_cur(FightProp::CurFireEnergy, 60.0);
        let avatar = scene.avatar(charged);
        scene.show(avatar);

        kill(&mut scene.world, avatar, HpReason::SubMonster, None);

        let props = scene.world.get::<FightProps>(avatar).unwrap();
        assert_eq!(props.energy().unwrap().1, 0.0);
        let reasons = scene.sent::<EntityFightPropChangeReasonNotify>();
        let energy = reasons
            .iter()
            .find(|(_, notify)| notify.prop_type == FightProp::CurFireEnergy.code())
            .unwrap();
        assert_eq!(energy.1.change_energy_reason, ChangeEnergyReason::NONE);
        assert_eq!(energy.1.prop_delta, -60.0);
    }

    #[test]
    fn a_dead_creature_is_recorded_with_its_hit_reason_and_owner() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(props());
        let monster = scene.monster(props());
        let (avatar_id, monster_id) = (
            EntityId::from_raw(scene.entity_id(avatar)),
            EntityId::from_raw(scene.entity_id(monster)),
        );

        kill(&mut scene.world, avatar, HpReason::SubMonster, None);
        kill(&mut scene.world, monster, HpReason::SubAvatar, None);

        let now = scene.world.resource::<WallClock>().now();
        let records = scene.world.resource::<DieRecords>();
        let avatar_record = records.find(scene.scene, avatar_id, now).unwrap();
        assert_eq!(
            (avatar_record.owner, avatar_record.hit_reason),
            (Some(OWNER), HpReason::SubAvatar)
        );
        let monster_record = records.find(scene.scene, monster_id, now).unwrap();
        assert_eq!(
            (monster_record.owner, monster_record.hit_reason),
            (None, HpReason::SubMonster)
        );
    }

    #[test]
    fn die_records_are_forgotten_a_second_after_the_death() {
        let mut scene = Scene::new();
        let first = scene.monster(props());
        let second = scene.monster(props());
        let first_id = EntityId::from_raw(scene.entity_id(first));
        kill(&mut scene.world, first, HpReason::SubAvatar, None);

        advance(&mut scene, Duration::from_millis(1000));
        let now = scene.world.resource::<WallClock>().now();
        assert!(
            scene
                .world
                .resource::<DieRecords>()
                .find(scene.scene, first_id, now)
                .is_some()
        );

        advance(&mut scene, Duration::from_millis(1));
        kill(&mut scene.world, second, HpReason::SubAvatar, None);
        let now = scene.world.resource::<WallClock>().now();
        let records = scene.world.resource::<DieRecords>();
        assert!(records.find(scene.scene, first_id, now).is_none());
        assert_eq!(records.0.len(), 1);
    }

    #[test]
    fn a_death_after_a_clock_set_back_drops_the_records_stamped_later() {
        let mut scene = Scene::new();
        let (first, second) = (scene.monster(props()), scene.monster(props()));
        let first_id = EntityId::from_raw(scene.entity_id(first));
        let start = scene.world.resource::<WallClock>().now();
        advance(&mut scene, Duration::from_secs(8 * 3600));
        kill(&mut scene.world, first, HpReason::SubAvatar, None);

        rewind_wall_clock(&mut scene.world, start);
        kill(&mut scene.world, second, HpReason::SubAvatar, None);

        let records = scene.world.resource::<DieRecords>();
        assert!(records.find(scene.scene, first_id, start).is_none());
        assert_eq!(records.0.len(), 1);
    }

    #[test]
    fn die_invincible_lasts_the_const_window_in_player_time() {
        let mut scene = Scene::new();
        let player = scene.player;
        scene
            .world
            .entity_mut(player)
            .insert(PausableClock::new(10_000, crate::testing::START));
        assert!(!is_die_invincible(&scene.world, player));

        start_die_invincible(&mut scene.world, player);
        assert!(is_die_invincible(&scene.world, player));

        let at = |ms| PausableClock::new(ms, crate::testing::START);
        scene.world.entity_mut(player).insert(at(14_999));
        assert!(is_die_invincible(&scene.world, player));
        scene.world.entity_mut(player).insert(at(15_000));
        assert!(!is_die_invincible(&scene.world, player));
    }

    #[test]
    fn the_die_invincible_window_reads_the_const_table() {
        let rows = vec![open_shen_resources::ConstValueRow {
            name: DIE_INVINCIBLE.to_owned(),
            value: vec!["5000".to_owned()],
        }];
        let consts = ConstValues::from_rows("consts", rows).unwrap();

        let window = DieInvincibleWindow::from_consts(&consts);

        assert_eq!(window, Some(DieInvincibleWindow::default()));
    }

    #[test]
    fn an_avatar_death_records_the_players_last_death() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(props());
        let monster = scene.monster(props());

        kill(
            &mut scene.world,
            avatar,
            HpReason::SubMonster,
            Some(monster),
        );

        let last = scene.world.get::<LastDeath>(scene.player).copied();
        let expected = LastDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: Some(monster),
        };
        assert_eq!(last, Some(expected));
    }

    #[test]
    fn a_team_already_dead_is_not_drowned_twice() {
        let mut scene = Scene::new();
        let first = scene.avatar(props());
        let second = scene.avatar_with(Guid::new(OWNER, 8), props());
        scene.field(first, 0);
        scene.field(second, 1);
        all_avatar_die(&mut scene.world, scene.player, HpReason::SubDrawn).unwrap();
        assert_eq!(scene.events::<AvatarDied>().len(), 2);
        scene.clear();

        all_avatar_die(&mut scene.world, scene.player, HpReason::SubDrawn).unwrap();

        assert!(scene.events::<AvatarDied>().is_empty());
        assert!(scene.kinds().is_empty());
        let last = scene.world.get::<LastDeath>(scene.player).unwrap();
        assert_eq!(last.die_type, PlayerDieType::Drawn);
    }

    #[test]
    fn a_team_wipe_marks_only_its_last_death_as_the_wipe() {
        let mut scene = Scene::new();
        let first = scene.avatar(props());
        let second = scene.avatar_with(Guid::new(OWNER, 8), props());
        scene.field(first, 0);
        scene.field(second, 1);

        all_avatar_die(&mut scene.world, scene.player, HpReason::SubDrawn).unwrap();

        let died = scene.events::<AvatarDied>();
        let wiped: Vec<bool> = died.iter().map(|died| died.team_wiped).collect();
        assert_eq!(wiped, [false, true]);
    }

    #[test]
    fn a_field_avatar_in_any_state_but_alive_counts_as_dead() {
        let mut scene = Scene::new();
        let first = scene.avatar(props());
        let second = scene.avatar_with(Guid::new(OWNER, 8), props());
        scene.field(first, 0);
        scene.field(second, 1);
        assert!(!all_avatars_dead(&scene.world, scene.player));

        scene.world.get_mut::<Life>(first).unwrap().state = LifeState::Dead;
        scene.world.get_mut::<Life>(second).unwrap().state = LifeState::Revive;

        assert!(all_avatars_dead(&scene.world, scene.player));
    }

    #[test]
    fn a_team_killed_by_monsters_keeps_its_death_when_drowned() {
        let mut scene = Scene::new();
        let first = scene.avatar(props());
        let second = scene.avatar_with(Guid::new(OWNER, 8), props());
        scene.field(first, 0);
        scene.field(second, 1);
        for avatar in [first, second] {
            kill(&mut scene.world, avatar, HpReason::SubMonster, None);
        }
        scene.events::<AvatarDied>();
        scene.clear();

        all_avatar_die(&mut scene.world, scene.player, HpReason::SubDrawn).unwrap();

        assert!(scene.events::<AvatarDied>().is_empty());
        assert!(scene.kinds().is_empty());
        let last = scene.world.get::<LastDeath>(scene.player).unwrap();
        assert_eq!(last.die_type, PlayerDieType::KillByMonster);
    }

    #[test]
    fn an_avatar_out_of_bounds_drops_the_field_team_into_the_abyss_with_its_hp() {
        let mut scene = Scene::new();
        let first = scene.avatar(props());
        let second = scene.avatar_with(Guid::new(OWNER, 8), props());
        scene.field(first, 0);
        scene.field(second, 1);
        let mut hurt = scene.world.get_mut::<FightProps>(second).unwrap();
        hurt.set_cur(FightProp::CurHp, 40.0);

        on_avatar_out_of_bounds(&mut scene.world, &AvatarOutOfBounds { uid: OWNER });

        for (avatar, hp) in [(first, 100.0), (second, 40.0)] {
            let life = scene.world.get::<Life>(avatar).unwrap();
            assert_eq!(
                (life.state, life.die_type),
                (LifeState::Dead, PlayerDieType::Abyss)
            );
            assert_eq!(scene.world.get::<FightProps>(avatar).unwrap().cur_hp(), hp);
        }
        let last = scene.world.get::<LastDeath>(scene.player).copied();
        let expected = LastDeath {
            die_type: PlayerDieType::Abyss,
            murderer: None,
        };
        assert_eq!(last, Some(expected));
    }

    fn out_of_bounds_monster(scene: &mut Scene) -> Entity {
        let monster = scene.monster(props());
        scene.show(monster);
        on_monster_out_of_bounds(&mut scene.world, &MonsterOutOfBounds { monster });
        monster
    }

    #[test]
    fn a_monster_out_of_bounds_dies_in_the_abyss() {
        let mut scene = Scene::new();

        let monster = out_of_bounds_monster(&mut scene);

        let life = scene.world.get::<Life>(monster).unwrap();
        assert_eq!(
            (life.state, life.die_type),
            (LifeState::Dead, PlayerDieType::Abyss)
        );
        let died: Vec<_> = scene
            .events::<CreatureDied>()
            .into_iter()
            .map(|died| (died.entity, died.reason))
            .collect();
        assert_eq!(died, [(monster, HpReason::SubAbyss)]);
    }

    #[test]
    fn a_boss_out_of_bounds_is_left_alive() {
        let mut scene = Scene::new();
        scene.world.insert_resource(KillHooks {
            monster_is_boss: Some(|_, _| true),
            ..KillHooks::default()
        });

        let monster = out_of_bounds_monster(&mut scene);

        let life = scene.world.get::<Life>(monster).unwrap();
        assert_eq!(life.state, LifeState::Alive);
        assert_eq!(
            scene.world.get::<FightProps>(monster).unwrap().cur_hp(),
            100.0
        );
    }

    #[test]
    fn a_dead_monster_out_of_bounds_dies_only_once() {
        let mut scene = Scene::new();
        let monster = out_of_bounds_monster(&mut scene);

        on_monster_out_of_bounds(&mut scene.world, &MonsterOutOfBounds { monster });

        assert_eq!(scene.events::<CreatureDied>().len(), 1);
    }

    #[test]
    fn a_team_whose_current_avatar_is_in_no_scene_fails_and_lives() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(props());
        scene.field(avatar, 0);
        scene.world.entity_mut(avatar).remove::<InScene>();

        let result = all_avatar_die(&mut scene.world, scene.player, HpReason::SubAbyss);

        assert_eq!(result, Err(Retcode::FAIL));
        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Alive);
    }

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_owner(world: &World, gadget: Entity) -> Option<Entity> {
        world.get::<TestOwner>(gadget).map(|owner| owner.0)
    }

    fn killed_by(scene: &mut Scene, index: u32, reason: HpReason, killer: Entity) -> LastDeath {
        let avatar = scene.avatar_with(Guid::new(OWNER, index), props());
        kill(&mut scene.world, avatar, reason, Some(killer));
        scene.world.get::<LastDeath>(scene.player).copied().unwrap()
    }

    #[test]
    fn the_murderer_of_a_gadget_kill_is_its_owner_and_counts_as_a_monster_kill() {
        let mut scene = Scene::new();
        scene.world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            ..KillHooks::default()
        });
        let monster = scene.monster(props());
        let owned = scene
            .world
            .spawn((EntityKind(EntityCategory::Gadget), TestOwner(monster)))
            .id();
        let unowned = scene.world.spawn(EntityKind(EntityCategory::Gadget)).id();

        let by_owned = killed_by(&mut scene, 1, HpReason::SubGear, owned);
        let by_unowned = killed_by(&mut scene, 2, HpReason::SubGear, unowned);

        let expected = LastDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: Some(monster),
        };
        assert_eq!(by_owned, expected);
        let expected = LastDeath {
            die_type: PlayerDieType::KillByGear,
            murderer: None,
        };
        assert_eq!(by_unowned, expected);
    }

    #[test]
    fn any_kill_by_a_monster_or_gadget_takes_its_die_type_from_the_attacker() {
        let mut scene = Scene::new();
        let monster = scene.monster(props());
        let unowned = scene.world.spawn(EntityKind(EntityCategory::Gadget)).id();

        let by_monster = killed_by(&mut scene, 1, HpReason::SubAbility, monster);
        let by_gadget = killed_by(&mut scene, 2, HpReason::SubAbility, unowned);

        let expected = LastDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: Some(monster),
        };
        assert_eq!(by_monster, expected);
        let expected = LastDeath {
            die_type: PlayerDieType::KillByGear,
            murderer: None,
        };
        assert_eq!(by_gadget, expected);
    }

    #[test]
    fn a_fall_drown_abyss_or_gm_death_names_no_murderer() {
        for (index, reason) in (1..).zip([
            HpReason::SubFall,
            HpReason::SubDrawn,
            HpReason::SubAbyss,
            HpReason::SubGm,
        ]) {
            let mut scene = Scene::new();
            let monster = scene.monster(props());

            let last = killed_by(&mut scene, index, reason, monster);

            assert_eq!(last.murderer, None, "{reason:?}");
        }
    }

    #[test]
    fn an_avatar_killer_is_no_murderer() {
        let mut scene = Scene::new();
        let other = scene.avatar_with(Guid::new(OWNER, 8), props());

        let last = killed_by(&mut scene, 1, HpReason::SubAvatar, other);

        assert_eq!(last.murderer, None);
    }
}
