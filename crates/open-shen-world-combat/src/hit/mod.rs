//! Client-reported hits: validated, then applied once the forwards are out.

pub(crate) mod evt;
pub mod recompute;

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    AbilityIdentifier, AttackResult, CombatInvokeEntry, EvtBeingHitInfo, Vector,
};
use open_shen_resources::{ActionParams, ConfigAbility, Site};
use open_shen_types::{ElementType, EntityId, Guid, LifeState, Uid};
use open_shen_world_scene::authority::Authority;
use open_shen_world_scene::enter::Entering;
use open_shen_world_scene::entity::PlayerOwned;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict, controls};
use tracing::{debug, warn};

use crate::element::ReactionType;
use crate::element::reaction;
use crate::hit::recompute::{DamageHooks, server_damage};
use crate::hp::guard::HpGuards;
use crate::hp::{HpChange, HpOutcome, HpReason, change_hp};
use crate::life::kill::{
    DieRecord, DieRecords, attacker_reason, is_die_invincible, original_player, top_owner,
};
use crate::life::{Life, is_alive};
use crate::props::FightProps;
use crate::props::notify::avatar_owner;
use crate::stats::fight;
use crate::stats::mist_trial;

/// `[game.combat]`, all off by default so the client's damage stands as sent.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CombatLimits {
    /// Only a player owning or controlling the attacker or defender may report the hit.
    pub check_hit_sender: bool,
    /// A hit above this is dropped, and unset caps nothing.
    pub max_hit_damage: Option<f32>,
    /// An accepted hit takes `recompute::server_damage` where it resolves.
    pub recompute_damage: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HitVerdict {
    Apply(AcceptedHit),
    NoDamage(NoDamage),
    Drop(DropHit),
}

/// Forwarded with its damage cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoDamage {
    DefenderMissing,
    InTransfer,
    UnknownAttacker,
    NotInvolved,
    DefenderDead,
    Guarded,
    DieInvincible,
}

/// Why a hit was dropped from an invoke.
///
/// The standalone notifies forward it, damage cleared unless `NonFinite`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropHit {
    NonFinite,
    NegativeDamage,
    OverLimit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AcceptedHit {
    pub defender: Entity,
    /// None when only its die record still answers for it.
    pub attacker: Option<Entity>,
    pub attacker_uid: Option<Uid>,
    pub reason: HpReason,
    pub damage: f32,
    pub element: ElementType,
    pub critical: bool,
    pub source: HitSource,
}

/// What a hit names: its ability, modifier applier and amplify reaction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitSource {
    pub ability: Option<Arc<ConfigAbility>>,
    /// The invoke site of `ability` the attack came from.
    pub local_id: i32,
    /// The modifier's applier, else its owner.
    ///
    /// `hit_source` covers an owner that died.
    pub applier: Option<EntityId>,
    /// The hit's `amplify_reaction_type`, read for anim event hits too.
    pub amplify_reaction: ReactionType,
}

impl HitSource {
    /// The `attackTag` of a `DamageByAttackValue` or `TriggerAttackEvent` site.
    pub fn attack_tag(&self) -> Option<&str> {
        let site = self.ability.as_ref()?.sites.get(self.local_id)?;
        let Site::Action(action) = site else {
            return None;
        };

        let ActionParams::Attack(info) = &action.params else {
            return None;
        };

        Some(&info.attack_tag)
    }
}

/// Resolves a hit's `ability_identifier` in its scene.
///
/// world-ability fills it.
pub type HitSourceFn = fn(&World, Entity, &AbilityIdentifier) -> HitSource;

/// An accepted hit that reached a living creature, read by challenges.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureDamaged {
    pub target: Entity,
    pub attacker: Option<Entity>,
    pub attacker_uid: Option<Uid>,
    pub amount: f32,
    pub element: ElementType,
    pub critical: bool,
    pub ability: Option<Arc<ConfigAbility>>,
}

impl Event for CreatureDamaged {}

/// A recomputed hit a shield absorbed, read by challenges.
#[derive(Clone, Debug, PartialEq)]
pub struct ShieldAbsorbed {
    pub defender: Entity,
    /// The hit attacker's top owner, or itself.
    pub attacker: Entity,
    pub amount: f32,
}

impl Event for ShieldAbsorbed {}

/// A hit on a defender not dead, with damage or without, read by gadget controllers' `OnBeHurt`.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureHurt {
    pub target: Entity,
    pub attacker_uid: Option<Uid>,
    pub element: ElementType,
}

impl Event for CreatureHurt {}

#[derive(Clone, Debug, PartialEq)]
pub struct AvatarBeaten {
    pub uid: Uid,
    pub scene: Entity,
    pub avatar: Guid,
    pub attacker: Option<Entity>,
}

impl Event for AvatarBeaten {}

/// Hits accepted by the handler, applied by `apply_pending_hits` once the forwards are pushed.
#[derive(Resource, Debug, Default)]
pub(crate) struct PendingHits(pub(crate) Vec<AcceptedHit>);

enum Attacker {
    Alive(Entity),
    Dead(DieRecord),
}

/// The one place hit validation tightens.
pub fn validate_hit(
    world: &World,
    ctx: &InvokeCtx,
    attack: &AttackResult,
    limits: &CombatLimits,
) -> HitVerdict {
    let (defender, attacker) = match locate_parties(world, ctx, attack) {
        Ok(parties) => parties,
        Err(verdict) => return verdict,
    };

    if let Some(verdict) = reject_report(world, ctx, attack, limits, defender, &attacker) {
        return verdict;
    }

    if let Some(no_damage) = reject_defender(world, defender) {
        return HitVerdict::NoDamage(no_damage);
    }

    HitVerdict::Apply(accept(world, ctx.scene, defender, attacker, attack))
}

