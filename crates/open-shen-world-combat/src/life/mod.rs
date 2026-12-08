//! Life state with death and revive.

pub mod kill;
pub mod team;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{self, AvatarLifeStateChangeNotify, LifeStateChangeNotify};
use open_shen_types::{LifeState, PlayerDieType};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::players_in_scene;

use crate::buff::server_buff_list;
use crate::error::CombatError;
use crate::events::LifeStateChanged;
use crate::hp::{HpReason, context_move_seq, write_hp};
use crate::props::FightProps;
use crate::props::notify::avatar_owner;

/// `die_type` is how the creature last died.
///
/// `PlayerDieType::None` while it never has.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Life {
    pub state: LifeState,
    pub die_type: PlayerDieType,
}

impl Life {
    pub const ALIVE: Self = Self {
        state: LifeState::Alive,
        die_type: PlayerDieType::None,
    };
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DieInfo {
    pub killer: Option<Entity>,
    pub die_type: PlayerDieType,
    pub attack_tag: Option<String>,
    pub move_reliable_seq: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReviveHp {
    Ratio(f32),
    Flat(f32),
    /// No HP write, so a dead avatar comes back at 0.
    Kept,
}

/// Moves the creature to `to`, zeroing its HP on death.
///
/// The combat forwards of the same input already went out, so peers see the hit first.
pub fn set_life_state(
    world: &mut World,
    entity: Entity,
    to: LifeState,
    info: DieInfo,
) -> Result<(), CombatError> {
    change_life(world, entity, to, to, info, DeadHp::Zeroed)
}

/// Marks the creature dead with its HP left as it is.
pub(crate) fn set_dead_keeping_hp(
    world: &mut World,
    entity: Entity,
    info: DieInfo,
) -> Result<(), CombatError> {
    change_life(
        world,
        entity,
        LifeState::Dead,
        LifeState::Dead,
        info,
        DeadHp::Kept,
    )
}

/// HP first, then `Alive`.
///
/// The notify says `LIFE_REVIVE` while `Life` stores `Alive`.
pub fn revive(
    world: &mut World,
    entity: Entity,
    hp: ReviveHp,
    reason: HpReason,
) -> Result<(), CombatError> {
    revive_with(world, entity, hp, reason, DieInfo::default())
}

/// Revives with the reviver as the notify's killer and the move seq a life notify carries.
pub fn revive_by(
    world: &mut World,
    entity: Entity,
    hp: ReviveHp,
    reason: HpReason,
    reviver: Option<Entity>,
) -> Result<(), CombatError> {
    let info = DieInfo {
        killer: reviver,
        move_reliable_seq: context_move_seq(world, entity),
        ..DieInfo::default()
    };
    revive_with(world, entity, hp, reason, info)
}

fn revive_with(
    world: &mut World,
    entity: Entity,
    hp: ReviveHp,
    reason: HpReason,
    info: DieInfo,
) -> Result<(), CombatError> {
    let Some(life) = world.get::<Life>(entity).copied() else {
        return Err(CombatError::NotACreature(entity));
    };

    if life.state != LifeState::Dead {
        return Err(CombatError::NotDead(entity));
    }

    let Some(max_hp) = world.get::<FightProps>(entity).map(FightProps::max_hp) else {
        return Err(CombatError::NotACreature(entity));
    };

    let wanted = match hp {
        ReviveHp::Ratio(ratio) => Some(max_hp * ratio),
        ReviveHp::Flat(hp) => Some(hp),
        ReviveHp::Kept => None,
    };

    if let Some(wanted) = wanted {
        write_hp(
            world,
            entity,
            wanted.max(1.0).min(max_hp),
            Some(reason),
            None,
            false,
        );
    }

    change_life(
        world,
        entity,
        LifeState::Alive,
        LifeState::Revive,
        info,
        DeadHp::Kept,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeadHp {
    Zeroed,
    Kept,
}

fn change_life(
    world: &mut World,
    entity: Entity,
    to: LifeState,
    shown: LifeState,
    info: DieInfo,
    dead_hp: DeadHp,
) -> Result<(), CombatError> {
    let Some(life) = world.get::<Life>(entity).copied() else {
        return Err(CombatError::NotACreature(entity));
    };

    if life.state == to {
        return Err(CombatError::SameLifeState(entity, to));
    }

    let die_type = match to {
        LifeState::Dead => info.die_type,
        _ => PlayerDieType::None,
    };
    world
        .entity_mut(entity)
        .insert(Life { state: to, die_type });

    let hp_left = world.get::<FightProps>(entity).map(FightProps::cur_hp);
    if to == LifeState::Dead && dead_hp == DeadHp::Zeroed && hp_left.is_some_and(|hp| hp > 0.0) {
        write_hp(world, entity, 0.0, None, None, false);
    }

    notify(world, entity, shown, &info);
    emit(
        world,
        LifeStateChanged {
            entity,
            from: life.state,
            to,
            killer: info.killer.filter(|_| to == LifeState::Dead),
        },
    );

    Ok(())
}

fn notify(world: &mut World, entity: Entity, shown: LifeState, info: &DieInfo) {
    let source_entity_id = info
        .killer
        .and_then(|killer| world.get::<InScene>(killer))
        .map_or(0, |in_scene| in_scene.id.raw());
    let die_type = game::PlayerDieType(info.die_type.code() as i32);
    let attack_tag = info.attack_tag.clone().unwrap_or_default();
    let server_buff_list = server_buff_list(world, entity);

    notify_viewers(world, entity, |entity_id| LifeStateChangeNotify {
        attack_tag: attack_tag.clone(),
        life_state: shown.code(),
        source_entity_id,
        move_reliable_seq: info.move_reliable_seq,
        die_type,
        entity_id,
        server_buff_list: server_buff_list.clone(),
        ..LifeStateChangeNotify::default()
    });

    let Some((guid, uid)) = avatar_owner(world, entity) else {
        return;
    };

    let notify = AvatarLifeStateChangeNotify {
        attack_tag,
        life_state: shown.code(),
        source_entity_id,
        move_reliable_seq: info.move_reliable_seq,
        die_type,
        avatar_guid: guid,
        server_buff_list,
        ..AvatarLifeStateChangeNotify::default()
    };

    let to = match avatar_scene(world, entity) {
        Some(scene) => Recipient::Players(players_in_scene(world, scene)),
        None => Recipient::Player(uid),
    };

    send(world, to, notify);
}

/// Sends the notify to whoever sees the creature, once it is in a scene.
fn notify_viewers(
    world: &mut World,
    entity: Entity,
    build: impl FnOnce(u32) -> LifeStateChangeNotify,
) {
    let Some(in_scene) = world.get::<InScene>(entity).copied() else {
        return;
    };

    let viewers = viewers_of(world, entity);
    if viewers.is_empty() {
        return;
    }

    send(world, Recipient::Players(viewers), build(in_scene.id.raw()));
}

/// The avatar's scene, or its player's while it is off the field.
fn avatar_scene(world: &World, avatar: Entity) -> Option<Entity> {
    if let Some(in_scene) = world.get::<InScene>(avatar) {
        return Some(in_scene.scene);
    }
    let (player, _) = owner_of(world, avatar)?;

    world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
}

pub(crate) fn is_alive(world: &World, entity: Entity) -> bool {
    world
        .get::<Life>(entity)
        .is_some_and(|life| life.state == LifeState::Alive)
}

/// `InfoHooks::dead`.
///
/// An avatar not yet given `Life` still moves.
pub(crate) fn is_dead(world: &World, entity: Entity) -> bool {
    world
        .get::<Life>(entity)
        .is_some_and(|life| life.state != LifeState::Alive)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use open_shen_types::FightProp;
    use open_shen_world_scene::entity::Motion;

    use super::*;
    use crate::hp::{HpChange, HpOutcome, change_hp};
    use crate::props::testing::with_base;
    use crate::testing::{GUEST, GUID, OWNER, Scene};

    fn cur_hp(world: &World, entity: Entity) -> f32 {
        world
            .get::<FightProps>(entity)
            .map_or(0.0, FightProps::cur_hp)
    }

    fn dead(scene: &mut Scene, entity: Entity) {
        let info = DieInfo {
            die_type: PlayerDieType::Fall,
            ..DieInfo::default()
        };
        set_life_state(&mut scene.world, entity, LifeState::Dead, info).unwrap();
        scene.clear();
    }

    #[test]
    fn setting_the_same_life_state_fails_and_sends_nothing() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        scene.show(avatar);

        let result = set_life_state(
            &mut scene.world,
            avatar,
            LifeState::Alive,
            DieInfo::default(),
        );

        assert!(matches!(
            result,
            Err(CombatError::SameLifeState(_, LifeState::Alive))
        ));
        assert!(scene.kinds().is_empty());
        assert!(scene.events::<LifeStateChanged>().is_empty());
    }

    #[test]
    fn death_zeroes_hp_then_notifies_viewers_and_every_scene_player() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let killer = scene.monster(with_base(&[(FightProp::BaseHp, 50.0)]));
        scene.show(avatar);
        scene.guest();
        let info = DieInfo {
            killer: Some(killer),
            die_type: PlayerDieType::KillByMonster,
            attack_tag: Some("Attack01".to_owned()),
            move_reliable_seq: 9,
        };

        set_life_state(&mut scene.world, avatar, LifeState::Dead, info).unwrap();

        assert_eq!(cur_hp(&scene.world, avatar), 0.0);
        let life = scene.world.get::<Life>(avatar).copied().unwrap();
        assert_eq!(life.die_type, PlayerDieType::KillByMonster);
        let kinds = scene.kinds();
        let at = |kind| kinds.iter().position(|sent| *sent == kind).unwrap();
        assert!(
            at(MessageKind::AvatarFightPropUpdateNotify) < at(MessageKind::LifeStateChangeNotify)
        );
        assert!(
            at(MessageKind::LifeStateChangeNotify) < at(MessageKind::AvatarLifeStateChangeNotify)
        );
        let killer_id = scene.entity_id(killer);
        let [(to, died)] = scene.sent::<LifeStateChangeNotify>().try_into().unwrap();
        assert_eq!(to, Recipient::Players(vec![OWNER]));
        assert_eq!(died.life_state, LifeState::Dead.code());
        assert_eq!(died.source_entity_id, killer_id);
        assert_eq!(died.attack_tag, "Attack01");
        assert_eq!(died.move_reliable_seq, 9);
        assert_eq!(died.die_type, game::PlayerDieType::KILL_BY_MONSTER);
        let [(to, own)] = scene
            .sent::<AvatarLifeStateChangeNotify>()
            .try_into()
            .unwrap();
        assert_eq!(
            (to, own.avatar_guid),
            (Recipient::Players(vec![OWNER, GUEST]), GUID.0)
        );
        let changed = scene.events::<LifeStateChanged>();
        assert_eq!(
            changed,
            [LifeStateChanged {
                entity: avatar,
                from: LifeState::Alive,
                to: LifeState::Dead,
                killer: Some(killer),
            }]
        );
    }

    #[test]
    fn revive_sets_hp_before_the_state_and_notifies_revive() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        scene.show(avatar);
        dead(&mut scene, avatar);

        revive(
            &mut scene.world,
            avatar,
            ReviveHp::Ratio(0.3),
            HpReason::AddRevive,
        )
        .unwrap();

        assert_eq!(cur_hp(&scene.world, avatar), 300.0);
        assert_eq!(scene.world.get::<Life>(avatar), Some(&Life::ALIVE));
        let kinds = scene.kinds();
        let at = |kind| kinds.iter().position(|sent| *sent == kind).unwrap();
        assert!(
            at(MessageKind::EntityFightPropUpdateNotify) < at(MessageKind::LifeStateChangeNotify)
        );
        let [(_, revived)] = scene.sent::<LifeStateChangeNotify>().try_into().unwrap();
        assert_eq!(revived.life_state, LifeState::Revive.code());
        assert_eq!(
            (revived.source_entity_id, revived.move_reliable_seq),
            (0, 0)
        );
    }

    #[test]
    fn an_ability_revive_names_the_reviver_and_sends_the_last_move_seq_plus_fifty() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        let reviver = scene.monster(with_base(&[(FightProp::BaseHp, 50.0)]));
        scene.show(avatar);
        let moved = Motion { last_reliable_seq: 7, ..Motion::default() };
        scene.world.entity_mut(avatar).insert(moved);
        dead(&mut scene, avatar);
        scene.events::<LifeStateChanged>();

        let hp = ReviveHp::Flat(500.0);
        revive_by(
            &mut scene.world,
            avatar,
            hp,
            HpReason::AddRevive,
            Some(reviver),
        )
        .unwrap();

        let reviver_id = scene.entity_id(reviver);
        let [(_, revived)] = scene.sent::<LifeStateChangeNotify>().try_into().unwrap();
        assert_eq!(
            (revived.source_entity_id, revived.move_reliable_seq),
            (reviver_id, 57)
        );
        let [(_, own)] = scene
            .sent::<AvatarLifeStateChangeNotify>()
            .try_into()
            .unwrap();
        assert_eq!(
            (own.source_entity_id, own.move_reliable_seq),
            (reviver_id, 57)
        );
        let [changed] = scene.events::<LifeStateChanged>().try_into().unwrap();
        assert_eq!((changed.to, changed.killer), (LifeState::Alive, None));
    }

