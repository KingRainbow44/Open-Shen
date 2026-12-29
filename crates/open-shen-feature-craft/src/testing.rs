//! Test-only `Harness`: one restored player over a hand-built craft pack, three avatars.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify, AvatarDepots, ProudSkillId};
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::{WatcherConfig, WatcherId, WatcherKind};
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AvatarRow, AvatarTables, CombineRow, CombineUnlockMethod, CompoundBoostRow, CompoundRow,
    CompoundType, ConstValueRow, ConstValues, CookBonusRow, CookBonusType, CookFoodType,
    CookMethodType, CookRecipeRow, CountRange, CraftTables, DropEntry, DropRow, DropTables,
    ForgeRow, ForgeUnlockMethod, ForgeUpdateRow, ItemTables, ItemUse, ItemUseOp, MaterialRow,
    OpenStateRow, ProudSkillRow, RecipeType, ResourcePack, Table, TypeName, WatcherTables,
    WatcherTriggerType, WeaponRow, WeaponTables,
};
use open_shen_types::{AvatarId, DropId, ItemCount, ItemId, ItemType, QuestId, Uid, UnixMillis};

use crate::cook::{COOK_DROP_PARAM, Cooking, ESCOFFIER, FoodCooked, RecipeUnlocked};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

pub(crate) const RICE: ItemId = ItemId(9001);
pub(crate) const FLOUR: ItemId = ItemId(9002);
pub(crate) const FAILED_DISH: ItemId = ItemId(9011);
pub(crate) const NORMAL_DISH: ItemId = ItemId(9012);
pub(crate) const PERFECT_DISH: ItemId = ItemId(9013);
pub(crate) const SPECIALTY: ItemId = ItemId(9014);
pub(crate) const PROCESSED: ItemId = ItemId(9021);
pub(crate) const BOOST_MATERIAL: ItemId = ItemId(9022);
/// Held to boost at all, as `CONST_VALUE_COMPOUND_BOOST_ITEM_ID`.
pub(crate) const BOOST_KEY: ItemId = ItemId(9023);
pub(crate) const ORE: ItemId = ItemId(9031);
pub(crate) const ENHANCED_ORE: ItemId = ItemId(9032);
/// The one item `DISH_DROP` gives, one per roll.
pub(crate) const DROPPED_DISH: ItemId = ItemId(9015);
/// Used up to unlock `LOCKED_RECIPE`, `LOCKED_FORGE` and `LOCKED_COMBINE`.
pub(crate) const RECIPE_SCROLL: ItemId = ItemId(9041);
pub(crate) const FORGE_FORMULA: ItemId = ItemId(9042);
pub(crate) const COMBINE_FORMULA: ItemId = ItemId(9043);
const BLADE: ItemId = ItemId(11901);

pub(crate) const COOK: AvatarId = AvatarId(10000901);
/// Holds `CookCanNotCook` and a 50% `CombineMultiplyOutput`.
pub(crate) const NO_COOK: AvatarId = AvatarId(10000902);
/// Holds a certain `CookPerfectMultiOutput`, a 50% `ForgeReduceTime` and certain combine talents.
pub(crate) const DOUBLER: AvatarId = AvatarId(10000903);

/// Proud skills no avatar starts with: `CookAddBonusProb` at 0.5 for the team, 1 for its holder.
pub(crate) const ADD_BONUS_TEAM: u32 = 7;
pub(crate) const ADD_BONUS_SOLO: u32 = 8;

pub(crate) const RECIPE: u32 = 901;
pub(crate) const RECIPE_MAX_PROFICIENCY: u32 = 3;
pub(crate) const LOCKED_RECIPE: u32 = 902;
pub(crate) const SPECIALTY_RECIPE: u32 = 903;

pub(crate) const COMPOUND: u32 = 901;
pub(crate) const OTHER_COMPOUND: u32 = 902;
pub(crate) const LOCKED_COMPOUND: u32 = 903;
/// `COMPOUND_RANDOM_COOK` over `DISH_DROP`, locked so the login notify test keeps its list.
pub(crate) const RANDOM_COMPOUND: u32 = 904;
pub(crate) const COMPOUND_GROUP: u32 = 1;
pub(crate) const COMPOUND_SECS: u32 = 60;
pub(crate) const COMPOUND_QUEUE: u32 = 3;
pub(crate) const BOOST_SECS: u32 = 20;

