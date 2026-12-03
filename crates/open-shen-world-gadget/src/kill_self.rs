//! The `KillSelf` ability action, official `killSelfHandler`.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, KillSelfType};
use open_shen_types::LifeState;
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_combat::{FightProps, HpChange, HpOutcome, HpReason, Life, change_hp};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::spawn::{RemoveMode, remove_member};
use open_shen_world_scene::entity::despawn_entities;
use open_shen_world_scene::ids::InScene;
use tracing::warn;

use crate::client::ClientGadget;
use crate::gadget::{DIE, record_left};
use crate::monster::{Monster, leaving_with};

/// Above the kill self type's code in a timer's payload.
const BAN_DROP_BIT: u64 = 1 << 8;

/// Official `killSelfHandler`: at once, or after `duration` on a wall timer owned by the target.
pub(crate) fn kill_self(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::KillSelf(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    // Official leaves a client gadget to its creator's destroy; its hits in this union need it.
    if world.get::<ClientGadget>(ctx.target).is_some() {
        return Ok(());
    }
    // Official truncates to whole milliseconds and kills at once when that is 0.
    let delay_ms = (params.duration * 1000.0) as i64;
    if params.duration <= 0.0 || delay_ms == 0 {
        kill_now(world, ctx.target, params.kill_self_type, params.ban_drop);
        return Ok(());
    }

    let ban_drop = if params.ban_drop { BAN_DROP_BIT } else { 0 };
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_millis(delay_ms.unsigned_abs()),
        repeat: Repeat::Once,
        owner: ctx.target,
        callback: on_timer,
        payload: u64::from(params.kill_self_type.code()) | ban_drop,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("{}: kill self timer not scheduled: {error}", ctx.target);
    }
    Ok(())
}

fn on_timer(world: &mut World, fired: Fired) {
    let kill_self_type = match fired.payload & !BAN_DROP_BIT {
        1 => KillSelfType::Normal,
        2 => KillSelfType::Disappear,
        _ => KillSelfType::None,
    };
    let ban_drop = fired.payload & BAN_DROP_BIT != 0;
    kill_now(world, fired.owner, kill_self_type, ban_drop);
}

/// Queued behind `CreatureDied`, so the death pipeline runs before the target leaves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KillSelfLeave(Entity);

impl Event for KillSelfLeave {}

/// A living creature loses its HP; the target leaves at once, or behind `CreatureDied` if killed.
fn kill_now(world: &mut World, target: Entity, kill_self_type: KillSelfType, ban_drop: bool) {
    if world.get_entity(target).is_err() {
        return;
    }

    let alive = world
        .get::<Life>(target)
        .is_some_and(|life| life.state == LifeState::Alive);
    let outcome = alive.then(|| {
        let hp = world
            .get::<FightProps>(target)
            .map_or(0.0, FightProps::cur_hp);
        let change = HpChange {
            kill_self_type,
            ban_drop,
            ..HpChange::new(-hp, HpReason::SubKillSelf)
        };
        change_hp(world, target, change)
    });

    match outcome {
        Some(HpOutcome::Killed { .. }) => emit(world, KillSelfLeave(target)),
        _ => leave(world, target),
    }
}

pub(crate) fn on_leave(world: &mut World, event: &KillSelfLeave) {
    leave(world, event.0);
}

