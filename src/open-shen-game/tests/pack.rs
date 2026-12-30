//! The 7.2 pack's scripts on the real group, gadget, quest and script plugins and the seam.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::convert::to_vector;
use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_game::preset::group_scripts;
use open_shen_lua::mlua::Table;
use open_shen_lua::{ScriptEvent, VmLimits};
use open_shen_player_core::avatar::{AddNotify, ObtainOutcome, by_guid, obtain, shooter};
use open_shen_player_core::basic::guid::next_guid;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{set_born_data, set_prop};
use open_shen_player_core::intent::ReviveAvatar;
use open_shen_player_core::item::{ActionReason, grant};
use open_shen_player_core::team::{TeamId, lock, replace_current, set_up_team};
use open_shen_player_quest::intent::{
    InitSuite, NotifyGroupLua, QuestLuaEvent, RefreshGroupSuite, RegisterDynamicGroup,
};
use open_shen_player_quest::state::QuestState;
use open_shen_player_quest::vars::set_global_var;
use open_shen_player_quest::{Gate, QuestTrigger, cancel_parent, force_accept, state, trigger};
use open_shen_proto::game::{
    AbilityTpsAmmunitionChange, ActionReasonType, CreateEntityInfo, CreateGadgetInfo,
    DungeonEnterPosInfo, DungeonWayPointActivateReq, DungeonWayPointActivateRsp, EnterSceneDoneReq,
    EnterSceneDoneRsp, EnterSceneReadyReq, EnterSceneReadyRsp, GadgetBornType, GadgetInteractReq,
    GadgetInteractRsp, MonsterBornType, PlayerEnterDungeonReq, PlayerEnterDungeonRsp,
    PostEnterSceneReq, PostEnterSceneRsp, QuestCreateEntityReq, QuestCreateEntityRsp,
    QuestDestroyEntityReq, QuestDestroyEntityRsp, QuestDestroyNpcReq, QuestDestroyNpcRsp,
    QuestTransmitReq, QuestTransmitRsp, Retcode, SceneEntityDrownReq, SceneEntityDrownRsp,
    SceneInitFinishReq, SceneInitFinishRsp, SceneTeamUpdateNotify, SceneWeaponInfo,
    UnlockTpsWeaponAccessoryReq, UnlockTpsWeaponAccessoryRsp, Vector, VisionType, WearTpsWeaponReq,
    WearTpsWeaponRsp, create_entity_info, create_gadget_info, scene_entity_info,
};
use open_shen_proto::{Command, Packet};
use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::{
    AbilityHash, AvatarId, ClientSeq, ConfigId, EntityCategory, EntityId, FightProp, GroupId, Guid,
    ItemCount, ItemId, LifeState, MainQuestId, MonsterId, PlayerDieType, QuestId, SceneId, Uid,
    UnixMillis, Vec2, Vec3,
};
use open_shen_world_ability::{Abilities, AmmunitionChanged};
use open_shen_world_combat::{DieInfo, FightProps, Life, set_life_state};
use open_shen_world_dungeon::enter::{QuitReason, quit};
use open_shen_world_dungeon::{
    DungeonScene, RestartReason, StoryRevive, dungeon_of, restart, revive_by_slip,
};
use open_shen_world_gadget::monster::{MonsterSpawn, spawn_monster};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{GroupMembers, GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, UnloadReason, load_group, unload_group};
use open_shen_world_group::scripts::MemberLevels;
use open_shen_world_group::scripts::vm::ScriptVm;
use open_shen_world_group::suite::SuiteState;
use open_shen_world_group::{find_group, is_piece_group, member, set_variable};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable, activate_view};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::{
    Entering, ScenePresence, TransferDest, TransferReason, begin_transfer, jump_in_place,
};
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::events::GameHourPassed;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::{CurrentAvatar, OnField, current_avatar, on_field};
use open_shen_world_scene::world::{WorldMode, set_mode};

const OWNER: Uid = Uid(1);
const BIG_WORLD: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
/// The prologue group whose `ENTER_REGION_84` is TriggerExcel 1053, 35100's finish.
const PROLOGUE: GroupId = GroupId(133003901);
const PAIMON_REGION: i64 = 84;
const MEET_PAIMON: QuestId = QuestId(35100);
/// 35503's quest actor asks for Dvalin's tear, and 35504 finishes on holding it.
const FIND_THE_TEAR: QuestId = QuestId(35503);
const INVESTIGATE: QuestId = QuestId(35504);
const DVALINS_TEAR: ItemId = ItemId(100135);
const PAIMON: u32 = 1005;
/// Lupus Boreas, a `MONSTER_BOSS` in the 7.2 excel.
const BOREAS: MonsterId = MonsterId(29020101);
const HILICHURL: MonsterId = MonsterId(21010101);
const TEAR_SPOT: Vec3 = Vec3::new(2346.192, 212.284, -1133.123);
/// Lists the tear under 35503's `quest_data` and 35504's `rewind_data`.
const FOREST_RENDEZVOUS_SHARE: &str = "Quest/Share/Q355ShareConfig.lua";
/// The Stormterror fight, where its win sends the client's transmit request for point 1.
const STORMTERROR_FIGHT: QuestId = QuestId(35722);
/// Lists 35722's transmit point 1 at scene 3's `Q35707Player`.
const STORMTERROR_SHARE: &str = "Quest/Share/Q357ShareConfig.lua";
/// Point 1 of its share config is the placed `[3_340100040:x,y,z,...]` form.
const PLACED_POINT_STEP: QuestId = QuestId(400428);
const PLACED_POINT_SHARE: &str = "Quest/Share/Q4004ShareConfig.lua";
/// Main 7012's fight along a train of about 1,500 m.
const TRAIN_SHARE: &str = "Quest/Share/Q7012ShareConfig.lua";
const TRAIN_DUNGEON: u32 = 2222;
const TRAIN_SCENE: SceneId = SceneId(51327);
/// A point of scene 3.
const TRAIN_ENTRANCE: u32 = 2117;
const TRAIN_BORN: Vec3 = Vec3::new(502.322, -785.735, 662.079);
/// Steps of the fight, and where each goes on.
const TRAIN_SPOTS: [(QuestId, Vec3); 3] = [
    (QuestId(701226), Vec3::new(568.742, -802.339, 109.253)),
    (QuestId(701236), Vec3::new(520.62, -802.448, -114.824)),
    (QuestId(701248), Vec3::new(465.959, -784.108, -408.659)),
];
/// Main 5028's fight, which goes on in another arena of its scene once `PHASE_VAR` is 1.
const PHASED_SHARE: &str = "Quest/Share/Q5028ShareConfig.lua";
const PHASED_FIGHT: QuestId = QuestId(502822);
const PHASED_DUNGEON: u32 = 158;
const PHASED_SCENE: SceneId = SceneId(20235);
/// A point of scene 3.
const PHASED_ENTRANCE: u32 = 1458;
const PHASE_VAR: u32 = 502_801;
const PHASE_SPOTS: [Vec3; 2] = [
    Vec3::new(164.413, 342.14, 650.31),
    Vec3::new(-3093.975, 1.791, 493.395),
];
/// Main 7029: 702903 enters `MIRROR_DUNGEON`, 702904 goes on inside it, 702908 enters it again.
const MIRROR_SHARE: &str = "Quest/Share/Q7029ShareConfig.lua";
const MIRROR_MAIN: MainQuestId = MainQuestId(7029);
const MIRROR_DUNGEON: u32 = 1345;
const MIRROR_SCENE: SceneId = SceneId(20374);
/// A point of scene 3.
const MIRROR_ENTRANCE: u32 = 2267;
const MIRROR_ENTRY_STEP: QuestId = QuestId(702903);
const MIRROR_ENTRY_SPOT: StoryRevive = StoryRevive {
    pos: Vec3::new(2245.838, 235.99, -785.986),
    rot: Vec3::new(0.0, 160.721, 0.0),
};
const MIRROR_NEXT_STEP: QuestId = QuestId(702904);
const MIRROR_NEXT_SPOT: StoryRevive = StoryRevive {
    pos: Vec3::new(1327.958, 297.43, -1013.872),
    rot: Vec3::new(0.0, 250.62, 0.0),
};
const MIRROR_RETURN_STEP: QuestId = QuestId(702908);
const MIRROR_RETURN_SPOT: Vec3 = Vec3::new(1534.174, 301.714, -1086.243);
/// Along its later flight.
const MIRROR_WAY_POINTS: [u32; 2] = [20374094, 20374095];
const MIRROR_FLIGHT_MIDDLE: Vec3 = Vec3::new(1042.866, 453.023, -904.728);
/// The steps with a rewind avatar inside, and where it stands.
const MIRROR_FALLS: [(QuestId, Vec3); 4] = [
    (QuestId(702905), Vec3::new(1327.958, 297.43, -1013.872)),
    (QuestId(702917), Vec3::new(1245.859, 344.582, -1104.13)),
    (QuestId(702918), Vec3::new(913.008, 411.191, -830.596)),
    (QuestId(702919), Vec3::new(1010.556, 523.451, -746.927)),
];
const SCENE_3_DUMMY_POINTS: &str = "Scene/3/scene3_dummy_points.lua";
/// 38003's quest actor asks for chest 70211021 by the statue, and its drop 1010500 holds this tear.
const STATUE_CHEST: QuestId = QuestId(38003);
const STATUE_CHEST_SHARE: &str = "Quest/Share/Q380ShareConfig.lua";
const STATUE_CHEST_SPOT: Vec3 = Vec3::new(2353.067, 283.9, -1732.409);
const STATUE_CHEST_DROP: u32 = 1010500;
const STATUE_TEAR: ItemId = ItemId(100158);
/// Main 380's chapter.
///
/// A lower player level leaves its quests unstarted.
const CHAPTER_1002_LEVEL: i64 = 10;
const Q35707_PLAYER: Vec3 = Vec3::new(2308.049, 249.981, -764.204);
/// 35404's `NOTIFY_GROUP_LUA` group: the quest start sets a `born` timer that creates 3834.
const AIRBORNE_SLIMES: GroupId = GroupId(133003439);
const USE_AMBER: QuestId = QuestId(35404);
const SLIME_TARGET: ConfigId = ConfigId(3834);
/// 36001 refreshes it to suite 1 and hilichurl 1442, and its init suite 2 is empty.
const LONE_HILICHURL: GroupId = GroupId(133003435);
/// 36003 refreshes it from init suite 2's camp to suite 1's hilichurls 623, 1443 and 1444.
const HILICHURL_CAMP: GroupId = GroupId(133003136);
/// A `dynamic_load` group of block 3003, about 420 m from where the owner stands.
const DYNAMIC_CAMP: GroupId = GroupId(133003007);
/// Groups the quest exec tests load, each in block 3003 with the prologue group.
const SLEEPING_GUARDS: GroupId = GroupId(133008048);
const ENDLESS_CAMP: GroupId = GroupId(133313079);
/// Brings back whom older servers took away.
const LEFT_BEHIND: &str = "Common/Inferred/LeftBehind.lua";
const SUITE_SCRIPTS: [&str; 5] = [
    LEFT_BEHIND,
    "Scene/3/scene3_block3008.lua",
    "Scene/3/scene3_block3313.lua",
    "Scene/3/scene3_group133008048.lua",
    "Scene/3/scene3_group133313079.lua",
];
const QUEST_GROUP_SCRIPTS: [&str; 4] = [
    "Scene/3/scene3_group133003007.lua",
    "Scene/3/scene3_group133003136.lua",
    "Scene/3/scene3_group133003435.lua",
    "Scene/3/scene3_group133003439.lua",
];

