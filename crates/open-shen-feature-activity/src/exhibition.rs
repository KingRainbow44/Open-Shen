//! Exhibition values, official `PlayerExhibitionComp`, and the save part that holds them.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::{ExhibitionSeriesType, ExhibitionServerTrigger, ExhibitionTables};
use open_shen_types::{DungeonId, GroupId, Uid};
use tracing::debug;

use crate::event::ExhibitionAccumulated;
use crate::ids::{ActivityId, ExhibitionId, ExhibitionSeriesId};
use crate::proto::{ExhibitionBin, ExhibitionsCompBin};
use crate::record::Activities;
use crate::watcher;

/// Official `player_exhibition_data_map_`'s size limit.
const MAX_PENDING_UIDS: usize = 1000;

/// Official `ExhibitionSeriesType` with its `series_param`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeriesKind {
    Permanent,
    /// Takes writes while the activity's record is opening.
    Activity(ActivityId),
    /// Takes writes while the player stands in the dungeon.
    Dungeon(DungeonId),
}

/// The binding crate's answers; until it installs them no player stands in a dungeon.
#[derive(Resource, Clone, Copy)]
pub struct ExhibitionReads {
    pub cur_dungeon: fn(&World, Entity) -> Option<DungeonId>,
}

impl Default for ExhibitionReads {
    fn default() -> Self {
        Self {
            cur_dungeon: |_, _| None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExhibitionValue {
    /// The per-run value scripts and refreshes clear.
    pub replaceable: u32,
    pub accumulable: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExhibitionField {
    Replaceable,
    Accumulable,
}

/// One landed write, what official's watcher triggers read.
#[derive(Debug)]
pub(crate) struct ExhibitionChange {
    pub(crate) id: ExhibitionId,
    pub(crate) field: ExhibitionField,
    pub(crate) before: u32,
    pub(crate) after: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExhibitionRefusal {
    UnknownKey(String),
    /// The key's storage row lists neither the group nor any of its tags.
    NotWriter(String),
    UnknownSeries(ExhibitionSeriesId),
    NotPermanent(ExhibitionSeriesId),
    /// Official `series_exhibition_map` has no entry: no exhibition row names the series.
    EmptySeries(ExhibitionSeriesId),
    /// A play's held writes already span 1000 uids.
    PendingFull,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Exhibitions(BTreeMap<ExhibitionId, ExhibitionValue>);

/// Official `ExhibitionTemporaryData`: writes held per uid and key until their play succeeds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingExhibition(BTreeMap<Uid, BTreeMap<String, ExhibitionValue>>);

impl PendingExhibition {
    /// Official checks the cap before the insert, so a held uid is refused at it too.
    pub fn add(
        &mut self,
        uid: Uid,
        key: &str,
        field: ExhibitionField,
        value: u32,
    ) -> Result<(), ExhibitionRefusal> {
        if self.0.len() >= MAX_PENDING_UIDS {
            return Err(ExhibitionRefusal::PendingFull);
        }

        let held = self.0.entry(uid).or_default();
        held.entry(key.to_owned()).or_default().add(field, value);
        Ok(())
    }

    /// Adds `uid`'s held writes to every id of each key through `add`, then forgets them.
    pub fn flush(&mut self, world: &mut World, uid: Uid, player: Entity) {
        let Some(writes) = self.0.remove(&uid) else {
            return;
        };

        for (key, held) in writes {
            let fields = [
                (ExhibitionField::Replaceable, held.replaceable),
                (ExhibitionField::Accumulable, held.accumulable),
            ];
            for id in key_ids(world, &key) {
                for (field, value) in fields {
                    if value != 0 {
                        add(world, player, id, field, value);
                    }
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Official `getSeriesIdByExhibitionId` then the series row; none without either row.
pub fn series_kind(world: &World, id: ExhibitionId) -> Option<SeriesKind> {
    let tables = tables(world);
    let series_id = tables.exhibitions.get(id.0)?.series_id;
    kind_of(tables, ExhibitionSeriesId(series_id))
}

/// Official `checkLuaWriteExhibition`, with the writing group's block entry tags.
pub fn check_lua_write(
    world: &World,
    key: &str,
    group: GroupId,
    group_tags: &[u32],
) -> Result<(), ExhibitionRefusal> {
    if tables(world).lua_writable(key, group, group_tags) {
        Ok(())
    } else {
        Err(ExhibitionRefusal::NotWriter(key.to_owned()))
    }
}

pub fn value(world: &World, player: Entity, id: ExhibitionId) -> ExhibitionValue {
    let held = world.get::<Exhibitions>(player);
    held.and_then(|held| held.0.get(&id))
        .copied()
        .unwrap_or_default()
}

/// Official `internalAdd*Data`: saturating, watched, and false unless the id's series is active.
pub fn add(
    world: &mut World,
    player: Entity,
    id: ExhibitionId,
    field: ExhibitionField,
    value: u32,
) -> bool {
    if !is_active(world, player, id) {
        return false;
    }
    let Some(mut held) = exhibitions_mut(world, player) else {
        return false;
    };
    let (before, after) = held.0.entry(id).or_default().add(field, value);

    let change = ExhibitionChange {
        id,
        field,
        before,
        after,
    };
    watcher::on_exhibition_added(world, player, &change);
    announce_accumulated(world, player, &change);

    true
}

/// For the quests' `EXHIBITION_ACCUMULATE_GT_EQ`, which reads the value after the write.
fn announce_accumulated(world: &mut World, player: Entity, change: &ExhibitionChange) {
    if change.field != ExhibitionField::Accumulable {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let accumulated = ExhibitionAccumulated {
        uid,
        exhibition_id: change.id.0,
        accumulable: change.after,
    };

    emit(world, accumulated);
}

/// Official `add*DataByLuaTrigger` after its write check: every id the key names.
pub fn add_by_key(
    world: &mut World,
    player: Entity,
    key: &str,
    field: ExhibitionField,
    value: u32,
) -> Result<(), ExhibitionRefusal> {
    for id in known_key(world, key)? {
        add(world, player, id, field, value);
    }
    Ok(())
}

/// Official `getReplaceableValueWithParam`: 0 for several ids, none for no id (official reads 0).
pub(crate) fn server_replaceable(
    world: &World,
    player: Entity,
    param: u32,
    trigger: ExhibitionServerTrigger,
) -> Option<u32> {
    match server_ids(world, param, trigger)[..] {
        [] => None,
        [id] => Some(value(world, player, id).replaceable),
        _ => Some(0),
    }
}

/// Whether the key names an id and every one still holds accumulable 0.
pub(crate) fn server_accumulable_unset(
    world: &World,
    player: Entity,
    param: u32,
    trigger: ExhibitionServerTrigger,
) -> bool {
    let ids = server_ids(world, param, trigger);
    let unset = |id: &ExhibitionId| value(world, player, *id).accumulable == 0;
    !ids.is_empty() && ids.iter().all(unset)
}

/// Official `setReplaceableDataWithParam`: the value replaces what each id held.
pub(crate) fn set_server_replaceable(
    world: &mut World,
    player: Entity,
    param: u32,
    trigger: ExhibitionServerTrigger,
    value: u32,
) {
    for id in server_ids(world, param, trigger) {
        if let Some(change) = set_replaceable(world, player, id, |_| value) {
            watcher::on_exhibition_added(world, player, &change);
        }
    }
}

/// Official `setMaxReplaceableDataWithParam`.
pub(crate) fn set_server_max_replaceable(
    world: &mut World,
    player: Entity,
    param: u32,
    trigger: ExhibitionServerTrigger,
    value: u32,
) {
    for id in server_ids(world, param, trigger) {
        if let Some(change) = set_replaceable(world, player, id, |held| held.max(value)) {
            watcher::on_exhibition_added(world, player, &change);
        }
    }
}

/// Official `addSuccessTimesWithParam`: an accumulable `add` on each id.
pub(crate) fn add_server_accumulable(
    world: &mut World,
    player: Entity,
    param: u32,
    trigger: ExhibitionServerTrigger,
    value: u32,
) {
    for id in server_ids(world, param, trigger) {
        if add(world, player, id, ExhibitionField::Accumulable, value) {
            debug!("exhibition {} accumulable +{value} by server key", id.0);
        }
    }
}

/// Official `setMaxReplaceableDataByMapWithParam`: each id's reactions summed; no watcher hears it.
pub(crate) fn set_server_max_reactions(
    world: &mut World,
    player: Entity,
    param: u32,
    counts: &BTreeMap<u32, u32>,
) {
    let trigger = ExhibitionServerTrigger::MistTrialElementReactionCount;
    for id in server_ids(world, param, trigger) {
        let Some(reactions) = tables(world).reaction_set(id.0) else {
            continue;
        };
        let sum = reactions
            .iter()
            .filter_map(|reaction| counts.get(reaction))
            .fold(0_u32, |sum, count| sum.saturating_add(*count));
        set_replaceable(world, player, id, |held| held.max(sum));
    }
}

/// Official `internalSet*ReplaceableData`: `next` of the held value, on an active series only.
fn set_replaceable(
    world: &mut World,
    player: Entity,
    id: ExhibitionId,
    next: impl FnOnce(u32) -> u32,
) -> Option<ExhibitionChange> {
    if !is_active(world, player, id) {
        return None;
    }
    let mut held = exhibitions_mut(world, player)?;
    let value = held.0.entry(id).or_default();
    let before = value.replaceable;
    value.replaceable = next(before);

    debug!(
        "exhibition {} replaceable {before} -> {} by server key",
        id.0, value.replaceable
    );
    Some(ExhibitionChange {
        id,
        field: ExhibitionField::Replaceable,
        before,
        after: value.replaceable,
    })
}

/// Official `internalClearReplaceableData`: only an id of an active series.
pub fn clear_replaceable(world: &mut World, player: Entity, id: ExhibitionId) {
    if !is_active(world, player, id) {
        return;
    }
    if let Some(mut held) = world.get_mut::<Exhibitions>(player)
        && let Some(value) = held.0.get_mut(&id)
    {
        value.replaceable = 0;
    }
}

pub fn clear_replaceable_by_key(
    world: &mut World,
    player: Entity,
    key: &str,
) -> Result<(), ExhibitionRefusal> {
    for id in known_key(world, key)? {
        clear_replaceable(world, player, id);
    }
    Ok(())
}

/// Official `clearSeriesExhibitionData` behind `ClearPermanentSeriesExhibitionData`.
pub fn clear_permanent_series(
    world: &mut World,
    player: Entity,
    series: ExhibitionSeriesId,
) -> Result<(), ExhibitionRefusal> {
    match kind_of(tables(world), series) {
        None => return Err(ExhibitionRefusal::UnknownSeries(series)),
        Some(SeriesKind::Permanent) => {}
        Some(_) => return Err(ExhibitionRefusal::NotPermanent(series)),
    }

    let ids = series_ids(world, series);
    if ids.is_empty() {
        return Err(ExhibitionRefusal::EmptySeries(series));
    }
    erase(world, player, &ids);
    Ok(())
}

/// Official `clearLastScheduleExhibitionData`: a new schedule erases its `refreshEachTime` series.
pub(crate) fn on_activity_started(world: &mut World, player: Entity, activity: ActivityId) {
    let tables = tables(world);
    let refreshed = tables.series.iter().filter(|row| {
        row.series_type == ExhibitionSeriesType::Activity
            && row.open_param == activity.0
            && row.refresh_each_time
    });
    let ids: Vec<ExhibitionId> = refreshed
        .flat_map(|row| tables.series_exhibitions(row.series_id))
        .map(|&id| ExhibitionId(id))
        .collect();
    erase(world, player, &ids);
}

/// Official `onEnterScene` of a dungeon: its series' replaceable values go back to 0.
pub fn on_dungeon_entered(world: &mut World, player: Entity, dungeon: DungeonId) {
    let series = tables(world).series.iter().find(|row| {
        row.series_type == ExhibitionSeriesType::Dungeon && row.open_param == dungeon.0
    });
    let Some(series) = series.map(|row| ExhibitionSeriesId(row.series_id)) else {
        return;
    };
    let ids = series_ids(world, series);

    debug!(
        "dungeon {dungeon} zeroed the replaceable values of series {}",
        series.0
    );
    let Some(mut held) = world.get_mut::<Exhibitions>(player) else {
        return;
    };
    for id in ids {
        if let Some(value) = held.0.get_mut(&id) {
            value.replaceable = 0;
        }
    }
}

impl ExhibitionValue {
    /// The field before and after the saturating add.
    fn add(&mut self, field: ExhibitionField, value: u32) -> (u32, u32) {
        let held = match field {
            ExhibitionField::Replaceable => &mut self.replaceable,
            ExhibitionField::Accumulable => &mut self.accumulable,
        };
        let before = *held;
        *held = held.saturating_add(value);

        (before, *held)
    }
}

/// Official `isInActiveSeries`; an id with no series row is never active.
fn is_active(world: &World, player: Entity, id: ExhibitionId) -> bool {
    match series_kind(world, id) {
        Some(SeriesKind::Permanent) => true,
        Some(SeriesKind::Activity(activity)) => {
            let now = world.resource::<WallClock>().now();
            let activities = world.get::<Activities>(player);
            let record = activities.and_then(|activities| activities.get(activity));
            record.is_some_and(|record| record.is_opening(now))
        }
        Some(SeriesKind::Dungeon(dungeon)) => {
            let reads = world.resource::<ExhibitionReads>();
            (reads.cur_dungeon)(world, player) == Some(dungeon)
        }
        None => false,
    }
}

fn kind_of(tables: &ExhibitionTables, series: ExhibitionSeriesId) -> Option<SeriesKind> {
    let row = tables.series.get(series.0)?;
    let kind = match row.series_type {
        ExhibitionSeriesType::Permanent => SeriesKind::Permanent,
        ExhibitionSeriesType::Activity => SeriesKind::Activity(ActivityId(row.open_param)),
        ExhibitionSeriesType::Dungeon => SeriesKind::Dungeon(DungeonId(row.open_param)),
    };
    Some(kind)
}

fn key_ids(world: &World, key: &str) -> Vec<ExhibitionId> {
    let ids = tables(world).lua_key_exhibitions(key);
    ids.iter().map(|&id| ExhibitionId(id)).collect()
}

fn known_key(world: &World, key: &str) -> Result<Vec<ExhibitionId>, ExhibitionRefusal> {
    let ids = key_ids(world, key);
    if ids.is_empty() {
        return Err(ExhibitionRefusal::UnknownKey(key.to_owned()));
    }
    Ok(ids)
}

fn server_ids(world: &World, param: u32, trigger: ExhibitionServerTrigger) -> Vec<ExhibitionId> {
    let ids = tables(world).server_key_exhibitions(param, trigger);
    ids.iter().map(|&id| ExhibitionId(id)).collect()
}

fn series_ids(world: &World, series: ExhibitionSeriesId) -> Vec<ExhibitionId> {
    let ids = tables(world).series_exhibitions(series.0);
    ids.iter().map(|&id| ExhibitionId(id)).collect()
}

/// Official `clearSeriesExhibitionData`: both values of each id go.
fn erase(world: &mut World, player: Entity, ids: &[ExhibitionId]) {
    if ids.is_empty() {
        return;
    }
    if let Some(mut held) = world.get_mut::<Exhibitions>(player) {
        held.0.retain(|id, _| !ids.contains(id));
    }
}

fn tables(world: &World) -> &ExhibitionTables {
    &world.resource::<GameData>().0.activity().exhibition
}

fn exhibitions_mut(world: &mut World, player: Entity) -> Option<Mut<'_, Exhibitions>> {
    let mut player = world.get_entity_mut(player).ok()?;
    if !player.contains::<Exhibitions>() {
        player.insert(Exhibitions::default());
    }
    player.into_mut::<Exhibitions>()
}

pub const EXHIBITIONS: PersistEntry = PersistEntry {
    tag: "feature-activity/exhibitions",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Exhibitions>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let exhibitions = cx.root().get::<Exhibitions>().cloned().unwrap_or_default();
    to_bin(&exhibitions).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let exhibitions = from_bin(ExhibitionsCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(exhibitions);
    Ok(())
}

fn to_bin(exhibitions: &Exhibitions) -> ExhibitionsCompBin {
    let values = exhibitions.0.iter().map(|(id, value)| ExhibitionBin {
        id: id.0,
        replaceable: value.replaceable,
        accumulable: value.accumulable,
        ..ExhibitionBin::default()
    });
    ExhibitionsCompBin {
        exhibitions: values.collect(),
        ..ExhibitionsCompBin::default()
    }
}

fn from_bin(bin: ExhibitionsCompBin) -> Exhibitions {
    let values = bin.exhibitions.into_iter().map(|held| {
        let value = ExhibitionValue {
            replaceable: held.replaceable,
            accumulable: held.accumulable,
        };
        (ExhibitionId(held.id), value)
    });
    Exhibitions(values.collect())
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{self as player_watcher, WatcherConfig, WatcherId, WatcherKind};
    use open_shen_resources::{TypeName, WatcherTriggerType};
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{
        BEGIN, Caught, DAY_MS, DUNGEON, DUNGEON_BLITZ, DUNGEON_BLITZ_KEY, EMPTY_SERIES, Harness,
        IDLESS_KEY, MIST_TRIAL, MIST_TRIAL_BLOW, MIST_TRIAL_DUNGEON, MIST_TRIAL_REACTIONS,
        MIST_TRIAL_SHORTEST, MIST_TRIAL_SUCCESS, MIST_TRIAL_TWIN_SHORTEST, NURSERY_FARM,
        NURSERY_FARM_KEY, NURSERY_GROUP, NURSERY_LEVEL, NURSERY_LEVEL_KEY, NURSERY_ODD,
        NURSERY_SERIES, NURSERY_SHARED, SHARED_KEY, SUMMER, SUMMER_BOAT_GUIDE, SUMMER_GUIDE,
        SUMMER_SHARED, UID, month,
    };

    const LEVEL: ExhibitionId = ExhibitionId(NURSERY_LEVEL);
    const FARM: ExhibitionId = ExhibitionId(NURSERY_FARM);
    const GUIDE: ExhibitionId = ExhibitionId(SUMMER_GUIDE);
    const BOAT: ExhibitionId = ExhibitionId(SUMMER_BOAT_GUIDE);
    const BLITZ: ExhibitionId = ExhibitionId(DUNGEON_BLITZ);
    const NURSERY: ExhibitionSeriesId = ExhibitionSeriesId(NURSERY_SERIES);

    /// Id 11601101, replaceable 3, accumulable 7.
    const GOLDEN: &[u8] = b"\x0a\x09\x08\xcd\x89\xc4\x05\x10\x03\x18\x07";

    /// Where `ExhibitionReads` puts the player in these tests.
    #[derive(Resource)]
    struct StandingIn(DungeonId);

    fn read(harness: &Harness, id: ExhibitionId) -> ExhibitionValue {
        value(&harness.world, harness.player, id)
    }

    fn write(harness: &mut Harness, id: ExhibitionId, field: ExhibitionField, value: u32) {
        let player = harness.player;
        add(&mut harness.world, player, id, field, value);
    }

    fn both(replaceable: u32, accumulable: u32) -> ExhibitionValue {
        ExhibitionValue {
            replaceable,
            accumulable,
        }
    }

    fn fill(harness: &mut Harness, ids: &[ExhibitionId]) {
        for &id in ids {
            write(harness, id, ExhibitionField::Replaceable, 4);
            write(harness, id, ExhibitionField::Accumulable, 6);
        }
    }

    fn replaceable_watcher(harness: &mut Harness, exhibition: u32, target: &str) -> WatcherId {
        let id = WatcherId::new(WatcherKind::BattlePass, 1);
        let trigger = WatcherTriggerType::ExhibitionReplaceableValueSettleNum;
        let config = WatcherConfig {
            trigger: TypeName::Known(trigger),
            params: [exhibition.to_string().as_str(), target, "", "", ""].map(Box::from),
            progress: 5,
        };
        player_watcher::add(&mut harness.world, harness.player, id, &config);
        id
    }

    fn watcher_cur(harness: &Harness, id: WatcherId) -> u32 {
        let progress = player_watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    #[test]
    fn a_server_set_replaces_the_value_and_a_set_max_keeps_the_higher() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let world = &mut harness.world;
        let shortest = ExhibitionServerTrigger::MistTrialShortestSuccessTime;
        let blow = ExhibitionServerTrigger::MistTrialStrongestBlow;

        set_server_replaceable(world, player, dungeon, shortest, 120);
        set_server_replaceable(world, player, dungeon, shortest, 150);
        set_server_max_replaceable(world, player, dungeon, blow, 900);
        set_server_max_replaceable(world, player, dungeon, blow, 500);

        assert_eq!(
            server_replaceable(world, player, dungeon, shortest),
            Some(150)
        );
        assert_eq!(server_replaceable(world, player, dungeon, blow), Some(900));
        let shortest = read(&harness, ExhibitionId(MIST_TRIAL_SHORTEST));
        assert_eq!(shortest, both(150, 0));
    }

    #[test]
    fn a_server_read_is_zero_for_several_ids_and_none_for_no_id() {
        let mut harness = Harness::open(MIST_TRIAL);
        let player = harness.player;
        let shortest = ExhibitionServerTrigger::MistTrialShortestSuccessTime;

        set_server_replaceable(&mut harness.world, player, 7102, shortest, 80);

        for twin in MIST_TRIAL_TWIN_SHORTEST {
            assert_eq!(read(&harness, ExhibitionId(twin)), both(80, 0));
        }
        assert_eq!(
            server_replaceable(&harness.world, player, 7102, shortest),
            Some(0)
        );
        assert_eq!(
            server_replaceable(&harness.world, player, 7199, shortest),
            None
        );
    }

    #[test]
    fn a_server_write_lands_only_while_the_series_activity_opens() {
        let mut harness = Harness::new();
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let world = &mut harness.world;
        let blow = ExhibitionServerTrigger::MistTrialStrongestBlow;
        let success = ExhibitionServerTrigger::MistTrialSuccess;

        set_server_replaceable(world, player, dungeon, blow, 7);
        add_server_accumulable(world, player, dungeon, success, 1);

        assert_eq!(read(&harness, ExhibitionId(MIST_TRIAL_BLOW)), both(0, 0));
        assert_eq!(read(&harness, ExhibitionId(MIST_TRIAL_SUCCESS)), both(0, 0));
    }

    #[test]
    fn an_accumulable_write_announces_the_value_after_it_and_a_replaceable_one_nothing() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let success = ExhibitionServerTrigger::MistTrialSuccess;
        let blow = ExhibitionServerTrigger::MistTrialStrongestBlow;

        add_server_accumulable(&mut harness.world, player, dungeon, success, 2);
        add_server_accumulable(&mut harness.world, player, dungeon, success, 3);
        set_server_replaceable(&mut harness.world, player, dungeon, blow, 7);
        harness.settle();

        let accumulated = &harness.world.resource::<Caught>().accumulated;
        let after = |accumulable| ExhibitionAccumulated {
            uid: UID,
            exhibition_id: MIST_TRIAL_SUCCESS,
            accumulable,
        };
        assert_eq!(accumulated[..], [after(2), after(5)]);
    }

    #[test]
    fn a_server_success_adds_to_the_accumulable_value() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let success = ExhibitionServerTrigger::MistTrialSuccess;

        add_server_accumulable(&mut harness.world, player, dungeon, success, 1);
        add_server_accumulable(&mut harness.world, player, dungeon, success, 1);

        assert_eq!(read(&harness, ExhibitionId(MIST_TRIAL_SUCCESS)), both(0, 2));
    }

    #[test]
    fn the_reaction_count_sums_its_reactions_and_keeps_the_higher_sum() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let reactions = ExhibitionId(MIST_TRIAL_REACTIONS);

        let counts = BTreeMap::from([(2, 3), (7, 4), (8, 9)]);
        set_server_max_reactions(&mut harness.world, player, dungeon, &counts);
        assert_eq!(read(&harness, reactions), both(7, 0));

        let fewer = BTreeMap::from([(2, 1)]);
        set_server_max_reactions(&mut harness.world, player, dungeon, &fewer);
        assert_eq!(read(&harness, reactions), both(7, 0));
    }

    #[test]
    fn a_reaction_count_write_moves_no_watcher() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let watcher = replaceable_watcher(&mut harness, MIST_TRIAL_REACTIONS, "5");

        let counts = BTreeMap::from([(2, 7)]);
        set_server_max_reactions(&mut harness.world, player, dungeon, &counts);
        harness.settle();

        assert_eq!(
            read(&harness, ExhibitionId(MIST_TRIAL_REACTIONS)),
            both(7, 0)
        );
        assert_eq!(watcher_cur(&harness, watcher), 0);
    }

    #[test]
    fn a_server_set_reports_each_crossing_to_the_watchers() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let watcher = replaceable_watcher(&mut harness, MIST_TRIAL_BLOW, "1000");
        let blow = ExhibitionServerTrigger::MistTrialStrongestBlow;

        set_server_max_replaceable(&mut harness.world, player, dungeon, blow, 1200);
        set_server_replaceable(&mut harness.world, player, dungeon, blow, 10);
        set_server_replaceable(&mut harness.world, player, dungeon, blow, 1000);
        harness.settle();

        assert_eq!(watcher_cur(&harness, watcher), 2);
    }

    #[test]
    fn a_key_write_adds_to_its_field_and_saturates() {
        let mut harness = Harness::new();
        let player = harness.player;
        let world = &mut harness.world;

        add_by_key(
            world,
            player,
            NURSERY_LEVEL_KEY,
            ExhibitionField::Replaceable,
            5,
        )
        .unwrap();
        add_by_key(
            world,
            player,
            NURSERY_LEVEL_KEY,
            ExhibitionField::Replaceable,
            3,
        )
        .unwrap();
        let field = ExhibitionField::Accumulable;
        add_by_key(world, player, NURSERY_LEVEL_KEY, field, u32::MAX).unwrap();
        add_by_key(world, player, NURSERY_LEVEL_KEY, field, 1).unwrap();

        assert_eq!(read(&harness, LEVEL), both(8, u32::MAX));
        assert_eq!(read(&harness, FARM), ExhibitionValue::default());
    }

    #[test]
    fn a_key_write_lands_on_each_id_of_the_key_whose_series_is_active() {
        let mut harness = Harness::new();
        let player = harness.player;
        let shared = |harness: &mut Harness| {
            let world = &mut harness.world;
            add_by_key(world, player, SHARED_KEY, ExhibitionField::Accumulable, 2).unwrap();
        };

        shared(&mut harness);
        assert_eq!(read(&harness, ExhibitionId(NURSERY_SHARED)).accumulable, 2);
        assert_eq!(read(&harness, ExhibitionId(SUMMER_SHARED)).accumulable, 0);
        harness.apply_next(vec![month(1, SUMMER)]);
        shared(&mut harness);

        assert_eq!(read(&harness, ExhibitionId(NURSERY_SHARED)).accumulable, 4);
        assert_eq!(read(&harness, ExhibitionId(SUMMER_SHARED)).accumulable, 2);
    }

    #[test]
    fn an_unknown_key_or_one_naming_no_id_is_refused_and_writes_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;
        let world = &mut harness.world;

        let unknown = add_by_key(world, player, "Nope", ExhibitionField::Replaceable, 1);
        let idless = add_by_key(world, player, IDLESS_KEY, ExhibitionField::Replaceable, 1);

        assert_eq!(unknown, Err(ExhibitionRefusal::UnknownKey("Nope".into())));
        assert_eq!(
            idless,
            Err(ExhibitionRefusal::UnknownKey(IDLESS_KEY.into()))
        );
        let held = harness.world.get::<Exhibitions>(player).cloned();
        assert_eq!(held.unwrap_or_default(), Exhibitions::default());
    }

    #[test]
    fn a_key_is_writable_only_by_a_group_or_tag_its_storage_row_lists() {
        let harness = Harness::new();
        let world = &harness.world;
        let other = GroupId(133_301_105);

        assert_eq!(
            check_lua_write(world, NURSERY_LEVEL_KEY, NURSERY_GROUP, &[]),
            Ok(())
        );
        assert_eq!(check_lua_write(world, SHARED_KEY, other, &[1, 3]), Ok(()));
        let refused = |key: &str| Err(ExhibitionRefusal::NotWriter(key.to_owned()));
        assert_eq!(
            check_lua_write(world, NURSERY_LEVEL_KEY, other, &[3]),
            refused(NURSERY_LEVEL_KEY)
        );
        assert_eq!(
            check_lua_write(world, SHARED_KEY, other, &[1]),
            refused(SHARED_KEY)
        );
        assert_eq!(
            check_lua_write(world, NURSERY_FARM_KEY, NURSERY_GROUP, &[3]),
            refused(NURSERY_FARM_KEY)
        );
    }

    #[test]
    fn an_activity_series_takes_writes_only_while_its_activity_is_opening() {
        let mut harness = Harness::new();
        write(&mut harness, GUIDE, ExhibitionField::Accumulable, 1);
        assert_eq!(read(&harness, GUIDE).accumulable, 0);

        harness.apply_next(vec![month(1, SUMMER)]);
        write(&mut harness, GUIDE, ExhibitionField::Accumulable, 1);
        assert_eq!(read(&harness, GUIDE).accumulable, 1);

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));
        write(&mut harness, GUIDE, ExhibitionField::Accumulable, 1);

        assert_eq!(read(&harness, GUIDE).accumulable, 1);
    }

    #[test]
    fn a_dungeon_series_takes_writes_only_inside_its_dungeon() {
        let mut harness = Harness::new();
        harness.world.insert_resource(ExhibitionReads {
            cur_dungeon: |world, _| world.get_resource::<StandingIn>().map(|at| at.0),
        });
        write(&mut harness, BLITZ, ExhibitionField::Replaceable, 1);

        harness
            .world
            .insert_resource(StandingIn(DungeonId(DUNGEON.0 + 1)));
        write(&mut harness, BLITZ, ExhibitionField::Replaceable, 2);
        assert_eq!(read(&harness, BLITZ), ExhibitionValue::default());
        harness.world.insert_resource(StandingIn(DUNGEON));
        let player = harness.player;
        let world = &mut harness.world;
        add_by_key(
            world,
            player,
            DUNGEON_BLITZ_KEY,
            ExhibitionField::Replaceable,
            4,
        )
        .unwrap();

        assert_eq!(
            series_kind(&harness.world, BLITZ),
            Some(SeriesKind::Dungeon(DUNGEON))
        );
        assert_eq!(read(&harness, BLITZ).replaceable, 4);
    }

    #[test]
    fn an_id_takes_the_series_its_row_names_and_one_without_a_row_takes_no_write() {
        let mut harness = Harness::new();
        let unknown = ExhibitionId(11_601_999);
        let odd = ExhibitionId(NURSERY_ODD);

        write(&mut harness, unknown, ExhibitionField::Replaceable, 4);
        write(&mut harness, odd, ExhibitionField::Replaceable, 4);

        assert_eq!(series_kind(&harness.world, unknown), None);
        assert_eq!(read(&harness, unknown), ExhibitionValue::default());
        assert_eq!(
            series_kind(&harness.world, odd),
            Some(SeriesKind::Permanent)
        );
        assert_eq!(read(&harness, odd).replaceable, 4);
        assert_eq!(
            series_kind(&harness.world, GUIDE),
            Some(SeriesKind::Activity(ActivityId(SUMMER)))
        );
    }

    #[test]
    fn clearing_a_key_zeroes_only_the_replaceable_value() {
        let mut harness = Harness::new();
        write(&mut harness, LEVEL, ExhibitionField::Replaceable, 6);
        write(&mut harness, LEVEL, ExhibitionField::Accumulable, 2);
        let player = harness.player;

        clear_replaceable_by_key(&mut harness.world, player, NURSERY_LEVEL_KEY).unwrap();
        let unknown = clear_replaceable_by_key(&mut harness.world, player, "Nope");

        assert_eq!(read(&harness, LEVEL), both(0, 2));
        assert_eq!(unknown, Err(ExhibitionRefusal::UnknownKey("Nope".into())));
    }

    #[test]
    fn clearing_a_permanent_series_erases_its_values_and_refuses_any_other() {
        let mut harness = Harness::open(SUMMER);
        fill(
            &mut harness,
            &[LEVEL, FARM, ExhibitionId(NURSERY_ODD), GUIDE],
        );
        let player = harness.player;
        let world = &mut harness.world;

        let cleared = clear_permanent_series(world, player, NURSERY);
        let summer = clear_permanent_series(world, player, ExhibitionSeriesId(11401));
        let unknown = clear_permanent_series(world, player, ExhibitionSeriesId(99_999));

        assert_eq!(cleared, Ok(()));
        assert_eq!(read(&harness, LEVEL), ExhibitionValue::default());
        assert_eq!(read(&harness, FARM), ExhibitionValue::default());
        assert_eq!(
            read(&harness, ExhibitionId(NURSERY_ODD)),
            ExhibitionValue::default()
        );
        assert_eq!(read(&harness, GUIDE), both(4, 6));
        assert_eq!(
            summer,
            Err(ExhibitionRefusal::NotPermanent(ExhibitionSeriesId(11401)))
        );
        assert_eq!(
            unknown,
            Err(ExhibitionRefusal::UnknownSeries(ExhibitionSeriesId(99_999)))
        );
    }

    #[test]
    fn clearing_a_permanent_series_no_exhibition_names_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player;
        let empty = ExhibitionSeriesId(EMPTY_SERIES);

        let refused = clear_permanent_series(&mut harness.world, player, empty);

        assert_eq!(refused, Err(ExhibitionRefusal::EmptySeries(empty)));
    }

    #[test]
    fn a_new_schedule_erases_the_refreshed_series_of_its_activity_and_keeps_the_rest() {
        let mut harness = Harness::open(SUMMER);
        fill(&mut harness, &[GUIDE, BOAT, LEVEL]);

        harness.apply_next(vec![month(2, SUMMER)]);

        assert_eq!(read(&harness, GUIDE), ExhibitionValue::default());
        assert_eq!(read(&harness, BOAT), both(4, 6));
        assert_eq!(read(&harness, LEVEL), both(4, 6));
    }

    #[test]
    fn entering_a_dungeon_zeroes_the_replaceable_values_of_its_series_only() {
        let mut harness = Harness::open(SUMMER);
        harness.world.insert_resource(ExhibitionReads {
            cur_dungeon: |_, _| Some(DUNGEON),
        });
        fill(&mut harness, &[BLITZ, GUIDE]);
        let player = harness.player;

        on_dungeon_entered(&mut harness.world, player, DungeonId(DUNGEON.0 + 1));
        assert_eq!(read(&harness, BLITZ), both(4, 6));
        on_dungeon_entered(&mut harness.world, player, DUNGEON);

        assert_eq!(read(&harness, BLITZ), both(0, 6));
        assert_eq!(read(&harness, GUIDE), both(4, 6));
    }

    #[test]
    fn pending_writes_reach_the_player_only_when_flushed_and_only_once() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut pending = PendingExhibition::default();
        let writes = [
            (UID, NURSERY_LEVEL_KEY, ExhibitionField::Replaceable, 2),
            (UID, NURSERY_LEVEL_KEY, ExhibitionField::Replaceable, 2),
            (UID, NURSERY_FARM_KEY, ExhibitionField::Accumulable, 1),
            (UID, IDLESS_KEY, ExhibitionField::Accumulable, 1),
            (Uid(3), NURSERY_LEVEL_KEY, ExhibitionField::Replaceable, 7),
        ];
        for (uid, key, field, value) in writes {
            pending.add(uid, key, field, value).unwrap();
        }
        assert_eq!(read(&harness, LEVEL), ExhibitionValue::default());

        pending.flush(&mut harness.world, Uid(2), player);
        assert_eq!(read(&harness, LEVEL), ExhibitionValue::default());

        pending.flush(&mut harness.world, UID, player);
        pending.flush(&mut harness.world, UID, player);

        assert_eq!(read(&harness, LEVEL).replaceable, 4);
        assert_eq!(read(&harness, FARM).accumulable, 1);
        assert!(!pending.is_empty());
        pending.flush(&mut harness.world, Uid(3), player);
        assert!(pending.is_empty());
    }

    #[test]
    fn a_held_key_naming_two_ids_lands_on_both_at_the_flush() {
        let mut harness = Harness::open(SUMMER);
        let player = harness.player;
        let mut pending = PendingExhibition::default();
        pending
            .add(UID, SHARED_KEY, ExhibitionField::Accumulable, 3)
            .unwrap();

        pending.flush(&mut harness.world, UID, player);

        assert_eq!(read(&harness, ExhibitionId(NURSERY_SHARED)).accumulable, 3);
        assert_eq!(read(&harness, ExhibitionId(SUMMER_SHARED)).accumulable, 3);
    }

    #[test]
    fn a_pending_play_holding_1000_uids_refuses_every_write() {
        let mut pending = PendingExhibition::default();
        let key = NURSERY_LEVEL_KEY;
        for uid in 1..=1000 {
            pending
                .add(Uid(uid), key, ExhibitionField::Replaceable, 1)
                .unwrap();
        }

        let refused = pending.add(Uid(1), key, ExhibitionField::Replaceable, 1);
        assert_eq!(refused, Err(ExhibitionRefusal::PendingFull));
        let refused = pending.add(Uid(1001), key, ExhibitionField::Accumulable, 1);
        assert_eq!(refused, Err(ExhibitionRefusal::PendingFull));
    }

    #[test]
    fn exhibitions_survive_a_relog() {
        let mut harness = Harness::new();
        write(&mut harness, LEVEL, ExhibitionField::Replaceable, 9);

        harness.relog();

        assert_eq!(read(&harness, LEVEL).replaceable, 9);
    }

    #[test]
    fn exhibitions_part_matches_the_golden_bytes() {
        let exhibitions = Exhibitions(BTreeMap::from([(LEVEL, both(3, 7))]));
        let mut bytes = Vec::new();
        to_bin(&exhibitions).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        let decoded = from_bin(ExhibitionsCompBin::decode(GOLDEN).unwrap());
        assert_eq!(decoded, exhibitions);
    }
}
