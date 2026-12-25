//! A boss's chest each qualified player claims once, in a dungeon too.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{BossChestConfig, GadgetScript};
use open_shen_proto::game::{
    BossChestActivateNotify, BossChestInfo, Retcode, SceneEntityInfo, scene_entity_info,
    scene_gadget_info,
};
use open_shen_types::{
    ConfigId, DropId, DungeonId, GroupId, ItemLimitType, SceneId, Uid, UnixMillis,
};
use open_shen_world_group::group::{FromGroup, Group, MemberKind};
use open_shen_world_group::member;
use open_shen_world_group::suite::{ChestRecords, RefreshRequest, SuiteRef, refresh};
use open_shen_world_group::world_boss::{WorldBossConfig, WorldBossRules, count_reload_from};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::{InScene, entity_id_order};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use tracing::{debug, warn};

use crate::chest::blossom::guest_below_host;
use crate::chest::{self, Chest};
use crate::gadget::consts::GadgetState;
use crate::gadget::state::{set_state, write_interactable};
use crate::gadget::{GadgetStateComp, Interactable, leave_dead, now_s, report_death};
use crate::interact::{InteractReward, ItemLimit, is_guest};

/// A `life_time` of 0 gets a week.
const DEFAULT_LIFE_S: u32 = 604_800;

/// A stored death no older than this many scene seconds is taken.
const DEATH_WINDOW_S: u32 = 300;

/// On a script boss chest.
///
/// `dead_time` 0 until its boss died.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct BossChest {
    pub qualify: BTreeSet<Uid>,
    pub remain: BTreeSet<Uid>,
    /// Unix seconds.
    pub dead_time: u32,
    pub dead_level: u32,
}

/// Bosses dead before their chest, by monster config id.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct BossDeaths(pub(crate) BTreeMap<ConfigId, BossDeath>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BossDeath {
    pub(crate) scene_s: u32,
    pub(crate) level: u32,
    pub(crate) surround: Vec<Uid>,
}

/// What the seam needs after `check`: the cost, the take limit and the roll at the dead level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BossChestClaim {
    pub gadget: Entity,
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    /// The script's `resin`, before any weekly boss discount.
    pub resin: u32,
    pub take_num: u32,
    /// `None` fails the roll.
    pub drop: Option<(DropId, u32)>,
    /// Takes count per dungeon serial in a dungeon, else per chest.
    pub dungeon: Option<DungeonId>,
    /// The roll's limit: `Chest::item_limit`, or a fallback drop row's source type.
    pub item_limit: ItemLimitType,
}

pub fn is_boss_chest(world: &World, gadget: Entity) -> bool {
    world.get::<BossChest>(gadget).is_some()
}

/// The gadget builder's half of the start, before the appear: saved, or a stored death.
pub(crate) fn prepare(
    world: &mut World,
    group: Entity,
    scene: Entity,
    script: &GadgetScript,
    saved: Option<BossChest>,
) -> Option<BossChest> {
    let config = script.boss_chest?;
    if let Some(saved) = saved.filter(|saved| saved.dead_time != 0) {
        return Some(saved);
    }

    let mut chest = BossChest::default();
    let boss = member(world, group, MemberKind::Monster, config.monster_config_id);
    if boss.is_some_and(|boss| crate::is_alive(world, boss)) {
        return Some(chest);
    }

    let death = world
        .get_mut::<BossDeaths>(group)
        .filter(|deaths| deaths.0.contains_key(&config.monster_config_id))
        .and_then(|mut deaths| deaths.0.remove(&config.monster_config_id));
    let Some(death) = death else {
        return Some(chest);
    };

    let fresh = scene_s(world, scene).saturating_sub(death.scene_s) <= DEATH_WINDOW_S;
    if fresh && !death.surround.is_empty() {
        let owner = scene_owner(world, scene);
        activate(&mut chest, &death, owner, config, now_s(world));
    }

    Some(chest)
}

/// Drops the group's pending boss deaths, which a load and a suite refresh clean too.
pub(crate) fn forget_deaths(world: &mut World, group: Entity) {
    world.entity_mut(group).remove::<BossDeaths>();
}

/// Starts a timed chest's countdown, after the spawn.
pub(crate) fn start(world: &mut World, gadget: Entity) {
    let dead_time = world
        .get::<BossChest>(gadget)
        .map_or(0, |chest| chest.dead_time);
    if dead_time != 0 {
        start_life_timer(world, gadget, dead_time);
    }
}

/// A timed chest keeps the life it had left, so a reload's `start` does not add the rewind.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    if back == 0 {
        return;
    }

    let mut chests = world.query::<(Entity, &mut BossChest)>();
    let mut timed = Vec::new();
    for (gadget, mut chest) in chests.iter_mut(world) {
        if chest.dead_time != 0 {
            chest.dead_time = chest.dead_time.saturating_sub(back);
            timed.push((gadget, chest.dead_time));
        }
    }

    // Equal deadlines fire in timer id order, which these schedules hand out.
    timed.sort_unstable_by_key(|&(gadget, _)| entity_id_order(world, gadget));

    for (gadget, dead_time) in timed {
        start_life_timer(world, gadget, dead_time);
    }
}

