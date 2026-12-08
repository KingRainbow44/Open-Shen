//! Team death and revives: on entry, pending on death, at the die animation end.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarFightPropUpdateNotify, AvatarLifeStateChangeNotify, EntityFightPropUpdateNotify, Retcode,
};
use open_shen_resources::ConstValues;
use open_shen_types::{FightProp, LifeState, Uid};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::{TeamDeath, is_no_hurt_die};
use open_shen_world_scene::events::SceneInitFinished;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::{CurrentAvatar, current_avatar, on_field};
use tracing::debug;

use crate::buff::server_buff_list;
use crate::error::CombatError;
use crate::hp::HpReason;
use crate::hp::healed::notify_being_healed;
use crate::life::kill::LastDeath;
use crate::life::{Life, ReviveHp, is_alive, revive_by};
use crate::props::FightProps;
use crate::props::formula::normalise_hp;
use crate::props::notify::avatar_owner;
use crate::vitals::stamina::{StaminaReason, StaminaRecovery, change_stamina};

const NO_HURT_DIE_SUB_HP: &str = "CONST_VALUE_NO_HURT_DIE_SUB_HP_PERCENT";
const HURT_REVIVE_HP: &str = "CONST_VALUE_HURT_REVIVE_HP_PERCENT";

/// HP above this counts as alive after the entry cut.
const HP_LEFT: f32 = 0.01;

/// Percent of max HP: lost on an entry after a no-hurt death, and given back after a hurt one.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ReviveRules {
    pub no_hurt_sub_hp_percent: f32,
    pub hurt_revive_hp_percent: f32,
}

impl Default for ReviveRules {
    fn default() -> Self {
        Self {
            no_hurt_sub_hp_percent: 10.0,
            hurt_revive_hp_percent: 35.0,
        }
    }
}

impl ReviveRules {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let percent = |name| consts.u32(name).map(|percent| percent as f32);
        Some(Self {
            no_hurt_sub_hp_percent: percent(NO_HURT_DIE_SUB_HP)?,
            hurt_revive_hp_percent: percent(HURT_REVIVE_HP)?,
        })
    }
}

/// On the player: the last entry found every field avatar dead and revived them all.
#[derive(Component, Clone, Copy, Debug)]
pub struct AllDiedEntry;

/// On the player: the avatars to tell once the scene init burst is out.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntryRefresh(Vec<Entity>);

/// On a dead avatar: an ability's `ReviveAvatar` revives it in place when its death ends.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ReviveAfterDie {
    pub hp: f32,
    pub source: Option<Entity>,
}

/// The seam fills `set_current` with player-core's `replace_current`, which this crate can't call.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct ReviveHooks {
    pub set_current: Option<fn(&mut World, Entity, Entity)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterDie {
    RevivedInPlace,
    /// The first living field avatar in slot order, for the dead current one.
    OthersAlive(Entity),
    AllDead,
}

/// The die type of the last avatar death, and whether the entry cut leaves an avatar alive.
pub fn team_death(world: &World, player: Entity) -> TeamDeath {
    let die_type = world
        .get::<LastDeath>(player)
        .map(|last| last.die_type)
        .unwrap_or_default();
    let cut = world.resource::<ReviveRules>().no_hurt_sub_hp_percent;
    let revivable_after_all_dead = on_field(world, player).into_iter().any(|avatar| {
        world
            .get::<FightProps>(avatar)
            .is_some_and(|props| props.cur_hp() - props.max_hp() * cut / 100.0 > HP_LEFT)
    });

    TeamDeath { die_type, revivable_after_all_dead }
}

/// Revives the team on entry after a dead current avatar, and has the seam swap the current.
///
/// HP changes are silent for the burst, stamina is notified.
pub(crate) fn revive_on_entry(world: &mut World, player: Entity) {
    let current = current_avatar(world, player);
    if current.is_none_or(|current| is_alive(world, current)) {
        return;
    }

    let appear = revive_entry_team(world, player);
    top_up_stamina(world, player);

    let hook = world
        .get_resource::<ReviveHooks>()
        .and_then(|hooks| hooks.set_current);
    if let (Some(set_current), Some(appear)) = (hook, appear) {
        set_current(world, player, appear);
    }
}

