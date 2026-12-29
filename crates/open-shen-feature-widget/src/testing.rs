//! Test-only widget rows and `Harness`: one restored player over a hand-built widget pack.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::ActionReasonType;
use open_shen_proto::{Command, Packet};
use open_shen_resources::{
    AvatarTables, BuffRow, CaptureRow, CaptureTag, CaptureTagsRow, CdGroupRow, ConstValueRow,
    ConstValues, FireworksLaunchParam, FireworksLaunchRow, FireworksReformParam,
    FireworksReformRow, FireworksRow, HealMaterials, ItemTables, MaterialRow, MonsterTables,
    ResourcePack, ServerBuffType, Table, WeaponTables, WidgetActive, WidgetBusinessType,
    WidgetOccupyTag, WidgetRow, WidgetTables,
};
use open_shen_types::{
    DropId, GadgetId, ItemCount, ItemId, ItemLimitType, ItemType, MonsterId, SceneId, Uid,
    UnixMillis,
};

use crate::slot::WidgetSlots;
use crate::state::WidgetState;
use crate::use_plan::WidgetEffect;
use crate::{AnchorPointsExpired, ApplyWidgetEffect, LightStoneSlotChanged};

pub(crate) const UID: Uid = Uid(10001);
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

pub(crate) const BUILDER: ItemId = ItemId(220017);
pub(crate) const BUILDER_GADGET: GadgetId = GadgetId(70500014);
pub(crate) const BUILDER_GROUP: u32 = 7;
pub(crate) const DETECTOR: ItemId = ItemId(220001);
/// In `DETECTOR`'s hint group.
pub(crate) const DETECTOR_PAIR: ItemId = ItemId(220002);
pub(crate) const DETECTOR_HINT_GROUP: u32 = 3;
pub(crate) const CLIENT_DETECTOR: ItemId = ItemId(220003);
pub(crate) const CLIENT_DETECTOR_GROUP: u32 = 2;
/// Tags 1001 and 1003, beside a 0 slot.
pub(crate) const CAPTURE_NET: ItemId = ItemId(220043);
pub(crate) const CAPTURE_SHARED_GROUP: u32 = 23;
pub(crate) const CAPTURE_ABILITY: &str = "Net_Test";
/// An attach ability group whose quick use toggles `TOGGLE_ABILITY`.
pub(crate) const TOGGLE: ItemId = ItemId(220027);
pub(crate) const TOGGLE_ABILITY: &str = "Toggle_Test";
pub(crate) const TOGGLE_SHARED_GROUP: u32 = 24;
/// An attach ability group that leaves its cooldown to the ability trigger.
pub(crate) const BOMB: ItemId = ItemId(220029);
pub(crate) const FEATHER: ItemId = ItemId(220034);
pub(crate) const FEATHER_ABILITY: &str = "Feather_Test";
pub(crate) const FEATHER_GROUP: u32 = 26;
pub(crate) const TRIGGER: ItemId = ItemId(220061);
pub(crate) const TRIGGER_ABILITY: &str = "Trigger_Test";
pub(crate) const TRIGGER_GROUP: u32 = 27;
pub(crate) const HIT_TREE: ItemId = ItemId(220059);
pub(crate) const HIT_TREE_ABILITY: &str = "HitTree_Test";
pub(crate) const HIT_TREE_GROUP: u32 = 30;
/// Capture tags 1001 and 1002.
pub(crate) const CRAB: MonsterId = MonsterId(28030301);
pub(crate) const FINCH: MonsterId = MonsterId(28020101);
pub(crate) const FINCH_DROP: DropId = DropId(21330001);
pub(crate) const FINCH_TRIFLE: ItemId = ItemId(2800);
pub(crate) const COLLECTOR: ItemId = ItemId(220004);
pub(crate) const LIGHT_STONE: ItemId = ItemId(220006);
/// Levels 0 to 2: groups 25, 25, 27, energy caps 1, 3, 4.
///
/// Quick use from 1, the search from 2.
pub(crate) const LIGHT_STONE_CHAIN: u32 = 100003;
pub(crate) const LIGHT_STONE_ABILITY: &str = "Light_Stone_Play_TeamBuff_Widget";
pub(crate) const SEELIE: ItemId = ItemId(220014);
pub(crate) const SEELIE_ABILITY: &str = "DynamicAbility_Toys_Seelie03";
/// Takes both slots, so attaching another avatar widget clears it from quick use too.
pub(crate) const BOTH_SLOTS: ItemId = ItemId(220023);
pub(crate) const BOTH_SLOTS_ABILITY: &str = "DynamicAbility_Toys_Endora";
pub(crate) const RING: ItemId = ItemId(220021);
/// An activity widget, active only in its own scene `CRYSTAL_SCENE`.
pub(crate) const CRYSTAL: ItemId = ItemId(220049);
pub(crate) const CRYSTAL_SCENE: SceneId = SceneId(7);
pub(crate) const CRYSTAL_ABILITY: &str = "DynamicAbility_MichiaeMatsuri_Crystal";
/// `CRYSTAL` again, taking both slots.
pub(crate) const BOTH_SLOTS_CRYSTAL: ItemId = ItemId(220076);
/// An activity widget with no active row.
pub(crate) const SORUSH: ItemId = ItemId(220079);
pub(crate) const SORUSH_GADGET: GadgetId = GadgetId(45002002);
pub(crate) const SORUSH_ABILITY: &str = "DynamicAbility_Toys_Sorush_Hat";
pub(crate) const SORUSH_GROUP: u32 = 36;
pub(crate) const SCAN_CAMERA: ItemId = ItemId(220062);
pub(crate) const UNRESOLVED: ItemId = ItemId(220026);
pub(crate) const WAYPOINT: ItemId = ItemId(220005);
pub(crate) const BUFF_TOY: ItemId = ItemId(220028);
/// A team buff, as the 7.2 pack has it.
pub(crate) const BUFF: u32 = 600202;
/// Its buff has no row, so nothing says who would get it.
pub(crate) const UNKNOWN_BUFF_TOY: ItemId = ItemId(220032);
pub(crate) const ABODE: ItemId = ItemId(220040);
pub(crate) const ABODE_GADGET: GadgetId = GadgetId(70500025);
pub(crate) const ABODE_GROUP: u32 = 15;
pub(crate) const BACKGROUND: ItemId = ItemId(220050);
pub(crate) const TRAP: ItemId = ItemId(220088);
pub(crate) const TRAP_GADGET: GadgetId = GadgetId(70500055);
pub(crate) const TRAP_GROUP: u32 = 41;
pub(crate) const WEATHER_WIZARD: ItemId = ItemId(220072);
pub(crate) const WEATHER_WIZARD_ABILITY: &str = "DynamicAbility_Toys_WeatherWizard";
pub(crate) const WEATHER_CHAIN: u32 = 100005;
pub(crate) const WEATHER_SGV: &str = "SGV_Weather_Wizard_Chain_Level";
pub(crate) const BACKGROUND_ABILITY: &str = "Background_Test";
/// A material with no widget row.
pub(crate) const PLAIN: ItemId = ItemId(101001);
pub(crate) const REVIVE_FOOD: ItemId = ItemId(108004);
pub(crate) const HEAL_FOOD: ItemId = ItemId(108011);
/// Color free in 50 to 410, rotation pinned to 360.
pub(crate) const FIREWORKS: ItemId = ItemId(223001);
/// Fireworks one launch may name.
pub(crate) const LAUNCH_MAX: u32 = 2;