/// The boss half of the drop, while the monster is still its group's member.
pub(crate) fn on_boss_died(world: &mut World, monster: Entity, level: u32, surround: &[Uid]) {
    let (Some(from), Some(in_scene)) = (
        world.get::<FromGroup>(monster).copied(),
        world.get::<InScene>(monster).copied(),
    ) else {
        return;
    };

    let Some(group) = world.get::<Group>(from.group) else {
        return;
    };

    let chest = group.script.gadgets.iter().find_map(|gadget| {
        let config = gadget.boss_chest?;
        (config.monster_config_id == from.config_id).then_some((gadget.config_id, config))
    });

    let Some((chest_config_id, config)) = chest else {
        return;
    };

    let death = BossDeath {
        scene_s: scene_s(world, in_scene.scene),
        level,
        surround: surround.to_vec(),
    };

    let now = world.resource::<WallClock>().now();
    count_reload_from(world, from.group, now);

    match member(world, from.group, MemberKind::Gadget, chest_config_id) {
        Some(gadget) => activate_live(world, gadget, &death, config),
        None => {
            let mut entity = world.entity_mut(from.group);
            let mut deaths = entity.entry::<BossDeaths>().or_default().into_mut();
            deaths.0.insert(from.config_id, death);
        }
    }
}

/// A gadget without the component is ignored.
fn activate_live(world: &mut World, gadget: Entity, death: &BossDeath, config: BossChestConfig) {
    let owner = world
        .get::<InScene>(gadget)
        .map_or(Uid(0), |in_scene| scene_owner(world, in_scene.scene));
    let now = now_s(world);
    let Some(mut chest) = world.get_mut::<BossChest>(gadget) else {
        return;
    };

    if !chest.qualify.is_empty() || chest.dead_time != 0 {
        warn!("boss chest {gadget} already active, a second boss death ignored");
        return;
    }

    activate(&mut chest, death, owner, config, now);
    let (dead_time, qualify) = (chest.dead_time, chest.qualify.clone());
    start_life_timer(world, gadget, dead_time);

    let Some(entity_id) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };

    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    let notify = BossChestActivateNotify {
        entity_id: entity_id.raw(),
        qualify_uid_list: qualify.iter().map(|uid| uid.0).collect(),
        ..BossChestActivateNotify::default()
    };

    send(world, Recipient::Players(viewers), notify);
}

/// The surround and the scene owner qualify until `dead_time`.
fn activate(
    chest: &mut BossChest,
    death: &BossDeath,
    owner: Uid,
    config: BossChestConfig,
    now: u32,
) {
    let life = match config.life_time_s {
        0 => DEFAULT_LIFE_S,
        life => life,
    };

    chest.dead_level = death.level;
    chest.qualify = death.surround.iter().copied().chain([owner]).collect();
    chest.remain = chest.qualify.clone();
    chest.dead_time = now.saturating_add(life);
}

/// Checks a claim up to the take count, which the game seam checks.
pub fn check(world: &World, player: Entity, gadget: Entity) -> Result<BossChestClaim, Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let chest = world.get::<BossChest>(gadget).ok_or(Retcode::FAIL)?;
    let state = world
        .get::<GadgetStateComp>(gadget)
        .map_or(GadgetState::DEFAULT, |state| state.0);
    if state != GadgetState::DEFAULT && state != GadgetState::CHEST_OPENED {
        return Err(Retcode::CHEST_IS_LOCKED);
    }

    if chest.dead_time == 0 {
        return Err(Retcode::CHEST_IS_LOCKED);
    }

    if now_s(world) >= chest.dead_time {
        return Err(Retcode::BOSS_CHEST_LIFE_TIME_OVER);
    }

    let from = world.get::<FromGroup>(gadget).ok_or(Retcode::FAIL)?;
    let group = world.get::<Group>(from.group).ok_or(Retcode::FAIL)?;
    let dungeon = chest_dungeon(world, gadget);
    if dungeon.is_none() && is_guest(world, uid) && guest_below_host(world, player) {
        return Err(Retcode::BOSS_CHEST_GUEST_WORLD_LEVEL);
    }

    if !chest.qualify.contains(&uid) {
        return Err(Retcode::BOSS_CHEST_NO_QUALIFICATION);
    }

    if !chest.remain.contains(&uid) {
        return Err(Retcode::BOSS_CHEST_HAS_TAKEN);
    }

    // A dungeon scene no dungeon runs in (a GM jump) has no serial: 811, not a count.
    if dungeon.is_none() && group.scene_kind == SceneKind::Dungeon {
        return Err(Retcode::BOSS_CHEST_WEEK_NUM_LIMIT);
    }

    let config = config_of(group, from.config_id).ok_or(Retcode::FAIL)?;
    let roll = dead_level_drop(world, gadget, chest.dead_level);

    Ok(BossChestClaim {
        gadget,
        uid,
        scene_id: group.scene_id,
        group_id: from.group_id,
        config_id: from.config_id,
        resin: config.resin,
        take_num: config.take_num,
        drop: roll.map(|(drop, count, _)| (drop, count)),
        dungeon,
        item_limit: roll.map_or(ItemLimitType::NONE, |(_, _, limit)| limit),
    })
}