pub(crate) const FORGE: u32 = 901;
pub(crate) const FORGE_SECS: u32 = 10;
pub(crate) const FORGE_POINT_COST: u32 = 100;
pub(crate) const FORGE_DAY_LIMIT: u32 = 1000;
/// Forged only at world levels 3 and up, as its row has no seeded unlock method.
pub(crate) const HIGH_FORGE: u32 = 902;
/// Not shown by default, so only `FORGE_FORMULA` unlocks it.
pub(crate) const LOCKED_FORGE: u32 = 903;
pub(crate) const OPEN_STATE_FORGE: OpenStateId = OpenStateId(37);
pub(crate) const OPEN_STATE_COMBINE: OpenStateId = OpenStateId(30);

pub(crate) const COMBINE: u32 = 901;
/// Paid with `ActionReasonType::CONVERT`, as its row has no seeded unlock method.
pub(crate) const CONVERT: u32 = 902;
/// A convert with a drop and no result item, as the 7.2 rows 51001 to 51005.
pub(crate) const DROP_CONVERT: u32 = 903;
pub(crate) const LOCKED_COMBINE: u32 = 904;
/// Open from step `QUEST_START`'s accept until step `QUEST_END` ends, as the 7.2 row 16003.
pub(crate) const QUEST_COMBINE: u32 = 905;
pub(crate) const QUEST_START: QuestId = QuestId(101210);
pub(crate) const QUEST_END: QuestId = QuestId(101215);

pub(crate) const DISH_DROP: DropId = DropId(9901);
const MISSING_DROP: DropId = DropId(9902);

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
    let item_use = ItemUse { use_op, use_param: vec![unlocked.to_string()] };
    MaterialRow {
        item_use: vec![item_use],
        max_use_count: 1,
        ..material(id)
    }
}

fn proud(id: u32, kind: &str, params: &[&str]) -> ProudSkillRow {
    ProudSkillRow {
        proud_skill_id: id,
        life_effect_type: kind.to_owned(),
        life_effect_params: params.iter().map(|param| (*param).to_owned()).collect(),
        ..ProudSkillRow::default()
    }
}

fn avatar_tables() -> AvatarTables {
    let avatar = |id| AvatarRow { id, initial_weapon: BLADE, ..AvatarRow::default() };
    let proud_skills = vec![
        proud(1, "PROUD_EFFECT_COOK_CAN_NOT_COOK", &["", "", "", "", ""]),
        proud(
            2,
            "PROUD_EFFECT_COOK_PERFECT_MULTI_OUTPUT",
            &["10000", "", "1"],
        ),
        proud(3, "PROUD_EFFECT_FORGE_REDUCE_TIME", &["1", "0.5"]),
        proud(
            4,
            "PROUD_EFFECT_COMBINE_MULTIPLY_OUTPUT",
            &["10000", "1", "1"],
        ),
        proud(
            5,
            "PROUD_EFFECT_COMBINE_RETURN_MATERIAL",
            &["10000", "1", "0.5"],
        ),
        proud(
            6,
            "PROUD_EFFECT_COMBINE_MULTIPLY_OUTPUT",
            &["5000", "1", "1"],
        ),
        proud(
            ADD_BONUS_TEAM,
            "PROUD_EFFECT_COOK_ADD_BONUS_PROB",
            &["0.5", "", "", "EFFECT_TARGET_TEAM"],
        ),
        proud(
            ADD_BONUS_SOLO,
            "PROUD_EFFECT_COOK_ADD_BONUS_PROB",
            &["1", "", "", "EFFECT_TARGET_SOLO"],
        ),
    ];
    let closed = |id: OpenStateId| OpenStateRow { id: id.0, ..OpenStateRow::default() };
    let open_states = vec![
        closed(crate::cook::OPEN_STATE),
        closed(OPEN_STATE_COMBINE),
        closed(OPEN_STATE_FORGE),
    ];

    AvatarTables {
        avatars: Table::from_rows(
            "avatars",
            [COOK, NO_COOK, DOUBLER, ESCOFFIER].map(avatar).into(),
        )
        .unwrap(),
        proud_skills: Table::from_rows("proud skills", proud_skills).unwrap(),
        open_states: Table::from_rows("open states", open_states).unwrap(),
        ..AvatarTables::default()
    }
}

