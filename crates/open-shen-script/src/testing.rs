//! A world from the real scene, group and script plugins, a test member builder and a Lua probe.

use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::game::VisionType;
use open_shen_resources::{
    AbilityTables, AvatarTables, DungeonChallengeRow, DungeonTables, GadgetTables, ItemTables,
    MaterialRow, ResourcePack, SceneRow, SceneTables, Table as ResourceTable, WeaponTables,
    WeatherRow,
};
use open_shen_types::{
    AvatarId, EntityCategory, EntityId, GadgetId, GroupId, Guid, ItemId, ItemType, MonsterId,
    SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_ability::exec::lua::UnscriptedLuaCall;
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, PlayerActionMarked, raise};
use open_shen_world_group::group::{FromGroup, GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::records::{DeathKind, on_member_died};
use open_shen_world_group::scripts::{MemberLevels, RowLevel, load_scene_scripts};
use open_shen_world_group::spawn::{
    MemberBuilders, RemoveMode, SpawnError, SpawnSource, SpawnSpec,
};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec as SceneSpawnSpec, Transform, VisionContext, despawn_entities,
    spawn_entities,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::peer::assign_peer;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::entities::TeamEntity;
use open_shen_world_scene::team::{CurrentAvatar, OnField};

pub(crate) const OWNER: Uid = Uid(1);
const BIG_WORLD: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
const GROUP_POS: Vec3 = Vec3::new(150.0, 0.0, 150.0);

const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

pub(crate) const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };
const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

/// What `Record` and the test builder wrote, in order.
#[derive(Resource, Debug, Default)]
pub(crate) struct Log(pub Vec<String>);

/// A group with `variables` and one suite holding a trigger per `(event, action)`.
pub(crate) fn group_script(
    variables: &[(&str, i64)],
    triggers: &[(&str, &str)],
    body: &str,
) -> String {
    let mut script = String::from("variables = {\n");
    for (index, (name, value)) in variables.iter().enumerate() {
        let id = index + 1;
        script.push_str(&format!(
            "  {{ config_id = {id}, name = \"{name}\", value = {value} }},\n"
        ));
    }

    script.push_str("}\ntriggers = {\n");
    let mut names = Vec::new();
    for (index, (event, action)) in triggers.iter().enumerate() {
        let id = index + 100;
        script.push_str(&format!(
            "  {{ config_id = {id}, name = \"{action}\", event = EventType.{event}, source = \"\", \
             action = \"{action}\", trigger_count = 0 }},\n"
        ));
        names.push(format!("\"{action}\""));
    }

    script.push_str(&format!(
        "}}\ninit_config = {{ suite = 1 }}\nsuites = {{ {{ triggers = {{ {} }}, rand_weight = 100 }} }}\n",
        names.join(", ")
    ));
    script.push_str(body);

    script
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.init_world(|world, _| {
            world.insert_resource(MemberBuilders {
                spawn: test_spawn,
                revert: |_, _, _| true,
                remove: test_remove,
                killable: test_killable,
                state: |_, _| None,
                set_state: |_, _, _| {},
                arrival_point: |_, _, _| None,
            });
            world.resource_mut::<VmInstallers>().0.push(install_probe);
            world.init_resource::<Unscripted>();
        });

        r.on_event(log_marked_action);
        r.on_event(record_unscripted);
    },
};

/// Every `UnscriptedLuaCall` raised so far.
#[derive(Resource, Default)]
struct Unscripted(Vec<UnscriptedLuaCall>);

fn record_unscripted(world: &mut World, raised: &UnscriptedLuaCall) {
    world.resource_mut::<Unscripted>().0.push(raised.clone());
}

fn log_marked_action(world: &mut World, marked: &PlayerActionMarked) {
    let PlayerActionMarked { uid, group_id, area_id, params } = *marked;
    let line = format!("marked {uid} {group_id} {area_id} {params:?}");
    world.resource_mut::<Log>().0.push(line);
}

