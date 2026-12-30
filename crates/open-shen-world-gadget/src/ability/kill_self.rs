//! The `KillSelf` ability action.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, KillSelfParams, KillSelfType};
use open_shen_types::LifeState;
use open_shen_world_ability::{Abilities, ExecCtx, ExecError};
use open_shen_world_combat::{FightProps, HpChange, HpOutcome, HpReason, Life, change_hp};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::spawn::{RemoveMode, remove_member};
use open_shen_world_scene::entity::despawn_entities;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::movement::parked::is_misplaced;
use tracing::warn;

use crate::client::ClientGadget;
use crate::gadget::death::Dying;
use crate::gadget::{DIE, leave_dead, record_left};
use crate::monster::{Monster, leaving_with};

/// The kill self type's code in a timer's payload.
///
/// The bans sit above it.
const TYPE_MASK: u64 = 0xFF;
const BAN_DROP_BIT: u64 = 1 << 8;
const BAN_HP_PERCENTAGE_DROP_BIT: u64 = 1 << 9;

/// Kills a vehicle its client sees in deep water.
const DROWNS: &str = "Vehicle_Natsaurus_Common_Drowned_KillSelf";

/// Kills at once, or after `duration` on a wall timer the target owns.
pub(crate) fn kill_self(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::KillSelf(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    // A client gadget waits for its creator's destroy; its hits in the same union need it.
    if world.get::<ClientGadget>(ctx.target).is_some() {
        return Ok(());
    }

    if drowns_out_of_sight(world, ctx) {
        return Ok(());
    }

    // Truncated to whole milliseconds, so a duration under 1 ms kills at once.
    let delay_ms = (params.duration * 1000.0) as i64;
    if params.duration <= 0.0 || delay_ms == 0 {
        kill_now(world, ctx.target, params);
        return Ok(());
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_millis(delay_ms.unsigned_abs()),
        repeat: Repeat::Once,
        owner: ctx.target,
        callback: on_timer,
        payload: to_payload(params),
    };

    if let Err(error) = schedule(world, spec) {
        warn!("{}: kill self timer not scheduled: {error}", ctx.target);
    }

    Ok(())
}

/// Did only a client that let the parked vehicle fall see it reach the water?
fn drowns_out_of_sight(world: &mut World, ctx: &ExecCtx) -> bool {
    let drowns = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability))
        .is_some_and(|instance| instance.config.name == DROWNS);
    let sender = ctx
        .sender
        .and_then(|uid| world.resource::<PlayerIndex>().get(uid));

    drowns && sender.is_some_and(|player| is_misplaced(world, player, ctx.target))
}

fn on_timer(world: &mut World, fired: Fired) {
    kill_now(world, fired.owner, &from_payload(fired.payload));
}

fn to_payload(params: &KillSelfParams) -> u64 {
    let mut payload = u64::from(params.kill_self_type.code());
    if params.ban_drop || params.creature_ban_drop {
        payload |= BAN_DROP_BIT;
    }

    if params.ban_hp_percentage_drop {
        payload |= BAN_HP_PERCENTAGE_DROP_BIT;
    }

    payload
}

fn from_payload(payload: u64) -> KillSelfParams {
    let kill_self_type = match payload & TYPE_MASK {
        1 => KillSelfType::Normal,
        2 => KillSelfType::Disappear,
        _ => KillSelfType::None,
    };

    KillSelfParams {
        kill_self_type,
        ban_drop: payload & BAN_DROP_BIT != 0,
        ban_hp_percentage_drop: payload & BAN_HP_PERCENTAGE_DROP_BIT != 0,
        ..KillSelfParams::default()
    }
}

/// Queued for a dead target.
///
/// Skips a `Dying` one, which its death pipeline's own leave takes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KillSelfLeave(Entity);

impl Event for KillSelfLeave {}

/// A living creature loses its HP.
///
/// A dead target leaves behind its queued death, others at once.
pub(crate) fn kill_now(world: &mut World, target: Entity, params: &KillSelfParams) {
    if world.get_entity(target).is_err() {
        return;
    }

    // A dead target's `CreatureDied` may still be queued; leaving now would drop it.
    let dead = match world.get::<Life>(target).map(|life| life.state) {
        Some(LifeState::Alive) => {
            let hp = world
                .get::<FightProps>(target)
                .map_or(0.0, FightProps::cur_hp);
            let change = HpChange {
                kill_self_type: params.kill_self_type,
                ban_drop: params.ban_drop || params.creature_ban_drop,
                ban_hp_percentage_drop: params.ban_hp_percentage_drop,
                ..HpChange::new(-hp, HpReason::SubKillSelf)
            };

            matches!(change_hp(world, target, change), HpOutcome::Killed { .. })
        }
        Some(_) => true,
        None => false,
    };

    if dead {
        emit(world, KillSelfLeave(target));
    } else {
        leave(world, target);
    }
}

