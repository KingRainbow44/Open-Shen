//! Test-only `Harness`: one restored player over a hand-built pack with a few global watchers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{AddNotify, by_id, obtain};
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::basic::guid::next_guid;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::equip::{self, EquipSlot};
use open_shen_player_core::event::{PlayerEventKind, emit_player};
use open_shen_player_core::item::{Reliquary, TpsWeapon, Weapon, grant};
use open_shen_player_core::scene_progress;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AbilityGroup, AbilityGroupTable, AbilityTables, AvatarIdentityType, AvatarRow,
    AvatarSkillDepotRow, AvatarSkillRow, AvatarTables, CatalogRow, CatalogType, CityRow,
    DropTables, DungeonEntryRow, DungeonTables, EntityAbility, ExplorationTables,
    FeatureTagGroupRow, FeatureTagGroups, GlobalWatcherRow, InvestigationMonsterRow, ItemTables,
    LocalLegendRewardRow, LocalLegendRow, MaterialRow, MonsterCategory, PushTipsRow, ReliquaryRow,
    ResourcePack, RewardRow, ScenePoint, ScenePointKind, ScenePoints, SceneRow, SceneTables, Table,
    TransPointType, TriggerConfig, TypeName, WatcherPredicate, WatcherPredicateType, WatcherTables,
    WatcherTriggerType, WeaponRow, WeaponTables, WorldAreaRow, WorldAreaType, WorldWatcherRow,
};
use open_shen_types::{
    AvatarId, ClientSeq, DungeonId, ElementType, EquipType, GadgetId, Guid, ItemCount, ItemId,
    ItemType, MonsterId, PointId, QuestId, RewardId, SceneId, SceneType, SkillDepotId, SkillId,
    Uid, UnixMillis, WeaponType,
};