/// Exactly what the prologue group needs, as its block lists groups the cache leaves out.
const PROLOGUE_SCRIPTS: [&str; 4] = [
    "Scene/3/scene3.lua",
    "Scene/3/scene3_block3003.lua",
    "Scene/3/scene3_group133003901.lua",
    "Scene/groups_replacement.lua",
];

/// Script-side: a `Common/` module reads these from its group, `DFAGConfig` from nowhere.
const SCRIPT_TABLES: &[&str] = &[
    "ACPlay",
    "BattleCfg",
    "Battlefield",
    "CameraLookSetting",
    "DFAGConfig",
    "DIR",
    "DeathField",
    "DreamStonePlay",
    "HS_State",
    "HookLookPlay",
    "LevelInfo",
    "PlotRoom",
    "QuestCfg",
    "Rogue_Cell",
];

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

/// The owner in scene 3 with group 133003901 loaded and an avatar standing by.
struct Prologue {
    world: World,
    registry: Arc<Registry>,
    react: Schedule,
    group: Entity,
    avatar: EntityId,
}

impl Prologue {
    fn new(pack: &PackDir) -> Self {
        let areas = [
            Area::Ability,
            Area::Avatar,
            Area::Item,
            Area::Weapon,
            Area::Scene,
            Area::Quest,
            Area::Gadget,
            Area::Monster,
            Area::Npc,
            Area::Drop,
            Area::Dungeon,
        ];
        let data = ResourcePack::load_from(pack, &areas).unwrap();
        let sources = pack.read_scripts().unwrap().into_iter();
        let sources = sources.filter(|(name, _)| {
            PROLOGUE_SCRIPTS.contains(&name.as_str())
                || QUEST_GROUP_SCRIPTS.contains(&name.as_str())
                || SUITE_SCRIPTS.contains(&name.as_str())
                || [
                    FOREST_RENDEZVOUS_SHARE,
                    STORMTERROR_SHARE,
                    PLACED_POINT_SHARE,
                    STATUE_CHEST_SHARE,
                    TRAIN_SHARE,
                    PHASED_SHARE,
                    MIRROR_SHARE,
                    SCENE_3_DUMMY_POINTS,
                ]
                .contains(&name.as_str())
        });

        let config = GroupLoadConfig::default();
        let scripts = group_scripts(
            sources.collect(),
            &[BIG_WORLD],
            &MemberLevels::default(),
            &vision_table(),
            &config,
            VmLimits::default(),
        )
        .unwrap();

        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_script_world_gadget::PLUGIN);
        registrar.add(open_shen_script_player_quest::PLUGIN);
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
            born_pos: Vec3::new(2747.6, 194.6, -1719.0),
            born_rot: Vec3::ZERO,
            die_y: -1100.0,
        };

        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(vision_table());
            world.insert_resource(scripts.inputs.clone());
            world.insert_resource(scripts.scenes.clone());
            world.insert_resource(scripts.dummy_points.clone());
            world.insert_resource(scripts.quest_scripts.clone());
            world.insert_resource(config);
            let train = SceneLayout { born_pos: TRAIN_BORN, ..layout };
            let layouts = [
                (BIG_WORLD, layout),
                (TRAIN_SCENE, train),
                (PHASED_SCENE, layout),
                (MIRROR_SCENE, layout),
            ];
            world.insert_resource(SceneLayouts(Arc::new(layouts.into())));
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
        let scene = get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();
        let root = *world.get::<SceneRoot>(scene).unwrap();
        world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });

        let avatar = spawn_avatar(&mut world, player, scene);
        let group = load_group(&mut world, scene, PROLOGUE, GroupOrigin::Block).unwrap();
        let mut prologue = Self { world, registry, react: parts.react, group, avatar };
        prologue.settle();

        prologue
    }

    /// What the region pass raises when the avatar steps into `region`.
    fn enter_region(&mut self, region: i64) {
        let evt = ScriptEvent {
            param1: region,
            param2: EntityCategory::Avatar.code().into(),
            target_eid: Some(self.avatar),
            uid: Some(OWNER),
            ..ScriptEvent::default()
        };
        let event = GroupEvent::new(EventType::EnterRegion, GroupTarget::Group(self.group), evt);
        raise(&mut self.world, event);
        self.settle();
    }

    /// Past the gate, so 35101 cannot follow: main 351's `LockPoint` exec is not built here.
    fn accept(&mut self, quest: QuestId) {
        let player = self.player();
        force_accept(&mut self.world, player, quest, Gate::Skip).unwrap();
        self.settle();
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

    /// What 35503's quest actor sent in the 7.2 client.
    fn ask_for_the_tear(&mut self) -> QuestCreateEntityRsp {
        let gadget = CreateGadgetInfo {
            born_type: GadgetBornType::IN_AIR,
            ..CreateGadgetInfo::default()
        };
        let entity = CreateEntityInfo {
            level: 1,
            pos: Some(to_vector(TEAR_SPOT)),
            rot: Some(Vector { y: 78.99, ..Vector::default() }),
            scene_id: BIG_WORLD.0,
            entity: Some(create_entity_info::Entity::ItemId(DVALINS_TEAR.0)),
            entity_create_info: Some(create_entity_info::EntityCreateInfo::Gadget(gadget)),
            ..CreateEntityInfo::default()
        };

        self.request(QuestCreateEntityReq {
            entity: Some(entity),
            parent_quest_id: 355,
            quest_id: FIND_THE_TEAR.0,
            ..QuestCreateEntityReq::default()
        })
    }

    /// The eye follows the current avatar, so a pickup sees what stands near it.
    fn stand_at(&mut self, pos: Vec3) {
        let avatar = self.in_scene(self.avatar.raw()).unwrap();
        let field = OnField { slot: 0, weapon_id: EntityId::from_raw(0) };
        let mut avatar = self.world.entity_mut(avatar);
        avatar.insert((field, CurrentAvatar));
        avatar.get_mut::<Transform>().unwrap().pos = pos;
        let player = self.player();
        activate_view(&mut self.world, player, None);
        self.settle();
    }

    fn in_scene(&self, entity_id: u32) -> Option<Entity> {
        let scene = self
            .world
            .get::<ScenePresence>(self.player())
            .unwrap()
            .scene;
        entity_by_id(&self.world, scene, EntityId::from_raw(entity_id))
    }

    fn spawn_monster(&mut self, monster_id: MonsterId) -> u32 {
        let scene = self
            .world
            .get::<ScenePresence>(self.player())
            .unwrap()
            .scene;
        let spawn = MonsterSpawn {
            entity: None,
            scene,
            monster_id,
            pos: TEAR_SPOT,
            rot: Vec3::ZERO,
            level: 1,
            born: MonsterBornType::DEFAULT,
            script: None,
            affixes: &[],
            is_elite: false,
        };

        let monster = spawn_monster(&mut self.world, spawn).unwrap();
        self.settle();

        self.world.get::<InScene>(monster).unwrap().id.raw()
    }

    fn state(&self, quest: QuestId) -> QuestState {
        state(&self.world, self.player(), quest)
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

    fn group(&self, group_id: GroupId) -> Option<Entity> {
        find_group(&self.world, self.scene(), group_id)
    }

    /// Fires every timer due by then, settling after each.
    fn advance(&mut self, by: Duration) {
        let now = self.world.resource::<WallClock>().now().saturating_add(by);
        self.world.resource_mut::<WallClock>().set(now);
        advance_clocks(&mut self.world);

        let registry = self.registry.clone();
        let react = &mut self.react;
        fire_due(&mut self.world, &mut |world| {
            settle(world, registry.routes(), react, SettleLimits::default());
        });
    }

    /// What player-quest's `REFRESH_GROUP_SUITE` exec requests.
    fn refresh_group_suite(&mut self, group_id: GroupId, suite: u32) {
        let refresh = RefreshGroupSuite { uid: OWNER, scene_id: BIG_WORLD, group_id, suite };
        request(&mut self.world, refresh);
        self.settle();
    }

    fn load(&mut self, group_id: GroupId) -> Entity {
        let scene = self.scene();
        let group = load_group(&mut self.world, scene, group_id, GroupOrigin::Block).unwrap();
        self.settle();

        group
    }

    /// What a logout and the next login do to a group.
    fn reload(&mut self, group_id: GroupId) -> Entity {
        let group = self.group(group_id).unwrap();
        assert!(unload_group(
            &mut self.world,
            group,
            UnloadReason::OutOfRange
        ));
        self.settle();
        assert!(self.group(group_id).is_none());

        self.load(group_id)
    }

    /// The configs of the group's living monsters, ascending.
    fn foes(&self, group: Entity) -> Vec<u32> {
        let members = self.world.get::<GroupMembers>(group).unwrap();
        let mut foes: Vec<u32> = members
            .of_kind(MemberKind::Monster)
            .map(|(config, _)| config.0)
            .collect();
        foes.sort_unstable();

        foes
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

/// A child of the player, as avatars are, so `GetQuestState` finds its player.
fn spawn_avatar(world: &mut World, player: Entity, scene: Entity) -> EntityId {
    let object = spawn_object(world, player, Guid::new(OWNER, 1)).unwrap();
    let spec = SpawnSpec {
        scene,
        category: EntityCategory::Avatar,
        transform: Transform::default(),
        visibility: Visibility::Always,
        authority: AuthorityRule::Owner(OWNER),
        id: SpawnId::Allocate,
    };

    let meet = VisionContext { kind: VisionType::MEET, param: 0 };
    let spawned = spawn_entities(world, vec![(Some(object), spec)], meet).unwrap();

    world.get::<InScene>(spawned[0]).unwrap().id
}

/// Identifiers and single punctuation bytes, with comments and string literals dropped.
fn tokens(source: &str) -> Vec<&str> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if bytes[at..].starts_with(b"--") {
            let line_end = bytes[at..].iter().position(|byte| *byte == b'\n');
            at = long_bracket_end(bytes, at + 2)
                .or(line_end.map(|line| at + line))
                .unwrap_or(bytes.len());
        } else if let Some(end) = long_bracket_end(bytes, at) {
            at = end;
        } else if byte == b'"' || byte == b'\'' {
            at += 1;
            while at < bytes.len() && bytes[at] != byte && bytes[at] != b'\n' {
                at += if bytes[at] == b'\\' { 2 } else { 1 };
            }

            at += 1;
        } else if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = at;
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                at += 1;
            }
            tokens.push(&source[start..at]);
        } else if byte.is_ascii_digit() {
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'.') {
                at += 1;
            }
        } else {
            if byte.is_ascii_punctuation() {
                tokens.push(&source[at..at + 1]);
            }
            at += 1;
        }
    }

    tokens
}