fn test_spawn(world: &mut World, spec: &SpawnSpec) -> Result<Entity, SpawnError> {
    let (category, pos, kind) = match &spec.source {
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => (EntityCategory::Monster, script.pos, "monster"),
        SpawnSource::Gadget(script) => (EntityCategory::Gadget, script.pos, "gadget"),
        SpawnSource::Npc(script) => (EntityCategory::Npc, script.pos, "npc"),
        SpawnSource::Region(script) => (EntityCategory::Region, script.pos, "region"),
    };

    let scene_spec = SceneSpawnSpec {
        scene: spec.scene,
        category,
        transform: Transform { pos, rot: Vec3::ZERO },
        visibility: Visibility::Range(VisionLevel::Normal),
        authority: AuthorityRule::Host,
        id: SpawnId::Allocate,
    };

    let spawned = spawn_entities(world, vec![(Some(spec.entity), scene_spec)], MEET)?[0];
    let line = format!("spawn {kind} {}", spec.config_id);
    world.resource_mut::<Log>().0.push(line);

    Ok(spawned)
}

fn test_remove(world: &mut World, entity: Entity, mode: RemoveMode) {
    let from = world.get::<FromGroup>(entity).copied();
    if let Some(from) = from {
        let line = format!("remove {mode:?} {}", from.config_id);
        world.resource_mut::<Log>().0.push(line);
    }

    let killed = from.filter(|from| match mode {
        RemoveMode::KillIfAlive => test_killable(world, entity),
        RemoveMode::Kill => from.kind == MemberKind::Monster,
        RemoveMode::Silent | RemoveMode::Refresh => false,
    });
    if let Some(from) = killed.filter(|from| from.kind == MemberKind::Monster) {
        open_shen_world_group::challenge::on_monster_died(world, from);
    }

    despawn_entities(world, &[entity], MISS);
    if let Some(from) = killed {
        on_member_died(world, entity, from, DeathKind::Killed);
    }
}

/// No test gadget has HP, and it dies all the same.
fn test_killable(world: &World, entity: Entity) -> bool {
    world
        .get::<FromGroup>(entity)
        .is_some_and(|from| matches!(from.kind, MemberKind::Monster | MemberKind::Gadget))
}

/// `Record(context, value)` logs `"<context.group_id> <value>"`, the value through `tostring`.
fn install_probe(vm: &mut Vm) -> Result<(), LuaError> {
    let record = vm
        .lua()
        .create_function(|_, (context, value): (Table, Value)| {
            let group: u32 = context.get("group_id")?;
            let text = value.to_string()?;

            host(&context, |world: &mut World| {
                world
                    .resource_mut::<Log>()
                    .0
                    .push(format!("{group} {text}"));
            })
        })
        .map_err(crate::install_error)?;

    vm.install_global("Record", Value::Function(record))
}

/// A `Vm` with only the core installer run, for tests that need no world.
pub(crate) fn bare_vm() -> Vm {
    let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
    let mut vm = Vm::new(
        ScriptCache::preload(Vec::new()),
        &sandbox,
        VmLimits::default(),
    )
    .unwrap();
    crate::install(&mut vm).unwrap();

    vm
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    tick: Schedule,
    react: Schedule,
    pub scene: Entity,
}

fn table() -> VisionTable {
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

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };

    let rain = WeatherRow {
        area_id: 1,
        weather_area_id: 101,
        scene_id: BIG_WORLD,
        default_climate: "CLIMATE_RAIN".to_owned(),
        ..WeatherRow::default()
    };

    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        weathers: ResourceTable::from_rows("WeatherExcelConfigData.json", vec![rain]).unwrap(),
        ..SceneTables::default()
    });

    let mora = MaterialRow {
        id: ItemId(202),
        item_type: ItemType::Virtual,
        ..MaterialRow::default()
    };

    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_item(ItemTables {
        materials: ResourceTable::from_rows("MaterialExcelConfigData.json", vec![mora]).unwrap(),
        ..ItemTables::default()
    });

    pack.set_weapon(WeaponTables::default());
    let challenge = |id, kind: &str| DungeonChallengeRow {
        id,
        challenge_type: kind.to_owned(),
        ..DungeonChallengeRow::default()
    };

    let challenges = vec![
        challenge(1, "CHALLENGE_KILL_COUNT_IN_TIME"),
        challenge(2, "CHALLENGE_LUA_COUNT"),
        challenge(3, "CHALLENGE_KILL_COUNT"),
        challenge(4, "CHALLENGE_FATHER_SUCC_IN_TIME"),
    ];
    pack.set_dungeon(DungeonTables {
        challenges: ResourceTable::from_rows("DungeonChallengeConfigData.json", challenges)
            .unwrap(),
        ..DungeonTables::default()
    });

    pack
}