/// Tops stamina up to the hurt revive percent of max, temporary stamina counted.
fn top_up_stamina(world: &mut World, player: Entity) {
    let Some(stamina) = world.get::<Stamina>(player) else {
        return;
    };
    let cur = stamina.cur_persist.0 + stamina.cur_temporary.0;
    let max = world
        .get::<StaminaRecovery>(player)
        .map_or(0, |recovery| recovery.limit.0);
    let percent = world.resource::<ReviveRules>().hurt_revive_hp_percent;

    let floor = (max as f32 * percent / 100.0) as u32;
    if floor > cur {
        change_stamina(world, player, (floor - cur) as i32, StaminaReason::Revive);
    }
}

/// The avatar to field instead of a dead current one, after any revive the entry does.
fn revive_entry_team(world: &mut World, player: Entity) -> Option<Entity> {
    let current = current_avatar(world, player)?;
    if is_alive(world, current) {
        return None;
    }

    let avatars = on_field(world, player);
    if let Some(first) = first_alive(world, &avatars) {
        return Some(first);
    }

    let rules = *world.resource::<ReviveRules>();
    cut_hp_on_entry(world, &avatars, rules);
    world
        .entity_mut(player)
        .insert(EntryRefresh(avatars.clone()));
    if is_alive(world, current) {
        return None;
    }

    // The last avatar the cut left alive, where a plain entry takes the first.
    if let Some(last) = avatars
        .iter()
        .rev()
        .find(|avatar| is_alive(world, **avatar))
    {
        return Some(*last);
    }

    revive_all_hurt(world, &avatars, rules);

    // Every avatar is pushed again after the cut pass, so each is told twice.
    let refresh = EntryRefresh(avatars.repeat(2));
    world.entity_mut(player).insert((refresh, AllDiedEntry));

    None
}

/// Takes the no-hurt cut off each avatar's HP, reviving those it leaves above `HP_LEFT`.
fn cut_hp_on_entry(world: &mut World, avatars: &[Entity], rules: ReviveRules) {
    for avatar in avatars {
        let left = set_hp_silently(world, *avatar, |cur, max| {
            cur - max * rules.no_hurt_sub_hp_percent / 100.0
        });
        if left > HP_LEFT {
            world.entity_mut(*avatar).insert(Life::ALIVE);
        }
    }
}

/// Revives every avatar at the hurt revive percent of its max HP.
fn revive_all_hurt(world: &mut World, avatars: &[Entity], rules: ReviveRules) {
    for avatar in avatars {
        set_hp_silently(world, *avatar, |_, max| {
            max * rules.hurt_revive_hp_percent / 100.0
        });
        world.entity_mut(*avatar).insert(Life::ALIVE);
    }
}

fn first_alive(world: &World, avatars: &[Entity]) -> Option<Entity> {
    avatars
        .iter()
        .copied()
        .find(|avatar| is_alive(world, *avatar))
}

/// Sets HP from the current and max without a notify, returning the new HP.
fn set_hp_silently(world: &mut World, avatar: Entity, hp: impl Fn(f32, f32) -> f32) -> f32 {
    let Some(mut props) = world.get_mut::<FightProps>(avatar) else {
        return 0.0;
    };
    let max = props.max_hp();
    let new = normalise_hp(hp(props.cur_hp(), max).clamp(0.0, max));
    props.set_cur(FightProp::CurHp, new);

    new
}

/// Tells the owner each entry avatar's HP, then its life state.
pub(crate) fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let Some(EntryRefresh(avatars)) = world.entity_mut(player).take::<EntryRefresh>() else {
        return;
    };

    for avatar in avatars {
        tell_refreshed(world, avatar);
    }
}