use crate::event::WatcherProgressed;
use crate::global::push_tips::{PushTips, PushTipsState};
use crate::state::{WatcherConfig, WatcherId, WatcherProgress, Watchers};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
/// Made up, as is every id below.
pub(crate) const ITEM: ItemId = ItemId(900_001);
/// A handbook `Elite` enemy, and the `Boss` one.
pub(crate) const ELITE_MONSTER: MonsterId = MonsterId(23_030_101);
pub(crate) const BOSS_MONSTER: MonsterId = MonsterId(29_010_101);
pub(crate) const OTHER_ITEM: ItemId = ItemId(900_002);
pub(crate) const RELIC_RANK_4: ItemId = ItemId(900_104);
pub(crate) const RELIC_RANK_5: ItemId = ItemId(900_105);
/// Set 1, rank 4: flower, plume, sands, goblet and circlet, in slot order.
pub(crate) const SET_RELICS: [ItemId; 5] = [
    ItemId(900_201),
    ItemId(900_202),
    ItemId(900_203),
    ItemId(900_204),
    ItemId(900_205),
];
/// Reading set 7, two books, while no material carries set 99.
pub(crate) const READING_SET: u32 = 7;
pub(crate) const READINGS: [ItemId; 2] = [ItemId(900_301), ItemId(900_302)];
/// Set 2, rank 4, a circlet.
pub(crate) const OTHER_SET_CIRCLET: ItemId = ItemId(900_206);
/// No predicate, and two of `ITEM` finish it and start `TIP`.
///
/// It and `GATED_GLOBAL` sync catalog 2.
pub(crate) const LOOSE_GLOBAL: u32 = 7001;
/// Live once `GATE_QUEST` is finished, with five of `ITEM`.
pub(crate) const GATED_GLOBAL: u32 = 7002;
pub(crate) const GATE_QUEST: QuestId = QuestId(35101);
/// Live while a bow user is the current avatar.
pub(crate) const AVATAR_GLOBAL: u32 = 7003;
/// Live from card game level 2.
pub(crate) const GCG_GLOBAL: u32 = 7005;
/// No `progress`, so retired the moment `ZERO_QUEST`'s finish enables it.
pub(crate) const ZERO_GLOBAL: u32 = 7006;
pub(crate) const ZERO_QUEST: QuestId = QuestId(35102);
/// Its trigger has no handler.
const UNSUPPORTED_GLOBAL: u32 = 7004;
pub(crate) const TIP: u32 = 7101;
/// No watcher starts these, with one of `OTHER_ITEM` each through `REWARD`.
pub(crate) const REWARD_TIP: u32 = 7102;
pub(crate) const OTHER_REWARD_TIP: u32 = 7103;
pub(crate) const REWARD: RewardId = RewardId(710_001);
/// Bow user with feature tag `BOW_TAG`, `FIRE` like `SWORDSMAN`, a main character with none.
pub(crate) const BOWMAN: AvatarId = AvatarId(10_000_901);
pub(crate) const SWORDSMAN: AvatarId = AvatarId(10_000_902);
const FIRE_DEPOT: SkillDepotId = SkillDepotId(9101);
const FIRE_BURST: SkillId = SkillId(91_011);
/// `ElementType::Fire`'s code.
pub(crate) const FIRE: u32 = 1;
pub(crate) const BOW_TAG: u32 = 1055;
const BOW_TAG_GROUP: u32 = 90;
pub(crate) const BLADE: ItemId = ItemId(11101);
pub(crate) const OTHER_BLADE: ItemId = ItemId(11406);
/// `ABILITY_GROUP` targets `LISTENER`, `BOW_ABILITY_GROUP` targets `BOW_LISTENER`.
pub(crate) const ABILITY_GROUP: &str = "Test_Watcher_Group";
pub(crate) const BOW_ABILITY_GROUP: &str = "Test_Watcher_Bow_Group";
pub(crate) const LISTENER: &str = "Test_Watcher_Listener";
pub(crate) const BOW_LISTENER: &str = "Test_Watcher_Bow_Listener";
pub(crate) const TEYVAT: SceneId = SceneId(3);
/// Two waypoints of `TEYVAT`, locked until unlocked, in `CITY`'s `AREA`.
pub(crate) const WAYPOINT: PointId = PointId(547);
pub(crate) const OTHER_WAYPOINT: PointId = PointId(548);
/// A statue and a domain in `AREA`, a waypoint in `FAR_AREA`.
pub(crate) const STATUE: PointId = PointId(549);
pub(crate) const DOMAIN: PointId = PointId(550);
pub(crate) const FAR_WAYPOINT: PointId = PointId(551);
/// Both level 1 areas of `TEYVAT`, which makes it a city scene.
pub(crate) const CITY: u32 = 1;
pub(crate) const AREA: u32 = 1;
pub(crate) const FAR_AREA: u32 = 2;
/// No city holds an area of it, `ISLAND_WAYPOINT` is its waypoint and `ISLAND_AREA` its area.
pub(crate) const ISLAND: SceneId = SceneId(5);
pub(crate) const ISLAND_WAYPOINT: PointId = PointId(1);
pub(crate) const ISLAND_AREA: u32 = 600;
pub(crate) const DUNGEON_SCENE: SceneId = SceneId(4001);

pub(crate) const CHEST: GadgetId = GadgetId(70_210_001);
/// The one dungeon a `DUNGEON_ENTRY_TYPE_TRIAL` entry lists.
pub(crate) const WEEKLY_BOSS_DUNGEON: DungeonId = DungeonId(4201);

pub(crate) fn config(kind: WatcherTriggerType, params: [&str; 5], progress: u32) -> WatcherConfig {
    WatcherConfig {
        trigger: TypeName::Known(kind),
        params: params.map(Box::from),
        progress,
    }
}

fn trigger(kind: WatcherTriggerType, param: &str) -> TriggerConfig {
    TriggerConfig {
        trigger: TypeName::Known(kind),
        params: [param, "", "", "", ""].map(Box::from),
    }
}

fn predicate(kind: WatcherPredicateType, params: Vec<u32>) -> WatcherPredicate {
    WatcherPredicate { kind, params }
}

fn global(
    id: u32,
    predicates: Vec<WatcherPredicate>,
    trigger: TriggerConfig,
    progress: u32,
) -> GlobalWatcherRow {
    GlobalWatcherRow {
        id,
        predicate_configs: predicates,
        trigger_config: trigger,
        progress,
        is_disuse: false,
    }
}

