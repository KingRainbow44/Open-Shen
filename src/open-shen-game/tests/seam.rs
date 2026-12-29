//! The seam's equip, item use and gadget interact handlers on the 7.2 pack, asserting world state.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::{Equipment, EquippedBy};
use open_shen_lua::{BlockGroupEntry, BossChestConfig, GadgetScript, GroupScript, InitConfig};
use open_shen_player_core::avatar::trial::{self, GrantMode, TrialGrant, TrialId};
use open_shen_player_core::avatar::{
    AddNotify, ChooseAvatar, ObtainOutcome, by_guid_with_trials, obtain, shooter,
};
use open_shen_player_core::dungeon_records::dungeon_boss_chest_full;
use open_shen_player_core::item::{
    ActionReason, BagLimits, EquipInit, ItemStacks, count, grant, grant_equipment,
};
use open_shen_proto::Command;
use open_shen_proto::game::{
    ActionReasonType, BossChestInfo, GadgetBornType, GadgetInteractReq, GadgetInteractRsp,
    InterOpType, InteractType, Retcode, SceneEntityAppearNotify, UseItemReq, UseItemRsp,
    VisionType, WearEquipReq, WearEquipRsp, WearReliquaryPlanReq, WearReliquaryPlanRsp,
    WeeklyBossResinDiscountInfo, scene_entity_info, scene_gadget_info,
};
use open_shen_resources::{
    Area, CountRange, DropEntry, DropRow, DropTables, PackDir, ResourcePack, ResourcesConfig, Table,
};
use open_shen_types::{
    AvatarId, BlockId, ClientSeq, ConfigId, DropId, DungeonId, EntityCategory, EntityId, GadgetId,
    GroupId, Guid, ItemCount, ItemId, MainQuestId, QuestId, SceneId, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{FightProps, set_hp_ratio};
use open_shen_world_dungeon::{DungeonDef, DungeonScene};
#[cfg(feature = "feature-tower")]
use open_shen_world_dungeon::{TowerLevelPlan, TowerRun};
use open_shen_world_gadget::chest::blossom::BlossomChest;
use open_shen_world_gadget::chest::boss::BossChest;
use open_shen_world_gadget::{
    Gadget, GadgetSpawn, GadgetState, GadgetType, Interactable, gadget_state, spawn_gadget,
};
use open_shen_world_group::group::{
    FromGroup, Group, GroupKey, GroupLife, GroupOrigin, Handling, MemberKind,
};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable, activate_view};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

const OWNER: Uid = Uid(1);
const BIG_WORLD: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
const STAND: Vec3 = Vec3::new(2747.6, 194.6, -1719.0);
const NEAR: Vec3 = Vec3::new(2748.6, 194.6, -1719.0);

/// Both wield one-handed swords, so either can wear the other's.
const KAEYA: AvatarId = AvatarId(10000015);
const BENNETT: AvatarId = AvatarId(10000032);
const AETHER: AvatarId = AvatarId(10000005);
/// Teyvat Fried Egg: revives a fallen avatar, so a living one refuses it.
const FRIED_EGG: ItemId = ItemId(108300);
/// Used on gain: 3 energy for a Cryo avatar, 1 for another, before the team ratios.
const CRYO_PARTICLE: ItemId = ItemId(2022);
/// Five-star pieces of one set, with three sub stats each.
const GLADIATOR_FLOWER: ItemId = ItemId(75543);
const GLADIATOR_PLUME: ItemId = ItemId(75523);
/// `SceneObj_Chest_Default_Lv1`, typed `Chest`.
const COMMON_CHEST: GadgetId = GadgetId(70211101);
/// `GadgetInteractExcelConfigData` row 1: costs one of item 100001.
const COSTED_INTERACT: u32 = 1;
const COST_ITEM: ItemId = ItemId(100001);
/// `SceneObj_Gear_Gate_Temple01`, a Mondstadt Shrine of Depths, where row 2 costs its key.
const SHRINE: GadgetId = GadgetId(70360041);
const SHRINE_INTERACT: u32 = 2;
const SHRINE_KEY: ItemId = ItemId(107006);
/// A material no other line of these tests holds.
const ORE: ItemId = ItemId(104011);

