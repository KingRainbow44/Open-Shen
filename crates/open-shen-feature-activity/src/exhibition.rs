//! Exhibition values, official `PlayerExhibitionComp`, and the save part that holds them.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::Uid;

use crate::ids::{ActivityId, ExhibitionId, ExhibitionSeriesId};
use crate::proto::{ExhibitionBin, ExhibitionsCompBin};
use crate::record::Activities;
use crate::watcher;

/// Official `PlayerExhibitionExcelConfig`'s Lua keys, server-only; those 7.2 scripts write.
const LUA_KEYS: &[(&str, u32)] = &[
    ("Activity_SummerTimeV2_BoatRace_Guide1", 11_405_108),
    ("Activity_SummerTimeV2_BoatRace_Guide2", 11_405_109),
    ("Activity_SummerTimeV2_BoatRace_Guide3", 11_405_110),
    ("Activity_SummerTimeV2_Fischl_Guide1", 11_403_109),
    ("Activity_SummerTimeV2_Kazuha_Guide1", 11_401_108),
    ("Activity_SummerTimeV2_Kazuha_Guide2", 11_401_109),
    ("Activity_SummerTimeV2_Mona_Guide1", 11_402_108),
    ("Activity_SummerTimeV2_Mona_Guide2", 11_402_109),
    ("Activity_SummerTimeV2_Xinyan_Guide1", 11_404_109),
    ("Activity_SummerTimeV2_Xinyan_Guide2", 11_404_110),
    ("Permanent_SumeruNurseryPlay_FarmCount", 11_601_102),
    ("Permanent_SumeruNurseryPlay_LevelCount", 11_601_101),
    ("hunter_catch_multiple_prey_max", 10_102_039),
    ("hunter_catch_sum", 10_102_027),
    ("hunter_miss_all", 10_102_007),
    ("hunter_miss_none", 10_102_004),
    ("hunter_miss_one", 10_102_005),
    ("hunter_miss_two", 10_102_006),
    ("hunter_win_by_EX", 10_102_019),
    ("hunter_win_in_time", 10_102_020),
    ("is_hunter", 10_102_036),
    ("prey_alive_only", 10_102_008),
    ("prey_alive_win", 10_102_010),
    ("prey_dead_win", 10_102_011),
    ("prey_keep_invisible", 10_102_041),
    ("prey_win_by_detect", 10_102_022),
    ("prey_win_by_guide", 10_102_021),
    ("prey_win_in_transfer", 10_102_037),
    ("prey_win_without_skill", 10_102_016),
];

/// `SUMMER_TIME_2_8`, the one activity whose watchers read series 11401 to 11405.
const SUMMER_TIME_2_8: ActivityId = ActivityId(2014);

/// The hide and seek activity whose maps run `V3_3/HideAndSeek_Gallery_V3`, series 10102's.
const HIDE_AND_SEEK_V3: ActivityId = ActivityId(5111);

/// Official `ExhibitionSeriesExcelConfig`, server-only; kinds from key prefixes and watchers.
const SERIES: &[(u32, SeriesKind)] = &[
    (10102, SeriesKind::Activity(HIDE_AND_SEEK_V3)),
    (11401, SeriesKind::Activity(SUMMER_TIME_2_8)),
    (11402, SeriesKind::Activity(SUMMER_TIME_2_8)),
    (11403, SeriesKind::Activity(SUMMER_TIME_2_8)),
    (11404, SeriesKind::Activity(SUMMER_TIME_2_8)),
    (11405, SeriesKind::Activity(SUMMER_TIME_2_8)),
    (11601, SeriesKind::Permanent),
];

