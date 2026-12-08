//! HP changes: the guards, the write, the death and the notifies.

pub mod debt;
pub mod guard;
pub mod healed;

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{self, EntityFightPropChangeReasonNotify, PropChangeReason};
use open_shen_resources::{ConfigAbility, KillSelfType};
use open_shen_types::{ElementType, EntityCategory, FightProp, Guid, LifeState, PlayerDieType};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::entity::{EntityKind, Motion};
use open_shen_world_scene::ids::InScene;

use crate::config::CombatConfig;
use crate::events::{AvatarHpChanged, HpRatioChanged};
use crate::hp::guard::{GmInvincible, HpGuards};
use crate::life::kill::{attacker_die_info, on_killed};
use crate::life::{DieInfo, Life, is_alive, set_life_state};
use crate::props::FightProps;
use crate::props::formula::{hp_ratio, normalise_hp};
use crate::props::notify::{PropDiff, avatar_owner, send_diff};
use crate::stats::mist_trial;

/// The client's `ChangeHpReason`, by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HpReason {
    SubAvatar = 1,
    SubMonster = 2,
    SubGear = 3,
    SubEnvir = 4,
    SubFall = 5,
    SubDrawn = 6,
    SubAbyss = 7,
    SubAbility = 8,
    SubSummon = 9,
    SubScript = 10,
    SubGm = 11,
    SubKillSelf = 12,
    SubClimateCold = 13,
    SubStormLightning = 14,
    SubKillServerGadget = 15,
    SubReplace = 16,
    SubPlayerLeave = 17,
    AttackByEnergy = 18,
    AttackByRecycle = 19,
    ByLua = 51,
    AddAbility = 101,
    AddItem = 102,
    AddRevive = 103,
    AddUpgrade = 104,
    AddStatue = 105,
    AddBackground = 106,
    AddGm = 107,
    AddRoguelikeSpring = 109,
}

impl HpReason {
    pub const fn code(self) -> i32 {
        self as i32
    }

