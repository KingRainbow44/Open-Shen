//! Per-player exhibition ids, their series and Lua writers.

use std::collections::{BTreeSet, HashMap};

use open_shen_types::{GroupId, ItemId, SceneId};
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::table::{Row, Table};

const EXHIBITION_OVERLAY: &str = "Server/PlayerExhibition.json";
const SERIES_OVERLAY: &str = "Server/ExhibitionSeries.json";
const LUA_STORAGE_OVERLAY: &str = "Server/ExhibitionLuaStorage.json";
const DISPLAY_OVERLAY: &str = "Server/ExhibitionDisplay.json";

/// The server key whose rows count the gains of the item in `param[1]`: `["", "120400"]`.
const ITEM_GAIN_KEY: &str = "ITEM_GAIN";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ExhibitionKeyType {
    #[serde(rename = "EXHIBITION_KEY_SERVER")]
    Server,
    #[serde(rename = "EXHIBITION_KEY_LUA")]
    Lua,
}

/// `{"id": 11601101, "seriesId": 11601, "keyType": "EXHIBITION_KEY_LUA", "triggerKey": "..."}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerExhibitionRow {
    pub id: u32,
    pub series_id: u32,
    pub key_type: ExhibitionKeyType,
    /// A Lua key, or the name of an exhibition server trigger type.
    pub trigger_key: String,
    /// Initial values. Load refuses anything but 0.
    #[serde(default)]
    pub replaceable: u32,
    #[serde(default)]
    pub accumulable: u32,
    /// Never read.
    #[serde(default)]
    pub is_disuse: bool,
    /// A server key's trigger params, `["", "7106"]`.
    #[serde(default)]
    pub param: Vec<String>,
}

impl Row for PlayerExhibitionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl PlayerExhibitionRow {
    /// `param[0]` is its separate `trigger_param` column.
    fn trigger_params(&self) -> &[String] {
        self.param.get(1..).unwrap_or_default()
    }
}

/// The mist trial settle's six only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExhibitionServerTrigger {
    MistTrialShortestSuccessTime,
    MistTrialStrongestBlow,
    MistTrialLeastTakeDamage,
    /// Its rows also carry the reaction codes the value sums.
    MistTrialElementReactionCount,
    MistTrialElementBurstCount,
    MistTrialSuccess,
}

impl ExhibitionServerTrigger {
    /// The type's excel name, which the pack keeps as a server row's `triggerKey`.
    pub fn from_key(key: &str) -> Option<Self> {
        let trigger = match key {
            "迷城战线单次挑战最短通关时间" => Self::MistTrialShortestSuccessTime,
            "迷城战线单次挑战最强一击" => Self::MistTrialStrongestBlow,
            "迷城战线单次挑战最少承伤" => Self::MistTrialLeastTakeDamage,
            "迷城战线单次挑战指定元素反应类型最多次数" => {
                Self::MistTrialElementReactionCount
            }
            "迷城战线单次挑战元素爆发最多次数" => Self::MistTrialElementBurstCount,
            "迷城战线累计成功通过本关次数" => Self::MistTrialSuccess,
            _ => return None,
        };
        Some(trigger)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ExhibitionSeriesType {
    /// Active while the activity `openParam` names is opening.
    #[serde(rename = "EXHIBITION_SERIES_ACTIVITY")]
    Activity,
    /// Active while the player stands in the dungeon `openParam` names.
    #[serde(rename = "EXHIBITION_SERIES_DUNGEON")]
    Dungeon,
    #[serde(rename = "EXHIBITION_SERIES_PERMANENT")]
    Permanent,
}

/// `{"seriesId": 11401, "seriesType": "EXHIBITION_SERIES_ACTIVITY", "openParam": 2014, ...}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExhibitionSeriesRow {
    pub series_id: u32,
    pub series_type: ExhibitionSeriesType,
    #[serde(default)]
    pub open_param: u32,
    /// A new schedule of the activity erases the series.
    #[serde(default)]
    pub refresh_each_time: bool,
}

impl Row for ExhibitionSeriesRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.series_id
    }
}

