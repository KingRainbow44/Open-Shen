use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, GroupScript, ScriptEvent};
use open_shen_proto::game::{DropHintNotify, GadgetBornType, Retcode};
use open_shen_resources::{GatherRow, GatherSaveType, RefreshPolicyRow, RefreshType, ResourcePack};
use open_shen_types::{
    ConfigId, GadgetId, GroupId, ItemCount, ItemId, SceneId, TimeZone, Uid, UnixMillis,
};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{FromGroup, Group, GroupLife, MemberKind};
use open_shen_world_group::load::RefreshZone;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::spawn_by_config;
use open_shen_world_group::suite::{SuiteState, suite_script};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use crate::gadget::consts::GadgetType;
use crate::gadget::{Gadget, leave_dead, report_death};
use crate::interact::is_guest;

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Gather {
    pub point_type: u32,
    pub item: ItemId,
    /// The row's `extraItemIdVec`, granted with `item`.
    pub extra: Vec<ItemId>,
    pub forbid_guest: bool,
    /// Sent in place of the gadget's own born type.
    pub born: GadgetBornType,
    /// The gather row's area, 0 for most.
    pub area_id: u32,
}

impl Gather {
    pub(crate) fn from_row(row: &GatherRow) -> Self {
        Self {
            point_type: row.point_type,
            item: row.item_id,
            extra: row.extra_item_ids.clone(),
            forbid_guest: row.is_forbid_guest,
            area_id: row.area_id,
            born: if row.point_location == POINT_AIR {
                GadgetBornType::IN_AIR
            } else {
                GadgetBornType::NONE
            },
        }
    }

    /// Lists one of each extra item, then one of the item.
    pub fn items(&self) -> Vec<ItemCount> {
        let one = |item| ItemCount { item, count: 1 };
        self.extra
            .iter()
            .copied()
            .chain([self.item])
            .map(one)
            .collect()
    }
}

const POINT_AIR: &str = "POINT_AIR";

/// `[game.world.gather]`: the period of a point whose row has no save type.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct GatherConfig {
    pub respawn_after: Duration,
    pub check_every: Duration,
}

impl Default for GatherConfig {
    fn default() -> Self {
        Self {
            respawn_after: Duration::from_secs(48 * 60 * 60),
            check_every: Duration::from_secs(60),
        }
    }
}

/// The `Gather` world event.
///
/// Ids are 0 for a gadget outside any group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gathered {
    pub uid: Uid,
    pub gadget: Entity,
    pub gadget_id: GadgetId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub item: ItemId,
    /// The gather row's area.
    pub area_id: u32,
    /// The gather row's key.
    pub point_type: u32,
}

impl Event for Gathered {}

/// Finds the gather row by `point_type`, else the first naming a gadget not typed `Chest`.
pub fn gather_row_for(
    pack: &ResourcePack,
    gadget: GadgetId,
    point_type: Option<u32>,
) -> Option<&GatherRow> {
    let gathers = &pack.gadget().gathers;
    if let Some(row) = point_type.and_then(|point_type| gathers.get(point_type)) {
        return Some(row);
    }

    let chest = pack
        .gadget()
        .gadgets
        .get(gadget)
        .is_some_and(|row| GadgetType::from_name(&row.gadget_type) == GadgetType::Chest);
    if chest {
        return None;
    }

    gathers.iter().find(|row| row.gadget_id == gadget)
}

/// The gadget id a point spawns as: 7.2 places points as model-less 70500000.
pub fn created_gadget_id(pack: &ResourcePack, script: &GadgetScript) -> GadgetId {
    script
        .point_type
        .and_then(|point_type| pack.gadget().gathers.get(point_type))
        .map_or(script.gadget_id, |row| row.gadget_id)
}