fn row(material: ItemId, legacy: &str, cd_group: u32, tags: &[WidgetOccupyTag]) -> WidgetRow {
    WidgetRow {
        material,
        type_name: "OBFUSCATED".to_owned(),
        legacy_type: Some(legacy.to_owned()),
        cd_group,
        tags: tags.to_vec(),
        ..WidgetRow::default()
    }
}

fn widget_tables() -> WidgetTables {
    use WidgetOccupyTag::{ActionPanel, FlyAttach};

    let builder = WidgetRow {
        is_consume_material: true,
        gadget_id: BUILDER_GADGET,
        lasting_time_s: 6,
        max_count_in_scene: 5,
        max_count_by_player: 1,
        ..row(
            BUILDER,
            "ConfigWidgetGadgetBuilder",
            BUILDER_GROUP,
            &[ActionPanel],
        )
    };

    let detector = WidgetRow {
        hint_radius: 160,
        hint_group: DETECTOR_HINT_GROUP,
        gather_point_type: 4001,
        grid_search_range: 999,
        nearby_radius: 80,
        is_consume_material: true,
        ..row(
            DETECTOR,
            "ConfigWidgetOneoffGatherPointDetector",
            1,
            &[ActionPanel],
        )
    };

    let detector_pair = WidgetRow {
        material: DETECTOR_PAIR,
        gather_point_type: 4002,
        ..detector.clone()
    };

    let collector = WidgetRow {
        max_points: 5,
        recharge_points: 1,
        ..row(COLLECTOR, "ConfigWidgetClientCollector", 9, &[ActionPanel])
    };

    let light_stone = WidgetRow {
        gadget_chain_id: LIGHT_STONE_CHAIN,
        level_cd_group_id_array: vec![25, 25, 27],
        level_energy_limit_array: vec![1, 3, 4],
        quick_use_open_level: 1,
        sky_crystal_detector_open_level: 2,
        hint_radius: 80,
        ability_group_name: LIGHT_STONE_ABILITY.to_owned(),
        is_team: true,
        ..row(LIGHT_STONE, "ConfigWidgetLightStone", 1, &[ActionPanel])
    };

    let seelie = WidgetRow {
        ability_group_name: SEELIE_ABILITY.to_owned(),
        is_team: true,
        ..row(SEELIE, "ConfigWidgetAttachAvatar", 3, &[FlyAttach])
    };

    let both = WidgetRow {
        ability_group_name: BOTH_SLOTS_ABILITY.to_owned(),
        is_team: true,
        ..row(
            BOTH_SLOTS,
            "ConfigWidgetAbilityGroupGenerator",
            3,
            &[ActionPanel, FlyAttach],
        )
    };

    let client_detector = row(
        CLIENT_DETECTOR,
        "ConfigWidgetClientDetector",
        CLIENT_DETECTOR_GROUP,
        &[ActionPanel],
    );
    let capture_net = WidgetRow {
        type_name: "ConfigWidgetToyCaptureAnimal".to_owned(),
        legacy_type: None,
        capture_tag_array: vec![1001, 0, 1003],
        ability_group_name: CAPTURE_ABILITY.to_owned(),
        ability_group_name_second: "Shoot_Test".to_owned(),
        is_consume_material: true,
        shared_cd_group: CAPTURE_SHARED_GROUP,
        ..row(CAPTURE_NET, "", 22, &[ActionPanel])
    };

    let toggle = WidgetRow {
        ability_group_name_second: TOGGLE_ABILITY.to_owned(),
        shared_cd_group: TOGGLE_SHARED_GROUP,
        ..row(
            TOGGLE,
            "ConfigWidgetUseAttachAbilityGroupToy",
            16,
            &[ActionPanel],
        )
    };

    let bomb = WidgetRow {
        ability_group_name_second: "Bomb_Test".to_owned(),
        is_update_cd_after_ability_trigger: true,
        ..row(
            BOMB,
            "ConfigWidgetUseAttachAbilityGroupToy",
            18,
            &[ActionPanel],
        )
    };

    let feather = WidgetRow {
        ability_group_name: FEATHER_ABILITY.to_owned(),
        is_team: true,
        ..row(
            FEATHER,
            "ConfigWidgetToyFeather",
            FEATHER_GROUP,
            &[ActionPanel],
        )
    };

    let trigger = WidgetRow {
        ability_group_name: TRIGGER_ABILITY.to_owned(),
        ..row(
            TRIGGER,
            "ConfigWidgetUseAttachAbilityTrigger",
            TRIGGER_GROUP,
            &[ActionPanel],
        )
    };

    let hit_tree = WidgetRow {
        ability_group_name: HIT_TREE_ABILITY.to_owned(),
        hit_radius: 8.0,
        hit_radius_tolerance: 0.5,
        hit_num_limit: 20,
        ..row(
            HIT_TREE,
            "ConfigWidgetToyHitTree",
            HIT_TREE_GROUP,
            &[ActionPanel],
        )
    };

    let ring = row(RING, "ConfigWidgetMiracleRing", 20, &[ActionPanel]);
    let scan_camera = row(SCAN_CAMERA, "ConfigWidgetScanCamera", 6, &[ActionPanel]);
    let crystal = WidgetRow {
        business_type: WidgetBusinessType::Activity,
        energy_cost: 6.0,
        meter_type: "MichiaeMatsuriCrystalEnergy".to_owned(),
        ability_group_name: CRYSTAL_ABILITY.to_owned(),
        is_team: true,
        ..row(CRYSTAL, "ConfigWidgetToyCrystal", 24, &[ActionPanel])
    };

    let both_slots_crystal = WidgetRow {
        business_type: WidgetBusinessType::Activity,
        ..row(
            BOTH_SLOTS_CRYSTAL,
            "ConfigWidgetToyCrystal",
            24,
            &[ActionPanel, FlyAttach],
        )
    };

    let sorush = WidgetRow {
        business_type: WidgetBusinessType::Activity,
        gadget_id: SORUSH_GADGET,
        ability_group_name: SORUSH_ABILITY.to_owned(),
        is_team: true,
        ..row(
            SORUSH,
            "ConfigWidgetSorush",
            SORUSH_GROUP,
            &[ActionPanel, FlyAttach],
        )
    };

    let unresolved = WidgetRow {
        legacy_type: None,
        ..row(UNRESOLVED, "", 12, &[ActionPanel])
    };

    let waypoint = WidgetRow {
        type_name: "ConfigWidgetToyAnchorPoint".to_owned(),
        legacy_type: None,
        cool_down_s: 60,
        gadget_id: GadgetId(70500004),
        invalid_scene_ids: vec![SceneId(4)],
        is_consume_material: true,
        lasting_time_s: 604_800,
        max_count_in_scene: 1,
        ..row(WAYPOINT, "", 10, &[])
    };

    let buff_toy = WidgetRow {
        buff_id: BUFF,
        ..row(BUFF_TOY, "ConfigWidgetAddBuffToy", 17, &[ActionPanel])
    };

    let unknown_buff_toy = WidgetRow {
        buff_id: 600299,
        ..row(UNKNOWN_BUFF_TOY, "ConfigWidgetAddBuffToy", 17, &[])
    };

    let abode = WidgetRow {
        type_name: "ConfigWidgetToyAdeptiAbode".to_owned(),
        legacy_type: None,
        gadget_id: ABODE_GADGET,
        ..row(ABODE, "", ABODE_GROUP, &[])
    };

    let trap = WidgetRow {
        type_name: "NBCLJEHMLFN".to_owned(),
        legacy_type: None,
        gadget_id: TRAP_GADGET,
        ..row(TRAP, "", TRAP_GROUP, &[])
    };

    let background = WidgetRow {
        ability_group_name: BACKGROUND_ABILITY.to_owned(),
        ..row(BACKGROUND, "ConfigWidgetBackground", 21, &[])
    };

    let weather_wizard = WidgetRow {
        shield_max: 3,
        ability_group_name: WEATHER_WIZARD_ABILITY.to_owned(),
        is_team: true,
        gadget_chain_id: WEATHER_CHAIN,
        level_sgv_key: WEATHER_SGV.to_owned(),
        ..row(
            WEATHER_WIZARD,
            "ConfigWidgetWeatherWizard",
            19,
            &[FlyAttach],
        )
    };

    let lunch_box = WidgetRow {
        revive_materials: vec![REVIVE_FOOD],
        heal_materials: HealMaterials {
            notice_add_hp_materials: vec![HEAL_FOOD],
            ..HealMaterials::default()
        },
        ..row(ItemId(220008), "ConfigWidgetLunchBox", 14, &[ActionPanel])
    };

    let rows = [
        builder,
        detector,
        detector_pair,
        scan_camera,
        collector,
        light_stone,
        seelie,
        both,
        ring,
        crystal,
        both_slots_crystal,
        sorush,
        unresolved,
        waypoint,
        buff_toy,
        unknown_buff_toy,
        abode,
        trap,
        background,
        weather_wizard,
        lunch_box,
        client_detector,
        capture_net,
        toggle,
        bomb,
        feather,
        trigger,
        hit_tree,
    ];
    let mut tables: WidgetTables = rows.into_iter().collect();
    let crystal_active = WidgetActive {
        scenes: [CRYSTAL_SCENE].into(),
        ..WidgetActive::default()
    };

    tables.actives.insert(CRYSTAL, crystal_active.clone());
    tables.actives.insert(BOTH_SLOTS_CRYSTAL, crystal_active);

    let group = |success_s, fail_s| CdGroupRow { success_s, fail_s, is_under_time_scale: false };
    tables.cd_groups.extend([
        (1, group(300.0, 5.0)),
        (CLIENT_DETECTOR_GROUP, group(30.0, 5.0)),
        (3, group(2.0, 0.0)),
        (6, group(1.0, 0.0)),
        (BUILDER_GROUP, group(120.0, 0.0)),
        (9, group(100.0, 0.0)),
        (10, group(60.0, 0.0)),
        (12, group(2.0, 0.0)),
        (14, group(5.0, 0.0)),
        (ABODE_GROUP, group(5.0, 0.0)),
        (17, group(90.0, 5.0)),
        (19, group(1.0, 0.0)),
        (20, group(5.0, 0.0)),
        (21, group(1.0, 0.0)),
        (22, group(5.0, 0.0)),
        (16, group(1.0, 0.0)),
        (18, group(1.0, 0.0)),
        (
            CAPTURE_SHARED_GROUP,
            CdGroupRow { is_under_time_scale: true, ..group(3.0, 0.0) },
        ),
        (TOGGLE_SHARED_GROUP, group(3.0, 0.0)),
        (FEATHER_GROUP, group(2.0, 0.0)),
        (TRIGGER_GROUP, group(2.0, 0.0)),
        (HIT_TREE_GROUP, group(5.0, 0.0)),
        (SORUSH_GROUP, group(3.0, 3.0)),
        (TRAP_GROUP, group(5.0, 0.0)),
    ]);
    tables.fireworks.insert(FIREWORKS, fireworks_row());
    tables.fireworks_launch = fireworks_launch_rows();

    tables
}