    const fn prop_change_reason(self) -> PropChangeReason {
        match self {
            Self::SubAbility | Self::AddAbility => PropChangeReason::ABILITY,
            _ => PropChangeReason::NONE,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HpChange {
    /// Negative is damage.
    pub delta: f32,
    pub reason: HpReason,
    /// The attacker or healer.
    pub source: Option<Entity>,
    pub attack_tag: Option<String>,
    /// The hit's or the HP action's ability.
    pub ability: Option<Arc<ConfigAbility>>,
    /// Read only when the change kills.
    pub die_type: PlayerDieType,
    /// A `KillSelf` death's type, which reaches `ANY_MONSTER_DIE` as `param2`.
    pub kill_self_type: KillSelfType,
    /// Set by a `KillSelf` with `banDrop`: the death rolls no drop.
    pub ban_drop: bool,
    /// This change rolls no HP threshold drop.
    pub ban_hp_percentage_drop: bool,
    /// The hit's element: set by a hit only, read by a controller's `OnDie`.
    pub hit_element: Option<ElementType>,
    pub prop_change: Option<PropChangeParam>,
}

/// The notify's reason and params, in place of the HP reason's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropChangeParam {
    pub reason: PropChangeReason,
    pub params: Vec<u32>,
}

impl HpChange {
    pub fn new(delta: f32, reason: HpReason) -> Self {
        Self {
            delta,
            reason,
            source: None,
            attack_tag: None,
            ability: None,
            die_type: PlayerDieType::None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            ban_hp_percentage_drop: false,
            hit_element: None,
            prop_change: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HpOutcome {
    Unchanged(Blocked),
    Changed { real_delta: f32 },
    Killed { real_delta: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    NotACreature,
    Dead,
    GmInvincible,
    ZeroDelta,
    NotFinite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HealAmount {
    Flat(f32),
    MaxHpRatio(f32),
}

/// Applies an HP change and kills the creature when it reaches 0.
///
/// `invincible`, `lock_hp` and `lock_heal` are the callers' to check.
///
/// Limbo is checked here.
pub fn change_hp(world: &mut World, entity: Entity, change: HpChange) -> HpOutcome {
    let (cur, max) = match hp_unless_blocked(world, entity, &change) {
        Ok(hp) => hp,
        Err(blocked) => return HpOutcome::Unchanged(blocked),
    };

    let delta = limbo_capped(world, entity, &change, cur, max);
    let new = normalise_hp((cur + delta).clamp(0.0, max));

    // An alive avatar left at 0 by a kept revive dies on its next change, even a zero one.
    if (new - cur).abs() <= f32::EPSILON && new > 0.0 {
        return HpOutcome::Unchanged(Blocked::ZeroDelta);
    }

    let real_delta = write_hp(
        world,
        entity,
        new,
        Some(change.reason),
        change.prop_change.as_ref(),
        change.ban_hp_percentage_drop,
    );
    if new > 0.0 {
        return HpOutcome::Changed { real_delta };
    }

    kill_at_zero(world, entity, change);

    HpOutcome::Killed { real_delta }
}

/// The current and max HP, unless a guard refuses the change.
fn hp_unless_blocked(
    world: &World,
    entity: Entity,
    change: &HpChange,
) -> Result<(f32, f32), Blocked> {
    // NaN fails every `delta < 0.0` guard below and would kill.
    if !change.delta.is_finite() {
        return Err(Blocked::NotFinite);
    }

    let (Some(props), Some(life)) = (world.get::<FightProps>(entity), world.get::<Life>(entity))
    else {
        return Err(Blocked::NotACreature);
    };

    if life.state != LifeState::Alive {
        return Err(Blocked::Dead);
    }

    let (cur, max) = (props.cur_hp(), props.max_hp());
    if change.delta < 0.0 && gm_invincible(world, entity) {
        return Err(Blocked::GmInvincible);
    }

    Ok((cur, max))
}

fn kill_at_zero(world: &mut World, entity: Entity, change: HpChange) {
    let change = HpChange {
        die_type: die_type(world, entity, &change),
        ..change
    };
    let info = die_info(world, entity, &change);
    // A creature with no `Life` was refused above, so the state change cannot fail.
    let _ = set_life_state(world, entity, LifeState::Dead, info);
    on_killed(world, entity, &change);
}

/// Added to the dying creature's last move seq in its life state notify.
const DIE_MOVE_SEQ_LEAD: u32 = 50;

/// A fall carries the seq of the move before the landing: the 7.2 landing has none.
pub(crate) fn die_info(world: &World, entity: Entity, change: &HpChange) -> DieInfo {
    DieInfo {
        killer: change.source,
        die_type: change.die_type,
        attack_tag: change.attack_tag.clone(),
        move_reliable_seq: context_move_seq(world, entity),
    }
}

/// The seq a life notify carries for an HP change: the last reliable move plus a lead.
pub(crate) fn context_move_seq(world: &World, entity: Entity) -> u32 {
    world
        .get::<Motion>(entity)
        .map_or(0, |motion| motion.last_reliable_seq)
        .wrapping_add(DIE_MOVE_SEQ_LEAD)
}

/// The die type an HP change kills with: avatars have their own rules, monsters two reasons.
fn die_type(world: &World, entity: Entity, change: &HpChange) -> PlayerDieType {
    match world.get::<EntityKind>(entity).map(|kind| kind.0) {
        Some(EntityCategory::Avatar) => avatar_die_type(world, change),
        Some(EntityCategory::Monster) => match change.reason {
            HpReason::SubDrawn => PlayerDieType::Drawn,
            HpReason::SubAbyss => PlayerDieType::Abyss,
            _ => change.die_type,
        },
        _ => change.die_type,
    }
}

fn avatar_die_type(world: &World, change: &HpChange) -> PlayerDieType {
    if let Some(forced) = forced_die_type(change.reason) {
        return forced;
    }

    let by_attacker = change.source.map_or(PlayerDieType::None, |source| {
        attacker_die_info(world, source).0
    });
    if by_attacker != PlayerDieType::None {
        return by_attacker;
    }

    if change.die_type != PlayerDieType::None {
        return change.die_type;
    }

    match change.reason {
        HpReason::SubMonster => PlayerDieType::KillByMonster,
        HpReason::SubGear => PlayerDieType::KillByGear,
        _ => PlayerDieType::None,
    }
}

/// These reasons force the die type over any preset or attacker, and name no murderer.
pub(crate) const fn forced_die_type(reason: HpReason) -> Option<PlayerDieType> {
    match reason {
        HpReason::SubFall => Some(PlayerDieType::Fall),
        HpReason::SubDrawn => Some(PlayerDieType::Drawn),
        HpReason::SubAbyss => Some(PlayerDieType::Abyss),
        HpReason::SubGm => Some(PlayerDieType::Gm),
        _ => None,
    }
}

/// Heals by a flat amount or a ratio of max HP.
///
/// Item and GM heals ignore `lock_heal`.
pub fn heal(world: &mut World, entity: Entity, amount: HealAmount, reason: HpReason) -> HpOutcome {
    let max_hp = world
        .get::<FightProps>(entity)
        .map_or(0.0, FightProps::max_hp);
    let delta = match amount {
        HealAmount::Flat(hp) => hp,
        HealAmount::MaxHpRatio(ratio) => max_hp * ratio,
    };

    change_hp(world, entity, HpChange::new(delta.max(0.0), reason))
}

/// Statue and GM refills of a living creature, never below 1 HP.
///
/// `revive` raises the dead.
pub fn set_hp_ratio(world: &mut World, entity: Entity, ratio: f32) {
    if !ratio.is_finite() || !is_alive(world, entity) {
        return;
    }

    let Some(max_hp) = world.get::<FightProps>(entity).map(FightProps::max_hp) else {
        return;
    };

    let hp = (max_hp * ratio.clamp(0.0, 1.0)).max(1.0);
    write_hp(world, entity, hp, None, None, false);
}

/// Writes `CUR_HP`, sends its diff and reason, and publishes the HP fact.
///
/// Returns the real delta.
pub(crate) fn write_hp(
    world: &mut World,
    entity: Entity,
    hp: f32,
    reason: Option<HpReason>,
    prop_change: Option<&PropChangeParam>,
    ban_hp_percentage_drop: bool,
) -> f32 {
    let Some(mut props) = world.get_mut::<FightProps>(entity) else {
        return 0.0;
    };
    let max_hp = props.max_hp();
    let old = props.cur_hp();
    let new = normalise_hp(hp.clamp(0.0, max_hp));
    props.set_cur(FightProp::CurHp, new);
    let delta = new - old;

    if delta.abs() > f32::EPSILON {
        let changed = BTreeMap::from([(FightProp::CurHp.code(), new)]);
        send_diff(world, entity, PropDiff(changed));
    }

    if let Some(reason) = reason {
        send_hp_reason(world, entity, delta, reason, prop_change);
    }

    publish(world, entity, old, new, max_hp, ban_hp_percentage_drop);
    mist_trial::on_heal(world, entity, delta);

    delta
}

fn send_hp_reason(
    world: &mut World,
    entity: Entity,
    delta: f32,
    reason: HpReason,
    prop_change: Option<&PropChangeParam>,
) {
    let Some(in_scene) = world.get::<InScene>(entity).copied() else {
        return;
    };

    let viewers = viewers_of(world, entity);
    if viewers.is_empty() {
        return;
    }

    let (prop_reason, param_list) = match prop_change {
        Some(param) => (param.reason, param.params.clone()),
        None => (reason.prop_change_reason(), Vec::new()),
    };
    let notify = EntityFightPropChangeReasonNotify {
        prop_type: FightProp::CurHp.code(),
        reason: prop_reason,
        change_hp_reason: game::ChangeHpReason(reason.code()),
        prop_delta: delta,
        entity_id: in_scene.id.raw(),
        param_list,
        ..EntityFightPropChangeReasonNotify::default()
    };

    send(world, Recipient::Players(viewers), notify);
}

fn publish(
    world: &mut World,
    entity: Entity,
    old_hp: f32,
    cur_hp: f32,
    max_hp: f32,
    ban_hp_percentage_drop: bool,
) {
    match avatar_owner(world, entity) {
        Some((guid, uid)) => emit(
            world,
            AvatarHpChanged { avatar: Guid(guid), uid, cur_hp, max_hp },
        ),
        None => emit(
            world,
            HpRatioChanged {
                entity,
                ratio: hp_ratio(cur_hp, max_hp),
                old_hp,
                cur_hp,
                max_hp,
                ban_hp_percentage_drop,
            },
        ),
    }
}

/// Whether the owner's godmode covers this avatar, for every damage reason.
fn gm_invincible(world: &World, entity: Entity) -> bool {
    if world.get::<Avatar>(entity).is_none() {
        return false;
    }
    owner_of(world, entity).is_some_and(|(player, _)| world.get::<GmInvincible>(player).is_some())
}

/// Caps damage under limbo so HP stops at `max(1, threshold * max_hp)`.
fn limbo_capped(world: &World, entity: Entity, change: &HpChange, cur: f32, max: f32) -> f32 {
    if change.delta >= 0.0 {
        return change.delta;
    }

    let Some(guards) = world.get::<HpGuards>(entity) else {
        return change.delta;
    };

    if !guards.limbo.is_set() || ignores_limbo(world, entity, change.reason) {
        return change.delta;
    }

    let floor = (guards.hp_threshold_ratio.clamp(0.0, 1.0) * max).max(1.0);

    change.delta.max(-(cur - floor).max(0.0))
}

fn ignores_limbo(world: &World, entity: Entity, reason: HpReason) -> bool {
    match reason {
        HpReason::SubKillSelf | HpReason::SubSummon | HpReason::SubScript => true,
        HpReason::SubAbyss => {
            let monster = world
                .get::<EntityKind>(entity)
                .is_some_and(|kind| kind.0 == EntityCategory::Monster);
            monster && world.resource::<CombatConfig>().abyss_kill_limbo_monster
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::events::LifeStateChanged;
    use crate::hp::guard::PileSlot;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    const MAX: f32 = 1000.0;

    fn creature(scene: &mut Scene) -> (Entity, Entity) {
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, MAX)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, MAX)]));
        scene.show(avatar);
        scene.show(monster);

        (avatar, monster)
    }

    fn hp(scene: &Scene, entity: Entity) -> f32 {
        scene.world.get::<FightProps>(entity).unwrap().cur_hp()
    }

    fn damage(scene: &mut Scene, entity: Entity, amount: f32, reason: HpReason) -> HpOutcome {
        change_hp(&mut scene.world, entity, HpChange::new(-amount, reason))
    }

    fn limbo(scene: &mut Scene, entity: Entity, ratio: f32) {
        let mut guards = scene.world.get_mut::<HpGuards>(entity).unwrap();
        guards.limbo.set(PileSlot::Base, true);
        guards.hp_threshold_ratio = ratio;
    }

    #[test]
    fn damage_never_takes_hp_below_zero() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);

        let outcome = damage(&mut scene, monster, 5000.0, HpReason::SubAvatar);

        assert_eq!(outcome, HpOutcome::Killed { real_delta: -MAX });
        assert_eq!(hp(&scene, monster), 0.0);
    }

    #[test]
    fn heal_never_exceeds_max_hp() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);
        damage(&mut scene, avatar, 100.0, HpReason::SubMonster);

        let outcome = heal(
            &mut scene.world,
            avatar,
            HealAmount::Flat(500.0),
            HpReason::AddItem,
        );

        assert_eq!(outcome, HpOutcome::Changed { real_delta: 100.0 });
        assert_eq!(hp(&scene, avatar), MAX);
    }

