pub(crate) mod action;
pub(crate) mod attack;
pub(crate) mod dynamic;
pub(crate) mod global_combat;
pub(crate) mod group;
mod non_action;
pub(crate) mod predicate;
mod server_keys;
pub(crate) mod site;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem;
use std::sync::Arc;

use open_shen_types::AbilityHash;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use tracing::debug;

use crate::binout::ability::action::MixinParams;
use crate::binout::ability::dynamic::DynamicFloat;
use crate::binout::ability::global_combat::{
    DefaultAbilities, ElementReactions, EliteShieldTable, GLOBAL_COMBAT, GlobalCombatFile,
};
use crate::binout::ability::site::{ExtraLists, Numbered, Site, Sites, TypeNames, number_sites};
use crate::binout::entity::ConfigEntity;
use crate::binout::entity::level::{LEVEL_ENTITY_DIR, LevelEntity};
use crate::error::PackError;
use crate::excel::ability::combat::{AttackAttenuations, ElementCoeffs, LevelSuppress};
use crate::excel::ability::feature_tag::FeatureTagGroups;
use crate::excel::ability::prop::AbilityProps;
use crate::excel::ability::{SpecialOverrides, StateResistanceRow};
use crate::json::{Presence, read_dir, read_each, read_json, read_rows};
use crate::pack::{Depth, PackDir, join};
use crate::server::world::level_bank::LevelBankRow;
use crate::table::Table;

const ABILITY_DIR: &str = "BinOutput/Ability";
const AVATAR_CONFIG_DIR: &str = "BinOutput/Avatar";
const MONSTER_CONFIG_DIR: &str = "BinOutput/Monster";
const GADGET_CONFIG_DIR: &str = "BinOutput/Gadget";
const ABILITY_PROP_EXCEL: &str = "ExcelBinOutput/AbilityPropExcelConfigData.json";
const FEATURE_TAG_GROUP_EXCEL: &str = "ExcelBinOutput/FeatureTagGroupExcelConfigData.json";
const LEVEL_SUPPRESS_EXCEL: &str = "ExcelBinOutput/LevelSuppressExcelConfigData.json";
const ATTACK_ATTENUATION_EXCEL: &str = "ExcelBinOutput/AttackAttenuationExcelConfigData.json";
const ELEMENT_COEFF_EXCEL: &str = "ExcelBinOutput/ElementCoeffExcelConfigData.json";
const STATE_RESISTANCE_EXCEL: &str =
    "ExcelBinOutput/AbilityStateResistanceByIDExcelConfigData.json";
const ABILITY_OVERRIDE_EXCEL: &str = "ExcelBinOutput/AbilityOverrideExcelConfigData.json";
const LEVEL_BANK_OVERLAY: &str = "Server/LevelBank.json";

/// The ability area: configs, entity ability lists and the global defaults.
#[derive(Debug, Default)]
pub struct AbilityTables {
    pub configs: AbilityConfigs,
    /// Avatars and monsters by pack path, as `Index/PathHash.json` names them.
    pub entities: HashMap<String, ConfigEntity>,
    /// By the gadget row's `jsonName`. A name in two files keeps the first in path order.
    pub gadgets: HashMap<String, ConfigEntity>,
    /// By config name. A name in two files keeps the first in path order.
    pub level_entities: HashMap<String, LevelEntity>,
    pub defaults: DefaultAbilities,
    pub props: AbilityProps,
    /// Read by `ByHasFeatureTag` through an avatar's or monster's `featureTagGroupID`.
    pub feature_tags: FeatureTagGroups,
    /// The damage recompute's tables.
    pub reactions: ElementReactions,
    pub elite_shield: EliteShieldTable,
    pub level_suppress: LevelSuppress,
    pub attenuations: AttackAttenuations,
    pub element_coeffs: ElementCoeffs,
    /// By `resistanceListID`.
    pub state_resistances: Table<StateResistanceRow>,
    pub special_overrides: SpecialOverrides,
    /// The hashes of the `SGV_` names in the configs, a client's key carrying no name.
    pub server_value_keys: HashSet<AbilityKey>,
    /// The other names a server may write: the ones a `ServerUpdateGlobalValueMixin` takes.
    pub updated_value_keys: HashSet<AbilityKey>,
    /// The optional `Server/LevelBank.json`.
    pub level_banks: Table<LevelBankRow>,
}

impl AbilityTables {
    /// Each folder or file the pack lacks loads empty.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut errors = Vec::new();
        let configs = AbilityConfigs::load(pack).unwrap_or_else(|mut failed| {
            errors.append(&mut failed);
            AbilityConfigs::default()
        });

        let entities = read_entities(pack, &mut errors);