fn fireworks_row() -> FireworksRow {
    let color = FireworksReformRow {
        kind: FireworksReformParam::Color,
        is_can_reform: true,
        value_range: vec![50, 410],
        standard_value: 230,
    };
    let rotation = FireworksReformRow {
        kind: FireworksReformParam::Rotation,
        standard_value: 360,
        ..FireworksReformRow::default()
    };
    FireworksRow {
        material: FIREWORKS,
        reform_param_list: vec![color, rotation, FireworksReformRow::default()],
    }
}

fn fireworks_launch_rows() -> Vec<FireworksLaunchRow> {
    use FireworksLaunchParam::{Delay, Interval, Repeat, RoundInterval};
    let row = |launch_param_type, min, max| FireworksLaunchRow {
        launch_param_type,
        adjust_range: vec![min, max],
    };

    vec![
        row(Repeat, 1, 3),
        row(Interval, 20, 50),
        row(Delay, 5, 30),
        row(RoundInterval, 20, 80),
    ]
}

fn material(id: ItemId) -> MaterialRow {
    MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 9_999,
        ..MaterialRow::default()
    }
}

pub(crate) fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());

    let widgets = widget_tables();
    let ids = widgets.widgets.keys().copied();
    let materials = ids
        .chain([PLAIN, REVIVE_FOOD, HEAL_FOOD, FIREWORKS])
        .map(material);
    let launch_max = ConstValueRow {
        name: "CONST_VALUE_FIREWORKS_LAUNCH_PARAM".to_owned(),
        value: vec![LAUNCH_MAX.to_string()],
    };

    let buff = BuffRow {
        server_buff_id: BUFF,
        server_buff_type: ServerBuffType::Team,
        time_s: 3.0,
        ..BuffRow::default()
    };

    pack.set_item(ItemTables {
        materials: Table::from_rows("materials", materials.collect()).unwrap(),
        buffs: Table::from_rows("buffs", vec![buff]).unwrap(),
        const_values: ConstValues::from_rows("constants", vec![launch_max]).unwrap(),
        ..ItemTables::default()
    });

    pack.set_widget(widgets);
    pack.set_monster(monster_tables(capture_tag_configs()));

    pack
}