/// `{"id": 202, "key": "...", "sceneIds": [3], "groupIds": [133301105], "groupTags": ["3"]}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExhibitionLuaStorageRow {
    pub id: u32,
    pub key: String,
    #[serde(default)]
    pub scene_ids: Vec<SceneId>,
    /// Groups that may write the key whatever their tags.
    #[serde(default)]
    pub group_ids: Vec<GroupId>,
    /// A group whose block entry's `group_tag_list` holds one of these may write the key.
    #[serde(default, deserialize_with = "number_strings")]
    pub group_tags: Vec<u32>,
}

impl Row for ExhibitionLuaStorageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// When an exhibition is displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ExhibitionDisplayCond {
    #[serde(rename = "EXHIBITION_DISPLAY_COND_A_GE_B")]
    AGreaterEqualB,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_A_SUB_B")]
    ASubB,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_AND")]
    And,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_OR")]
    Or,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_RETURN_A_IF_AND_IS_TRUE")]
    ReturnAIfAndIsTrue,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_RETURN_A_IF_B_MEET")]
    ReturnAIfBMeet,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_RETURN_TRUE_IF_B_MEET")]
    ReturnTrueIfBMeet,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_SCENE_PLAYER_LARGEST")]
    ScenePlayerLargest,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_SCENE_PLAYER_SMALLEST")]
    ScenePlayerSmallest,
}

/// What a cond param's number names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ExhibitionDisplayParamType {
    #[serde(rename = "EXHIBITION_DISPLAY_COND_PARAM_UNSIGNED_INTEGER")]
    UnsignedInteger,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_PARAM_REPLACEABLE_VALUE")]
    ReplaceableValue,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_PARAM_ACCUMULABLE_VALUE")]
    AccumulableValue,
    #[serde(rename = "EXHIBITION_DISPLAY_COND_PARAM_DISPLAY_VALUE")]
    DisplayValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExhibitionDisplayParam {
    #[serde(rename = "type")]
    pub kind: ExhibitionDisplayParamType,
    pub param: u32,
}

/// `{"displayId": 1101001, "seriesId": 10101, "condType": "...", "params": [{"type", "param"}]}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExhibitionDisplayRow {
    pub display_id: u32,
    pub series_id: u32,
    pub cond_type: ExhibitionDisplayCond,
    #[serde(default)]
    pub params: Vec<ExhibitionDisplayParam>,
}

impl Row for ExhibitionDisplayRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.display_id
    }
}

/// The four optional exhibition files and the lookup maps over them.
#[derive(Debug, Default)]
pub struct ExhibitionTables {
    pub exhibitions: Table<PlayerExhibitionRow>,
    pub series: Table<ExhibitionSeriesRow>,
    pub lua_storage: Table<ExhibitionLuaStorageRow>,
    pub displays: Table<ExhibitionDisplayRow>,
    /// By Lua key, ids ascending.
    lua_keys: HashMap<String, Vec<u32>>,
    /// By series, ids ascending.
    series_exhibitions: HashMap<u32, Vec<u32>>,
    /// Storage key to storage row id.
    storage_keys: HashMap<String, u32>,
    /// By param and trigger type, ids ascending.
    server_keys: ServerKeys,
    /// The reaction codes a reaction count id sums.
    reaction_sets: ReactionSets,
    /// Exhibition id to the item whose gains it counts.
    gained_items: HashMap<u32, ItemId>,
}