/// A forbidden guest answers -1, `FAIL`.
pub(crate) fn check(world: &World, uid: Uid, gadget: Entity) -> Result<(), Retcode> {
    let forbid_guest = world
        .get::<Gather>(gadget)
        .is_some_and(|gather| gather.forbid_guest);
    if forbid_guest && is_guest(world, uid) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Gathers in order: drop hint, refresh record, death (`ANY_GADGET_DIE`), `GATHER`.
pub(crate) fn gather(world: &mut World, gadget: Entity, uid: Uid, items: &[ItemCount]) {
    let (Some((item, area_id, point_type)), Some(gadget_id)) = (
        world
            .get::<Gather>(gadget)
            .map(|gather| (gather.item, gather.area_id, gather.point_type)),
        world.get::<Gadget>(gadget).map(|held| held.gadget_id),
    ) else {
        return;
    };

    hint_drop(world, gadget, uid, items);
    let source_eid = world.get::<InScene>(gadget).map(|in_scene| in_scene.id);
    let from = world.get::<FromGroup>(gadget).copied();
    if let Some(from) = from {
        let now = world.resource::<WallClock>().now();
        if let Some(mut records) = world.get_mut::<GroupRecords>(from.group) {
            records.gather_refresh.insert(from.config_id, now);
        }
    }

    // Ahead of the leave, which may queue the end of a challenge these still win.
    if let Some(from) = from {
        report_death(world, gadget, from, source_eid, None);
        let evt = ScriptEvent {
            param1: from.config_id.0.into(),
            source_eid,
            uid: Some(uid),
            ..ScriptEvent::default()
        };
        let target = GroupTarget::Group(from.group);
        raise(world, GroupEvent::new(EventType::Gather, target, evt));
    }

    leave_dead(world, gadget);

    let gathered = Gathered {
        uid,
        gadget,
        gadget_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
        item,
        area_id,
        point_type,
    };

    emit(world, gathered);
}

/// Sends the drop hint to the gatherer alone, not every viewer.
pub(crate) fn hint_drop(world: &mut World, gadget: Entity, uid: Uid, items: &[ItemCount]) {
    let Some(transform) = world.get::<Transform>(gadget) else {
        return;
    };
    let hint = DropHintNotify {
        position: Some(to_vector(transform.pos)),
        item_id_list: items.iter().map(|line| line.item.0).collect(),
        ..DropHintNotify::default()
    };
    send(world, Recipient::Player(uid), hint);
}

/// Every `check_every` on the wall clock: due points spawn again in the main suite.
pub(crate) fn respawn_due_gathers(world: &mut World, _: Fired) {
    let now = world.resource::<WallClock>().now();
    let respawn_after = world.resource::<GatherConfig>().respawn_after;
    let mut groups: Vec<(SceneId, GroupId, Entity)> = {
        let mut groups = world.query::<(Entity, &Group, &GroupRecords)>();
        groups
            .iter(world)
            .filter(|(_, group, records)| {
                let recorded =
                    !records.gather_refresh.is_empty() || !records.gather_save_refresh.is_empty();
                group.life == GroupLife::Active && recorded
            })
            .map(|(entity, group, _)| (group.scene_id, group.key.group, entity))
            .collect()
    };

    // Respawns take entity ids in this order, so it can't be the query's.
    groups.sort_unstable();
    for (_, _, group) in groups {
        respawn_in(world, group, now, respawn_after);
    }
}

fn respawn_in(world: &mut World, group: Entity, now: UnixMillis, respawn_after: Duration) {
    let Some(script) = world.get::<Group>(group).map(|held| held.script.clone()) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let rule = Respawn {
        pack: &data,
        script: &script,
        save_refresh: save_refresh(world, group),
        respawn_after,
        zone: refresh_zone(world),
        now,
    };

    let Some(mut records) = world.get_mut::<GroupRecords>(group) else {
        return;
    };

    let respawn = clear_due(&mut records, |config, picked| rule.is_due(config, picked));
    rule.restart_due(&mut records);

    let Some(state) = world.get::<SuiteState>(group).cloned() else {
        return;
    };

    for config in respawn {
        if !in_main_suite(&script, &state, config) {
            continue;
        }
        match spawn_by_config(world, group, MemberKind::Gadget, config) {
            Ok(_) => debug!("gather point {config} of group {} respawned", script.id),
            Err(error) => warn!("gather point {config} not respawned: {error}"),
        }
    }
}

/// Spawns the due points with the load, as the `GroupLoadHooks::restored` hook.
pub(crate) fn refresh_at_load(world: &mut World, group: Entity) {
    let Some(script) = world.get::<Group>(group).map(|held| held.script.clone()) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let rule = Respawn {
        pack: &data,
        script: &script,
        save_refresh: save_refresh(world, group),
        respawn_after: world.resource::<GatherConfig>().respawn_after,
        zone: refresh_zone(world),
        now: world.resource::<WallClock>().now(),
    };

    let Some(mut records) = world.get_mut::<GroupRecords>(group) else {
        return;
    };

    clear_due(&mut records, |config, picked| rule.is_due(config, picked));
    rule.restart_due(&mut records);
    revive_unrecorded(&mut records, &script, &data);
}

/// A day-begin save type's time starts at its first point.
pub(crate) fn start_save_refresh(world: &mut World, group: Entity, gadget: Entity) {
    let Some(point_type) = world.get::<Gather>(gadget).map(|gather| gather.point_type) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let save_type = data
        .gadget()
        .gathers
        .get(point_type)
        .map_or(GatherSaveType::None, |row| row.save_type);
    if !is_day_begin(save_type_policy(&data, save_type)) {
        return;
    }

    let now = world.resource::<WallClock>().now();
    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.gather_save_refresh.entry(save_type).or_insert(now);
    }
}