fn item_tables() -> ItemTables {
    let materials = [
        RICE,
        FLOUR,
        FAILED_DISH,
        NORMAL_DISH,
        PERFECT_DISH,
        SPECIALTY,
        DROPPED_DISH,
        PROCESSED,
        BOOST_MATERIAL,
        BOOST_KEY,
        ORE,
        ENHANCED_ORE,
    ];
    let constant = |name: &str, value: u32| ConstValueRow {
        name: name.to_owned(),
        value: vec![value.to_string()],
    };

    let constants = vec![
        constant("CONST_VALUE_COMPOUND_QUEUE_MAX_COUNT", 999),
        constant("CONST_VALUE_COMPOUND_BOOST_ITEM_ID", BOOST_KEY.0),
        constant("CONST_VALUE_COMPOUND_BOOST_TIME_TOLERANCE", 1),
        constant("CONST_VALUE_FORGE_POINT_DAY_LIMIT", FORGE_DAY_LIMIT),
        escoffier_cook_drops(),
    ];
    let mut materials: Vec<MaterialRow> = materials.map(material).into();
    materials.extend([
        unlock_item(RECIPE_SCROLL, ItemUseOp::UnlockCookRecipe, LOCKED_RECIPE),
        unlock_item(FORGE_FORMULA, ItemUseOp::UnlockForge, LOCKED_FORGE),
        unlock_item(COMBINE_FORMULA, ItemUseOp::UnlockCombine, LOCKED_COMBINE),
    ]);

    ItemTables {
        const_values: ConstValues::from_rows("constants", constants).unwrap(),
        materials: Table::from_rows("materials", materials).unwrap(),
        ..ItemTables::default()
    }
}

/// `DISH_DROP` twice and a tree the pack lacks, so every cook gives `DROPPED_DISH`.
fn escoffier_cook_drops() -> ConstValueRow {
    let trees = [MISSING_DROP, DISH_DROP, DISH_DROP].map(|tree| tree.0.to_string());
    let mut value: Vec<String> = ["60", "30", "10"].map(str::to_owned).into();
    value.extend(trees);

    ConstValueRow { name: COOK_DROP_PARAM.to_owned(), value }
}

fn recipe(id: u32, is_default_unlocked: bool) -> CookRecipeRow {
    CookRecipeRow {
        id,
        food_type: CookFoodType::Heal,
        cook_method: CookMethodType::Fry,
        input_vec: vec![line(RICE, 2)],
        max_proficiency: RECIPE_MAX_PROFICIENCY,
        qte_quality_weight_vec: vec![0, 0, 100],
        quality_output_vec: vec![
            line(FAILED_DISH, 1),
            line(NORMAL_DISH, 1),
            line(PERFECT_DISH, 1),
        ],
        is_default_unlocked,
    }
}

fn compound(id: u32, is_default_unlocked: bool) -> CompoundRow {
    CompoundRow {
        id,
        group_id: COMPOUND_GROUP,
        cost_time_secs: COMPOUND_SECS,
        queue_size: COMPOUND_QUEUE,
        input_vec: vec![line(RICE, 1)],
        output_vec: vec![line(PROCESSED, 1)],
        is_default_unlocked,
        ..CompoundRow::default()
    }
}

fn forge(id: u32, effective_world_levels: Vec<u32>) -> ForgeRow {
    ForgeRow {
        id,
        forge_type: 1,
        forge_time_secs: FORGE_SECS,
        queue_num: 5,
        material_items: vec![line(ORE, 2)],
        scoin_cost: 5,
        result_item_id: ENHANCED_ORE,
        result_item_count: 1,
        player_level: 1,
        effective_world_levels,
        forge_point: FORGE_POINT_COST,
        is_default_show: true,
        ..ForgeRow::default()
    }
}