        let gadgets = read_tree::<HashMap<String, ConfigEntity>>(pack, GADGET_CONFIG_DIR)
            .map(first_by_name)
            .unwrap_or_else(|mut failed| {
                errors.append(&mut failed);
                HashMap::new()
            });

        let level_entities = read_tree::<HashMap<String, LevelEntity>>(pack, LEVEL_ENTITY_DIR)
            .map(first_by_name)
            .unwrap_or_else(|mut failed| {
                errors.append(&mut failed);
                HashMap::new()
            });

        let global_combat = if pack.exists(GLOBAL_COMBAT) {
            read_json::<GlobalCombatFile>(pack, GLOBAL_COMBAT).unwrap_or_else(|error| {
                errors.push(error);
                GlobalCombatFile::default()
            })
        } else {
            GlobalCombatFile::default()
        };

        let props = optional_table(pack, ABILITY_PROP_EXCEL, &mut errors, |rows| {
            AbilityProps::from_rows(ABILITY_PROP_EXCEL, rows)
        });
        let feature_tags = optional_table(pack, FEATURE_TAG_GROUP_EXCEL, &mut errors, |rows| {
            FeatureTagGroups::from_rows(FEATURE_TAG_GROUP_EXCEL, rows)
        });
        let level_suppress = optional_table(pack, LEVEL_SUPPRESS_EXCEL, &mut errors, |rows| {
            LevelSuppress::from_rows(LEVEL_SUPPRESS_EXCEL, rows)
        });
        let attenuations = optional_table(pack, ATTACK_ATTENUATION_EXCEL, &mut errors, |rows| {
            AttackAttenuations::from_rows(ATTACK_ATTENUATION_EXCEL, rows)
        });
        let element_coeffs = optional_table(pack, ELEMENT_COEFF_EXCEL, &mut errors, |rows| {
            ElementCoeffs::from_rows(ELEMENT_COEFF_EXCEL, rows)
        });
        let state_resistances = optional_table(pack, STATE_RESISTANCE_EXCEL, &mut errors, |rows| {
            Table::from_rows(STATE_RESISTANCE_EXCEL, rows)
        });
        let special_overrides = optional_table(pack, ABILITY_OVERRIDE_EXCEL, &mut errors, |rows| {
            SpecialOverrides::from_rows(ABILITY_OVERRIDE_EXCEL, rows)
        });

        let server_value_keys = server_keys::load(pack).unwrap_or_else(|error| {
            errors.push(error);
            HashSet::new()
        });

        let updated_value_keys = updated_value_keys(&configs);
        let level_banks = read_rows(pack, LEVEL_BANK_OVERLAY, Presence::Optional)
            .and_then(|rows| Table::from_rows(LEVEL_BANK_OVERLAY, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Self {
            configs,
            entities,
            gadgets,
            level_entities,
            defaults: global_combat.default_abilities,
            props,
            feature_tags,
            reactions: global_combat.reactions,
            elite_shield: global_combat.elite_shield,
            level_suppress,
            attenuations,
            element_coeffs,
            state_resistances,
            special_overrides,
            server_value_keys,
            updated_value_keys,
            level_banks,
        })
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![self.configs.len(), self.entities.len(), self.gadgets.len()]
    }
}

