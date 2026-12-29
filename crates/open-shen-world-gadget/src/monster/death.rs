//! The monster death pipeline, whose drops the seam rolls.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_resources::{KillSelfType, key_hash};
use open_shen_types::{
    ConfigId, DropId, ElementType, EntityId, GroupId, ItemLimitType, MonsterId, Uid, Vec3,
};
use open_shen_world_ability::dynamic_value;
use open_shen_world_combat::{Blocked, CreatureDied, FightProps, HpOutcome, HpReason};
use open_shen_world_group::challenge;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::member;
use open_shen_world_group::records::{DeathKind, on_member_died, record_oneoff_death};
use open_shen_world_scene::aoi::room_of;
use open_shen_world_scene::entity::{BornPos, Transform, despawn_entities};
use open_shen_world_scene::ids::InScene;

use crate::gadget::DIE;
use crate::gadget::death::{Dying, ScriptDeath};
use crate::loot::guest_ban::{GuestBanDrop, drop_players};
use crate::loot::item_limit::death_drop;
use crate::monster::hate::{engaged_players, in_monster_scene};
use crate::monster::hp_drop::raise_hp_change;
use crate::monster::summon::on_summon_died;
use crate::monster::{
    BanExcelDrop, ClimateArea, KillScore, Monster, MonsterKind, leaving_with, summons_alive_by,
};

/// The kill event quests (`KillMonster`) and the watcher read.
///
/// Ids are 0 outside any group.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterDied {
    pub scene: Entity,
    /// Gone from the scene by `ANY_MONSTER_DIE`.
    ///
    /// Drops name it as their source.
    pub entity_id: EntityId,
    /// Where it stood, or its born position after an abyss death.
    ///
    /// The drops land here.
    pub pos: Vec3,
    pub rot: Vec3,
    /// 0 outside a room scene, as `room_of`.
    pub room: u32,
    pub killer: Option<Uid>,
    pub monster_id: MonsterId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    /// The engaged players, else the killer, else the world owner.
    pub owners: Vec<Uid>,
    /// Who rolls `drop` or `drop_tag`: `owners` less guests the script bans.
    pub script_drop_owners: Vec<Uid>,
    /// Who rolls `kill_drop`, as `script_drop_owners`.
    pub kill_drop_owners: Vec<Uid>,
    /// Who rolls the scene owner's activity drops, as `script_drop_owners`.
    ///
    /// None on a ban drop.
    pub activity_drop_owners: Vec<Uid>,
    pub kind: MonsterKind,
    /// The script's `drop_id`.
    pub drop: Option<DropId>,
    /// The script's `drop_tag`, a poly drop type's picked at death.
    ///
    /// Read only without `drop`.
    pub drop_tag: Option<String>,
    /// The item limit type `drop` or `drop_tag` counts under, `Monster::drop_limit`.
    pub drop_limit: ItemLimitType,
    pub level: u32,
    /// The excel `killDropId`, dropped on top of `drop`.
    pub kill_drop: Option<DropId>,
    /// The script's `kill_score`, 0 without one.
    pub kill_score: u32,
    /// The script's `climate_area_id`, 0 without one.
    pub climate_area: u32,
}

impl Event for MonsterDied {}

/// Raised for each of `uids`.
///
/// Never for a `Disappear`.
#[derive(Clone, Debug, PartialEq)]
pub struct BossKilledByHate {
    pub monster_id: MonsterId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    /// The engaged players and the killer, those still in the monster's scene.
    pub uids: Vec<Uid>,
}

impl Event for BossKilledByHate {}

/// Hooks run with a dying monster still in the scene, given the killing hit's element.
///
/// The script crate registers the controller's `OnDie` here.
#[derive(Resource, Default)]
pub struct MonsterDieHooks(pub Vec<fn(&mut World, Entity, Option<ElementType>)>);

/// How a monster died, as the hit context carries it into the death.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Death {
    killer: Option<Uid>,
    reason: HpReason,
    kill_self_type: KillSelfType,
    /// The death rolls none of the die drops.
    ban_drop: bool,
    hit_element: Option<ElementType>,
}

impl Death {
    pub(crate) fn by_script(killer: Option<Uid>, reason: HpReason) -> Self {
        Self {
            killer,
            reason,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: None,
        }
    }
}

/// When the steps that need the monster still there run: inline, or queued behind its effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    Now,
    Queued,
}

/// Queued behind a death's `MonsterDied`: `OnDie`, then the monster leaves.
#[derive(Debug)]
pub(crate) struct MonsterDying {
    monster: Entity,
    hit_element: Option<ElementType>,
}

impl Event for MonsterDying {
    fn subject(&self) -> Option<Entity> {
        Some(self.monster)
    }
}

/// Kills the monster: HP to zero when it has some, else the pipeline at once.
pub fn kill_monster(world: &mut World, monster: Entity, killer: Option<Uid>) {
    // The killer's player entity stands in as the source, so `CreatureDied` names its uid.
    let source = killer.and_then(|uid| world.resource::<PlayerIndex>().get(uid));
    let outcome = open_shen_world_combat::kill(world, monster, HpReason::SubScript, source);
    let death = Death::by_script(killer, HpReason::SubScript);
    match outcome {
        HpOutcome::Killed { real_delta } => die_by_script(world, monster, death, -real_delta),
        HpOutcome::Unchanged(Blocked::Dead) => {}
        _ => die(world, monster, death, Leave::Now),
    }
}

/// Kills the monster for a script, from `old_hp` to zero: the HP change, then the death.
pub(crate) fn die_by_script(world: &mut World, monster: Entity, death: Death, old_hp: f32) {
    let max_hp = world
        .get::<FightProps>(monster)
        .map_or(0.0, FightProps::max_hp);
    world.entity_mut(monster).insert(ScriptDeath);
    raise_hp_change(world, monster, (old_hp, 0.0, max_hp));

    if let Some(from) = world.get::<FromGroup>(monster).copied() {
        record_oneoff_death(world, from);
    }

    die(world, monster, death, Leave::Queued);
}