/// The defender and attacker the hit names, or the verdict for a hit that can't name them.
fn locate_parties(
    world: &World,
    ctx: &InvokeCtx,
    attack: &AttackResult,
) -> Result<(Entity, Attacker), HitVerdict> {
    if !all_finite(attack) {
        return Err(HitVerdict::Drop(DropHit::NonFinite));
    }

    let Some(defender) = entity_by_id(world, ctx.scene, EntityId::from_raw(attack.defense_id))
    else {
        return Err(HitVerdict::NoDamage(NoDamage::DefenderMissing));
    };

    if owning_player(world, defender).is_some_and(|player| world.get::<Entering>(player).is_some())
    {
        return Err(HitVerdict::NoDamage(NoDamage::InTransfer));
    }

    let Some(attacker) = find_attacker(world, ctx.scene, attack.attacker_id) else {
        return Err(HitVerdict::NoDamage(NoDamage::UnknownAttacker));
    };

    Ok((defender, attacker))
}

/// The verdict for a hit that is negative, over the limit or sent by a stranger.
fn reject_report(
    world: &World,
    ctx: &InvokeCtx,
    attack: &AttackResult,
    limits: &CombatLimits,
    defender: Entity,
    attacker: &Attacker,
) -> Option<HitVerdict> {
    if attack.damage < 0.0 {
        return Some(HitVerdict::Drop(DropHit::NegativeDamage));
    }

    if limits
        .max_hit_damage
        .is_some_and(|limit| attack.damage > limit)
    {
        warn!(
            "hit of {} from {} is over the damage limit, dropped",
            attack.damage, ctx.uid
        );
        return Some(HitVerdict::Drop(DropHit::OverLimit));
    }

    if limits.check_hit_sender && !involved(world, ctx, defender, attacker) {
        debug!(
            "hit from {} names neither of its creatures, no damage",
            ctx.uid
        );
        return Some(HitVerdict::NoDamage(NoDamage::NotInvolved));
    }

    None
}

/// Why the defender takes no damage, if it can't.
fn reject_defender(world: &World, defender: Entity) -> Option<NoDamage> {
    let alive = world
        .get::<Life>(defender)
        .is_some_and(|life| life.state == LifeState::Alive);
    if world.get::<FightProps>(defender).is_none() || !alive {
        return Some(NoDamage::DefenderDead);
    }

    if world
        .get::<HpGuards>(defender)
        .is_some_and(HpGuards::blocks_damage)
    {
        return Some(NoDamage::Guarded);
    }

    let die_invincible = world.get::<Avatar>(defender).is_some()
        && owning_player(world, defender).is_some_and(|player| is_die_invincible(world, player));
    if die_invincible {
        return Some(NoDamage::DieInvincible);
    }

    None
}

fn accept(
    world: &World,
    scene: Entity,
    defender: Entity,
    attacker: Attacker,
    attack: &AttackResult,
) -> AcceptedHit {
    let (attacker, attacker_uid, reason) = match attacker {
        Attacker::Alive(entity) => (
            Some(entity),
            original_player(world, entity),
            attacker_reason(world, entity),
        ),
        Attacker::Dead(record) => (None, record.owner, record.hit_reason),
    };
    AcceptedHit {
        defender,
        attacker,
        attacker_uid,
        reason,
        damage: attack.damage,
        element: ElementType::from_code(attack.element_type).unwrap_or(ElementType::None),
        critical: attack.is_crit,
        source: HitSource {
            amplify_reaction: ReactionType(attack.amplify_reaction_type),
            ..hit_source(world, scene, attack)
        },
    }
}

/// An anim event attack names no ability.
fn hit_source(world: &World, scene: Entity, attack: &AttackResult) -> HitSource {
    if !attack.anim_event_id.is_empty() {
        return HitSource::default();
    }

    let resolve = world.resource::<DamageHooks>().hit_source;
    let (Some(id), Some(resolve)) = (attack.ability_identifier.as_ref(), resolve) else {
        return HitSource::default();
    };

    let mut source = resolve(world, scene, id);
    if source.applier.is_none() && modifier_owner_died(world, scene, id) {
        source.applier = Some(EntityId::from_raw(attack.attacker_id));
    }

    source
}

/// The 7.2 client keeps naming a chain's modifier after an earlier hit killed its owner.
fn modifier_owner_died(world: &World, scene: Entity, id: &AbilityIdentifier) -> bool {
    if id.modifier_owner_id == 0 {
        return false;
    }

    let owner = EntityId::from_raw(id.modifier_owner_id);
    let now = world.resource::<WallClock>().now();

    world
        .resource::<DieRecords>()
        .find(scene, owner, now)
        .is_some()
}

/// A lock-HP or prop-less defender still gets hurt, at zero damage.
fn undamaged_hit(world: &World, ctx: &InvokeCtx, attack: &AttackResult) -> Option<AcceptedHit> {
    let defender = entity_by_id(world, ctx.scene, EntityId::from_raw(attack.defense_id))?;
    if is_dead(world, defender) {
        return None;
    }

    let attacker = find_attacker(world, ctx.scene, attack.attacker_id)?;

    Some(accept(world, ctx.scene, defender, attacker, attack))
}

fn is_dead(world: &World, entity: Entity) -> bool {
    world
        .get::<Life>(entity)
        .is_some_and(|life| life.state == LifeState::Dead)
}

/// Checks the damage, rates, angles and vectors.
///
/// Anything else may be any float.
fn all_finite(attack: &AttackResult) -> bool {
    let collision = attack.hit_collision.clone().unwrap_or_default();
    let vectors = [
        &collision.hit_point,
        &collision.hit_dir,
        &attack.resolved_dir,
    ];
    let floats = [
        attack.damage,
        attack.element_amplify_rate,
        attack.damage_shield,
        attack.endure_delta,
        collision.attackee_hit_force_angle,
        collision.attackee_hit_entity_angle,
    ];

    floats.iter().all(|value| value.is_finite()) && vectors.into_iter().flatten().all(finite_vector)
}

fn finite_vector(vector: &Vector) -> bool {
    vector.x.is_finite() && vector.y.is_finite() && vector.z.is_finite()
}