/// The end of a `[[ ]]` or `[==[ ]==]` block opening at `at`, past its closing bracket.
fn long_bracket_end(bytes: &[u8], at: usize) -> Option<usize> {
    let rest = bytes.get(at..)?.strip_prefix(b"[")?;
    let level = rest.iter().take_while(|byte| **byte == b'=').count();
    rest[level..].strip_prefix(b"[")?;
    let close = [b"]".as_slice(), &vec![b'='; level], b"]"].concat();
    let body = at + level + 2;
    let found = bytes[body..]
        .windows(close.len())
        .position(|window| window == close);

    Some(found.map_or(bytes.len(), |offset| body + offset + close.len()))
}

fn is_name(token: &str) -> bool {
    token.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
}

/// The `a, b, c` that `tokens` opens with.
fn name_list<'a>(tokens: &[&'a str]) -> Vec<&'a str> {
    let mut names = Vec::new();
    for pair in tokens.chunks(2) {
        if !is_name(pair[0]) {
            break;
        }

        names.push(pair[0]);
        if pair.get(1) != Some(&",") {
            break;
        }
    }

    names
}

/// A plain function name and the parameters.
///
/// `A.b` and `A:b` declare nothing of `A`.
fn function_names<'a>(tokens: &[&'a str]) -> Vec<&'a str> {
    let Some(open) = tokens.iter().position(|token| *token == "(") else {
        return Vec::new();
    };

    let mut names = name_list(&tokens[open + 1..]);
    if open == 1 {
        names.push(tokens[0]);
    }

    names
}

/// Capitalised `Name.member` reads of a name the file never declares or assigns.
fn undeclared_tables<'a>(tokens: &[&'a str]) -> BTreeSet<&'a str> {
    let mut declared = BTreeSet::new();
    let mut read = BTreeSet::new();
    for (at, token) in tokens.iter().enumerate() {
        let before = at.checked_sub(1).map(|before| tokens[before]);
        let next = |offset: usize| tokens.get(at + offset).copied();
        match *token {
            "local" | "for" => declared.extend(name_list(&tokens[at + 1..])),
            "function" => declared.extend(function_names(&tokens[at + 1..])),
            name if is_name(name)
                && next(1) == Some("=")
                && next(2) != Some("=")
                && before != Some(".") =>
            {
                declared.insert(name);
            }
            name if name.starts_with(|first: char| first.is_ascii_uppercase())
                && next(1) == Some(".")
                && next(2).is_some_and(is_name)
                && !matches!(before, Some("." | ":")) =>
            {
                read.insert(name);
            }
            _ => {}
        }
    }

    read.difference(&declared).copied().collect()
}

#[test]
fn the_token_sweep_skips_comments_strings_and_declared_names() {
    let source = "local Cfg = { A = 1 } print(Cfg.A, Mine.x) -- Note.x\n\
                  --[==[ Hidden.x ]==] s = \"Str.x\" .. [[Long.x]] t.Field.y = QuestState.UNFINISHED\n\
                  function f(Param) return Param.x, 1.5 end for Key, V in pairs(t) do V.x() end\n\
                  local x\nMissing.y() for k, v in pairs(Gone.list) do end";
    let tables: Vec<_> = undeclared_tables(&tokens(source)).into_iter().collect();
    assert_eq!(tables, ["Gone", "Mine", "Missing", "QuestState"]);
}

#[test]
fn walking_up_to_paimon_finishes_35100() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    prologue.accept(MEET_PAIMON);
    assert_eq!(prologue.state(MEET_PAIMON), QuestState::Unfinished);

    prologue.enter_region(PAIMON_REGION);
    assert_eq!(prologue.state(MEET_PAIMON), QuestState::Finished);
}

#[test]
fn every_global_table_the_pack_scripts_read_is_installed() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut readers: BTreeMap<String, String> = BTreeMap::new();
    for (name, source) in pack.read_scripts().unwrap() {
        let source = String::from_utf8_lossy(&source);
        for table in undeclared_tables(&tokens(&source)) {
            readers
                .entry(table.to_owned())
                .or_insert_with(|| name.clone());
        }
    }

    assert!(
        readers.contains_key("QuestState"),
        "the sweep found no table"
    );

    let prologue = Prologue::new(&pack);
    let globals = prologue.world.resource::<ScriptVm>().0.lua().globals();
    let missing: Vec<_> = readers
        .iter()
        .filter(|(table, _)| !SCRIPT_TABLES.contains(&table.as_str()))
        .filter(|(table, _)| globals.get::<Table>(table.as_str()).is_err())
        .map(|(table, reader)| format!("{table} (read by {reader})"))
        .collect();
    assert!(missing.is_empty(), "not installed: {missing:?}");
}