fn watcher_tables() -> WatcherTables {
    let padding = predicate(WatcherPredicateType::None, vec![0]);
    let globals = vec![
        global(
            LOOSE_GLOBAL,
            vec![padding.clone()],
            trigger(WatcherTriggerType::ObtainMaterialNum, "900001"),
            2,
        ),
        global(
            GATED_GLOBAL,
            vec![
                predicate(WatcherPredicateType::QuestFinish, vec![GATE_QUEST.0, 0]),
                padding.clone(),
            ],
            trigger(WatcherTriggerType::ObtainMaterialNum, "900001"),
            5,
        ),
        global(
            AVATAR_GLOBAL,
            vec![predicate(WatcherPredicateType::CurrentAvatar, vec![2, 12])],
            trigger(WatcherTriggerType::CombatConfigCommon, "Ability:Modifier"),
            1,
        ),
        global(
            GCG_GLOBAL,
            vec![predicate(WatcherPredicateType::GcgLevel, vec![2, 0])],
            trigger(WatcherTriggerType::ObtainMaterialNum, "900001"),
            9,
        ),
        global(
            ZERO_GLOBAL,
            vec![predicate(
                WatcherPredicateType::QuestFinish,
                vec![ZERO_QUEST.0],
            )],
            trigger(WatcherTriggerType::ObtainMaterialNum, "900001"),
            0,
        ),
        global(
            UNSUPPORTED_GLOBAL,
            vec![padding],
            trigger(
                WatcherTriggerType::ActivityChannellerSlabFinishAllOneoffDungeon,
                "",
            ),
            1,
        ),
    ];
    let tip = |push_tips_id, watcher_id, reward_id| PushTipsRow {
        push_tips_id,
        watcher_id,
        reward_id,
        ..PushTipsRow::default()
    };

    let tips = vec![
        tip(TIP, LOOSE_GLOBAL, 0),
        tip(REWARD_TIP, 0, REWARD.0),
        tip(OTHER_REWARD_TIP, 0, REWARD.0),
    ];
    let catalog = |id, kind, sync_watcher_list| CatalogRow { id, kind, sync_watcher_list };
    let catalogs = vec![
        catalog(1, CatalogType::Aranara, Vec::new()),
        catalog(
            2,
            CatalogType::DeshretGuide,
            vec![LOOSE_GLOBAL, GATED_GLOBAL],
        ),
    ];

    WatcherTables {
        globals: Table::from_rows("GlobalWatcherConfigData.json", globals).unwrap(),
        push_tips: Table::from_rows("PushTipsConfigData.json", tips).unwrap(),
        catalogs: Table::from_rows("CatalogExcelConfigData.json", catalogs).unwrap(),
        ..WatcherTables::default()
    }
}

fn item_tables() -> ItemTables {
    let material = |id| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    };

    let book = |id| MaterialRow { set_id: READING_SET, ..material(id) };
    let relic = |id, rank_level| ReliquaryRow { id, rank_level, ..ReliquaryRow::default() };
    let set_relic = |id, set_id, equip_type| ReliquaryRow { set_id, equip_type, ..relic(id, 4) };
    let slots = [
        EquipType::Bracer,
        EquipType::Necklace,
        EquipType::Shoes,
        EquipType::Ring,
        EquipType::Dress,
    ];
    let mut relics = vec![relic(RELIC_RANK_4, 4), relic(RELIC_RANK_5, 5)];
    relics.extend(
        SET_RELICS
            .into_iter()
            .zip(slots)
            .map(|(id, slot)| set_relic(id, 1, slot)),
    );
    relics.push(set_relic(OTHER_SET_CIRCLET, 2, EquipType::Dress));

    ItemTables {
        materials: Table::from_rows(
            "MaterialExcelConfigData.json",
            vec![
                material(ITEM),
                material(OTHER_ITEM),
                book(READINGS[0]),
                book(READINGS[1]),
            ],
        )
        .unwrap(),
        reliquaries: Table::from_rows("ReliquaryExcelConfigData.json", relics).unwrap(),
        ..ItemTables::default()
    }
}