/// The living creature, else its die record.
fn find_attacker(world: &World, scene: Entity, raw_id: u32) -> Option<Attacker> {
    let id = EntityId::from_raw(raw_id);
    if let Some(entity) = entity_by_id(world, scene, id) {
        return Some(Attacker::Alive(entity));
    }

    let now = world.resource::<WallClock>().now();
    let record = world.resource::<DieRecords>().find(scene, id, now)?;

    Some(Attacker::Dead(record.clone()))
}

/// An avatar's player, or an owned gadget's.
fn owning_player(world: &World, entity: Entity) -> Option<Entity> {
    if let Some(owned) = world.get::<PlayerOwned>(entity) {
        return world.resource::<PlayerIndex>().get(owned.0);
    }
    owner_of(world, entity).map(|(player, _)| player)
}

fn involved(world: &World, ctx: &InvokeCtx, defender: Entity, attacker: &Attacker) -> bool {
    let sent_by = |entity: Entity| {
        controls(world, ctx, entity)
            || world.get::<PlayerOwned>(entity) == Some(&PlayerOwned(ctx.uid))
            || world.get::<Authority>(entity) == Some(&Authority(ctx.peer))
    };
    let attacker_sent = match attacker {
        Attacker::Alive(entity) => sent_by(*entity),
        Attacker::Dead(record) => record.owner == Some(ctx.uid),
    };

    attacker_sent || sent_by(defender)
}

/// The `EVT_BEING_HIT` route: validates, writes the damage the peers see, queues the rest.
pub(crate) fn on_being_hit(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let CombatData::EvtBeingHit(info) = &mut entry.combat_data else {
        return InvokeVerdict::Drop;
    };
    take_hit(world, ctx, info)
}

/// Validates one hit, writes the damage the peers see into it and queues an accepted one.
pub(crate) fn take_hit(
    world: &mut World,
    ctx: &InvokeCtx,
    info: &mut EvtBeingHitInfo,
) -> InvokeVerdict {
    let attack = info.attack_result.get_or_insert_default();
    let limits = *world.resource::<CombatLimits>();

    match validate_hit(world, ctx, attack, &limits) {
        HitVerdict::Drop(DropHit::NonFinite) => InvokeVerdict::Drop,
        HitVerdict::Drop(_) => {
            attack.damage = 0.0;
            InvokeVerdict::Drop
        }
        HitVerdict::NoDamage(NoDamage::DefenderMissing) => {
            attack.critical_rand = u32::MAX;
            InvokeVerdict::Forward { about: None }
        }
        HitVerdict::NoDamage(why) => forward_undamaged(world, ctx, attack, why),
        HitVerdict::Apply(hit) => queue_hit(world, ctx, attack, hit, limits.recompute_damage),
    }
}

/// Clears the damage.
///
/// A guarded or dead defender still gets hurt, at zero.
fn forward_undamaged(
    world: &mut World,
    ctx: &InvokeCtx,
    attack: &mut AttackResult,
    why: NoDamage,
) -> InvokeVerdict {
    attack.damage = 0.0;
    let about = entity_by_id(world, ctx.scene, EntityId::from_raw(attack.defense_id));
    if matches!(why, NoDamage::Guarded | NoDamage::DefenderDead)
        && let Some(hit) = undamaged_hit(world, ctx, attack)
    {
        world.resource_mut::<PendingHits>().0.push(hit);
    }

    InvokeVerdict::Forward { about }
}

/// Queues an accepted hit, first putting the server's own damage in it when recomputing.
fn queue_hit(
    world: &mut World,
    ctx: &InvokeCtx,
    attack: &mut AttackResult,
    mut hit: AcceptedHit,
    recompute_damage: bool,
) -> InvokeVerdict {
    let about = Some(hit.defender);
    let server = (recompute_damage || counts_absorbs(world, &hit))
        .then(|| server_damage(world, attack, &hit))
        .flatten();
    if recompute_damage && let Some(server) = server {
        if (server.damage - hit.damage).abs() > 0.01 {
            debug!(
                "hit from {}: server damage {} for the client's {}",
                ctx.uid, server.damage, hit.damage
            );
        }

        hit.damage = server.damage;
        hit.critical = server.critical;
        attack.damage = server.damage;
        attack.is_crit = server.critical;
    }

    world.resource_mut::<PendingHits>().0.push(hit);

    InvokeVerdict::Forward { about }
}

/// Does a challenge need the absorbs only `server_damage` finds?
fn counts_absorbs(world: &World, hit: &AcceptedHit) -> bool {
    let Some(attacker) = hit.attacker else {
        return false;
    };
    let counts = world.resource::<DamageHooks>().counts_absorbs;
    let attacker = top_owner(world, attacker).unwrap_or(attacker);

    counts.is_some_and(|counts| counts(world, attacker))
}

/// React system, before `CombatSet::Recalc`: hurts per queued hit in arrival order.
pub(crate) fn apply_pending_hits(world: &mut World) {
    let hits = std::mem::take(&mut world.resource_mut::<PendingHits>().0);
    for hit in hits {
        // An earlier hit of this batch may have killed the defender.
        if is_dead(world, hit.defender) {
            continue;
        }

        let reaction = reaction::resolve(world, &hit);
        let outcome =
            (hit.damage > 0.0 && is_alive(world, hit.defender)).then(|| take_damage(world, &hit));
        if let Some(found) = reaction {
            reaction::report(world, found, hit.damage, outcome);
        }

        fight::on_hurt(world, &hit);
        mist_trial::on_hurt(world, &hit);

        let hurt = CreatureHurt {
            target: hit.defender,
            attacker_uid: hit.attacker_uid,
            element: hit.element,
        };

        emit(world, hurt);
    }
}