fn combine(combine_id: u32, recipe_type: RecipeType) -> CombineRow {
    CombineRow {
        combine_id,
        recipe_type,
        combine_type: 1,
        material_items: vec![line(RICE, 2)],
        scoin_cost: 5,
        result_item_id: FLOUR,
        result_item_count: 1,
        player_level: 1,
        is_default_show: true,
        ..CombineRow::default()
    }
}

fn craft_tables() -> CraftTables {
    let bonus = CookBonusRow {
        avatar_id: COOK,
        recipe_id: SPECIALTY_RECIPE,
        bonus_type: CookBonusType::Replace,
        param_vec: vec![SPECIALTY.0],
        complex_param_vec: vec![100, 100, 100],
    };

    let boost = CompoundBoostRow { id: BOOST_MATERIAL, boost_time_secs: BOOST_SECS };
    let updates = vec![
        ForgeUpdateRow { player_level: 1, forge_queue_num: 1 },
        ForgeUpdateRow { player_level: 5, forge_queue_num: 2 },
    ];
    let recipes = vec![
        recipe(RECIPE, true),
        recipe(LOCKED_RECIPE, false),
        recipe(SPECIALTY_RECIPE, true),
    ];
    let compounds = vec![
        compound(COMPOUND, true),
        compound(OTHER_COMPOUND, true),
        CompoundRow { group_id: 2, ..compound(LOCKED_COMPOUND, false) },
        CompoundRow {
            compound_type: CompoundType::RandomCook,
            group_id: 3,
            output_vec: Vec::new(),
            drop_id: DISH_DROP,
            ..compound(RANDOM_COMPOUND, false)
        },
    ];
    let forges = vec![
        ForgeRow {
            unlock_method: Some(ForgeUnlockMethod::None),
            ..forge(FORGE, (0..=8).collect())
        },
        forge(HIGH_FORGE, vec![3, 4]),
        ForgeRow {
            is_default_show: false,
            unlock_method: Some(ForgeUnlockMethod::Formula),
            ..forge(LOCKED_FORGE, (0..=8).collect())
        },
    ];
    let combines = vec![
        CombineRow {
            unlock_method: Some(CombineUnlockMethod::None),
            ..combine(COMBINE, RecipeType::Combine)
        },
        combine(CONVERT, RecipeType::Convert),
        CombineRow {
            result_item_id: ItemId(0),
            drop_id: DISH_DROP,
            ..combine(DROP_CONVERT, RecipeType::Convert)
        },
        CombineRow {
            is_default_show: false,
            unlock_method: Some(CombineUnlockMethod::Formula),
            ..combine(LOCKED_COMBINE, RecipeType::Combine)
        },
        CombineRow {
            is_default_show: false,
            unlock_method: Some(CombineUnlockMethod::Quest),
            unlock_param: vec!["101210".to_owned(), "101215".to_owned()],
            ..combine(QUEST_COMBINE, RecipeType::Combine)
        },
    ];

    CraftTables {
        recipes: Table::from_rows("recipes", recipes).unwrap(),
        bonuses: Table::from_rows("bonuses", vec![bonus]).unwrap(),
        compounds: Table::from_rows("compounds", compounds).unwrap(),
        compound_boosts: Table::from_rows("boosts", vec![boost]).unwrap(),
        forges: Table::from_rows("forges", forges).unwrap(),
        forge_updates: Table::from_rows("forge updates", updates).unwrap(),
        combines: Table::from_rows("combines", combines).unwrap(),
        reliquary_decomposes: Table::default(),
    }
}

fn drop_tables() -> DropTables {
    let dish = DropEntry {
        id: DROPPED_DISH.0,
        count: CountRange::Fixed(1),
        weight: 10_000,
    };
    let row = DropRow {
        id: DISH_DROP,
        random_type: 1,
        entries: vec![dish],
        ..DropRow::default()
    };

    DropTables {
        drops: Table::from_rows("drops", vec![row]).unwrap(),
        ..DropTables::default()
    }
}

fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let blade = WeaponRow { id: BLADE, ..WeaponRow::default() };
    pack.set_avatar(avatar_tables());
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![blade]).unwrap(),
        ..WeaponTables::default()
    });

    pack.set_item(item_tables());
    pack.set_craft(craft_tables());
    pack.set_watcher(WatcherTables::default());
    pack.set_drops(drop_tables());

    pack
}

