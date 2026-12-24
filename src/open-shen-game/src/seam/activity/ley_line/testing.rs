//! A confirmed run in an arena scripted like the pack's, driven through the registered handlers.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_ecs::signal;
use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_proto::Command;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneDoneRsp, EnterSceneReadyReq, EnterSceneReadyRsp,
    LeyLineChallengeConfirmTeamReq, LeyLineChallengeConfirmTeamRsp, LeyLineChallengeStartRoundReq,
    PostEnterSceneReq, PostEnterSceneRsp, SceneInitFinishReq, SceneInitFinishRsp,
};
use open_shen_resources::{
    ActivityTables, Area, DungeonRow, DungeonTables, GalleryRow, LeyLineDifficultyRow,
    LeyLineFightMonster, LeyLineFightRow, LeyLineLevelRow, LeyLineScheduleRow, LeyLineTables,
    LocalTime, NewActivityRow, NewActivityType, PackDir, ResourcePack, ResourcesConfig, SceneRow,
    SceneTables, Table, TypeName,
};
use open_shen_types::{
    ClientSeq, ConfigId, DungeonId, GroupId, MonsterId, Retcode, SceneId, SceneType, Uid,
    UnixMillis, Vec3,
};
use open_shen_world_ability::{AbilityGroups, GroupTarget};
use open_shen_world_dungeon::dungeon_of;
use open_shen_world_group::find_group;
use open_shen_world_group::group::{GroupMembers, MemberKind};
use open_shen_world_group::load::GroupLoadConfig;
use open_shen_world_group::scripts::vm::ScriptInputs;
use open_shen_world_group::scripts::{MemberLevels, SceneScripts, load_scene_scripts};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, get_or_spawn_scene_of_kind};

use super::arena::Prop;
use crate::runtime::testing::{LEVEL, copy_dir, first_team, scene_three_preset};

pub(super) const OWNER: Uid = Uid(1);
const LEY_LINE: u32 = 5269;
const SEASON: u32 = 5_269_014;
/// 2026-12-28 12:00 UTC, in the season and its outbreak.
const NOW: UnixMillis = UnixMillis(1_798_459_200_000);
const DAY_MS: u64 = 86_400_000;
pub(super) const NORMAL: u32 = 1;
pub(super) const MENACING: u32 = 4;
pub(super) const ARENA: DungeonId = DungeonId(20_000);
const ARENA_SCENE: SceneId = SceneId(30_002);
const GROUP: GroupId = GroupId(230_002_001);
const BOSS: ConfigId = ConfigId(1003);
/// The prepare gallery's team ability group, no attack or skill between battles.
const LOCK: &str = "ActivityAbility_LeyLineChallenge_Skill_Forbidden_TeamAbility";
/// The minimal pack's only monster.
const MONSTER: MonsterId = MonsterId(21_010_101);

const SCENE: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 1024.0, z = 1024.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 30002 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 1024.0, z = 1024.0 } } }
";

const BLOCK: &str = "groups = { { id = 230002001, pos = { x = 500, y = 249, z = 500 } } }";

const GROUP_SCRIPT: &str = "
monsters = {
    { config_id = 1003, monster_id = 21010101, pos = { x = 500, y = 249, z = 499 }, \
      rot = { x = 0, y = 92, z = 0 }, level = 1, pose_id = 111 },
}
gadgets = {
    { config_id = 1001, gadget_id = 70220001, pos = { x = 499, y = 250, z = 500 }, \
      rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 1007, gadget_id = 70220001, pos = { x = 512, y = 249, z = 500 }, \
      rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 1011, gadget_id = 70220001, pos = { x = 490, y = 249, z = 500 }, \
      rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 1012, gadget_id = 70220001, pos = { x = 495, y = 249, z = 500 }, \
      rot = { x = 0, y = 0, z = 0 }, level = 1 },
}
init_config = { suite = 1 }
suites = { { monsters = {}, gadgets = {}, rand_weight = 100 } }
";

pub(super) struct Fixture {
    registry: Arc<Registry>,
    pub(super) world: World,
    tick: Schedule,
    pub(super) player: Entity,
    unread: Vec<Outbound>,
}

