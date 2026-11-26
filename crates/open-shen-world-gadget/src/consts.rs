//! Gadget states and excel gadget types, with the script constant tables this crate owns.

use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{ConstTable, LuaError, UNKNOWN_CONSTANT, Vm};
use tracing::warn;

macro_rules! gadget_states {
    ($($name:ident = $value:literal => $lua:literal,)*) => {
        /// States stay a plain `u32`: scripts set arbitrary numbers and the client animates them.
        pub struct GadgetState;

        impl GadgetState {
            $(pub const $name: u32 = $value;)*
        }

        pub const GADGET_STATE: ConstTable = ConstTable {
            name: "GadgetState",
            members: &[$(($lua, $value),)*],
        };
    };
}

gadget_states! {
    DEFAULT = 0 => "Default",
    GATHER_DROP = 1 => "GatherDrop",
    CHEST_LOCKED = 101 => "ChestLocked",
    CHEST_OPENED = 102 => "ChestOpened",
    CHEST_TRAP = 103 => "ChestTrap",
    CHEST_BRAMBLE = 104 => "ChestBramble",
    CHEST_FROZEN = 105 => "ChestFrozen",
    CHEST_ROCK = 106 => "ChestRock",
    EXCITED_STATE = 200 => "ExcitedState",
    GEAR_START = 201 => "GearStart",
    GEAR_STOP = 202 => "GearStop",
    GEAR_ACTION1 = 203 => "GearAction1",
    GEAR_ACTION2 = 204 => "GearAction2",
    DESTROY_STATE = 300 => "DestroyState",
    CRYSTAL_RESONATE1 = 301 => "CrystalResonate1",
    CRYSTAL_RESONATE2 = 302 => "CrystalResonate2",
    CRYSTAL_EXPLODE = 303 => "CrystalExplode",
    CRYSTAL_DRAIN = 304 => "CrystalDrain",
    STATUE_ACTIVE = 401 => "StatueActive",
    ACTION01 = 901 => "Action01",
    ACTION02 = 902 => "Action02",
    ACTION03 = 903 => "Action03",
}

macro_rules! gadget_types {
    ($($variant:ident = $code:literal,)*) => {
        /// The excel `type`, coded as official 3.4 `EntityType`, then as the 7.2 client's from 73.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum GadgetType {
            $($variant,)*
            Unknown,
        }

        impl GadgetType {
            pub fn from_name(name: &str) -> Self {
                match name {
                    $(stringify!($variant) => Self::$variant,)*
                    _ => Self::Unknown,
                }
            }

            /// `SceneGadgetInfo.gadget_type`; 0 for a name neither enum has.
            pub const fn code(self) -> u32 {
                match self {
                    $(Self::$variant => $code,)*
                    Self::Unknown => 0,
                }
            }
        }
    };
}

gadget_types! {
    Bullet = 3,
    AttackPhyisicalUnit = 4,
    AOE = 5,
    Camera = 6,
    EnviroArea = 7,
    Equip = 8,
    MonsterEquip = 9,
    Grass = 10,
    Level = 11,
    TransPointFirst = 13,
    TransPointFirstGadget = 14,
    TransPointSecond = 15,
    TransPointSecondGadget = 16,
    DropItem = 17,
    Field = 18,
    Gadget = 19,
    Water = 20,
    GatherPoint = 21,
    GatherObject = 22,
    AirflowField = 23,
    SpeedupField = 24,
    Gear = 25,
    Chest = 26,
    EnergyBall = 27,
    ElemCrystal = 28,
    Timeline = 29,
    Worktop = 30,
    Platform = 32,
    AmberWind = 33,
    EnvAnimal = 34,
    SealGadget = 35,
    Tree = 36,
    Bush = 37,
    QuestGadget = 38,
    Lightning = 39,
    RewardPoint = 40,
    RewardStatue = 41,
    WindSeed = 43,
    MpPlayRewardPoint = 44,
    ViewPoint = 45,
    GeneralRewardPoint = 47,
    OfferingGadget = 49,
    EyePoint = 50,
    MiracleRing = 51,
    Foundation = 52,
    WidgetGadget = 53,
    Vehicle = 54,
    DangerZone = 55,
    EchoShell = 56,
    HomeGatherObject = 57,
    Projector = 58,
    Screen = 59,
    CustomTile = 60,
    FishPool = 61,
    FishRod = 62,
    CustomGadget = 63,
    RoguelikeOperatorGadget = 64,
    ActivityInteractGadget = 65,
    BlackMud = 66,
    SubEquip = 67,
    UIInteractGadget = 68,
    NightCrowGadget = 69,
    Partner = 70,
    DeshretObeliskGadget = 71,
    CoinCollectLevelGadget = 72,
    UgcSpecialGadget = 73,
    UgcTowerLevelUpGadget = 74,
    JourneyGearOperatorGadget = 75,
    CurveMoveGadget = 76,
    MagnetPlant = 77,
    BrokenIce = 78,
}