/// Fixture drop rows: drop tables are server-only data the pack seeds, not client data.
const ORE_DROP: DropId = DropId(9_000_000);
/// Its only line names neither an item nor a drop row, so its roll fails after the cost check.
const BROKEN_DROP: DropId = DropId(9_000_001);
const NOTHING: u32 = 9_999_999;

const CHILDE_DOMAIN: SceneId = SceneId(20034);
/// Of serial 1003, one take a week, and a trial entry's, so its chest takes the weekly discount.
const CHILDE_DUNGEON: DungeonId = DungeonId(103);
const CHILDE_GROUP: GroupId = GroupId(220034001);
/// Qualified for a boss chest but never logged in, so the owner's claim leaves it standing.
const ABSENT: Uid = Uid(2);
const ORIGINAL_RESIN: ItemId = ItemId(106);
/// A Spiral Abyss chamber's dungeon and its level scene.
#[cfg(feature = "feature-tower")]
const ABYSS_DUNGEON: DungeonId = DungeonId(3100);
#[cfg(feature = "feature-tower")]
const ABYSS_LEVEL: SceneId = SceneId(33740);

fn pack_dir() -> Option<PackDir> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };
    Some(PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap())
}

fn vision_table() -> VisionTable {
    let spec = |grid_width_m, range_m| VisionSpec { grid_width_m, range_m };
    VisionTable::from_rows(&[
        (VisionLevel::Normal, spec(100, 250)),
        (VisionLevel::LittleRemote, spec(250, 500)),
        (VisionLevel::Remote, spec(500, 1000)),
        (VisionLevel::Super, spec(1000, 4000)),
        (VisionLevel::Nearby, spec(20, 40)),
        (VisionLevel::SuperNearby, spec(10, 20)),
    ])
    .unwrap()
}

fn fixture_drops() -> DropTables {
    let fixed = |id, item| DropRow {
        id,
        random_type: 1,
        entries: vec![DropEntry {
            id: item,
            count: CountRange::Fixed(1),
            weight: 10_000,
        }],
        ..DropRow::default()
    };
    let rows = vec![fixed(ORE_DROP, ORE.0), fixed(BROKEN_DROP, NOTHING)];

    DropTables {
        drops: Table::from_rows("drops", rows).unwrap(),
        ..DropTables::default()
    }
}

/// The owner in a scene with Kaeya on the field and Bennett in reserve.
struct Field {
    world: World,
    registry: Arc<Registry>,
    react: Schedule,
    kaeya: Entity,
    bennett: Entity,
}

impl Field {
    fn new(pack: &PackDir) -> Self {
        Self::in_scene(pack, BIG_WORLD, SceneKind::BigWorld)
    }

    /// Childe's domain run, its instance answering world-dungeon's own dungeon id hook.
    fn in_childes_domain(pack: &PackDir) -> Self {
        let mut field = Self::in_scene(pack, CHILDE_DOMAIN, SceneKind::Dungeon);
        let data = field.world.resource::<GameData>();
        let def = DungeonDef::resolve(data, CHILDE_DUNGEON).unwrap();
        let scene = field.scene();
        field
            .world
            .entity_mut(scene)
            .insert(DungeonScene::new(def, OWNER, None));

        field
    }

    /// A Spiral Abyss chamber with its run started, as `TowerEnterLevelReq` leaves it.
    #[cfg(feature = "feature-tower")]
    fn in_abyss_level(pack: &PackDir) -> Self {
        let mut field = Self::in_scene(pack, ABYSS_LEVEL, SceneKind::Dungeon);
        let data = field.world.resource::<GameData>();
        let def = DungeonDef::resolve(data, ABYSS_DUNGEON).unwrap();
        let plan = TowerLevelPlan {
            attempt: 1,
            dungeon_id: ABYSS_DUNGEON,
            floor_id: 1001,
            level_index: 1,
            entry_point: None,
            buffs: Vec::new(),
            stars: Vec::new(),
            monster_level: 0,
            teams: Vec::new(),
            monthly_level_config_id: 0,
            floor_level_config_id: 0,
        };

        let scene = field.scene();
        field.world.entity_mut(scene).insert((
            DungeonScene::new(def, OWNER, None),
            TowerRun::new(OWNER, plan),
        ));

        field
    }