    #[test]
    fn a_max_hp_ratio_heal_resolves_against_max_hp() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);
        damage(&mut scene, avatar, 600.0, HpReason::SubMonster);

        heal(
            &mut scene.world,
            avatar,
            HealAmount::MaxHpRatio(0.25),
            HpReason::AddItem,
        );

        assert_eq!(hp(&scene, avatar), 650.0);
    }

    #[test]
    fn gm_invincible_blocks_avatar_damage_for_every_reason() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);
        scene.world.entity_mut(scene.player).insert(GmInvincible);

        for reason in [HpReason::SubMonster, HpReason::SubKillSelf, HpReason::SubGm] {
            assert_eq!(
                damage(&mut scene, avatar, 10.0, reason),
                HpOutcome::Unchanged(Blocked::GmInvincible)
            );
        }
        assert_eq!(hp(&scene, avatar), MAX);
    }

    #[test]
    fn gm_invincible_does_not_cover_monsters() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        scene.world.entity_mut(scene.player).insert(GmInvincible);

        let outcome = damage(&mut scene, monster, 10.0, HpReason::SubAvatar);

        assert_eq!(outcome, HpOutcome::Changed { real_delta: -10.0 });
    }

    #[test]
    fn limbo_keeps_hp_at_the_threshold_ratio() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        limbo(&mut scene, monster, 0.3);

        let outcome = damage(&mut scene, monster, 900.0, HpReason::SubAvatar);

        assert_eq!(outcome, HpOutcome::Changed { real_delta: -700.0 });
        assert_eq!(
            damage(&mut scene, monster, 10.0, HpReason::SubAvatar),
            HpOutcome::Unchanged(Blocked::ZeroDelta)
        );
    }

    #[test]
    fn limbo_never_lets_hp_drop_below_one() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        limbo(&mut scene, monster, 0.0);

        damage(&mut scene, monster, 5000.0, HpReason::SubAvatar);

        assert_eq!(hp(&scene, monster), 1.0);
    }

    #[test]
    fn kill_self_summon_and_script_damage_ignore_limbo() {
        for reason in [
            HpReason::SubKillSelf,
            HpReason::SubSummon,
            HpReason::SubScript,
        ] {
            let mut scene = Scene::new();
            let (_, monster) = creature(&mut scene);
            limbo(&mut scene, monster, 0.5);

            let outcome = damage(&mut scene, monster, 5000.0, reason);

            assert_eq!(
                outcome,
                HpOutcome::Killed { real_delta: -MAX },
                "{reason:?}"
            );
        }
    }

    #[test]
    fn abyss_damage_ignores_limbo_on_a_monster_while_configured() {
        let mut scene = Scene::new();
        let (avatar, monster) = creature(&mut scene);
        limbo(&mut scene, monster, 0.5);
        limbo(&mut scene, avatar, 0.5);

        damage(&mut scene, avatar, 5000.0, HpReason::SubAbyss);
        damage(&mut scene, monster, 5000.0, HpReason::SubAbyss);
        assert_eq!((hp(&scene, avatar), hp(&scene, monster)), (500.0, 0.0));

        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        limbo(&mut scene, monster, 0.5);
        scene
            .world
            .resource_mut::<CombatConfig>()
            .abyss_kill_limbo_monster = false;
        damage(&mut scene, monster, 5000.0, HpReason::SubAbyss);
        assert_eq!(hp(&scene, monster), 500.0);
    }

    #[test]
    fn change_hp_ignores_invincible_and_lock_hp_piles() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        let mut guards = scene.world.get_mut::<HpGuards>(monster).unwrap();
        guards.invincible.set(PileSlot::Base, true);
        guards.lock_hp.set(PileSlot::Base, true);

        let outcome = damage(&mut scene, monster, 10.0, HpReason::SubAvatar);

        assert_eq!(outcome, HpOutcome::Changed { real_delta: -10.0 });
    }

    #[test]
    fn an_item_heal_ignores_lock_heal() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);
        damage(&mut scene, avatar, 100.0, HpReason::SubMonster);
        scene
            .world
            .get_mut::<HpGuards>(avatar)
            .unwrap()
            .lock_heal
            .set(PileSlot::Base, true);

        let outcome = heal(
            &mut scene.world,
            avatar,
            HealAmount::Flat(50.0),
            HpReason::AddItem,
        );

        assert_eq!(outcome, HpOutcome::Changed { real_delta: 50.0 });
    }

    #[test]
    fn debt_props_are_never_taken_from_a_source() {
        let props = with_base(&[(FightProp::BaseHp, MAX), (FightProp::CurHpDebts, 300.0)]);
        assert_eq!(
            props.get(FightProp::CurHpDebts, crate::props::Layer::Base),
            0.0
        );
        assert_eq!(props.cur_hp(), MAX);
    }

    #[test]
    fn lethal_damage_sets_dead_and_returns_killed() {
        let mut scene = Scene::new();
        let (avatar, monster) = creature(&mut scene);
        let mut change = HpChange::new(-5000.0, HpReason::SubMonster);
        change.source = Some(monster);
        change.die_type = PlayerDieType::KillByMonster;

        let outcome = change_hp(&mut scene.world, avatar, change);

        assert_eq!(outcome, HpOutcome::Killed { real_delta: -MAX });
        let life = *scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Dead);
        assert_eq!(life.die_type, PlayerDieType::KillByMonster);
        let changed = scene.events::<LifeStateChanged>();
        assert_eq!(changed[0].killer, Some(monster));
    }

    #[test]
    fn a_death_carries_the_dead_creatures_last_move_seq_plus_fifty() {
        let mut scene = Scene::new();
        let (avatar, monster) = creature(&mut scene);
        let moved = |seq| Motion { last_reliable_seq: seq, ..Motion::default() };
        scene.world.entity_mut(avatar).insert(moved(7));
        scene.world.entity_mut(monster).insert(moved(u32::MAX - 9));

        damage(&mut scene, avatar, MAX, HpReason::SubFall);
        damage(&mut scene, monster, MAX, HpReason::SubAvatar);

        let sent = scene.sent::<game::LifeStateChangeNotify>();
        let seqs: Vec<u32> = sent
            .iter()
            .map(|(_, died)| died.move_reliable_seq)
            .collect();
        assert_eq!(seqs, [57, 40]);
        let [(_, own)] = scene
            .sent::<game::AvatarLifeStateChangeNotify>()
            .try_into()
            .unwrap();
        assert_eq!(own.move_reliable_seq, 57);
    }

    #[test]
    fn a_creature_that_never_moved_dies_with_seq_fifty() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);

        damage(&mut scene, monster, MAX, HpReason::SubAvatar);

        let [(_, died)] = scene
            .sent::<game::LifeStateChangeNotify>()
            .try_into()
            .unwrap();
        assert_eq!(died.move_reliable_seq, 50);
    }

    #[test]
    fn an_avatar_killed_without_a_die_type_takes_it_from_the_reason() {
        for (reason, expected) in [
            (HpReason::SubMonster, PlayerDieType::KillByMonster),
            (HpReason::SubGear, PlayerDieType::KillByGear),
            (HpReason::SubFall, PlayerDieType::Fall),
            (HpReason::SubDrawn, PlayerDieType::Drawn),
            (HpReason::SubAbyss, PlayerDieType::Abyss),
            (HpReason::SubGm, PlayerDieType::Gm),
            (HpReason::SubAvatar, PlayerDieType::None),
        ] {
            let mut scene = Scene::new();
            let (avatar, _) = creature(&mut scene);

            damage(&mut scene, avatar, 5000.0, reason);

            let life = scene.world.get::<Life>(avatar).unwrap();
            assert_eq!(life.die_type, expected, "{reason:?}");
        }
    }

    #[test]
    fn a_fall_drown_abyss_or_gm_death_overrides_a_preset_die_type() {
        let mut scene = Scene::new();
        let (avatar, monster) = creature(&mut scene);
        let mut change = HpChange::new(-5000.0, HpReason::SubDrawn);
        change.source = Some(monster);
        change.die_type = PlayerDieType::KillByGear;

        change_hp(&mut scene.world, avatar, change);

        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.die_type, PlayerDieType::Drawn);
    }

    #[test]
    fn a_monster_takes_a_die_type_only_from_drowning_or_the_abyss() {
        for (reason, expected) in [
            (HpReason::SubDrawn, PlayerDieType::Drawn),
            (HpReason::SubAbyss, PlayerDieType::Abyss),
            (HpReason::SubFall, PlayerDieType::None),
            (HpReason::SubGm, PlayerDieType::None),
        ] {
            let mut scene = Scene::new();
            let (_, monster) = creature(&mut scene);

            damage(&mut scene, monster, 5000.0, reason);

            let life = scene.world.get::<Life>(monster).unwrap();
            assert_eq!(life.die_type, expected, "{reason:?}");
        }
    }

    #[test]
    fn a_dead_creature_takes_no_hp_change() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        damage(&mut scene, monster, 5000.0, HpReason::SubAvatar);
        scene.clear();

        let outcome = heal(
            &mut scene.world,
            monster,
            HealAmount::Flat(10.0),
            HpReason::AddItem,
        );

        assert_eq!(outcome, HpOutcome::Unchanged(Blocked::Dead));
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn an_entity_without_props_is_not_a_creature() {
        let mut scene = Scene::new();
        let rock = scene.world.spawn_empty().id();
        let outcome = damage(&mut scene, rock, 1.0, HpReason::SubAvatar);

        assert_eq!(outcome, HpOutcome::Unchanged(Blocked::NotACreature));
    }

    #[test]
    fn a_change_sends_the_update_then_its_reason_to_the_viewers() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);

        damage(&mut scene, avatar, 40.0, HpReason::SubFall);

        assert_eq!(
            scene.kinds(),
            [
                MessageKind::AvatarFightPropUpdateNotify,
                MessageKind::EntityFightPropUpdateNotify,
                MessageKind::EntityFightPropChangeReasonNotify,
            ]
        );
        let id = scene.entity_id(avatar);
        let [(to, reason)] = scene
            .sent::<EntityFightPropChangeReasonNotify>()
            .try_into()
            .unwrap();
        assert_eq!(to, Recipient::Players(vec![OWNER]));
        assert_eq!(reason.entity_id, id);
        assert_eq!(reason.prop_type, FightProp::CurHp.code());
        assert_eq!(reason.prop_delta, -40.0);
        assert_eq!(reason.change_hp_reason, game::ChangeHpReason::SUB_FALL);
        assert_eq!(reason.reason, PropChangeReason::NONE);
        let changed = scene.events::<AvatarHpChanged>();
        assert_eq!((changed[0].uid, changed[0].cur_hp), (OWNER, 960.0));
    }

    #[test]
    fn a_change_with_a_prop_change_param_sends_its_reason_and_params() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);
        damage(&mut scene, avatar, 100.0, HpReason::SubFall);
        let statue = PropChangeParam {
            reason: PropChangeReason::STATUE_RECOVER,
            params: vec![7],
        };
        let change = HpChange {
            prop_change: Some(statue),
            ..HpChange::new(40.0, HpReason::AddStatue)
        };

        change_hp(&mut scene.world, avatar, change);

        let (_, reason) = scene
            .sent::<EntityFightPropChangeReasonNotify>()
            .pop()
            .unwrap();
        assert_eq!(reason.reason, PropChangeReason::STATUE_RECOVER);
        assert_eq!(reason.param_list, [7]);
        assert_eq!(reason.change_hp_reason, game::ChangeHpReason::ADD_STATUE);
        assert_eq!(reason.prop_delta, 40.0);
    }

    #[test]
    fn a_monster_change_publishes_its_hp_ratio() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);

        damage(&mut scene, monster, 250.0, HpReason::SubAvatar);

        let changed = scene.events::<HpRatioChanged>();
        assert_eq!(
            changed,
            [HpRatioChanged {
                entity: monster,
                ratio: 0.75,
                old_hp: 1000.0,
                cur_hp: 750.0,
                max_hp: 1000.0,
                ban_hp_percentage_drop: false,
            }]
        );
    }

    #[test]
    fn a_non_finite_delta_changes_nothing_on_a_gm_invincible_avatar() {
        let mut scene = Scene::new();
        let (avatar, monster) = creature(&mut scene);
        scene.world.entity_mut(scene.player).insert(GmInvincible);

        for delta in [f32::NAN, f32::NEG_INFINITY] {
            let outcome = change_hp(
                &mut scene.world,
                avatar,
                HpChange::new(delta, HpReason::SubMonster),
            );
            assert_eq!(outcome, HpOutcome::Unchanged(Blocked::NotFinite));
        }
        let outcome = damage(&mut scene, monster, f32::NAN, HpReason::SubAvatar);

        assert_eq!(outcome, HpOutcome::Unchanged(Blocked::NotFinite));
        assert_eq!((hp(&scene, avatar), hp(&scene, monster)), (MAX, MAX));
        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Alive);
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn set_hp_ratio_ignores_a_non_finite_ratio() {
        let mut scene = Scene::new();
        let (avatar, _) = creature(&mut scene);
        damage(&mut scene, avatar, 400.0, HpReason::SubMonster);

        set_hp_ratio(&mut scene.world, avatar, f32::NAN);

        assert_eq!(hp(&scene, avatar), 600.0);
    }

    #[test]
    fn set_hp_ratio_leaves_a_dead_creature_at_zero() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);
        damage(&mut scene, monster, 5000.0, HpReason::SubAvatar);
        scene.clear();

        set_hp_ratio(&mut scene.world, monster, 1.0);

        assert_eq!(hp(&scene, monster), 0.0);
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn set_hp_ratio_never_leaves_a_living_creature_below_one_hp() {
        let mut scene = Scene::new();
        let (_, monster) = creature(&mut scene);

        set_hp_ratio(&mut scene.world, monster, 0.0);

        assert_eq!(hp(&scene, monster), 1.0);
        let life = scene.world.get::<Life>(monster).unwrap();
        assert_eq!(life.state, LifeState::Alive);
    }

    #[test]
    fn hp_reason_codes_match_the_protocol() {
        assert_eq!(HpReason::SubFall.code(), game::ChangeHpReason::SUB_FALL.0);
        assert_eq!(HpReason::ByLua.code(), game::ChangeHpReason::BY_LUA.0);
        assert_eq!(HpReason::AddGm.code(), game::ChangeHpReason::ADD_GM.0);
        assert_eq!(
            HpReason::AttackByEnergy.code(),
            game::ChangeHpReason::ATTACK_BY_ENERGY.0
        );
    }
}
