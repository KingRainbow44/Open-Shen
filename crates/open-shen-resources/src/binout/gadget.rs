use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::error::PackError;
use crate::json::read_dir;
use crate::pack::PackDir;

const GADGET_CONFIG_DIR: &str = "BinOutput/Gadget";

/// A config's `combat.property`; official reads its flags as false when the block is absent.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetCombatProperty {
    pub hp: f32,
    pub attack: f32,
    pub defense: f32,
    #[serde(rename = "isLockHP")]
    pub is_lock_hp: bool,
    pub is_invincible: bool,
    pub use_creator_property: bool,
    pub level: u32,
    pub level_option: LevelOption,
}

/// Official `data::LevelOption`: where a client gadget's level comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum LevelOption {
    DungeonLevel,
    WorldLevel,
    Creator,
    #[default]
    #[serde(other)]
    None,
}

/// A config's `vehicle` block, what official `GadgetVehicleComp` reads of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleConfig {
    pub vehicle_type: VehicleType,
    pub default_level: u32,
    /// The team buff a rider holds while seated; none when the block's `serverBuffId` is 0.
    pub server_buff_id: Option<u32>,
    pub stamina: VehicleStamina,
    /// False on the 7.2 client's remote-control vehicles, whose blocks list no `seats`.
    pub has_seats: bool,
}

/// A vehicle block's `stamina`, what official `GadgetVehicleComp` spends and recovers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct VehicleStamina {
    #[serde(rename = "staminaUpperLimit")]
    pub upper_limit: f32,
    /// Per second while the vehicle's motion state is `SKIFF_DASH`.
    #[serde(rename = "dashStaminaCost")]
    pub dash_cost_per_s: f32,
    /// Once, as the vehicle's motion state turns `SKIFF_DASH`.
    #[serde(rename = "sprintStaminaCost")]
    pub sprint_cost: f32,
    #[serde(rename = "staminaRecoverSpeed")]
    pub recover_per_s: f32,
    #[serde(rename = "staminaRecoverWaitTime")]
    pub recover_wait_s: f32,
}

/// Official 3.4 `data::VehicleType` and the 7.2 client's later types, by `vehicleType` name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleType {
    Ship,
    Skiff,
    Sorush,
    Natsaurus,
    ParamMove,
    /// A name no client source checked so far lists.
    Unrecovered,
}

impl VehicleType {
    fn from_name(name: &str) -> Self {
        match name {
            "Ship" => Self::Ship,
            "Skiff" => Self::Skiff,
            "Sorush" => Self::Sorush,
            "Natsaurus" => Self::Natsaurus,
            "ParamMove" => Self::ParamMove,
            _ => Self::Unrecovered,
        }
    }

    /// The enum value vehicle events carry and watcher params name; 3 to 5 read from 7.2.
    pub const fn code(self) -> Option<u32> {
        match self {
            Self::Ship => Some(1),
            Self::Skiff => Some(2),
            Self::Sorush => Some(3),
            Self::Natsaurus => Some(4),
            Self::ParamMove => Some(5),
            Self::Unrecovered => None,
        }
    }
}