    fn in_scene(pack: &PackDir, scene_id: SceneId, kind: SceneKind) -> Self {
        let areas = [
            Area::Ability,
            Area::Avatar,
            Area::Item,
            Area::Weapon,
            Area::Scene,
            Area::Gadget,
            Area::Monster,
            Area::Dungeon,
        ];
        let mut data = ResourcePack::load_from(pack, &areas).unwrap();
        data.set_drops(fixture_drops());

        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_combat::PLUGIN);
        registrar.add(open_shen_world_gadget::PLUGIN);
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_game::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(data),
            now: START,
        };

        let layout = SceneLayout {
            begin: Vec2::new(-8704.0, -6656.0),
            size: Vec2::new(16384.0, 16384.0),
            born_pos: STAND,
            born_rot: Vec3::ZERO,
            die_y: -1100.0,
        };

        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(vision_table());
            world.insert_resource(SceneLayouts(Arc::new([(scene_id, layout)].into())));
        });

        let mut world = parts.world;
        let player = registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let scene = get_or_spawn_scene_of_kind(&mut world, scene_id, kind).unwrap();
        let root = *world.get::<SceneRoot>(scene).unwrap();
        world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });

        let kaeya = obtained(&mut world, player, KAEYA);
        let bennett = obtained(&mut world, player, BENNETT);
        stand_on_field(&mut world, player, scene, kaeya);
        let mut field = Self {
            world,
            registry,
            react: parts.react,
            kaeya,
            bennett,
        };

        field.settle();

        field
    }

    /// Runs the registered request handler as the owner sent it, settles, decodes the response.
    fn request<Q: Command, P: Command>(&mut self, req: Q) -> P {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: self.player(),
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let registry = self.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let packet = handler(&mut self.world, &ctx, req.into());
        self.settle();

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    fn grant(&mut self, item: ItemId, count: u32) {
        let player = self.player();
        let reason = ActionReason::new(ActionReasonType::GM);
        let line = ItemCount { item, count };
        grant(&mut self.world, player, &[line], reason);
        self.settle();
    }

    fn grant_relic(&mut self, item: ItemId) -> Entity {
        let player = self.player();
        let init = EquipInit::NEW_RELIQUARY;
        let report = grant_equipment(&mut self.world, player, item, init);
        let guid = report.obtained[0].guid.unwrap();
        self.settle();

        self.world.resource::<GuidIndex>().get(guid).unwrap()
    }

    fn held(&self, item: ItemId) -> u32 {
        count(&self.world, self.player(), item)
    }

    fn stack_guid(&self, item: ItemId) -> Guid {
        let stacks = self.world.get::<ItemStacks>(self.player()).unwrap();
        stacks.stack(item).unwrap().guid
    }

    fn guid(&self, entity: Entity) -> Guid {
        self.world.get::<ObjectGuid>(entity).unwrap().0
    }

    fn weapon(&self, avatar: Entity) -> Entity {
        self.world.get::<Equipment>(avatar).unwrap().weapon.unwrap()
    }

    fn wearer(&self, weapon: Entity) -> Entity {
        self.world.get::<EquippedBy>(weapon).unwrap().0
    }

    fn cur_hp(&self, avatar: Entity) -> f32 {
        self.world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    fn energy(&self, avatar: Entity) -> f32 {
        let props = self.world.get::<FightProps>(avatar).unwrap();
        props.energy().unwrap().1
    }

    /// A common chest a step from Kaeya, whose interaction costs one `COST_ITEM`.
    fn spawn_chest(&mut self, drop: DropId) -> Entity {
        self.spawn(None, chest_script(NEAR, drop))
    }

    /// Childe's chest a step from Kaeya, his death past and an absent second player qualified.
    fn spawn_boss_chest(&mut self) -> Entity {
        let boss_chest = BossChestConfig {
            monster_config_id: ConfigId(1009),
            resin: 60,
            life_time_s: 1800,
            take_num: 1,
        };

        let script = GadgetScript {
            boss_chest: Some(boss_chest),
            interact_id: None,
            ..chest_script(NEAR, ORE_DROP)
        };

        let scene = self.scene();
        let group = boss_group(&mut self.world, scene, &script);
        let from = FromGroup {
            group,
            group_id: CHILDE_GROUP,
            config_id: script.config_id,
            kind: MemberKind::Gadget,
        };

        let qualify = BTreeSet::from([OWNER, ABSENT]);
        let chest = BossChest {
            remain: qualify.clone(),
            qualify,
            dead_time: u32::MAX,
            dead_level: 1,
        };

        let entity = self.world.spawn((from, chest)).id();

        self.spawn(Some(entity), script)
    }

    fn spawn_shrine(&mut self) -> Entity {
        let script = GadgetScript {
            gadget_id: SHRINE,
            chest_drop_id: None,
            interact_id: Some(SHRINE_INTERACT),
            ..chest_script(NEAR, ORE_DROP)
        };
        self.spawn(None, script)
    }

    fn spawn(&mut self, entity: Option<Entity>, script: GadgetScript) -> Entity {
        let scene = self.scene();
        let pos = script.pos;
        let spawn = GadgetSpawn {
            entity,
            scene,
            gadget_id: script.gadget_id,
            pos,
            rot: Vec3::ZERO,
            born: GadgetBornType::IN_AIR,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: Some(&script),
            level: 1,
        };

        let gadget = spawn_gadget(&mut self.world, spawn).unwrap();
        self.settle();

        gadget
    }

    fn open(&mut self, gadget: Entity) -> GadgetInteractRsp {
        self.interact(gadget, InterOpType::FINISH)
    }

    fn interact(&mut self, gadget: Entity, op_type: InterOpType) -> GadgetInteractRsp {
        let entity_id = self.world.get::<InScene>(gadget).unwrap().id;
        let gadget_id = self.world.get::<Gadget>(gadget).unwrap().gadget_id;

        self.request(GadgetInteractReq {
            gadget_entity_id: entity_id.raw(),
            gadget_id: gadget_id.0,
            op_type,
            ..GadgetInteractReq::default()
        })
    }

    fn player(&self) -> Entity {
        self.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    fn scene(&self) -> Entity {
        self.world
            .get::<ScenePresence>(self.player())
            .unwrap()
            .scene
    }

    fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}

fn obtained(world: &mut World, player: Entity, avatar_id: AvatarId) -> Entity {
    let ObtainOutcome::Created { guid } = obtain(
        world,
        player,
        avatar_id,
        ActionReasonType::GM,
        AddNotify::Skip,
    ) else {
        panic!("avatar {} was not obtained", avatar_id.0);
    };
    world.resource::<GuidIndex>().get(guid).unwrap()
}

/// In the scene as the current avatar, so the on-scene and reach checks pass.
fn stand_on_field(world: &mut World, player: Entity, scene: Entity, avatar: Entity) {
    let spec = SpawnSpec {
        scene,
        category: EntityCategory::Avatar,
        transform: Transform { pos: STAND, ..Transform::default() },
        visibility: Visibility::Always,
        authority: AuthorityRule::Owner(OWNER),
        id: SpawnId::Allocate,
    };

    let meet = VisionContext { kind: VisionType::MEET, param: 0 };
    spawn_entities(world, vec![(Some(avatar), spec)], meet).unwrap();
    let field = OnField { slot: 0, weapon_id: EntityId::from_raw(0) };
    world.entity_mut(avatar).insert((field, CurrentAvatar));
    activate_view(world, player, None);
}

/// A group of Childe's domain holding only `chest`, as world-group would load it.
fn boss_group(world: &mut World, scene: Entity, chest: &GadgetScript) -> Entity {
    let script = GroupScript {
        id: CHILDE_GROUP,
        monsters: Vec::new(),
        npcs: Vec::new(),
        gadgets: vec![chest.clone()],
        regions: Vec::new(),
        points: Vec::new(),
        triggers: Vec::new(),
        variables: Vec::new(),
        suites: Vec::new(),
        suite_disk: BTreeMap::new(),
        init_config: InitConfig::default(),
        garbage_gadgets: Vec::new(),
        monster_pools: Vec::new(),
        pos_follow: BTreeMap::new(),
    };
    let entry = BlockGroupEntry {
        id: CHILDE_GROUP,
        pos: Vec3::ZERO,
        area: None,
        refresh_id: None,
        dynamic_load: false,
        replaceable: None,
        business_type: None,
        vision_type: None,
        load_strategy: None,
        life_cycle: Vec::new(),
        weathers: Vec::new(),
        activity_id: None,
        force_unload_nodelay: false,
        unload_when_disconnect: false,
        is_ignore_world_level_revise: false,
        is_load_by_vision_type: false,
        register_events: Vec::new(),
        chain_condition: None,
        force_clean_sub_entity: false,
        group_tags: Vec::new(),
    };
    let group = Group {
        key: GroupKey { scene, group: CHILDE_GROUP },
        scene_id: CHILDE_DOMAIN,
        scene_kind: SceneKind::Dungeon,
        block: BlockId(0),
        script: Arc::new(script),
        entry,
        life: GroupLife::Active,
        handling: Handling::Running,
        origin: GroupOrigin::Dynamic,
    };

    world.spawn(group).id()
}

/// The boss chest content of the first appear in the outbox.
fn appeared_boss_chest(world: &mut World) -> Option<BossChestInfo> {
    for outbound in world.resource_mut::<Outbox>().take() {
        let Ok(notify) = SceneEntityAppearNotify::try_from(outbound.packet) else {
            continue;
        };

        for info in notify.entity_list {
            if let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity
                && let Some(scene_gadget_info::Content::BossChest(chest)) = gadget.content
            {
                return Some(chest);
            }
        }
    }

    None
}

fn chest_script(pos: Vec3, drop: DropId) -> GadgetScript {
    GadgetScript {
        config_id: ConfigId(1),
        gadget_id: COMMON_CHEST,
        pos,
        rot: Vec3::ZERO,
        level: 1,
        state: None,
        area_id: None,
        room: 0,
        drop_tag: None,
        drop_id: None,
        chest_drop_id: Some(drop.0),
        drop_count: None,
        boss_chest: None,
        is_blossom_chest: false,
        route_id: None,
        start_route: true,
        flow_platform: None,
        point_type: None,
        interact_id: Some(COSTED_INTERACT),
        owner: None,
        explore: None,
        is_oneoff: false,
        persistent: false,
        showcutscene: false,
        autopick: false,
        is_use_point_array: false,
        mark_flag: None,
        draft_id: None,
        offering_id: 0,
        vision_level: None,
        is_enable_interact: true,
        talk_state: 0,
        worktop_config: None,
        arguments: Vec::new(),
        is_guest_can_operate: false,
        fishing_id: None,
        fishing_areas: Vec::new(),
        guest_ban_drop: 0,
        crucible_config: None,
        server_global_values: BTreeMap::new(),
    }
}

#[test]
fn wearing_equipment_updates_both_avatars_when_swapping() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    let (kaeya, bennett) = (field.kaeya, field.bennett);
    let kaeya_sword = field.weapon(kaeya);
    let bennett_sword = field.weapon(bennett);

    let worn: WearEquipRsp = field.request(WearEquipReq {
        avatar_guid: field.guid(kaeya).0,
        equip_guid: field.guid(bennett_sword).0,
        ..WearEquipReq::default()
    });

    assert_eq!(worn.retcode, Retcode::SUCC.0);
    assert_eq!(field.weapon(kaeya), bennett_sword);
    assert_eq!(field.weapon(bennett), kaeya_sword);
    assert_eq!(field.wearer(bennett_sword), kaeya);
    assert_eq!(field.wearer(kaeya_sword), bennett);
}

#[test]
fn a_plan_wears_every_listed_artifact_and_keeps_the_worn_one() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    let kaeya = field.kaeya;
    let relics = [GLADIATOR_FLOWER, GLADIATOR_PLUME].map(|item| field.grant_relic(item));
    let guids = relics.map(|relic| field.guid(relic).0);
    let avatar_guid = field.guid(kaeya).0;
    let wear = |guids: &[u64]| WearReliquaryPlanReq {
        avatar_guid,
        equip_guid_list: guids.to_vec(),
        ..WearReliquaryPlanReq::default()
    };

    let first: WearReliquaryPlanRsp = field.request(wear(&guids[..1]));
    let both: WearReliquaryPlanRsp = field.request(wear(&guids));

    assert_eq!([first.retcode, both.retcode], [Retcode::SUCC.0; 2]);
    let worn = field.world.get::<Equipment>(kaeya).unwrap().relics;
    assert_eq!(worn[..2], relics.map(Some));
}

