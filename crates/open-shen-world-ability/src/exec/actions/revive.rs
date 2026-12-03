use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::{LifeState, Vec3};
use open_shen_world_combat::{
    FightProps, HpReason, Life, ReviveHp, mark_revive_after_die, revive_by,
};
use open_shen_world_scene::location::PlayerLocation;
use open_shen_world_scene::team::on_field;
use tracing::debug;

use crate::exec::actions::hp::{heal_amount, notify_healed};
use crate::exec::actions::values::{big_team, top_owner};
use crate::exec::{ExecCtx, ExecError};

/// Official `reviveAvatarHandler`: the target revives in place once its die animation ends.
pub(super) fn revive_avatar(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::HealHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let target = ctx.target;
    if world.get::<Avatar>(target).is_none() {
        debug!("{target}: ReviveAvatar on a non-avatar");
        return Ok(());
    }
    let hp = heal_amount(world, ctx, &action.type_name, params, target);
    if let Err(error) = mark_revive_after_die(world, target, hp, Some(ctx.entity)) {
        debug!("{target}: ReviveAvatar refused, {error}");
    }
    Ok(())
}

/// Official `reviveDeadAvatarHandler`; `skillID` and its cooldown are not read.
pub(super) fn revive_dead_avatar(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ReviveDead(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some((player, _)) = owner_of(world, ctx.target) else {
        debug!(
            "{}: ReviveDeadAvatar on an entity with no player",
            ctx.target
        );
        return Ok(());
    };
    let Some(origin) = location(world, player) else {
        debug!(
            "{}: ReviveDeadAvatar without its player's location",
            ctx.target
        );
        return Ok(());
    };

    let reviver = caster_avatar(world, ctx.caster);
    let avatars = if params.is_revive_other_player_avatar {
        big_team(world, player)
    } else {
        on_field(world, player)
    };
    for avatar in avatars {
        if is_alive(world, avatar) || !within(world, avatar, origin, params.range) {
            continue;
        }
        let hp = heal_amount(world, ctx, &action.type_name, &params.heal, avatar);
        let cur = world
            .get::<FightProps>(avatar)
            .map_or(0.0, FightProps::cur_hp);
        let hp_after = ReviveHp::Flat(cur + hp);
        if let Err(error) = revive_by(world, avatar, hp_after, HpReason::AddRevive, reviver) {
            debug!("{avatar}: ReviveDeadAvatar refused, {error}");
            continue;
        }
        let revived = world
            .get::<FightProps>(avatar)
            .map_or(0.0, FightProps::cur_hp);
        notify_healed(world, ctx, avatar, hp, revived - cur, "");
    }
    Ok(())
}

/// Official `findTopOwnerOrSelf` on the ability's caster, kept only when it is an avatar.
fn caster_avatar(world: &World, caster: Entity) -> Option<Entity> {
    let top = top_owner(world, caster).unwrap_or(caster);
    world.get::<Avatar>(top).map(|_| top)
}

/// Official measures from each avatar's player location, not from the avatar itself.
fn within(world: &World, avatar: Entity, origin: Vec3, range: f32) -> bool {
    owner_of(world, avatar)
        .and_then(|(player, _)| location(world, player))
        .is_some_and(|pos| pos.distance(origin) <= range)
}

fn location(world: &World, player: Entity) -> Option<Vec3> {
    world
        .get::<PlayerLocation>(player)
        .map(|location| location.pos)
}

fn is_alive(world: &World, avatar: Entity) -> bool {
    world
        .get::<Life>(avatar)
        .is_none_or(|life| life.state != LifeState::Dead)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{AvatarLifeStateChangeNotify, CombatInvocationsNotify};
    use open_shen_resources::{ActionKind, DynamicFloat, HealHpParams, ReviveDeadParams};
    use open_shen_types::FightProp;
    use open_shen_world_combat::{HpGuards, ReviveAfterDie, kill};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{GUEST, OWNER};

    const BASE: [(FightProp, f32); 1] = [(FightProp::BaseHp, 1000.0)];

    fn half_heal() -> HealHpParams {
        HealHpParams {
            amount_by_target_max_hp_ratio: DynamicFloat::Const(0.5),
            ignore_ability_property: true,
            ..HealHpParams::default()
        }
    }

    fn half_max_hp(kind: ActionKind) -> open_shen_resources::Site {
        action(kind, ActionParams::HealHp(Box::new(half_heal())))
    }

    fn revive_dead(other_players: bool, range: f32) -> open_shen_resources::Site {
        let params = ReviveDeadParams {
            heal: half_heal(),
            is_revive_other_player_avatar: other_players,
            range,
        };
        let params = ActionParams::ReviveDead(Box::new(params));
        action(ActionKind::ReviveDeadAvatar, params)
    }

    /// Puts `uid`'s player at `pos`, as movement keeps `PlayerLocation`.
    fn locate(stage: &mut Stage, uid: open_shen_types::Uid, pos: Vec3) {
        let player = stage.harness.player(uid);
        let location = PlayerLocation {
            pos,
            ..PlayerLocation::default()
        };
        stage.harness.world.entity_mut(player).insert(location);
    }

    /// `GUEST` entered beside the stage's avatar with its current avatar dead, at `pos`.
    fn fallen_guest(stage: &mut Stage, pos: Vec3) -> Entity {
        let player = stage.harness.player(OWNER);
        let scene = stage
            .harness
            .world
            .get::<ScenePresence>(player)
            .unwrap()
            .scene;
        let avatar = stage.harness.enter(GUEST, scene, pos);
        stage.props(avatar, &BASE);
        let world = &mut stage.harness.world;
        world
            .entity_mut(avatar)
            .insert((Life::ALIVE, HpGuards::default()));
        kill(world, avatar, HpReason::SubFall, None);
        locate(stage, GUEST, pos);
        avatar
    }

    /// A dead party member of `OWNER` beside the stage's current avatar.
    fn fallen(stage: &mut Stage) -> Entity {
        let player = stage.harness.player(OWNER);
        let scene = stage
            .harness
            .world
            .get::<ScenePresence>(player)
            .unwrap()
            .scene;
        let avatar = stage.harness.off_field_avatar(OWNER, scene);
        stage.props(avatar, &BASE);
        let world = &mut stage.harness.world;
        world
            .entity_mut(avatar)
            .insert((Life::ALIVE, HpGuards::default()));
        kill(world, avatar, HpReason::SubFall, None);
        avatar
    }

    fn state(stage: &Stage, avatar: Entity) -> LifeState {
        stage.harness.world.get::<Life>(avatar).unwrap().state
    }

    #[test]
    fn revive_avatar_leaves_a_pending_revive_on_a_dead_target() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let dead = fallen(&mut stage);
        let site = half_max_hp(ActionKind::ReviveAvatar);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), Some(dead), AbilityData::default());

        let pending = stage.harness.world.get::<ReviveAfterDie>(dead).copied();
        let expected = ReviveAfterDie {
            hp: 500.0,
            source: Some(avatar),
        };
        assert_eq!(pending, Some(expected));
        assert_eq!(state(&stage, dead), LifeState::Dead);
    }

    #[test]
    fn revive_dead_avatar_revives_every_dead_avatar_of_the_targets_player() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let dead = fallen(&mut stage);
        locate(&mut stage, OWNER, Vec3::ZERO);
        let guest = fallen_guest(&mut stage, Vec3::new(1.0, 0.0, 0.0));
        let id = stage.ability(avatar, vec![(on_added(1), revive_dead(false, 50.0))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(state(&stage, dead), LifeState::Alive);
        assert_eq!(stage.hp(dead), 500.0);
        assert_eq!(stage.hp(avatar), 1000.0);
        assert_eq!(state(&stage, guest), LifeState::Dead);
    }

    #[test]
    fn revive_dead_avatar_names_the_casting_avatar_in_the_life_notify() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        fallen(&mut stage);
        locate(&mut stage, OWNER, Vec3::ZERO);
        let id = stage.ability(avatar, vec![(on_added(1), revive_dead(false, 50.0))], &[]);
        stage.harness.sent::<AvatarLifeStateChangeNotify>();

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let caster_id = stage.harness.world.get::<InScene>(avatar).unwrap().id.raw();
        let sent = stage.harness.sent::<AvatarLifeStateChangeNotify>();
        let [(_, revived)] = sent.try_into().unwrap();
        assert_eq!(
            (revived.source_entity_id, revived.move_reliable_seq),
            (caster_id, 50)
        );
    }

    #[test]
    fn revive_dead_avatar_reaches_other_players_in_range_behind_its_switch() {
        for (distance, revived) in [(30.0, LifeState::Alive), (60.0, LifeState::Dead)] {
            let mut stage = Stage::new(&BASE);
            let avatar = stage.avatar;
            locate(&mut stage, OWNER, Vec3::ZERO);
            let guest = fallen_guest(&mut stage, Vec3::new(distance, 0.0, 0.0));
            let id = stage.ability(avatar, vec![(on_added(1), revive_dead(true, 40.0))], &[]);

            stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

            assert_eq!(state(&stage, guest), revived, "at {distance}");
        }
    }

    #[test]
    fn revive_dead_avatar_sends_each_revived_avatar_its_heal() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        locate(&mut stage, OWNER, Vec3::ZERO);
        let guest = fallen_guest(&mut stage, Vec3::new(1.0, 0.0, 0.0));
        let params = ReviveDeadParams {
            heal: HealHpParams {
                amount_by_target_max_hp_ratio: DynamicFloat::Const(1.5),
                ..half_heal()
            },
            is_revive_other_player_avatar: true,
            range: 40.0,
        };
        let params = ActionParams::ReviveDead(Box::new(params));
        let site = action(ActionKind::ReviveDeadAvatar, params);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);
        stage.harness.sent::<CombatInvocationsNotify>();

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let sent = stage.harness.sent::<CombatInvocationsNotify>();
        let entries: Vec<_> = sent
            .into_iter()
            .flat_map(|(_, notify)| notify.invoke_list)
            .collect();
        let [entry] = entries.as_slice() else {
            panic!("one entry, got {entries:?}");
        };
        let CombatData::BeingHealedNtf(healed) = &entry.combat_data else {
            panic!("not a being healed entry: {entry:?}");
        };
        let id_of = |entity| stage.harness.world.get::<InScene>(entity).unwrap().id.raw();
        assert_eq!(
            (healed.source_id, healed.target_id),
            (id_of(avatar), id_of(guest))
        );
        assert_eq!(
            (healed.heal_amount, healed.real_heal_amount),
            (1500.0, 1000.0)
        );
    }

    #[test]
    fn revive_dead_avatar_revives_nobody_without_the_target_players_location() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let dead = fallen(&mut stage);
        let id = stage.ability(avatar, vec![(on_added(1), revive_dead(false, 50.0))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(state(&stage, dead), LifeState::Dead);
    }
}