fn save_refresh(world: &World, group: Entity) -> BTreeMap<GatherSaveType, UnixMillis> {
    world
        .get::<GroupRecords>(group)
        .map(|records| records.gather_save_refresh.clone())
        .unwrap_or_default()
}

fn refresh_zone(world: &World) -> TimeZone {
    world
        .get_resource::<RefreshZone>()
        .copied()
        .unwrap_or_default()
        .timezone
}

/// When a picked point is due: by its row's save type policy, else the flat `respawn_after`.
struct Respawn<'a> {
    pack: &'a ResourcePack,
    script: &'a GroupScript,
    save_refresh: BTreeMap<GatherSaveType, UnixMillis>,
    respawn_after: Duration,
    zone: TimeZone,
    now: UnixMillis,
}

impl Respawn<'_> {
    /// A missing group time reads as 0, so due at once.
    fn is_due(&self, config: ConfigId, picked: UnixMillis) -> bool {
        let save_type = self
            .script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config)
            .and_then(|gadget| gather_row_for(self.pack, gadget.gadget_id, gadget.point_type))
            .map_or(GatherSaveType::None, |row| row.save_type);
        let policy = save_type_policy(self.pack, save_type);
        let since = if is_day_begin(policy) {
            self.save_refresh
                .get(&save_type)
                .copied()
                .unwrap_or_default()
        } else {
            picked
        };

        is_due(policy, since, self.now, self.respawn_after, self.zone)
    }

    /// Runs after the due points are freed.
    fn restart_due(&self, records: &mut GroupRecords) {
        for (save_type, since) in &mut records.gather_save_refresh {
            let policy = save_type_policy(self.pack, *save_type);
            if policy.is_some() && is_due(policy, *since, self.now, self.respawn_after, self.zone) {
                *since = self.now;
            }
        }
    }
}

fn is_day_begin(policy: Option<&RefreshPolicyRow>) -> bool {
    policy.is_some_and(|policy| policy.refresh_type == RefreshType::DayBeginInterval)
}

const SAVE_TYPE_REFRESH: &str = "CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID";

/// Slot in the const row, the one order that fits the 3.4 save types and the wiki's respawn times.
const fn save_type_slot(save_type: GatherSaveType) -> Option<usize> {
    match save_type {
        GatherSaveType::Own => Some(0),
        GatherSaveType::Low => Some(1),
        GatherSaveType::Mid => Some(2),
        GatherSaveType::High => Some(3),
        GatherSaveType::None => None,
    }
}

/// The policy for a save type.
///
/// None without a save type.
fn save_type_policy(pack: &ResourcePack, save_type: GatherSaveType) -> Option<&RefreshPolicyRow> {
    let slot = save_type_slot(save_type)?;
    let id = pack.item().const_values.u32_at(SAVE_TYPE_REFRESH, slot)?;

    pack.scene().refresh_policies.get(id)
}

