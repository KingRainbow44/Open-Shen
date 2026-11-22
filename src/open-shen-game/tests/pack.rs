//! The 7.2 pack's scripts on the real group, gadget, quest and script plugins and the seam.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::convert::to_vector;
use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::Table;
use open_shen_lua::{SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits};
use open_shen_player_quest::state::QuestState;
use open_shen_player_quest::{Gate, force_accept, state};
use open_shen_proto::Command;
use open_shen_proto::game::{
    CreateEntityInfo, CreateGadgetInfo, GadgetBornType, GadgetInteractReq, GadgetInteractRsp,
    MonsterBornType, QuestCreateEntityReq, QuestCreateEntityRsp, QuestDestroyEntityReq,
    QuestDestroyEntityRsp, QuestDestroyNpcReq, QuestDestroyNpcRsp, QuestTransmitReq,
    QuestTransmitRsp, Retcode, SceneEntityDrownReq, SceneEntityDrownRsp, Vector, VisionType,
    create_entity_info,
};
use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::{
    ClientSeq, EntityCategory, EntityId, GroupId, Guid, ItemId, LifeState, MonsterId, QuestId,
    SceneId, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::Life;
use open_shen_world_gadget::monster::{MonsterSpawn, spawn_monster};
use open_shen_world_group::ScriptInputs;
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::vm::ScriptVm;
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable, activate_view};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::{Entering, ScenePresence, TransferReason};
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    DummyPoint, SceneDummyPoints, SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

const OWNER: Uid = Uid(1);
const BIG_WORLD: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
/// The prologue group whose `ENTER_REGION_84` is TriggerExcel 1053, 35100's finish.
const PROLOGUE: GroupId = GroupId(133003901);
const PAIMON_REGION: i64 = 84;
const MEET_PAIMON: QuestId = QuestId(35100);
/// 35503's quest actor asks for Dvalin's tear; 35504 finishes on holding it.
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
/// The Stormterror fight; its win sends the client's transmit request for point 1.
const STORMTERROR_FIGHT: QuestId = QuestId(35722);
/// Lists 35722's transmit point 1 at scene 3's `Q35707Player`.
const STORMTERROR_SHARE: &str = "Quest/Share/Q357ShareConfig.lua";
const SCENE_3_DUMMY_POINTS: &str = "Scene/3/scene3_dummy_points.lua";
const Q35707_PLAYER: Vec3 = Vec3::new(2308.049, 249.981, -764.204);

/// Exactly what the prologue group needs; its block lists groups the cache leaves out.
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
    "QuestCfg",
];

fn pack_dir() -> Option<PackDir> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };
    Some(PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap())
}

fn vision_table() -> VisionTable {
    let spec = |grid_width_m, range_m| VisionSpec {
        grid_width_m,
        range_m,
    };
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
        ];
        let data = ResourcePack::load_from(pack, &areas).unwrap();
        let sources = pack.read_scripts().unwrap().into_iter();
        let cache = ScriptCache::preload(sources.filter(|(name, _)| {
            PROLOGUE_SCRIPTS.contains(&name.as_str())
                || [
                    FOREST_RENDEZVOUS_SHARE,
                    STORMTERROR_SHARE,
                    SCENE_3_DUMMY_POINTS,
                ]
                .contains(&name.as_str())
        }));
        let sandbox = SandboxSpec {
            constants: SANDBOX_TABLES.to_vec(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let config = GroupLoadConfig::default();
        let points = startup.load_dummy_points(BIG_WORLD).unwrap();
        let points = points.into_iter().map(|point| {
            let at = DummyPoint {
                pos: point.pos,
                rot: point.rot,
            };
            (Arc::from(point.name), at)
        });
        let dummy_points = SceneDummyPoints(Arc::new([(BIG_WORLD, points.collect())].into()));
        let scripts = load_scene_scripts(
            &mut startup,
            &[BIG_WORLD],
            &MemberLevels::default(),
            &vision_table(),
            &config,
        );
        let inputs = ScriptInputs {
            cache,
            limits: VmLimits::default(),
        };

        let mut registrar = Registrar::new();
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
            world.insert_resource(inputs.clone());
            world.insert_resource(scripts.clone());
            world.insert_resource(dummy_points.clone());
            world.insert_resource(config);
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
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
        let mut prologue = Self {
            world,
            registry,
            react: parts.react,
            group,
            avatar,
        };
        prologue.settle();

        prologue
    }

    /// What 046's region pass raises when the avatar steps into `region`.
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
            rot: Some(Vector {
                y: 78.99,
                ..Vector::default()
            }),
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
        let field = OnField {
            slot: 0,
            weapon_id: EntityId::from_raw(0),
        };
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
    let meet = VisionContext {
        kind: VisionType::MEET,
        param: 0,
    };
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

/// A plain function name and the parameters; `A.b` and `A:b` declare nothing of `A`.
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
fn a_drowned_hilichurl_dies_and_a_drowned_boss_lives() {
    let Some(pack) = pack_dir() else {
        return;
    };
    let mut prologue = Prologue::new(&pack);
    let hilichurl = prologue.spawn_monster(HILICHURL);
    let boss = prologue.spawn_monster(BOREAS);

    for entity_id in [hilichurl, boss] {
        let rsp: SceneEntityDrownRsp = prologue.request(SceneEntityDrownReq {
            entity_id,
            ..SceneEntityDrownReq::default()
        });
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    assert!(prologue.in_scene(hilichurl).is_none());
    let boss = prologue.in_scene(boss).unwrap();
    let life = prologue.world.get::<Life>(boss).unwrap();
    assert_eq!(life.state, LifeState::Alive);
}