/// The dungeon id of the chest's scene, through the dungeon hook.
pub fn chest_dungeon(world: &World, gadget: Entity) -> Option<DungeonId> {
    let scene = world.get::<InScene>(gadget)?.scene;
    let hooks = &world.resource::<InfoHooks>().dungeon_id;

    hooks.iter().find_map(|dungeon_id| dungeon_id(world, scene))
}

/// The drop at the boss's dead level, a missing one falling back at that level too.
fn dead_level_drop(
    world: &World,
    gadget: Entity,
    dead_level: u32,
) -> Option<(DropId, u32, ItemLimitType)> {
    let chest = world.get::<Chest>(gadget)?;
    let at_dead_level = Chest { level: dead_level, ..chest.clone() };
    let data = &world.resource::<GameData>().0;
    match chest::reward(&at_dead_level, dead_level, data.drops()) {
        Ok(InteractReward::Drop { drop, count, owner_items: ItemLimit::Chest(limit) }) => {
            Some((drop, count, limit))
        }
        _ => None,
    }
}

/// Applies a claim after the items: the claim, state 102, and the last one out destroys it.
pub fn apply(world: &mut World, claim: &BossChestClaim) {
    let Some(mut chest) = world.get_mut::<BossChest>(claim.gadget) else {
        return;
    };

    chest.remain.remove(&claim.uid);
    let everyone_claimed = chest.remain.is_empty();
    if let Err(error) = set_state(world, claim.gadget, GadgetState::CHEST_OPENED) {
        warn!("boss chest {} not set opened: {error}", claim.gadget);
    }

    if everyone_claimed {
        destroy(world, claim.gadget);
    } else if claim.dungeon.is_none() {
        cut_coop_life(world, claim);
    }
}

/// The rest of the party gets the client's countdown to claim, so the boss is back sooner.
fn cut_coop_life(world: &mut World, claim: &BossChestClaim) {
    let Some(rules) = world_boss_rules(world).filter(|rules| rules.covers_resin(claim.resin))
    else {
        return;
    };

    let coop_life = u32::try_from(rules.coop_life.as_secs()).unwrap_or(u32::MAX);
    let ends = now_s(world).saturating_add(coop_life);
    let Some(mut chest) = world.get_mut::<BossChest>(claim.gadget) else {
        return;
    };

    if ends < chest.dead_time {
        chest.dead_time = ends;
        start_life_timer(world, claim.gadget, ends);
    }
}

fn world_boss_rules(world: &World) -> Option<WorldBossRules> {
    WorldBossRules::from_consts(&world.resource::<GameData>().0.item().const_values)
}

/// A timer of an older `dead_time` finds another and does nothing.
fn start_life_timer(world: &mut World, gadget: Entity, dead_time: u32) {
    // A reload must not refresh the group from under a blossom nobody claimed yet.
    if let Some(from) = world.get::<FromGroup>(gadget).copied() {
        let ends = UnixMillis(u64::from(dead_time) * 1000);
        count_reload_from(world, from.group, ends);
    }

    let life = dead_time.saturating_sub(now_s(world)).max(1);
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(life.into()),
        repeat: Repeat::Once,
        owner: gadget,
        callback: on_life_over,
        payload: dead_time.into(),
    };
    if let Err(error) = schedule(world, timer) {
        warn!("boss chest {gadget} life timer not started: {error}");
    }
}

fn on_life_over(world: &mut World, fired: Fired) {
    let due = world
        .get::<BossChest>(fired.owner)
        .is_some_and(|chest| u64::from(chest.dead_time) == fired.payload);
    if due {
        destroy(world, fired.owner);
    }
}

/// Destroys the chest: interact off, then dead and gone with `VISION_DIE`.
fn destroy(world: &mut World, gadget: Entity) {
    let Some(source_eid) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };

    write_interactable(world, gadget, Interactable::Disabled);
    if let Some(from) = world.get::<FromGroup>(gadget).copied() {
        report_death(world, gadget, from, Some(source_eid), None);
        let now = world.resource::<WallClock>().now();
        count_reload_from(world, from.group, now);
        bring_boss_back(world, from.group);
    }

    leave_dead(world, gadget);
}

/// A group that unloads first loses the timer, and refreshes on its next load instead.
fn bring_boss_back(world: &mut World, group: Entity) {
    let is_world_boss = world.get::<Group>(group).is_some_and(|held| {
        held.scene_kind == SceneKind::BigWorld
            && world_boss_rules(world).is_some_and(|rules| rules.covers(&held.script))
    });
    if !is_world_boss {
        return;
    }

    let config = world
        .get_resource::<WorldBossConfig>()
        .copied()
        .unwrap_or_default();
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay: config.respawn_after,
        repeat: Repeat::Once,
        owner: group,
        callback: on_boss_due,
        payload: 0,
    };
    if let Err(error) = schedule(world, timer) {
        warn!("the boss of group {group} is back only after a reload: {error}");
    }
}