/// Whether a point is due: from `since` under a policy, else the flat period since it.
fn is_due(
    policy: Option<&RefreshPolicyRow>,
    since: UnixMillis,
    now: UnixMillis,
    respawn_after: Duration,
    zone: TimeZone,
) -> bool {
    let Some(policy) = policy else {
        return now.saturating_since(since) >= respawn_after;
    };
    let secs = |at: UnixMillis| i64::try_from(at.0 / 1000).unwrap_or(i64::MAX);

    policy
        .next_refresh(secs(since), zone)
        .is_some_and(|next| secs(now) >= next)
}

/// A missing refresh time reads as 0, due at once: a point that died without a pick.
fn revive_unrecorded(records: &mut GroupRecords, script: &GroupScript, pack: &ResourcePack) {
    let GroupRecords { dead, oneoff_dead, gather_refresh, .. } = records;
    dead.retain(|key| {
        let (MemberKind::Gadget, config) = *key else {
            return true;
        };
        let unrecorded = !gather_refresh.contains_key(&config) && !oneoff_dead.contains_key(key);

        !(unrecorded && is_gather_point(script, pack, config))
    });
}

/// Whether the config is a gather point, by `point_type` alone.
fn is_gather_point(script: &GroupScript, pack: &ResourcePack, config: ConfigId) -> bool {
    script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == config)
        .and_then(|gadget| gadget.point_type)
        .is_some_and(|point_type| pack.gadget().gathers.get(point_type).is_some())
}

/// Drops the records of due points.
///
/// The ones a one-off record keeps dead are not returned.
fn clear_due(
    records: &mut GroupRecords,
    is_due: impl Fn(ConfigId, UnixMillis) -> bool,
) -> Vec<ConfigId> {
    let due: Vec<ConfigId> = records
        .gather_refresh
        .iter()
        .filter(|(config, picked)| is_due(**config, **picked))
        .map(|(config, _)| *config)
        .collect();

    let mut respawn = Vec::with_capacity(due.len());
    for config in due {
        records.gather_refresh.remove(&config);
        let key = (MemberKind::Gadget, config);
        if !records.oneoff_dead.contains_key(&key) {
            records.dead.remove(&key);
            respawn.push(config);
        }
    }

    respawn
}

/// Picked points keep the time they had left to respawn.
///
/// An unloaded group keeps its stamps.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let mut groups = world.query::<&mut GroupRecords>();
    for mut records in groups.iter_mut(world) {
        if records.gather_refresh.is_empty() && records.gather_save_refresh.is_empty() {
            continue;
        }

        let records = &mut *records;
        let picks = records.gather_refresh.values_mut();
        for at in picks.chain(records.gather_save_refresh.values_mut()) {
            *at = at.saturating_sub(rewound.back);
        }
    }
}

pub(crate) fn schedule_respawns(world: &mut World) {
    let every = world.resource::<GatherConfig>().check_every;
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: every,
        repeat: Repeat::Every(every),
        owner: world.resource::<WorldState>().root,
        callback: respawn_due_gathers,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("gather respawn pass not scheduled, gathered points never return: {error}");
    }
}