#[test]
fn the_tear_35503_asks_for_spawns_and_picking_it_finishes_35504() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    prologue.accept(FIND_THE_TEAR);
    prologue.accept(INVESTIGATE);
    assert_eq!(prologue.state(INVESTIGATE), QuestState::Unfinished);
    prologue.stand_at(TEAR_SPOT);

    let created = prologue.ask_for_the_tear();
    assert_eq!(created.retcode, Retcode::SUCC.0);
    assert_eq!(created.quest_id, FIND_THE_TEAR.0);
    assert!(prologue.in_scene(created.entity_id).is_some());

    let picked: GadgetInteractRsp = prologue.request(GadgetInteractReq {
        gadget_entity_id: created.entity_id,
        ..GadgetInteractReq::default()
    });

    assert_eq!(picked.retcode, Retcode::SUCC.0);
    let player = prologue.player();
    let held = open_shen_player_core::item::count(&prologue.world, player, DVALINS_TEAR);
    assert_eq!(held, 1);
    assert_eq!(prologue.state(INVESTIGATE), QuestState::Finished);
}

#[test]
fn opening_the_chest_38003_asks_for_gives_the_tear_that_finishes_it() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let player = prologue.player();
    set_prop(
        &mut prologue.world,
        player,
        PlayerProp::PlayerLevel,
        CHAPTER_1002_LEVEL,
    );
    prologue.accept(STATUE_CHEST);
    prologue.stand_at(STATUE_CHEST_SPOT);

    let chest = create_gadget_info::Chest {
        chest_drop_id: STATUE_CHEST_DROP,
        is_show_cutscene: true,
        ..create_gadget_info::Chest::default()
    };

    let gadget = CreateGadgetInfo {
        born_type: GadgetBornType::IN_AIR,
        chest: Some(chest),
        ..CreateGadgetInfo::default()
    };

    let entity = CreateEntityInfo {
        level: 1,
        pos: Some(to_vector(STATUE_CHEST_SPOT)),
        scene_id: BIG_WORLD.0,
        entity: Some(create_entity_info::Entity::GadgetId(70211021)),
        entity_create_info: Some(create_entity_info::EntityCreateInfo::Gadget(gadget)),
        ..CreateEntityInfo::default()
    };

    let created: QuestCreateEntityRsp = prologue.request(QuestCreateEntityReq {
        entity: Some(entity),
        parent_quest_id: 380,
        quest_id: STATUE_CHEST.0,
        ..QuestCreateEntityReq::default()
    });

    assert_eq!(created.retcode, Retcode::SUCC.0);

    let opened: GadgetInteractRsp = prologue.request(GadgetInteractReq {
        gadget_entity_id: created.entity_id,
        ..GadgetInteractReq::default()
    });

    assert_eq!(opened.retcode, Retcode::SUCC.0);
    let held = open_shen_player_core::item::count(&prologue.world, player, STATUE_TEAR);
    assert_eq!(held, 1);
    assert_eq!(prologue.state(STATUE_CHEST), QuestState::Finished);
}

#[test]
fn a_destroy_request_removes_a_created_tear_once() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    prologue.accept(FIND_THE_TEAR);
    let created = prologue.ask_for_the_tear();
    let destroy = QuestDestroyEntityReq {
        scene_id: BIG_WORLD.0,
        entity_id: created.entity_id,
        quest_id: FIND_THE_TEAR.0,
        ..QuestDestroyEntityReq::default()
    };

    let destroyed: QuestDestroyEntityRsp = prologue.request(destroy.clone());
    assert_eq!(destroyed.retcode, Retcode::SUCC.0);
    assert!(prologue.in_scene(created.entity_id).is_none());
    let again: QuestDestroyEntityRsp = prologue.request(destroy);
    assert_eq!(again.retcode, Retcode::FAIL.0);
}

#[test]
fn leaving_removes_the_tear_its_creator_left_behind() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    prologue.accept(FIND_THE_TEAR);
    let created = prologue.ask_for_the_tear();
    let tear = prologue.in_scene(created.entity_id).unwrap();

    let player = prologue.player();
    let registry = prologue.registry.clone();
    registry.run_player_hooks(&mut prologue.world, PlayerPhase::Leaving, player);
    prologue.settle();
    assert!(prologue.world.get::<InScene>(tear).is_none());
}

#[test]
fn an_item_the_share_config_does_not_list_is_refused() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    prologue.accept(FIND_THE_TEAR);
    let mut req = QuestCreateEntityReq {
        parent_quest_id: 355,
        quest_id: FIND_THE_TEAR.0,
        ..QuestCreateEntityReq::default()
    };

    req.entity = Some(CreateEntityInfo {
        scene_id: BIG_WORLD.0,
        entity: Some(create_entity_info::Entity::ItemId(201)),
        ..CreateEntityInfo::default()
    });

    let refused: QuestCreateEntityRsp = prologue.request(req);
    assert_eq!(refused.retcode, Retcode::FAIL.0);
    assert_eq!(refused.entity_id, 0);
}

#[test]
fn destroying_paimon_with_no_quest_npc_created_answers_fail_and_removes_nothing() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let npcs = |world: &mut World| {
        world
            .query::<&open_shen_world_gadget::Npc>()
            .iter(world)
            .count()
    };

    let before = npcs(&mut prologue.world);

    let rsp: QuestDestroyNpcRsp = prologue.request(QuestDestroyNpcReq {
        npc_id: PAIMON,
        parent_quest_id: 351,
        ..QuestDestroyNpcReq::default()
    });

    assert_eq!(rsp.retcode, Retcode::FAIL.0);
    assert_eq!((rsp.npc_id, rsp.parent_quest_id), (PAIMON, 351));
    assert_eq!(npcs(&mut prologue.world), before);
}

#[test]
fn destroying_a_created_quest_npc_removes_only_that_parents_one() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let entity = CreateEntityInfo {
        scene_id: BIG_WORLD.0,
        entity: Some(create_entity_info::Entity::NpcId(PAIMON)),
        ..CreateEntityInfo::default()
    };

    let created: QuestCreateEntityRsp = prologue.request(QuestCreateEntityReq {
        entity: Some(entity),
        parent_quest_id: 352,
        ..QuestCreateEntityReq::default()
    });

    assert_eq!(created.retcode, Retcode::SUCC.0);
    let paimon = prologue.in_scene(created.entity_id).unwrap();
    let npc = prologue.world.get::<open_shen_world_gadget::Npc>(paimon);
    assert_eq!(npc.map(|npc| npc.parent_quest.0), Some(352));

    let other: QuestDestroyNpcRsp = prologue.request(QuestDestroyNpcReq {
        npc_id: PAIMON,
        parent_quest_id: 351,
        ..QuestDestroyNpcReq::default()
    });

    assert_eq!(other.retcode, Retcode::FAIL.0);
    assert!(prologue.in_scene(created.entity_id).is_some());

    let own: QuestDestroyNpcRsp = prologue.request(QuestDestroyNpcReq {
        npc_id: PAIMON,
        parent_quest_id: 352,
        ..QuestDestroyNpcReq::default()
    });

    assert_eq!(own.retcode, Retcode::SUCC.0);
    assert!(prologue.in_scene(created.entity_id).is_none());
}

#[test]
fn the_stormterror_win_transmits_to_35722s_point_in_mondstadt() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(STORMTERROR_FIGHT);

    let rsp: QuestTransmitRsp = prologue.request(QuestTransmitReq {
        point_id: 1,
        quest_id: STORMTERROR_FIGHT.0,
        ..QuestTransmitReq::default()
    });

    assert_eq!(rsp.retcode, Retcode::SUCC.0);
    assert_eq!((rsp.quest_id, rsp.point_id), (STORMTERROR_FIGHT.0, 1));
    let entering = prologue.world.get::<Entering>(prologue.player()).unwrap();
    assert_eq!(entering.dest.scene_id, BIG_WORLD);
    assert_eq!(entering.dest.pos, Q35707_PLAYER);
    assert_eq!(entering.dest.rot, Vec3::new(0.0, 251.073, 0.0));
    assert_eq!(entering.reason, TransferReason::ClientTransmit);
}

/// Asks at the train's entrance and tells where the player is on the way to.
fn board_the_train(prologue: &mut Prologue, is_continue: bool) -> Vec3 {
    let rsp: PlayerEnterDungeonRsp = prologue.request(PlayerEnterDungeonReq {
        point_id: TRAIN_ENTRANCE,
        dungeon_id: TRAIN_DUNGEON,
        is_continue,
        ..PlayerEnterDungeonReq::default()
    });
    assert_eq!(rsp.retcode, Retcode::SUCC.0);

    let entering = prologue.world.get::<Entering>(prologue.player()).unwrap();
    assert_eq!(entering.dest.scene_id, TRAIN_SCENE);

    entering.dest.pos
}

#[test]
fn back_to_story_boards_the_train_where_the_running_step_goes_on() {
    let Some(pack) = pack_dir() else { return };
    for (step, spot) in TRAIN_SPOTS {
        let mut prologue = Prologue::new(&pack);
        prologue.accept(step);
        assert_eq!(board_the_train(&mut prologue, true), spot, "step {step}");
    }
}

#[test]
fn a_train_entry_that_does_not_go_on_with_the_story_starts_at_the_front() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(TRAIN_SPOTS[0].0);
    assert_eq!(board_the_train(&mut prologue, false), TRAIN_BORN);
}