/// Every `RecipeUnlocked` this test saw, in order.
#[derive(Resource, Default)]
pub(crate) struct Published(pub Vec<RecipeUnlocked>);

fn record(world: &mut World, event: &RecipeUnlocked) {
    world.get_resource_or_init::<Published>().0.push(*event);
}

/// Every `FoodCooked` this test saw, in order.
#[derive(Resource, Default)]
pub(crate) struct PotCooks(pub Vec<FoodCooked>);

fn record_pot_cook(world: &mut World, event: &FoodCooked) {
    world.get_resource_or_init::<PotCooks>().0.push(*event);
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-craft",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.on_event(record);
        registrar.on_event(record_pot_cook);
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save at level 1, cooking open, three avatars, packets dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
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
        harness.set_level(1);
        let cook = crate::cook::OPEN_STATE;
        open_state::set(&mut harness.world, harness.player, cook, 1);
        for (avatar, skill) in [(COOK, None), (NO_COOK, Some(1)), (DOUBLER, Some(2))] {
            harness.obtain(avatar, skill);
        }

        let no_cook = avatar::by_id(&harness.world, harness.player, NO_COOK).unwrap();
        add_proud_skill(&mut harness.world, no_cook, 6);
        let doubler = avatar::by_id(&harness.world, harness.player, DOUBLER).unwrap();
        for skill in [3, 4, 5] {
            add_proud_skill(&mut harness.world, doubler, skill);
        }

        harness.settle();
        harness.sent();

        harness
    }

    /// `new` with `avatar_id` on the field.
    pub fn fielding(avatar_id: AvatarId) -> Self {
        let mut harness = Self::new();
        harness.field(avatar_id);

        harness
    }

    pub fn field(&mut self, avatar_id: AvatarId) {
        let current = avatar::by_id(&self.world, self.player, avatar_id).unwrap();
        let team = ActiveTeam { avatars: vec![current], current };
        self.world.entity_mut(self.player).insert(team);
    }

    pub fn obtain(&mut self, avatar_id: AvatarId, skill: Option<u32>) {
        let reason = ActionReasonType::GM;
        avatar::obtain(
            &mut self.world,
            self.player,
            avatar_id,
            reason,
            AddNotify::Skip,
        );
        let avatar = avatar::by_id(&self.world, self.player, avatar_id).unwrap();
        if let Some(skill) = skill {
            add_proud_skill(&mut self.world, avatar, skill);
        }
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

    pub fn set_proficiency(&mut self, recipe: u32, proficiency: u32) {
        let mut entity = self.world.entity_mut(self.player);
        let mut cooking = entity.entry::<Cooking>().or_default().into_mut();
        cooking.recipes.insert(recipe, proficiency);
    }

    /// A live achievement watcher of `kind`, far from its target.
    ///
    /// `params` fill slots 0 and 1.
    pub fn watch(&mut self, id: u32, kind: WatcherTriggerType, params: [&str; 2]) -> WatcherId {
        let id = WatcherId::new(WatcherKind::Achievement, id);
        let config = WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], "", "", ""].map(Box::from),
            progress: 1000,
        };

        open_shen_player_watcher::add(&mut self.world, self.player, id, &config);
        self.settle();
        self.sent();

        id
    }

    pub fn watched(&self, id: WatcherId) -> u32 {
        let progress = open_shen_player_watcher::progress(&self.world, self.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    pub fn set_level(&mut self, level: u32) {
        let level = i64::from(level);
        set_prop(&mut self.world, self.player, PlayerProp::PlayerLevel, level);
        self.settle();
        self.sent();
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    /// Advances the wall clock and fires the timers now due.
    pub fn advance_secs(&mut self, secs: u64) {
        let now = self.world.resource::<WallClock>().now();
        self.set_now(UnixMillis(now.0 + secs * 1000));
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
}

pub(crate) fn add_proud_skill(world: &mut World, avatar: Entity, skill: u32) {
    let mut depots = world.get_mut::<AvatarDepots>(avatar).unwrap();
    let current = depots.current;
    let state = depots.depots.entry(current).or_default();
    state.inherent_proud.insert(ProudSkillId(skill));
}
