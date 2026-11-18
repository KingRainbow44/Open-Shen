//! A world built from the real plugin, with helpers to seat players and avatars in scenes.

use std::sync::Arc;

use open_shen_ecs::persist::{WorldRole, restore_player, snapshot};
use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{
    CombatInvocationsNotify, CombatInvokeEntry, EntityMoveInfo, ForwardType, MotionInfo,
    MotionState, SceneAvatarInfo, VisionType, combat_invoke_entry::CombatData,
};
use open_shen_resources::{
    ConstValueRow, ConstValues, ItemTables, ResourcePack, SceneRow, SceneTables, Table,
};
use open_shen_types::{
    AvatarId, ClientSeq, EntityCategory, Guid, SceneId, SceneType, Uid, UnixMillis, Vec3,
};

use crate::aoi::{Visibility, VisionLevel, activate_view, seed_table};
use crate::authority::AuthorityRule;
use crate::enter::ScenePresence;
use crate::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use crate::events::{
    GameHourPassed, GameTimeChanged, LeftQuestSceneRange, SpeedKick, WorldFullKick,
};
use crate::ids::InScene;
use crate::kind::SceneKind;
use crate::movement::place_player;
use crate::scene::{SceneRoot, get_or_spawn_scene_of_kind};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const DUNGEON: SceneId = SceneId(1001);
pub(crate) const ROOM: SceneId = SceneId(2001);

const START: UnixMillis = UnixMillis(1_700_000_000_000);

pub(crate) struct Harness {
    pub world: World,
    pub owner: Uid,
    registry: Arc<Registry>,
    tick: Schedule,
    react: Schedule,
    unread: Vec<Outbound>,
}

#[derive(Resource)]
struct Recorded<E: Send + Sync + 'static>(Vec<E>);

fn record<E: Event + Clone>(world: &mut World, event: &E) {
    match world.get_resource_mut::<Recorded<E>>() {
        Some(mut recorded) => recorded.0.push(event.clone()),
        None => world.insert_resource(Recorded(vec![event.clone()])),
    }
}

const RECORDER: Plugin = Plugin {
    name: "test-recorder",
    api: 1,
    build: |r| {
        r.on_event(record::<GameTimeChanged>);
        r.on_event(record::<GameHourPassed>);
        r.on_event(record::<LeftQuestSceneRange>);
        r.on_event(record::<SpeedKick>);
        r.on_event(record::<WorldFullKick>);
    },
};

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let scenes = [
        (SceneId(3), SceneType::World),
        (DUNGEON, SceneType::Dungeon),
        (ROOM, SceneType::Room),
    ]
    .map(|(id, scene_type)| SceneRow {
        id,
        scene_type,
        ..SceneRow::default()
    })
    .into_iter()
    .collect();
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        ..SceneTables::default()
    });
    let speed = ConstValueRow {
        name: "CONST_VALUE_MOVE_SPEED_CHECK_PARAM".to_owned(),
        value: ["1000", "40", "40", "40", "40", "40"]
            .map(str::to_owned)
            .to_vec(),
    };
    pack.set_item(ItemTables {
        const_values: ConstValues::from_rows("ConstValueExcelConfigData.json", vec![speed])
            .unwrap(),
    });
    pack
}

fn registry() -> Arc<Registry> {
    let mut registrar = Registrar::new();
    registrar.add(crate::PLUGIN).add(RECORDER);
    Arc::new(registrar.finish().unwrap())
}

fn new_world(registry: &Arc<Registry>) -> (World, Schedule, Schedule) {
    let init = WorldInit {
        owner: OWNER,
        kind: WorldKind::Big,
        seed: 7,
        data: Arc::new(pack()),
        now: START,
    };
    let parts = registry.new_world(&init, &|world| world.insert_resource(seed_table()));
    (parts.world, parts.tick, parts.react)
}

/// A big world owned by `OWNER`, restored from an empty save.
pub(crate) fn harness() -> Harness {
    let registry = registry();
    let (world, tick, react) = new_world(&registry);
    let mut harness = Harness {
        world,
        owner: OWNER,
        registry,
        tick,
        react,
        unread: Vec::new(),
    };
    let owner = restore_player(
        &mut harness.world,
        harness.registry.persist(),
        OWNER,
        &SaveEnvelope::default(),
        WorldRole::Owner,
    )
    .unwrap();
    harness
        .registry
        .run_player_hooks(&mut harness.world, PlayerPhase::Spawned, owner);
    harness
}

/// A player restored into a fresh world from an envelope.
pub(crate) struct Restored {
    world: World,
    player: Entity,
}

impl Restored {
    pub fn get<C: Component>(&self) -> Option<&C> {
        self.world.get::<C>(self.player)
    }
}

impl Harness {
    pub fn big_world(&mut self) -> Entity {
        self.scene(SceneId(3), SceneKind::BigWorld)
    }

