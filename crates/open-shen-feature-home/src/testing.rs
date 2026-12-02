//! Test-only `Harness`: one restored player over a hand-built home pack, two avatars.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify, AvatarDepots, ProudSkillId};
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AvatarRow, AvatarTables, ConstValueRow, ConstValues, DropTables, FetterLevelRow,
    FurnitureMakeRow, FurnitureRow, FurnitureSuiteRow, HomeAnimalRow, HomeBgmRow,
    HomeBlueprintSlotRow, HomeComfortLevelRow, HomeEventRow, HomeEventType, HomeFurnitureRow,
    HomeFurnitureTypeRow, HomeLevelRow, HomeModuleRow, HomeNpcRow, HomeTables, HomeWoodRow,
    ItemTables, ItemUse, ItemUseOp, MaterialRow, OpenStateRow, ProudSkillRow, ResourcePack,
    RewardRow, Table, WeaponRow, WeaponTables, WoodMaterial,
};
use open_shen_types::{AvatarId, ItemCount, ItemId, ItemType, RewardId, SceneId, Uid, UnixMillis};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
pub(crate) const HOUR_SECS: u64 = 3600;
/// The smallest slot of the test `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT`.
pub(crate) const BLUEPRINT_CD_SECS: u32 = 2;

pub(crate) const WOOD: ItemId = ItemId(101301);
pub(crate) const WOOD_LIMIT: u32 = 5;
pub(crate) const PINE: ItemId = ItemId(101001);
pub(crate) const ORE: ItemId = ItemId(101307);
pub(crate) const FAST_FINISH: ItemId = ItemId(107013);
pub(crate) const REWARD_ITEM: ItemId = ItemId(9001);
pub(crate) const CHAIR: ItemId = ItemId(360101);
/// In furniture type 9002, category 1, which `RETURNER`'s skill refunds.
pub(crate) const TABLE: ItemId = ItemId(360102);
pub(crate) const MODULE_SCROLL: ItemId = ItemId(222001);
pub(crate) const CHAIR_FORMULA: ItemId = ItemId(380101);
pub(crate) const TABLE_FORMULA: ItemId = ItemId(380102);
pub(crate) const SUITE_SCROLL: ItemId = ItemId(350001);
pub(crate) const BGM_SCROLL: ItemId = ItemId(141001);
pub(crate) const ANIMAL: ItemId = ItemId(370001);
/// Special furniture types `NPC` and `Paimon`.
pub(crate) const NPC_PIECE: ItemId = ItemId(370101);
pub(crate) const PAIMON_PIECE: ItemId = ItemId(370102);

pub(crate) const COMPANION: AvatarId = AvatarId(10000003);
/// Holds the furniture return material talent.
pub(crate) const RETURNER: AvatarId = AvatarId(10000006);
const BLADE: ItemId = ItemId(11901);
const RETURN_SKILL: u32 = 492301;

/// Free, free, and one an item unlocks.
pub(crate) const FREE_MODULE: u32 = 1;
pub(crate) const OTHER_FREE_MODULE: u32 = 2;
pub(crate) const PAID_MODULE: u32 = 4;
/// `FREE_MODULE`'s exterior, and a room of it.
pub(crate) const EXTERIOR: SceneId = SceneId(2001);
pub(crate) const ROOM: SceneId = SceneId(2201);
pub(crate) const SUITE: u32 = 31;
pub(crate) const SUITE_GUID: u32 = 4411;
pub(crate) const BGM: u32 = 101;
/// Unlocked for everyone by its row.
pub(crate) const DEFAULT_BGM: u32 = 105;
pub(crate) const LOCKED_BGM: u32 = 102;

pub(crate) const CHAIR_MAKE: u32 = 38;
pub(crate) const TABLE_MAKE: u32 = 39;
/// A chair craft whose speed-up cap is twice `MAX_ACCELERATE_SECS`.
pub(crate) const LONG_MAKE: u32 = 40;
pub(crate) const MAKE_SECS: u32 = 50400;
pub(crate) const MAX_ACCELERATE_SECS: u32 = 14400;
pub(crate) const CHAIR_EXP: u32 = 60;

pub(crate) const LEVEL_REWARD: RewardId = RewardId(4100002);
pub(crate) const EVENT_REWARD: RewardId = RewardId(990002);
pub(crate) const FIRST_EVENT: u32 = 1;
pub(crate) const SECOND_EVENT: u32 = 2;

/// Level 1 then level 2 of the trust rank.
pub(crate) const COIN_CAP: [u32; 2] = [300, 600];
pub(crate) const FETTER_CAP: u32 = 50;
/// Per hour at comfort level 1, then level 2 (comfort 1000 and up).
pub(crate) const COIN_RATE: [u32; 2] = [4, 8];
pub(crate) const FETTER_RATE: u32 = 2;
pub(crate) const COIN_BASE: u32 = 100;