pub(crate) fn on_monster_dying(world: &mut World, dying: &MonsterDying) {
    run_die_hooks(world, dying.monster, dying.hit_element);
    let from = world.get::<FromGroup>(dying.monster).copied();
    leave(world, dying.monster, from);
}

/// A death whose queued `MonsterDying` a signal queue clear dropped.
///
/// The hit element is lost.
pub(crate) fn finish_dying(world: &mut World, monster: Entity) {
    let dying = MonsterDying { monster, hit_element: None };
    on_monster_dying(world, &dying);
}

fn run_die_hooks(world: &mut World, monster: Entity, hit_element: Option<ElementType>) {
    let hooks = world.resource::<MonsterDieHooks>().0.clone();
    for hook in hooks {
        hook(world, monster, hit_element);
    }
}

/// The death record drops, scripts and listeners read, with every drop owner resolved.
fn died_record(
    world: &mut World,
    monster: Entity,
    state: &Monster,
    in_scene: InScene,
    from: Option<FromGroup>,
    death: Death,
) -> MonsterDied {
    let Death { killer, reason, ban_drop, .. } = death;

    let mut at = world.get::<Transform>(monster).copied().unwrap_or_default();
    // An abyss death's loot drops at its born position.
    if reason == HpReason::SubAbyss
        && let Some(born) = world.get::<BornPos>(monster)
    {
        at.pos = born.0;
    }

    let owners = drop_owners(world, monster, killer);
    let script_drop_owners = drop_players(
        world,
        monster,
        GuestBanDrop::MONSTER_DIE_LUA,
        owners.clone(),
    );
    let kill_drop_owners = drop_players(
        world,
        monster,
        GuestBanDrop::MONSTER_DIE_EXCEL,
        owners.clone(),
    );
    let activity_drop_owners = if ban_drop {
        Vec::new()
    } else {
        drop_players(
            world,
            monster,
            GuestBanDrop::MONSTER_DIE_ACTIVITY,
            owners.clone(),
        )
    };

    let data = world.resource::<GameData>().0.clone();
    let value = |key: &str| dynamic_value(world, monster, key_hash(key));
    let (drop_tag, drop_limit) = death_drop(data.monster(), state, value);
    let (drop, drop_tag, kill_drop) = if ban_drop {
        (None, None, None)
    } else {
        (
            state.drop,
            drop_tag,
            kill_drop(world, monster, state.monster_id),
        )
    };

    MonsterDied {
        scene: in_scene.scene,
        entity_id: in_scene.id,
        pos: at.pos,
        rot: at.rot,
        room: room_of(world, monster),
        killer,
        monster_id: state.monster_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
        owners,
        script_drop_owners,
        kill_drop_owners,
        activity_drop_owners,
        kind: state.kind,
        drop,
        drop_tag,
        drop_limit,
        level: state.level,
        kill_drop,
        kill_score: world.get::<KillScore>(monster).map_or(0, |score| score.0),
        climate_area: world.get::<ClimateArea>(monster).map_or(0, |area| area.0),
    }
}

/// `when` says if `OnDie` and the leaving run inline or queued.
fn die(world: &mut World, monster: Entity, death: Death, when: Leave) {
    let Death { killer, reason, kill_self_type, hit_element, .. } = death;
    let (Some(state), Some(in_scene)) = (
        world.get::<Monster>(monster).cloned(),
        world.get::<InScene>(monster).copied(),
    ) else {
        return;
    };

    let from = world.get::<FromGroup>(monster).copied();
    let died = died_record(world, monster, &state, in_scene, from, death);

    crate::chest::boss::on_boss_died(world, monster, died.level, &died.owners);
    emit(world, died);
    match when {
        Leave::Now => run_die_hooks(world, monster, hit_element),
        Leave::Queued => {
            let dying = Dying::now(world);
            world.entity_mut(monster).insert(dying);
            emit(world, MonsterDying { monster, hit_element });
        }
    }

    if kill_self_type != KillSelfType::Disappear {
        let hated = BossKilledByHate {
            monster_id: state.monster_id,
            group_id: from.map_or(GroupId(0), |from| from.group_id),
            config_id: from.map_or(ConfigId(0), |from| from.config_id),
            uids: hated_by(world, monster, killer),
        };
        emit(world, hated);
    }

    kill_summons(world, monster);
    on_summon_died(world, monster);
    let event = |param2: i64| ScriptEvent {
        param1: from.map_or(0, |from| from.config_id.0.into()),
        param2,
        param3: reason.code().into(),
        param4: state.kind.code().into(),
        source_eid: Some(in_scene.id),
        ..ScriptEvent::default()
    };

    let killer_uid = killer.map_or(0, |uid| uid.0.into());
    if let Some(from) = from {
        let before = event(killer_uid);
        let target = GroupTarget::Group(from.group);
        raise(
            world,
            GroupEvent::new(EventType::MonsterDieBeforeLeaveScene, target, before),
        );
    }

    if let Some(from) = from {
        challenge::on_monster_died(world, from);
    }

    if let Some(from) = from {
        let died = ScriptEvent { uid: killer, ..event(kill_self_type.code().into()) };
        let target = GroupTarget::Group(from.group);
        raise(
            world,
            GroupEvent::new(EventType::AnyMonsterDie, target, died),
        );
    }

    // Last: it may queue the end of a challenge the death still wins.
    if when == Leave::Now {
        leave(world, monster, from);
    }
}

/// Out of the scene with its weapons, then out of its group's records and tides.
fn leave(world: &mut World, monster: Entity, from: Option<FromGroup>) {
    let leaving = leaving_with(world, monster);
    despawn_entities(world, &leaving, DIE);
    let Some(from) = from else {
        return;
    };

    // A script kill settles after its action, so a create in that action may hold the slot.
    let refilled =
        member(world, from.group, from.kind, from.config_id).is_some_and(|other| other != monster);
    let death = if refilled {
        DeathKind::Removed
    } else {
        DeathKind::Killed
    };

    on_member_died(world, monster, from, death);
}

