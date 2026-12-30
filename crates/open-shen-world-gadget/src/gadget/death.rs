//! The gadget death pipeline, whose drop the seam rolls.

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, DropId, EntityId, GadgetId, GroupId, ItemLimitType, Uid, Vec3};
use open_shen_world_combat::{CreatureDied, HpReason};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::records::{GroupRecords, record_oneoff_death};
use open_shen_world_scene::aoi::room_of;
use open_shen_world_scene::entity::{Transform, despawn_entities};
use open_shen_world_scene::ids::{InScene, sort_by_entity_id};
use tracing::warn;

use crate::gadget::{DIE, Gadget, raise_death, record_death};
use crate::gather::Gather;
use crate::loot::guest_ban::{GuestBanDrop, drop_players};
use crate::monster::death::Death as MonsterDeath;
use crate::monster::{Monster, MonsterWeapon};

/// A gadget killed through its HP.
///
/// Ids are 0 outside any group.
#[derive(Clone, Debug, PartialEq)]
pub struct GadgetDied {
    pub scene: Entity,
    /// Still in the scene while subscribers run, gone by `ANY_GADGET_DIE`.
    ///
    /// The drop's source.
    pub entity_id: EntityId,
    pub pos: Vec3,
    pub rot: Vec3,
    /// 0 outside a room scene, as `room_of`.
    pub room: u32,
    pub killer: Option<Uid>,
    pub gadget_id: GadgetId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    /// The killer, else the world owner.
    ///
    /// The world owner alone when the script bans guests.
    pub owners: Vec<Uid>,
    /// The script's `drop_id`, rolled once under its limit type.
    pub drop: Option<DieDrop>,
    /// The killing change's ability name, for kills by a specific skill.
    pub ability: Option<String>,
}

impl Event for GadgetDied {}

/// Hooks run while a gadget killed through its HP is still there.
///
/// The script crate registers the controller's `OnDie` here.
#[derive(Resource, Default)]
pub struct GadgetDieHooks(pub Vec<fn(&mut World, Entity)>);

/// The script's nonzero `drop_id`, never on a chest.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DieDrop {
    pub drop: DropId,
    /// Resolved at spawn: the roll counts under it.
    pub item_limit: ItemLimitType,
}

/// On a script-killed gadget or monster: its death runs from the kill, so `CreatureDied` skips it.
#[derive(Component)]
pub(crate) struct ScriptDeath;

/// On a dead gadget or monster until its queued leave runs.
///
/// A group removal leaves it to that.
#[derive(Component)]
pub(crate) struct Dying {
    /// The signal queue's `clears` at the death.
    ///
    /// A later clear dropped the queued leave.
    clears: u64,
    /// Set once `finish_stranded` reran the leave, so a leave that panics runs at most twice.
    retried: bool,
}

impl Dying {
    pub(crate) fn now(world: &World) -> Self {
        let clears = world.resource::<SignalQueue>().clears();
        Self { clears, retried: false }
    }
}

/// Queued behind a death's `GadgetDied`: the steps that need the gadget there.
#[derive(Debug)]
pub(crate) struct GadgetDying(Entity);

impl Event for GadgetDying {
    fn subject(&self) -> Option<Entity> {
        Some(self.0)
    }
}

/// World-combat's `CreatureDied`: a gadget killed through its HP runs the pipeline.
pub(crate) fn on_creature_died(world: &mut World, died: &CreatureDied) {
    if world.get::<ScriptDeath>(died.entity).is_some() {
        return;
    }

    let ability = died.ability.as_ref().map(|ability| ability.name.clone());
    let Some(event) = gadget_died(world, died.entity, died.killer, died.ban_drop, ability) else {
        return;
    };

    if let Some(from) = world.get::<FromGroup>(died.entity).copied() {
        record_oneoff_death(world, from);
    }

    die(world, died.entity, event);
}