pub(crate) fn line(item: ItemId, count: u32) -> ItemCount {
    ItemCount { item, count }
}

fn material(id: ItemId) -> MaterialRow {
    MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    }
}

fn unlock_item(id: ItemId, use_op: ItemUseOp, unlocked: u32) -> MaterialRow {
    let item_use = ItemUse {
        use_op,
        use_param: vec![unlocked.to_string()],
    };
    MaterialRow {
        item_use: vec![item_use],
        max_use_count: 1,
        ..material(id)
    }
}

fn item_tables() -> ItemTables {
    let constant = |name: &str, values: &[u32]| ConstValueRow {
        name: name.to_owned(),
        value: values.iter().map(u32::to_string).collect(),
    };
    let constants = vec![
        constant("CONST_VALUE_HOME_RESOURCE_PRODUCE_INTERVAL", &[3600, 3600]),
        constant("CONST_VALUE_HOME_RESOURCE_BASE_VALUE", &[COIN_BASE]),
        constant(
            "CONST_VALUE_HOME_ACCELERATE_PARAM",
            &[1, 14400, FAST_FINISH.0],
        ),
        constant(
            "CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT",
            &[5, 10, BLUEPRINT_CD_SECS, 3],
        ),
    ];
    let mut materials: Vec<MaterialRow> = [WOOD, PINE, ORE, FAST_FINISH, REWARD_ITEM]
        .map(material)
        .into();
    materials.extend([
        unlock_item(MODULE_SCROLL, ItemUseOp::UnlockHomeModule, PAID_MODULE),
        unlock_item(CHAIR_FORMULA, ItemUseOp::UnlockFurnitureFormula, CHAIR.0),
        unlock_item(TABLE_FORMULA, ItemUseOp::UnlockFurnitureFormula, TABLE.0),
        unlock_item(SUITE_SCROLL, ItemUseOp::UnlockFurnitureSuite, SUITE),
        unlock_item(BGM_SCROLL, ItemUseOp::UnlockHomeBgm, BGM),
    ]);
    let furniture = [CHAIR, TABLE].map(|id| FurnitureRow {
        id,
        stack_limit: 9999,
        ..FurnitureRow::default()
    });
    ItemTables {
        const_values: ConstValues::from_rows("constants", constants).unwrap(),
        materials: Table::from_rows("materials", materials).unwrap(),
        furniture: Table::from_rows("furniture", furniture.into()).unwrap(),
        ..ItemTables::default()
    }
}

fn avatar_tables() -> AvatarTables {
    let avatar = |id| AvatarRow {
        id,
        initial_weapon: BLADE,
        ..AvatarRow::default()
    };
    let returner = ProudSkillRow {
        proud_skill_id: RETURN_SKILL,
        life_effect_type: "PROUD_EFFECT_FURNITURE_MAKE_RETURN_MATERIAL".to_owned(),
        life_effect_params: ["10000", "1,4,9", "0.5", "", ""].map(str::to_owned).into(),
        ..ProudSkillRow::default()
    };
    let closed = |id: OpenStateId| OpenStateRow {
        id: id.0,
        ..OpenStateRow::default()
    };
    let open_states = [
        crate::OPEN_STATE,
        crate::OPEN_STATE_ENTER,
        crate::OPEN_STATE_AVATAR,
    ]
    .map(closed);
    let fetter_levels = (1..=10).map(|fetter_level| FetterLevelRow {
        fetter_level,
        need_exp: 1000,
    });
    AvatarTables {
        avatars: Table::from_rows("avatars", vec![avatar(COMPANION), avatar(RETURNER)]).unwrap(),
        proud_skills: Table::from_rows("proud skills", vec![returner]).unwrap(),
        open_states: Table::from_rows("open states", open_states.into()).unwrap(),
        fetter_levels: Table::from_rows("fetter levels", fetter_levels.collect()).unwrap(),
        ..AvatarTables::default()
    }
}