/// Group scripts by id, then `Gadget/<name>.lua` controllers by name.
fn sources(groups: &[(u32, &str)], controllers: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
    let mut block = String::from("groups = {\n");
    for (id, _) in groups {
        let pos = GROUP_POS;
        block.push_str(&format!(
            "  {{ id = {id}, pos = {{ x = {}, y = {}, z = {} }} }},\n",
            pos.x, pos.y, pos.z
        ));
    }

    block.push('}');
    let mut files = vec![
        ("Scene/3/scene3.lua".to_owned(), SCENE_3.to_owned()),
        ("Scene/3/scene3_block1.lua".to_owned(), block),
        (
            "Scene/groups_replacement.lua".to_owned(),
            "replacements = {}".to_owned(),
        ),
    ];
    for (id, source) in groups {
        files.push((
            format!("Scene/3/scene3_group{id}.lua"),
            (*source).to_owned(),
        ));
    }

    for (name, source) in controllers {
        files.push((format!("Gadget/{name}.lua"), (*source).to_owned()));
    }

    files
        .into_iter()
        .map(|(path, source)| (path, source.into_bytes()))
        .collect()
}

impl Harness {
    pub fn new(groups: &[(u32, &str)]) -> Self {
        Self::with_controllers(groups, &[])
    }

