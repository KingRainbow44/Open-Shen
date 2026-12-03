use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::EntityCategory;
use open_shen_world_combat::{
    BuffId, TeamBuffs, add_avatar_buff, add_creature_buff, del_avatar_buff, del_creature_buff,
    del_team_buff_id,
};
use open_shen_world_scene::entity::EntityKind;
use tracing::debug;

use crate::exec::{ExecCtx, ExecError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuffHolder {
    Avatar,
    Creature,
    Neither,
}

/// Official `BuffComp` on an avatar, `CreatureBuffComp` on a monster or gadget.
fn buff_holder(world: &World, entity: Entity) -> BuffHolder {
    if world.get::<Avatar>(entity).is_some() {
        return BuffHolder::Avatar;
    }
    match world.get::<EntityKind>(entity).map(|kind| kind.0) {
        Some(EntityCategory::Monster | EntityCategory::Gadget) => BuffHolder::Creature,
        _ => BuffHolder::Neither,
    }
}

/// Official `addServerBuffHandler`, on the target's buff comp; a refused add only logs.
pub(super) fn add_server_buff(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ServerBuff(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let target = ctx.target;
    let buff = BuffId(params.buff_id);
    let duration_ms = (1000.0 * params.time_s) as i32 as u32;

    let added = match buff_holder(world, target) {
        BuffHolder::Avatar => add_avatar_buff(world, target, buff, duration_ms),
        BuffHolder::Creature => add_creature_buff(world, target, buff, duration_ms),
        BuffHolder::Neither => {
            debug!("{target}: server buff {} added to a non-creature", buff.0);
            return Ok(());
        }
    };
    if let Err(error) = added {
        debug!("{target}: server buff {} not added: {error}", buff.0);
    }
    Ok(())
}

/// Official `removeServerBuffHandler`: a team buff off the player only while it holds one.
pub(super) fn remove_server_buff(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ServerBuff(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let target = ctx.target;
    let buff = BuffId(params.buff_id);
    match buff_holder(world, target) {
        BuffHolder::Avatar => {}
        // No team holds a creature's buffs, so `is_team_buff` changes nothing here.
        BuffHolder::Creature => {
            del_creature_buff(world, target, buff);
            return Ok(());
        }
        BuffHolder::Neither => {
            debug!(
                "{target}: server buff {} removed from a non-creature",
                buff.0
            );
            return Ok(());
        }
    }
    if !params.is_team_buff {
        del_avatar_buff(world, target, buff);
        return Ok(());
    }

    let Some((player, _)) = owner_of(world, target) else {
        return Ok(());
    };
    let held = world
        .get::<TeamBuffs>(player)
        .is_some_and(|team| team.iter().any(|team_buff| team_buff.id == buff));
    if held {
        del_team_buff_id(world, player, buff);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, ServerBuffParams, Site};
    use open_shen_types::{EntityId, UnixMillis};
    use open_shen_world_combat::{CombatConfig, CreatureBuffs, ServerBuffs, add_team_buff};

    use open_shen_world_scene::ids::InScene;

    use super::*;

    use crate::exec::mixins::hook_ctx;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{HEAL_BUFF, OWNER, TEAM_BUFF};

    fn clocked_stage() -> Stage {
        let mut stage = Stage::new(&[]);
        let player = stage.harness.player(OWNER);
        let clock = PausableClock::new(1_000, UnixMillis(0));
        stage.harness.world.entity_mut(player).insert(clock);
        stage
    }

    fn add(buff: BuffId) -> Site {
        let params = ServerBuffParams {
            buff_id: buff.0,
            time_s: 5.0,
            is_team_buff: false,
        };
        action(ActionKind::AddServerBuff, ActionParams::ServerBuff(params))
    }

    fn remove(buff: BuffId, is_team_buff: bool) -> ConfigAction {
        let params = ServerBuffParams {
            buff_id: buff.0,
            time_s: 0.0,
            is_team_buff,
        };
        let site = action(
            ActionKind::RemoveServerBuff,
            ActionParams::ServerBuff(params),
        );
        let Site::Action(action) = site else {
            unreachable!()
        };
        action
    }

    fn team_buffs(stage: &mut Stage) -> Vec<BuffId> {
        let player = stage.harness.player(OWNER);
        let team = stage.harness.world.get::<TeamBuffs>(player);
        team.into_iter()
            .flat_map(|team| team.iter().map(|buff| buff.id))
            .collect()
    }

    fn buffs(stage: &Stage, entity: Entity) -> Vec<BuffId> {
        let world = &stage.harness.world;
        let buffs = world.get::<ServerBuffs>(entity);
        buffs
            .into_iter()
            .flat_map(|buffs| buffs.iter().map(|buff| buff.id))
            .collect()
    }

    fn creature_buffs(stage: &Stage, entity: Entity) -> Vec<BuffId> {
        let world = &stage.harness.world;
        let buffs = world.get::<CreatureBuffs>(entity);
        buffs
            .into_iter()
            .flat_map(|buffs| buffs.iter().map(|buff| buff.id))
            .collect()
    }

    fn turn_creature_buffs_on(stage: &mut Stage) {
        let world = &mut stage.harness.world;
        world.resource_mut::<CombatConfig>().creature_buffs = true;
    }

    fn spawn_kind(stage: &mut Stage, kind: EntityCategory) -> Entity {
        let world = &mut stage.harness.world;
        let scene = world.get::<InScene>(stage.monster).unwrap().scene;
        let id = EntityId::new(kind, 900).unwrap();
        world.spawn((EntityKind(kind), InScene { scene, id })).id()
    }

    #[test]
    fn the_buff_holder_follows_the_targets_kind() {
        let mut stage = clocked_stage();
        let gadget = spawn_kind(&mut stage, EntityCategory::Gadget);
        let npc = spawn_kind(&mut stage, EntityCategory::Npc);
        let world = &stage.harness.world;

        let holders =
            [stage.avatar, stage.monster, gadget, npc].map(|entity| buff_holder(world, entity));

        let expected = [
            BuffHolder::Avatar,
            BuffHolder::Creature,
            BuffHolder::Creature,
            BuffHolder::Neither,
        ];
        assert_eq!(holders, expected);
    }

    #[test]
    fn add_server_buff_on_a_monster_holds_it_only_with_creature_buffs_on() {
        let mut stage = clocked_stage();
        let avatar = stage.avatar;
        let monster = stage.monster;
        let id = stage.ability(avatar, Vec::new(), &[]);
        let ctx = ExecCtx {
            target: monster,
            ..hook_ctx(avatar, avatar, id, None)
        };
        let Site::Action(action) = add(HEAL_BUFF) else {
            unreachable!()
        };

        add_server_buff(&mut stage.harness.world, &ctx, &action).unwrap();
        assert_eq!(creature_buffs(&stage, monster), []);
        turn_creature_buffs_on(&mut stage);
        add_server_buff(&mut stage.harness.world, &ctx, &action).unwrap();

        assert_eq!(creature_buffs(&stage, monster), [HEAL_BUFF]);
        assert_eq!(buffs(&stage, avatar), []);
    }

    #[test]
    fn remove_server_buff_takes_the_buff_off_a_gadget_even_as_a_team_buff() {
        let mut stage = clocked_stage();
        turn_creature_buffs_on(&mut stage);
        let avatar = stage.avatar;
        let gadget = spawn_kind(&mut stage, EntityCategory::Gadget);
        let id = stage.ability(avatar, Vec::new(), &[]);
        let world = &mut stage.harness.world;
        add_creature_buff(world, gadget, HEAL_BUFF, 5000).unwrap();
        add_creature_buff(world, gadget, TEAM_BUFF, 5000).unwrap();
        let ctx = ExecCtx {
            target: gadget,
            ..hook_ctx(avatar, avatar, id, None)
        };

        let world = &mut stage.harness.world;
        remove_server_buff(world, &ctx, &remove(HEAL_BUFF, false)).unwrap();
        remove_server_buff(world, &ctx, &remove(TEAM_BUFF, true)).unwrap();

        assert_eq!(creature_buffs(&stage, gadget), []);
    }

    #[test]
    fn add_server_buff_adds_the_buff_to_the_avatar_target() {
        let mut stage = clocked_stage();
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(on_added(1), add(HEAL_BUFF))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(buffs(&stage, avatar), [HEAL_BUFF]);
    }

    #[test]
    fn add_server_buff_on_a_non_creature_does_nothing() {
        let mut stage = clocked_stage();
        turn_creature_buffs_on(&mut stage);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[]);
        let npc = spawn_kind(&mut stage, EntityCategory::Npc);
        let ctx = ExecCtx {
            target: npc,
            ..hook_ctx(avatar, avatar, id, None)
        };
        let Site::Action(action) = add(HEAL_BUFF) else {
            unreachable!()
        };

        add_server_buff(&mut stage.harness.world, &ctx, &action).unwrap();

        assert_eq!(buffs(&stage, npc), []);
        assert_eq!(creature_buffs(&stage, npc), []);
        assert_eq!(buffs(&stage, avatar), []);
    }

    #[test]
    fn remove_server_buff_takes_the_buff_off_the_avatar_target() {
        let mut stage = clocked_stage();
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[]);
        add_avatar_buff(&mut stage.harness.world, avatar, HEAL_BUFF, 5000).unwrap();
        let ctx = hook_ctx(avatar, avatar, id, None);

        let removed = remove_server_buff(&mut stage.harness.world, &ctx, &remove(HEAL_BUFF, false));

        removed.unwrap();
        assert_eq!(buffs(&stage, avatar), []);
    }

    #[test]
    fn a_team_remove_takes_the_buff_off_the_player_and_its_copies() {
        let mut stage = clocked_stage();
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[]);
        let player = stage.harness.player(OWNER);
        add_team_buff(&mut stage.harness.world, player, TEAM_BUFF, 5000).unwrap();
        add_avatar_buff(&mut stage.harness.world, avatar, HEAL_BUFF, 5000).unwrap();
        assert_eq!(buffs(&stage, avatar), [TEAM_BUFF, HEAL_BUFF]);
        let ctx = hook_ctx(avatar, avatar, id, None);

        let world = &mut stage.harness.world;
        remove_server_buff(world, &ctx, &remove(HEAL_BUFF, true)).unwrap();
        assert_eq!(buffs(&stage, avatar), [TEAM_BUFF, HEAL_BUFF]);
        let world = &mut stage.harness.world;
        remove_server_buff(world, &ctx, &remove(TEAM_BUFF, true)).unwrap();

        assert_eq!(team_buffs(&mut stage), []);
        assert_eq!(buffs(&stage, avatar), [HEAL_BUFF]);
    }
}