/// Whether the config is in the main suite, since a load recreates no extra suite's points.
fn in_main_suite(script: &GroupScript, state: &SuiteState, config: ConfigId) -> bool {
    suite_script(script, state.main).is_some_and(|main| main.gadgets.contains(&config))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_lua::Replaceable;
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{SceneEntityDisappearNotify, VisionType};
    use open_shen_resources::RefreshType;
    use open_shen_types::Vec3;

    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_group::remove_by_config;
    use open_shen_world_group::scripts::SceneScripts;
    use open_shen_world_group::spawn::RemoveMode;

    use super::*;
    use crate::interact::{InteractEffect, InteractOp, InteractReward, ItemLimit, apply, plan};
    use crate::testing::{
        EXTRA_ITEM, EXTRA_POINT, FLOWER, FLOWER_ITEM, GUEST, HIGH_POINT, Harness, LOW_POINT,
        OWN_POINT, OWNER, race,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source(point_type: u32) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {FLOWER}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, point_type = {point_type} }} }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"died\", event = EventType.EVENT_ANY_GADGET_DIE, \
                  source = \"\", action = \"action_died\", trigger_count = 0 }},\n\
               {{ config_id = 12, name = \"gathered\", event = EventType.EVENT_GATHER, \
                  source = \"\", action = \"action_gathered\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\", \"gathered\" }}, \
               rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n\
             function action_gathered(context, evt) Record(context, \"gathered \" .. evt.param1) end\n"
        )
    }

    fn harness(point_type: u32) -> (Harness, Entity, Entity) {
        let source = source(point_type);
        load_for_owner(Harness::new(&[(7, AT, source.as_str())]))
    }

    fn harness_at_noon(point_type: u32) -> (Harness, Entity, Entity) {
        let source = source(point_type);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        harness.world.resource_mut::<WallClock>().set(NOON);

        load_for_owner(harness)
    }

    fn load_for_owner(mut harness: Harness) -> (Harness, Entity, Entity) {
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let flower = harness.gadget(group, 1).unwrap();
        harness.log();

        (harness, group, flower)
    }

    fn pick(harness: &mut Harness, uid: Uid, flower: Entity) -> Result<(), Retcode> {
        let player = harness.player(uid);
        let id = harness.entity_id(flower);
        let planned = plan(&harness.world, player, id, InteractOp::Finish)?;
        apply(&mut harness.world, planned);
        harness.settle();

        Ok(())
    }

    #[test]
    fn a_forbid_guest_gather_point_refuses_guests() {
        let (mut harness, _, flower) = harness(1002);
        harness.add_guest();
        let scene = harness.world.get::<InScene>(flower).unwrap().scene;
        harness.enter(GUEST, scene, AT);
        assert_eq!(pick(&mut harness, GUEST, flower), Err(Retcode::FAIL));
        assert_eq!(pick(&mut harness, OWNER, flower), Ok(()));
    }

    #[test]
    fn a_gather_plans_its_item() {
        let (harness, _, flower) = harness(1001);
        let player = harness.player(OWNER);
        let id = harness.entity_id(flower);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        assert_eq!(planned.effect, InteractEffect::Gather);
        let items = vec![open_shen_types::ItemCount { item: FLOWER_ITEM, count: 1 }];
        let expected = InteractReward::Items { items, limit: ItemLimit::Gather };
        assert_eq!(planned.reward, expected);
    }

    #[test]
    fn a_gather_plans_its_rows_extra_items_before_its_item() {
        let (harness, _, flower) = harness(EXTRA_POINT);
        let player = harness.player(OWNER);
        let id = harness.entity_id(flower);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();

        let one = |item| open_shen_types::ItemCount { item, count: 1 };
        let expected = InteractReward::Items {
            items: vec![one(EXTRA_ITEM), one(FLOWER_ITEM)],
            limit: ItemLimit::Gather,
        };

        assert_eq!(planned.reward, expected);
    }

    /// 2026-11-30 12:00 UTC.
    const NOON: UnixMillis = UnixMillis(1_795_003_200_000);

    #[test]
    fn a_point_is_due_by_its_policy_else_after_the_flat_period() {
        let policy =
            |refresh_type, time| RefreshPolicyRow { id: 1, refresh_type, time: vec![time] };
        let hours = |count: u64| NOON.saturating_add(Duration::from_secs(count * 3600));
        let flat = Duration::from_secs(90);
        let zone = TimeZone::default();
        let due = |policy: Option<&RefreshPolicyRow>, now| is_due(policy, NOON, now, flat, zone);
        let interval = policy(RefreshType::Interval, 172_800);
        let two_days = policy(RefreshType::DayBeginInterval, 2);

        assert!(!due(None, NOON.saturating_add(Duration::from_secs(89))));
        assert!(due(None, NOON.saturating_add(flat)));
        assert!(!due(Some(&interval), hours(47)));
        assert!(due(Some(&interval), hours(48)));
        assert!(!due(Some(&two_days), hours(35)));
        assert!(due(Some(&two_days), hours(36)));
    }

    #[test]
    fn save_types_take_their_const_slots_and_none_takes_no_policy() {
        let harness = Harness::new(&[]);
        let pack = harness.world.resource::<GameData>().0.clone();
        let id = |save_type| save_type_policy(&pack, save_type).map(|policy| policy.id);

        assert_eq!(id(GatherSaveType::Own), Some(990000));
        assert_eq!(id(GatherSaveType::Low), Some(990010));
        assert_eq!(id(GatherSaveType::Mid), Some(990020));
        assert_eq!(id(GatherSaveType::High), Some(990030));
        assert_eq!(id(GatherSaveType::None), None);
    }

    fn hours(count: u64) -> Duration {
        Duration::from_secs(count * 3600)
    }

    fn set_clock(harness: &mut Harness, since_noon: Duration) {
        let now = NOON.saturating_add(since_noon);
        harness.world.resource_mut::<WallClock>().set(now);
    }

    fn reload_at(harness: &mut Harness, group: Entity, since_noon: Duration) -> Entity {
        set_clock(harness, since_noon);
        reload(harness, group)
    }

    fn save_refresh(harness: &Harness, group: Entity, save_type: GatherSaveType) -> Option<u64> {
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        records
            .gather_save_refresh
            .get(&save_type)
            .map(|at| at.saturating_since(NOON).as_secs() / 3600)
    }

    #[test]
    fn a_low_save_type_point_skips_the_flat_period_for_the_next_day_begin() {
        let (mut harness, group, flower) = harness_at_noon(LOW_POINT);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(3600),
        });

        pick(&mut harness, OWNER, flower).unwrap();

        let group = reload_at(&mut harness, group, hours(1));
        let early = harness.gadget(group, 1).is_some();
        let group = reload_at(&mut harness, group, hours(12));

        assert!(!early);
        assert!(harness.gadget(group, 1).is_some());
    }

    #[test]
    fn a_day_begin_point_counts_from_its_groups_time_not_its_pick() {
        let (mut harness, group, flower) = harness_at_noon(HIGH_POINT);
        set_clock(&mut harness, hours(48));
        pick(&mut harness, OWNER, flower).unwrap();

        let group = reload_at(&mut harness, group, hours(59));
        let early = harness.gadget(group, 1).is_some();
        let group = reload_at(&mut harness, group, hours(61));

        assert!(!early);
        assert!(harness.gadget(group, 1).is_some());
    }

    #[test]
    fn a_save_types_group_time_starts_at_its_first_spawn_and_restarts_at_a_due_load() {
        let (mut harness, group, _) = harness_at_noon(LOW_POINT);
        let started = save_refresh(&harness, group, GatherSaveType::Low);

        let group = reload_at(&mut harness, group, hours(11));
        let kept = save_refresh(&harness, group, GatherSaveType::Low);
        let group = reload_at(&mut harness, group, hours(13));

        assert_eq!((started, kept), (Some(0), Some(0)));
        assert_eq!(save_refresh(&harness, group, GatherSaveType::Low), Some(13));
    }

    #[test]
    fn a_loaded_group_restarts_its_due_time_so_a_later_pick_stays_gone() {
        let (mut harness, group, flower) = harness_at_noon(LOW_POINT);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(60),
        });

        set_clock(&mut harness, hours(13));
        harness.advance(Duration::from_secs(60));
        pick(&mut harness, OWNER, flower).unwrap();

        harness.advance(Duration::from_secs(120));

        assert_eq!(save_refresh(&harness, group, GatherSaveType::Low), Some(13));
        assert!(harness.gadget(group, 1).is_none());
    }

    #[test]
    fn an_own_save_type_point_is_back_48_hours_after_its_pick() {
        let (mut harness, group, flower) = harness_at_noon(OWN_POINT);
        set_clock(&mut harness, hours(24));
        pick(&mut harness, OWNER, flower).unwrap();

        let group = reload_at(&mut harness, group, hours(71));
        let early = harness.gadget(group, 1).is_some();
        let group = reload_at(&mut harness, group, hours(72));

        assert!(!early);
        assert!(harness.gadget(group, 1).is_some());
        assert_eq!(save_refresh(&harness, group, GatherSaveType::Own), None);
    }

    #[test]
    fn gathering_records_the_time_and_despawns_the_point() {
        let (mut harness, group, flower) = harness(1001);
        let id = harness.entity_id(flower);
        harness.sent::<SceneEntityDisappearNotify>();
        pick(&mut harness, OWNER, flower).unwrap();
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
        assert!(harness.world.get_entity(flower).is_err());
        assert!(harness.gadget(group, 1).is_none());
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        let now = harness.world.resource::<WallClock>().now();
        assert_eq!(records.gather_refresh.get(&ConfigId(1)), Some(&now));
        let gathered = harness.events::<Gathered>();
        assert_eq!(gathered.len(), 1);
        assert_eq!((gathered[0].uid, gathered[0].item), (OWNER, FLOWER_ITEM));
        assert_eq!(gathered[0].config_id, ConfigId(1));
        assert_eq!(gathered[0].point_type, 1001);
    }

    #[test]
    fn a_gathered_point_dies_for_its_viewers_before_it_disappears() {
        let (mut harness, _, flower) = harness(1001);
        let id = harness.entity_id(flower);
        harness.sent::<SceneEntityDisappearNotify>();
        pick(&mut harness, OWNER, flower).unwrap();
        harness.assert_died_then_left(id);
    }

    #[test]
    fn the_gatherer_gets_a_drop_hint_at_the_point_before_it_dies() {
        let (mut harness, _, flower) = harness(1001);
        pick(&mut harness, OWNER, flower).unwrap();
        let kinds = harness.sent_kinds();
        let hint = kinds
            .iter()
            .position(|kind| *kind == MessageKind::DropHintNotify);
        let died = kinds
            .iter()
            .position(|kind| *kind == MessageKind::LifeStateChangeNotify);
        assert!(hint.is_some() && hint < died, "{kinds:?}");
    }

    #[test]
    fn a_drop_hint_names_the_gathered_item_and_the_points_position() {
        let (mut harness, _, flower) = harness(1001);
        pick(&mut harness, OWNER, flower).unwrap();
        let hint = DropHintNotify {
            position: Some(to_vector(AT)),
            item_id_list: vec![FLOWER_ITEM.0],
            ..DropHintNotify::default()
        };
        assert_eq!(
            harness.sent::<DropHintNotify>(),
            [(Recipient::Player(OWNER), hint)]
        );
    }

    #[test]
    fn a_drop_hint_names_the_extra_items_then_the_item_in_one_notify() {
        let (mut harness, _, flower) = harness(EXTRA_POINT);
        pick(&mut harness, OWNER, flower).unwrap();
        let hint = DropHintNotify {
            position: Some(to_vector(AT)),
            item_id_list: vec![EXTRA_ITEM.0, FLOWER_ITEM.0],
            ..DropHintNotify::default()
        };
        assert_eq!(
            harness.sent::<DropHintNotify>(),
            [(Recipient::Player(OWNER), hint)]
        );
    }

    #[test]
    fn gathering_raises_any_gadget_die_then_gather() {
        let (mut harness, _, flower) = harness(1001);
        pick(&mut harness, OWNER, flower).unwrap();
        assert_eq!(harness.log(), ["7 died 1", "7 gathered 1"]);
    }

    #[test]
    fn the_last_point_in_sight_counts_for_a_race_by_its_death_or_its_gathering() {
        let point = format!("gadget_id = {FLOWER}, point_type = 1001");
        for death in [EventType::AnyGadgetDie, EventType::Gather] {
            let source = race("gadgets", &point, death);
            let groups = [(7, AT, source.as_str())];
            let (mut harness, group, flower) = load_for_owner(Harness::new(&groups));
            harness.begin_race(group, death);

            pick(&mut harness, OWNER, flower).unwrap();

            assert_eq!(harness.log(), ["7 won"], "{death:?}");
        }
    }

    #[test]
    fn a_due_gather_point_is_back_as_soon_as_its_group_loads() {
        let (mut harness, group, flower) = harness(1001);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(3600),
        });

        pick(&mut harness, OWNER, flower).unwrap();
        let scene = harness.world.get::<Group>(group).unwrap().key.scene;

        // The owner's anchor reloads the group within the unload's settle.
        let reload_after = |harness: &mut Harness, group: Entity, secs: u64| {
            let now = harness.world.resource::<WallClock>().now();
            let later = now.saturating_add(Duration::from_secs(secs));
            harness.world.resource_mut::<WallClock>().set(later);
            unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
            harness.settle();

            harness.load(scene, 7)
        };

        let group = reload_after(&mut harness, group, 30);
        assert!(harness.gadget(group, 1).is_none());
        let group = reload_after(&mut harness, group, 60);
        assert!(harness.gadget(group, 1).is_some());
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.gather_refresh.is_empty());
    }

    fn reload(harness: &mut Harness, group: Entity) -> Entity {
        let scene = harness.world.get::<Group>(group).unwrap().key.scene;
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        harness.load(scene, 7)
    }

    #[test]
    fn a_dead_gather_point_without_a_refresh_record_is_back_when_its_group_loads() {
        let (mut harness, group, _) = harness(1001);
        let (kind, config) = (MemberKind::Gadget, ConfigId(1));
        remove_by_config(&mut harness.world, group, kind, config, RemoveMode::Silent);
        harness.settle();
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.dead.insert((kind, config));
        let group = reload(&mut harness, group);
        assert!(harness.gadget(group, 1).is_some());
    }

    fn bump_replaceable_version(harness: &mut Harness, version: u32) {
        let mut scripts = harness.world.remove_resource::<SceneScripts>().unwrap();
        let scenes = Arc::get_mut(&mut scripts.0).expect("the world holds the only handle");
        for groups in scenes.values_mut() {
            let groups = Arc::get_mut(groups).expect("no group holds its scene's handle");
            if let Some((_, entry)) = groups.entries.get_mut(&GroupId(7)) {
                entry.replaceable = Some(Replaceable { value: true, version, new_bin_only: false });
            }
        }

        harness.world.insert_resource(scripts);
    }

    #[test]
    fn a_due_one_off_point_whose_record_expires_with_the_version_is_back_at_load() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {FLOWER}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, point_type = 1001, \
               isOneoff = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(3600),
        });

        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let flower = harness.gadget(group, 1).unwrap();
        pick(&mut harness, OWNER, flower).unwrap();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        let key = (MemberKind::Gadget, ConfigId(1));
        assert!(records.oneoff_dead.contains_key(&key));

        bump_replaceable_version(&mut harness, 1);
        let now = harness.world.resource::<WallClock>().now();
        let later = now.saturating_add(Duration::from_secs(120));
        harness.world.resource_mut::<WallClock>().set(later);
        let group = reload(&mut harness, group);
        assert!(harness.gadget(group, 1).is_some());
    }

    #[test]
    fn a_picked_extra_suite_point_stays_gone_after_a_reload() {
        let source = format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {FLOWER}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, point_type = 1001 }},\n\
               {{ config_id = 2, gadget_id = {FLOWER}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1, point_type = 1001 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ rand_weight = 100 }}, {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(60),
        });

        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        open_shen_world_group::suite::add_extra_suite(&mut harness.world, group, 2).unwrap();
        let flower = harness.gadget(group, 1).unwrap();
        pick(&mut harness, OWNER, flower).unwrap();

        let group = reload(&mut harness, group);
        harness.advance(Duration::from_secs(120));
        assert!(harness.gadget(group, 1).is_none());
        assert!(harness.gadget(group, 2).is_none());
    }

    #[test]
    fn a_gather_point_respawns_after_its_refresh_period() {
        let (mut harness, group, flower) = harness(1001);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(60),
        });

        pick(&mut harness, OWNER, flower).unwrap();
        harness.advance(Duration::from_secs(60));
        assert!(harness.gadget(group, 1).is_none());
        harness.advance(Duration::from_secs(60));
        let again = harness.gadget(group, 1).expect("respawned");
        assert_ne!(again, flower);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.gather_refresh.is_empty());
        assert!(!records.dead.contains(&(MemberKind::Gadget, ConfigId(1))));
    }

    #[test]
    fn a_clock_set_back_keeps_a_picked_point_its_time_to_respawn() {
        let (mut harness, group, flower) = harness(1001);
        harness.world.insert_resource(GatherConfig {
            respawn_after: Duration::from_secs(90),
            check_every: Duration::from_secs(60),
        });

        pick(&mut harness, OWNER, flower).unwrap();
        harness.advance(Duration::from_secs(60));
        let now = harness.world.resource::<WallClock>().now();

        rewind_wall_clock(
            &mut harness.world,
            now.saturating_sub(Duration::from_secs(3600)),
        );
        harness.settle();
        harness.advance(Duration::from_secs(60));

        assert!(harness.gadget(group, 1).is_some());
    }
}