    pub fn with_controllers(groups: &[(u32, &str)], controllers: &[(&str, &str)]) -> Self {
        let cache = ScriptCache::preload(sources(groups, controllers));
        let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let mut levels = MemberLevels::default();
        for id in 1..100 {
            levels
                .monsters
                .insert(MonsterId(id), RowLevel::Level(VisionLevel::Normal));
            levels
                .gadgets
                .insert(GadgetId(id), RowLevel::Level(VisionLevel::Normal));
        }

        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut startup, &[BIG_WORLD], &levels, &table(), &config);
        let inputs = ScriptInputs { cache, limits: VmLimits::default() };
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(pack()),
            now: START,
        };

        let layout = SceneLayout {
            begin: Vec2::new(0.0, 0.0),
            size: Vec2::new(2000.0, 2000.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -500.0,
        };

        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(table());
            world.insert_resource(inputs.clone());
            world.insert_resource(scripts.clone());
            world.insert_resource(config);
            world.insert_resource(Log::default());
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
        });

        let mut world = parts.world;
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let scene = get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();

        Self {
            world,
            registry,
            tick: parts.tick,
            react: parts.react,
            scene,
        }
    }

    /// Swaps the pack's scene tables, the harness pack's other tables kept.
    pub fn set_scene_tables(&mut self, tables: SceneTables) {
        let mut pack = pack();
        pack.set_scene(tables);
        self.world.insert_resource(GameData(Arc::new(pack)));
    }

    /// Swaps the pack's gadget tables, the harness pack's other tables kept.
    pub fn set_gadget_tables(&mut self, tables: GadgetTables) {
        let mut pack = pack();
        pack.set_gadget(tables);
        self.world.insert_resource(GameData(Arc::new(pack)));
    }

    pub fn load(&mut self, group: u32) -> Entity {
        let loaded = load_group(
            &mut self.world,
            self.scene,
            GroupId(group),
            GroupOrigin::Block,
        );
        let group = loaded.unwrap();
        self.settle();
        self.log();

        group
    }

    pub fn group(&self, group: u32) -> Entity {
        open_shen_world_group::find_group(&self.world, self.scene, GroupId(group)).unwrap()
    }

    /// Raises `EVENT_LUA_NOTIFY` on the group and settles.
    pub fn notify(&mut self, group: Entity) {
        self.raise(group, EventType::LuaNotify, ScriptEvent::default());
    }

    pub fn raise(&mut self, group: Entity, kind: EventType, evt: ScriptEvent) {
        raise(
            &mut self.world,
            GroupEvent::new(kind, GroupTarget::Group(group), evt),
        );
        self.settle();
    }

    /// Puts the owner in the scene, as the scene's player list sees it.
    pub fn enter_owner(&mut self) {
        let player = self.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let root = *self.world.get::<SceneRoot>(self.scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene: self.scene,
            scene_id: root.id,
            kind: root.kind,
        });
    }

    /// A guest player standing in the scene.
    ///
    /// It and the owner hold peers, the owner peer 1.
    pub fn enter_guest(&mut self, uid: Uid) -> Entity {
        let guest = self
            .registry
            .restore_player(
                &mut self.world,
                uid,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        let root = *self.world.get::<SceneRoot>(self.scene).unwrap();
        self.world.entity_mut(guest).insert(ScenePresence {
            scene: self.scene,
            scene_id: root.id,
            kind: root.kind,
        });

        let owner = self.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        assign_peer(&mut self.world, owner).unwrap();
        assign_peer(&mut self.world, guest).unwrap();

        guest
    }

    /// The owner's current avatar in the scene, standing at `pos`.
    pub fn avatar(&mut self, pos: Vec3) -> Entity {
        self.avatar_of(OWNER, pos)
    }

    pub fn avatar_of(&mut self, uid: Uid, pos: Vec3) -> Entity {
        let player = self.world.resource::<PlayerIndex>().get(uid).unwrap();
        let avatar = spawn_object(&mut self.world, player, Guid::new(uid, 1)).unwrap();
        let spec = SceneSpawnSpec {
            scene: self.scene,
            category: EntityCategory::Avatar,
            transform: Transform { pos, rot: Vec3::ZERO },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let avatar = spawn_entities(&mut self.world, vec![(Some(avatar), spec)], MEET).unwrap()[0];

        let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
        // Without `Avatar`, leaving the scene despawns it as a plain entity.
        let marker = Avatar { avatar_id: AvatarId(10000007) };
        self.world.entity_mut(avatar).insert((
            marker,
            OnField { slot: 0, weapon_id },
            CurrentAvatar,
        ));

        avatar
    }

    /// A bare gadget entity in the scene.
    ///
    /// The core needs nothing more of one.
    pub fn gadget(&mut self) -> Entity {
        let spec = SceneSpawnSpec {
            scene: self.scene,
            category: EntityCategory::Gadget,
            transform: Transform::default(),
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };
        spawn_entities(&mut self.world, vec![(None, spec)], MEET).unwrap()[0]
    }

    /// The team entity of `uid` in the scene, as world-scene spawns one on entry.
    pub fn team_of(&mut self, uid: Uid) -> Entity {
        let spec = SceneSpawnSpec {
            scene: self.scene,
            category: EntityCategory::Team,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };
        let team = spawn_entities(&mut self.world, vec![(None, spec)], MEET).unwrap()[0];
        self.world
            .entity_mut(team)
            .insert(TeamEntity { owner: uid });

        team
    }

    pub fn walk(&mut self, entity: Entity, pos: Vec3) {
        self.world.get_mut::<Transform>(entity).unwrap().pos = pos;
        self.tick();
    }

    pub fn tick(&mut self) {
        self.tick.run(&mut self.world);
        self.settle();
    }

    /// Moves the wall clock a second at a time, firing every due timer and settling after each.
    pub fn advance(&mut self, by: std::time::Duration) {
        let step = std::time::Duration::from_secs(1);
        let mut left = by;
        while !left.is_zero() {
            let now = self
                .world
                .resource::<WallClock>()
                .now()
                .saturating_add(left.min(step));
            left = left.saturating_sub(step);
            self.world.resource_mut::<WallClock>().set(now);
            advance_clocks(&mut self.world);

            let registry = self.registry.clone();
            let react = &mut self.react;
            fire_due(&mut self.world, &mut |world| {
                settle(world, registry.routes(), react, SettleLimits::default());
            });
        }
    }

    pub fn unscripted(&mut self) -> Vec<UnscriptedLuaCall> {
        self.settle();
        std::mem::take(&mut self.world.resource_mut::<Unscripted>().0)
    }

    pub fn log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_logs_out_after_entering_with_an_avatar() {
        let mut harness = Harness::new(&[]);
        harness.enter_owner();
        let avatar = harness.avatar(Vec3::ZERO);

        harness
            .registry
            .extract_player(&mut harness.world, OWNER)
            .unwrap();

        assert!(harness.world.get::<OnField>(avatar).is_none());
    }
}