    #[test]
    fn a_revive_takes_at_least_one_hp() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        dead(&mut scene, avatar);

        revive(
            &mut scene.world,
            avatar,
            ReviveHp::Flat(0.0),
            HpReason::AddRevive,
        )
        .unwrap();

        assert_eq!(cur_hp(&scene.world, avatar), 1.0);
    }

    #[test]
    fn a_kept_revive_leaves_the_dead_hp_and_sends_no_hp_notify() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        scene.show(avatar);
        dead(&mut scene, avatar);

        revive(
            &mut scene.world,
            avatar,
            ReviveHp::Kept,
            HpReason::AddRevive,
        )
        .unwrap();

        assert_eq!(cur_hp(&scene.world, avatar), 0.0);
        assert_eq!(scene.world.get::<Life>(avatar), Some(&Life::ALIVE));
        let kinds = scene.kinds();
        assert!(!kinds.contains(&MessageKind::EntityFightPropUpdateNotify));
        assert!(!kinds.contains(&MessageKind::AvatarFightPropUpdateNotify));
        assert!(!kinds.contains(&MessageKind::EntityFightPropChangeReasonNotify));
        assert!(kinds.contains(&MessageKind::AvatarLifeStateChangeNotify));
    }

    #[test]
    fn damage_kills_an_avatar_a_kept_revive_left_at_zero() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        scene.show(avatar);
        dead(&mut scene, avatar);
        revive(
            &mut scene.world,
            avatar,
            ReviveHp::Kept,
            HpReason::AddRevive,
        )
        .unwrap();

        let outcome = change_hp(
            &mut scene.world,
            avatar,
            HpChange::new(-10.0, HpReason::SubMonster),
        );

        assert_eq!(outcome, HpOutcome::Killed { real_delta: 0.0 });
        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Dead);
    }

    #[test]
    fn revive_of_a_living_creature_fails() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));

        let result = revive(
            &mut scene.world,
            avatar,
            ReviveHp::Ratio(1.0),
            HpReason::AddRevive,
        );

        assert!(matches!(result, Err(CombatError::NotDead(_))));
        assert!(scene.kinds().is_empty());
    }
}