/// Official `leaveScene(VISION_DIE)`; a monster still here leaves as `Group::delEntity` does.
pub(crate) fn leave(world: &mut World, target: Entity) {
    if world.get::<InScene>(target).is_none() || world.get::<Avatar>(target).is_some() {
        return;
    }

    if world.get::<Monster>(target).is_some() {
        record_left(world, target);
        let leaving = leaving_with(world, target);
        despawn_entities(world, &leaving, DIE);
    } else if world.get::<FromGroup>(target).is_some() {
        remove_member(world, target, RemoveMode::Kill);
    } else {
        despawn_entities(world, &[target], DIE);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        EvtCreateGadgetNotify, ForwardType, LifeStateChangeNotify, SceneEntityDisappearNotify,
        Vector, VisionType,
    };
    use open_shen_resources::{ActionKind, ConfigTypeName, KillSelfParams};
    use open_shen_types::{ConfigId, EntityId, Vec3};
    use open_shen_world_ability::InstancedAbilityId;
    use open_shen_world_combat::Life;
    use open_shen_world_group::group::{FromGroup, MemberKind};
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_scene::ids::entity_by_id;

    use super::*;
    use crate::death::GadgetDied;
    use crate::monster::death::MonsterDied;
    use crate::testing::{CRATE, HILI, Harness, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    /// A 7.2 client gadget's id as the client sends it: category 4 under the client's top bit.
    const CLIENT_GADGET: u32 = 0xA030_0444;

    fn camp() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, drop_id = 3001, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             gadgets = {{ {{ config_id = 2, gadget_id = {PLAIN}, drop_id = 3002, \
               pos = {{ x = 150, y = 0, z = 152 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 12, name = \"died\", \
               event = EventType.EVENT_ANY_MONSTER_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, gadgets = {{ 2 }}, triggers = {{ \"died\" }}, \
               rand_weight = 100 }} }}\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param1 .. \" \" .. evt.param2) end\n"
        )
    }

    fn loaded() -> (Harness, Entity, Entity, Entity) {
        let source = camp();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.give_hp(monster, 100.0);
        let gadget = harness.gadget(group, 2).expect("spawned by the builder");
        harness.log();
        harness.sent::<SceneEntityDisappearNotify>();
        (harness, group, monster, gadget)
    }

    fn run(harness: &mut Harness, target: Entity, params: KillSelfParams) {
        act(harness, target, params);
        harness.settle();
    }

    fn act(harness: &mut Harness, target: Entity, params: KillSelfParams) {
        let action = ConfigAction {
            kind: ActionKind::KillSelf,
            type_name: ConfigTypeName("KillSelf".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::KillSelf(params),
        };
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: target,
            caster: target,
            target,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: None,
        };
        kill_self(&mut harness.world, &ctx, &action).unwrap();
    }

    #[test]
    fn kill_self_kills_a_monster_through_its_hp() {
        let (mut harness, group, monster, _) = loaded();

        let params = KillSelfParams {
            kill_self_type: KillSelfType::Disappear,
            ..KillSelfParams::default()
        };
        run(&mut harness, monster, params);

        assert_eq!(harness.events::<MonsterDied>().len(), 1);
        assert_eq!(harness.monster(group, 1), None);
        assert_eq!(harness.log(), ["7 died 1 2"]);
    }

    #[test]
    fn a_ban_drop_kill_self_names_no_drop_for_the_dying_monster() {
        let (mut harness, _, monster, _) = loaded();

        let params = KillSelfParams {
            ban_drop: true,
            ..KillSelfParams::default()
        };
        run(&mut harness, monster, params);

        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].drop, &died[0].drop_tag, died[0].kill_drop),
            (None, &None, None)
        );
    }

    #[test]
    fn a_ban_drop_kill_self_after_its_duration_still_bans_the_drop() {
        let (mut harness, _, monster, _) = loaded();

        let params = KillSelfParams {
            duration: 1.0,
            kill_self_type: KillSelfType::Disappear,
            ban_drop: true,
        };
        run(&mut harness, monster, params);
        harness.advance(Duration::from_secs(1));

        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].drop, None);
        assert_eq!(harness.log(), ["7 died 1 2"]);
    }

    #[test]
    fn a_ban_drop_kill_self_names_no_drop_for_the_dying_gadget() {
        let (mut harness, _, _, gadget) = loaded();
        harness.give_hp(gadget, 50.0);

        let params = KillSelfParams {
            ban_drop: true,
            ..KillSelfParams::default()
        };
        run(&mut harness, gadget, params);

        let died = harness.events::<GadgetDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].drop, None);
    }

    #[test]
    fn kill_self_with_duration_waits_for_the_timer() {
        let (mut harness, group, monster, _) = loaded();

        let params = KillSelfParams {
            duration: 1.5,
            ..KillSelfParams::default()
        };
        run(&mut harness, monster, params);
        harness.advance(Duration::from_millis(1499));
        assert_eq!(harness.world.get::<Life>(monster), Some(&Life::ALIVE));

        harness.advance(Duration::from_millis(1));
        assert_eq!(harness.monster(group, 1), None);
        assert_eq!(harness.log(), ["7 died 1 0"]);
    }

    #[test]
    fn kill_self_removes_a_gadget_killed_through_its_hp() {
        let (mut harness, group, _, gadget) = loaded();
        harness.give_hp(gadget, 50.0);
        let id = harness.entity_id(gadget);

        run(&mut harness, gadget, KillSelfParams::default());

        assert_eq!(harness.gadget(group, 2), None);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn kill_self_removes_a_dead_monster_without_a_second_death() {
        let (mut harness, group, monster, _) = loaded();
        harness.world.get_mut::<Life>(monster).unwrap().state = LifeState::Dead;

        run(&mut harness, monster, KillSelfParams::default());

        assert_eq!(harness.monster(group, 1), None);
        assert!(harness.events::<MonsterDied>().is_empty());
        assert!(harness.log().is_empty());
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn kill_self_removes_a_monster_whose_hp_change_is_refused() {
        let (mut harness, group, monster, _) = loaded();
        harness.world.entity_mut(monster).remove::<FightProps>();

        run(&mut harness, monster, KillSelfParams::default());

        assert_eq!(harness.monster(group, 1), None);
        assert!(harness.events::<MonsterDied>().is_empty());
        assert!(harness.log().is_empty());
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
    }

    #[test]
    fn kill_self_removes_an_hp_less_gadget() {
        let (mut harness, group, _, gadget) = loaded();
        let id = harness.entity_id(gadget);
        assert!(harness.world.get::<FromGroup>(gadget).is_some());

        run(&mut harness, gadget, KillSelfParams::default());

        assert_eq!(harness.gadget(group, 2), None);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn kill_self_leaves_a_client_gadget_in_the_scene_for_its_creator() {
        let (mut harness, _, _, _) = loaded();
        let scene = harness.big_world();
        let create = EvtCreateGadgetNotify {
            init_pos: Some(Vector {
                x: AT.x,
                y: AT.y,
                z: AT.z + 2.0,
                ..Vector::default()
            }),
            config_id: CRATE.0,
            entity_id: CLIENT_GADGET,
            forward_type: ForwardType::ONLY_SERVER,
            ..EvtCreateGadgetNotify::default()
        };
        harness.notify(OWNER, create);
        let id = EntityId::from_raw(CLIENT_GADGET);
        let gadget = entity_by_id(&harness.world, scene, id).expect("the client created it");

        run(&mut harness, gadget, KillSelfParams::default());

        assert_eq!(entity_by_id(&harness.world, scene, id), Some(gadget));
        assert_eq!(harness.world.get::<Life>(gadget), Some(&Life::ALIVE));
        assert!(harness.sent::<LifeStateChangeNotify>().is_empty());
        assert!(harness.sent::<SceneEntityDisappearNotify>().is_empty());
    }

    #[test]
    fn kill_self_removes_an_hp_less_gadget_before_the_next_action() {
        let (mut harness, group, _, gadget) = loaded();

        act(&mut harness, gadget, KillSelfParams::default());

        assert_eq!(harness.gadget(group, 2), None);
        assert!(harness.world.get::<InScene>(gadget).is_none());
    }
}