/// World-combat's `CreatureDied`: a monster killed through its HP runs the pipeline.
pub(crate) fn on_creature_died(world: &mut World, died: &CreatureDied) {
    if world.get::<Monster>(died.entity).is_some()
        && world.get::<ScriptDeath>(died.entity).is_none()
    {
        if let Some(from) = world.get::<FromGroup>(died.entity).copied() {
            record_oneoff_death(world, from);
        }
        let death = Death {
            killer: died.killer,
            reason: died.reason,
            kill_self_type: died.kill_self_type,
            ban_drop: died.ban_drop,
            hit_element: died.hit_element,
        };
        die(world, died.entity, death, Leave::Queued);
    }
}

/// The engaged players with the killer, who counts while in the scene.
pub(crate) fn hated_by(world: &World, monster: Entity, killer: Option<Uid>) -> Vec<Uid> {
    let mut uids: BTreeSet<Uid> = engaged_players(world, monster).into_iter().collect();
    if let Some(killer) = killer.filter(|uid| in_monster_scene(world, monster, *uid)) {
        uids.insert(killer);
    }

    uids.into_iter().collect()
}

/// Kills each living summon of its owner with `CHANGE_HP_SUB_SUMMON`.
fn kill_summons(world: &mut World, summoner: Entity) {
    for summon in summons_alive_by(world, summoner) {
        open_shen_world_combat::kill(world, summon, HpReason::SubSummon, None);
    }
}

/// Lists the drop owners, standing in for the drop surround players whose range is unrecovered.
pub(crate) fn drop_owners(world: &World, monster: Entity, killer: Option<Uid>) -> Vec<Uid> {
    let engaged = hated_by(world, monster, killer);
    if !engaged.is_empty() {
        return engaged;
    }

    vec![killer.unwrap_or(world.resource::<WorldOwner>().uid)]
}