fn take_damage(world: &mut World, hit: &AcceptedHit) -> HpOutcome {
    // Ahead of the HP change, so a challenge counts the killing hit before the death runs.
    let damaged = CreatureDamaged {
        target: hit.defender,
        attacker: hit.attacker,
        attacker_uid: hit.attacker_uid,
        amount: hit.damage,
        element: hit.element,
        critical: hit.critical,
        ability: hit.source.ability.clone(),
    };

    emit(world, damaged);
    let scene = world.get::<InScene>(hit.defender).map(|at| at.scene);
    if let (Some((guid, uid)), Some(scene)) = (avatar_owner(world, hit.defender), scene) {
        let beaten = AvatarBeaten {
            uid,
            scene,
            avatar: Guid(guid),
            attacker: hit.attacker,
        };
        emit(world, beaten);
    }

    let change = HpChange {
        source: hit.attacker,
        attack_tag: hit.source.attack_tag().map(str::to_owned),
        ability: hit.source.ability.clone(),
        hit_element: Some(hit.element),
        ..HpChange::new(-hit.damage, hit.reason)
    };

    change_hp(world, hit.defender, change)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{CombatTypeArgument, EnterType, HitCollision, VisionType};
    use open_shen_types::{EntityCategory, FightProp, PeerId, PlayerDieType, SceneId, Vec3};
    use open_shen_world_scene::enter::{
        ArrivalFrom, Destination, EnterState, EnterToken, Origin, TransferReason,
    };
    use open_shen_world_scene::entity::VisionContext;
    use open_shen_world_scene::kind::SceneKind;

    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_resources::{
        AbilityTables, ConstValueRow, ConstValues, ItemTables, ResourcePack,
    };
    use open_shen_world_scene::entity::EntityKind;

    use super::*;
    use crate::hit::recompute::{AttackConfig, AttackFn, DamageHooks};
    use crate::hp::guard::PileSlot;
    use crate::life::kill::{CreatureDied, start_die_invincible};
    use crate::props::init::CreatureLevel;
    use crate::props::testing::with_base;
    use crate::testing::{GUID, OWNER, START, Scene};

    const PEER: PeerId = PeerId(1);

    struct Hit {
        scene: Scene,
        avatar: Entity,
        monster: Entity,
    }

    impl Hit {
        fn new() -> Self {
            let mut scene = Scene::new();
            let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
            let monster = scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));
            scene.show(avatar);
            scene.show(monster);

            Self { scene, avatar, monster }
        }

        fn ctx(&self) -> InvokeCtx {
            InvokeCtx {
                uid: OWNER,
                player: self.scene.player,
                scene: self.scene.scene,
                peer: PEER,
            }
        }

        fn id(&self, entity: Entity) -> u32 {
            self.scene.entity_id(entity)
        }

        fn attack(&self, attacker: Entity, defender: Entity, damage: f32) -> AttackResult {
            AttackResult {
                attacker_id: self.id(attacker),
                defense_id: self.id(defender),
                damage,
                element_type: ElementType::Fire.code(),
                ..AttackResult::default()
            }
        }

        fn validate(&self, attack: &AttackResult, limits: CombatLimits) -> HitVerdict {
            validate_hit(&self.scene.world, &self.ctx(), attack, &limits)
        }

        fn route(&mut self, attack: AttackResult) -> (InvokeVerdict, AttackResult) {
            let mut entry = CombatInvokeEntry {
                combat_data: CombatData::EvtBeingHit(EvtBeingHitInfo {
                    attack_result: Some(attack),
                    ..EvtBeingHitInfo::default()
                }),
                ..CombatInvokeEntry::default()
            };
            let ctx = self.ctx();
            let verdict = on_being_hit(&mut self.scene.world, &ctx, &mut entry);
            let CombatData::EvtBeingHit(info) = entry.combat_data else {
                unreachable!("the handler keeps the variant");
            };

            (verdict, info.attack_result.unwrap())
        }

        fn hp(&self, entity: Entity) -> f32 {
            self.scene.world.get::<FightProps>(entity).unwrap().cur_hp()
        }

        fn pending(&self) -> usize {
            self.scene.world.resource::<PendingHits>().0.len()
        }
    }

    fn accepted(verdict: HitVerdict) -> AcceptedHit {
        match verdict {
            HitVerdict::Apply(hit) => hit,
            other => panic!("expected an accepted hit, got {other:?}"),
        }
    }

    #[test]
    fn a_non_finite_float_drops_the_entry() {
        let hit = Hit::new();
        let base = hit.attack(hit.avatar, hit.monster, 10.0);
        let nan_point = Vector { x: f32::NAN, ..Vector::default() };
        let cases = [
            AttackResult { damage: f32::NAN, ..base.clone() },
            AttackResult { endure_delta: f32::INFINITY, ..base.clone() },
            AttackResult {
                resolved_dir: Some(nan_point.clone()),
                ..base.clone()
            },
            AttackResult {
                hit_collision: Some(HitCollision {
                    hit_point: Some(nan_point),
                    ..HitCollision::default()
                }),
                ..base.clone()
            },
            AttackResult {
                hit_collision: Some(HitCollision {
                    attackee_hit_force_angle: f32::NEG_INFINITY,
                    ..HitCollision::default()
                }),
                ..base
            },
        ];

        for attack in cases {
            let verdict = hit.validate(&attack, CombatLimits::default());
            assert_eq!(verdict, HitVerdict::Drop(DropHit::NonFinite), "{attack:?}");
        }
    }

    #[test]
    fn a_dropped_hit_is_not_forwarded() {
        let mut hit = Hit::new();
        let attack = AttackResult {
            damage: f32::NAN,
            ..hit.attack(hit.avatar, hit.monster, 0.0)
        };

        let (verdict, _) = hit.route(attack);

        assert_eq!(verdict, InvokeVerdict::Drop);
        assert_eq!(hit.pending(), 0);
    }

    #[test]
    fn a_missing_defender_forwards_with_max_critical_rand() {
        let mut hit = Hit::new();
        let mut attack = hit.attack(hit.avatar, hit.monster, 10.0);
        attack.defense_id = EntityId::new(EntityCategory::Monster, 999).unwrap().raw();

        let (verdict, sent) = hit.route(attack);

        assert_eq!(verdict, InvokeVerdict::Forward { about: None });
        assert_eq!(sent.critical_rand, u32::MAX);
        assert_eq!(hit.pending(), 0);
    }

    #[test]
    fn a_defender_in_transfer_takes_no_damage() {
        let mut hit = Hit::new();
        let entering = Entering {
            token: EnterToken(1),
            state: EnterState::Notified,
            dest: Destination {
                scene_id: SceneId(3),
                kind: SceneKind::BigWorld,
                pos: Vec3::ZERO,
                rot: Vec3::ZERO,
                dungeon: None,
            },
            reason: TransferReason::Gm,
            enter_type: EnterType::ENTER_GOTO,
            origin: Origin::Arrival(ArrivalFrom::Elsewhere),
            vision: VisionContext { kind: VisionType::MEET, param: 0 },
        };
        hit.scene
            .world
            .entity_mut(hit.scene.player)
            .insert(entering);
        let attack = hit.attack(hit.monster, hit.avatar, 10.0);

        let verdict = hit.validate(&attack, CombatLimits::default());

        assert_eq!(verdict, HitVerdict::NoDamage(NoDamage::InTransfer));
    }

    #[test]
    fn an_unknown_attacker_deals_no_damage_and_the_forward_shows_none() {
        let mut hit = Hit::new();
        let mut attack = hit.attack(hit.avatar, hit.monster, 10.0);
        attack.attacker_id = EntityId::new(EntityCategory::Avatar, 999).unwrap().raw();

        let (verdict, sent) = hit.route(attack);

        let about = Some(hit.monster);
        assert_eq!(verdict, InvokeVerdict::Forward { about });
        assert_eq!(sent.damage, 0.0);
        assert_eq!(hit.pending(), 0);
    }

    #[test]
    fn a_dead_attacker_from_die_records_still_deals_damage() {
        let mut hit = Hit::new();
        let attack = hit.attack(hit.monster, hit.avatar, 10.0);
        crate::life::kill::kill(&mut hit.scene.world, hit.monster, HpReason::SubAvatar, None);
        hit.scene.world.despawn(hit.monster);

        let found = accepted(hit.validate(&attack, CombatLimits::default()));

        assert_eq!(found.attacker, None);
        assert_eq!(found.reason, HpReason::SubMonster);
        assert_eq!(found.damage, 10.0);
    }

    #[test]
    fn negative_damage_is_dropped() {
        let hit = Hit::new();
        let attack = hit.attack(hit.avatar, hit.monster, -1.0);
        let verdict = hit.validate(&attack, CombatLimits::default());

        assert_eq!(verdict, HitVerdict::Drop(DropHit::NegativeDamage));
    }

    #[test]
    fn damage_over_a_set_limit_is_dropped() {
        let hit = Hit::new();
        let limits = CombatLimits {
            max_hit_damage: Some(100.0),
            ..CombatLimits::default()
        };

        let over = hit.validate(&hit.attack(hit.avatar, hit.monster, 100.5), limits);
        let at = hit.validate(&hit.attack(hit.avatar, hit.monster, 100.0), limits);

        assert_eq!(over, HitVerdict::Drop(DropHit::OverLimit));
        assert_eq!(accepted(at).damage, 100.0);
    }

    #[test]
    fn no_damage_limit_applies_by_default() {
        let hit = Hit::new();
        let attack = hit.attack(hit.avatar, hit.monster, 1.0e9);
        let found = accepted(hit.validate(&attack, CombatLimits::default()));

        assert_eq!(found.damage, 1.0e9);
    }

    #[test]
    fn an_uninvolved_sender_deals_no_damage_only_when_the_check_is_on() {
        let mut hit = Hit::new();
        let other = hit.scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));
        hit.scene
            .world
            .entity_mut(other)
            .insert(Authority(PeerId(2)));
        hit.scene
            .world
            .entity_mut(hit.monster)
            .insert(Authority(PeerId(2)));
        let attack = hit.attack(other, hit.monster, 10.0);
        let checked = CombatLimits { check_hit_sender: true, ..CombatLimits::default() };

        let on = hit.validate(&attack, checked);
        let off = hit.validate(&attack, CombatLimits::default());

        assert_eq!(on, HitVerdict::NoDamage(NoDamage::NotInvolved));
        assert_eq!(accepted(off).damage, 10.0);
    }

    #[test]
    fn the_sender_check_passes_for_an_owned_attacker_or_a_controlled_defender() {
        let mut hit = Hit::new();
        hit.scene
            .world
            .entity_mut(hit.monster)
            .insert(Authority(PEER));
        let checked = CombatLimits { check_hit_sender: true, ..CombatLimits::default() };

        let own_avatar = hit.validate(&hit.attack(hit.avatar, hit.monster, 1.0), checked);
        let controlled = hit.validate(&hit.attack(hit.monster, hit.avatar, 1.0), checked);

        assert!(matches!(own_avatar, HitVerdict::Apply(_)));
        assert!(matches!(controlled, HitVerdict::Apply(_)));
    }

    #[test]
    fn a_dead_defender_takes_no_damage() {
        let mut hit = Hit::new();
        crate::life::kill::kill(&mut hit.scene.world, hit.monster, HpReason::SubAvatar, None);
        let attack = hit.attack(hit.avatar, hit.monster, 10.0);

        let verdict = hit.validate(&attack, CombatLimits::default());

        assert_eq!(verdict, HitVerdict::NoDamage(NoDamage::DefenderDead));
    }

    #[test]
    fn an_invincible_or_hp_locked_defender_takes_no_damage() {
        for lock in [false, true] {
            let mut hit = Hit::new();
            let mut guards = hit.scene.world.get_mut::<HpGuards>(hit.monster).unwrap();
            if lock {
                guards.lock_hp.set(PileSlot::Base, true);
            } else {
                guards.invincible.set(PileSlot::Base, true);
            }
            let attack = hit.attack(hit.avatar, hit.monster, 10.0);

            let verdict = hit.validate(&attack, CombatLimits::default());

            assert_eq!(verdict, HitVerdict::NoDamage(NoDamage::Guarded));
        }
    }

    #[test]
    fn die_invincible_avatars_take_no_damage() {
        let mut hit = Hit::new();
        let player = hit.scene.player;
        hit.scene
            .world
            .entity_mut(player)
            .insert(PausableClock::new(0, START));
        hit.scene
            .world
            .init_resource::<crate::life::kill::DieInvincibleWindow>();
        start_die_invincible(&mut hit.scene.world, player);

        let on_avatar = hit.validate(
            &hit.attack(hit.monster, hit.avatar, 10.0),
            Default::default(),
        );
        let on_monster = hit.validate(
            &hit.attack(hit.avatar, hit.monster, 10.0),
            Default::default(),
        );

        assert_eq!(on_avatar, HitVerdict::NoDamage(NoDamage::DieInvincible));
        assert!(matches!(on_monster, HitVerdict::Apply(_)));
    }

    #[test]
    fn an_accepted_hit_sets_the_reason_by_attacker_kind() {
        let mut hit = Hit::new();
        let gear = hit
            .scene
            .world
            .spawn(open_shen_world_scene::entity::EntityKind(
                EntityCategory::Gadget,
            ))
            .id();
        let id = EntityId::new(EntityCategory::Gadget, 50).unwrap();
        hit.scene
            .world
            .entity_mut(gear)
            .insert(InScene { scene: hit.scene.scene, id });

        let by_avatar = accepted(hit.validate(
            &hit.attack(hit.avatar, hit.monster, 1.0),
            Default::default(),
        ));
        let by_monster = accepted(hit.validate(
            &hit.attack(hit.monster, hit.avatar, 1.0),
            Default::default(),
        ));
        let by_gear =
            accepted(hit.validate(&hit.attack(gear, hit.avatar, 1.0), Default::default()));

        assert_eq!(by_avatar.reason, HpReason::SubAvatar);
        assert_eq!(by_avatar.attacker_uid, Some(OWNER));
        assert_eq!(by_monster.reason, HpReason::SubMonster);
        assert_eq!(by_gear.reason, HpReason::SubGear);
    }

    #[test]
    fn hit_damage_is_queued_not_applied_inside_the_handler() {
        let mut hit = Hit::new();

        let (verdict, sent) = hit.route(hit.attack(hit.avatar, hit.monster, 40.0));

        assert_eq!(verdict, InvokeVerdict::Forward { about: Some(hit.monster) });
        assert_eq!(sent.damage, 40.0);
        assert_eq!(hit.hp(hit.monster), 500.0);
        assert_eq!(hit.pending(), 1);
    }

    #[test]
    fn pending_hits_apply_in_arrival_order_and_a_killing_hit_kills() {
        let mut hit = Hit::new();
        hit.route(hit.attack(hit.avatar, hit.monster, 200.0));
        hit.route(hit.attack(hit.avatar, hit.monster, 400.0));
        hit.route(hit.attack(hit.avatar, hit.monster, 50.0));

        apply_pending_hits(&mut hit.scene.world);

        assert_eq!(hit.hp(hit.monster), 0.0);
        assert_eq!(hit.pending(), 0);
        let damaged = hit.scene.events::<CreatureDamaged>();
        let amounts: Vec<f32> = damaged.iter().map(|event| event.amount).collect();
        assert_eq!(amounts, [200.0, 400.0]);
        let life = hit.scene.world.get::<Life>(hit.monster).unwrap();
        assert_eq!(life.state, LifeState::Dead);
        let reason = hit
            .scene
            .sent::<open_shen_proto::game::EntityFightPropChangeReasonNotify>();
        assert_eq!(reason[0].1.change_hp_reason.0, HpReason::SubAvatar.code());
    }

    #[test]
    fn a_guarded_or_prop_less_defender_is_hurt_without_damage() {
        for prop_less in [false, true] {
            let mut hit = Hit::new();
            let mut monster = hit.scene.world.entity_mut(hit.monster);
            if prop_less {
                monster.remove::<(FightProps, Life)>();
            } else {
                let mut guards = monster.get_mut::<HpGuards>().unwrap();
                guards.lock_hp.set(PileSlot::Base, true);
            }

            let (_, sent) = hit.route(hit.attack(hit.avatar, hit.monster, 40.0));
            apply_pending_hits(&mut hit.scene.world);

            assert_eq!(sent.damage, 0.0);
            if !prop_less {
                assert_eq!(hit.hp(hit.monster), 500.0);
            }
            let hurt = CreatureHurt {
                target: hit.monster,
                attacker_uid: Some(OWNER),
                element: ElementType::Fire,
            };
            assert_eq!(hit.scene.events::<CreatureHurt>(), [hurt], "{prop_less}");
        }
    }

    #[test]
    fn a_killing_hit_names_its_element_on_creature_died() {
        let mut hit = Hit::new();
        hit.route(hit.attack(hit.avatar, hit.monster, 600.0));

        apply_pending_hits(&mut hit.scene.world);

        let died = hit.scene.events::<CreatureDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].hit_element, Some(ElementType::Fire));
    }

    #[test]
    fn a_damaging_hit_is_hurt_after_its_damage_and_a_dead_defender_is_not() {
        let mut hit = Hit::new();
        hit.route(hit.attack(hit.avatar, hit.monster, 600.0));
        hit.route(hit.attack(hit.avatar, hit.monster, 50.0));

        apply_pending_hits(&mut hit.scene.world);
        hit.route(hit.attack(hit.avatar, hit.monster, 50.0));
        apply_pending_hits(&mut hit.scene.world);

        let hurt = hit.scene.events::<CreatureHurt>();
        assert_eq!(hurt.len(), 1);
        assert_eq!(hurt[0].target, hit.monster);
        assert_eq!(hit.hp(hit.monster), 0.0);
    }

    #[test]
    fn an_accepted_hit_on_an_avatar_emits_avatar_beaten_and_a_kill_by_monster() {
        let mut hit = Hit::new();
        hit.route(hit.attack(hit.monster, hit.avatar, 5000.0));

        apply_pending_hits(&mut hit.scene.world);

        let beaten = hit.scene.events::<AvatarBeaten>();
        assert_eq!(
            beaten,
            [AvatarBeaten {
                uid: OWNER,
                scene: hit.scene.scene,
                avatar: GUID,
                attacker: Some(hit.monster),
            }]
        );
        let life = hit.scene.world.get::<Life>(hit.avatar).unwrap();
        assert_eq!(life.die_type, PlayerDieType::KillByMonster);
        let kinds = hit.scene.kinds();
        assert!(kinds.contains(&MessageKind::LifeStateChangeNotify));
    }

    fn ability_hit(attack: &AttackResult) -> HitSource {
        HitSource {
            ability: Some(crate::element::reaction::tests::ability("SwordDamage")),
            local_id: attack
                .ability_identifier
                .as_ref()
                .map_or(0, |id| id.local_id),
            applier: None,
            amplify_reaction: ReactionType::default(),
        }
    }

    fn resolve_ability(_: &World, _: Entity, id: &AbilityIdentifier) -> HitSource {
        ability_hit(&AttackResult {
            ability_identifier: Some(id.clone()),
            ..AttackResult::default()
        })
    }

    #[test]
    fn an_accepted_hit_carries_its_amplify_reaction_even_from_an_anim_event() {
        let hit = Hit::new();
        let attack = AttackResult {
            anim_event_id: "Attack01".to_owned(),
            amplify_reaction_type: ReactionType::MELT.0,
            ..hit.attack(hit.avatar, hit.monster, 10.0)
        };

        let source = accepted(hit.validate(&attack, CombatLimits::default())).source;

        assert_eq!(source.amplify_reaction, ReactionType::MELT);
        assert_eq!(source.ability, None);
    }

    #[test]
    fn a_hit_s_site_names_its_attack_tag_and_an_anim_event_hit_no_ability() {
        let mut hit = Hit::new();
        hit.scene.world.insert_resource(DamageHooks {
            hit_source: Some(resolve_ability),
            ..DamageHooks::default()
        });
        let site = crate::element::reaction::tests::SITE.encode();
        let by_ability = AttackResult {
            ability_identifier: Some(AbilityIdentifier {
                local_id: site,
                ..AbilityIdentifier::default()
            }),
            ..hit.attack(hit.avatar, hit.monster, 10.0)
        };
        let by_anim = AttackResult {
            anim_event_id: "Attack01".to_owned(),
            ..by_ability.clone()
        };
        let elsewhere = HitSource { local_id: site + 1, ..ability_hit(&by_ability) };

        let named = accepted(hit.validate(&by_ability, CombatLimits::default())).source;
        let anim = accepted(hit.validate(&by_anim, CombatLimits::default())).source;

        assert_eq!(named.attack_tag(), Some("SwordDamage"));
        assert_eq!(anim, HitSource::default());
        assert_eq!(elsewhere.attack_tag(), None);
        assert_eq!(HitSource::default().attack_tag(), None);
    }

    #[test]
    fn a_hit_naming_a_killed_creature_s_modifier_is_applied_by_its_attacker() {
        let mut hit = Hit::new();
        hit.scene.world.insert_resource(DamageHooks {
            hit_source: Some(resolve_ability),
            ..DamageHooks::default()
        });
        let killed = hit.scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));
        let killed_id = hit.id(killed);
        let modifier_of = |owner: u32| AttackResult {
            ability_identifier: Some(AbilityIdentifier {
                modifier_owner_id: owner,
                instanced_modifier_id: 3,
                ..AbilityIdentifier::default()
            }),
            ..hit.attack(hit.avatar, hit.monster, 10.0)
        };
        let dead_owner = modifier_of(killed_id);
        let living = modifier_of(hit.id(hit.monster));
        let unowned = modifier_of(0);
        crate::life::kill::kill(&mut hit.scene.world, killed, HpReason::SubAvatar, None);
        hit.scene.world.despawn(killed);

        let applier = |attack: &AttackResult| {
            accepted(hit.validate(attack, CombatLimits::default()))
                .source
                .applier
        };

        let avatar = EntityId::from_raw(hit.id(hit.avatar));
        assert_eq!(applier(&dead_owner), Some(avatar));
        assert_eq!(applier(&living), None);
        assert_eq!(applier(&unowned), None);
    }

    #[test]
    fn a_hit_a_second_after_the_modifier_owner_died_has_no_applier() {
        let mut hit = Hit::new();
        hit.scene.world.insert_resource(DamageHooks {
            hit_source: Some(resolve_ability),
            ..DamageHooks::default()
        });
        let killed = hit.scene.monster(with_base(&[(FightProp::BaseHp, 500.0)]));
        let attack = AttackResult {
            ability_identifier: Some(AbilityIdentifier {
                modifier_owner_id: hit.id(killed),
                instanced_modifier_id: 3,
                ..AbilityIdentifier::default()
            }),
            ..hit.attack(hit.avatar, hit.monster, 10.0)
        };
        crate::life::kill::kill(&mut hit.scene.world, killed, HpReason::SubAvatar, None);
        hit.scene.world.despawn(killed);

        let mut clock = hit.scene.world.resource_mut::<WallClock>();
        let later = clock.now().saturating_add(Duration::from_millis(1001));
        clock.set(later);
        let verdict = hit.validate(&attack, CombatLimits::default());

        assert_eq!(accepted(verdict).source.applier, None);
    }

    /// The monster's killing hit on the avatar, by an ability, applied.
    fn killing_ability_hit() -> Hit {
        let mut hit = Hit::new();
        hit.scene.world.insert_resource(DamageHooks {
            hit_source: Some(resolve_ability),
            ..DamageHooks::default()
        });
        let attack = AttackResult {
            ability_identifier: Some(AbilityIdentifier::default()),
            ..hit.attack(hit.monster, hit.avatar, 5000.0)
        };
        hit.route(attack);
        apply_pending_hits(&mut hit.scene.world);

        hit
    }

    #[test]
    fn a_hit_s_ability_reaches_its_damage_and_the_avatar_s_death() {
        let mut damaging = killing_ability_hit();
        let mut killing = killing_ability_hit();

        let damaged = damaging.scene.events::<CreatureDamaged>();
        let died = killing.scene.events::<crate::life::kill::AvatarDied>();

        let name =
            |ability: &Option<Arc<ConfigAbility>>| ability.as_ref().map(|it| it.name.clone());
        let expected = Some("ElementAbility_Test".to_owned());
        assert_eq!(name(&damaged[0].ability), expected);
        assert_eq!(name(&died[0].ability), expected);
    }

    #[test]
    fn an_entry_of_another_argument_is_dropped() {
        let mut hit = Hit::new();
        let mut entry = CombatInvokeEntry::default();
        let ctx = hit.ctx();

        let verdict = on_being_hit(&mut hit.scene.world, &ctx, &mut entry);

        assert_eq!(verdict, InvokeVerdict::Drop);
        assert_eq!(entry.combat_data.argument(), CombatTypeArgument::NONE);
    }

    fn physical_site(_: &mut World, _: &AttackResult, _: Entity) -> Option<AttackConfig> {
        Some(AttackConfig { damage_percentage: 1.0, ..AttackConfig::default() })
    }

    fn no_site(_: &mut World, _: &AttackResult, _: Entity) -> Option<AttackConfig> {
        None
    }

    #[derive(Resource, Default)]
    struct SiteRuns(u32);

    fn counted_site(
        world: &mut World,
        attack: &AttackResult,
        attacker: Entity,
    ) -> Option<AttackConfig> {
        world.resource_mut::<SiteRuns>().0 += 1;

        physical_site(world, attack, attacker)
    }

    /// An avatar of 200 attack against a monster without defense, both level 90.
    fn recompute_hit(attack: AttackFn) -> Hit {
        let mut hit = Hit::new();
        let mut pack = ResourcePack::for_tests("7.2.0");
        let row = |name: &str, value: [&str; 3]| ConstValueRow {
            name: name.to_owned(),
            value: value.map(str::to_owned).to_vec(),
        };
        let rows = vec![
            row("CONST_VALUE_DEFENSE_RESIST_RATIO", ["5", "500", "99999999"]),
            row("CONST_VALUE_CRITICAL_LIMIT", ["0", "1", ""]),
        ];
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", rows).unwrap(),
            ..ItemTables::default()
        });
        pack.set_ability(AbilityTables::default());
        let world = &mut hit.scene.world;
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(DamageHooks { attack: Some(attack), ..DamageHooks::default() });
        let base = [(FightProp::BaseHp, 1000.0), (FightProp::BaseAttack, 200.0)];
        world
            .entity_mut(hit.avatar)
            .insert((with_base(&base), CreatureLevel(90)));
        world.entity_mut(hit.monster).insert(CreatureLevel(90));

        hit
    }

    fn recompute_on(hit: &mut Hit) {
        hit.scene
            .world
            .insert_resource(CombatLimits { recompute_damage: true, ..CombatLimits::default() });
    }

    fn physical_attack(hit: &Hit) -> AttackResult {
        AttackResult {
            element_type: ElementType::None.code(),
            ..hit.attack(hit.avatar, hit.monster, 10.0)
        }
    }

    fn queued_damage(hit: &Hit) -> Vec<f32> {
        let pending = &hit.scene.world.resource::<PendingHits>().0;
        pending.iter().map(|hit| hit.damage).collect()
    }

    #[test]
    fn recompute_off_applies_the_client_damage() {
        let mut hit = recompute_hit(physical_site);
        let attack = physical_attack(&hit);

        let (_, forwarded) = hit.route(attack);

        assert_eq!(forwarded.damage, 10.0);
        assert_eq!(queued_damage(&hit), [10.0]);
    }

    #[test]
    fn recompute_on_applies_the_server_damage() {
        let mut hit = recompute_hit(physical_site);
        recompute_on(&mut hit);
        let attack = physical_attack(&hit);

        let (verdict, forwarded) = hit.route(attack);

        assert_eq!(verdict, InvokeVerdict::Forward { about: Some(hit.monster) });
        assert_eq!(forwarded.damage, 200.0);
        assert!(!forwarded.is_crit);
        assert_eq!(queued_damage(&hit), [200.0]);
    }

    #[test]
    fn a_counted_absorb_runs_the_server_damage_but_applies_the_client_s() {
        let mut hit = recompute_hit(counted_site);
        hit.scene.world.init_resource::<SiteRuns>();
        let attack = physical_attack(&hit);

        hit.route(attack.clone());
        let uncounted = hit.scene.world.resource::<SiteRuns>().0;
        hit.scene.world.resource_mut::<DamageHooks>().counts_absorbs = Some(|_, _| true);
        let (_, forwarded) = hit.route(attack);

        assert_eq!(uncounted, 0);
        assert_eq!(hit.scene.world.resource::<SiteRuns>().0, 1);
        assert_eq!(forwarded.damage, 10.0);
        assert_eq!(queued_damage(&hit), [10.0, 10.0]);
    }

    #[test]
    fn a_weapon_defender_keeps_the_client_damage_under_recompute() {
        let mut hit = recompute_hit(physical_site);
        recompute_on(&mut hit);
        let monster = hit.monster;
        hit.scene
            .world
            .entity_mut(monster)
            .insert(EntityKind(EntityCategory::Weapon));
        let attack = physical_attack(&hit);

        let (_, forwarded) = hit.route(attack);

        assert_eq!(forwarded.damage, 10.0);
        assert_eq!(queued_damage(&hit), [10.0]);
    }

    #[test]
    fn an_unresolved_site_keeps_the_client_damage_under_recompute() {
        let mut hit = recompute_hit(no_site);
        recompute_on(&mut hit);
        let attack = physical_attack(&hit);

        let (_, forwarded) = hit.route(attack);

        assert_eq!(forwarded.damage, 10.0);
        assert_eq!(queued_damage(&hit), [10.0]);
    }
}