/// The mirror dungeon entered at `quest`'s point 1.
fn enter_the_mirror(prologue: &mut Prologue, quest: QuestId) {
    let rsp: PlayerEnterDungeonRsp = prologue.request(PlayerEnterDungeonReq {
        point_id: MIRROR_ENTRANCE,
        dungeon_id: MIRROR_DUNGEON,
        entry_scene_id: BIG_WORLD.0,
        enter_pos_info: Some(DungeonEnterPosInfo {
            quest_id: quest.0,
            point_id: 1,
            ..DungeonEnterPosInfo::default()
        }),
        ..PlayerEnterDungeonReq::default()
    });

    assert_eq!(rsp.retcode, Retcode::SUCC.0);
}

/// The spot the story set in the dungeon the player stands in.
fn story_revive(prologue: &Prologue) -> Option<StoryRevive> {
    let scene = dungeon_of(&prologue.world, prologue.player()).unwrap();
    let instance = prologue.world.get::<DungeonScene>(scene).unwrap();

    instance.story_revive
}

/// 702904's transmit, as its client asks for it.
fn transmit_on(prologue: &mut Prologue) {
    let rsp: QuestTransmitRsp = prologue.request(QuestTransmitReq {
        point_id: 1,
        quest_id: MIRROR_NEXT_STEP.0,
        ..QuestTransmitReq::default()
    });

    assert_eq!(rsp.retcode, Retcode::SUCC.0);
}

fn reach_way_point(prologue: &mut Prologue, way_point_id: u32) {
    let rsp: DungeonWayPointActivateRsp = prologue.request(DungeonWayPointActivateReq {
        way_point_id,
        ..DungeonWayPointActivateReq::default()
    });

    assert_eq!(rsp.retcode, Retcode::SUCC.0);
}

/// Where a team with HP left gets up again.
fn fall(prologue: &mut Prologue) -> Vec3 {
    let player = prologue.player();
    revive_by_slip(&mut prologue.world, player, PlayerDieType::Abyss).unwrap();
    prologue.settle();
    let entering = prologue.world.get::<Entering>(player).unwrap();
    assert_eq!(entering.dest.scene_id, MIRROR_SCENE);

    entering.dest.pos
}

/// Main 7029 run anew from `step` with the player at `pos`.
///
/// An accept changes nothing in a live main, and the flight fails 500 m off its middle.
fn go_on_at(prologue: &mut Prologue, step: QuestId, pos: Vec3) {
    let player = prologue.player();
    cancel_parent(&mut prologue.world, player, MIRROR_MAIN).unwrap();
    prologue.settle();
    walk_to(prologue, pos);
    prologue.accept(step);
    assert_eq!(prologue.state(step), QuestState::Unfinished);
}

#[test]
fn a_fall_gets_up_at_the_running_steps_rewind_avatar_with_no_transmit_taken() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(MIRROR_RETURN_STEP);
    enter_the_mirror(&mut prologue, MIRROR_RETURN_STEP);
    finish_the_load(&mut prologue);
    assert_eq!(fall(&mut prologue), MIRROR_RETURN_SPOT);
    finish_the_load(&mut prologue);

    for (step, spot) in MIRROR_FALLS {
        go_on_at(&mut prologue, step, MIRROR_FLIGHT_MIDDLE);
        assert_eq!(fall(&mut prologue), spot, "step {step}");
        finish_the_load(&mut prologue);
        let state = prologue.state(step);
        assert_eq!(state, QuestState::Unfinished, "step {step}");
    }
}

#[test]
fn on_a_second_flight_over_known_way_points_the_running_step_still_says_where_to_get_up() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(MIRROR_ENTRY_STEP);
    enter_the_mirror(&mut prologue, MIRROR_ENTRY_STEP);
    finish_the_load(&mut prologue);
    for way_point in MIRROR_WAY_POINTS {
        reach_way_point(&mut prologue, way_point);
    }

    let player = prologue.player();
    quit(&mut prologue.world, player, QuitReason::Client).unwrap();
    prologue.settle();
    finish_the_load(&mut prologue);
    go_on_at(&mut prologue, MIRROR_RETURN_STEP, MIRROR_RETURN_SPOT);
    enter_the_mirror(&mut prologue, MIRROR_RETURN_STEP);
    finish_the_load(&mut prologue);
    assert_eq!(fall(&mut prologue), MIRROR_RETURN_SPOT);
    finish_the_load(&mut prologue);

    let (step, spot) = MIRROR_FALLS[2];
    go_on_at(&mut prologue, step, MIRROR_FLIGHT_MIDDLE);
    assert_eq!(fall(&mut prologue), spot);
}

#[test]
fn back_to_story_at_a_marked_point_sets_the_revive_spot_too() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(MIRROR_ENTRY_STEP);
    let rsp: PlayerEnterDungeonRsp = prologue.request(PlayerEnterDungeonReq {
        point_id: MIRROR_ENTRANCE,
        dungeon_id: MIRROR_DUNGEON,
        is_continue: true,
        ..PlayerEnterDungeonReq::default()
    });
    assert_eq!(rsp.retcode, Retcode::SUCC.0);
    finish_the_load(&mut prologue);

    assert_eq!(story_revive(&prologue), Some(MIRROR_ENTRY_SPOT));
}

/// 702904's transmit asked for between the done and the post of the entry, which holds it.
fn transmit_held_by_the_entry(pack: &PackDir) -> Prologue {
    let mut prologue = Prologue::new(pack);
    prologue.accept(MIRROR_ENTRY_STEP);
    enter_the_mirror(&mut prologue, MIRROR_ENTRY_STEP);
    load_until_done(&mut prologue);
    transmit_on(&mut prologue);

    prologue
}

#[test]
fn a_held_transmit_dropped_before_it_runs_leaves_the_revive_spot() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = transmit_held_by_the_entry(&pack);
    let player = prologue.player();
    cancel_parent(&mut prologue.world, player, MIRROR_MAIN).unwrap();
    prologue.settle();
    post_the_entry(&mut prologue);
    prologue.advance(Duration::ZERO);

    assert!(prologue.world.get::<Entering>(player).is_none());
    assert_eq!(story_revive(&prologue), Some(MIRROR_ENTRY_SPOT));
}

#[test]
fn a_way_point_reached_while_a_transmit_is_held_does_not_outlast_it() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = transmit_held_by_the_entry(&pack);
    reach_way_point(&mut prologue, MIRROR_WAY_POINTS[0]);
    post_the_entry(&mut prologue);
    prologue.advance(Duration::ZERO);
    finish_the_load(&mut prologue);

    assert_eq!(story_revive(&prologue), Some(MIRROR_NEXT_SPOT));
}

#[test]
fn a_quests_entry_and_its_next_transmit_each_move_the_revive_spot() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(MIRROR_ENTRY_STEP);
    enter_the_mirror(&mut prologue, MIRROR_ENTRY_STEP);
    finish_the_load(&mut prologue);
    assert_eq!(story_revive(&prologue), Some(MIRROR_ENTRY_SPOT));

    transmit_on(&mut prologue);
    finish_the_load(&mut prologue);
    assert_eq!(story_revive(&prologue), Some(MIRROR_NEXT_SPOT));

    // Already inside, so it moves nobody.
    enter_the_mirror(&mut prologue, MIRROR_ENTRY_STEP);
    assert_eq!(story_revive(&prologue), Some(MIRROR_NEXT_SPOT));
}

#[test]
fn an_entry_whose_point_marks_no_revive_sets_no_story_spot() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(TRAIN_SPOTS[0].0);
    board_the_train(&mut prologue, true);
    finish_the_load(&mut prologue);
    assert_eq!(story_revive(&prologue), None);
}

#[test]
fn a_retry_in_the_second_phase_of_a_fight_starts_over_in_that_phase() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(PHASED_FIGHT);
    let rsp: PlayerEnterDungeonRsp = prologue.request(PlayerEnterDungeonReq {
        point_id: PHASED_ENTRANCE,
        dungeon_id: PHASED_DUNGEON,
        is_continue: true,
        ..PlayerEnterDungeonReq::default()
    });
    assert_eq!(rsp.retcode, Retcode::SUCC.0);
    let player = prologue.player();
    let arrives_at = |prologue: &Prologue| {
        let entering = prologue.world.get::<Entering>(player).unwrap();
        entering.dest.pos
    };
    assert_eq!(arrives_at(&prologue), PHASE_SPOTS[0]);
    finish_the_load(&mut prologue);

    set_global_var(&mut prologue.world, player, PHASE_VAR, 1);
    prologue.settle();
    restart(&mut prologue.world, player, RestartReason::DieRetry).unwrap();

    assert_eq!(arrives_at(&prologue), PHASE_SPOTS[1]);
}