/// Kills the gadget for what a script took from `old_hp` to zero, ahead of its next step.
pub fn die_by_script(world: &mut World, gadget: Entity, reason: HpReason, old_hp: f32) {
    if world.get::<Monster>(gadget).is_some() {
        let death = MonsterDeath::by_script(None, reason);
        crate::monster::death::die_by_script(world, gadget, death, old_hp);
        return;
    }

    let Some(event) = gadget_died(world, gadget, None, false, None) else {
        return;
    };

    if let Some(from) = world.get::<FromGroup>(gadget).copied() {
        record_oneoff_death(world, from);
    }

    world.entity_mut(gadget).insert(ScriptDeath);

    die(world, gadget, event);
}

/// Runs the death in order: the drop and the quest event, `OnDie`, then the group event.
fn die(world: &mut World, gadget: Entity, event: GadgetDied) {
    let (source_eid, killer) = (event.entity_id, event.killer);
    let from = world.get::<FromGroup>(gadget).copied();

    let dying = Dying::now(world);
    world.entity_mut(gadget).insert(dying);
    emit(world, event);
    emit(world, GadgetDying(gadget));
    if let Some(from) = from {
        raise_death(world, from, Some(source_eid), killer);
    }
}

pub(crate) fn on_gadget_dying(world: &mut World, dying: &GadgetDying) {
    leave(world, dying.0);
}

/// React: reruns, once, the leave of each death whose queued one a signal queue clear dropped.
pub(crate) fn finish_stranded(world: &mut World, dying: &mut QueryState<(Entity, &Dying)>) {
    let clears = world.resource::<SignalQueue>().clears();
    let mut stranded: Vec<Entity> = dying
        .iter(world)
        .filter(|(_, dying)| dying.clears != clears)
        .map(|(entity, _)| entity)
        .collect();
    sort_by_entity_id(world, &mut stranded);

    for entity in stranded {
        let Some(mut dying) = world.get_mut::<Dying>(entity) else {
            continue;
        };

        if dying.retried {
            warn!("the leave of dead {entity} failed twice; left in place");
            world.entity_mut(entity).remove::<Dying>();
            continue;
        }

        *dying = Dying { clears, retried: true };

        if world.get::<Monster>(entity).is_some() {
            crate::monster::death::finish_dying(world, entity);
        } else {
            leave(world, entity);
        }
    }
}

fn gadget_died(
    world: &World,
    gadget: Entity,
    killer: Option<Uid>,
    ban_drop: bool,
    ability: Option<String>,
) -> Option<GadgetDied> {
    let gadget_id = match world.get::<Gadget>(gadget) {
        Some(gadget) => gadget.gadget_id,
        None => world.get::<MonsterWeapon>(gadget)?.gadget_id,
    };

    let in_scene = world.get::<InScene>(gadget).copied()?;
    let at = world.get::<Transform>(gadget).copied().unwrap_or_default();
    let from = world.get::<FromGroup>(gadget).copied();
    let owner = killer.unwrap_or(world.resource::<WorldOwner>().uid);
    let owners = drop_players(world, gadget, GuestBanDrop::GADGET_DIE_LUA, vec![owner]);

    Some(GadgetDied {
        scene: in_scene.scene,
        entity_id: in_scene.id,
        pos: at.pos,
        rot: at.rot,
        room: room_of(world, gadget),
        killer,
        gadget_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
        owners,
        drop: world.get::<DieDrop>(gadget).copied().filter(|_| !ban_drop),
        ability,
    })
}