/// A config's `fishingZone`, what official `FishPoolComp` reads of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishingZone {
    pub born_radius: f32,
    pub flee_radius: f32,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ConfigGadget {
    #[serde(rename = "canRemoveByClient")]
    can_remove_by_client: bool,
    combat: Combat,
    equipment: Equipment,
    vehicle: Option<ConfigVehicle>,
    misc: Misc,
    #[serde(rename = "fishingZone")]
    fishing_zone: Option<FishingZone>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ConfigVehicle {
    vehicle_type: String,
    default_level: u32,
    server_buff_id: u32,
    stamina: VehicleStamina,
    seats: Vec<IgnoredAny>,
}

impl ConfigVehicle {
    /// Official `createPlayerVehicle` refuses a `vehicleType` of `None`.
    fn config(&self) -> Option<VehicleConfig> {
        if self.vehicle_type.is_empty() || self.vehicle_type == "None" {
            return None;
        }
        Some(VehicleConfig {
            vehicle_type: VehicleType::from_name(&self.vehicle_type),
            default_level: self.default_level,
            server_buff_id: Some(self.server_buff_id).filter(|id| *id != 0),
            stamina: self.stamina,
            has_seats: !self.seats.is_empty(),
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Misc {
    custom_gadget_node: Option<CustomGadgetNode>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CustomGadgetNode {
    slot_map: BTreeMap<String, CustomGadgetSlot>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CustomGadgetSlot {
    slot_config_id: u32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Equipment {
    attach_to: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Combat {
    property: Option<GadgetCombatProperty>,
}

/// The `combat.property`, `equipment.attachTo`, `vehicle`, custom gadget slots, `fishingZone`
/// and `canRemoveByClient`, by name.
#[derive(Debug, Default)]
pub struct GadgetConfigs {
    properties: HashMap<String, GadgetCombatProperty>,
    attach_points: HashMap<String, String>,
    vehicles: HashMap<String, VehicleConfig>,
    custom_slots: HashMap<String, BTreeMap<String, u32>>,
    fishing_zones: HashMap<String, FishingZone>,
    removable_by_client: HashSet<String>,
}

impl GadgetConfigs {
    /// Each file maps config names to configs; a pack without the folder loads none.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        if !pack.exists(GADGET_CONFIG_DIR) {
            return Ok(Self::default());
        }
        let files = read_dir::<HashMap<String, ConfigGadget>>(pack, GADGET_CONFIG_DIR)?;
        Ok(Self::from_files(files.into_iter().map(|(_, file)| file)))
    }

    fn from_files(files: impl IntoIterator<Item = HashMap<String, ConfigGadget>>) -> Self {
        let mut configs = Self::default();
        for file in files {
            for (name, config) in file {
                if config.can_remove_by_client {
                    configs.removable_by_client.insert(name.clone());
                }
                if let Some(node) = config.misc.custom_gadget_node {
                    let slots = node
                        .slot_map
                        .into_iter()
                        .map(|(identifier, slot)| (identifier, slot.slot_config_id))
                        .collect();
                    configs.custom_slots.entry(name.clone()).or_insert(slots);
                }
                if !config.equipment.attach_to.is_empty() {
                    configs
                        .attach_points
                        .entry(name.clone())
                        .or_insert(config.equipment.attach_to);
                }
                if let Some(zone) = config.fishing_zone {
                    configs.fishing_zones.entry(name.clone()).or_insert(zone);
                }
                if let Some(vehicle) = config.vehicle.as_ref().and_then(ConfigVehicle::config) {
                    configs.vehicles.entry(name.clone()).or_insert(vehicle);
                }
                if let Some(property) = config.combat.property {
                    configs.properties.entry(name).or_insert(property);
                }
            }
        }

        configs
    }

    pub fn property(&self, json_name: &str) -> Option<&GadgetCombatProperty> {
        self.properties.get(json_name)
    }

    /// `canRemoveByClient`: official honours `EvtDestroyServerGadgetNotify` only for these.
    pub fn can_remove_by_client(&self, json_name: &str) -> bool {
        self.removable_by_client.contains(json_name)
    }

    /// Lets the client remove `json_name`'s gadgets, for packs built in code.
    pub fn with_removable_by_client(mut self, json_name: &str) -> Self {
        self.removable_by_client.insert(json_name.to_owned());
        self
    }

    /// A monster weapon's `equipment.attachTo`, official `addWeaponGadget`'s default part.
    pub fn attach_point(&self, json_name: &str) -> Option<&str> {
        self.attach_points.get(json_name).map(String::as_str)
    }

    pub fn vehicle(&self, json_name: &str) -> Option<&VehicleConfig> {
        self.vehicles.get(json_name)
    }

    /// Adds the vehicle block of `json_name`, for packs built in code.
    pub fn with_vehicle(mut self, json_name: &str, vehicle: VehicleConfig) -> Self {
        self.vehicles.insert(json_name.to_owned(), vehicle);
        self
    }

    /// `misc.customGadgetNode.slotMap`: slot identifier to `CusmtomGadgetSlotExcelConfigData` id.
    pub fn custom_slots(&self, json_name: &str) -> Option<&BTreeMap<String, u32>> {
        self.custom_slots.get(json_name)
    }

    /// Adds the custom gadget slots of `json_name`, for packs built in code.
    pub fn with_custom_slots(mut self, json_name: &str, slots: &[(&str, u32)]) -> Self {
        let slots = slots
            .iter()
            .map(|(identifier, slot)| ((*identifier).to_owned(), *slot))
            .collect();
        self.custom_slots.insert(json_name.to_owned(), slots);
        self
    }

    pub fn fishing_zone(&self, json_name: &str) -> Option<&FishingZone> {
        self.fishing_zones.get(json_name)
    }

    /// Adds the fishing zone of `json_name`, for packs built in code.
    pub fn with_fishing_zone(mut self, json_name: &str, zone: FishingZone) -> Self {
        self.fishing_zones.insert(json_name.to_owned(), zone);
        self
    }

    /// Adds the attach point of `json_name`, for packs built in code.
    pub fn with_attach_point(mut self, json_name: &str, attach_to: &str) -> Self {
        self.attach_points
            .insert(json_name.to_owned(), attach_to.to_owned());
        self
    }

    /// The configs carrying a `combat.property` block.
    pub fn len(&self) -> usize {
        self.properties.len()
    }

    pub fn is_empty(&self) -> bool {
        self.properties.is_empty()
    }
}

impl FromIterator<(String, GadgetCombatProperty)> for GadgetConfigs {
    fn from_iter<I: IntoIterator<Item = (String, GadgetCombatProperty)>>(properties: I) -> Self {
        Self {
            properties: properties.into_iter().collect(),
            attach_points: HashMap::new(),
            vehicles: HashMap::new(),
            custom_slots: HashMap::new(),
            fishing_zones: HashMap::new(),
            removable_by_client: HashSet::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configs(files: &[&str]) -> GadgetConfigs {
        GadgetConfigs::from_files(files.iter().map(|file| serde_json::from_str(file).unwrap()))
    }

    #[test]
    fn a_config_property_reads_its_props_and_flags() {
        let configs = configs(&[r#"{
            "SceneObj_Gather_Default_Ore": { "combat": { "beHit": {},
                "property": { "hp": 99999.0, "isGhostToAllied": true, "weight": 50.0 } } },
            "SearchPoint": { "combat": { "property": { "hp": 99999.0, "isLockHP": true } } },
            "Leaves": { "combat": { "property": { "attack": 20.0, "defense": 5,
                "isInvincible": true, "useCreatorProperty": true } } }
        }"#]);

        let ore = configs.property("SceneObj_Gather_Default_Ore").unwrap();
        assert_eq!((ore.hp, ore.attack, ore.defense), (99999.0, 0.0, 0.0));
        assert!(!ore.is_lock_hp && !ore.is_invincible && !ore.use_creator_property);
        assert!(configs.property("SearchPoint").unwrap().is_lock_hp);
        let leaves = configs.property("Leaves").unwrap();
        assert_eq!((leaves.attack, leaves.defense), (20.0, 5.0));
        assert!(leaves.is_invincible && leaves.use_creator_property);
        assert_eq!(configs.len(), 3);
    }

    #[test]
    fn a_custom_gadget_node_reads_its_slot_config_ids() {
        let configs = configs(&[r#"{
            "FlowerPot": { "misc": { "customGadgetNode": { "cameraSettings": {},
                "slotMap": { "Flower1": { "namedTransform": "Slot1", "slotConfigId": 1 },
                             "Flower2": { "namedTransform": "Slot2", "slotConfigId": 2 } } } } },
            "Plain": { "misc": { "escapeEffect": "" } }
        }"#]);
        let slots = configs.custom_slots("FlowerPot").unwrap();
        assert_eq!(
            slots
                .iter()
                .map(|(name, id)| (name.as_str(), *id))
                .collect::<Vec<_>>(),
            [("Flower1", 1), ("Flower2", 2)]
        );
        assert!(configs.custom_slots("Plain").is_none());
    }

    #[test]
    fn a_fishing_zone_reads_its_born_and_flee_radius() {
        let configs = configs(&[r#"{
            "SceneObj_Area_Common_Property_Ani_Water_FishingShoal_03": { "fishingZone": {
                "bornRadius": 2.75, "checkCD": 0.05, "fleeRadius": 2.0, "validRadius": 3.0 } },
            "Plain": { "misc": {} }
        }"#]);

        let zone = configs
            .fishing_zone("SceneObj_Area_Common_Property_Ani_Water_FishingShoal_03")
            .unwrap();
        assert_eq!((zone.born_radius, zone.flee_radius), (2.75, 2.0));
        assert!(configs.fishing_zone("Plain").is_none());
    }

    #[test]
    fn a_config_property_reads_its_level_and_level_option() {
        let configs = configs(&[r#"{
            "Summon": { "combat": { "property": { "level": 90, "levelOption": "Creator" } } },
            "Field": { "combat": { "property": { "levelOption": "DungeonLevel" } } },
            "Odd": { "combat": { "property": { "levelOption": "SomethingNew" } } }
        }"#]);

        let summon = configs.property("Summon").unwrap();
        assert_eq!(
            (summon.level, summon.level_option),
            (90, LevelOption::Creator)
        );
        let field = configs.property("Field").unwrap();
        assert_eq!(
            (field.level, field.level_option),
            (0, LevelOption::DungeonLevel)
        );
        assert_eq!(
            configs.property("Odd").unwrap().level_option,
            LevelOption::None
        );
    }

    #[test]
    fn a_gadget_config_reads_can_remove_by_client() {
        let configs = configs(&[r#"{
            "Itto_ElementalArt_OniBull": { "canRemoveByClient": true, "hasModel": true },
            "Kept": { "canRemoveByClient": false },
            "Plain": { "hasModel": true }
        }"#]);

        assert!(configs.can_remove_by_client("Itto_ElementalArt_OniBull"));
        assert!(!configs.can_remove_by_client("Kept"));
        assert!(!configs.can_remove_by_client("Plain"));
        assert!(!configs.can_remove_by_client("Missing"));
    }

    #[test]
    fn a_gadget_config_reads_its_equipment_attach_point() {
        let configs = configs(&[r#"{
            "MonEquip_Shield_02": { "equipment": { "attachTo": "equip02", "auxToTrans": "",
                "equipEntityType": "Shield", "subAttachTo": "" } },
            "MonEquip_Club": { "combat": { "property": { "hp": 1.0 } },
                "equipment": { "attachTo": "equip01" } },
            "NoPoint": { "equipment": { "attachTo": "" } },
            "Plain": { "hasModel": true }
        }"#]);

        assert_eq!(configs.attach_point("MonEquip_Shield_02"), Some("equip02"));
        assert_eq!(configs.attach_point("MonEquip_Club"), Some("equip01"));
        assert_eq!(configs.attach_point("NoPoint"), None);
        assert_eq!(configs.attach_point("Plain"), None);
        assert_eq!(configs.len(), 1);
    }

    #[test]
    fn a_gadget_config_reads_its_vehicle_block_unless_its_type_is_none() {
        let configs = configs(&[r#"{
            "Skiff_Normal_01": { "vehicle": { "defaultLevel": 30, "maxSeatCount": 1,
                "serverBuffId": 600201, "stamina": { "dashStaminaCost": 10.2,
                "extraStaminaUpperLimit": 200.0, "sprintStaminaCost": 1.0,
                "staminaRecoverSpeed": 25.0, "staminaRecoverWaitTime": 1.5,
                "staminaUpperLimit": 240.0 }, "vehicleType": "Skiff",
                "seats": [{ "attachTo": "seat0", "optionID": 1001 }] } },
            "Buffless": { "vehicle": { "serverBuffId": 0, "vehicleType": "Sorush" } },
            "Seatless": { "vehicle": { "vehicleType": "Natsaurus" } },
            "Untyped": { "vehicle": { "defaultLevel": 30, "vehicleType": "None" } },
            "Plain": { "hasModel": true }
        }"#]);

        let stamina = VehicleStamina {
            upper_limit: 240.0,
            dash_cost_per_s: 10.2,
            sprint_cost: 1.0,
            recover_per_s: 25.0,
            recover_wait_s: 1.5,
        };
        let skiff = VehicleConfig {
            vehicle_type: VehicleType::Skiff,
            default_level: 30,
            server_buff_id: Some(600201),
            stamina,
            has_seats: true,
        };
        assert_eq!(configs.vehicle("Skiff_Normal_01"), Some(&skiff));
        let buffless = configs.vehicle("Buffless").unwrap();
        assert_eq!(buffless.server_buff_id, None);
        assert!(!configs.vehicle("Seatless").unwrap().has_seats);
        assert_eq!(configs.vehicle("Untyped"), None);
        assert_eq!(configs.vehicle("Plain"), None);
        assert!(configs.is_empty());
    }

    #[test]
    fn vehicle_types_carry_their_client_codes_and_unknown_ones_none() {
        let typed = |name| VehicleType::from_name(name);

        assert_eq!(typed("Ship").code(), Some(1));
        assert_eq!(typed("Skiff").code(), Some(2));
        assert_eq!(typed("Sorush").code(), Some(3));
        assert_eq!(typed("Natsaurus").code(), Some(4));
        assert_eq!(typed("ParamMove").code(), Some(5));
        assert_eq!(typed("Hovercraft"), VehicleType::Unrecovered);
        assert_eq!(typed("Hovercraft").code(), None);
    }

    #[test]
    fn a_config_without_a_property_block_is_left_out() {
        let configs = configs(&[
            r#"{ "Plain": { "combatTemplate": "", "hasModel": true },
                 "NoProperty": { "combat": { "beHit": {} } } }"#,
            r#"{ "Other": { "combat": { "property": {} } } }"#,
        ]);

        assert!(configs.property("Plain").is_none());
        assert!(configs.property("NoProperty").is_none());
        assert_eq!(
            configs.property("Other"),
            Some(&GadgetCombatProperty::default())
        );
    }

    #[test]
    fn a_name_in_two_files_keeps_the_first() {
        let configs = configs(&[
            r#"{ "Twice": { "combat": { "property": { "hp": 1.0 } } } }"#,
            r#"{ "Twice": { "combat": { "property": { "hp": 2.0 } } } }"#,
        ]);

        assert_eq!(configs.property("Twice").unwrap().hp, 1.0);
    }
}