/// The minimal pack with the arena's levels on its grow curves and its monster unarmed.
fn pack_with_curves() -> ResourcePack {
    static COPIES: AtomicU32 = AtomicU32::new(0);
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
    );
    let copy = COPIES.fetch_add(1, Ordering::Relaxed);
    let name = format!("open-shen-game-ley-line-{}-{copy}", std::process::id());
    let root = std::env::temp_dir().join(name);
    copy_dir(Path::new(fixture), &root);

    for table in ["MonsterCurve", "GadgetCurve"] {
        let path = root.join(format!("ExcelBinOutput/{table}ExcelConfigData.json"));
        let mut rows: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for level in [40, 100] {
            let mut row = rows[0].clone();
            row["level"] = level.into();
            rows.push(row);
        }
        fs::write(&path, serde_json::to_vec(&rows).unwrap()).unwrap();
    }

    let path = root.join("ExcelBinOutput/MonsterExcelConfigData.json");
    let mut monsters: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // Its weapon gadget is no row of the minimal pack, which would refuse the whole monster.
    monsters[0]["equips"] = serde_json::json!([]);
    fs::write(&path, serde_json::to_vec(&monsters).unwrap()).unwrap();

    let lock = serde_json::json!({
        LOCK: {
            "abilityGroupTargetType": "ABILITY_GROUP_TARGET_TEAM",
            "targetAbilities": [{ "abilityID": "Lock", "abilityName": "Lock" }],
        }
    });
    let groups = root.join("BinOutput/AbilityGroup");
    fs::create_dir_all(&groups).unwrap();
    fs::write(groups.join("AbilityGroup_Lock.json"), lock.to_string()).unwrap();

    let config = ResourcesConfig { path: root.clone() };
    let pack = ResourcePack::load_from(&PackDir::open(&config).unwrap(), &Area::ALL).unwrap();
    fs::remove_dir_all(&root).unwrap();

    pack
}

fn pack(fights: Vec<LeyLineFightRow>) -> ResourcePack {
    let mut pack = pack_with_curves();
    let activity = NewActivityRow {
        activity_id: LEY_LINE,
        activity_type: TypeName::Known(NewActivityType::LeyLineChallenge),
        ..NewActivityRow::default()
    };
    pack.set_activity(ActivityTables {
        activities: Table::from_rows("activities", vec![activity]).unwrap(),
        ley_line: ley_line_tables(fights),
        ..ActivityTables::default()
    });

    let gallery = |id, kind: &str| GalleryRow {
        id,
        gallery_type: kind.to_owned(),
        scene_id: ARENA_SCENE,
        control_group_id: GROUP,
        ..GalleryRow::default()
    };
    let prepare = GalleryRow {
        team_ability_group_list: vec![LOCK.to_owned()],
        ..gallery(83_301, "GALLERY_TYPE_LEY_LINE_CHALLENGE_PREPARE")
    };
    let galleries = vec![
        prepare,
        gallery(83_302, "GALLERY_TYPE_LEY_LINE_CHALLENGE_BATTLE"),
    ];
    let arena = DungeonRow {
        id: ARENA,
        scene_id: ARENA_SCENE,
        dungeon_type: "DUNGEON_LEY_LINE_CHALLENGE".to_owned(),
        ..DungeonRow::default()
    };
    pack.set_dungeon(DungeonTables {
        dungeons: Table::from_rows("dungeons", vec![arena]).unwrap(),
        galleries: Table::from_rows("galleries", galleries).unwrap(),
        ..DungeonTables::default()
    });

    let scene = |id, scene_type| SceneRow { id, scene_type, ..SceneRow::default() };
    let scenes = vec![
        scene(SceneId(3), SceneType::World),
        scene(ARENA_SCENE, SceneType::Dungeon),
    ];
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("scenes", scenes).unwrap(),
        ..SceneTables::default()
    });

    pack
}

const BOSSES: [u32; 3] = [11, 12, 13];

fn ley_line_tables(fights: Vec<LeyLineFightRow>) -> LeyLineTables {
    let schedule = LeyLineScheduleRow {
        schedule_id: SEASON,
        begin_time: LocalTime::parse("2026-12-23 10:00:00").unwrap(),
        end_time: LocalTime::parse("2027-02-03 09:59:59").unwrap(),
        level_id_list: vec![101_401, 101_404],
        outbreak_days: 10,
        ..LeyLineScheduleRow::default()
    };
    let level = |id, difficulty, revise_level| LeyLineLevelRow {
        id,
        difficulty,
        revise_level,
        level_config_ids: BOSSES.to_vec(),
        ..LeyLineLevelRow::default()
    };
    let difficulty = |id| LeyLineDifficultyRow {
        id,
        dungeon_id: Some(ARENA),
        exclusive_avatars: id == MENACING,
        pays_reliquary: id == MENACING,
        ..LeyLineDifficultyRow::default()
    };
    let levels = vec![level(101_401, NORMAL, 39), level(101_404, MENACING, 99)];

    LeyLineTables {
        schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
        levels: Table::from_rows("levels", levels).unwrap(),
        difficulties: Table::from_rows(
            "difficulties",
            vec![difficulty(NORMAL), difficulty(MENACING)],
        )
        .unwrap(),
        fights: Table::from_rows("fights", fights).unwrap(),
        ..LeyLineTables::default()
    }
}