#[test]
fn a_rejected_item_use_leaves_inventory_and_hp_unchanged() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    field.grant(FRIED_EGG, 1);
    let kaeya = field.kaeya;
    let hp = field.cur_hp(kaeya);
    assert!(hp > 0.0, "Kaeya stands on the field alive");

    let used: UseItemRsp = field.request(UseItemReq {
        guid: field.stack_guid(FRIED_EGG).0,
        count: 1,
        target_guid: field.guid(kaeya).0,
        ..UseItemReq::default()
    });

    assert_eq!(used.retcode, Retcode::AVATAR_NOT_DEAD.0);
    assert_eq!(field.held(FRIED_EGG), 1);
    assert_eq!(field.cur_hp(kaeya), hp);
}

#[test]
fn a_gained_energy_particle_fills_the_team_and_is_not_stored() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    let (kaeya, bennett) = (field.kaeya, field.bennett);
    let reserve = OnField { slot: 1, weapon_id: EntityId::from_raw(0) };
    field.world.entity_mut(bennett).insert(reserve);
    let before = [field.energy(kaeya), field.energy(bennett)];

    field.grant(CRYO_PARTICLE, 1);

    let on_field = field.energy(kaeya) - before[0];
    let off_field = field.energy(bennett) - before[1];
    assert!(on_field > off_field, "{on_field} against {off_field}");
    assert!(off_field > 0.0);
    assert_eq!(field.held(CRYO_PARTICLE), 0);
}