#[test]
fn a_placed_transmit_point_moves_the_player_to_its_own_pose() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(PLACED_POINT_STEP);

    let rsp: QuestTransmitRsp = prologue.request(QuestTransmitReq {
        point_id: 1,
        quest_id: PLACED_POINT_STEP.0,
        ..QuestTransmitReq::default()
    });

    assert_eq!(rsp.retcode, Retcode::SUCC.0);
    let entering = prologue.world.get::<Entering>(prologue.player()).unwrap();
    assert_eq!(entering.dest.scene_id, BIG_WORLD);
    assert_eq!(entering.dest.pos, Vec3::new(3231.22, 483.676, 4261.957));
    assert_eq!(entering.dest.rot, Vec3::new(0.0, 60.481, 0.0));
}

#[test]
fn a_transmit_to_an_unlisted_point_or_a_quest_with_no_row_answers_fail() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(STORMTERROR_FIGHT);

    for (quest, point_id) in [(STORMTERROR_FIGHT, 2), (QuestId(1), 1)] {
        let rsp: QuestTransmitRsp = prologue.request(QuestTransmitReq {
            point_id,
            quest_id: quest.0,
            ..QuestTransmitReq::default()
        });
        assert_eq!(
            rsp.retcode,
            Retcode::FAIL.0,
            "quest {quest} point {point_id}"
        );
        assert_eq!((rsp.quest_id, rsp.point_id), (quest.0, point_id));
    }

    assert!(prologue.world.get::<Entering>(prologue.player()).is_none());
}

#[test]
fn a_listed_transmit_point_answers_fail_until_its_parent_runs() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    let req = QuestTransmitReq {
        point_id: 1,
        quest_id: STORMTERROR_FIGHT.0,
        ..QuestTransmitReq::default()
    };

    let early: QuestTransmitRsp = prologue.request(req.clone());
    assert_eq!(early.retcode, Retcode::FAIL.0);
    assert!(prologue.world.get::<Entering>(prologue.player()).is_none());

    prologue.accept(STORMTERROR_FIGHT);
    let running: QuestTransmitRsp = prologue.request(req);
    assert_eq!(running.retcode, Retcode::SUCC.0);
    assert!(prologue.world.get::<Entering>(prologue.player()).is_some());
}

#[test]
fn a_second_transmit_replaces_an_entry_the_client_never_answered() {
    let Some(pack) = pack_dir() else { return };
    let mut prologue = Prologue::new(&pack);
    prologue.accept(STORMTERROR_FIGHT);
    let req = QuestTransmitReq {
        point_id: 1,
        quest_id: STORMTERROR_FIGHT.0,
        ..QuestTransmitReq::default()
    };

    let token = |prologue: &Prologue| {
        let entering = prologue.world.get::<Entering>(prologue.player());
        entering.map(|entering| entering.token)
    };

    let first: QuestTransmitRsp = prologue.request(req.clone());
    let unanswered = token(&prologue);
    let again: QuestTransmitRsp = prologue.request(req);

    assert_eq!(
        (first.retcode, again.retcode),
        (Retcode::SUCC.0, Retcode::SUCC.0)
    );
    assert!(token(&prologue).is_some());
    assert_ne!(token(&prologue), unanswered);
}

#[test]
fn a_drowned_hilichurl_dies_and_a_drowned_boss_lives() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let hilichurl = prologue.spawn_monster(HILICHURL);
    let boss = prologue.spawn_monster(BOREAS);

    for entity_id in [hilichurl, boss] {
        let rsp: SceneEntityDrownRsp =
            prologue.request(SceneEntityDrownReq { entity_id, ..SceneEntityDrownReq::default() });
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    assert!(prologue.in_scene(hilichurl).is_none());
    let boss = prologue.in_scene(boss).unwrap();
    let life = prologue.world.get::<Life>(boss).unwrap();
    assert_eq!(life.state, LifeState::Alive);
}

#[test]
fn the_start_of_35404_creates_its_airborne_target_once_the_born_timer_fires() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let scene = prologue.scene();
    let group = load_group(
        &mut prologue.world,
        scene,
        AIRBORNE_SLIMES,
        GroupOrigin::Block,
    )
    .unwrap();
    prologue.settle();

    let evt = ScriptEvent {
        param1: USE_AMBER.0.into(),
        uid: Some(OWNER),
        source_name: USE_AMBER.0.to_string(),
        ..ScriptEvent::default()
    };

    let started = GroupEvent::new(EventType::QuestStart, GroupTarget::Group(group), evt);
    raise(&mut prologue.world, started);
    prologue.settle();
    let target = |world: &World| member(world, group, MemberKind::Gadget, SLIME_TARGET);
    assert!(target(&prologue.world).is_none());

    prologue.advance(Duration::from_secs(2));
    assert!(target(&prologue.world).is_some());
}

#[test]
fn notifying_the_start_of_35404_loads_its_group_and_creates_the_target() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    assert!(prologue.group(AIRBORNE_SLIMES).is_none());

    let notify = NotifyGroupLua {
        uid: OWNER,
        scene_id: BIG_WORLD,
        group_id: AIRBORNE_SLIMES,
        quest: USE_AMBER,
        event: QuestLuaEvent::Started,
    };

    request(&mut prologue.world, notify);
    prologue.settle();
    prologue.advance(Duration::from_secs(2));

    let group = prologue
        .group(AIRBORNE_SLIMES)
        .expect("the notify loads the group");
    assert!(member(&prologue.world, group, MemberKind::Gadget, SLIME_TARGET).is_some());
}

#[test]
fn refreshing_an_unloaded_group_loads_it_at_the_named_suite() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    assert!(prologue.group(LONE_HILICHURL).is_none());

    prologue.refresh_group_suite(LONE_HILICHURL, 1);

    let group = prologue
        .group(LONE_HILICHURL)
        .expect("the refresh loads the group");
    assert_eq!(prologue.world.get::<SuiteState>(group).unwrap().main, 1);
    assert!(member(&prologue.world, group, MemberKind::Monster, ConfigId(1442)).is_some());
}

#[test]
fn refreshing_the_loaded_camp_to_suite_1_spawns_its_hilichurls() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let scene = prologue.scene();
    let group = load_group(
        &mut prologue.world,
        scene,
        HILICHURL_CAMP,
        GroupOrigin::Block,
    )
    .unwrap();
    prologue.settle();
    assert_eq!(prologue.world.get::<SuiteState>(group).unwrap().main, 2);

    prologue.refresh_group_suite(HILICHURL_CAMP, 1);

    assert_eq!(prologue.world.get::<SuiteState>(group).unwrap().main, 1);
    for config in [623, 1443, 1444] {
        let hilichurl = member(
            &prologue.world,
            group,
            MemberKind::Monster,
            ConfigId(config),
        );
        assert!(hilichurl.is_some(), "hilichurl {config} missing");
    }
}

#[test]
fn the_sleeping_guards_outlive_the_suite_change_that_wakes_them() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let group = prologue.load(SLEEPING_GUARDS);
    prologue.refresh_group_suite(SLEEPING_GUARDS, 1);
    assert_eq!(prologue.foes(group), [48013, 48014, 48015]);

    // The last of the monuments is solved.
    set_variable(&mut prologue.world, group, "count", 4).unwrap();
    prologue.settle();
    assert_eq!(prologue.world.get::<SuiteState>(group).unwrap().main, 3);
    assert_eq!(prologue.foes(group), [48013, 48014, 48015]);

    // At a login each guard makes way for its copy that is awake.
    let group = prologue.reload(SLEEPING_GUARDS);
    assert_eq!(prologue.foes(group), [48002, 48003, 48014]);
    let group = prologue.reload(SLEEPING_GUARDS);
    assert_eq!(prologue.foes(group), [48002, 48003, 48014]);
}

#[test]
fn a_save_without_its_guards_gets_them_back_once() {
    let Some(pack) = pack_dir() else {
        return;
    };
    let scripts = pack.read_scripts().unwrap();
    if !scripts.iter().any(|(name, _)| name == LEFT_BEHIND) {
        eprintln!("skipped: the pack is older than {LEFT_BEHIND}");
        return;
    }

    let mut prologue = Prologue::new(&pack);
    let group = prologue.load(SLEEPING_GUARDS);
    // What the older servers made of the suite change.
    prologue.refresh_group_suite(SLEEPING_GUARDS, 3);
    assert_eq!(prologue.foes(group), [48014]);

    let group = prologue.reload(SLEEPING_GUARDS);
    assert_eq!(prologue.foes(group), [48002, 48003, 48014]);
    let group = prologue.reload(SLEEPING_GUARDS);
    assert_eq!(prologue.foes(group), [48002, 48003, 48014]);
}

#[test]
fn a_group_without_an_end_suite_swaps_its_members() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    let group = prologue.load(ENDLESS_CAMP);
    let gadget = |prologue: &Prologue, group, config| {
        member(&prologue.world, group, MemberKind::Gadget, ConfigId(config)).is_some()
    };
    assert!(gadget(&prologue, group, 79001));
    assert!(prologue.foes(group).is_empty());

    // Quest step 7322008 is over.
    set_variable(&mut prologue.world, group, "exist", 1).unwrap();
    let group = prologue.reload(ENDLESS_CAMP);

    assert_eq!(prologue.foes(group), [79004, 79005, 79011]);
    assert!(!gadget(&prologue, group, 79001) && gadget(&prologue, group, 79002));
}