/// Tells the owner an avatar's HP and its bare life state.
fn tell_refreshed(world: &mut World, avatar: Entity) {
    let Some((guid, uid)) = avatar_owner(world, avatar) else {
        return;
    };

    let (Some(hp), Some(life)) = (
        world.get::<FightProps>(avatar).map(FightProps::cur_hp),
        world.get::<Life>(avatar).copied(),
    ) else {
        return;
    };

    tell_hp(world, avatar, (guid, uid), hp);

    let notify = AvatarLifeStateChangeNotify {
        life_state: life.state.code(),
        avatar_guid: guid,
        server_buff_list: server_buff_list(world, avatar),
        ..AvatarLifeStateChangeNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Tells the HP to the owner, then to the other viewers of a current avatar on scene.
fn tell_hp(world: &mut World, avatar: Entity, (guid, uid): (u64, Uid), hp: f32) {
    let fight_prop_map = BTreeMap::from([(FightProp::CurHp.code(), hp)]);
    let on_scene = world
        .get::<InScene>(avatar)
        .filter(|_| world.get::<CurrentAvatar>(avatar).is_some());
    match on_scene {
        Some(in_scene) => {
            let notify = EntityFightPropUpdateNotify {
                fight_prop_map,
                entity_id: in_scene.id.raw(),
                ..EntityFightPropUpdateNotify::default()
            };
            send(world, Recipient::Player(uid), notify.clone());

            let mut others = viewers_of(world, avatar);
            others.retain(|viewer| *viewer != uid);
            if !others.is_empty() {
                send(world, Recipient::Players(others), notify);
            }
        }
        None => {
            let notify = AvatarFightPropUpdateNotify {
                fight_prop_map,
                avatar_guid: guid,
                ..AvatarFightPropUpdateNotify::default()
            };
            send(world, Recipient::Player(uid), notify);
        }
    }
}

/// Whether the entry found every field avatar dead.
///
/// The flag is cleared.
pub fn take_all_died_entry(world: &mut World, player: Entity) -> bool {
    world.entity_mut(player).take::<AllDiedEntry>().is_some()
}

/// Marks a dead avatar to revive in place when its death ends.
///
/// Nothing is marked after a no-hurt death.
pub fn mark_revive_after_die(
    world: &mut World,
    avatar: Entity,
    hp: f32,
    source: Option<Entity>,
) -> Result<(), CombatError> {
    let life = world
        .get::<Life>(avatar)
        .ok_or(CombatError::NotACreature(avatar))?;
    if life.state != LifeState::Dead {
        return Err(CombatError::NotDead(avatar));
    }

    let die_type = owner_of(world, avatar)
        .and_then(|(player, _)| world.get::<LastDeath>(player))
        .map(|last| last.die_type)
        .unwrap_or_default();
    if !is_no_hurt_die(die_type) {
        world
            .entity_mut(avatar)
            .insert(ReviveAfterDie { hp, source });
    }

    Ok(())
}

/// Revives a marked avatar in place, else names the next avatar to field or that all are dead.
///
/// Switching and the team revive are the caller's.
pub fn after_die_animation(world: &mut World, player: Entity) -> Result<AfterDie, Retcode> {
    let current = current_avatar(world, player).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    if world.get::<InScene>(current).is_none() {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }

    if is_alive(world, current) {
        debug!("{player}'s die animation ended with {current} alive");
        return Err(Retcode::FAIL);
    }

    let die_type = team_death(world, player).die_type;
    let pending = world.get::<ReviveAfterDie>(current).copied();
    if let Some(pending) = pending.filter(|_| !is_no_hurt_die(die_type)) {
        world.entity_mut(current).remove::<ReviveAfterDie>();
        let before = cur_hp(world, current);
        let hp = ReviveHp::Flat(pending.hp);
        match revive_by(world, current, hp, HpReason::AddRevive, pending.source) {
            Ok(()) => {
                let real = cur_hp(world, current) - before;
                notify_being_healed(world, pending.source, current, pending.hp, real, "");
            }
            Err(error) => debug!("{current} was marked to revive and could not: {error}"),
        }

        return Ok(AfterDie::RevivedInPlace);
    }

    match first_alive(world, &on_field(world, player)) {
        Some(next) => Ok(AfterDie::OthersAlive(next)),
        None => Ok(AfterDie::AllDead),
    }
}

fn cur_hp(world: &World, avatar: Entity) -> f32 {
    world
        .get::<FightProps>(avatar)
        .map_or(0.0, FightProps::cur_hp)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{CombatInvocationsNotify, LifeStateChangeNotify};
    use open_shen_resources::ConstValueRow;
    use open_shen_types::{Guid, PlayerDieType, SceneId};

    use super::*;
    use crate::life::kill::kill;
    use crate::props::testing::with_base;
    use crate::testing::{GUEST, GUID, OWNER, Scene};

    fn team(scene: &mut Scene) -> (Entity, Entity) {
        let base = || with_base(&[(FightProp::BaseHp, 1000.0)]);
        let first = scene.avatar(base());
        let second = scene.avatar_with(Guid::new(OWNER, 8), base());
        scene.field(first, 0);
        scene.field(second, 1);

        (first, second)
    }

    fn three(scene: &mut Scene) -> (Entity, Entity, Entity) {
        let (first, second) = team(scene);
        let base = with_base(&[(FightProp::BaseHp, 1000.0)]);
        let third = scene.avatar_with(Guid::new(OWNER, 9), base);
        scene.field(third, 2);

        (first, second, third)
    }

    fn make_current(scene: &mut Scene, from: Entity, to: Entity) {
        scene.world.entity_mut(from).remove::<CurrentAvatar>();
        scene.world.entity_mut(to).insert(CurrentAvatar);
    }

    fn hp(scene: &Scene, avatar: Entity) -> f32 {
        scene.world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    fn state(scene: &Scene, avatar: Entity) -> LifeState {
        scene.world.get::<Life>(avatar).unwrap().state
    }

    fn die(scene: &mut Scene, avatar: Entity, reason: HpReason) {
        kill(&mut scene.world, avatar, reason, None);
    }

    /// Dead with HP untouched, as a drowning leaves the team.
    fn drown(scene: &mut Scene, avatars: &[Entity], hp: f32) {
        for avatar in avatars {
            let mut props = scene.world.get_mut::<FightProps>(*avatar).unwrap();
            props.set_cur(FightProp::CurHp, hp);
            scene.world.entity_mut(*avatar).insert(Life {
                state: LifeState::Dead,
                die_type: PlayerDieType::Drawn,
            });
        }
        let last = LastDeath { die_type: PlayerDieType::Drawn, murderer: None };
        scene.world.entity_mut(scene.player).insert(last);
    }

    #[test]
    fn the_revive_rules_read_the_const_table() {
        let row = |name: &str, value: &str| ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        };
        let rows = vec![row(NO_HURT_DIE_SUB_HP, "10"), row(HURT_REVIVE_HP, "35")];
        let consts = ConstValues::from_rows("consts", rows).unwrap();

        assert_eq!(
            ReviveRules::from_consts(&consts),
            Some(ReviveRules::default())
        );
    }

    #[test]
    fn team_death_carries_the_last_avatar_die_type() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);

        die(&mut scene, first, HpReason::SubMonster);
        die(&mut scene, second, HpReason::SubFall);

        let death = team_death(&scene.world, scene.player);
        assert_eq!(death.die_type, PlayerDieType::Fall);
        assert!(!death.revivable_after_all_dead);
    }

    #[test]
    fn a_team_with_an_avatar_above_the_no_hurt_cut_is_revivable() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        drown(&mut scene, &[first], 0.0);
        drown(&mut scene, &[second], 100.02);

        let death = team_death(&scene.world, scene.player);

        assert_eq!(death.die_type, PlayerDieType::Drawn);
        assert!(death.revivable_after_all_dead);
    }

    #[test]
    fn a_team_at_or_below_the_no_hurt_cut_is_not_revivable() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        drown(&mut scene, &[first, second], 100.0);

        assert!(!team_death(&scene.world, scene.player).revivable_after_all_dead);
    }

    #[test]
    fn an_entry_with_a_living_avatar_changes_nothing() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        die(&mut scene, first, HpReason::SubFall);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);

        assert_eq!(state(&scene, first), LifeState::Dead);
        assert_eq!(state(&scene, second), LifeState::Alive);
        assert!(!take_all_died_entry(&mut scene.world, scene.player));
    }

    #[test]
    fn an_entry_with_no_field_avatars_marks_no_all_died_entry() {
        let mut scene = Scene::new();
        revive_on_entry(&mut scene.world, scene.player);

        assert!(!take_all_died_entry(&mut scene.world, scene.player));
    }

    #[test]
    fn an_entry_after_a_no_hurt_death_takes_the_cut_and_revives_those_left_with_hp() {
        let mut scene = Scene::new();
        let (current, other) = team(&mut scene);
        drown(&mut scene, &[current], 600.0);
        drown(&mut scene, &[other], 50.0);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);

        assert_eq!(
            (hp(&scene, current), state(&scene, current)),
            (500.0, LifeState::Alive)
        );
        assert_eq!(
            (hp(&scene, other), state(&scene, other)),
            (0.0, LifeState::Dead)
        );
        assert!(!take_all_died_entry(&mut scene.world, scene.player));
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn an_entry_with_every_avatar_dead_revives_all_at_the_hurt_percent() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        die(&mut scene, first, HpReason::SubFall);
        die(&mut scene, second, HpReason::SubFall);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);

        for avatar in [first, second] {
            assert_eq!(
                (hp(&scene, avatar), state(&scene, avatar)),
                (350.0, LifeState::Alive)
            );
        }
        assert!(scene.kinds().is_empty());
        assert!(take_all_died_entry(&mut scene.world, scene.player));
        assert!(!take_all_died_entry(&mut scene.world, scene.player));
    }

    #[test]
    fn a_revive_after_die_is_marked_only_on_a_dead_avatar_and_not_after_a_no_hurt_death() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        let source = Some(second);

        let alive = mark_revive_after_die(&mut scene.world, first, 300.0, source);
        assert!(matches!(alive, Err(CombatError::NotDead(_))));

        die(&mut scene, first, HpReason::SubMonster);
        mark_revive_after_die(&mut scene.world, first, 300.0, source).unwrap();
        let marked = scene.world.get::<ReviveAfterDie>(first).copied();
        assert_eq!(marked, Some(ReviveAfterDie { hp: 300.0, source }));

        scene.world.entity_mut(first).remove::<ReviveAfterDie>();
        drown(&mut scene, &[first], 0.0);
        mark_revive_after_die(&mut scene.world, first, 300.0, source).unwrap();
        assert!(scene.world.get::<ReviveAfterDie>(first).is_none());
    }

    #[test]
    fn the_die_animation_end_revives_a_marked_avatar_in_place() {
        let mut scene = Scene::new();
        let (first, _) = team(&mut scene);
        die(&mut scene, first, HpReason::SubMonster);
        mark_revive_after_die(&mut scene.world, first, 300.0, None).unwrap();

        let after = after_die_animation(&mut scene.world, scene.player);

        assert_eq!(after, Ok(AfterDie::RevivedInPlace));
        assert_eq!(
            (hp(&scene, first), state(&scene, first)),
            (300.0, LifeState::Alive)
        );
        assert!(scene.world.get::<ReviveAfterDie>(first).is_none());
    }

    #[test]
    fn the_die_animation_end_sends_the_revive_its_heal_entry() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        scene.show(first);
        die(&mut scene, first, HpReason::SubMonster);
        mark_revive_after_die(&mut scene.world, first, 1500.0, Some(second)).unwrap();
        scene.clear();

        after_die_animation(&mut scene.world, scene.player).unwrap();

        let sent = scene.sent::<CombatInvocationsNotify>();
        let [(Recipient::Players(receivers), notify)] = sent.as_slice() else {
            panic!("one notify to the viewers, got {sent:?}");
        };
        assert_eq!(receivers, &[OWNER]);
        let CombatData::BeingHealedNtf(healed) = &notify.invoke_list[0].combat_data else {
            panic!("not a being healed entry: {notify:?}");
        };
        assert_eq!(
            (healed.source_id, healed.target_id),
            (scene.entity_id(second), scene.entity_id(first))
        );
        assert_eq!(
            (healed.heal_amount, healed.real_heal_amount),
            (1500.0, 1000.0)
        );
    }

    #[test]
    fn the_die_animation_end_revive_names_its_source_in_the_life_notify() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        scene.show(first);
        die(&mut scene, first, HpReason::SubMonster);
        mark_revive_after_die(&mut scene.world, first, 300.0, Some(second)).unwrap();
        scene.clear();

        after_die_animation(&mut scene.world, scene.player).unwrap();

        let [(_, revived)] = scene.sent::<LifeStateChangeNotify>().try_into().unwrap();
        assert_eq!(
            (revived.source_entity_id, revived.move_reliable_seq),
            (scene.entity_id(second), 50)
        );
    }

    #[test]
    fn the_die_animation_end_tells_others_alive_from_all_dead() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);

        assert_eq!(
            after_die_animation(&mut scene.world, scene.player),
            Err(Retcode::FAIL)
        );

        die(&mut scene, first, HpReason::SubFall);
        assert_eq!(
            after_die_animation(&mut scene.world, scene.player),
            Ok(AfterDie::OthersAlive(second))
        );

        die(&mut scene, second, HpReason::SubFall);
        assert_eq!(
            after_die_animation(&mut scene.world, scene.player),
            Ok(AfterDie::AllDead)
        );
    }

    #[test]
    fn the_die_animation_end_picks_the_first_living_avatar_in_slot_order() {
        let mut scene = Scene::new();
        let (first, second, third) = three(&mut scene);
        die(&mut scene, second, HpReason::SubFall);
        die(&mut scene, first, HpReason::SubFall);

        let after = after_die_animation(&mut scene.world, scene.player);

        assert_eq!(after, Ok(AfterDie::OthersAlive(third)));

        let mut scene = Scene::new();
        let (first, second, _) = three(&mut scene);
        make_current(&mut scene, first, second);
        die(&mut scene, second, HpReason::SubFall);

        let after = after_die_animation(&mut scene.world, scene.player);

        assert_eq!(after, Ok(AfterDie::OthersAlive(first)));
    }

    #[test]
    fn an_entry_with_a_dead_current_avatar_fields_the_first_living_one() {
        let mut scene = Scene::new();
        let (first, second, third) = three(&mut scene);
        die(&mut scene, first, HpReason::SubFall);
        scene.clear();

        let appear = revive_entry_team(&mut scene.world, scene.player);

        assert_eq!(appear, Some(second));
        for (avatar, life) in [
            (first, LifeState::Dead),
            (second, LifeState::Alive),
            (third, LifeState::Alive),
        ] {
            assert_eq!(state(&scene, avatar), life);
        }
        assert!(!take_all_died_entry(&mut scene.world, scene.player));

        let mut scene = Scene::new();
        let (first, second, _) = three(&mut scene);
        make_current(&mut scene, first, second);
        die(&mut scene, second, HpReason::SubFall);

        assert_eq!(
            revive_entry_team(&mut scene.world, scene.player),
            Some(first)
        );
    }

    #[test]
    fn an_entry_after_the_no_hurt_cut_fields_the_last_avatar_left_alive() {
        let mut scene = Scene::new();
        let (first, second, third) = three(&mut scene);
        drown(&mut scene, &[first], 50.0);
        drown(&mut scene, &[second, third], 600.0);
        scene.clear();

        let appear = revive_entry_team(&mut scene.world, scene.player);

        assert_eq!(appear, Some(third));
        assert_eq!(state(&scene, first), LifeState::Dead);
        assert_eq!(state(&scene, second), LifeState::Alive);
    }

    #[test]
    fn an_entry_that_leaves_the_current_avatar_alive_swaps_nothing() {
        let mut scene = Scene::new();
        let (current, other) = team(&mut scene);
        drown(&mut scene, &[current, other], 600.0);
        assert_eq!(revive_entry_team(&mut scene.world, scene.player), None);

        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        die(&mut scene, first, HpReason::SubFall);
        die(&mut scene, second, HpReason::SubFall);
        assert_eq!(revive_entry_team(&mut scene.world, scene.player), None);
        assert_eq!(state(&scene, first), LifeState::Alive);
    }

    #[test]
    fn the_entry_revive_hands_its_swap_to_the_revive_hook() {
        #[derive(Resource, Default)]
        struct Fielded(Vec<(Entity, Entity)>);

        fn record(world: &mut World, player: Entity, avatar: Entity) {
            world.resource_mut::<Fielded>().0.push((player, avatar));
        }

        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        scene.world.init_resource::<Fielded>();
        scene
            .world
            .insert_resource(ReviveHooks { set_current: Some(record) });

        revive_on_entry(&mut scene.world, scene.player);
        assert!(scene.world.resource::<Fielded>().0.is_empty());

        die(&mut scene, first, HpReason::SubFall);
        revive_on_entry(&mut scene.world, scene.player);
        assert_eq!(
            scene.world.resource::<Fielded>().0,
            [(scene.player, second)]
        );
    }

    fn with_stamina(scene: &mut Scene, persist: u32, temporary: u32) {
        let stamina = Stamina {
            cur_persist: StaminaValue(persist),
            cur_temporary: StaminaValue(temporary),
        };
        let recovery = StaminaRecovery {
            limit: StaminaValue(10_000),
            ..StaminaRecovery::default()
        };
        scene
            .world
            .entity_mut(scene.player)
            .insert((stamina, recovery));
    }

    fn stamina(scene: &Scene) -> (u32, u32) {
        let stamina = scene.world.get::<Stamina>(scene.player).unwrap();
        (stamina.cur_persist.0, stamina.cur_temporary.0)
    }

    #[test]
    fn an_entry_with_a_dead_current_avatar_tops_stamina_up_to_the_hurt_revive_percent() {
        let mut scene = Scene::new();
        let (first, _) = team(&mut scene);
        with_stamina(&mut scene, 1_000, 500);
        die(&mut scene, first, HpReason::SubFall);

        revive_on_entry(&mut scene.world, scene.player);
        assert_eq!(stamina(&scene), (3_000, 500));

        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        with_stamina(&mut scene, 0, 0);
        die(&mut scene, first, HpReason::SubFall);
        die(&mut scene, second, HpReason::SubFall);

        revive_on_entry(&mut scene.world, scene.player);
        assert_eq!(stamina(&scene), (3_500, 0));
    }

    #[test]
    fn an_entry_leaves_stamina_above_the_floor_or_with_a_living_current_avatar() {
        let mut scene = Scene::new();
        let (first, _) = team(&mut scene);
        with_stamina(&mut scene, 5_000, 0);
        die(&mut scene, first, HpReason::SubFall);

        revive_on_entry(&mut scene.world, scene.player);
        assert_eq!(stamina(&scene), (5_000, 0));

        let mut scene = Scene::new();
        team(&mut scene);
        with_stamina(&mut scene, 0, 0);

        revive_on_entry(&mut scene.world, scene.player);
        assert_eq!(stamina(&scene), (0, 0));
    }

    #[test]
    fn the_die_animation_end_needs_a_current_avatar_on_the_scene() {
        let mut scene = Scene::new();
        assert_eq!(
            after_die_animation(&mut scene.world, scene.player),
            Err(Retcode::CAN_NOT_FIND_AVATAR)
        );

        let (first, _) = team(&mut scene);
        scene.world.entity_mut(first).remove::<InScene>();
        assert_eq!(
            after_die_animation(&mut scene.world, scene.player),
            Err(Retcode::AVATAR_NOT_ON_SCENE)
        );
    }

    fn init_finished(scene: &mut Scene) {
        let event = SceneInitFinished { uid: OWNER, scene_id: SceneId(3) };
        on_scene_init_finished(&mut scene.world, &event);
    }

    fn cur_hp(hp: f32) -> BTreeMap<u32, f32> {
        BTreeMap::from([(FightProp::CurHp.code(), hp)])
    }

    /// Each `AvatarLifeStateChangeNotify` as its recipient, guid and life state, in send order.
    fn lives(scene: &mut Scene) -> Vec<(Recipient, u64, u32)> {
        scene
            .sent::<AvatarLifeStateChangeNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.avatar_guid, notify.life_state))
            .collect()
    }

    #[test]
    fn an_all_dead_entry_tells_the_owner_each_revived_avatar_after_the_burst() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        die(&mut scene, first, HpReason::SubMonster);
        die(&mut scene, second, HpReason::SubMonster);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);
        assert!(scene.kinds().is_empty());
        init_finished(&mut scene);

        for avatar in [first, second] {
            assert_eq!(
                (hp(&scene, avatar), state(&scene, avatar)),
                (350.0, LifeState::Alive)
            );
        }
        let pass = [
            MessageKind::EntityFightPropUpdateNotify,
            MessageKind::AvatarLifeStateChangeNotify,
            MessageKind::AvatarFightPropUpdateNotify,
            MessageKind::AvatarLifeStateChangeNotify,
        ];
        assert_eq!(scene.kinds(), pass.repeat(2));
        let first_id = scene.entity_id(first);
        for (to, notify) in scene.sent::<EntityFightPropUpdateNotify>() {
            assert_eq!(
                (to, notify.entity_id, notify.fight_prop_map),
                (Recipient::Player(OWNER), first_id, cur_hp(350.0))
            );
        }
        let second_guid = Guid::new(OWNER, 8).0;
        for (to, notify) in scene.sent::<AvatarFightPropUpdateNotify>() {
            assert_eq!(
                (to, notify.avatar_guid, notify.fight_prop_map),
                (Recipient::Player(OWNER), second_guid, cur_hp(350.0))
            );
        }
        let alive = LifeState::Alive.code();
        let told = [
            (Recipient::Player(OWNER), GUID.0, alive),
            (Recipient::Player(OWNER), second_guid, alive),
        ];
        assert_eq!(lives(&mut scene), [&told[..], &told[..]].concat());

        init_finished(&mut scene);
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn the_entry_refresh_tells_the_owner_then_the_other_viewers_the_current_avatar_hp() {
        let mut scene = Scene::new();
        let (first, second) = team(&mut scene);
        scene.guest();
        scene.show(first);
        die(&mut scene, first, HpReason::SubMonster);
        die(&mut scene, second, HpReason::SubMonster);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);
        init_finished(&mut scene);

        let pass = [
            MessageKind::EntityFightPropUpdateNotify,
            MessageKind::EntityFightPropUpdateNotify,
            MessageKind::AvatarLifeStateChangeNotify,
            MessageKind::AvatarFightPropUpdateNotify,
            MessageKind::AvatarLifeStateChangeNotify,
        ];
        assert_eq!(scene.kinds(), pass.repeat(2));
        let first_id = scene.entity_id(first);
        let told: Vec<_> = scene
            .sent::<EntityFightPropUpdateNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.entity_id, notify.fight_prop_map))
            .collect();
        let pair = [
            (Recipient::Player(OWNER), first_id, cur_hp(350.0)),
            (Recipient::Players(vec![GUEST]), first_id, cur_hp(350.0)),
        ];
        assert_eq!(told, [&pair[..], &pair[..]].concat());
    }

    #[test]
    fn a_no_hurt_entry_tells_the_owner_every_avatar_the_cut_touched() {
        let mut scene = Scene::new();
        let (current, other) = team(&mut scene);
        drown(&mut scene, &[current], 600.0);
        drown(&mut scene, &[other], 50.0);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);
        init_finished(&mut scene);

        assert_eq!(
            scene.kinds(),
            [
                MessageKind::EntityFightPropUpdateNotify,
                MessageKind::AvatarLifeStateChangeNotify,
                MessageKind::AvatarFightPropUpdateNotify,
                MessageKind::AvatarLifeStateChangeNotify,
            ]
        );
        let [(_, on_scene)] = scene
            .sent::<EntityFightPropUpdateNotify>()
            .try_into()
            .unwrap();
        assert_eq!(on_scene.fight_prop_map, cur_hp(500.0));
        let [(_, off_scene)] = scene
            .sent::<AvatarFightPropUpdateNotify>()
            .try_into()
            .unwrap();
        assert_eq!(off_scene.fight_prop_map, cur_hp(0.0));
        assert_eq!(
            lives(&mut scene),
            [
                (Recipient::Player(OWNER), GUID.0, LifeState::Alive.code()),
                (
                    Recipient::Player(OWNER),
                    Guid::new(OWNER, 8).0,
                    LifeState::Dead.code()
                ),
            ]
        );
    }

    #[test]
    fn an_entry_that_fields_a_living_avatar_tells_nothing_after_the_burst() {
        let mut scene = Scene::new();
        let (first, _) = team(&mut scene);
        die(&mut scene, first, HpReason::SubFall);
        scene.clear();

        revive_on_entry(&mut scene.world, scene.player);
        init_finished(&mut scene);

        assert!(scene.kinds().is_empty());
    }
}