/// `OnDie` with the gadget still there, a gather refresh, then out of the scene and its records.
fn leave(world: &mut World, gadget: Entity) {
    let from = world.get::<FromGroup>(gadget).copied();
    let hooks = world.resource::<GadgetDieHooks>().0.clone();
    for hook in hooks {
        hook(world, gadget);
    }

    // A broken gather point respawns like a picked one.
    if let Some(from) = from
        && world.get::<Gather>(gadget).is_some()
    {
        let now = world.resource::<WallClock>().now();
        if let Some(mut records) = world.get_mut::<GroupRecords>(from.group) {
            records.gather_refresh.insert(from.config_id, now);
        }
    }

    // The weapon gadget goes with its monster, flagged as dying.
    if let Some(weapon) = world.get::<MonsterWeapon>(gadget).copied()
        && let Some(mut owner) = world.get_mut::<Monster>(weapon.monster)
    {
        owner.weapons.retain(|held| *held != gadget);
    }

    despawn_entities(world, &[gadget], DIE);
    if let Some(from) = from {
        record_death(world, gadget, from);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;

    use open_shen_proto::game::{LifeStateChangeNotify, SceneEntityDisappearNotify, VisionType};
    use open_shen_resources::{ConfigAbility, Sites};
    use open_shen_types::{AbilityHash, LifeState};
    use open_shen_world_combat::{
        CreatureLevel, FightProps, HpChange, HpOutcome, HpReason, Life, change_hp, kill,
    };
    use open_shen_world_group::api::{remove_by_config, spawn_by_config};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::group::{Group, MemberKind};
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_group::spawn::{RemoveMode, remove_member};
    use open_shen_world_group::suite::{ChestRecords, add_extra_suite, set_suite};
    use open_shen_world_scene::team::current_avatar;

    use super::*;
    use crate::gather::Gathered;
    use crate::testing::{
        CRATE, GUEST, HP_CHEST, Harness, Log, ORE_VEIN, ORE_VEIN_POINT, OWNER, PLAIN, Sequence,
        race,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source(gadget: &str) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, {gadget}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param1 .. \" \" .. evt.uid) end\n"
        )
    }

    fn loaded(gadget: &str) -> (Harness, Entity, Entity) {
        let source = source(gadget);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).expect("spawned by the builder");
        harness.log();
        harness.sent::<SceneEntityDisappearNotify>();

        (harness, group, gadget)
    }

    fn crate_with_drop() -> String {
        format!("gadget_id = {CRATE}, drop_id = 1000200")
    }

    #[test]
    fn a_gadget_with_config_hp_spawns_alive_at_its_script_level() {
        let (harness, _, gadget) = loaded(&crate_with_drop());

        let props = harness.world.get::<FightProps>(gadget).unwrap();
        assert_eq!((props.cur_hp(), props.max_hp()), (100.0, 100.0));
        assert_eq!(
            harness.world.get::<Life>(gadget).map(|life| life.state),
            Some(LifeState::Alive)
        );
        assert_eq!(
            harness.world.get::<CreatureLevel>(gadget),
            Some(&CreatureLevel(1))
        );
        assert_eq!(
            harness.world.get::<DieDrop>(gadget).map(|drop| drop.drop),
            Some(DropId(1000200))
        );
    }

    #[test]
    fn a_gadget_s_die_drop_counts_under_its_drop_tag_row_else_the_scene_s_limit() {
        let cases = [
            (crate_with_drop(), ItemLimitType::DAILY_BIG_WORLD_DROP),
            (
                format!("{}, isOneoff = true", crate_with_drop()),
                ItemLimitType::ONEOFF_BIG_WORLD_DROP,
            ),
            (
                format!("{}, drop_tag = \"low chest\"", crate_with_drop()),
                ItemLimitType(19),
            ),
        ];

        for (gadget, limit) in cases {
            let (harness, _, spawned) = loaded(&gadget);
            let die_drop = harness.world.get::<DieDrop>(spawned);
            assert_eq!(
                die_drop.map(|drop| drop.item_limit),
                Some(limit),
                "{gadget}"
            );
        }
    }

    #[test]
    fn a_gadget_killed_through_its_hp_dies_for_its_killer_and_names_its_drop() {
        let (mut harness, group, gadget) = loaded(&crate_with_drop());
        let id = harness.entity_id(gadget);
        let avatar = current_avatar(&harness.world, harness.player(OWNER)).unwrap();

        kill(
            &mut harness.world,
            gadget,
            HpReason::SubAvatar,
            Some(avatar),
        );
        harness.settle();

        assert_eq!(harness.gadget(group, 1), None);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
        let died = harness.events::<GadgetDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].killer, died[0].owners.as_slice()),
            (Some(OWNER), &[OWNER][..])
        );
        assert_eq!(died[0].drop.map(|drop| drop.drop), Some(DropId(1000200)));
        assert_eq!(
            (died[0].gadget_id, died[0].group_id, died[0].config_id),
            (CRATE, GroupId(7), ConfigId(1))
        );
        assert_eq!((died[0].entity_id, died[0].pos), (id, AT));
        assert_eq!(harness.log(), [format!("7 died 1 {}", OWNER.0)]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Gadget, ConfigId(1))));
    }

    #[test]
    fn a_gadget_killed_by_an_ability_names_it_on_its_death() {
        let (mut harness, _, gadget) = loaded(&crate_with_drop());
        let name = "SceneObj_Area_Common_Property_Prop_HiliSeaLookoutShield_01";
        let ability = ConfigAbility {
            name: name.to_owned(),
            hash: AbilityHash::of(name),
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: Sites::default(),
        };

        let change = HpChange {
            ability: Some(Arc::new(ability)),
            ..HpChange::new(-100.0, HpReason::SubGear)
        };

        change_hp(&mut harness.world, gadget, change);
        harness.settle();

        let died = harness.events::<GadgetDied>();
        assert_eq!(died[0].ability.as_deref(), Some(name));
    }

    fn probe_die_hook(world: &mut World, gadget: Entity) {
        let there = world.get::<InScene>(gadget).is_some();
        world
            .resource_mut::<Log>()
            .0
            .push(format!("die hook {there}"));
    }

    #[test]
    fn die_hooks_run_while_the_dead_gadget_is_still_there() {
        let (mut harness, _, gadget) = loaded(&crate_with_drop());
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(probe_die_hook);

        kill(&mut harness.world, gadget, HpReason::SubAbility, None);
        harness.settle();

        assert_eq!(harness.log(), ["die hook true", "7 died 1 0"]);
    }

    #[test]
    fn a_script_kill_takes_a_living_gadget_through_its_hp_for_the_world_owner() {
        for mode in [RemoveMode::Kill, RemoveMode::KillIfAlive] {
            let (mut harness, group, gadget) = loaded(&crate_with_drop());

            remove_member(&mut harness.world, gadget, mode);
            harness.settle();

            assert!(harness.world.get_entity(gadget).is_err());
            assert_eq!(harness.gadget(group, 1), None);
            let died = harness.events::<GadgetDied>();
            assert_eq!(died.len(), 1, "{mode:?}");
            assert_eq!(
                (died[0].killer, died[0].owners.as_slice()),
                (None, &[OWNER][..])
            );
            assert_eq!(harness.log(), ["7 died 1 0"]);
        }
    }

    #[test]
    fn a_script_kill_of_a_gadget_without_hp_is_a_death_of_its_own() {
        let (mut harness, group, gadget) = loaded(&format!("gadget_id = {PLAIN}"));
        let entity_id = harness.world.get::<InScene>(gadget).unwrap().id.raw();

        remove_member(&mut harness.world, gadget, RemoveMode::KillIfAlive);
        harness.settle();

        assert!(harness.world.get_entity(gadget).is_err());
        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.log(), ["7 died 1 0"]);

        let states = harness.sent::<LifeStateChangeNotify>();
        let [(_, state)] = states.as_slice() else {
            panic!("one death notify expected, got {states:?}");
        };
        assert_eq!(state.entity_id, entity_id);
        assert_eq!(state.life_state, LifeState::Dead.code());
        let left = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].1.disappear_type, VisionType::DIE);
    }

    #[test]
    fn a_gadget_without_hp_that_only_leaves_dying_is_shown_dead_and_raises_nothing() {
        let (mut harness, _, gadget) = loaded(&format!("gadget_id = {PLAIN}"));
        let id = harness.entity_id(gadget);

        remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        harness.settle();

        harness.assert_died_then_left(id);
        assert!(harness.events::<GadgetDied>().is_empty());
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_gadget_whose_kill_is_refused_is_shown_dead_as_it_leaves() {
        let (mut harness, _, gadget) = loaded(&crate_with_drop());
        harness.world.entity_mut(gadget).remove::<FightProps>();
        let id = harness.entity_id(gadget);

        remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        harness.settle();

        harness.assert_died_then_left(id);
        assert!(harness.events::<GadgetDied>().is_empty());
    }

    #[test]
    fn a_gadget_without_hp_that_is_only_removed_is_not_shown_dead() {
        type Removal = fn(&mut World, Entity, Entity);

        let removals: [(Removal, VisionType); 4] = [
            (
                |world, _, gadget| remove_member(world, gadget, RemoveMode::Silent),
                VisionType::MISS,
            ),
            (
                |world, _, gadget| remove_member(world, gadget, RemoveMode::Refresh),
                VisionType::REFRESH,
            ),
            (
                |world, group, _| assert!(unload_group(world, group, UnloadReason::OutOfRange)),
                VisionType::MISS,
            ),
            (
                |world, group, _| set_suite(world, group, 2, ChestRecords::Keep).unwrap(),
                VisionType::REFRESH,
            ),
        ];

        for (remove, vision) in removals {
            let source = source(&format!("gadget_id = {PLAIN}")).replace(
                "rand_weight = 100 } }",
                "rand_weight = 100 }, { rand_weight = 1 } }",
            );
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);
            let group = harness.group(scene, 7).expect("loaded around the anchor");
            let gadget = harness.gadget(group, 1).expect("spawned by the builder");
            harness.sent::<SceneEntityDisappearNotify>();

            remove(&mut harness.world, group, gadget);
            harness.settle();

            assert!(harness.sent::<LifeStateChangeNotify>().is_empty());
            let left = harness.sent::<SceneEntityDisappearNotify>();
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].1.disappear_type, vision);
        }
    }

    #[test]
    fn a_persistent_gadget_killed_by_config_stays_dead_after_its_group_reloads() {
        for (gadget_id, killed) in [(CRATE, true), (CRATE, false), (PLAIN, true)] {
            let (mut harness, group, _) =
                loaded(&format!("gadget_id = {gadget_id}, persistent = true"));
            let config = ConfigId(1);

            if killed {
                let mode = RemoveMode::KillIfAlive;
                remove_by_config(&mut harness.world, group, MemberKind::Gadget, config, mode);
                harness.settle();
            }

            let scene = harness.world.get::<Group>(group).unwrap().key.scene;
            unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
            harness.settle();
            let group = harness.load(scene, 7);

            assert_eq!(
                harness.gadget(group, 1).is_some(),
                !killed,
                "{gadget_id} killed: {killed}"
            );
        }
    }

    #[test]
    fn a_killed_gadget_comes_back_once_its_main_suite_is_added_again() {
        for relogs in [false, true] {
            let (mut harness, mut group, killed) = loaded(&format!("gadget_id = {PLAIN}"));
            let (kind, config) = (MemberKind::Gadget, ConfigId(1));
            let mode = RemoveMode::KillIfAlive;
            remove_by_config(&mut harness.world, group, kind, config, mode);
            harness.settle();
            assert_eq!(harness.gadget(group, 1), None);

            add_extra_suite(&mut harness.world, group, 1).unwrap();
            harness.settle();
            if relogs {
                let scene = harness.world.get::<Group>(group).unwrap().key.scene;
                unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
                harness.settle();
                group = harness.load(scene, 7);
            }

            let back = harness.gadget(group, 1);
            assert!(back.is_some_and(|back| back != killed), "{relogs}");
        }
    }

    #[test]
    fn a_gadget_dying_at_a_suite_refresh_is_built_again_not_reverted() {
        let (mut harness, group, gadget) = loaded(&crate_with_drop());

        let HpOutcome::Killed { real_delta } =
            kill(&mut harness.world, gadget, HpReason::ByLua, None)
        else {
            panic!("a crate with HP dies to a kill");
        };

        die_by_script(&mut harness.world, gadget, HpReason::ByLua, -real_delta);
        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();

        assert!(harness.world.get_entity(gadget).is_err());
        let rebuilt = harness
            .gadget(group, 1)
            .expect("built again by the refresh");
        assert_ne!(rebuilt, gadget);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
    }

    #[test]
    fn a_gadget_death_whose_leave_a_queue_clear_dropped_still_leaves() {
        let (mut harness, group, gadget) = loaded(&crate_with_drop());
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(probe_die_hook);

        let HpOutcome::Killed { real_delta } =
            kill(&mut harness.world, gadget, HpReason::ByLua, None)
        else {
            panic!("a crate with HP dies to a kill");
        };

        die_by_script(&mut harness.world, gadget, HpReason::ByLua, -real_delta);
        harness.world.resource_mut::<SignalQueue>().clear();
        harness.settle();

        assert!(harness.world.get_entity(gadget).is_err());
        assert_eq!(harness.log(), ["die hook true"]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Gadget, ConfigId(1))));
    }

    fn failing_die_hook(world: &mut World, _: Entity) {
        world.resource_mut::<Log>().0.push("die hook".to_owned());
        panic!("die hook failed");
    }

    #[test]
    fn a_stranded_death_whose_retry_fails_too_is_not_retried_again() {
        let (mut harness, _, gadget) = loaded(&crate_with_drop());
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(failing_die_hook);
        let HpOutcome::Killed { real_delta } =
            kill(&mut harness.world, gadget, HpReason::ByLua, None)
        else {
            panic!("a crate with HP dies to a kill");
        };

        die_by_script(&mut harness.world, gadget, HpReason::ByLua, -real_delta);
        harness.world.resource_mut::<SignalQueue>().clear();

        let mut dying = harness.world.query::<(Entity, &Dying)>();
        for _ in 0..3 {
            let world = &mut harness.world;
            let retry = catch_unwind(AssertUnwindSafe(|| finish_stranded(world, &mut dying)));
            if retry.is_err() {
                harness.world.resource_mut::<SignalQueue>().clear();
            }
        }

        assert_eq!(harness.log(), ["die hook"]);
        assert!(harness.world.get::<Dying>(gadget).is_none());
    }

    fn sequence_die_hook(world: &mut World, _: Entity) {
        world
            .resource_mut::<Sequence>()
            .0
            .push("die hook".to_owned());
    }

    #[test]
    fn a_script_kill_runs_the_die_effects_then_on_die_then_raises_its_death() {
        let (mut harness, _, gadget) = loaded(&crate_with_drop());
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(sequence_die_hook);
        harness.sequence();

        remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        harness.settle();

        let steps = ["GadgetDied", "die hook", "7 died 1 0"];
        let sequence = harness.sequence();
        let seen: Vec<&str> = sequence
            .iter()
            .map(String::as_str)
            .filter(|step| steps.contains(step))
            .collect();
        assert_eq!(seen, steps);
    }

    #[test]
    fn a_gadget_killed_through_its_hp_runs_the_die_effects_then_on_die_then_raises_its_death() {
        let (mut harness, _, gadget) = loaded(&crate_with_drop());
        let avatar = current_avatar(&harness.world, harness.player(OWNER)).unwrap();
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(sequence_die_hook);
        harness.sequence();

        kill(
            &mut harness.world,
            gadget,
            HpReason::SubAvatar,
            Some(avatar),
        );
        harness.settle();

        let died = format!("7 died 1 {}", OWNER.0);
        let steps = ["GadgetDied", "die hook", died.as_str()];
        let sequence = harness.sequence();
        let seen: Vec<&str> = sequence
            .iter()
            .map(String::as_str)
            .filter(|step| steps.contains(step))
            .collect();
        assert_eq!(seen, steps);
    }

    #[test]
    fn a_race_counts_its_last_orb_though_its_player_then_sees_nothing_of_the_group() {
        let orb = format!("gadget_id = {CRATE}");
        let source = race("gadgets", &orb, EventType::AnyGadgetDie);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let orb = harness.gadget(group, 1).expect("spawned by the builder");
        harness.begin_race(group, EventType::AnyGadgetDie);

        kill(&mut harness.world, orb, HpReason::SubAvatar, None);
        harness.settle();

        assert_eq!(harness.log(), ["7 won"]);
    }

    fn config_die_hook(world: &mut World, gadget: Entity) {
        let config = world
            .get::<FromGroup>(gadget)
            .map_or(0, |from| from.config_id.0);
        world
            .resource_mut::<Log>()
            .0
            .push(format!("die hook {config}"));
    }

    #[test]
    fn a_hit_killing_two_one_offs_whose_first_trigger_refreshes_runs_both_deaths_once() {
        let crates = (1..=2).map(|config| {
            format!(
                "{{ config_id = {config}, gadget_id = {CRATE}, isOneoff = true, \
                   pos = {{ x = 150, y = 0, z = {} }}, level = 1 }}",
                149 + config
            )
        });

        let source = format!(
            "gadgets = {{ {} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, triggers = {{ \"died\" }}, rand_weight = 100 }}, \
               {{ triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param1) \
               if evt.param1 == 1 then Refresh(context, 2) Record(context, \"refreshed\") end end\n",
            crates.collect::<Vec<_>>().join(", ")
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let (first, second) = (
            harness.gadget(group, 1).unwrap(),
            harness.gadget(group, 2).unwrap(),
        );
        let ids = [harness.entity_id(first), harness.entity_id(second)];
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(config_die_hook);
        harness.log();
        harness.sent::<SceneEntityDisappearNotify>();

        kill(&mut harness.world, first, HpReason::SubAbility, None);
        kill(&mut harness.world, second, HpReason::SubAbility, None);
        harness.settle();

        assert_eq!(
            harness.log(),
            [
                "die hook 1",
                "7 died 1",
                "7 refreshed",
                "die hook 2",
                "7 died 2"
            ]
        );
        let gone: Vec<(Vec<u32>, VisionType)> = harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .map(|(_, notify)| (notify.entity_list, notify.disappear_type))
            .collect();
        let died = ids.map(|id| (vec![id.raw()], VisionType::DIE));
        assert_eq!(gone, died);
        assert_eq!(
            (harness.gadget(group, 1), harness.gadget(group, 2)),
            (None, None)
        );
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        let oneoff: Vec<_> = records.oneoff_dead.keys().copied().collect();
        let both = [1, 2].map(|config| (MemberKind::Gadget, ConfigId(config)));
        assert_eq!(oneoff, both);
    }

    #[test]
    fn a_gadget_script_killed_then_unloaded_at_once_still_raises_its_death_to_its_group() {
        let (mut harness, group, gadget) = loaded(&crate_with_drop());

        remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        assert_eq!(harness.events::<GadgetDied>().len(), 1);
        assert_eq!(harness.log(), ["7 died 1 0"]);
    }

    #[test]
    fn a_group_gadget_spawns_at_the_world_level_adjusted_level() {
        let source = source(&crate_with_drop());
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let player = harness.player(OWNER);
        harness.world.entity_mut(player).insert(WorldLevel(8));
        let scene = harness.big_world();

        harness.enter(OWNER, scene, AT);

        let group = harness.group(scene, 7).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();
        assert_eq!(
            harness.world.get::<CreatureLevel>(gadget),
            Some(&CreatureLevel(75))
        );
    }

    #[test]
    fn a_create_after_a_script_kill_in_one_action_is_not_recorded_dead() {
        let (mut harness, group, gadget) = loaded(&crate_with_drop());

        remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        let created = spawn_by_config(&mut harness.world, group, MemberKind::Gadget, ConfigId(1));
        harness.settle();

        let created = created.unwrap();
        assert_ne!(created, gadget);
        assert_eq!(harness.gadget(group, 1), Some(created));
        assert_eq!(harness.events::<GadgetDied>().len(), 1);
        assert_eq!(harness.log(), ["7 died 1 0"]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(!records.dead.contains(&(MemberKind::Gadget, ConfigId(1))));
    }

    #[test]
    fn a_one_off_killed_then_created_in_one_action_stays_dead() {
        let (mut harness, group, gadget) =
            loaded(&format!("{}, isOneoff = true", crate_with_drop()));

        remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        let created = spawn_by_config(&mut harness.world, group, MemberKind::Gadget, ConfigId(1));
        harness.settle();

        assert!(created.is_err());
        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.events::<GadgetDied>().len(), 1);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(
            records
                .oneoff_dead
                .contains_key(&(MemberKind::Gadget, ConfigId(1)))
        );
    }

    #[test]
    fn a_chest_killed_through_its_hp_names_no_drop() {
        let (mut harness, _, gadget) =
            loaded(&format!("gadget_id = {HP_CHEST}, drop_id = 1000200"));

        kill(&mut harness.world, gadget, HpReason::SubScript, None);
        harness.settle();

        let died = harness.events::<GadgetDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].drop, None);
    }

    #[test]
    fn a_broken_gather_gadget_waits_for_its_refresh() {
        let (mut harness, group, gadget) = loaded(&format!(
            "gadget_id = {ORE_VEIN}, point_type = {ORE_VEIN_POINT}"
        ));
        assert!(harness.world.get::<FightProps>(gadget).is_some());

        kill(&mut harness.world, gadget, HpReason::SubScript, None);
        harness.settle();

        let from = harness.world.get::<FromGroup>(gadget).copied();
        assert!(from.is_none(), "gone from the scene");
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.gather_refresh.contains_key(&ConfigId(1)));
        assert_eq!(harness.events::<GadgetDied>()[0].drop, None);
    }

    #[test]
    fn a_gather_gadget_mined_by_an_avatar_is_no_gather() {
        let (mut harness, _, gadget) = loaded(&format!(
            "gadget_id = {ORE_VEIN}, point_type = {ORE_VEIN_POINT}"
        ));
        let avatar = current_avatar(&harness.world, harness.player(OWNER)).unwrap();

        kill(
            &mut harness.world,
            gadget,
            HpReason::SubAvatar,
            Some(avatar),
        );
        harness.settle();

        assert_eq!(harness.events::<GadgetDied>().len(), 1);
        assert!(harness.events::<Gathered>().is_empty());
    }

    #[test]
    fn a_guest_banned_gadget_drop_goes_to_the_world_owner_only() {
        let mut owners = Vec::new();
        for (ban, killer) in [(1, OWNER), (1, GUEST), (2, GUEST)] {
            let script = format!("{}, guest_ban_drop = {ban}", crate_with_drop());
            let (mut harness, _, gadget) = loaded(&script);
            harness.add_guest();
            let scene = harness.big_world();
            harness.enter(GUEST, scene, AT);
            let avatar = current_avatar(&harness.world, harness.player(killer)).unwrap();

            kill(
                &mut harness.world,
                gadget,
                HpReason::SubAvatar,
                Some(avatar),
            );
            harness.settle();

            owners.push(harness.events::<GadgetDied>()[0].owners.clone());
        }

        assert_eq!(owners, [[OWNER], [OWNER], [GUEST]]);
    }
}