/// Official `player_exhibition_data_map_`'s size limit.
const MAX_PENDING_UIDS: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeriesKind {
    Permanent,
    /// Takes writes while the activity's record is opening.
    Activity(ActivityId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExhibitionValue {
    /// The per-run value scripts clear.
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
    UnknownSeries(ExhibitionSeriesId),
    NotPermanent(ExhibitionSeriesId),
    /// A play's held writes already span 1000 uids.
    PendingFull,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Exhibitions(BTreeMap<ExhibitionId, ExhibitionValue>);

/// Official `ExhibitionTemporaryData`: writes held per uid until their play succeeds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingExhibition(BTreeMap<Uid, BTreeMap<ExhibitionId, ExhibitionValue>>);

impl PendingExhibition {
    /// Official checks the cap before the insert, so a held uid is refused at it too.
    pub fn add(
        &mut self,
        uid: Uid,
        id: ExhibitionId,
        field: ExhibitionField,
        value: u32,
    ) -> Result<(), ExhibitionRefusal> {
        if self.0.len() >= MAX_PENDING_UIDS {
            return Err(ExhibitionRefusal::PendingFull);
        }

        let held = self.0.entry(uid).or_default().entry(id).or_default();
        held.add(field, value);
        Ok(())
    }

    /// Adds `uid`'s held writes to `player` through `add`, then forgets them.
    pub fn flush(&mut self, world: &mut World, uid: Uid, player: Entity) {
        let Some(writes) = self.0.remove(&uid) else {
            return;
        };

        for (id, held) in writes {
            let fields = [
                (ExhibitionField::Replaceable, held.replaceable),
                (ExhibitionField::Accumulable, held.accumulable),
            ];
            for (field, value) in fields {
                if value != 0 {
                    add(world, player, id, field, value);
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub fn lua_key(key: &str) -> Option<ExhibitionId> {
    let (_, id) = LUA_KEYS.iter().find(|(known, _)| *known == key)?;
    Some(ExhibitionId(*id))
}

pub fn series_kind(id: ExhibitionId) -> Option<SeriesKind> {
    kind_of(id.series())
}

pub fn value(world: &World, player: Entity, id: ExhibitionId) -> ExhibitionValue {
    let held = world.get::<Exhibitions>(player);
    held.and_then(|held| held.0.get(&id))
        .copied()
        .unwrap_or_default()
}

/// Official `internalAdd*Data`: saturating, dropped unless the id's series is active, then watched.
pub fn add(
    world: &mut World,
    player: Entity,
    id: ExhibitionId,
    field: ExhibitionField,
    value: u32,
) {
    if !is_active(world, player, id) {
        return;
    }
    let Some(mut held) = exhibitions_mut(world, player) else {
        return;
    };
    let (before, after) = held.0.entry(id).or_default().add(field, value);

    let change = ExhibitionChange {
        id,
        field,
        before,
        after,
    };
    watcher::on_exhibition_added(world, player, &change);
}

pub fn add_by_key(
    world: &mut World,
    player: Entity,
    key: &str,
    field: ExhibitionField,
    value: u32,
) -> Result<(), ExhibitionRefusal> {
    let id = known_key(key)?;
    add(world, player, id, field, value);
    Ok(())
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
    let id = known_key(key)?;
    clear_replaceable(world, player, id);
    Ok(())
}

/// Official `clearSeriesExhibitionData` behind `ClearPermanentSeriesExhibitionData`.
pub fn clear_permanent_series(
    world: &mut World,
    player: Entity,
    series: ExhibitionSeriesId,
) -> Result<(), ExhibitionRefusal> {
    match kind_of(series) {
        None => return Err(ExhibitionRefusal::UnknownSeries(series)),
        Some(SeriesKind::Activity(_)) => return Err(ExhibitionRefusal::NotPermanent(series)),
        Some(SeriesKind::Permanent) => {}
    }
    if let Some(mut held) = world.get_mut::<Exhibitions>(player) {
        held.0.retain(|id, _| id.series() != series);
    }

    Ok(())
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

fn kind_of(series: ExhibitionSeriesId) -> Option<SeriesKind> {
    let (_, kind) = SERIES.iter().find(|(known, _)| *known == series.0)?;
    Some(*kind)
}

fn known_key(key: &str) -> Result<ExhibitionId, ExhibitionRefusal> {
    lua_key(key).ok_or_else(|| ExhibitionRefusal::UnknownKey(key.to_owned()))
}

/// Official `isInActiveSeries`; an id of no recovered series is never active.
fn is_active(world: &World, player: Entity, id: ExhibitionId) -> bool {
    match series_kind(id) {
        Some(SeriesKind::Permanent) => true,
        Some(SeriesKind::Activity(activity)) => {
            let now = world.resource::<WallClock>().now();
            let activities = world.get::<Activities>(player);
            let record = activities.and_then(|activities| activities.get(activity));
            record.is_some_and(|record| record.is_opening(now))
        }
        None => false,
    }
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
    use std::collections::BTreeSet;

    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{BEGIN, DAY_MS, Harness, SUMMER, UID, month};

    const LEVEL_KEY: &str = "Permanent_SumeruNurseryPlay_LevelCount";
    const LEVEL: ExhibitionId = ExhibitionId(11_601_101);
    const FARM: ExhibitionId = ExhibitionId(11_601_102);
    const KAZUHA_GUIDE: ExhibitionId = ExhibitionId(11_401_108);
    const NURSERY: ExhibitionSeriesId = ExhibitionSeriesId(11601);

    /// Id 11601101, replaceable 3, accumulable 7.
    const GOLDEN: &[u8] = b"\x0a\x09\x08\xcd\x89\xc4\x05\x10\x03\x18\x07";

    fn read(harness: &Harness, id: ExhibitionId) -> ExhibitionValue {
        value(&harness.world, harness.player, id)
    }

    fn write(harness: &mut Harness, id: ExhibitionId, field: ExhibitionField, value: u32) {
        let player = harness.player;
        add(&mut harness.world, player, id, field, value);
    }

    #[test]
    fn a_key_write_adds_to_its_field_and_saturates() {
        let mut harness = Harness::new();
        let player = harness.player;
        let world = &mut harness.world;

        add_by_key(world, player, LEVEL_KEY, ExhibitionField::Replaceable, 5).unwrap();
        add_by_key(world, player, LEVEL_KEY, ExhibitionField::Replaceable, 3).unwrap();
        add_by_key(
            world,
            player,
            LEVEL_KEY,
            ExhibitionField::Accumulable,
            u32::MAX,
        )
        .unwrap();
        add_by_key(world, player, LEVEL_KEY, ExhibitionField::Accumulable, 1).unwrap();

        let expected = ExhibitionValue {
            replaceable: 8,
            accumulable: u32::MAX,
        };
        assert_eq!(read(&harness, LEVEL), expected);
        assert_eq!(read(&harness, FARM), ExhibitionValue::default());
    }

    #[test]
    fn an_unknown_key_is_refused_and_writes_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;

        let refused = add_by_key(
            &mut harness.world,
            player,
            "Nope",
            ExhibitionField::Replaceable,
            1,
        );

        assert_eq!(refused, Err(ExhibitionRefusal::UnknownKey("Nope".into())));
        let held = harness.world.get::<Exhibitions>(player).cloned();
        assert_eq!(held.unwrap_or_default(), Exhibitions::default());
    }

    #[test]
    fn an_activity_series_takes_writes_only_while_its_activity_is_opening() {
        let mut harness = Harness::new();
        write(&mut harness, KAZUHA_GUIDE, ExhibitionField::Accumulable, 1);
        assert_eq!(read(&harness, KAZUHA_GUIDE).accumulable, 0);

        harness.apply_next(vec![month(1, SUMMER)]);
        write(&mut harness, KAZUHA_GUIDE, ExhibitionField::Accumulable, 1);
        assert_eq!(read(&harness, KAZUHA_GUIDE).accumulable, 1);

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));
        write(&mut harness, KAZUHA_GUIDE, ExhibitionField::Accumulable, 1);

        assert_eq!(read(&harness, KAZUHA_GUIDE).accumulable, 1);
    }

    #[test]
    fn an_unknown_series_takes_no_write() {
        let mut harness = Harness::new();
        let unknown = ExhibitionId(99_999_001);

        write(&mut harness, unknown, ExhibitionField::Replaceable, 4);

        assert_eq!(series_kind(unknown), None);
        assert_eq!(read(&harness, unknown), ExhibitionValue::default());
    }

    #[test]
    fn clearing_a_key_zeroes_only_the_replaceable_value() {
        let mut harness = Harness::new();
        write(&mut harness, LEVEL, ExhibitionField::Replaceable, 6);
        write(&mut harness, LEVEL, ExhibitionField::Accumulable, 2);
        let player = harness.player;

        clear_replaceable_by_key(&mut harness.world, player, LEVEL_KEY).unwrap();
        let unknown = clear_replaceable_by_key(&mut harness.world, player, "Nope");

        let expected = ExhibitionValue {
            replaceable: 0,
            accumulable: 2,
        };
        assert_eq!(read(&harness, LEVEL), expected);
        assert_eq!(unknown, Err(ExhibitionRefusal::UnknownKey("Nope".into())));
    }

    #[test]
    fn clearing_a_permanent_series_erases_its_values_and_refuses_any_other() {
        let mut harness = Harness::open(SUMMER);
        write(&mut harness, LEVEL, ExhibitionField::Replaceable, 6);
        write(&mut harness, FARM, ExhibitionField::Accumulable, 2);
        write(&mut harness, KAZUHA_GUIDE, ExhibitionField::Accumulable, 1);
        let player = harness.player;
        let world = &mut harness.world;

        let cleared = clear_permanent_series(world, player, NURSERY);
        let summer = clear_permanent_series(world, player, KAZUHA_GUIDE.series());
        let unknown = clear_permanent_series(world, player, ExhibitionSeriesId(99_999));

        assert_eq!(cleared, Ok(()));
        assert_eq!(read(&harness, LEVEL), ExhibitionValue::default());
        assert_eq!(read(&harness, FARM), ExhibitionValue::default());
        assert_eq!(read(&harness, KAZUHA_GUIDE).accumulable, 1);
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
    fn the_recovered_keys_name_ids_of_known_series() {
        let keys: BTreeSet<&str> = LUA_KEYS.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys.len(), LUA_KEYS.len());

        for (key, id) in LUA_KEYS {
            assert_eq!(lua_key(key), Some(ExhibitionId(*id)), "{key}");
            assert!(series_kind(ExhibitionId(*id)).is_some(), "{key}");
        }
        assert_eq!(series_kind(LEVEL), Some(SeriesKind::Permanent));
        assert_eq!(
            series_kind(KAZUHA_GUIDE),
            Some(SeriesKind::Activity(ActivityId(SUMMER)))
        );
    }

    #[test]
    fn the_hide_and_seek_keys_name_series_10102_of_activity_5111() {
        let keys = ["is_hunter", "hunter_catch_sum", "prey_keep_invisible"];
        let ids = keys.map(|key| lua_key(key).map(|id| id.0));
        assert_eq!(ids, [Some(10_102_036), Some(10_102_027), Some(10_102_041)]);

        let max = lua_key("hunter_catch_multiple_prey_max").unwrap();
        assert_eq!(max, ExhibitionId(10_102_039));
        assert_eq!(
            series_kind(max),
            Some(SeriesKind::Activity(ActivityId(5111)))
        );
    }

    #[test]
    fn pending_writes_reach_the_player_only_when_flushed_and_only_once() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut pending = PendingExhibition::default();
        let writes = [
            (UID, LEVEL, ExhibitionField::Replaceable, 2),
            (UID, LEVEL, ExhibitionField::Replaceable, 2),
            (UID, FARM, ExhibitionField::Accumulable, 1),
            (Uid(3), LEVEL, ExhibitionField::Replaceable, 7),
        ];
        for (uid, id, field, value) in writes {
            pending.add(uid, id, field, value).unwrap();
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
    fn a_pending_play_holding_1000_uids_refuses_every_write() {
        let mut pending = PendingExhibition::default();
        for uid in 1..1000 {
            pending
                .add(Uid(uid), LEVEL, ExhibitionField::Replaceable, 1)
                .unwrap();
        }
        pending
            .add(Uid(1000), LEVEL, ExhibitionField::Replaceable, 1)
            .unwrap();

        let refused = pending.add(Uid(1), LEVEL, ExhibitionField::Replaceable, 1);
        assert_eq!(refused, Err(ExhibitionRefusal::PendingFull));
        let refused = pending.add(Uid(1001), LEVEL, ExhibitionField::Accumulable, 1);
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
        let value = ExhibitionValue {
            replaceable: 3,
            accumulable: 7,
        };
        let exhibitions = Exhibitions(BTreeMap::from([(LEVEL, value)]));
        let mut bytes = Vec::new();
        to_bin(&exhibitions).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        let decoded = from_bin(ExhibitionsCompBin::decode(GOLDEN).unwrap());
        assert_eq!(decoded, exhibitions);
    }
}