    pub fn scene(&mut self, id: SceneId, kind: SceneKind) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, id, kind).unwrap()
    }

    /// Spawns the player and runs the `Spawned` hooks, which give it a peer.
    pub fn add_player(&mut self, uid: Uid) -> Entity {
        let player = spawn_player(&mut self.world, uid).unwrap();
        self.run_spawned(player);
        player
    }

    pub fn run_spawned(&mut self, player: Entity) {
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Spawned, player);
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    /// Scene membership with an active view, as after `EnterSceneDoneReq`.
    pub fn join(&mut self, player: Entity, scene: Entity) {
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });
        activate_view(&mut self.world, player, None);
    }

    /// The player's only and current avatar, on the field in `scene` at `pos`.
    pub fn field_avatar(&mut self, uid: Uid, scene: Entity, pos: Vec3) -> Entity {
        let player = self.player(uid);
        self.join(player, scene);
        let guid = Guid::new(uid, 1);
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        let info = SceneAvatarInfo {
            uid: uid.0,
            avatar_id: 10000007,
            guid: guid.0,
            ..SceneAvatarInfo::default()
        };
        self.world.entity_mut(avatar).insert((
            Avatar {
                avatar_id: AvatarId(10000007),
            },
            AvatarSceneInfo(info),
        ));
        self.world.entity_mut(player).insert(ActiveTeam {
            avatars: vec![avatar],
            current: avatar,
        });
        place_player(&mut self.world, player, scene, pos, Vec3::ZERO);
        let avatar = self.spawn(
            Some(avatar),
            scene,
            EntityCategory::Avatar,
            pos,
            Visibility::Always,
            AuthorityRule::Owner(uid),
        );
        activate_view(&mut self.world, player, None);
        avatar
    }

    /// Seen within the normal vision range.
    pub fn spawn_in(&mut self, scene: Entity, category: EntityCategory, pos: Vec3) -> Entity {
        let range = Visibility::Range(VisionLevel::Normal);
        self.spawn(None, scene, category, pos, range, AuthorityRule::Host)
    }

    fn spawn(
        &mut self,
        target: Option<Entity>,
        scene: Entity,
        category: EntityCategory,
        pos: Vec3,
        visibility: Visibility,
        authority: AuthorityRule,
    ) -> Entity {
        let spec = SpawnSpec {
            scene,
            category,
            transform: Transform {
                pos,
                rot: Vec3::ZERO,
            },
            visibility,
            authority,
            id: SpawnId::Allocate,
        };
        let vision = VisionContext {
            kind: VisionType::MEET,
            param: 0,
        };
        spawn_entities(&mut self.world, vec![(target, spec)], vision).unwrap()[0]
    }

    pub fn invoke(&mut self, uid: Uid, msg: CombatInvocationsNotify) {
        let ctx = HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: ClientSeq(1),
        };
        crate::invoke::on_combat_invocations(&mut self.world, &ctx, msg);
    }

    /// One entity move with motion state `state`, sent by `uid` at scene time 0.
    pub fn walk(&mut self, uid: Uid, entity: Entity, pos: Vec3, state: MotionState) {
        let id = self.world.get::<InScene>(entity).unwrap().id.raw();
        let motion_info = MotionInfo {
            pos: Some(to_vector(pos)),
            rot: Some(to_vector(Vec3::new(0.0, 90.0, 0.0))),
            state,
            ..MotionInfo::default()
        };
        let entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: id,
                motion_info: Some(motion_info),
                reliable_seq: 9,
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };
        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };
        self.invoke(uid, msg);
    }

    /// Takes the messages of kind `M` pushed so far; other kinds wait for their own call.
    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);
        let (wanted, rest) = std::mem::take(&mut self.unread)
            .into_iter()
            .partition(|entry| entry.packet.kind() == M::KIND);
        self.unread = rest;
        wanted
            .into_iter()
            .map(|entry: Outbound| {
                let message = M::try_from(entry.packet).unwrap_or_else(|_| unreachable!());
                (entry.to, message)
            })
            .collect()
    }

    /// Drops everything pushed so far, read or not.
    pub fn clear_sent(&mut self) {
        self.world.resource_mut::<Outbox>().take();
        self.unread.clear();
    }

    pub fn tick(&mut self) {
        self.tick.run(&mut self.world);
    }

    pub fn settle(&mut self) {
        let routes = self.registry.routes();
        settle(
            &mut self.world,
            routes,
            &mut self.react,
            SettleLimits::default(),
        );
    }

    pub fn events<E: Event + Clone>(&self) -> Vec<E> {
        self.world
            .get_resource::<Recorded<E>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn save(&mut self, player: Entity) -> SaveEnvelope {
        snapshot(&mut self.world, self.registry.persist(), player)
            .unwrap()
            .envelope
    }

    pub fn restore(&self, uid: Uid, envelope: &SaveEnvelope) -> Restored {
        let (mut world, _, _) = new_world(&self.registry);
        let player = restore_player(
            &mut world,
            self.registry.persist(),
            uid,
            envelope,
            WorldRole::Owner,
        )
        .unwrap();
        Restored { world, player }
    }
}