fn fights() -> Vec<LeyLineFightRow> {
    let row = |(difficulty_id, level), level_config_id| LeyLineFightRow {
        schedule_id: SEASON,
        difficulty_id,
        level_config_id,
        scene_id: ARENA_SCENE,
        dungeon_id: Some(ARENA),
        monsters: vec![LeyLineFightMonster {
            wave: 1,
            group_id: GROUP,
            config_id: BOSS,
            monster_id: MONSTER,
            level,
            ..LeyLineFightMonster::default()
        }],
        ..LeyLineFightRow::default()
    };

    [(NORMAL, 40), (MENACING, 100)]
        .into_iter()
        .flat_map(|difficulty| BOSSES.map(|boss| row(difficulty, boss)))
        .collect()
}

fn scene_scripts(cache: &Arc<ScriptCache>) -> SceneScripts {
    let spec = |grid_width_m, range_m| VisionSpec { grid_width_m, range_m };
    let vision = VisionTable::from_rows(&[
        (VisionLevel::Normal, spec(100, 250)),
        (VisionLevel::LittleRemote, spec(250, 500)),
        (VisionLevel::Remote, spec(500, 1000)),
        (VisionLevel::Super, spec(1000, 4000)),
        (VisionLevel::Nearby, spec(20, 40)),
        (VisionLevel::SuperNearby, spec(10, 20)),
    ])
    .unwrap();
    let sandbox = SandboxSpec {
        constants: open_shen_world_group::consts::SANDBOX_TABLES.to_vec(),
    };
    let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
    let (levels, config) = (MemberLevels::default(), GroupLoadConfig::default());

    load_scene_scripts(&mut startup, &[ARENA_SCENE], &levels, &vision, &config)
}

impl Fixture {
    /// The hero in scene 3, with the season open.
    pub(super) fn new() -> Self {
        Self::with_fights(fights())
    }

    /// A pack that lacks the first battlefield's boss.
    pub(super) fn without_the_first_boss() -> Self {
        let mut fights = fights();
        fights.retain(|fight| fight.level_config_id != BOSSES[0]);

        Self::with_fights(fights)
    }