/// An apple's flat heal.
const APPLE_HP: f32 = 300.0;
/// Main 7012 lends him before it fields the shooter.
const LENT_TRAVELER: TrialId = TrialId(10072);

#[test]
fn an_apple_heals_a_lent_character_and_the_shooter() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    let player = field.player();
    let aether = obtained(&mut field.world, player, AETHER);
    let born = ChooseAvatar(field.guid(aether));
    field.world.entity_mut(player).insert(born);
    let by_quest = TrialGrant::Quest { main: MainQuestId(7012), quest: QuestId(701213) };
    let lent = trial::grant(
        &mut field.world,
        player,
        LENT_TRAVELER,
        by_quest,
        GrantMode::Force,
    );
    let shooter = shooter::give(&mut field.world, player);
    field.settle();

    for guid in [lent.unwrap(), shooter].map(Option::unwrap) {
        let avatar = by_guid_with_trials(&field.world, player, guid).unwrap();
        assert_ne!(avatar, aether);
        set_hp_ratio(&mut field.world, avatar, 0.5);
        field.settle();
        let hurt = field.cur_hp(avatar);
        field.grant(COST_ITEM, 1);

        let used: UseItemRsp = field.request(UseItemReq {
            guid: field.stack_guid(COST_ITEM).0,
            count: 1,
            target_guid: guid.0,
            ..UseItemReq::default()
        });

        assert_eq!(used.retcode, Retcode::SUCC.0);
        assert_eq!(field.held(COST_ITEM), 0);
        assert_eq!(field.cur_hp(avatar), hurt + APPLE_HP);
    }
}