impl ExhibitionTables {
    pub fn new(
        exhibitions: Vec<PlayerExhibitionRow>,
        series: Vec<ExhibitionSeriesRow>,
        lua_storage: Vec<ExhibitionLuaStorageRow>,
        displays: Vec<ExhibitionDisplayRow>,
    ) -> Result<Self, PackError> {
        check_initial_values(&exhibitions)?;

        let (server_keys, reaction_sets) = server_keys(&exhibitions)?;
        let gained_items = gained_items(&exhibitions)?;
        let exhibitions = Table::from_rows(EXHIBITION_OVERLAY, exhibitions)?;
        let storage_keys = storage_keys(&lua_storage)?;

        let mut lua_keys: HashMap<String, Vec<u32>> = HashMap::new();
        let mut series_exhibitions: HashMap<u32, Vec<u32>> = HashMap::new();
        for row in exhibitions.iter() {
            series_exhibitions
                .entry(row.series_id)
                .or_default()
                .push(row.id);
            if row.key_type == ExhibitionKeyType::Lua {
                let key = row.trigger_key.trim().to_owned();
                lua_keys.entry(key).or_default().push(row.id);
            }
        }

        Ok(Self {
            exhibitions,
            series: Table::from_rows(SERIES_OVERLAY, series)?,
            lua_storage: Table::from_rows(LUA_STORAGE_OVERLAY, lua_storage)?,
            displays: Table::from_rows(DISPLAY_OVERLAY, displays)?,
            lua_keys,
            series_exhibitions,
            storage_keys,
            server_keys,
            reaction_sets,
            gained_items,
        })
    }

    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self::read(pack).unwrap_or_else(|error| {
            errors.push(error);
            Self::default()
        })
    }

    fn read(pack: &PackDir) -> Result<Self, PackError> {
        let exhibitions = read_rows(pack, EXHIBITION_OVERLAY, Presence::Optional)?;
        let series = read_rows(pack, SERIES_OVERLAY, Presence::Optional)?;
        let lua_storage = read_rows(pack, LUA_STORAGE_OVERLAY, Presence::Optional)?;
        let displays = read_rows(pack, DISPLAY_OVERLAY, Presence::Optional)?;

        Self::new(exhibitions, series, lua_storage, displays)
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.exhibitions.len(),
            self.series.len(),
            self.lua_storage.len(),
            self.displays.len(),
        ]
    }

    /// The exhibitions of a server key.
    pub fn server_key_exhibitions(&self, param: u32, trigger: ExhibitionServerTrigger) -> &[u32] {
        self.server_keys
            .get(&(param, trigger))
            .map_or(&[], Vec::as_slice)
    }

    /// The reaction set of an exhibition.
    pub fn reaction_set(&self, id: u32) -> Option<&BTreeSet<u32>> {
        self.reaction_sets.get(&id)
    }

    /// The item whose gains the exhibition counts, none for one a play writes.
    pub fn gained_item(&self, id: u32) -> Option<ItemId> {
        self.gained_items.get(&id).copied()
    }

    /// Every Lua-keyed id carrying `key`, none for a server key.
    pub fn lua_key_exhibitions(&self, key: &str) -> &[u32] {
        self.lua_keys.get(key).map_or(&[], Vec::as_slice)
    }

    pub fn series_exhibitions(&self, series_id: u32) -> &[u32] {
        self.series_exhibitions
            .get(&series_id)
            .map_or(&[], Vec::as_slice)
    }

    pub fn lua_storage_of(&self, key: &str) -> Option<&ExhibitionLuaStorageRow> {
        let id = self.storage_keys.get(key)?;
        self.lua_storage.get(*id)
    }

    /// The key's storage row lists the group or a tag of it.
    pub fn lua_writable(&self, key: &str, group: GroupId, group_tags: &[u32]) -> bool {
        let Some(row) = self.lua_storage_of(key) else {
            return false;
        };
        row.group_ids.contains(&group) || row.group_tags.iter().any(|tag| group_tags.contains(tag))
    }
}

/// A row starting at anything but 0 is refused.
fn check_initial_values(rows: &[PlayerExhibitionRow]) -> Result<(), PackError> {
    for (row, exhibition) in rows.iter().enumerate() {
        let start = [
            ("replaceable", exhibition.replaceable),
            ("accumulable", exhibition.accumulable),
        ];
        let Some((field, value)) = start.into_iter().find(|(_, value)| *value != 0) else {
            continue;
        };

        let message = format!("exhibition {} starts at {field} {value}", exhibition.id);
        let path = EXHIBITION_OVERLAY.to_owned();

        return Err(PackError::Invalid { path, row, message });
    }

    Ok(())
}

/// A trimmed key two rows hold is refused.
fn storage_keys(rows: &[ExhibitionLuaStorageRow]) -> Result<HashMap<String, u32>, PackError> {
    let mut keys = HashMap::new();
    for (row, storage) in rows.iter().enumerate() {
        let Some(first) = keys.insert(storage.key.trim().to_owned(), storage.id) else {
            continue;
        };

        let message = format!("key {} is also storage row {first}", storage.key.trim());
        let path = LUA_STORAGE_OVERLAY.to_owned();

        return Err(PackError::Invalid { path, row, message });
    }

    Ok(keys)
}