fn kill_drop(world: &World, monster: Entity, monster_id: MonsterId) -> Option<DropId> {
    if world.get::<BanExcelDrop>(monster).is_some() {
        return None;
    }
    let data = world.resource::<GameData>();
    let row = data.0.monster().monsters.get(monster_id)?;

    Some(row.kill_drop_id).filter(|drop| drop.0 != 0)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        AttackResult, CombatInvocationsNotify, CombatInvokeEntry, EvtBeingHitInfo, ForwardType,
        SceneEntityDisappearNotify, VisionType,
    };
    use open_shen_resources::{
        DropSubfieldRow, DropTables, EntitySubfieldRow, ResourcePack, SubfieldDrops,
    };
    use open_shen_world_combat::{FightProps, Life, kill};
    use open_shen_world_group::api::spawn_by_config;
    use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex, begin};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::spawn::{RemoveMode, remove_member};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::team::current_avatar;

    use super::*;
    use crate::gadget::death::{GadgetDieHooks, GadgetDied};
    use crate::loot::subfield::drop_subfield;
    use crate::monster::Summoned;
    use crate::monster::alert::MonsterAlert;
    use crate::testing::{
        GUEST, HILI, HILI_KILL_DROP, Harness, MONSTER_WEAPON, OWNER, Sequence, WEAPON_HILI, pack,
        race,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn camp(monster_id: MonsterId) -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {monster_id}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 155 }}, \
               level = 1 }} }}\n\
             triggers = {{ \
               {{ config_id = 11, name = \"before\", \
                 event = EventType.EVENT_MONSTER_DIE_BEFORE_LEAVE_SCENE, source = \"\", \
                 action = \"action_before\", trigger_count = 0 }}, \
               {{ config_id = 12, name = \"died\", event = EventType.EVENT_ANY_MONSTER_DIE, \
                 source = \"\", action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2 }}, triggers = {{ \"before\", \"died\" }}, \
               rand_weight = 100 }} }}\n\
             function action_before(context, evt) \
               Record(context, \"before \" .. evt.param1 .. \" \" .. evt.param4 .. \" \" .. evt.uid) end\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param1 .. \" \" .. evt.param2 .. \" \" .. evt.param4 \
                 .. \" \" .. evt.uid) end\n"
        )
    }

    fn loaded(monster_id: MonsterId) -> (Harness, Entity, Entity) {
        let source = camp(monster_id);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.log();

        harness.sent::<SceneEntityDisappearNotify>();
        (harness, group, monster)
    }

    #[test]
    fn a_killed_monster_raises_die_before_leave_scene_then_any_monster_die() {
        let (mut harness, _, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        assert_eq!(harness.log(), ["7 before 1 1 0", "7 died 1 0 1 0"]);
    }

    /// `HILI` drops subfield `MoraDrop` once per monster.
    fn with_mora_subfield() -> ResourcePack {
        let drops: Vec<DropSubfieldRow> =
            serde_json::from_str(r#"[{"id": 140, "maxLevel": 1000, "dropId": 21000000}]"#).unwrap();
        let entities: Vec<EntitySubfieldRow> = serde_json::from_str(&format!(
            r#"[{{"entityType": "Monster", "entityId": {HILI}, "maxCount": 1,
                  "subfields": [{{"name": "MoraDrop", "dropSubfieldId": 140}}]}}]"#
        ))
        .unwrap();
        let mut data = pack();
        data.set_drops(DropTables {
            subfields: SubfieldDrops::from_rows("Server/EntityDropSubfield.json", drops, entities)
                .unwrap(),
            ..DropTables::default()
        });

        data
    }

    /// A controller's `OnDie` in small: drop a subfield, which needs the monster in its scene.
    fn drop_on_die(world: &mut World, monster: Entity, hit_element: Option<ElementType>) {
        let dropped = drop_subfield(world, monster, "MoraDrop");
        let line = format!("hook {hit_element:?} {dropped:?}");
        world.resource_mut::<Sequence>().0.push(line);
    }

    #[test]
    fn die_hooks_run_after_the_kill_event_while_the_monster_is_in_the_scene() {
        let source = camp(HILI);
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], with_mora_subfield());
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let (hit, scripted) = (
            harness.monster(group, 1).unwrap(),
            harness.monster(group, 2).unwrap(),
        );
        harness
            .world
            .resource_mut::<MonsterDieHooks>()
            .0
            .push(drop_on_die);
        harness.settle();
        harness.sequence();
        let died = CreatureDied {
            entity: hit,
            scene,
            killer: Some(OWNER),
            killer_entity: None,
            reason: HpReason::SubAvatar,
            attack_tag: None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: Some(ElementType::Fire),
            ability: None,
        };

        on_creature_died(&mut harness.world, &died);
        harness.settle();
        kill_monster(&mut harness.world, scripted, None);
        harness.settle();

        let seen: Vec<String> = harness
            .sequence()
            .into_iter()
            .filter(|line| line != "CreatureDied")
            .collect();
        let hit_death = [
            "MonsterDied",
            "hook Some(Fire) Ok(())",
            "BossKilledByHate",
            "7 before 1 1 0",
            "7 died 1 0 1 1",
            "SubfieldDropped",
        ];
        let script_death = [
            "MonsterDied",
            "hook None Ok(())",
            "BossKilledByHate",
            "7 before 2 1 0",
            "7 died 2 0 1 0",
            "SubfieldDropped",
            "GroupMonstersCleared",
        ];
        assert_eq!(seen, [&hit_death[..], &script_death].concat());
    }

    fn config_die_hook(world: &mut World, monster: Entity, _: Option<ElementType>) {
        let config = world
            .get::<FromGroup>(monster)
            .map_or(0, |from| from.config_id.0);
        world
            .resource_mut::<Sequence>()
            .0
            .push(format!("die hook {config}"));
    }

    #[test]
    fn a_hit_killing_two_monsters_whose_first_trigger_refreshes_runs_both_deaths_once() {
        let source = camp(HILI).replace(
            "function action_died(context, evt) ",
            "function action_died(context, evt) \
               if evt.param1 == 1 then Refresh(context, 1) end ",
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let hit = [1, 2].map(|config| harness.monster(group, config).unwrap());
        let ids = hit.map(|monster| harness.entity_id(monster));
        harness
            .world
            .resource_mut::<MonsterDieHooks>()
            .0
            .push(config_die_hook);
        harness.sequence();
        harness.sent::<SceneEntityDisappearNotify>();

        for monster in hit {
            open_shen_world_combat::kill(&mut harness.world, monster, HpReason::SubAvatar, None);
        }

        harness.settle();

        let hooks: Vec<String> = harness
            .sequence()
            .into_iter()
            .filter(|line| line.starts_with("die hook"))
            .collect();
        assert_eq!(hooks, ["die hook 1", "die hook 2"]);
        let gone: Vec<(Vec<u32>, VisionType)> = harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .map(|(_, notify)| (notify.entity_list, notify.disappear_type))
            .collect();
        assert_eq!(gone, ids.map(|id| (vec![id.raw()], VisionType::DIE)));
        let respawned = [1, 2].map(|config| harness.monster(group, config));
        assert!(respawned.iter().all(Option::is_some), "{respawned:?}");
        assert_ne!(respawned, hit.map(Some));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty(), "{:?}", records.dead);
    }

    #[test]
    fn kill_self_type_reaches_any_monster_die() {
        let (mut harness, _, monster) = loaded(HILI);
        let died = CreatureDied {
            entity: monster,
            scene: harness.big_world(),
            killer: None,
            killer_entity: None,
            reason: HpReason::SubKillSelf,
            attack_tag: None,
            kill_self_type: KillSelfType::Disappear,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        on_creature_died(&mut harness.world, &died);
        harness.settle();

        assert_eq!(harness.log(), ["7 before 1 1 0", "7 died 1 2 1 0"]);
    }

    #[test]
    fn a_killed_monster_disappears_with_its_weapons_as_a_death() {
        let (mut harness, group, monster) = loaded(WEAPON_HILI);
        let id = harness.entity_id(monster).raw();
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];
        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();
        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get_entity(weapon).is_err());
        assert_eq!(harness.monster(group, 1), None);
        let gone: Vec<SceneEntityDisappearNotify> = harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .map(|(_, notify)| notify)
            .collect();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].entity_list, [id]);
        assert_eq!(gone[0].disappear_type, VisionType::DIE);
    }

    fn weapon_die_hook(world: &mut World, weapon: Entity) {
        let there = world.get::<InScene>(weapon).is_some();
        world
            .resource_mut::<Sequence>()
            .0
            .push(format!("weapon hook {there}"));
    }

    #[test]
    fn a_monster_weapon_killed_through_its_hp_dies_as_a_gadget_and_leaves_its_monster() {
        let (mut harness, _, monster) = loaded(WEAPON_HILI);
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];
        let id = harness.entity_id(weapon);
        let avatar = current_avatar(&harness.world, harness.player(OWNER)).unwrap();

        kill(
            &mut harness.world,
            weapon,
            HpReason::SubAvatar,
            Some(avatar),
        );
        harness.settle();

        assert!(harness.world.get_entity(weapon).is_err());
        let held = &harness.world.get::<Monster>(monster).unwrap().weapons;
        assert!(held.is_empty());
        assert!(harness.world.get::<InScene>(monster).is_some());
        let died = harness.events::<GadgetDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].entity_id, died[0].gadget_id, died[0].killer),
            (id, MONSTER_WEAPON, Some(OWNER))
        );
        assert_eq!(
            (died[0].group_id, died[0].config_id, died[0].drop),
            (GroupId(0), ConfigId(0), None)
        );
    }

    #[test]
    fn a_dying_weapon_keeps_its_own_leave_when_its_monster_leaves_first() {
        let (mut harness, _, monster) = loaded(WEAPON_HILI);
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];
        harness
            .world
            .resource_mut::<GadgetDieHooks>()
            .0
            .push(weapon_die_hook);

        kill(&mut harness.world, weapon, HpReason::SubAvatar, None);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();

        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get_entity(weapon).is_err());
        assert_eq!(harness.events::<GadgetDied>().len(), 1);
        let hooked: Vec<String> = harness
            .sequence()
            .into_iter()
            .filter(|line| line.starts_with("weapon hook"))
            .collect();
        assert_eq!(hooked, ["weapon hook true"]);
    }

    #[test]
    fn a_dead_weapon_whose_death_is_still_queued_outlives_its_monsters_leave() {
        let (mut harness, _, monster) = loaded(WEAPON_HILI);
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];
        let id = harness.entity_id(weapon);

        kill(&mut harness.world, weapon, HpReason::SubAvatar, None);
        let death = Death::by_script(None, HpReason::SubScript);
        die(&mut harness.world, monster, death, Leave::Now);
        harness.settle();

        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get_entity(weapon).is_err());
        let died = harness.events::<GadgetDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].entity_id, id);
    }

    #[test]
    fn a_monster_death_whose_leave_a_queue_clear_dropped_still_leaves() {
        let (mut harness, group, monster) = loaded(HILI);
        harness
            .world
            .resource_mut::<MonsterDieHooks>()
            .0
            .push(config_die_hook);

        kill_monster(&mut harness.world, monster, None);
        harness.world.resource_mut::<SignalQueue>().clear();
        harness.settle();

        assert!(harness.world.get_entity(monster).is_err());
        assert_eq!(harness.monster(group, 1), None);
        assert!(harness.sequence().contains(&"die hook 1".to_owned()));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
    }

    #[test]
    fn a_killed_monster_is_recorded_dead_and_the_kill_event_names_its_owners() {
        let (mut harness, group, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].killer, None);
        assert_eq!(died[0].owners, [OWNER]);
        assert_eq!(
            (died[0].monster_id, died[0].group_id, died[0].config_id),
            (HILI, GroupId(7), ConfigId(1))
        );
        assert_eq!(died[0].pos, AT);
    }

    #[test]
    fn a_monster_dead_in_the_abyss_drops_at_its_born_position() {
        let (mut harness, _, monster) = loaded(HILI);
        let scene = harness.world.get::<InScene>(monster).unwrap().scene;
        let moved = Transform {
            pos: AT + Vec3::new(5.0, 0.0, 0.0),
            rot: Vec3::ZERO,
        };

        harness.world.entity_mut(monster).insert(moved);
        let died = CreatureDied {
            entity: monster,
            scene,
            killer: None,
            killer_entity: None,
            reason: HpReason::SubAbyss,
            attack_tag: None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        on_creature_died(&mut harness.world, &died);
        harness.settle();

        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].pos, AT);
    }

    #[test]
    fn the_kill_event_names_the_script_drop_tag_at_the_monster_level() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 3, drop_tag = \"丘丘人\" }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        let level = harness.world.get::<Monster>(monster).unwrap().level;

        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();

        let died = harness.events::<MonsterDied>();
        assert_eq!(died[0].drop, None);
        assert_eq!(died[0].drop_tag.as_deref(), Some("丘丘人"));
        assert_eq!(died[0].drop_limit, ItemLimitType::SMALL_MONSTER_DIE);
        assert_eq!(died[0].level, level);
    }

    #[test]
    fn the_killer_owns_the_kill_and_rides_on_any_monster_die() {
        let (mut harness, _, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();
        let died = harness.events::<MonsterDied>();
        assert_eq!(
            (died[0].killer, died[0].owners.as_slice()),
            (Some(OWNER), &[OWNER][..])
        );
        let owner = OWNER.0;
        assert_eq!(
            harness.log(),
            ["7 before 1 1 0".to_owned(), format!("7 died 1 0 1 {owner}")]
        );
    }

    #[test]
    fn kill_if_alive_kills_a_group_monster_through_the_pipeline() {
        let (mut harness, group, monster) = loaded(HILI);
        remove_member(&mut harness.world, monster, RemoveMode::KillIfAlive);
        harness.settle();
        assert_eq!(harness.monster(group, 1), None);
        assert_eq!(harness.log(), ["7 before 1 1 0", "7 died 1 0 1 0"]);
        assert_eq!(harness.events::<MonsterDied>().len(), 1);
    }

    #[test]
    fn a_create_after_a_script_kill_in_one_action_is_not_recorded_dead() {
        let (mut harness, group, monster) = loaded(HILI);
        harness.give_hp(monster, 100.0);

        remove_member(&mut harness.world, monster, RemoveMode::Kill);
        let created = spawn_by_config(&mut harness.world, group, MemberKind::Monster, ConfigId(1));
        harness.settle();

        let created = created.unwrap();
        assert_ne!(created, monster);
        assert_eq!(harness.monster(group, 1), Some(created));
        assert_eq!(harness.events::<MonsterDied>().len(), 1);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(!records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
    }

    #[test]
    fn a_one_off_killed_then_created_in_one_action_stays_dead() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, isOneoff = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);

        remove_member(&mut harness.world, monster, RemoveMode::Kill);
        let created = spawn_by_config(&mut harness.world, group, MemberKind::Monster, ConfigId(1));
        harness.settle();

        assert!(created.is_err());
        assert_eq!(harness.monster(group, 1), None);
        assert_eq!(harness.events::<MonsterDied>().len(), 1);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(
            records
                .oneoff_dead
                .contains_key(&(MemberKind::Monster, ConfigId(1)))
        );
    }

    #[test]
    fn a_monster_killed_through_its_hp_dies_then_runs_the_pipeline_for_its_killer() {
        let (mut harness, group, monster) = loaded(HILI);
        let player = harness.player(OWNER);
        let avatar = current_avatar(&harness.world, player).unwrap();
        harness.give_hp(monster, 100.0);
        let id = harness.entity_id(monster);
        harness.sent_kinds();

        open_shen_world_combat::kill(
            &mut harness.world,
            monster,
            HpReason::SubAvatar,
            Some(avatar),
        );
        harness.settle();

        let kinds = harness.sent_kinds();
        let at = |kind| kinds.iter().position(|sent| *sent == kind).unwrap();
        assert!(
            at(MessageKind::LifeStateChangeNotify) < at(MessageKind::SceneEntityDisappearNotify)
        );
        assert_eq!(harness.monster(group, 1), None);
        let died = harness.events::<MonsterDied>();
        assert_eq!((died[0].killer, died[0].entity_id), (Some(OWNER), id));
        let owner = OWNER.0;
        assert_eq!(
            harness.log(),
            ["7 before 1 1 0".to_owned(), format!("7 died 1 0 1 {owner}")]
        );
    }

    #[test]
    fn a_hit_past_its_hp_kills_the_monster_and_credits_the_attacker() {
        let (mut harness, group, monster) = loaded(HILI);
        let player = harness.player(OWNER);
        let avatar = current_avatar(&harness.world, player).unwrap();
        harness.give_hp(monster, 100.0);
        let attack = AttackResult {
            attacker_id: harness.entity_id(avatar).raw(),
            defense_id: harness.entity_id(monster).raw(),
            damage: 150.0,
            ..AttackResult::default()
        };

        let entry = CombatInvokeEntry {
            combat_data: CombatData::EvtBeingHit(EvtBeingHitInfo {
                attack_result: Some(attack),
                ..EvtBeingHitInfo::default()
            }),
            forward_type: ForwardType::TO_ALL,
            ..CombatInvokeEntry::default()
        };

        let hits = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.notify(OWNER, hits);

        assert_eq!(harness.monster(group, 1), None);
        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].killer, died[0].owners.as_slice()),
            (Some(OWNER), &[OWNER][..])
        );
    }

    #[test]
    fn drop_owners_are_the_engaged_players_and_the_killer_in_the_scene() {
        let (mut harness, _, monster) = loaded(HILI);
        harness.add_guest();
        let scene = harness.big_world();
        let guest_avatar = harness.enter(GUEST, scene, AT);
        let alert = MonsterAlert(BTreeSet::from([guest_avatar]));
        harness.world.entity_mut(monster).insert(alert);

        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();

        let died = harness.events::<MonsterDied>();
        assert_eq!(died[0].owners, [OWNER, GUEST]);
    }

    #[test]
    fn the_kill_event_names_the_script_drop_and_the_excel_kill_drop() {
        let source = "monsters = { { config_id = 1, monster_id = 21010101, drop_id = 3001, \
                        pos = { x = 150, y = 0, z = 150 }, level = 1 }, \
                      { config_id = 2, monster_id = 20010101, \
                        pos = { x = 150, y = 0, z = 155 }, level = 1 } }\n\
                      init_config = { suite = 1 }\n\
                      suites = { { monsters = { 1, 2 }, rand_weight = 100 } }\n";
        let mut harness = Harness::new(&[(7, AT, source)]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let (hili, slime) = (
            harness.monster(group, 1).unwrap(),
            harness.monster(group, 2).unwrap(),
        );

        kill_monster(&mut harness.world, hili, None);
        kill_monster(&mut harness.world, slime, None);
        harness.settle();

        let died = harness.events::<MonsterDied>();
        assert_eq!(
            (died[0].drop, died[0].kill_drop),
            (Some(DropId(3001)), Some(HILI_KILL_DROP))
        );
        assert_eq!((died[1].drop, died[1].kill_drop), (None, None));
    }

    #[test]
    fn a_ban_excel_drop_monster_names_its_script_drop_but_no_kill_drop() {
        let source = "monsters = { { config_id = 1, monster_id = 21010101, drop_id = 3001, \
                        ban_excel_drop = true, pos = { x = 150, y = 0, z = 150 }, level = 1 } }\n\
                      init_config = { suite = 1 }\n\
                      suites = { { monsters = { 1 }, rand_weight = 100 } }\n";
        let mut harness = Harness::new(&[(7, AT, source)]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let hili = harness.monster(group, 1).unwrap();

        kill_monster(&mut harness.world, hili, None);
        harness.settle();

        let died = harness.events::<MonsterDied>();
        assert_eq!(
            (died[0].drop, died[0].kill_drop),
            (Some(DropId(3001)), None)
        );
    }

    #[test]
    fn a_dead_creature_that_is_no_monster_is_left_to_its_own_pipeline() {
        let (mut harness, group, _) = loaded(HILI);
        let rock = harness.world.spawn_empty().id();
        harness.give_hp(rock, 10.0);

        let died = CreatureDied {
            entity: rock,
            scene: harness.big_world(),
            killer: None,
            killer_entity: None,
            reason: HpReason::SubAvatar,
            attack_tag: None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        on_creature_died(&mut harness.world, &died);
        harness.settle();

        assert!(harness.events::<MonsterDied>().is_empty());
        assert!(harness.monster(group, 1).is_some());
    }

    #[test]
    fn a_second_kill_of_the_same_monster_does_nothing() {
        let (mut harness, _, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, None);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        assert_eq!(harness.events::<MonsterDied>().len(), 1);
        assert_eq!(harness.log().len(), 2);
    }

    #[test]
    fn a_challenge_counts_the_kill_of_the_last_member_in_sight() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ \
               {{ config_id = 11, name = \"won\", event = EventType.EVENT_CHALLENGE_SUCCESS, \
                 source = \"\", action = \"action_won\", trigger_count = 0 }}, \
               {{ config_id = 12, name = \"lost\", event = EventType.EVENT_CHALLENGE_FAIL, \
                 source = \"\", action = \"action_lost\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"won\", \"lost\" }}, \
               rand_weight = 100 }} }}\n\
             function action_won(context, evt) Record(context, \"won\") end\n\
             function action_lost(context, evt) Record(context, \"lost\") end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        let (index, id) = (ChallengeIndex(1), ChallengeId(1));
        begin(&mut harness.world, group, index, id, vec![7, 1, 0, 0]).unwrap();
        harness.settle();
        harness.log();
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        assert_eq!(harness.log(), ["7 won"]);
    }

    #[test]
    fn the_last_monster_in_sight_counts_for_a_race_even_without_hp() {
        let hili = format!("monster_id = {HILI}");
        let source = race("monsters", &hili, EventType::AnyMonsterDie);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.begin_race(group, EventType::AnyMonsterDie);

        let death = Death::by_script(None, HpReason::SubScript);
        die(&mut harness.world, monster, death, Leave::Now);
        harness.settle();

        assert_eq!(harness.log(), ["7 won"]);
    }

    #[test]
    fn every_non_disappear_death_emits_boss_killed_by_hate_with_the_engaged_players() {
        let (mut harness, _, monster) = loaded(HILI);
        harness.add_guest();
        let scene = harness.big_world();
        let guest_avatar = harness.enter(GUEST, scene, AT);
        let alert = MonsterAlert(BTreeSet::from([guest_avatar]));
        harness.world.entity_mut(monster).insert(alert);

        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();

        let hated = BossKilledByHate {
            monster_id: HILI,
            group_id: GroupId(7),
            config_id: ConfigId(1),
            uids: vec![OWNER, GUEST],
        };

        assert_eq!(harness.events::<BossKilledByHate>(), [hated]);
    }

    #[test]
    fn a_disappear_kill_emits_no_boss_killed_by_hate_but_still_drops() {
        let (mut harness, _, monster) = loaded(HILI);
        let died = CreatureDied {
            entity: monster,
            scene: harness.big_world(),
            killer: Some(OWNER),
            killer_entity: None,
            reason: HpReason::SubKillSelf,
            attack_tag: None,
            kill_self_type: KillSelfType::Disappear,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        on_creature_died(&mut harness.world, &died);
        harness.settle();

        assert!(harness.events::<BossKilledByHate>().is_empty());
        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].owners, [OWNER]);
    }

    #[test]
    fn both_death_events_carry_the_die_reason() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 155 }}, \
               level = 1 }} }}\n\
             triggers = {{ \
               {{ config_id = 11, name = \"before\", \
                 event = EventType.EVENT_MONSTER_DIE_BEFORE_LEAVE_SCENE, source = \"\", \
                 action = \"action_before\", trigger_count = 0 }}, \
               {{ config_id = 12, name = \"died\", event = EventType.EVENT_ANY_MONSTER_DIE, \
                 source = \"\", action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2 }}, triggers = {{ \"before\", \"died\" }}, \
               rand_weight = 100 }} }}\n\
             function action_before(context, evt) \
               Record(context, \"before \" .. evt.param1 .. \" \" .. evt.param3) end\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param1 .. \" \" .. evt.param3) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let (fallen, scripted) = (
            harness.monster(group, 1).unwrap(),
            harness.monster(group, 2).unwrap(),
        );
        let died = CreatureDied {
            entity: fallen,
            scene,
            killer: None,
            killer_entity: None,
            reason: HpReason::SubFall,
            attack_tag: None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        on_creature_died(&mut harness.world, &died);
        harness.settle();
        kill_monster(&mut harness.world, scripted, None);
        harness.settle();

        assert_eq!(
            harness.log(),
            ["7 before 1 5", "7 died 1 5", "7 before 2 10", "7 died 2 10"]
        );
    }

    #[test]
    fn a_script_kill_takes_a_monster_with_hp_to_zero_first() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ \
               {{ config_id = 11, name = \"hp\", \
                 event = EventType.EVENT_SPECIFIC_MONSTER_HP_CHANGE, source = \"1\", \
                 action = \"action_hp\", trigger_count = 0 }}, \
               {{ config_id = 12, name = \"died\", event = EventType.EVENT_ANY_MONSTER_DIE, \
                 source = \"\", action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"hp\", \"died\" }}, \
               rand_weight = 100 }} }}\n\
             function action_hp(context, evt) \
               Record(context, \"hp \" .. evt.param2 .. \" \" .. evt.param3) end\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param3 .. \" \" .. evt.uid) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);
        harness.log();

        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();

        let died = harness.events::<CreatureDied>();
        assert_eq!(
            (died.len(), died[0].reason, died[0].killer),
            (1, HpReason::SubScript, Some(OWNER))
        );
        assert_eq!(harness.events::<MonsterDied>()[0].killer, Some(OWNER));
        let owner = OWNER.0;
        assert_eq!(
            harness.log(),
            ["7 hp 100 0".to_owned(), format!("7 died 10 {owner}")]
        );
        assert_eq!(harness.monster(group, 1), None);
    }

    #[test]
    fn summons_living_by_their_owner_die_with_it() {
        for (alive_by_owner, survives) in [(true, false), (false, true)] {
            let (mut harness, group, summoner) = loaded(HILI);
            let summon = harness.monster(group, 2).unwrap();
            harness.give_hp(summon, 100.0);
            let link = Summoned {
                summoner,
                alive_by_owner,
                tag: 0,
                master: EntityId::from_raw(0),
                born_slot_index: 0,
            };

            harness.world.entity_mut(summon).insert(link);

            kill_monster(&mut harness.world, summoner, None);
            harness.settle();

            assert_eq!(harness.monster(group, 2).is_some(), survives);
            let reasons: Vec<HpReason> = harness
                .events::<CreatureDied>()
                .iter()
                .filter(|died| died.entity == summon)
                .map(|died| died.reason)
                .collect();
            let expected: &[HpReason] = if survives {
                &[]
            } else {
                &[HpReason::SubSummon]
            };

            assert_eq!(reasons, expected);
        }
    }

    #[test]
    fn a_group_member_leaving_with_its_summoner_leaves_the_list_and_stays_dead() {
        let (mut harness, group, summoner) = loaded(HILI);
        let summon = harness.monster(group, 2).unwrap();
        // Without HP the summon is not killed, it only leaves with the summoner.
        harness
            .world
            .entity_mut(summon)
            .remove::<(FightProps, Life)>();
        let link = Summoned {
            summoner,
            alive_by_owner: true,
            tag: 0,
            master: EntityId::from_raw(0),
            born_slot_index: 0,
        };

        harness.world.entity_mut(summon).insert(link);

        kill_monster(&mut harness.world, summoner, None);
        harness.settle();

        assert!(harness.world.get_entity(summon).is_err());
        assert_eq!(harness.monster(group, 2), None);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(2))));
    }

    #[test]
    fn drop_owners_fall_back_to_the_killer_then_the_world_owner() {
        let (mut harness, group, monster) = loaded(HILI);
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);
        let other = harness.monster(group, 2).unwrap();

        kill_monster(&mut harness.world, monster, Some(GUEST));
        kill_monster(&mut harness.world, other, None);
        harness.settle();

        let died = harness.events::<MonsterDied>();
        assert_eq!(
            (died[0].killer, died[0].owners.as_slice()),
            (Some(GUEST), &[GUEST][..])
        );
        assert_eq!(
            (died[1].killer, died[1].owners.as_slice()),
            (None, &[OWNER][..])
        );
    }

    /// A hilichurl with a script drop and the given `guest_ban_drop`, the owner in its scene.
    fn banned(ban: u32) -> (Harness, Entity) {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, drop_id = 3001, \
               guest_ban_drop = {ban}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();

        (harness, monster)
    }

    #[test]
    fn each_guest_ban_bit_keeps_its_own_death_drop_to_the_world_owner() {
        let mut owners = Vec::new();
        for ban in [0, 2, 4, 63] {
            let (mut harness, monster) = banned(ban);
            harness.add_guest();
            let scene = harness.big_world();
            let guest_avatar = harness.enter(GUEST, scene, AT);
            let alert = MonsterAlert(BTreeSet::from([guest_avatar]));
            harness.world.entity_mut(monster).insert(alert);

            kill_monster(&mut harness.world, monster, Some(OWNER));
            harness.settle();

            let died = harness.events::<MonsterDied>().remove(0);
            assert_eq!(died.owners, [OWNER, GUEST], "{ban}");
            owners.push((died.script_drop_owners, died.kill_drop_owners));
        }

        let both = vec![OWNER, GUEST];
        assert_eq!(
            owners,
            [
                (both.clone(), both.clone()),
                (vec![OWNER], both.clone()),
                (both, vec![OWNER]),
                (vec![OWNER], vec![OWNER]),
            ]
        );
    }

    #[test]
    fn the_activity_bit_keeps_the_activity_drop_to_the_world_owner() {
        let mut owners = Vec::new();
        for ban in [0, 2, 8] {
            let (mut harness, monster) = banned(ban);
            harness.add_guest();
            let scene = harness.big_world();
            let guest_avatar = harness.enter(GUEST, scene, AT);
            let alert = MonsterAlert(BTreeSet::from([guest_avatar]));
            harness.world.entity_mut(monster).insert(alert);

            kill_monster(&mut harness.world, monster, Some(OWNER));
            harness.settle();

            let died = harness.events::<MonsterDied>().remove(0);
            owners.push(died.activity_drop_owners);
        }

        let both = vec![OWNER, GUEST];
        assert_eq!(owners, [both.clone(), both, vec![OWNER]]);
    }

    #[test]
    fn a_dying_monster_names_its_script_climate_area_or_zero() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, climate_area_id = 1, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 2, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        for config in [1, 2] {
            let monster = harness.monster(group, config).unwrap();
            kill_monster(&mut harness.world, monster, Some(OWNER));
        }

        harness.settle();

        let died = harness.events::<MonsterDied>();
        let areas: Vec<_> = died.iter().map(|died| died.climate_area).collect();
        assert_eq!(areas, [1, 0]);
    }

    #[test]
    fn a_guest_killed_banned_monster_drops_for_the_idle_world_owner_beside_it() {
        let (mut harness, monster) = banned(63);
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);

        kill_monster(&mut harness.world, monster, Some(GUEST));
        harness.settle();

        let died = &harness.events::<MonsterDied>()[0];
        assert_eq!(died.owners, [GUEST]);
        assert_eq!(
            (
                died.script_drop_owners.as_slice(),
                died.kill_drop_owners.as_slice()
            ),
            (&[OWNER][..], &[OWNER][..])
        );
    }

    #[test]
    fn a_guest_banned_death_drop_with_the_world_owner_out_of_the_scene_goes_to_nobody() {
        let (mut harness, monster) = banned(63);
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);
        let owner = harness.player(OWNER);
        harness.world.entity_mut(owner).remove::<ScenePresence>();

        kill_monster(&mut harness.world, monster, Some(GUEST));
        harness.settle();

        let died = &harness.events::<MonsterDied>()[0];
        assert_eq!(died.owners, [GUEST]);
        assert_eq!(
            (died.script_drop_owners.len(), died.kill_drop_owners.len()),
            (0, 0)
        );
    }

    #[test]
    fn a_guest_ban_leaves_a_lone_world_owner_every_drop() {
        let (mut harness, monster) = banned(63);

        kill_monster(&mut harness.world, monster, None);
        harness.settle();

        let died = &harness.events::<MonsterDied>()[0];
        assert_eq!(
            (
                died.script_drop_owners.as_slice(),
                died.kill_drop_owners.as_slice()
            ),
            (&[OWNER][..], &[OWNER][..])
        );
    }
}