#[cfg(feature = "feature-tower")]
#[test]
fn item_use_inside_an_abyss_level_answers_in_tower_level_before_the_target_check() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::in_abyss_level(&pack);
    field.grant(FRIED_EGG, 1);
    let guid = field.stack_guid(FRIED_EGG).0;
    let target_guid = field.guid(field.kaeya).0;

    let used: UseItemRsp = field.request(UseItemReq {
        guid,
        count: 1,
        target_guid,
        ..UseItemReq::default()
    });

    assert_eq!(used.retcode, Retcode::IN_TOWER_LEVEL.0);
    assert_eq!((used.guid, used.target_guid), (guid, target_guid));
    assert_eq!(field.held(FRIED_EGG), 1);
}

#[test]
fn a_rejected_chest_interaction_charges_nothing() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    field.grant(COST_ITEM, 1);
    let chest = field.spawn_chest(BROKEN_DROP);

    let opened = field.open(chest);

    assert_eq!(opened.retcode, Retcode::FAIL.0);
    assert_eq!(field.held(COST_ITEM), 1);
    assert_eq!(
        gadget_state(&field.world, chest),
        Some(GadgetState::DEFAULT)
    );
}

#[test]
fn a_chest_with_a_full_store_is_refused_by_check_loose_before_paying() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    field.grant(COST_ITEM, 1);
    let chest = field.spawn_chest(ORE_DROP);
    let soft = field.world.resource::<BagLimits>().material_kinds.soft;
    field.world.resource_mut::<BagLimits>().material_kinds.soft = 1;

    let refused = field.open(chest);

    assert_eq!(refused.retcode, Retcode::ITEM_EXCEED_LIMIT.0);
    assert_eq!(field.held(COST_ITEM), 1);
    assert_eq!(field.held(ORE), 0);
    assert_eq!(
        gadget_state(&field.world, chest),
        Some(GadgetState::DEFAULT)
    );

    field.world.resource_mut::<BagLimits>().material_kinds.soft = soft;
    let opened = field.open(chest);
    assert_eq!(opened.retcode, Retcode::SUCC.0);
    assert_eq!(field.held(COST_ITEM), 0);
}