pub(crate) fn on_leave(world: &mut World, event: &KillSelfLeave) {
    leave(world, event.0);
}

/// Takes what's still here out of the scene, a group member dead until its group refreshes.
pub(crate) fn leave(world: &mut World, target: Entity) {
    if world.get::<InScene>(target).is_none() || world.get::<Avatar>(target).is_some() {
        return;
    }

    // A despawn here would drop the death's queued `OnDie`; its own leave follows.
    if world.get::<Dying>(target).is_some() {
        return;
    }

    record_left(world, target);
    if world.get::<Monster>(target).is_some() {
        let leaving = leaving_with(world, target);
        despawn_entities(world, &leaving, DIE);
    } else if world.get::<FromGroup>(target).is_some() {
        remove_member(world, target, RemoveMode::Kill);
    } else {
        leave_dead(world, target);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        EvtCreateGadgetNotify, ForwardType, GadgetBornType, LifeStateChangeNotify,
        SceneEntityDisappearNotify, Vector, VisionType,
    };
    use open_shen_resources::{ActionKind, ConfigTypeName};
    use open_shen_types::{ConfigId, DropId, ElementType, EntityId, GadgetId, Vec3};
    use open_shen_world_ability::InstancedAbilityId;
    use open_shen_world_combat::Life;
    use open_shen_world_group::event::GroupMonstersCleared;
    use open_shen_world_group::group::{FromGroup, MemberKind};
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_scene::ids::entity_by_id;

    use super::*;
    use crate::gadget::consts::GadgetState;
    use crate::gadget::death::{GadgetDieHooks, GadgetDied};
    use crate::gadget::state::set_state;
    use crate::gadget::{GadgetSpawn, Interactable, spawn_gadget};
    use crate::monster::death::{MonsterDieHooks, MonsterDied};
    use crate::monster::hp_drop::MonsterHpDropped;
    use crate::testing::{
        CRATE, HILI, Harness, Log, OWNER, PLAIN, SKIFF, SLIME, SLIME_HP_DROPS, ability_pack,
    };
    use crate::vehicle::{VehicleSpawn, create_player_vehicle};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    /// A 7.2 client gadget's id as the client sends it: category 4 under the client's top bit.
    const CLIENT_GADGET: u32 = 0xA030_0444;

    fn camp() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, drop_id = 3001, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 3, monster_id = {SLIME}, \
               pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }} }}\n\
             gadgets = {{ {{ config_id = 2, gadget_id = {PLAIN}, drop_id = 3002, \
               pos = {{ x = 150, y = 0, z = 152 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 12, name = \"died\", \
               event = EventType.EVENT_ANY_MONSTER_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 3 }}, gadgets = {{ 2 }}, triggers = {{ \"died\" }}, \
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

    fn kill_self_action() -> ConfigAction {
        ConfigAction {
            kind: ActionKind::KillSelf,
            type_name: ConfigTypeName("KillSelf".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::KillSelf(KillSelfParams::default()),
        }
    }

    /// Does `ability` of a parked skiff kill it when a player `away_m` off says so?
    fn is_killed_from(away_m: f32, ability: &str) -> bool {
        let data = ability_pack(&["Skiff_Normal_01"], ability, kill_self_action());
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT + Vec3::new(away_m, 0.0, 0.0));
        let spawn = VehicleSpawn {
            scene,
            owner: OWNER,
            gadget_id: SKIFF,
            pos: AT,
            rot: Vec3::ZERO,
        };
        let skiff = create_player_vehicle(&mut harness.world, spawn).unwrap();
        harness.give_hp(skiff, 1_000.0);

        let abilities = harness.world.get::<Abilities>(skiff).unwrap();
        let held = abilities
            .iter()
            .find(|instance| instance.config.name == ability)
            .unwrap()
            .id;
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: skiff,
            caster: skiff,
            target: skiff,
            ability: held,
            modifier: None,
            payload: &payload,
            sender: Some(OWNER),
        };
        kill_self(&mut harness.world, &ctx, &kill_self_action()).unwrap();
        harness.settle();

        harness.world.get::<InScene>(skiff).is_none()
    }

    #[test]
    fn a_parked_vehicle_drowns_for_a_player_beside_it_but_not_for_one_far_away() {
        assert!(is_killed_from(0.0, DROWNS));
        assert!(!is_killed_from(100.0, DROWNS));
    }

    #[test]
    fn a_vehicle_left_behind_still_goes_when_its_time_is_up() {
        assert!(is_killed_from(100.0, "Vehicle_Natsaurus_Common_01"));
    }

    #[test]
    fn a_timer_payload_keeps_the_type_and_both_bans() {
        let params = KillSelfParams {
            duration: 2.0,
            kill_self_type: KillSelfType::Disappear,
            creature_ban_drop: true,
            ban_hp_percentage_drop: true,
            ..KillSelfParams::default()
        };

        let expected = KillSelfParams {
            kill_self_type: KillSelfType::Disappear,
            ban_drop: true,
            ban_hp_percentage_drop: true,
            ..KillSelfParams::default()
        };

        assert_eq!(from_payload(to_payload(&params)), expected);
        let normal = KillSelfParams {
            kill_self_type: KillSelfType::Normal,
            ..KillSelfParams::default()
        };

        assert_eq!(from_payload(to_payload(&normal)), normal);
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
    fn a_kill_self_without_a_type_raises_any_monster_die_as_normal() {
        let (mut harness, _, monster, _) = loaded();

        let json = serde_json::json!({ "$type": "KillSelf" });
        let ActionParams::KillSelf(params) = ActionParams::parse(ActionKind::KillSelf, &json)
        else {
            panic!("a KillSelf object parses as KillSelf");
        };

        run(&mut harness, monster, params);

        assert_eq!(harness.log(), ["7 died 1 1"]);
    }

    #[test]
    fn a_ban_drop_kill_self_names_no_drop_for_the_dying_monster() {
        let (mut harness, _, monster, _) = loaded();

        let params = KillSelfParams { ban_drop: true, ..KillSelfParams::default() };
        run(&mut harness, monster, params);

        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].drop, &died[0].drop_tag, died[0].kill_drop),
            (None, &None, None)
        );
        assert!(died[0].activity_drop_owners.is_empty());
    }

    #[test]
    fn a_creature_ban_drop_kill_self_names_no_drop_either() {
        let (mut harness, _, monster, _) = loaded();

        let params = KillSelfParams {
            creature_ban_drop: true,
            ..KillSelfParams::default()
        };

        run(&mut harness, monster, params);

        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!((died[0].drop, died[0].kill_drop), (None, None));
    }

    #[test]
    fn a_ban_drop_kill_self_after_its_duration_still_bans_the_drop() {
        let (mut harness, _, monster, _) = loaded();

        let params = KillSelfParams {
            duration: 1.0,
            kill_self_type: KillSelfType::Disappear,
            ban_drop: true,
            ..KillSelfParams::default()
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

        let params = KillSelfParams { ban_drop: true, ..KillSelfParams::default() };
        run(&mut harness, gadget, params);

        let died = harness.events::<GadgetDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].drop, None);
    }

    #[test]
    fn a_ban_drop_kill_self_spares_no_drop_without_the_ban() {
        let (mut harness, _, monster, gadget) = loaded();
        harness.give_hp(gadget, 50.0);

        run(&mut harness, monster, KillSelfParams::default());
        run(&mut harness, gadget, KillSelfParams::default());

        let monster_died = harness.events::<MonsterDied>();
        assert_eq!(monster_died.len(), 1);
        assert_eq!(monster_died[0].drop, Some(DropId(3001)));
        let gadget_died = harness.events::<GadgetDied>();
        assert_eq!(gadget_died.len(), 1);
        assert_eq!(gadget_died[0].drop.map(|die| die.drop), Some(DropId(3002)));
    }

    fn slime_hp_drops(ban_hp_percentage_drop: bool) -> Vec<DropId> {
        let (mut harness, group, _, _) = loaded();
        let slime = harness.monster(group, 3).expect("spawned by the builder");
        harness.give_hp(slime, 100.0);

        let params = KillSelfParams {
            ban_hp_percentage_drop,
            ..KillSelfParams::default()
        };

        run(&mut harness, slime, params);

        assert_eq!(harness.events::<MonsterDied>().len(), 1);

        harness
            .events::<MonsterHpDropped>()
            .into_iter()
            .map(|dropped| dropped.drop)
            .collect()
    }

    #[test]
    fn a_ban_hp_percentage_drop_kill_self_rolls_no_hp_threshold_drop() {
        assert_eq!(slime_hp_drops(true), []);
    }

    #[test]
    fn a_kill_self_without_the_hp_ban_rolls_every_remaining_hp_threshold_drop() {
        assert_eq!(slime_hp_drops(false), SLIME_HP_DROPS);
    }

    #[test]
    fn kill_self_with_duration_waits_for_the_timer() {
        let (mut harness, group, monster, _) = loaded();

        let params = KillSelfParams { duration: 1.5, ..KillSelfParams::default() };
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
        harness.assert_died_then_left(id);
        assert!(harness.events::<GadgetDied>().is_empty());
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_group_gadget_that_killed_itself_stays_gone_after_its_group_reloads() {
        for gadget_id in [CRATE, PLAIN] {
            let source = format!(
                "gadgets = {{ {{ config_id = 1, gadget_id = {gadget_id}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true }} }}\n\
                 init_config = {{ suite = 1 }}\n\
                 suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
            );
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let scene = harness.big_world();
            let group = harness.load(scene, 7);
            let door = harness.gadget(group, 1).expect("spawned by the builder");
            set_state(&mut harness.world, door, GadgetState::GEAR_STOP).unwrap();

            run(&mut harness, door, KillSelfParams::default());
            unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
            harness.settle();
            let group = harness.load(scene, 7);

            assert_eq!(harness.gadget(group, 1), None, "{gadget_id}");
        }
    }

    #[test]
    fn kill_self_shows_a_loose_hp_less_gadget_dead_before_it_leaves() {
        let (mut harness, _, _, _) = loaded();
        let gadget = loose_gadget(&mut harness, PLAIN);
        let id = harness.entity_id(gadget);

        run(&mut harness, gadget, KillSelfParams::default());

        harness.assert_died_then_left(id);
        assert!(harness.events::<GadgetDied>().is_empty());
    }

    #[test]
    fn a_gadget_already_dead_is_not_shown_dead_again_as_it_leaves() {
        let (mut harness, _, _, _) = loaded();
        let gadget = loose_gadget(&mut harness, PLAIN);
        harness.give_hp(gadget, 50.0);
        harness.world.get_mut::<Life>(gadget).unwrap().state = LifeState::Dead;

        run(&mut harness, gadget, KillSelfParams::default());

        assert!(harness.sent::<LifeStateChangeNotify>().is_empty());
        assert_eq!(harness.sent::<SceneEntityDisappearNotify>().len(), 1);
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

    fn gadget_die_hook(world: &mut World, gadget: Entity) {
        let id = world.get::<InScene>(gadget).map(|at| at.id.raw());
        world
            .resource_mut::<Log>()
            .0
            .push(format!("die hook {id:?}"));
    }

    fn monster_die_hook(world: &mut World, monster: Entity, _: Option<ElementType>) {
        gadget_die_hook(world, monster);
    }

    fn loose_gadget(harness: &mut Harness, gadget_id: GadgetId) -> Entity {
        let scene = harness.big_world();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        spawn_gadget(&mut harness.world, spawn).unwrap()
    }

    #[test]
    fn kill_self_runs_a_loose_gadget_s_die_hooks_before_it_leaves() {
        let (mut harness, _, _, _) = loaded();
        let gadget = loose_gadget(&mut harness, CRATE);
        harness.give_hp(gadget, 50.0);
        let id = harness.entity_id(gadget);
        let mut hooks = harness.world.resource_mut::<GadgetDieHooks>();
        hooks.0.push(gadget_die_hook);
        harness.sent::<SceneEntityDisappearNotify>();

        run(&mut harness, gadget, KillSelfParams::default());

        assert_eq!(harness.log(), [format!("die hook {:?}", Some(id.raw()))]);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn kill_self_runs_a_monster_s_die_hooks_before_it_leaves() {
        let (mut harness, group, monster, _) = loaded();
        let id = harness.entity_id(monster);
        let mut hooks = harness.world.resource_mut::<MonsterDieHooks>();
        hooks.0.push(monster_die_hook);

        run(&mut harness, monster, KillSelfParams::default());

        assert_eq!(harness.monster(group, 1), None);
        let log = harness.log();
        let hook = format!("die hook {:?}", Some(id.raw()));
        assert!(log.contains(&hook), "{log:?}");
    }

    #[test]
    fn a_second_kill_self_in_one_chain_leaves_the_target_to_its_death() {
        let (mut harness, _, _, gadget) = loaded();
        harness.give_hp(gadget, 50.0);
        let id = harness.entity_id(gadget);
        let mut hooks = harness.world.resource_mut::<GadgetDieHooks>();
        hooks.0.push(gadget_die_hook);

        act(&mut harness, gadget, KillSelfParams::default());
        act(&mut harness, gadget, KillSelfParams::default());
        harness.settle();

        assert_eq!(harness.events::<GadgetDied>().len(), 1);
        assert_eq!(harness.log(), [format!("die hook {:?}", Some(id.raw()))]);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn the_last_group_monster_s_kill_self_clears_the_group_once() {
        let (mut harness, group, monster, _) = loaded();
        let slime = harness.monster(group, 3).expect("spawned by the builder");
        harness.give_hp(slime, 100.0);

        run(&mut harness, slime, KillSelfParams::default());
        assert!(harness.events::<GroupMonstersCleared>().is_empty());
        run(&mut harness, monster, KillSelfParams::default());

        assert_eq!(harness.events::<GroupMonstersCleared>().len(), 1);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
    }
}