type ServerKeys = HashMap<(u32, ExhibitionServerTrigger), Vec<u32>>;
type ReactionSets = HashMap<u32, BTreeSet<u32>>;

/// The server cases for the six mist trial triggers.
fn server_keys(rows: &[PlayerExhibitionRow]) -> Result<(ServerKeys, ReactionSets), PackError> {
    let mut keys = ServerKeys::new();
    let mut reactions = ReactionSets::new();
    for (row, exhibition) in rows.iter().enumerate() {
        let trigger = ExhibitionServerTrigger::from_key(exhibition.trigger_key.trim());
        let Some(trigger) = trigger.filter(|_| exhibition.key_type == ExhibitionKeyType::Server)
        else {
            continue;
        };

        let params = mist_trial_params(exhibition, trigger).map_err(|message| {
            let message = format!("exhibition {} {message}", exhibition.id);
            let path = EXHIBITION_OVERLAY.to_owned();

            PackError::Invalid { path, row, message }
        });

        let (dungeon, codes) = params?;
        keys.entry((dungeon, trigger))
            .or_default()
            .push(exhibition.id);
        if let Some(codes) = codes {
            reactions.insert(exhibition.id, codes);
        }
    }

    for ids in keys.values_mut() {
        ids.sort_unstable();
    }

    Ok((keys, reactions))
}

fn gained_items(rows: &[PlayerExhibitionRow]) -> Result<HashMap<u32, ItemId>, PackError> {
    let mut items = HashMap::new();
    for (row, exhibition) in rows.iter().enumerate() {
        if exhibition.key_type != ExhibitionKeyType::Server
            || exhibition.trigger_key.trim() != ITEM_GAIN_KEY
        {
            continue;
        }

        let item = exhibition.trigger_params().first();
        let Some(item) = item.and_then(|item| item.trim().parse().ok()) else {
            let message = format!("exhibition {} names no item", exhibition.id);
            let path = EXHIBITION_OVERLAY.to_owned();

            return Err(PackError::Invalid { path, row, message });
        };

        items.insert(exhibition.id, ItemId(item));
    }

    Ok(items)
}

/// The row's dungeon, and a reaction count row's codes.
///
/// The error is the load's message.
fn mist_trial_params(
    row: &PlayerExhibitionRow,
    trigger: ExhibitionServerTrigger,
) -> Result<(u32, Option<BTreeSet<u32>>), String> {
    let params = row.trigger_params();
    let Some(dungeon) = params.first().filter(|dungeon| !dungeon.is_empty()) else {
        return Err("names no dungeon".to_owned());
    };

    let dungeon = dungeon.trim().parse::<u32>();
    let dungeon = dungeon.map_err(|_| format!("names dungeon {}", params[0]))?;
    if trigger != ExhibitionServerTrigger::MistTrialElementReactionCount {
        return Ok((dungeon, None));
    }

    let Some(codes) = params.get(1).filter(|codes| !codes.is_empty()) else {
        return Err("names no reactions".to_owned());
    };

    let parsed = codes.split(',').map(|code| code.trim().parse::<u32>());
    let parsed = parsed.collect::<Result<BTreeSet<u32>, _>>();
    let parsed = parsed.map_err(|_| format!("names reactions {codes}"))?;

    Ok((dungeon, Some(parsed)))
}