fn scene_tables() -> SceneTables {
    let point = |kind, area_id, trans_type| ScenePoint {
        kind,
        area_id,
        trans_type,
        ..ScenePoint::default()
    };

    let waypoint = |area_id| {
        point(
            ScenePointKind::SceneTransPoint,
            area_id,
            TransPointType::Normal,
        )
    };

    let points = vec![
        (WAYPOINT, waypoint(AREA)),
        (OTHER_WAYPOINT, waypoint(AREA)),
        (
            STATUE,
            point(ScenePointKind::SceneTransPoint, AREA, TransPointType::Tower),
        ),
        (
            DOMAIN,
            point(ScenePointKind::DungeonEntry, AREA, TransPointType::Normal),
        ),
        (FAR_WAYPOINT, waypoint(FAR_AREA)),
    ];
    let island = vec![(ISLAND_WAYPOINT, waypoint(0))];
    let file =
        |points: Vec<(PointId, ScenePoint)>| ScenePoints { points: points.into_iter().collect() };
    let area = |id, scene_id| WorldAreaRow {
        id,
        scene_id,
        area_type: WorldAreaType::Level1,
        area_id1: id,
        area_id2: 0,
        ..Default::default()
    };

    let areas = vec![
        area(AREA, TEYVAT),
        area(FAR_AREA, TEYVAT),
        area(ISLAND_AREA, ISLAND),
    ];
    let city = CityRow {
        city_id: CITY,
        area_id_vec: vec![AREA, FAR_AREA],
        ..CityRow::default()
    };
    let scene = |id, scene_type| SceneRow { id, scene_type, ..SceneRow::default() };
    let scenes = vec![
        scene(TEYVAT, SceneType::World),
        scene(DUNGEON_SCENE, SceneType::Dungeon),
    ];

    SceneTables {
        scenes: Table::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        points: [(TEYVAT, file(points)), (ISLAND, file(island))]
            .into_iter()
            .collect(),
        world_areas: Table::from_rows("WorldAreaConfigData.json", areas).unwrap(),
        cities: Table::from_rows("CityConfigData.json", vec![city]).unwrap(),
        ..SceneTables::default()
    }
}

fn avatar_tables() -> AvatarTables {
    let avatar = |id, feature_tag_group_id| AvatarRow {
        id,
        initial_weapon: BLADE,
        feature_tag_group_id,
        skill_depot_id: FIRE_DEPOT,
        ..AvatarRow::default()
    };

    let depot = AvatarSkillDepotRow {
        id: FIRE_DEPOT,
        energy_skill: FIRE_BURST,
        ..AvatarSkillDepotRow::default()
    };

    let burst = AvatarSkillRow {
        id: FIRE_BURST,
        cost_elem_type: ElementType::Fire,
        ..AvatarSkillRow::default()
    };

    let group = |ability: &str| AbilityGroup {
        target_type: "ABILITY_GROUP_TARGET_AVATAR".to_owned(),
        target_abilities: vec![EntityAbility {
            ability_name: ability.to_owned(),
            ability_override: String::new(),
            light_weight_remove: false,
        }],
    };

    let groups = BTreeMap::from([
        (ABILITY_GROUP.to_owned(), group(LISTENER)),
        (BOW_ABILITY_GROUP.to_owned(), group(BOW_LISTENER)),
    ]);

    AvatarTables {
        avatars: Table::from_rows(
            "AvatarExcelConfigData.json",
            vec![
                AvatarRow {
                    avatar_identity_type: AvatarIdentityType::Normal,
                    weapon_type: WeaponType::Bow,
                    ..avatar(BOWMAN, BOW_TAG_GROUP)
                },
                avatar(SWORDSMAN, 0),
            ],
        )
        .unwrap(),
        skill_depots: Table::from_rows("AvatarSkillDepotExcelConfigData.json", vec![depot])
            .unwrap(),
        skills: Table::from_rows("AvatarSkillExcelConfigData.json", vec![burst]).unwrap(),
        ability_groups: AbilityGroupTable::from_files(vec![groups]),
        ..AvatarTables::default()
    }
}

fn weapon_tables() -> WeaponTables {
    let weapon = |id| WeaponRow { id, rank_level: 1, ..WeaponRow::default() };
    WeaponTables {
        weapons: Table::from_rows(
            "WeaponExcelConfigData.json",
            vec![weapon(BLADE), weapon(OTHER_BLADE)],
        )
        .unwrap(),
        ..WeaponTables::default()
    }
}