/// The 7.2 pack's tag rows: 1001 lands under `CAPTURE_REWARD`, 1002 and 1003 `CAPTURE_NONE_DROP`.
fn capture_tag_configs() -> Vec<CaptureTagsRow> {
    let config = |id, item_limit_type| CaptureTagsRow { id, item_limit_type };
    vec![
        config(1001, ItemLimitType::CAPTURE_REWARD),
        config(1002, ItemLimitType::CAPTURE_NONE_DROP),
        config(1003, ItemLimitType::CAPTURE_NONE_DROP),
    ]
}

/// `CRAB` and `FINCH`'s capture rows over `tag_configs`.
pub(crate) fn monster_tables(tag_configs: Vec<CaptureTagsRow>) -> MonsterTables {
    let tag = |capture_type| CaptureTag { capture_type, ..CaptureTag::default() };
    let crab = CaptureRow {
        monster_id: CRAB,
        tags: vec![tag(1001), tag(1002), tag(0)],
    };
    let finch = CaptureRow {
        monster_id: FINCH,
        tags: vec![
            CaptureTag { drop_id: FINCH_DROP, ..tag(1001) },
            tag(1002),
            CaptureTag { item_id: FINCH_TRIFLE, ..tag(1003) },
        ],
    };
    MonsterTables {
        captures: Table::from_rows("captures", vec![crab, finch]).unwrap(),
        capture_tag_configs: Table::from_rows("capture tags", tag_configs).unwrap(),
        ..MonsterTables::default()
    }
}