/// A boss of several forms never takes the same one twice in a row.
fn on_boss_due(world: &mut World, fired: Fired) {
    let request = RefreshRequest {
        suite: SuiteRef::Next,
        exclude_current: true,
        chest_records: ChestRecords::Clear,
    };
    if let Err(error) = refresh(world, fired.owner, request) {
        debug!("the boss of group {} is not back: {error}", fired.owner);
    }
}

/// Runs after the gadget's own info, without discounts.
pub(crate) fn boss_chest_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(chest) = world.get::<BossChest>(entity) else {
        return;
    };

    let Some(config) = config_of_gadget(world, entity) else {
        debug!("boss chest {entity} has no script boss_chest");
        return;
    };

    let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity else {
        return;
    };

    let uids = |set: &BTreeSet<Uid>| set.iter().map(|uid| uid.0).collect();
    let content = BossChestInfo {
        monster_config_id: config.monster_config_id.0,
        resin: config.resin,
        remain_uid_list: uids(&chest.remain),
        qualify_uid_list: uids(&chest.qualify),
        ..BossChestInfo::default()
    };

    gadget.content = Some(scene_gadget_info::Content::BossChest(content));
}

fn config_of(group: &Group, config_id: ConfigId) -> Option<BossChestConfig> {
    group
        .script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == config_id)?
        .boss_chest
}

/// The group script's `boss_chest` table of a member gadget.
pub fn config_of_gadget(world: &World, gadget: Entity) -> Option<BossChestConfig> {
    let from = world.get::<FromGroup>(gadget)?;
    config_of(world.get::<Group>(from.group)?, from.config_id)
}

fn scene_owner(world: &World, scene: Entity) -> Uid {
    world
        .get::<SceneRoot>(scene)
        .map_or(Uid(0), |root| root.owner)
}