#[test]
fn a_statue_or_blossom_chest_out_of_reach_answers_with_no_interact_type() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    let far = STAND + Vec3::new(80.0, 0.0, 0.0);
    let statue = field.spawn_chest(ORE_DROP);
    field.world.get_mut::<Gadget>(statue).unwrap().kind = GadgetType::RewardStatue;
    field.world.get_mut::<Transform>(statue).unwrap().pos = far;
    let blossom = field.spawn_chest(ORE_DROP);
    field
        .world
        .entity_mut(blossom)
        .insert(BlossomChest::default());
    field.world.get_mut::<Transform>(blossom).unwrap().pos = far;

    let statue_rsp = field.open(statue);
    let blossom_rsp = field.open(blossom);

    assert_eq!(statue_rsp.retcode, Retcode::DISTANCE_LONG.0);
    assert_eq!(statue_rsp.interact_type, InteractType::NONE);
    assert_eq!(blossom_rsp.retcode, Retcode::DISTANCE_LONG.0);
    assert_eq!(blossom_rsp.interact_type, InteractType::NONE);
}

#[test]
fn a_shrine_checks_its_key_on_start_and_spends_it_on_finish() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::new(&pack);
    let shrine = field.spawn_shrine();

    let keyless = field.interact(shrine, InterOpType::START);
    assert_eq!(keyless.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);

    field.grant(SHRINE_KEY, 1);
    let started = field.interact(shrine, InterOpType::START);
    assert_eq!(started.retcode, Retcode::SUCC.0);
    assert_eq!(started.interact_type, InteractType::CONSUME);
    assert_eq!(field.held(SHRINE_KEY), 1);
    assert_eq!(
        gadget_state(&field.world, shrine),
        Some(GadgetState::DEFAULT)
    );

    let opened = field.open(shrine);
    assert_eq!(opened.retcode, Retcode::SUCC.0);
    assert_eq!(field.held(SHRINE_KEY), 0);
    assert_eq!(
        gadget_state(&field.world, shrine),
        Some(GadgetState::GEAR_START)
    );
}

#[test]
fn a_weekly_boss_chest_in_its_domain_appears_with_the_owners_discount() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::in_childes_domain(&pack);
    field.world.resource_mut::<Outbox>().take();

    field.spawn_boss_chest();

    let chest = appeared_boss_chest(&mut field.world).unwrap();
    let expected = WeeklyBossResinDiscountInfo {
        discount_num: 0,
        discount_num_limit: 3,
        resin_cost: 30,
        original_resin_cost: 60,
        ..WeeklyBossResinDiscountInfo::default()
    };

    assert_eq!(chest.uid_discount_map.len(), 1);
    assert_eq!(chest.uid_discount_map.get(&OWNER.0), Some(&expected));
}

#[test]
fn a_boss_chest_claim_in_its_domain_pays_the_discount_and_fills_the_domains_serial() {
    let Some(pack) = pack_dir() else { return };
    let mut field = Field::in_childes_domain(&pack);
    field.grant(ORIGINAL_RESIN, 60);
    let chest = field.spawn_boss_chest();

    let opened = field.open(chest);

    assert_eq!(opened.retcode, Retcode::SUCC.0);
    assert_eq!(opened.interact_type, InteractType::OPEN_CHEST);
    assert_eq!(field.held(ORIGINAL_RESIN), 30);
    assert_eq!(field.held(ORE), 1);
    let player = field.player();
    assert!(dungeon_boss_chest_full(
        &field.world,
        player,
        CHILDE_DUNGEON
    ));
}