/// The executor the game seam would be: it only records what it was asked for.
#[derive(Resource, Default)]
struct Effects(Vec<WidgetEffect>);

fn record_effect(world: &mut World, intent: ApplyWidgetEffect) {
    world.resource_mut::<Effects>().0.push(intent.effect);
}

#[derive(Resource, Default)]
struct ExpiredAnchors(Vec<Uid>);

#[derive(Resource, Default)]
struct LightStoneSlots(Vec<(ItemId, bool)>);

fn record_light_stone(world: &mut World, event: &LightStoneSlotChanged) {
    let slots = &mut world.resource_mut::<LightStoneSlots>().0;
    slots.push((event.material, event.slotted));
}

fn record_expired(world: &mut World, event: &AnchorPointsExpired) {
    world.resource_mut::<ExpiredAnchors>().0.push(event.uid);
}

const SEAM: Plugin = Plugin {
    name: "test-seam",
    api: 1,
    build: |r| {
        r.init_world(|world, _| {
            world.insert_resource(Effects::default());
            world.insert_resource(ExpiredAnchors::default());
            world.insert_resource(LightStoneSlots::default());
        });

        r.on_intent(record_effect);
        r.on_event(record_expired);
        r.on_event(record_light_stone);
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, the login notifies dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        registrar.add(SEAM);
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
        harness.login();
        harness.sent();

        harness
    }

    pub fn login(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
    }

    /// The `Spawned` hooks again, as a move into another world runs them.
    pub fn spawned(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Spawned, player);
        self.settle();
    }

    /// Moves the clock on and fires every timer due by then.
    pub fn advance_secs(&mut self, secs: u64) {
        let now = self.world.resource::<WallClock>().now();
        self.set_now(UnixMillis(now.0 + secs * 1000));
        fire_due(&mut self.world, &mut |_| {});
        self.settle();
    }

    pub fn give(&mut self, material: ItemId, count: u32) {
        let line = ItemCount { item: material, count };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut self.world, self.player, &[line], reason);
        self.settle();
        self.sent();
    }

    pub fn count(&self, material: ItemId) -> u32 {
        item::count(&self.world, self.player, material)
    }

    /// Puts `material` in the quick-use slot without the slot checks.
    pub fn slot(&mut self, material: ItemId) {
        let mut entity = self.world.entity_mut(self.player);
        let mut slots = entity.entry::<WidgetSlots>().or_default().into_mut();
        slots.quick_use = Some(material);
    }

    pub fn slots(&self) -> WidgetSlots {
        self.world
            .get::<WidgetSlots>(self.player)
            .cloned()
            .unwrap_or_default()
    }

    pub fn state(&self) -> WidgetState {
        self.world
            .get::<WidgetState>(self.player)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    /// Every `ApplyWidgetEffect` executed so far, after a settle.
    pub fn effects(&mut self) -> Vec<WidgetEffect> {
        self.settle();
        std::mem::take(&mut self.world.resource_mut::<Effects>().0)
    }

    /// Every `AnchorPointsExpired` uid so far, after a settle.
    pub fn expired_anchors(&mut self) -> Vec<Uid> {
        self.settle();
        std::mem::take(&mut self.world.resource_mut::<ExpiredAnchors>().0)
    }

    /// Every `LightStoneSlotChanged` so far as material and slotted, after a settle.
    pub fn light_stone_slots(&mut self) -> Vec<(ItemId, bool)> {
        self.settle();
        std::mem::take(&mut self.world.resource_mut::<LightStoneSlots>().0)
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

    /// Runs the registered request handler, as the runtime would.
    pub fn request<Q: Command, P: Command>(&mut self, req: Q) -> P {
        let ctx = HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: Default::default(),
            sent_ms: None,
        };

        let Some(Handler::Request(handler)) = self.registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let rsp = handler(&mut self.world, &ctx, req.into());
        self.settle();

        P::try_from(rsp).unwrap_or_else(|packet| panic!("unexpected response {packet:?}"))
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