fn home_tables() -> HomeTables {
    let module = |id, is_free| HomeModuleRow {
        id,
        is_free,
        world_scene_id: SceneId(2000 + id),
        ..HomeModuleRow::default()
    };
    let level = |level, coin_cap, slots, reward_id| HomeLevelRow {
        level,
        exp: 300,
        home_coin_store_limit: coin_cap,
        home_fetter_exp_store_limit: FETTER_CAP,
        furniture_make_slot_count: slots,
        free_unlock_module_count: level,
        reward_id,
        ..HomeLevelRow::default()
    };
    let comfort = |level_id, comfort, home_coin_produce_rate| HomeComfortLevelRow {
        level_id,
        comfort,
        home_coin_produce_rate,
        companionship_exp_produce_rate: FETTER_RATE,
    };
    let make = |config_id, furniture_item_id, exp| FurnitureMakeRow {
        config_id,
        furniture_item_id,
        count: 1,
        exp,
        make_secs: MAKE_SECS,
        material_items: vec![line(ORE, 8), line(PINE, 4)],
        max_accelerate_secs: MAX_ACCELERATE_SECS,
        quick_fetch_material_num: 1,
    };
    let event = |event_id, order| HomeEventRow {
        event_id,
        event_type: HomeEventType::Reward,
        avatar_id: COMPANION,
        suite_id: SUITE,
        order,
        reward_id: EVENT_REWARD,
        ..HomeEventRow::default()
    };
    let npc = HomeNpcRow {
        avatar_id: COMPANION,
        talk_ids: vec![6900301, 6900302],
        ..HomeNpcRow::default()
    };
    let furniture = HomeFurnitureRow {
        id: TABLE,
        furn_types: vec![9002],
        ..HomeFurnitureRow::default()
    };
    let special = |id, kind: &str| HomeFurnitureRow {
        id,
        special_furniture_type: kind.to_owned(),
        ..HomeFurnitureRow::default()
    };
    let animal = HomeAnimalRow {
        furniture_id: ANIMAL,
        ..HomeAnimalRow::default()
    };
    let blueprint_slots = (1..=3).map(|slot_id| HomeBlueprintSlotRow { slot_id });
    let furniture_type = HomeFurnitureTypeRow {
        type_id: 9002,
        type_category_id: 1,
    };
    let wood = HomeWoodRow {
        wood_id: WOOD,
        material_list: vec![WoodMaterial {
            item: PINE,
            cost: 3,
            gain: 1,
        }],
        exchange_limit: WOOD_LIMIT,
    };
    HomeTables {
        suites: Table::from_rows("suites", vec![FurnitureSuiteRow { suite_id: SUITE }]).unwrap(),
        modules: Table::from_rows(
            "modules",
            vec![
                module(FREE_MODULE, true),
                module(OTHER_FREE_MODULE, true),
                module(PAID_MODULE, false),
            ],
        )
        .unwrap(),
        levels: Table::from_rows(
            "levels",
            vec![
                level(1, COIN_CAP[0], Some(1), RewardId(4100001)),
                level(2, COIN_CAP[1], Some(2), LEVEL_REWARD),
                level(3, COIN_CAP[1], None, RewardId(4100003)),
            ],
        )
        .unwrap(),
        comfort_levels: Table::from_rows(
            "comfort levels",
            vec![comfort(1, 0, COIN_RATE[0]), comfort(2, 1000, COIN_RATE[1])],
        )
        .unwrap(),
        furniture_makes: Table::from_rows(
            "makes",
            vec![
                make(CHAIR_MAKE, CHAIR, CHAIR_EXP),
                make(TABLE_MAKE, TABLE, 30),
                FurnitureMakeRow {
                    max_accelerate_secs: MAX_ACCELERATE_SECS * 2,
                    ..make(LONG_MAKE, CHAIR, CHAIR_EXP)
                },
            ],
        )
        .unwrap(),
        events: Table::from_rows(
            "events",
            vec![event(FIRST_EVENT, 1), event(SECOND_EVENT, 2)],
        )
        .unwrap(),
        npcs: Table::from_rows("npcs", vec![npc]).unwrap(),
        furniture: Table::from_rows(
            "furniture",
            vec![
                furniture,
                special(NPC_PIECE, "NPC"),
                special(PAIMON_PIECE, "Paimon"),
            ],
        )
        .unwrap(),
        animals: Table::from_rows("animals", vec![animal]).unwrap(),
        blueprint_slots: Table::from_rows("blueprint slots", blueprint_slots.collect()).unwrap(),
        furniture_types: Table::from_rows("types", vec![furniture_type]).unwrap(),
        woods: Table::from_rows("woods", vec![wood]).unwrap(),
        bgms: Table::from_rows(
            "bgms",
            vec![
                bgm(BGM, false),
                bgm(LOCKED_BGM, false),
                bgm(DEFAULT_BGM, true),
            ],
        )
        .unwrap(),
        ..HomeTables::default()
    }
}

fn bgm(bgm_id: u32, is_default_unlock: bool) -> HomeBgmRow {
    HomeBgmRow {
        bgm_id,
        is_default_unlock,
        ..HomeBgmRow::default()
    }
}

fn drop_tables() -> DropTables {
    let reward = |reward_id| RewardRow {
        reward_id,
        reward_item_list: vec![line(REWARD_ITEM, 5)],
    };
    DropTables {
        rewards: Table::from_rows("rewards", vec![reward(LEVEL_REWARD), reward(EVENT_REWARD)])
            .unwrap(),
        ..DropTables::default()
    }
}

fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let blade = WeaponRow {
        id: BLADE,
        ..WeaponRow::default()
    };
    pack.set_avatar(avatar_tables());
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![blade]).unwrap(),
        ..WeaponTables::default()
    });
    pack.set_item(item_tables());
    pack.set_home(home_tables());
    pack.set_drops(drop_tables());
    pack
}

#[derive(Resource)]
struct Recorded<T>(Vec<T>);

fn record<T: Send + Sync + 'static>(world: &mut World, signal: T) {
    match world.get_resource_mut::<Recorded<T>>() {
        Some(mut recorded) => recorded.0.push(signal),
        None => world.insert_resource(Recorded(vec![signal])),
    }
}

fn record_event<T: Clone + Send + Sync + 'static>(world: &mut World, event: &T) {
    record(world, event.clone());
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-feature-home",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.on_intent(record::<crate::AddHomeExp>);
        registrar.on_intent(record::<crate::make::SendFurnitureHelp>);
        registrar.on_event(record_event::<crate::make::MakeSlotsChanged>);
        registrar.on_intent(record::<crate::EnterHome>);
        registrar.on_intent(record::<crate::blueprint::BlueprintCall>);
        registrar.on_intent(record::<crate::blueprint::AwayOwnerCall>);
        registrar.on_event(record_event::<crate::HomeCreated>);
        registrar.on_event(record_event::<crate::HomeUnlocksChanged>);
        registrar.on_event(record_event::<crate::FriendEnterHomeOptionChanged>);
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save at level 1, two avatars, packets dropped.
    pub fn new() -> Self {
        Self::with_kind(WorldKind::Big, UID)
    }

    /// The owner standing in its own home world.
    pub fn at_home() -> Self {
        Self::with_kind(WorldKind::Home, UID)
    }

    /// The player visiting `owner`'s home world.
    pub fn in_home_of(owner: Uid) -> Self {
        Self::with_kind(WorldKind::Home, owner)
    }

    fn with_kind(kind: WorldKind, owner: Uid) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner,
            kind,
            seed: 1,
            data: Arc::new(test_pack()),
            now: NOW,
        };
        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };
        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::PlayerLevel,
            1,
        );
        for avatar_id in [COMPANION, RETURNER] {
            avatar::obtain(
                &mut harness.world,
                harness.player,
                avatar_id,
                ActionReasonType::GM,
                AddNotify::Skip,
            );
        }
        let returner = avatar::by_id(&harness.world, harness.player, RETURNER).unwrap();
        let mut depots = harness.world.get_mut::<AvatarDepots>(returner).unwrap();
        let current = depots.current;
        let state = depots.depots.entry(current).or_default();
        state.inherent_proud.insert(ProudSkillId(RETURN_SKILL));
        harness.settle();
        harness.sent();
        harness
    }

    pub fn open(&mut self, id: OpenStateId) {
        open_state::set(&mut self.world, self.player, id, 1);
        self.settle();
        self.sent();
    }

    pub fn give(&mut self, item_id: ItemId, count: u32) {
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(
            &mut self.world,
            self.player,
            &[line(item_id, count)],
            reason,
        );
        self.settle();
        self.sent();
    }

    pub fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    pub fn now_secs(&self) -> u32 {
        crate::now_secs(&self.world)
    }

    /// Advances the wall clock and fires the timers now due.
    pub fn advance_secs(&mut self, secs: u64) {
        let now = self.world.resource::<WallClock>().now();
        self.world
            .resource_mut::<WallClock>()
            .set(UnixMillis(now.0 + secs * 1000));
        fire_due(&mut self.world, &mut |_| {});
        self.settle();
    }

    pub fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// Every sent message of type `M`, decoded, in send order.
    pub fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }

    /// Every sent message with its recipient, taken, in send order.
    pub fn outbound(&mut self) -> Vec<(Recipient, Packet)> {
        let outbound = self.world.resource_mut::<Outbox>().take();
        outbound
            .into_iter()
            .map(|sent| (sent.to, sent.packet))
            .collect()
    }

    /// Another player restored into this world with an empty save, packets dropped.
    pub fn join(&mut self, uid: Uid) -> Entity {
        let save = SaveEnvelope::default();
        let player = self
            .registry
            .restore_player(&mut self.world, uid, &save, WorldRole::Guest)
            .unwrap();
        self.settle();
        self.sent();
        player
    }

    /// The `PlayerPhase::Leaving` hooks a leave runs before its save.
    pub fn leave(&mut self, player: Entity) {
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Leaving, player);
        self.settle();
    }

    /// Every recorded event or intent of type `T` so far, taken.
    pub fn recorded<T: Send + Sync + 'static>(&mut self) -> Vec<T> {
        self.world
            .remove_resource::<Recorded<T>>()
            .map_or_else(Vec::new, |recorded| recorded.0)
    }
}