/// The pack writes `groupTags` as number strings: `["3"]`.
fn number_strings<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    let tags = Vec::<String>::deserialize(deserializer)?;
    let parsed = tags.iter().map(|tag| tag.parse::<u32>());

    parsed
        .collect::<Result<_, _>>()
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exhibition(id: u32, series_id: u32, key: &str) -> PlayerExhibitionRow {
        PlayerExhibitionRow {
            id,
            series_id,
            key_type: ExhibitionKeyType::Lua,
            trigger_key: key.to_owned(),
            replaceable: 0,
            accumulable: 0,
            is_disuse: false,
            param: Vec::new(),
        }
    }

    fn storage(id: u32, key: &str) -> ExhibitionLuaStorageRow {
        ExhibitionLuaStorageRow {
            id,
            key: key.to_owned(),
            ..ExhibitionLuaStorageRow::default()
        }
    }

    fn tables(exhibitions: Vec<PlayerExhibitionRow>) -> ExhibitionTables {
        ExhibitionTables::new(exhibitions, Vec::new(), Vec::new(), Vec::new()).unwrap()
    }

    #[test]
    fn every_file_reads_its_row() {
        let exhibition = r#"{"id": 10701001, "seriesId": 10701, "keyType": "EXHIBITION_KEY_SERVER",
            "triggerKey": "shortest", "replaceable": 0, "accumulable": 0, "isDisuse": false,
            "param": ["", "7106"]}"#;
        let series = r#"{"seriesId": 10401, "seriesType": "EXHIBITION_SERIES_DUNGEON",
            "openParam": 7301, "refreshEachTime": false}"#;
        let storage = r#"{"id": 3, "key": "hunter_miss_none", "sceneIds": [3], "groupIds": [],
            "groupTags": ["3"]}"#;
        let display = r#"{"displayId": 1101003, "seriesId": 10101,
            "condType": "EXHIBITION_DISPLAY_COND_AND", "params": [
            {"type": "EXHIBITION_DISPLAY_COND_PARAM_DISPLAY_VALUE", "param": 1101024}]}"#;

        let exhibition: PlayerExhibitionRow = serde_json::from_str(exhibition).unwrap();
        let series: ExhibitionSeriesRow = serde_json::from_str(series).unwrap();
        let storage: ExhibitionLuaStorageRow = serde_json::from_str(storage).unwrap();
        let display: ExhibitionDisplayRow = serde_json::from_str(display).unwrap();

        assert_eq!(exhibition.key_type, ExhibitionKeyType::Server);
        assert_eq!(exhibition.param, ["", "7106"]);
        assert_eq!(series.series_type, ExhibitionSeriesType::Dungeon);
        assert_eq!((series.open_param, series.refresh_each_time), (7301, false));
        assert_eq!(storage.scene_ids, [SceneId(3)]);
        assert_eq!(storage.group_tags, [3]);
        assert_eq!(display.cond_type, ExhibitionDisplayCond::And);

        let param = ExhibitionDisplayParam {
            kind: ExhibitionDisplayParamType::DisplayValue,
            param: 1_101_024,
        };

        assert_eq!(display.params, [param]);
    }

    #[test]
    fn a_tag_that_is_not_a_number_or_an_unknown_field_is_refused() {
        let tag = r#"{"id": 3, "key": "k", "groupTags": ["three"]}"#;
        let field = r#"{"seriesId": 1, "seriesType": "EXHIBITION_SERIES_PERMANENT", "open": 0}"#;

        assert!(serde_json::from_str::<ExhibitionLuaStorageRow>(tag).is_err());
        assert!(serde_json::from_str::<ExhibitionSeriesRow>(field).is_err());
    }

    #[test]
    fn a_lua_key_names_every_lua_row_carrying_it_and_a_server_key_none() {
        let mut server = exhibition(10_101_001, 10101, "is_hunter");
        server.key_type = ExhibitionKeyType::Server;

        let tables = tables(vec![
            exhibition(10_102_036, 10102, "is_hunter"),
            exhibition(10_101_036, 10101, " is_hunter "),
            server,
            exhibition(11_601_101, 11601, "level"),
        ]);

        assert_eq!(
            tables.lua_key_exhibitions("is_hunter"),
            [10_101_036, 10_102_036]
        );
        assert_eq!(tables.lua_key_exhibitions("level"), [11_601_101]);
        assert!(tables.lua_key_exhibitions("nope").is_empty());
    }

    #[test]
    fn a_series_lists_the_ids_its_rows_name_whatever_their_number() {
        let tables = tables(vec![
            exhibition(10_201_041, 10301, "chess"),
            exhibition(10_301_001, 10301, "other"),
            exhibition(10_201_001, 10201, "first"),
        ]);

        assert_eq!(tables.series_exhibitions(10301), [10_201_041, 10_301_001]);
        assert_eq!(tables.series_exhibitions(10201), [10_201_001]);
        assert!(tables.series_exhibitions(99_999).is_empty());
    }

    #[test]
    fn a_storage_row_is_found_by_its_key() {
        let rows = vec![storage(1, "test1"), storage(202, "level")];
        let tables = ExhibitionTables::new(Vec::new(), Vec::new(), rows, Vec::new()).unwrap();

        assert_eq!(tables.lua_storage_of("level").map(|row| row.id), Some(202));
        assert!(tables.lua_storage_of("nope").is_none());
    }

    #[test]
    fn a_key_is_writable_by_a_listed_group_or_a_shared_tag_only() {
        let by_group = ExhibitionLuaStorageRow {
            group_ids: vec![GroupId(133_301_110)],
            ..storage(202, "level")
        };

        let by_tag = ExhibitionLuaStorageRow {
            group_tags: vec![3, 9],
            ..storage(3, "hunter_miss_none")
        };

        let rows = vec![by_group, by_tag, storage(4, "nobody")];
        let tables = ExhibitionTables::new(vec![], vec![], rows, vec![]).unwrap();
        let writable = |key, group, tags: &[u32]| tables.lua_writable(key, GroupId(group), tags);

        assert!(writable("level", 133_301_110, &[]));
        assert!(!writable("level", 133_301_105, &[3]));
        assert!(writable("hunter_miss_none", 133_002_118, &[1, 9]));
        assert!(!writable("hunter_miss_none", 133_002_118, &[1, 2]));
        assert!(!writable("hunter_miss_none", 133_002_118, &[]));
        assert!(!writable("nobody", 133_301_110, &[3]));
        assert!(!writable("unlisted", 133_301_110, &[3]));
    }

    #[test]
    fn a_non_zero_initial_value_fails_the_load() {
        let mut replaceable = exhibition(1_001, 1, "a");
        replaceable.replaceable = 1;

        let mut accumulable = exhibition(1_002, 1, "b");
        accumulable.accumulable = 2;

        let replaceable = ExhibitionTables::new(vec![replaceable], vec![], vec![], vec![]);
        let accumulable = ExhibitionTables::new(vec![accumulable], vec![], vec![], vec![]);

        assert_eq!(
            replaceable.unwrap_err().to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 1001 starts at replaceable 1"
        );
        assert_eq!(
            accumulable.unwrap_err().to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 1002 starts at accumulable 2"
        );
    }

    #[test]
    fn a_storage_key_listed_twice_or_a_repeated_id_fails_the_load() {
        let keys = vec![storage(1, "level"), storage(2, " level")];
        let ids = vec![exhibition(1_001, 1, "a"), exhibition(1_001, 1, "b")];

        let keys = ExhibitionTables::new(vec![], vec![], keys, vec![]).unwrap_err();
        let ids = ExhibitionTables::new(ids, vec![], vec![], vec![]).unwrap_err();

        assert_eq!(
            keys.to_string(),
            "Server/ExhibitionLuaStorage.json: row 1: key level is also storage row 1"
        );
        assert_eq!(
            ids.to_string(),
            "Server/PlayerExhibition.json: row 1: duplicate key 1001"
        );
    }

    const SHORTEST: &str = "迷城战线单次挑战最短通关时间";
    const REACTIONS: &str = "迷城战线单次挑战指定元素反应类型最多次数";
    const SUCCESS: &str = "迷城战线累计成功通过本关次数";

    fn server(id: u32, key: &str, param: &[&str]) -> PlayerExhibitionRow {
        PlayerExhibitionRow {
            key_type: ExhibitionKeyType::Server,
            param: param.iter().map(|param| (*param).to_owned()).collect(),
            ..exhibition(id, 10701, key)
        }
    }

    #[test]
    fn each_mist_trial_trigger_reads_its_excel_name_and_no_other() {
        use ExhibitionServerTrigger::*;

        let names = [
            ("迷城战线单次挑战最短通关时间", MistTrialShortestSuccessTime),
            ("迷城战线单次挑战最强一击", MistTrialStrongestBlow),
            ("迷城战线单次挑战最少承伤", MistTrialLeastTakeDamage),
            (
                "迷城战线单次挑战指定元素反应类型最多次数",
                MistTrialElementReactionCount,
            ),
            (
                "迷城战线单次挑战元素爆发最多次数",
                MistTrialElementBurstCount,
            ),
            ("迷城战线累计成功通过本关次数", MistTrialSuccess),
        ];

        for (name, trigger) in names {
            assert_eq!(ExhibitionServerTrigger::from_key(name), Some(trigger));
        }

        assert_eq!(ExhibitionServerTrigger::from_key("躲猫猫胜利"), None);
    }

    #[test]
    fn a_server_key_names_the_ids_of_its_dungeon_and_trigger_with_their_reactions() {
        use ExhibitionServerTrigger::{
            MistTrialElementReactionCount, MistTrialShortestSuccessTime,
        };

        let mut lua = exhibition(10_701_009, 10701, SHORTEST);
        lua.param = vec![String::new(), "7106".to_owned()];

        let tables = tables(vec![
            server(10_701_001, SHORTEST, &["", "7106"]),
            server(10_701_004, REACTIONS, &["", "7106", "8"]),
            server(10_701_012, REACTIONS, &["", "7108", "2,7"]),
            server(10_701_035, SUCCESS, &["", "7112"]),
            server(10_701_028, SUCCESS, &["", "7112"]),
            lua,
        ]);
        let success = ExhibitionServerTrigger::MistTrialSuccess;

        let shortest = tables.server_key_exhibitions(7106, MistTrialShortestSuccessTime);
        assert_eq!(shortest, [10_701_001]);
        assert_eq!(
            tables.server_key_exhibitions(7112, success),
            [10_701_028, 10_701_035]
        );
        assert!(tables.server_key_exhibitions(7107, success).is_empty());

        let reactions = tables.server_key_exhibitions(7108, MistTrialElementReactionCount);
        assert_eq!(reactions, [10_701_012]);
        assert_eq!(
            tables.reaction_set(10_701_012),
            Some(&BTreeSet::from([2, 7]))
        );
        assert_eq!(tables.reaction_set(10_701_004), Some(&BTreeSet::from([8])));
        assert_eq!(tables.reaction_set(10_701_001), None);
    }

    #[test]
    fn an_item_gain_key_names_the_item_its_exhibition_counts() {
        let mut lua = exhibition(13_503_001, 13503, ITEM_GAIN_KEY);
        lua.param = vec![String::new(), "120400".to_owned()];

        let tables = tables(vec![
            server(13_502_001, ITEM_GAIN_KEY, &["", "120400"]),
            server(10_701_001, SHORTEST, &["", "7106"]),
            lua,
        ]);

        assert_eq!(tables.gained_item(13_502_001), Some(ItemId(120_400)));
        assert_eq!(tables.gained_item(10_701_001), None);
        assert_eq!(tables.gained_item(13_503_001), None);
    }

    #[test]
    fn an_item_gain_key_without_a_numeric_item_fails_the_load() {
        let load = |param: &[&str]| {
            let row = server(13_502_001, ITEM_GAIN_KEY, param);
            ExhibitionTables::new(vec![row], vec![], vec![], vec![]).unwrap_err()
        };

        assert_eq!(
            load(&[""]).to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 13502001 names no item"
        );
        assert_eq!(
            load(&["", "x"]).to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 13502001 names no item"
        );
    }

    #[test]
    fn a_mist_trial_key_without_a_numeric_dungeon_or_reaction_set_fails_the_load() {
        let load = |row| ExhibitionTables::new(vec![row], vec![], vec![], vec![]);

        let no_dungeon = load(server(10_701_001, SHORTEST, &[""])).unwrap_err();
        let bad_dungeon = load(server(10_701_001, SHORTEST, &["", "x"])).unwrap_err();
        let no_set = load(server(10_701_004, REACTIONS, &["", "7106"])).unwrap_err();
        let bad_set = load(server(10_701_004, REACTIONS, &["", "7106", "8,x"])).unwrap_err();

        assert_eq!(
            no_dungeon.to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 10701001 names no dungeon"
        );
        assert_eq!(
            bad_dungeon.to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 10701001 names dungeon x"
        );
        assert_eq!(
            no_set.to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 10701004 names no reactions"
        );
        assert_eq!(
            bad_set.to_string(),
            "Server/PlayerExhibition.json: row 0: exhibition 10701004 names reactions 8,x"
        );
    }
}