impl GadgetType {
    /// Official `Entity::isMovable` is false for these types alone.
    pub const IMMOVABLE: [Self; 8] = [
        Self::Chest,
        Self::ElemCrystal,
        Self::Worktop,
        Self::SealGadget,
        Self::RewardStatue,
        Self::MpPlayRewardPoint,
        Self::ViewPoint,
        Self::GeneralRewardPoint,
    ];
}

/// Official 3.4 `script_lib_base` `RouteType`, the codes of `platform::RouteType`.
pub const ROUTE_TYPE: ConstTable = ConstTable {
    name: "RouteType",
    members: &[("OneWay", 0), ("Reciprocate", 1), ("Loop", 2)],
};

/// Official 3.4 `script_lib_base` `RouteRecordMode`, the codes of `platform::RecordMode`.
pub const ROUTE_RECORD_MODE: ConstTable = ConstTable {
    name: "RouteRecordMode",
    members: &[("None", 0), ("Prereach", 1), ("Reach", 2)],
};

/// Official 3.4 `script_lib_base` binds only these two of the proto's seven born types.
pub const GADGET_BORN_TYPE: ConstTable = ConstTable {
    name: "GadgetBornType",
    members: &[("NONE", 0), ("GROUND", 6)],
};

/// This crate's tables; world-group's `SANDBOX_TABLES` bring the rest.
pub const SANDBOX_TABLES: &[ConstTable] = &[
    GADGET_STATE,
    GADGET_BORN_TYPE,
    ROUTE_TYPE,
    ROUTE_RECORD_MODE,
];

/// `VmInstallers` entry: the tables as globals, unknown members read `UNKNOWN_CONSTANT`.
pub(crate) fn install_tables(vm: &mut Vm) -> Result<(), LuaError> {
    for constants in SANDBOX_TABLES {
        let table = const_table(vm, constants).map_err(|error| LuaError::Runtime {
            path: constants.name.into(),
            message: error.to_string(),
        })?;
        vm.install_global(constants.name, Value::Table(table))?;
    }
    Ok(())
}