/// The scene time in seconds.
fn scene_s(world: &World, scene: Entity) -> u32 {
    let ms = world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms);
    u32::try_from(ms / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Recipient;
    use open_shen_proto::game::SceneEntityAppearNotify;
    use open_shen_types::Vec3;
    use open_shen_world_group::load::{GroupLoadHooks, UnloadReason, unload_group};
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::spawn_by_config;
    use open_shen_world_group::suite::{ChestRecords, SuiteState, set_suite};
    use open_shen_world_scene::world::{WorldMode, set_mode};

    use super::*;
    use crate::monster::Monster;
    use crate::monster::death::kill_monster;
    use crate::testing::{CHEST, GUEST, HILI, Harness, OWNER};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const DUNGEON: DungeonId = DungeonId(103);
    const BOSS: ConfigId = ConfigId(101);
    const CHEST_CONFIG: ConfigId = ConfigId(1);

    /// Suite 1 holds the boss alone, suite 2 the boss and its chest.
    fn source() -> String {
        source_with("drop_tag = \"low chest\"", 40)
    }

    fn source_with(drop: &str, resin: u32) -> String {
        format!(
            "monsters = {{ {{ config_id = 101, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 155 }}, level = 6 }} }}\n\
             gadgets = {{ {{ config_id = 1, gadget_id = {CHEST}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, {drop}, \
               boss_chest = {{ monster_config_id = 101, resin = {resin}, life_time = 1800, \
                 take_num = 1 }} }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 101 }}, triggers = {{ \"died\" }}, rand_weight = 100 }}, \
               {{ monsters = {{ 101 }}, gadgets = {{ 1 }}, triggers = {{ \"died\" }}, \
                 rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        )
    }

    fn harness() -> (Harness, Entity) {
        harness_with(&source())
    }

    fn harness_with(source: &str) -> (Harness, Entity) {
        let mut harness = Harness::new(&[(7, AT, source)]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        harness.log();
        harness.sent_kinds();

        (harness, group)
    }

    fn kill_boss(harness: &mut Harness, group: Entity) -> u32 {
        let boss = harness.monster(group, BOSS.0).expect("the boss is up");
        let level = harness.world.get::<Monster>(boss).unwrap().level;
        kill_monster(&mut harness.world, boss, Some(OWNER));
        harness.settle();

        level
    }

    fn spawn_chest(harness: &mut Harness, group: Entity) -> Entity {
        let chest = spawn_by_config(&mut harness.world, group, MemberKind::Gadget, CHEST_CONFIG);
        harness.settle();

        chest.unwrap()
    }

    /// The boss killed, then its chest made, as a 7.2 `ANY_MONSTER_DIE` trigger does.
    fn activated() -> (Harness, Entity) {
        let (mut harness, group) = harness();
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);
        harness.sent_kinds();

        (harness, gadget)
    }

    fn claim(harness: &mut Harness, uid: Uid, gadget: Entity) {
        let claim = try_check(harness, uid, gadget).unwrap();
        apply(&mut harness.world, &claim);
        harness.settle();
    }

    #[test]
    fn a_world_boss_is_back_on_the_spot_soon_after_its_blossom_is_claimed() {
        let (mut harness, group) = harness();
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);

        claim(&mut harness, OWNER, gadget);
        assert_eq!(harness.monster(group, BOSS.0), None);
        harness.advance(WorldBossConfig::default().respawn_after);

        assert!(harness.monster(group, BOSS.0).is_some());
    }

    #[test]
    fn a_world_boss_of_two_forms_changes_form_each_time_it_is_back() {
        let two_forms = source()
            .replace(
                "init_config = { suite = 1 }",
                "init_config = { suite = 1, rand_suite = true }",
            )
            .replace("gadgets = { 1 }, ", "");
        let (mut harness, group) = harness_with(&two_forms);
        let form = |harness: &Harness| harness.world.get::<SuiteState>(group).unwrap().main;

        for _ in 0..8 {
            let before = form(&harness);
            kill_boss(&mut harness, group);
            let gadget = spawn_chest(&mut harness, group);
            claim(&mut harness, OWNER, gadget);
            harness.advance(WorldBossConfig::default().respawn_after);

            assert_ne!(form(&harness), before);
        }
    }

    #[test]
    fn an_unclaimed_world_boss_is_back_once_its_blossom_withers() {
        let (mut harness, group) = harness();
        kill_boss(&mut harness, group);
        spawn_chest(&mut harness, group);

        harness.advance(Duration::from_secs(1799));
        assert_eq!(harness.monster(group, BOSS.0), None);
        harness.advance(Duration::from_secs(1) + WorldBossConfig::default().respawn_after);

        assert!(harness.monster(group, BOSS.0).is_some());
    }

    #[test]
    fn a_reload_brings_a_world_boss_back_only_once_its_blossom_is_gone() {
        let (mut harness, group) = harness();
        let boss = harness.monster(group, BOSS.0).unwrap();
        let scene = harness.world.get::<InScene>(boss).unwrap().scene;
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);
        let reload = |harness: &mut Harness, away: Duration| {
            let later = harness
                .world
                .resource::<WallClock>()
                .now()
                .saturating_add(away);
            harness.world.resource_mut::<WallClock>().set(later);
            let group = harness.group(scene, 7).unwrap();
            unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
            harness.settle();
            harness.load(scene, 7)
        };

        let group = reload(&mut harness, Duration::from_secs(60));
        assert_eq!(harness.monster(group, BOSS.0), None);
        let blossom = harness.gadget(group, CHEST_CONFIG.0).unwrap();
        assert_ne!(blossom, gadget);

        claim(&mut harness, OWNER, blossom);
        let group = reload(&mut harness, Duration::from_secs(10));
        assert!(harness.monster(group, BOSS.0).is_some());
    }

    #[test]
    fn a_weekly_boss_does_not_come_back_with_its_blossom() {
        let (mut harness, group) = harness_with(&source_with("drop_tag = \"low chest\"", 60));
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);

        claim(&mut harness, OWNER, gadget);
        harness.advance(Duration::from_secs(60));

        assert_eq!(harness.monster(group, BOSS.0), None);
    }

    #[test]
    fn a_first_co_op_claim_leaves_the_others_the_clients_countdown() {
        let (mut harness, group) = harness();
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);
        edit(&mut harness, gadget, |chest| {
            chest.qualify.insert(GUEST);
            chest.remain.insert(GUEST);
        });

        claim(&mut harness, OWNER, gadget);

        assert_eq!(chest(&harness, gadget).dead_time, now_s(&harness) + 10);
    }

    fn now_s(harness: &Harness) -> u32 {
        u32::try_from(harness.world.resource::<WallClock>().now().0 / 1000).unwrap()
    }

    fn chest(harness: &Harness, gadget: Entity) -> BossChest {
        harness.world.get::<BossChest>(gadget).unwrap().clone()
    }

    fn edit(harness: &mut Harness, gadget: Entity, change: impl FnOnce(&mut BossChest)) {
        change(&mut harness.world.get_mut::<BossChest>(gadget).unwrap());
    }

    fn try_check(harness: &Harness, uid: Uid, gadget: Entity) -> Result<BossChestClaim, Retcode> {
        check(&harness.world, harness.player(uid), gadget)
    }

    /// The group as a dungeon scene's, whose instance answers the dungeon hook with `DUNGEON`.
    fn in_dungeon(harness: &mut Harness, group: Entity) {
        harness.world.get_mut::<Group>(group).unwrap().scene_kind = SceneKind::Dungeon;
        let hooks = &mut harness.world.resource_mut::<InfoHooks>().dungeon_id;
        hooks.push(|_, _| Some(DUNGEON));
    }

    #[test]
    fn a_chest_in_a_dungeon_group_activates_and_its_claim_names_the_dungeon() {
        let (mut harness, group) = harness();
        in_dungeon(&mut harness, group);
        kill_boss(&mut harness, group);

        let gadget = spawn_chest(&mut harness, group);

        assert_eq!(chest(&harness, gadget).qualify, BTreeSet::from([OWNER]));
        let claim = try_check(&harness, OWNER, gadget).unwrap();
        assert_eq!(claim.dungeon, Some(DUNGEON));
    }

    #[test]
    fn a_qualified_guest_below_the_hosts_world_level_claims_in_a_dungeon() {
        let (mut harness, group) = harness();
        in_dungeon(&mut harness, group);
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);
        harness.add_guest();
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        harness.enter(GUEST, scene, AT);
        let (owner, guest) = (harness.player(OWNER), harness.player(GUEST));
        harness.world.entity_mut(owner).insert(WorldLevel(5));
        harness.world.entity_mut(guest).insert(WorldLevel(3));
        edit(&mut harness, gadget, |chest| {
            chest.qualify.insert(GUEST);
            chest.remain.insert(GUEST);
        });

        let claim = try_check(&harness, GUEST, gadget).unwrap();

        assert_eq!(claim.uid, GUEST);
        assert_eq!(claim.dungeon, Some(DUNGEON));
    }

    #[test]
    fn a_chest_in_a_dungeon_scene_no_dungeon_runs_in_refuses_with_the_week_limit() {
        let (mut harness, group) = harness();
        harness.world.get_mut::<Group>(group).unwrap().scene_kind = SceneKind::Dungeon;
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);

        let refused = try_check(&harness, OWNER, gadget);

        assert_eq!(refused, Err(Retcode::BOSS_CHEST_WEEK_NUM_LIMIT));
    }

    #[test]
    fn a_chest_made_after_its_boss_died_takes_the_death_and_shows_it_on_appear() {
        let (mut harness, group) = harness();
        let level = kill_boss(&mut harness, group);

        let gadget = spawn_chest(&mut harness, group);

        let held = chest(&harness, gadget);
        assert_eq!(held.qualify, BTreeSet::from([OWNER]));
        assert_eq!(held.remain, BTreeSet::from([OWNER]));
        assert_eq!(held.dead_level, level);
        assert_eq!(held.dead_time, now_s(&harness) + 1800);
        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let content = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find_map(|info| match &info.entity {
                Some(scene_entity_info::Entity::Gadget(gadget)) => gadget.content.clone(),
                _ => None,
            });
        let expected = BossChestInfo {
            monster_config_id: BOSS.0,
            resin: 40,
            remain_uid_list: vec![OWNER.0],
            qualify_uid_list: vec![OWNER.0],
            ..BossChestInfo::default()
        };

        assert_eq!(
            content,
            Some(scene_gadget_info::Content::BossChest(expected))
        );
    }

    #[test]
    fn a_boss_death_waiting_for_its_chest_survives_a_group_reload() {
        let (mut harness, group) = harness();
        let boss = harness.monster(group, BOSS.0).unwrap();
        let scene = harness.world.get::<InScene>(boss).unwrap().scene;
        let level = kill_boss(&mut harness, group);

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);
        let gadget = spawn_chest(&mut harness, group);

        let held = chest(&harness, gadget);
        assert_eq!(held.qualify, BTreeSet::from([OWNER]));
        assert_eq!(held.dead_level, level);
    }

    /// Kills the boss and unloads its group.
    ///
    /// The settle loads it again around the player.
    fn killed_and_unloaded(harness: &mut Harness, group: Entity) -> Entity {
        let boss = harness.monster(group, BOSS.0).unwrap();
        let scene = harness.world.get::<InScene>(boss).unwrap().scene;
        kill_boss(harness, group);

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        scene
    }

    fn lose_the_saved_suite(world: &mut World, group: Entity) {
        world.get_mut::<SuiteState>(group).unwrap().main = 5;
    }

    #[test]
    fn a_load_that_cleans_the_saved_suite_drops_the_waiting_boss_death() {
        let (mut harness, group) = harness();
        let mut hooks = harness.world.resource_mut::<GroupLoadHooks>();
        hooks.restored.push(lose_the_saved_suite);
        let scene = killed_and_unloaded(&mut harness, group);

        let group = harness.load(scene, 7);
        let gadget = spawn_chest(&mut harness, group);

        assert_eq!(chest(&harness, gadget), BossChest::default());
    }

    #[test]
    fn a_suite_refresh_drops_the_waiting_boss_death() {
        let (mut harness, group) = harness();
        kill_boss(&mut harness, group);
        assert!(harness.world.get::<BossDeaths>(group).is_some());

        set_suite(&mut harness.world, group, 1, ChestRecords::Clear).unwrap();
        harness.settle();

        assert!(harness.world.get::<BossDeaths>(group).is_none());
    }

    #[test]
    fn a_boss_death_a_chest_took_is_not_saved_for_a_second_chest() {
        let (mut harness, group) = harness();
        let boss = harness.monster(group, BOSS.0).unwrap();
        let scene = harness.world.get::<InScene>(boss).unwrap().scene;
        kill_boss(&mut harness, group);
        spawn_chest(&mut harness, group);

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);

        assert!(harness.world.get::<BossDeaths>(group).is_none());
    }

    #[test]
    fn a_boss_death_restored_into_a_restarted_scene_clock_still_counts_as_fresh() {
        let (mut harness, group) = harness();
        harness.advance(Duration::from_secs(1000));
        let scene = killed_and_unloaded(&mut harness, group);
        let now = harness.world.resource::<WallClock>().now();
        harness
            .world
            .entity_mut(scene)
            .insert(PausableClock::new(0, now));

        let group = harness.load(scene, 7);
        let gadget = spawn_chest(&mut harness, group);

        assert_eq!(chest(&harness, gadget).qualify, BTreeSet::from([OWNER]));
    }

    #[test]
    fn a_death_older_than_five_scene_minutes_leaves_the_chest_locked() {
        let (mut harness, group) = harness();
        kill_boss(&mut harness, group);
        harness.advance(Duration::from_secs(301));

        let gadget = spawn_chest(&mut harness, group);

        assert_eq!(chest(&harness, gadget), BossChest::default());
        let refused = try_check(&harness, OWNER, gadget);
        assert_eq!(refused, Err(Retcode::CHEST_IS_LOCKED));
    }

    #[test]
    fn a_chest_beside_its_live_boss_waits_then_activates_and_tells_its_viewers() {
        let (mut harness, group) = harness();
        set_suite(&mut harness.world, group, 2, ChestRecords::Clear).unwrap();
        harness.settle();
        let gadget = harness.gadget(group, CHEST_CONFIG.0).unwrap();
        assert_eq!(chest(&harness, gadget), BossChest::default());
        harness.sent_kinds();

        kill_boss(&mut harness, group);

        assert_eq!(chest(&harness, gadget).qualify, BTreeSet::from([OWNER]));
        let sent = harness.sent::<BossChestActivateNotify>();
        let expected = BossChestActivateNotify {
            entity_id: harness.entity_id(gadget).raw(),
            qualify_uid_list: vec![OWNER.0],
            ..BossChestActivateNotify::default()
        };

        assert_eq!(sent, [(Recipient::Players(vec![OWNER]), expected)]);
    }

    #[test]
    fn a_claim_checks_lock_life_guest_level_qualification_and_taken_in_official_order() {
        let (mut harness, gadget) = activated();
        harness.add_guest();
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        harness.enter(GUEST, scene, AT);
        let (owner, guest) = (harness.player(OWNER), harness.player(GUEST));
        harness.world.entity_mut(owner).insert(WorldLevel(5));
        harness.world.entity_mut(guest).insert(WorldLevel(3));
        let refused = |harness: &Harness| try_check(harness, GUEST, gadget).unwrap_err();

        let past = now_s(&harness);
        edit(&mut harness, gadget, |chest| chest.dead_time = past);
        assert_eq!(refused(&harness), Retcode::BOSS_CHEST_LIFE_TIME_OVER);
        set_state(&mut harness.world, gadget, 103).unwrap();
        assert_eq!(refused(&harness), Retcode::CHEST_IS_LOCKED);

        set_state(&mut harness.world, gadget, GadgetState::CHEST_OPENED).unwrap();
        edit(&mut harness, gadget, |chest| chest.dead_time = past + 60);
        assert_eq!(refused(&harness), Retcode::BOSS_CHEST_GUEST_WORLD_LEVEL);
        harness.world.entity_mut(guest).insert(WorldLevel(5));
        assert_eq!(refused(&harness), Retcode::BOSS_CHEST_NO_QUALIFICATION);
        edit(&mut harness, gadget, |chest| {
            chest.qualify.insert(GUEST);
        });

        assert_eq!(refused(&harness), Retcode::BOSS_CHEST_HAS_TAKEN);
        edit(&mut harness, gadget, |chest| {
            chest.remain.insert(GUEST);
        });

        assert!(try_check(&harness, GUEST, gadget).is_ok());
    }

    #[test]
    fn a_claim_rolls_the_drop_tag_at_the_bosss_level_not_the_chests() {
        let (harness, gadget) = activated();
        let claim = try_check(&harness, OWNER, gadget).unwrap();
        let expected = BossChestClaim {
            gadget,
            uid: OWNER,
            scene_id: SceneId(3),
            group_id: GroupId(7),
            config_id: CHEST_CONFIG,
            resin: 40,
            take_num: 1,
            drop: Some((DropId(3006), 2)),
            dungeon: None,
            item_limit: ItemLimitType(19),
        };
        assert_eq!(claim, expected);
    }

    /// Claims a chest whose boss just died, scripted with `drop` and `resin`.
    fn claim_with(drop: &str, resin: u32) -> BossChestClaim {
        let (mut harness, group) = harness_with(&source_with(drop, resin));
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);

        try_check(&harness, OWNER, gadget).unwrap()
    }

    #[test]
    fn a_boss_chest_without_its_drop_claims_its_kinds_fallback_for_its_own_resin() {
        let missing = [
            "drop_tag = \"puzzle\"",
            "drop_tag = \"gone chest\"",
            "chest_drop_id = 1000100",
        ];

        for drop in missing {
            let world_boss = claim_with(drop, 40);
            let weekly_boss = claim_with(drop, 60);

            let fallback = |claim: &BossChestClaim| (claim.resin, claim.drop, claim.item_limit);
            let world_roll = (40, Some((DropId(401_000_000), 1)), ItemLimitType(34));
            let weekly_roll = (60, Some((DropId(453_000_000), 1)), ItemLimitType(35));
            assert_eq!(fallback(&world_boss), world_roll, "{drop}");
            assert_eq!(fallback(&weekly_boss), weekly_roll, "{drop}");
        }
    }

    #[test]
    fn each_claim_leaves_the_chest_opened_and_the_last_one_destroys_it() {
        let (mut harness, gadget) = activated();
        set_mode(&mut harness.world, WorldMode::Multi);
        edit(&mut harness, gadget, |chest| {
            chest.qualify.insert(GUEST);
            chest.remain.insert(GUEST);
        });

        let id = harness.entity_id(gadget);
        let claim = |uid| BossChestClaim { uid, ..try_check(&harness, OWNER, gadget).unwrap() };
        let (first, last) = (claim(OWNER), claim(GUEST));

        apply(&mut harness.world, &first);
        harness.settle();
        assert_eq!(chest(&harness, gadget).remain, BTreeSet::from([GUEST]));
        assert_eq!(
            harness.world.get::<GadgetStateComp>(gadget),
            Some(&GadgetStateComp(GadgetState::CHEST_OPENED))
        );
        assert!(harness.log().is_empty());

        apply(&mut harness.world, &last);
        harness.settle();
        assert_eq!(harness.log(), ["7 died 1"]);
        harness.assert_died_then_left(id);
    }

    #[test]
    fn an_unclaimed_chest_goes_at_its_life_time() {
        let (mut harness, gadget) = activated();

        harness.advance(Duration::from_secs(1799));
        assert!(harness.world.get::<InScene>(gadget).is_some());
        harness.advance(Duration::from_secs(1));

        assert_eq!(harness.log(), ["7 died 1"]);
        assert!(harness.world.get::<InScene>(gadget).is_none());
    }

    #[test]
    fn a_boss_chest_its_script_calls_oneoff_comes_again_with_the_next_boss() {
        let source = source_with("drop_tag = \"low chest\", isOneoff = true", 40);
        let (mut harness, group) = harness_with(&source);
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);

        let claim = try_check(&harness, OWNER, gadget).unwrap();
        apply(&mut harness.world, &claim);
        harness.settle();
        assert!(harness.gadget(group, CHEST_CONFIG.0).is_none());

        spawn_chest(&mut harness, group);
        assert!(harness.gadget(group, CHEST_CONFIG.0).is_some());
    }

    #[test]
    fn a_boss_chest_an_old_save_holds_as_oneoff_dead_comes_again() {
        let source = source_with("drop_tag = \"low chest\", isOneoff = true", 40);
        let (mut harness, group) = harness_with(&source);
        let boss = harness.monster(group, BOSS.0).unwrap();
        let scene = harness.world.get::<InScene>(boss).unwrap().scene;
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, CHEST_CONFIG), 0);

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);
        kill_boss(&mut harness, group);
        let gadget = spawn_chest(&mut harness, group);

        assert_eq!(chest(&harness, gadget).qualify, BTreeSet::from([OWNER]));
    }

    #[test]
    fn a_reloaded_group_brings_its_boss_chest_back_with_its_claims_and_timer() {
        let (mut harness, gadget) = activated();
        edit(&mut harness, gadget, |chest| {
            chest.qualify.insert(GUEST);
        });

        let expected = chest(&harness, gadget);
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        let group = harness.group(scene, 7).unwrap();

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);

        let back = harness.gadget(group, CHEST_CONFIG.0).unwrap();
        assert_ne!(back, gadget);
        assert_eq!(harness.world.get::<BossChest>(back), Some(&expected));
        harness.advance(Duration::from_secs(1800));
        assert!(harness.world.get::<InScene>(back).is_none());
    }
    #[test]
    fn a_clock_set_back_keeps_a_boss_chest_its_remaining_life_across_a_reload() {
        let (mut harness, gadget) = activated();
        let dead_time = chest(&harness, gadget).dead_time;
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        let group = harness.group(scene, 7).unwrap();
        let now = harness.world.resource::<WallClock>().now();

        rewind_wall_clock(
            &mut harness.world,
            now.saturating_sub(Duration::from_secs(3600)),
        );
        harness.settle();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);

        let back = harness.gadget(group, CHEST_CONFIG.0).unwrap();
        assert_eq!(chest(&harness, back).dead_time, dead_time - 3600);
        harness.advance(Duration::from_secs(1799));
        assert!(harness.world.get::<InScene>(back).is_some());
        harness.advance(Duration::from_secs(1));
        assert!(harness.world.get::<InScene>(back).is_none());
    }
}