fn ability_tables() -> AbilityTables {
    let bow = FeatureTagGroupRow { group_id: BOW_TAG_GROUP, tag_ids: vec![BOW_TAG] };
    AbilityTables {
        feature_tags: FeatureTagGroups::from_rows("FeatureTagGroupExcelConfigData.json", vec![bow])
            .unwrap(),
        ..AbilityTables::default()
    }
}

fn drop_tables() -> DropTables {
    let reward = RewardRow {
        reward_id: REWARD,
        reward_item_list: vec![ItemCount { item: OTHER_ITEM, count: 1 }],
    };
    DropTables {
        rewards: Table::from_rows("RewardExcelConfigData.json", vec![reward]).unwrap(),
        ..DropTables::default()
    }
}

fn dungeon_tables() -> DungeonTables {
    let trial = DungeonEntryRow {
        id: 1,
        entry_type: DungeonEntryRow::TRIAL.to_owned(),
        cooldown_tips_dungeon_id: vec![WEEKLY_BOSS_DUNGEON],
        ..DungeonEntryRow::default()
    };
    DungeonTables {
        entries: Table::from_rows("DungeonEntryExcelConfigData.json", vec![trial]).unwrap(),
        ..DungeonTables::default()
    }
}

pub(crate) fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(avatar_tables());
    pack.set_weapon(weapon_tables());
    pack.set_item(item_tables());
    pack.set_scene(scene_tables());
    pack.set_watcher(watcher_tables());
    pack.set_ability(ability_tables());
    pack.set_drops(drop_tables());
    pack.set_dungeon(dungeon_tables());
    pack.set_exploration(exploration_tables());

    pack
}

fn exploration_tables() -> ExplorationTables {
    let enemy = |id, monster, category| InvestigationMonsterRow {
        id,
        monster_id_list: vec![monster],
        monster_category: category,
        ..InvestigationMonsterRow::default()
    };
    let enemies = vec![
        enemy(1, ELITE_MONSTER, MonsterCategory::Elite),
        enemy(6, BOSS_MONSTER, MonsterCategory::Boss),
    ];

    ExplorationTables {
        investigation_monsters: Table::from_rows("InvestigationMonsterConfigData.json", enemies)
            .unwrap(),
        ..ExplorationTables::default()
    }
}

#[derive(Resource, Default)]
struct FinishedQuests(BTreeSet<u32>);

#[derive(Resource, Default)]
struct ProgressLog(Vec<WatcherProgressed>);

#[derive(Resource, Default)]
struct GcgLevel(u32);

fn quest_finished(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<FinishedQuests>()
        .is_some_and(|quests| quests.0.contains(&params[0]))
}