/// The fire balloons of layout 7, the magnet bridge of layout 8, the light bridges of layout 9.
const LAYOUT_GROUPS: [GroupId; 5] = [
    GroupId(420_075_000),
    GroupId(420_075_001),
    GroupId(420_075_002),
    GroupId(420_085_000),
    GroupId(420_095_000),
];

#[test]
fn only_the_known_groups_stand_in_a_home_scene_for_good() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let homes: Vec<SceneId> = (2001..2300).map(SceneId).collect();
    let folders: Vec<String> = homes.iter().map(|home| format!("Scene/{home}/")).collect();
    let sources = pack.read_scripts().unwrap().into_iter();
    let sources = sources.filter(|(name, _)| folders.iter().any(|home| name.starts_with(home)));
    let scripts = group_scripts(
        sources.collect(),
        &homes,
        &MemberLevels::default(),
        &vision_table(),
        &GroupLoadConfig::default(),
        VmLimits::default(),
    )
    .unwrap();

    let groups = scripts.scenes.0.values().flat_map(|scene| &scene.entries);
    let own: BTreeSet<GroupId> = groups
        .filter(|(id, (_, entry))| !entry.dynamic_load && !is_piece_group(**id))
        .map(|(id, _)| *id)
        .collect();

    // Older packs lack some of them.
    let unknown: Vec<_> = own
        .iter()
        .filter(|id| !LAYOUT_GROUPS.contains(id))
        .collect();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert!(!scripts.scenes.0.is_empty());
}

#[test]
fn registering_a_dynamic_group_at_its_init_suite_loads_it() {
    let Some(pack) = pack_dir() else {
        return;
    };

    let mut prologue = Prologue::new(&pack);
    assert!(prologue.group(DYNAMIC_CAMP).is_none());

    let register = RegisterDynamicGroup {
        uid: OWNER,
        scene_id: BIG_WORLD,
        group_id: DYNAMIC_CAMP,
        revise_level: 0,
        suite: InitSuite::Refresh,
    };

    request(&mut prologue.world, register);
    prologue.settle();

    assert!(prologue.group(DYNAMIC_CAMP).is_some());
}

const AETHER: AvatarId = AvatarId(10000005);
/// The Ice Gun, whose gadget holds the shots and whose affix gives its carrier the rest.
const ICE_GUN: ItemId = ItemId(224001);
/// The second gun of main 7012, its magazine and the item that unlocks that.
const LAUNCHER: ItemId = ItemId(224003);
const LAUNCHER_MAGAZINE: u32 = 224510;
const LAUNCHER_MAGAZINE_ITEM: ItemId = ItemId(223122);
const ICE_GUN_SHOT: &str = "TPS_Weapon_AutoWeapon_AssaultRifle_01_Innate_Ability";
/// Three of the shooter's own abilities, the hook's among them, then every one the gun gives.
const SHOOTER_ABILITIES: [&str; 13] = [
    "Avatar_TPS_Innate_Ability",
    "Avatar_TPS_Grappling_Hook",
    "GrapplingHookSkill_Ability",
    "Avatar_TPS_IceGun_PressAim",
    "Avatar_TPS_Ammo_Manager",
    "Avatar_TPS_IceGun_PressShoot",
    "Avatar_TPS_IceGun_Switch_FireMode",
    "Avatar_TPS_Ammo_Reload",
    "Avatar_TPS_IceGun_Normal_WeaponAdd_OnFire",
    "Avatar_TPS_IceGun_Normal_WeaponAdd_OnFire_IceLaser",
    "Avatar_TPS_IceGun_SkillShot_Fire",
    "TPS_IceGun_Accessory_Manager",
    "Avatar_TPS_IceGun_DamageHandler",
];

/// The team updates sent so far.
fn team_updates(world: &mut World) -> Vec<SceneTeamUpdateNotify> {
    let sent = world.resource_mut::<Outbox>().take().into_iter();
    sent.filter_map(|outbound| match outbound.packet {
        Packet::SceneTeamUpdateNotify(update) => Some(*update),
        _ => None,
    })
    .collect()
}

#[test]
fn the_shooter_takes_the_field_gun_in_hand_and_leaves_it_to_the_usual_team() {
    let Some(pack) = pack_dir() else {
        return;
    };
    let mut prologue = Prologue::new(&pack);
    if (prologue.world.resource::<GameData>().0.weapon().tps_weapons).is_empty() {
        eprintln!("skipped: the pack has no shooter");
        return;
    }

    let player = prologue.player();
    // `spawn_avatar` took the first guid without asking for it.
    next_guid(&mut prologue.world, player).unwrap();
    set_born_data(&mut prologue.world, player, AETHER, "Aether").unwrap();
    prologue.settle();
    let usual = on_field(&prologue.world, player);
    team_updates(&mut prologue.world);

    let guid = shooter::give(&mut prologue.world, player).unwrap();
    prologue.settle();
    lock::lock_guids(&mut prologue.world, player, &[guid]).unwrap();
    prologue.settle();

    let update = team_updates(&mut prologue.world).pop().unwrap();
    let [avatar] = &update.scene_team_avatar_list[..] else {
        panic!("the shooter alone expected, got {update:?}");
    };
    assert_eq!(avatar.avatar_guid, guid.0);
    let info = avatar.scene_entity_info.as_ref().unwrap();
    let Some(scene_entity_info::Entity::Avatar(shown)) = &info.entity else {
        panic!("no avatar info: {info:?}");
    };
    assert_eq!(info.life_state, LifeState::Alive.code());
    let max_hp = FightProp::MaxHp.code();
    let mut props = info.fight_prop_list.iter();
    assert!(props.any(|prop| prop.prop_type == max_hp && prop.prop_value > 1000.0));

    let gun = &shown.tps_weapon_list[0];
    assert_eq!((gun.item_id, gun.gadget_id), (ICE_GUN.0, 50016001));
    assert_eq!(gun.affix_map, [(224001, 0)].into());

    let block = avatar.ability_control_block.as_ref().unwrap();
    let given: BTreeSet<u32> = block
        .ability_embryo_list
        .iter()
        .map(|embryo| embryo.ability_name_hash)
        .collect();
    for name in SHOOTER_ABILITIES {
        assert!(given.contains(&AbilityHash::of(name).0), "{name}");
    }

    let entity = prologue.in_scene(gun.entity_id).unwrap();
    let abilities = prologue.world.get::<Abilities>(entity).unwrap();
    let shot = AbilityHash::of(ICE_GUN_SHOT);
    assert!(abilities.iter().any(|held| held.config.hash == shot));

    let id = gun.entity_id;
    change_the_guns(&mut prologue, guid, id);
    fill_up_the_rounds(&mut prologue);

    // One that died before the player left the dungeon stands up as the next lend asks for it.
    let shooter = on_field(&prologue.world, player)[0];
    let dead = DieInfo::default();
    set_life_state(&mut prologue.world, shooter, LifeState::Dead, dead).unwrap();
    prologue.settle();
    let revive = ReviveAvatar { avatar: guid, hp_ratio: 1.0 };
    request(&mut prologue.world, revive);
    prologue.settle();
    let props = prologue.world.get::<FightProps>(shooter).unwrap();
    assert!(props.cur_hp() > 1000.0);
    let life = prologue.world.get::<Life>(shooter).unwrap();
    assert_ne!(life.state, LifeState::Dead);

    lock::unlock(&mut prologue.world, player);
    prologue.settle();
    assert_eq!(on_field(&prologue.world, player), usual);
    assert!(prologue.in_scene(gun.entity_id).is_none());
}

/// The last guns the client was told of.
fn told_guns(world: &mut World) -> Vec<SceneWeaponInfo> {
    let sent = world.resource_mut::<Outbox>().take().into_iter();
    let mut lists = sent.filter_map(|outbound| match outbound.packet {
        Packet::AvatarTpsWeaponChangeNotify(change) => Some(change.tps_weapon_list),
        _ => None,
    });

    lists.next_back().expect("a gun change")
}

/// The shooter on the field gains a launcher, puts it first and unlocks its magazine.
fn change_the_guns(prologue: &mut Prologue, shooter: Guid, ice_gun: u32) {
    let player = prologue.player();
    let reason = ActionReason::new(ActionReasonType::OPEN_CHEST);
    let found = [LAUNCHER, LAUNCHER_MAGAZINE_ITEM].map(|item| ItemCount { item, count: 1 });
    grant(&mut prologue.world, player, &found, reason);
    prologue.settle();
    prologue.settle();

    let guns = told_guns(&mut prologue.world);
    assert_eq!(guns.len(), 2);
    assert_eq!((guns[0].item_id, guns[0].entity_id), (ICE_GUN.0, ice_gun));
    let launcher = &guns[1];
    assert_eq!(launcher.item_id, LAUNCHER.0);
    assert!(prologue.in_scene(launcher.entity_id).is_some());

    let worn: WearTpsWeaponRsp = prologue.request(WearTpsWeaponReq {
        avatar_guid: shooter.0,
        equip_guid_list: vec![launcher.guid, guns[0].guid],
        ..WearTpsWeaponReq::default()
    });
    assert_eq!(worn.retcode, Retcode::SUCC.0);
    let swapped = told_guns(&mut prologue.world);
    let ids = |guns: &[SceneWeaponInfo]| guns.iter().map(|gun| gun.entity_id).collect::<Vec<_>>();
    assert_eq!(ids(&swapped), [launcher.entity_id, ice_gun]);

    let unlocked: UnlockTpsWeaponAccessoryRsp = prologue.request(UnlockTpsWeaponAccessoryReq {
        weapon_guid: launcher.guid,
        accessory_id: LAUNCHER_MAGAZINE,
        ..UnlockTpsWeaponAccessoryReq::default()
    });
    assert_eq!(unlocked.retcode, Retcode::SUCC.0);
    assert_eq!(unlocked.avatar_guid, shooter.0);
    let affixes = [(224_003, 0), (224_032, 0)].into();
    assert_eq!(told_guns(&mut prologue.world)[0].affix_map, affixes);
}