fn const_table(vm: &Vm, constants: &ConstTable) -> open_shen_lua::mlua::Result<Table> {
    let lua = vm.lua();
    let table = lua.create_table_from(constants.members.iter().copied())?;
    let name = constants.name;
    let unknown = lua.create_function(move |_, (_, member): (Table, Value)| {
        warn!("unknown constant {name}.{member:?} reads as {UNKNOWN_CONSTANT}");
        Ok(UNKNOWN_CONSTANT)
    })?;
    let meta = lua.create_table()?;
    meta.raw_set("__index", unknown)?;
    table.set_metatable(Some(meta))?;
    Ok(table)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GadgetBornType;
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{Harness, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn member(name: &str) -> Option<i64> {
        GADGET_STATE
            .members
            .iter()
            .find(|(member, _)| *member == name)
            .map(|(_, value)| *value)
    }

    #[test]
    fn gadget_state_values_match_the_official_table() {
        let official = [
            ("Default", 0),
            ("GatherDrop", 1),
            ("ChestLocked", 101),
            ("ChestOpened", 102),
            ("ChestTrap", 103),
            ("ChestBramble", 104),
            ("ChestFrozen", 105),
            ("ChestRock", 106),
            ("ExcitedState", 200),
            ("GearStart", 201),
            ("GearStop", 202),
            ("DestroyState", 300),
            ("CrystalExplode", 303),
            ("CrystalDrain", 304),
            ("StatueActive", 401),
        ];
        for (name, value) in official {
            assert_eq!(member(name), Some(value), "{name}");
        }
        assert_eq!(GadgetState::CHEST_OPENED, 102);
    }

    #[test]
    fn the_7_1_extra_gadget_states_are_listed() {
        let extra = [
            ("GearAction1", 203),
            ("GearAction2", 204),
            ("CrystalResonate1", 301),
            ("CrystalResonate2", 302),
            ("Action01", 901),
            ("Action02", 902),
            ("Action03", 903),
        ];
        for (name, value) in extra {
            assert_eq!(member(name), Some(value), "{name}");
        }
    }

    #[test]
    fn the_immovable_gadget_types_match_official_is_movable() {
        let codes = GadgetType::IMMOVABLE.map(GadgetType::code);
        assert_eq!(codes, [26, 28, 30, 35, 41, 44, 45, 47]);
    }

    #[test]
    fn route_type_values_match_the_official_table() {
        let route_types = ROUTE_TYPE.members.iter().map(|(name, code)| {
            let parsed = crate::platform::RouteType::from_code(*code).map(|kind| kind.code());
            (*name, parsed)
        });
        let expected = [
            ("OneWay", Some(0)),
            ("Reciprocate", Some(1)),
            ("Loop", Some(2)),
        ];
        assert!(route_types.eq(expected));
    }

    #[test]
    fn route_record_mode_values_match_the_official_table() {
        use crate::platform::RecordMode;

        let modes = ROUTE_RECORD_MODE
            .members
            .iter()
            .map(|(name, code)| (*name, RecordMode::from_code(*code)));
        let expected = [
            ("None", RecordMode::None),
            ("Prereach", RecordMode::Prereach),
            ("Reach", RecordMode::Reach),
        ];
        assert!(modes.eq(expected));
    }

    #[test]
    fn gadget_born_type_values_match_the_official_table() {
        let official = [
            ("NONE", i64::from(GadgetBornType::NONE.0)),
            ("GROUND", i64::from(GadgetBornType::GROUND.0)),
        ];
        assert!(GADGET_BORN_TYPE.members.iter().copied().eq(official));
    }

    #[test]
    fn group_scripts_read_the_born_and_route_type_tables() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, state = GadgetBornType.GROUND * 10 + RouteType.Loop }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();
        assert_eq!(crate::state::gadget_state(&harness.world, gadget), Some(62));
    }

    #[test]
    fn gadget_types_carry_the_official_entity_type_codes() {
        let official = [
            ("AOE", 5),
            ("GatherObject", 22),
            ("Chest", 26),
            ("Worktop", 30),
            ("DangerZone", 55),
            ("EchoShell", 56),
            ("BlackMud", 66),
            ("SubEquip", 67),
            ("UIInteractGadget", 68),
            ("NightCrowGadget", 69),
            ("DeshretObeliskGadget", 71),
            ("CoinCollectLevelGadget", 72),
        ];
        for (name, code) in official {
            assert_eq!(GadgetType::from_name(name).code(), code, "{name}");
        }
        assert_eq!(GadgetType::from_name("NoSuchType"), GadgetType::Unknown);
        assert_eq!(GadgetType::Unknown.code(), 0);
    }

    #[test]
    fn the_gadget_types_after_3_4_carry_the_7_2_client_s_entity_type_codes() {
        let later = [
            ("UgcSpecialGadget", 73),
            ("UgcTowerLevelUpGadget", 74),
            ("JourneyGearOperatorGadget", 75),
            ("CurveMoveGadget", 76),
            ("MagnetPlant", 77),
            ("BrokenIce", 78),
        ];

        for (name, code) in later {
            assert_eq!(GadgetType::from_name(name).code(), code, "{name}");
        }
    }
}