fn gcg_level(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<GcgLevel>()
        .is_some_and(|level| level.0 >= params[0])
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-watcher-log",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.init_world(|world, _| {
            register_cond(world, CondKind::QuestFinished, quest_finished);
            register_cond(world, CondKind::GcgLevel, gcg_level);
        });
        registrar.on_event::<WatcherProgressed>(|world, event| {
            world.get_resource_or_init::<ProgressLog>().0.push(*event);
        });
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, settled, packets dropped, the burst not yet run.
    pub fn new() -> Self {
        Self::with_pack(test_pack())
    }

    /// `new` over the test pack with `rows` as its world watcher table.
    pub fn with_world_watchers(rows: Vec<WorldWatcherRow>) -> Self {
        let mut pack = test_pack();
        pack.set_watcher(WatcherTables {
            worlds: Table::from_rows("WorldWatcherConfigData.json", rows).unwrap(),
            ..watcher_tables()
        });

        Self::with_pack(pack)
    }

    /// `with_world_watchers` with a Valiant Chronicles table besides.
    pub fn with_legends(
        watchers: Vec<WorldWatcherRow>,
        legends: Vec<LocalLegendRow>,
        rewards: Vec<LocalLegendRewardRow>,
    ) -> Self {
        let mut pack = test_pack();
        pack.set_watcher(WatcherTables {
            worlds: Table::from_rows("world watchers", watchers).unwrap(),
            local_legends: Table::from_rows("legends", legends).unwrap(),
            local_legend_rewards: Table::from_rows("legend rewards", rewards).unwrap(),
            ..watcher_tables()
        });

        Self::with_pack(pack)
    }

    fn with_pack(pack: ResourcePack) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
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
        harness.settle();
        harness.sent();

        harness
    }

    /// The `Login` hooks, then the burst, as the game runs them.
    pub fn login(&mut self) {
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, self.player);
        self.settle();
        self.registry.run_login_burst(&mut self.world, self.player);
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

    pub fn run(&mut self, act: impl FnOnce(&mut World, Entity)) {
        act(&mut self.world, self.player);
        self.settle();
    }

    pub fn add(&mut self, id: WatcherId, config: &WatcherConfig) {
        self.run(|world, player| crate::api::add(world, player, id, config));
    }

    pub fn feed(&mut self, event: crate::input::WatcherEvent) {
        self.run(|world, player| crate::input::feed(world, player, &event));
    }

    pub fn progress(&self, id: WatcherId) -> Option<WatcherProgress> {
        crate::api::progress(&self.world, self.player, id)
    }

    pub fn set_dormant(&mut self, id: WatcherId, cur: u32) {
        let mut entity = self.world.entity_mut(self.player);
        let mut watchers = entity.entry::<Watchers>().or_default().into_mut();
        let saved = crate::state::Saved { cur, ..Default::default() };
        watchers.dormant.insert(id, saved);
    }

    pub fn obtain(&mut self, item: ItemId, count: u32) {
        let line = ItemCount { item, count };
        let reason = ActionReasonType::GATHER.into();
        self.run(|world, player| {
            grant(world, player, &[line], reason);
        });
    }

    pub fn pay(&mut self, item: ItemId, count: u32) {
        let kind = PlayerEventKind::ItemsLost {
            items: vec![ItemCount { item, count }],
            reason: ActionReasonType::COMBINE,
        };
        self.run(|world, player| emit_player(world, player, kind));
    }

    pub fn level_up(&mut self, old: u32, new: u32) {
        let kind = PlayerEventKind::LevelUp { old, new };
        self.run(|world, player| emit_player(world, player, kind));
    }

    pub fn set_level(&mut self, level: u32) {
        set_prop(
            &mut self.world,
            self.player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
        self.settle();
    }

    pub fn obtain_avatar(&mut self, avatar_id: AvatarId) {
        let reason = ActionReasonType::GM;
        self.run(|world, player| {
            obtain(world, player, avatar_id, reason, AddNotify::Skip);
        });
    }

    /// Obtains `avatar_id` if needed and makes it the current avatar.
    pub fn field(&mut self, avatar_id: AvatarId) -> Guid {
        if by_id(&self.world, self.player, avatar_id).is_none() {
            self.obtain_avatar(avatar_id);
        }

        let avatar = by_id(&self.world, self.player, avatar_id).unwrap();
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        self.world.entity_mut(self.player).insert(team);

        self.world.get::<ObjectGuid>(avatar).unwrap().0
    }

    pub fn set_gcg_level(&mut self, level: u32) {
        self.world.insert_resource(GcgLevel(level));
    }

    pub fn set_tip(&mut self, tip: u32, state: PushTipsState) {
        let mut entity = self.world.entity_mut(self.player);
        let mut tips = entity.entry::<PushTips>().or_default().into_mut();
        tips.0.insert(tip, state);
    }

    pub fn unlock_point(&mut self, scene: SceneId, point: PointId) {
        self.run(|world, player| {
            assert!(scene_progress::unlock_point(world, player, scene, point));
        });
    }

    pub fn enter_dungeon(&mut self) {
        self.world.entity_mut(self.player).insert(WorldFacts {
            scene_id: DUNGEON_SCENE,
            players: 1,
            in_own_world: true,
            is_host: true,
            in_dungeon: true,
            world_mp: false,
        });
    }

    pub fn unlock_area(&mut self, scene: SceneId, area: u32) {
        self.run(|world, player| {
            assert!(scene_progress::unlock_area(world, player, scene, area));
        });
    }

    pub fn emit(&mut self, kind: PlayerEventKind) {
        self.run(|world, player| emit_player(world, player, kind));
    }

    /// A weapon in the bag, spawned as the save loads one.
    pub fn give_weapon(&mut self, item_id: ItemId, level: u32, refinement: u32) -> Guid {
        let weapon = Weapon {
            item_id,
            level,
            exp: 0,
            promote_level: 0,
            refinement,
        };
        self.spawn_equipment(weapon)
    }

    pub fn give_relic(&mut self, item_id: ItemId, level: u32) -> Guid {
        let relic = Reliquary {
            item_id,
            level,
            exp: 0,
            main_prop: 0,
            append_props: Vec::new(),
        };
        self.spawn_equipment(relic)
    }

    /// `give_relic` with the summary a loaded one carries, which `wear` checks for.
    pub fn grant_relic(&mut self, item_id: ItemId) -> Guid {
        let guid = self.give_relic(item_id, 1);
        let entity = self.world.resource::<GuidIndex>().get(guid).unwrap();
        let summary = EquipSummary {
            item_id,
            level: 1,
            promote_level: 0,
            refinement: 0,
            affixes: Vec::new(),
        };

        self.world.entity_mut(entity).insert(summary);

        guid
    }

    pub fn wear(&mut self, avatar_id: AvatarId, item: Guid) {
        let avatar = self.avatar_guid(avatar_id);
        self.run(|world, player| {
            let plan = equip::check_wear(world, player, avatar, item).unwrap();
            equip::wear(world, plan);
        });
    }

    pub fn take_off(&mut self, avatar_id: AvatarId, slot: EquipSlot) {
        let avatar = self.avatar_guid(avatar_id);
        self.run(|world, player| {
            let plan = equip::check_takeoff(world, player, avatar, slot.code()).unwrap();
            equip::takeoff(world, plan);
        });
    }

    pub fn avatar(&self, avatar_id: AvatarId) -> Entity {
        by_id(&self.world, self.player, avatar_id).unwrap()
    }

    fn avatar_guid(&self, avatar_id: AvatarId) -> Guid {
        let avatar = self.avatar(avatar_id);
        self.world.get::<ObjectGuid>(avatar).unwrap().0
    }

    pub fn give_gun(&mut self, item_id: ItemId, accessories: u32) {
        let accessories = (0..accessories).collect();
        self.spawn_equipment(TpsWeapon { item_id, accessories, ..TpsWeapon::default() });
    }

    /// One more accessory on a gun in the bag, whichever id.
    pub fn unlock_gun_accessory(&mut self, item_id: ItemId) {
        let mut guns = self.world.query::<&mut TpsWeapon>();
        let gun = guns
            .iter_mut(&mut self.world)
            .find(|gun| gun.item_id == item_id);
        gun.expect("a gun").accessories.push(u32::MAX);
        self.emit(PlayerEventKind::GunAccessoryUnlocked);
    }

    fn spawn_equipment(&mut self, equipment: impl Component) -> Guid {
        let guid = next_guid(&mut self.world, self.player).unwrap();
        let entity = spawn_object(&mut self.world, self.player, guid).unwrap();
        self.world.entity_mut(entity).insert(equipment);

        guid
    }

    pub fn finish_quest(&mut self, quest: QuestId) {
        self.world
            .get_resource_or_init::<FinishedQuests>()
            .0
            .insert(quest.0);
    }

    pub fn unfinish_quest(&mut self, quest: QuestId) {
        self.world
            .get_resource_or_init::<FinishedQuests>()
            .0
            .remove(&quest.0);
    }

    pub fn take_progressed(&mut self) -> Vec<WatcherProgressed> {
        std::mem::take(&mut self.world.get_resource_or_init::<ProgressLog>().0)
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    /// Everything sent since the last call.
    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    pub fn only_sent<M: TryFrom<Packet>>(&mut self) -> M {
        let sent = self.sent();
        assert_eq!(
            sent.len(),
            1,
            "{:?}",
            sent.iter().map(Packet::kind).collect::<Vec<_>>()
        );

        decode(sent[0].clone())
    }
}

/// Every packet of `M`'s kind, in send order.
pub(crate) fn of<M: TryFrom<Packet>>(sent: &[Packet]) -> Vec<M> {
    sent.iter()
        .filter_map(|packet| M::try_from(packet.clone()).ok())
        .collect()
}

fn decode<M: TryFrom<Packet>>(packet: Packet) -> M {
    let kind = packet.kind();
    M::try_from(packet).unwrap_or_else(|_| panic!("a {kind:?} of another type"))
}