    fn with_fights(fights: Vec<LeyLineFightRow>) -> Self {
        let files = [
            ("Scene/30002/scene30002.lua", SCENE),
            ("Scene/30002/scene30002_block30002.lua", BLOCK),
            ("Scene/30002/scene30002_group230002001.lua", GROUP_SCRIPT),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ];
        let files = files
            .into_iter()
            .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()));
        let cache = ScriptCache::preload(files);
        let scripts = scene_scripts(&cache);
        let inputs = ScriptInputs { cache, limits: VmLimits::default() };

        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack(fights)),
            now: NOW,
        };

        let preset = scene_three_preset("");
        let parts = registry.new_world(&init, &|world| {
            preset.insert(world);
            world.insert_resource(inputs.clone());
            world.insert_resource(scripts.clone());
            world.insert_resource(GroupLoadConfig::default());
        });
        let (mut world, tick) = (parts.world, parts.tick);
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        // Beside the group, which unloads when no player is near.
        let arena = SceneLayout {
            born_pos: Vec3::new(512.0, 249.0, 500.0),
            ..layouts[&SceneId(3)]
        };
        layouts.insert(ARENA_SCENE, arena);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));

        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        first_team(&mut world, player);
        stand_in_scene_three(&mut world, player);
        open_season(&mut world);

        Self { registry, world, tick, player, unread: Vec::new() }
    }

    /// `difficulty` confirmed without teams, the player arrived in its arena.
    pub(super) fn confirmed(difficulty: u32) -> Self {
        let mut fixture = Self::new();
        fixture.confirm(difficulty);

        fixture
    }

    pub(super) fn confirm(&mut self, difficulty: u32) {
        let req = LeyLineChallengeConfirmTeamReq {
            difficulty,
            ..LeyLineChallengeConfirmTeamReq::default()
        };
        let rsp: LeyLineChallengeConfirmTeamRsp = self.request(req);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        self.transfer();
    }

    /// `round` started from the round page, its countdown run down and its boss out.
    pub(super) fn fight(&mut self, round: u32) {
        self.notify(LeyLineChallengeStartRoundReq {
            round,
            ..LeyLineChallengeStartRoundReq::default()
        });
        self.transfer();
        self.advance(Duration::from_secs(5));
    }

    pub(super) fn scene(&self) -> Entity {
        dungeon_of(&self.world, self.player).unwrap()
    }

    pub(super) fn boss(&self) -> Option<Entity> {
        self.member(MemberKind::Monster, BOSS)
    }

    pub(super) fn stands(&self, prop: Prop) -> bool {
        self.member(MemberKind::Gadget, prop.config_id()).is_some()
    }

    fn member(&self, kind: MemberKind, config: ConfigId) -> Option<Entity> {
        let group = find_group(&self.world, self.scene(), GROUP)?;
        self.world.get::<GroupMembers>(group)?.get(kind, config)
    }

    fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: OWNER,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    pub(super) fn request<Q: Command, P: Command>(&mut self, req: Q) -> P {
        let (ctx, registry) = (self.ctx(), self.registry.clone());
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };
        let packet = handler(&mut self.world, &ctx, req.into());
        self.settle();

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    pub(super) fn notify<M: Command>(&mut self, msg: M) {
        let (ctx, registry) = (self.ctx(), self.registry.clone());
        let Some(Handler::Notify(handler)) = registry.handler(M::KIND) else {
            panic!("no notify handler for {:?}", M::KIND);
        };
        handler(&mut self.world, &ctx, msg.into());
        self.settle();
    }

    pub(super) fn settle(&mut self) {
        let mut react = self.registry.build_react();
        let routes = self.registry.routes();
        signal::settle(&mut self.world, routes, &mut react, SettleLimits::default());
    }

    pub(super) fn advance(&mut self, by: Duration) {
        let step = Duration::from_secs(1);
        let mut react = self.registry.build_react();
        let registry = self.registry.clone();
        for _ in 0..by.as_secs() {
            let now = self.world.resource::<WallClock>().now();
            self.world
                .resource_mut::<WallClock>()
                .set(now.saturating_add(step));
            advance_clocks(&mut self.world);
            // Without it no group counts as near, and the unload pass takes the arena's.
            self.tick.run(&mut self.world);
            fire_due(&mut self.world, &mut |world| {
                signal::settle(
                    world,
                    registry.routes(),
                    &mut react,
                    SettleLimits::default(),
                );
            });
        }
    }

    /// Every `M` sent since the last look, the rest kept.
    pub(super) fn sent<M: Command>(&mut self) -> Vec<M> {
        let sent = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(sent);
        let (wanted, rest) = std::mem::take(&mut self.unread)
            .into_iter()
            .partition(|out| out.packet.kind() == M::KIND);
        self.unread = rest;

        let decode = |out: Outbound| M::try_from(out.packet).ok();
        Vec::into_iter(wanted).filter_map(decode).collect()
    }

    /// Whether the prepare gallery's lock is on the team.
    pub(super) fn is_locked(&self) -> bool {
        let held = self.world.get::<AbilityGroups>(self.player);
        held.is_some_and(|groups| groups.held(GroupTarget::Team).contains(LOCK))
    }

    pub(super) fn is_entering(&self) -> bool {
        self.world.get::<Entering>(self.player).is_some()
    }

    /// The running transfer's four steps, answered as the client does.
    pub(super) fn transfer(&mut self) {
        self.settle();
        let entering = self.world.get::<Entering>(self.player);
        let enter_scene_token = entering.expect("a transfer runs").token.0;

        let ready: EnterSceneReadyRsp =
            self.request(EnterSceneReadyReq { enter_scene_token, ..EnterSceneReadyReq::default() });
        let init: SceneInitFinishRsp =
            self.request(SceneInitFinishReq { enter_scene_token, ..SceneInitFinishReq::default() });
        let done: EnterSceneDoneRsp =
            self.request(EnterSceneDoneReq { enter_scene_token, ..EnterSceneDoneReq::default() });
        let post: PostEnterSceneRsp =
            self.request(PostEnterSceneReq { enter_scene_token, ..PostEnterSceneReq::default() });

        let retcodes = [ready.retcode, init.retcode, done.retcode, post.retcode];
        assert_eq!(retcodes, [0; 4]);
    }
}

fn stand_in_scene_three(world: &mut World, player: Entity) {
    let scene = get_or_spawn_scene_of_kind(world, SceneId(3), SceneKind::BigWorld).unwrap();
    let presence = ScenePresence {
        scene,
        scene_id: SceneId(3),
        kind: SceneKind::BigWorld,
    };
    world
        .entity_mut(player)
        .insert((presence, PlayerLocation::default()));
}

fn open_season(world: &mut World) {
    let entry = RawActivityEntry {
        id: SEASON,
        ref_id: LEY_LINE,
        begin: NOW,
        end: UnixMillis(NOW.0 + DAY_MS),
        conditions: Vec::new(),
        payload: Vec::new(),
    };
    apply_calendar(world, 1, [entry]);
}