fn updated_value_keys(configs: &AbilityConfigs) -> HashSet<AbilityKey> {
    let sites = configs.iter().flat_map(|config| config.sites.iter());

    sites
        .filter_map(|(_, site)| match site {
            Site::Mixin(mixin) => match &mixin.params {
                MixinParams::UpdatedValue(updated) => Some(key_hash(&updated.key)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Reads the avatar and monster entity configs, keyed by pack path.
fn read_entities(pack: &PackDir, errors: &mut Vec<PackError>) -> HashMap<String, ConfigEntity> {
    let mut entities = HashMap::new();
    if pack.exists(AVATAR_CONFIG_DIR) {
        match read_dir::<ConfigEntity>(pack, AVATAR_CONFIG_DIR) {
            Ok(files) => {
                for (name, config) in files {
                    entities.insert(join(AVATAR_CONFIG_DIR, &name), config);
                }
            }
            Err(mut failed) => errors.append(&mut failed),
        }
    }

    match read_tree::<ConfigEntity>(pack, MONSTER_CONFIG_DIR) {
        Ok(files) => entities.extend(files),
        Err(mut failed) => errors.append(&mut failed),
    }

    entities
}

/// The rows of an excel file the pack may lack, which then loads as the empty table.
fn optional_table<Row: DeserializeOwned, T: Default>(
    pack: &PackDir,
    path: &str,
    errors: &mut Vec<PackError>,
    from_rows: impl FnOnce(Vec<Row>) -> Result<T, PackError>,
) -> T {
    if !pack.exists(path) {
        return T::default();
    }

    match read_json::<Vec<Row>>(pack, path).and_then(from_rows) {
        Ok(table) => table,
        Err(error) => {
            errors.push(error);
            T::default()
        }
    }
}

/// Every `.json` under `dir`, in path order, by pack path.
///
/// A missing folder reads empty.
fn read_tree<T: serde::de::DeserializeOwned + Send>(
    pack: &PackDir,
    dir: &str,
) -> Result<Vec<(String, T)>, Vec<PackError>> {
    if !pack.exists(dir) {
        return Ok(Vec::new());
    }

    let mut names = pack
        .list(dir, ".json", Depth::All)
        .map_err(|error| vec![error])?;
    names.sort();
    let paths: Vec<String> = names.iter().map(|name| join(dir, name)).collect();

    let mut files = Vec::with_capacity(names.len());
    let mut errors = Vec::new();
    for (path, read) in paths.iter().zip(read_each(pack, &paths)) {
        let path = path.clone();
        match read {
            Ok(value) => files.push((path, value)),
            Err(error) => errors.push(error),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(files)
}

fn first_by_name<T>(files: Vec<(String, HashMap<String, T>)>) -> HashMap<String, T> {
    let mut configs = HashMap::new();
    for (_, file) in files {
        for (name, config) in file {
            configs.entry(name).or_insert(config);
        }
    }

    configs
}

/// Key as the client sends it: an `AbilityString` is a hash or a string, hashed on arrival.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityKey(pub AbilityHash);

pub fn key_hash(key: &str) -> AbilityKey {
    AbilityKey(AbilityHash::of(key))
}

/// One action or mixin inside one ability config, as `AbilityCommonLocalID` packs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalId {
    /// Tag 1: config bits 3..9, action 9..32.
    AbilityAction { config: u8, action: u32 },
    /// Tag 2: mixin 3..9, config 9..15, action 15..32.
    AbilityMixin { mixin: u8, config: u8, action: u32 },
    /// Tag 3: modifier 3..9, config 9..15, action 15..32.
    ModifierAction {
        modifier: u8,
        config: u8,
        action: u32,
    },
    /// Tag 4: modifier 3..9, mixin 9..15, config 15..21, action 21..32.
    ModifierMixin {
        modifier: u8,
        mixin: u8,
        config: u8,
        action: u16,
    },
}

impl LocalId {
    /// Tag 0 (a meta invoke) and tags above 4 are not sites.
    pub fn decode(raw: i32) -> Option<Self> {
        let bits = raw as u32;
        let field = |shift: u32| (bits >> shift & 0x3F) as u8;
        let id = match bits & 0x7 {
            1 => Self::AbilityAction { config: field(3), action: bits >> 9 },
            2 => Self::AbilityMixin {
                mixin: field(3),
                config: field(9),
                action: bits >> 15,
            },
            3 => Self::ModifierAction {
                modifier: field(3),
                config: field(9),
                action: bits >> 15,
            },
            4 => Self::ModifierMixin {
                modifier: field(3),
                mixin: field(9),
                config: field(15),
                action: (bits >> 21) as u16,
            },
            _ => return None,
        };

        Some(id)
    }

    pub fn encode(self) -> i32 {
        let field = |value: u8, shift: u32| (u32::from(value) & 0x3F) << shift;
        let bits = match self {
            Self::AbilityAction { config, action } => 1 | field(config, 3) | action << 9,
            Self::AbilityMixin { mixin, config, action } => {
                2 | field(mixin, 3) | field(config, 9) | action << 15
            }
            Self::ModifierAction { modifier, config, action } => {
                3 | field(modifier, 3) | field(config, 9) | action << 15
            }
            Self::ModifierMixin { modifier, mixin, config, action } => {
                let action = (u32::from(action) & 0x7FF) << 21;
                4 | field(modifier, 3) | field(mixin, 9) | field(config, 15) | action
            }
        };

        bits as i32
    }
}

/// Modifier `state` names, one variant per name in the 7.2 configs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilityState {
    AttackUp,
    DefenseDown,
    DefenseUp,
    DenyLockOn,
    ElementBurning,
    ElementDeadTime,
    ElementElectric,
    ElementFire,
    ElementFreeze,
    ElementFrozen,
    ElementGrass,
    ElementIce,
    ElementOverdose,
    ElementPetrifaction,
    ElementRock,
    ElementShock,
    ElementWet,
    ElementWind,
    IgnoreAddEnergy,
    IgnoreTriggerBullet,
    Invincible,
    IsGhostToAllied,
    IsGhostToEnemy,
    Limbo,
    LockHP,
    MuteTaunt,
    NoHeal,
    NyxState,
    OvergrowVariation,
    SpeedDown,
    SpeedUp,
    StarSuperconduct,
    Struggle,
    Superconduct,
    UnlockFrequencyLimit,
    Other(AbilityHash),
}

impl AbilityState {
    pub fn from_name(name: &str) -> Self {
        match name {
            "AttackUp" => Self::AttackUp,
            "DefenseDown" => Self::DefenseDown,
            "DefenseUp" => Self::DefenseUp,
            "DenyLockOn" => Self::DenyLockOn,
            "ElementBurning" => Self::ElementBurning,
            "ElementDeadTime" => Self::ElementDeadTime,
            "ElementElectric" => Self::ElementElectric,
            "ElementFire" => Self::ElementFire,
            "ElementFreeze" => Self::ElementFreeze,
            "ElementFrozen" => Self::ElementFrozen,
            "ElementGrass" => Self::ElementGrass,
            "ElementIce" => Self::ElementIce,
            "ElementOverdose" => Self::ElementOverdose,
            "ElementPetrifaction" => Self::ElementPetrifaction,
            "ElementRock" => Self::ElementRock,
            "ElementShock" => Self::ElementShock,
            "ElementWet" => Self::ElementWet,
            "ElementWind" => Self::ElementWind,
            "IgnoreAddEnergy" => Self::IgnoreAddEnergy,
            "IgnoreTriggerBullet" => Self::IgnoreTriggerBullet,
            "Invincible" => Self::Invincible,
            "IsGhostToAllied" => Self::IsGhostToAllied,
            "IsGhostToEnemy" => Self::IsGhostToEnemy,
            "Limbo" => Self::Limbo,
            "LockHP" => Self::LockHP,
            "MuteTaunt" => Self::MuteTaunt,
            "NoHeal" => Self::NoHeal,
            "NyxState" => Self::NyxState,
            "OvergrowVariation" => Self::OvergrowVariation,
            "SpeedDown" => Self::SpeedDown,
            "SpeedUp" => Self::SpeedUp,
            "StarSuperconduct" => Self::StarSuperconduct,
            "Struggle" => Self::Struggle,
            "Superconduct" => Self::Superconduct,
            "UnlockFrequencyLimit" => Self::UnlockFrequencyLimit,
            _ => Self::Other(AbilityHash::of(name)),
        }
    }
}

/// A state name list.
///
/// `None` entries are dropped, leaving empty columns out.
pub(crate) fn ability_states<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<AbilityState>, D::Error> {
    let names = Vec::<String>::deserialize(deserializer)?;
    let states = names
        .iter()
        .filter(|name| name.as_str() != "None")
        .map(|name| AbilityState::from_name(name))
        .collect();

    Ok(states)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigModifier {
    pub name: String,
    pub state: Option<AbilityState>,
    /// `properties.Actor_HpThresholdRatio`, the limbo line.
    pub hp_threshold_ratio: Option<DynamicFloat>,
    pub duration: Option<DynamicFloat>,
    /// Every `properties` entry, by name.
    pub properties: Vec<(String, DynamicFloat)>,
    pub is_limited_properties: bool,
    pub element: Option<ModifierElement>,
}

/// `elementType` (hashed, so 7.2's extra names compare) with its `elementDurability`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModifierElement {
    pub element: AbilityHash,
    pub durability: DynamicFloat,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigAbility {
    pub name: String,
    pub hash: AbilityHash,
    pub is_dynamic: bool,
    /// Sorted by name bytes, so the index is the client's modifier local id.
    pub modifiers: Vec<ConfigModifier>,
    /// `abilitySpecials`, the defaults an override map entry replaces.
    pub specials: BTreeMap<AbilityKey, f32>,
    pub sites: Sites,
}

impl ConfigAbility {
    pub fn modifier(&self, local_id: u32) -> Option<&ConfigModifier> {
        self.modifiers.get(usize::try_from(local_id).ok()?)
    }
}

#[derive(Clone, Debug, Default)]
pub struct AbilityConfigs {
    by_name: HashMap<String, Arc<ConfigAbility>>,
    by_hash: HashMap<AbilityHash, Arc<ConfigAbility>>,
}

impl AbilityConfigs {
    /// Two names sharing a hash fail.
    ///
    /// A name defined twice keeps the first.
    pub fn from_configs(
        path: &str,
        configs: impl IntoIterator<Item = ConfigAbility>,
    ) -> Result<Self, PackError> {
        let mut built = Self::default();
        let mut repeated = 0;
        for (row, config) in configs.into_iter().enumerate() {
            if built.by_name.contains_key(&config.name) {
                repeated += 1;
                continue;
            }

            if let Some(held) = built.by_hash.get(&config.hash) {
                return Err(PackError::Invalid {
                    path: path.to_owned(),
                    row,
                    message: format!(
                        "{} and {} share hash {}",
                        held.name, config.name, config.hash
                    ),
                });
            }

            let config = Arc::new(config);
            built.by_hash.insert(config.hash, config.clone());
            built.by_name.insert(config.name.clone(), config);
        }

        if repeated > 0 {
            debug!("{path}: {repeated} abilities defined again, the first kept");
        }

        Ok(built)
    }

    pub fn get(&self, name: &str) -> Option<&Arc<ConfigAbility>> {
        self.by_name.get(name)
    }

    pub fn by_hash(&self, hash: AbilityHash) -> Option<&Arc<ConfigAbility>> {
        self.by_hash.get(&hash)
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<ConfigAbility>> {
        self.by_name.values()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Every `BinOutput/Ability/**` file in path order, plain copies first. None loads empty.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        if !pack.exists(ABILITY_DIR) {
            debug!("{ABILITY_DIR}: not in the pack, no ability configs");
            return Ok(Self::default());
        }

        let mut names = pack
            .list(ABILITY_DIR, ".json", Depth::All)
            .map_err(|error| vec![error])?;
        names.sort();

        let mut loaded = Loaded::default();
        let mut errors = Vec::new();
        let paths: Vec<String> = names.iter().map(|name| join(ABILITY_DIR, name)).collect();
        for read in read_each::<AbilityFile>(pack, &paths) {
            match read {
                Ok(file) => loaded.add(file),
                Err(error) => errors.push(error),
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Self::from_configs(ABILITY_DIR, plain_first(loaded.finish())).map_err(|error| vec![error])
    }
}

/// 7.2 repeats some configs in a `Typed` dump: a root `$type`, obfuscated types, shifted keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Dump {
    Plain,
    Typed,
}

/// Path order within each dump, so a name in both keeps its plain copy.
fn plain_first(mut configs: Vec<(Dump, ConfigAbility)>) -> impl Iterator<Item = ConfigAbility> {
    configs.sort_by_key(|(dump, _)| *dump);
    configs.into_iter().map(|(_, config)| config)
}

const DEFAULT_OVERRIDE: &str = "Default";

/// One ability file: a list of `{ "<override>": config }`.
///
/// Only `"Default"` is read.
type AbilityFile = Vec<BTreeMap<String, RawAbility>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAbility {
    ability_name: String,
    #[serde(default)]
    is_dynamic_ability: bool,
    #[serde(default)]
    modifiers: BTreeMap<String, RawModifier>,
    /// A few 7.2 specials are `%` strings, not numbers. They have no default.
    #[serde(default)]
    ability_specials: BTreeMap<String, Value>,
    #[serde(flatten)]
    lists: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawModifier {
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    duration: Option<DynamicFloat>,
    #[serde(default)]
    properties: BTreeMap<String, DynamicFloat>,
    #[serde(default)]
    is_limited_properties: bool,
    #[serde(default)]
    element_type: Option<String>,
    #[serde(default)]
    element_durability: DynamicFloat,
    #[serde(flatten)]
    lists: Map<String, Value>,
}

const HP_THRESHOLD_RATIO: &str = "Actor_HpThresholdRatio";

type Lists = Map<String, Value>;

/// Configs in path order.
///
/// One holding a 7.2 list key is numbered again at the end.
#[derive(Default)]
struct Loaded {
    configs: Vec<(Dump, ConfigAbility)>,
    provisional: Vec<Provisional>,
    type_names: TypeNames,
    extra_lists: ExtraLists,
}

/// The lists of `configs[index]`, kept until every file has named its 7.2 list keys.
struct Provisional {
    index: usize,
    lists: Lists,
    modifiers: Vec<Lists>,
}

impl Loaded {
    fn add(&mut self, file: AbilityFile) {
        for mut entry in file {
            let Some(mut raw) = entry.remove(DEFAULT_OVERRIDE) else {
                continue;
            };

            let dump = if raw.lists.contains_key("$type") {
                Dump::Typed
            } else {
                Dump::Plain
            };

            let (sites, numbered) = number_sites(
                &raw.lists,
                raw.modifiers.values().map(|modifier| &modifier.lists),
                &mut self.type_names,
                &mut self.extra_lists,
            );
            if numbered == Numbered::Provisional {
                let modifiers = raw.modifiers.values_mut();
                let modifiers = modifiers.map(|modifier| mem::take(&mut modifier.lists));
                self.provisional.push(Provisional {
                    index: self.configs.len(),
                    lists: mem::take(&mut raw.lists),
                    modifiers: modifiers.collect(),
                });
            }

            self.configs.push((dump, config_of(raw, sites)));
        }
    }

    fn finish(mut self) -> Vec<(Dump, ConfigAbility)> {
        for config in &self.provisional {
            let (sites, _) = number_sites(
                &config.lists,
                &config.modifiers,
                &mut self.type_names,
                &mut self.extra_lists,
            );
            self.configs[config.index].1.sites = sites;
        }

        self.configs
    }
}

fn config_of(raw: RawAbility, sites: Sites) -> ConfigAbility {
    let specials = raw
        .ability_specials
        .iter()
        .filter_map(|(name, value)| Some((key_hash(name), value.as_f64()? as f32)))
        .collect();
    let modifiers = raw
        .modifiers
        .into_iter()
        .map(|(name, modifier)| ConfigModifier {
            name,
            state: modifier.state.as_deref().map(AbilityState::from_name),
            hp_threshold_ratio: modifier.properties.get(HP_THRESHOLD_RATIO).cloned(),
            duration: modifier.duration,
            properties: modifier.properties.into_iter().collect(),
            is_limited_properties: modifier.is_limited_properties,
            element: modifier
                .element_type
                .filter(|element| element != "None")
                .map(|element| ModifierElement {
                    element: AbilityHash::of(&element),
                    durability: modifier.element_durability,
                }),
        })
        .collect();

    ConfigAbility {
        hash: AbilityHash::of(&raw.ability_name),
        name: raw.ability_name,
        is_dynamic: raw.is_dynamic_ability,
        modifiers,
        specials,
        sites,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binout::ability::action::ActionKind;
    use crate::binout::ability::site::Site;

    fn config(name: &str) -> ConfigAbility {
        ConfigAbility {
            name: name.to_owned(),
            hash: AbilityHash::of(name),
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: Sites::default(),
        }
    }

    fn parse(json: &str) -> Vec<ConfigAbility> {
        let mut loaded = Loaded::default();
        loaded.add(serde_json::from_str(json).unwrap());
        let configs = loaded.finish();

        configs.into_iter().map(|(_, config)| config).collect()
    }

    /// The 7.2 Cryo traveler's `AbilityControlBlock` embryos.
    ///
    /// Every override hash is `"Default"`'s.
    const CRYO_TRAVELER_EMBRYOS: [(&str, u32); 15] = [
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_Attack01",
            62_913_300,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_Attack02",
            62_913_301,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_Attack03",
            62_913_302,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_Attack04",
            62_913_303,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_Attack05",
            62_913_304,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_ExtraAttack_1",
            1_298_206_751,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_ExtraAttack_2",
            1_298_206_752,
        ),
        (
            "Avatar_PlayerBoy_Ice_StarSuperconducted_FallingAnthem",
            2_144_094_989,
        ),
        ("Avatar_PlayerBoy_ExtraAttack_Ice", 3_725_013_646),
        ("Avatar_Player_ElementalArt_Ice", 566_238_904),
        ("Avatar_Player_Ice_ElementalBurst_CameraExit", 3_627_337_953),
        ("Avatar_Player_Ice_ElementalBurst_Initiate", 2_763_782_243),
        (
            "Avatar_Player_Ice_ElementalBurst_WeaponDisplay",
            1_226_944_524,
        ),
        ("Avatar_Player_Ice_EmotionControl", 2_050_576_478),
        (
            "Avatar_Player_Ice_StarReaction_Damage_Up_By_Attack",
            3_033_233_204,
        ),
    ];

    #[test]
    fn the_cryo_traveler_embryo_hashes_match_the_config_hashes() {
        for (name, embryo) in CRYO_TRAVELER_EMBRYOS {
            let configs = parse(&format!(
                r#"[{{ "Default": {{ "abilityName": "{name}" }} }}]"#
            ));
            assert_eq!(configs[0].hash, AbilityHash(embryo), "{name}");
        }
    }

    #[test]
    fn config_hashes_match_the_client_embryo_hashes() {
        assert_eq!(key_hash("Default"), AbilityKey(AbilityHash(1_178_079_449)));
        let configs = parse(
            r#"[{ "Default": { "abilityName": "Avatar_DefaultAbility_VisionReplaceDieInvincible" } }]"#,
        );
        assert_eq!(configs[0].hash, AbilityHash(2_306_062_007));
    }

    #[test]
    fn modifier_local_ids_follow_byte_order_of_names() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "A", "modifiers": {
                "b_lower": {}, "Zeta": { "state": "Invincible" }, "Alpha": {}, "_under": {}
            } } }]"#,
        );
        let names: Vec<&str> = configs[0]
            .modifiers
            .iter()
            .map(|modifier| modifier.name.as_str())
            .collect();
        assert_eq!(names, ["Alpha", "Zeta", "_under", "b_lower"]);

        let zeta = configs[0].modifier(1).unwrap();
        assert_eq!(zeta.state, Some(AbilityState::Invincible));
        assert_eq!(configs[0].modifier(4), None);
    }

    #[test]
    fn a_modifier_reads_its_hp_threshold_ratio() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "A", "modifiers": {
                "Const": { "state": "Limbo", "properties": { "Actor_HpThresholdRatio": 0.3 } },
                "Keyed": { "properties": { "Actor_HpThresholdRatio": "LimboHPRatio",
                                           "Actor_AttackRatio": 0.2 } },
                "None": { "properties": { "Actor_AttackRatio": 0.2 } }
            } } }]"#,
        );
        let ratios: Vec<_> = configs[0]
            .modifiers
            .iter()
            .map(|modifier| modifier.hp_threshold_ratio.clone())
            .collect();
        assert_eq!(
            ratios,
            [
                Some(DynamicFloat::Const(0.3)),
                Some(DynamicFloat::Key(key_hash("LimboHPRatio"))),
                None
            ]
        );
    }

    #[test]
    fn a_modifier_reads_its_element() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "A", "modifiers": {
                "Burn": { "elementType": "Overdose", "elementDurability": "Gauge" },
                "Dry": { "elementType": "None", "elementDurability": 1.0 },
                "Plain": {}
            } } }]"#,
        );

        let burn = configs[0].modifier(0).unwrap();
        let expected = ModifierElement {
            element: AbilityHash::of("Overdose"),
            durability: DynamicFloat::Key(key_hash("Gauge")),
        };

        assert_eq!(burn.element, Some(expected));
        assert_eq!(configs[0].modifier(1).unwrap().element, None);
        assert_eq!(configs[0].modifier(2).unwrap().element, None);
    }

    #[test]
    fn a_modifier_reads_its_duration_and_properties() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "A", "modifiers": {
                "Buff": { "duration": "BuffTime", "isLimitedProperties": true,
                          "properties": { "Actor_CriticalDelta": 0.2,
                                          "Actor_AttackRatio": ["Ratio", 2, "MUL"] } },
                "Plain": {}
            } } }]"#,
        );
        let buff = configs[0].modifier(0).unwrap();
        assert_eq!(buff.duration, Some(DynamicFloat::Key(key_hash("BuffTime"))));
        assert!(buff.is_limited_properties);

        let names: Vec<&str> = buff
            .properties
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(names, ["Actor_AttackRatio", "Actor_CriticalDelta"]);
        assert_eq!(buff.properties[1].1, DynamicFloat::Const(0.2));

        let plain = configs[0].modifier(1).unwrap();
        assert_eq!(
            (
                plain.duration.as_ref(),
                plain.properties.len(),
                plain.is_limited_properties
            ),
            (None, 0, false)
        );
    }

    #[test]
    fn specials_and_sites_are_read_with_the_config() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "A",
                "abilitySpecials": { "HealAmount": 100.0, "Track": "%GV_Track" },
                "onAdded": [{ "$type": "HealHP", "amount": "HealAmount" }],
                "modifiers": { "M": { "onAdded": [{ "$type": "DebugLog" }] } } } }]"#,
        );
        let config = &configs[0];
        assert_eq!(
            config.specials,
            BTreeMap::from([(key_hash("HealAmount"), 100.0)])
        );

        let heal = LocalId::AbilityAction { config: 0, action: 1 };
        let log = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
        assert!(config.sites.get(heal.encode()).is_some());
        assert!(config.sites.get(log.encode()).is_some());
        assert_eq!(config.modifier(0).unwrap().name, "M");
    }

    #[test]
    fn a_config_read_before_another_shows_a_7_2_list_takes_that_lists_id() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "Arlecchino",
                    "abilityMixins": [{ "$type": "NewMixin",
                      "PCHKKPAMFJL": [{ "$type": "SetOverrideMapValue" }] }] } },
                { "Default": { "abilityName": "Sigewinne",
                    "abilityMixins": [{ "$type": "NewMixin",
                      "IIHEAEEODAI": [{ "$type": "A" }], "JIJNCMIHHEB": [{ "$type": "B" }],
                      "LFFPKMPAFGA": [{ "$type": "C" }] }] } }]"#,
        );
        let type_at = |ability: &ConfigAbility, config, action| {
            let local_id = LocalId::AbilityMixin { mixin: 0, config, action };
            match ability.sites.get(local_id.encode()) {
                Some(Site::Action(action)) => action.type_name.0.to_string(),
                other => panic!("{local_id:?}: {other:?}"),
            }
        };

        assert_eq!(type_at(&configs[0], 3, 1), "SetOverrideMapValue");
        assert_eq!(type_at(&configs[1], 0, 1), "A");
        assert_eq!(type_at(&configs[1], 1, 2), "B");
        assert_eq!(type_at(&configs[1], 2, 3), "C");
    }

    #[test]
    fn a_hash_collision_fails_the_load() {
        let colliding = ConfigAbility { hash: AbilityHash::of("A"), ..config("B") };
        let error =
            AbilityConfigs::from_configs("BinOutput/Ability/x.json", [config("A"), colliding])
                .unwrap_err();
        assert!(
            error.to_string().contains("BinOutput/Ability/x.json"),
            "{error}"
        );
    }

    #[test]
    fn a_name_defined_twice_keeps_the_first() {
        let first = ConfigAbility { is_dynamic: true, ..config("A") };
        let configs = AbilityConfigs::from_configs("x", [first, config("A")]).unwrap();
        assert_eq!(configs.len(), 1);
        assert!(configs.get("A").unwrap().is_dynamic);
        assert!(configs.by_hash(AbilityHash::of("A")).unwrap().is_dynamic);
    }

    #[test]
    fn a_name_in_both_7_2_dumps_keeps_the_plain_copy() {
        let mut loaded = Loaded::default();
        loaded.add(
            serde_json::from_str(
                r#"[{ "Default": { "$type": "ECIJFKLDIPB", "abilityName": "Heal",
                "modifiers": { "M": { "onAdded": [{ "$type": "BHKHMEDGJGH" }] } } } }]"#,
            )
            .unwrap(),
        );
        loaded.add(
            serde_json::from_str(
                r#"[{ "Default": { "abilityName": "Heal",
                "modifiers": { "M": { "onAdded": [{ "$type": "HealHP" }] } } } }]"#,
            )
            .unwrap(),
        );

        let configs = AbilityConfigs::from_configs("x", plain_first(loaded.finish())).unwrap();
        let heal = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
        let site = configs.get("Heal").unwrap().sites.get(heal.encode());
        assert!(
            matches!(site, Some(Site::Action(action)) if action.kind == ActionKind::HealHp),
            "{site:?}"
        );
    }

    #[test]
    fn only_the_default_override_is_read() {
        let configs = parse(
            r#"[{ "Default": { "abilityName": "A", "isDynamicAbility": true },
                  "TestOverrideAvatar": { "abilityName": "A" } },
                { "TestOverrideMonster": { "abilityName": "B" } }]"#,
        );
        assert_eq!(configs.len(), 1);
        assert!(configs[0].is_dynamic);
    }

    #[test]
    fn an_unknown_state_name_is_kept_as_its_hash() {
        assert_eq!(AbilityState::from_name("LockHP"), AbilityState::LockHP);
        assert_eq!(
            AbilityState::from_name("ElementFrozen"),
            AbilityState::ElementFrozen
        );
        assert_eq!(
            AbilityState::from_name("NewState"),
            AbilityState::Other(AbilityHash::of("NewState"))
        );
    }

    #[test]
    fn local_id_round_trips_for_every_tag() {
        let ids = [
            LocalId::AbilityAction { config: 63, action: (1 << 23) - 1 },
            LocalId::AbilityMixin { mixin: 5, config: 63, action: (1 << 17) - 1 },
            LocalId::ModifierAction { modifier: 63, config: 2, action: 9 },
            LocalId::ModifierMixin {
                modifier: 1,
                mixin: 63,
                config: 7,
                action: (1 << 11) - 1,
            },
        ];
        for id in ids {
            assert_eq!(LocalId::decode(id.encode()), Some(id), "{id:?}");
        }
    }

    #[test]
    fn an_ability_action_local_id_packs_config_and_action() {
        let id = LocalId::AbilityAction { config: 0, action: 1 };
        assert_eq!(id.encode(), 513);
        assert_eq!(LocalId::decode(513), Some(id));
    }

    #[test]
    fn a_modifier_action_local_id_packs_modifier_config_and_action() {
        let id = LocalId::ModifierAction { modifier: 2, config: 1, action: 3 };
        assert_eq!(id.encode(), 98_835);
        assert_eq!(LocalId::decode(98_835), Some(id));
    }

    #[test]
    fn a_modifier_mixin_local_id_packs_every_field() {
        let id = LocalId::ModifierMixin { modifier: 1, mixin: 0, config: 0, action: 0 };
        assert_eq!(id.encode(), 12);
        assert_eq!(LocalId::decode(12), Some(id));
    }

    #[test]
    fn a_meta_or_unknown_tag_is_no_local_id() {
        assert_eq!(LocalId::decode(0), None);
        assert_eq!(LocalId::decode(5), None);
        assert_eq!(LocalId::decode(7 | 1 << 9), None);
    }

    #[test]
    fn a_local_id_with_bit_31_set_decodes() {
        let id = LocalId::AbilityAction { config: 1, action: 1 << 22 };
        assert!(id.encode() < 0);
        assert_eq!(LocalId::decode(id.encode()), Some(id));
    }
}