/// The shooter on the field fires its bullets and takes an ammunition box.
fn fill_up_the_rounds(prologue: &mut Prologue) {
    const BULLETS: u32 = 1001;

    let player = prologue.player();
    let uid = prologue.world.get::<PlayerUid>(player).unwrap().0;
    let avatar = on_field(&prologue.world, player)[0];
    shooter::send_ammunition(&mut prologue.world, player);
    for (delta, is_supply) in [(-45, false), (75, true)] {
        let changes = vec![AbilityTpsAmmunitionChange {
            ammunition_id: BULLETS,
            delta,
            ..AbilityTpsAmmunitionChange::default()
        }];
        let changed = AmmunitionChanged { uid, avatar, changes, is_supply };
        emit(&mut prologue.world, changed);
    }
    prologue.settle();

    let sent = prologue.world.resource_mut::<Outbox>().take();
    let mut told = sent
        .into_iter()
        .filter_map(|outbound| match outbound.packet {
            Packet::TpsAmmunitionChangeNotify(notify) => Some(notify.change_list),
            _ => None,
        });
    let given = told.next().expect("the box's rounds");
    assert_eq!((given[0].ammunition_id, given[0].delta), (BULLETS, 45));
    assert!(told.next().is_none());
}

/// Its row fields the shooter within 170 m of the spot.
const PLACED_STEP: QuestId = QuestId(7714315);
const PLACED_SPOT: Vec3 = Vec3::new(8698.0, 178.0, 8225.0);
const SHOOTER: AvatarId = AvatarId(10000134);
const AMBER: AvatarId = AvatarId(10000021);

fn fielded(prologue: &Prologue) -> Vec<AvatarId> {
    let team = prologue.world.get::<ActiveTeam>(prologue.player()).unwrap();
    let avatars = team.avatars.iter();
    avatars
        .map(|avatar| prologue.world.get::<Avatar>(*avatar).unwrap().avatar_id)
        .collect()
}

fn walk_to(prologue: &mut Prologue, pos: Vec3) {
    let player = prologue.player();
    let location = PlayerLocation { pos, ..PlayerLocation::default() };
    prologue.world.entity_mut(player).insert(location);
}

/// A Traveler born at `PLACED_SPOT`, `None` on a pack whose step has no place.
fn born_at_the_placed_step(pack: &PackDir) -> Option<Prologue> {
    let mut prologue = Prologue::new(pack);
    let data = prologue.world.resource::<GameData>().0.clone();
    let accept = data.quest().subs.get(PLACED_STEP)?.accept.as_ref()?;
    let mut execs = accept.begin_exec.iter();
    if !execs.any(|exec| exec.params.first().is_some_and(|list| &**list == "shooter")) {
        eprintln!("skipped: step {PLACED_STEP} has no shooter place");
        return None;
    }

    let player = prologue.player();
    // `spawn_avatar` took the first guid without asking for it.
    next_guid(&mut prologue.world, player).unwrap();
    set_born_data(&mut prologue.world, player, AETHER, "Aether").unwrap();
    prologue.settle();
    walk_to(&mut prologue, PLACED_SPOT);

    Some(prologue)
}

fn enter_token(prologue: &Prologue) -> u32 {
    let entering = prologue.world.get::<Entering>(prologue.player()).unwrap();
    entering.token.0
}

/// The client's part of a transfer, a game hour passing while it loads.
fn finish_the_load(prologue: &mut Prologue) {
    load_until_done(prologue);
    post_the_entry(prologue);
}

fn load_until_done(prologue: &mut Prologue) {
    let enter_scene_token = enter_token(prologue);
    let ready = EnterSceneReadyReq { enter_scene_token, ..Default::default() };
    let _: EnterSceneReadyRsp = prologue.request(ready);

    emit(
        &mut prologue.world,
        GameHourPassed { owner: OWNER, hour: 5 },
    );
    prologue.settle();

    let init = SceneInitFinishReq { enter_scene_token, ..Default::default() };
    let _: SceneInitFinishRsp = prologue.request(init);
    let done = EnterSceneDoneReq { enter_scene_token, ..Default::default() };
    let _: EnterSceneDoneRsp = prologue.request(done);
}

fn post_the_entry(prologue: &mut Prologue) {
    let enter_scene_token = enter_token(prologue);
    let post = PostEnterSceneReq { enter_scene_token, ..Default::default() };
    let _: PostEnterSceneRsp = prologue.request(post);
}

#[test]
fn a_teleport_within_its_place_keeps_the_shooter_and_one_out_of_it_does_not() {
    let Some(pack) = pack_dir() else { return };
    let Some(mut prologue) = born_at_the_placed_step(&pack) else {
        return;
    };

    prologue.accept(PLACED_STEP);
    assert_eq!(fielded(&prologue), [SHOOTER]);

    let player = prologue.player();
    for (east_m, team) in [(15.0, SHOOTER), (400.0, AETHER), (0.0, SHOOTER)] {
        let pos = PLACED_SPOT + Vec3::new(east_m, 0.0, 0.0);
        let dest = TransferDest::Pos { scene_id: BIG_WORLD, pos, rot: None };
        begin_transfer(
            &mut prologue.world,
            player,
            dest,
            TransferReason::TransPoint,
        )
        .unwrap();
        prologue.settle();
        finish_the_load(&mut prologue);
        assert_eq!(fielded(&prologue), [team], "{east_m} m east");
    }
}

#[test]
fn a_guest_entering_sends_the_host_s_shooter_home() {
    let Some(pack) = pack_dir() else { return };
    let Some(mut prologue) = born_at_the_placed_step(&pack) else {
        return;
    };

    prologue.accept(PLACED_STEP);

    let player = prologue.player();
    set_mode(&mut prologue.world, WorldMode::Multi);
    prologue.settle();
    jump_in_place(&mut prologue.world, player).unwrap();
    prologue.settle();
    finish_the_load(&mut prologue);

    assert_eq!(fielded(&prologue), [AETHER]);
}

#[test]
fn the_shooter_stays_behind_as_the_player_leaves_the_scene() {
    let Some(pack) = pack_dir() else { return };
    let Some(mut prologue) = born_at_the_placed_step(&pack) else {
        return;
    };

    prologue.accept(PLACED_STEP);

    board_the_train(&mut prologue, false);
    let enter_scene_token = enter_token(&prologue);
    let ready = EnterSceneReadyReq { enter_scene_token, ..Default::default() };
    let _: EnterSceneReadyRsp = prologue.request(ready);

    assert_eq!(fielded(&prologue), [AETHER]);
    assert!(!lock::is_locked(&prologue.world, prologue.player()));
}

#[test]
fn out_of_a_shooter_place_the_avatar_that_was_in_front_leads_again() {
    let Some(pack) = pack_dir() else { return };
    let Some(mut prologue) = born_at_the_placed_step(&pack) else {
        return;
    };

    let player = prologue.player();
    let world = &mut prologue.world;
    let traveler = on_field(world, player)[0];
    let own = world.get::<ObjectGuid>(traveler).unwrap().0;
    let gained = obtain(
        world,
        player,
        AMBER,
        ActionReasonType::NONE,
        AddNotify::Skip,
    );
    let ObtainOutcome::Created { guid: amber } = gained else {
        panic!("no avatar: {gained:?}");
    };

    set_up_team(world, player, TeamId(1), &[own, amber], own, |_| true).unwrap();
    prologue.settle();
    let dead = DieInfo::default();
    set_life_state(&mut prologue.world, traveler, LifeState::Dead, dead).unwrap();
    prologue.settle();
    let amber = by_guid(&prologue.world, player, amber).unwrap();
    replace_current(&mut prologue.world, player, amber).unwrap();
    prologue.settle();

    prologue.accept(PLACED_STEP);
    assert_eq!(fielded(&prologue), [SHOOTER]);
    walk_to(&mut prologue, PLACED_SPOT + Vec3::new(500.0, 0.0, 0.0));
    let crossed = QuestTrigger::CrossShooterPlace { quest: PLACED_STEP };
    trigger(&mut prologue.world, player, crossed);
    prologue.settle();

    assert_eq!(fielded(&prologue), [AETHER, AMBER]);
    assert_eq!(current_avatar(&prologue.world, player), Some(amber));
}
