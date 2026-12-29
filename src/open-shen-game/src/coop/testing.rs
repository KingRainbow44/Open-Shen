//! Test-only worlds for the co-op checks: players placed in a scene kind without a client.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use open_shen_ecs::prelude::{
    Entity, Event, GameData, Outbox, PLUGIN_API, PlayerIndex, Plugin, Recipient, Registrar,
    Registry, Resource, SaveEnvelope, SettleLimits, World, WorldInit, WorldKind, WorldRole, settle,
};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_quest::exec::state::ExecState;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneReadyReq, EnterType, JoinPlayerSceneReq, MpSettingType,
    PlayerApplyEnterMpReq, PlayerLoginReq, PostEnterSceneReq, SceneInitFinishReq,
    SetPlayerBornDataReq, VisionType, WorldDataNotify, prop_value,
};
use open_shen_proto::{MessageKind, Packet};
use open_shen_resources::{
    AvatarTables, OpenStateRow, SceneMpType, ScenePoints, SceneRow, SceneTables, Table,
};
use open_shen_transport::proto::{
    LocatePlayersReq, LocatePlayersRsp, PlayerLocation as Located, PlayerPresence, SavePlayerRsp,
    SaveResult, TransferTarget, TunnelSessionOpen,
};
use open_shen_transport::tunnel::TunnelEvent;
use open_shen_types::Retcode;
use open_shen_types::{DungeonId, SceneId, SceneType, Uid, UnixMillis, Vec3};
use open_shen_world_dungeon::def::DungeonKind;
use open_shen_world_dungeon::{DungeonDef, DungeonScene};
use open_shen_world_scene::enter::{
    Destination, EnterState, EnterToken, Entering, Origin, SameScene, ScenePresence, TransferReason,
};
use open_shen_world_scene::entity::VisionContext;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::scene::get_or_spawn_scene_of_kind;
use open_shen_world_scene::world::{WORLD_PROP_IS_MP, WorldState};
use tokio::task::JoinHandle;

use super::judge::OPEN_STATE_MULTIPLAYER;
use super::{CoopService, PlayerJoinedWorld, PlayerLeftWorld};
use crate::login::LoginService;
use crate::login::born::tests as born;
use crate::runtime::testing::{GAME, Harness, LEVEL, fixture_pack, scene_three_preset};
use crate::runtime::testing::{Gate, Peer};
use crate::runtime::{RuntimeEnv, WorldHandle};

pub(crate) const HOST: Uid = Uid(20001);
pub(crate) const GUEST: Uid = Uid(30001);
pub(crate) const NOW: UnixMillis = UnixMillis(1_000_000);

/// Every event `E` the world settled, in order.
#[derive(Resource)]
struct Recorded<E: Send + Sync + 'static>(Vec<E>);

fn record<E: Event + Clone>(world: &mut World, event: &E) {
    match world.get_resource_mut::<Recorded<E>>() {
        Some(mut recorded) => recorded.0.push(event.clone()),
        None => world.insert_resource(Recorded(vec![event.clone()])),
    }
}

const RECORDER: Plugin = Plugin {
    name: "coop-recorder",
    api: PLUGIN_API,
    build: |r| {
        r.on_event(record::<PlayerJoinedWorld>);
        r.on_event(record::<PlayerLeftWorld>);
    },
};

/// The game's own plugins with the core pair, as a stock build registers them, and a recorder.
pub(crate) fn owned_registry() -> Registry {
    let mut registrar = Registrar::new();
    add_game(&mut registrar);

    registrar.finish().unwrap()
}

pub(crate) fn add_game(registrar: &mut Registrar) {
    registrar.add(crate::login::plugin());
    registrar.add(super::plugin());
    registrar.add(crate::seam::PLUGIN);
    registrar.add(RECORDER);
    registrar.persist(LEVEL);
}

pub(crate) fn registry() -> Arc<Registry> {
    Arc::new(owned_registry())
}

/// `owner`'s big world over the fixture pack with scene 3 laid out, its clock at `NOW`.
pub(crate) fn world(registry: &Arc<Registry>, owner: Uid) -> World {
    let init = WorldInit {
        owner,
        kind: WorldKind::Big,
        seed: 1,
        data: Arc::new(fixture_pack()),
        now: NOW,
    };
    let preset = scene_three_preset("");

    registry
        .new_world(&init, &|world| preset.insert(world))
        .world
}

/// A restored player standing in a scene of `kind`: scene 3 for a big world, else a dungeon.
pub(crate) fn player(world: &mut World, registry: &Registry, uid: Uid, kind: SceneKind) -> Entity {
    let owner = world.resource::<WorldState>().owner;
    let role = if owner == uid {
        WorldRole::Owner
    } else {
        WorldRole::Guest
    };

    let envelope = SaveEnvelope::default();
    let player = registry
        .restore_player(world, uid, &envelope, role)
        .unwrap();

    let (scene_id, scene) = match kind {
        SceneKind::BigWorld => {
            let scene = get_or_spawn_scene_of_kind(world, SceneId(3), kind).unwrap();
            (SceneId(3), scene)
        }
        _ => (SceneId(1001), Entity::PLACEHOLDER),
    };

    let presence = ScenePresence { scene, scene_id, kind };
    let mut entity = world.entity_mut(player);
    entity.insert(presence);
    if !entity.contains::<PlayerLocation>() {
        entity.insert(PlayerLocation::default());
    }

    player
}

/// Fills `player`'s social cache with `uids` as its blacklist, as multi's record does.
#[cfg(feature = "feature-social")]
pub(crate) fn block(world: &mut World, player: Entity, uids: &[u32]) {
    use open_shen_feature_social::call::{FriendRecord, SocialReply, SocialRequest};

    let record = FriendRecord {
        blacklist: uids.iter().copied().map(Uid).collect(),
        ..FriendRecord::default()
    };

    let fetch = SocialRequest::FetchRecord { generation: 0 };
    let reply = Ok(SocialReply::Record(record));
    open_shen_feature_social::call::on_social_reply(world, player, None, fetch, reply);
}

/// 7.2's closed co-op open state row, which the fixture pack lacks and so reads as open.
pub(crate) fn close_co_op(world: &mut World) {
    let closed = OpenStateRow {
        id: OPEN_STATE_MULTIPLAYER.0,
        ..OpenStateRow::default()
    };

    let avatars = AvatarTables {
        open_states: Table::from_rows("open states", vec![closed]).unwrap(),
        ..AvatarTables::default()
    };

    let mut pack = fixture_pack();
    pack.set_avatar(avatars);
    world.resource_mut::<GameData>().0 = Arc::new(pack);
}

/// Leaves `scene` as the pack's only one, with the points `file` holds.
pub(crate) fn lay_points(
    world: &mut World,
    scene: SceneId,
    scene_type: SceneType,
    file: ScenePoints,
) {
    let row = SceneRow { id: scene, scene_type, ..SceneRow::default() };

    let mut pack = fixture_pack();
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("scenes", vec![row]).unwrap(),
        points: [(scene, file)].into(),
        ..SceneTables::default()
    });
    world.resource_mut::<GameData>().0 = Arc::new(pack);
}

/// Stands `player` in a fresh instance of the fixture's dungeon 1 as a `kind` dungeon.
pub(crate) fn into_dungeon(world: &mut World, player: Entity, kind: DungeonKind) {
    let data = world.resource::<GameData>().clone();
    let mut def = DungeonDef::resolve(&data, DungeonId(1)).unwrap();
    def.kind = kind;
    let scene_id = def.scene_id;
    let scene = world.spawn(DungeonScene::new(def, HOST, None)).id();
    let presence = ScenePresence { scene, scene_id, kind: SceneKind::Dungeon };
    world.entity_mut(player).insert(presence);
}

pub(crate) const SINGLE_PLAYER_ROOM: SceneId = SceneId(1068);

/// Stands `player` in the pack's only scene, a big world one closed as `mp_type` says.
pub(crate) fn into_scene(world: &mut World, player: Entity, id: SceneId, mp_type: SceneMpType) {
    let row = SceneRow {
        id,
        scene_type: SceneType::World,
        mp_type,
        ..SceneRow::default()
    };

    let mut pack = fixture_pack();
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("scenes", vec![row]).unwrap(),
        ..SceneTables::default()
    });
    world.resource_mut::<GameData>().0 = Arc::new(pack);
    world.get_mut::<ScenePresence>(player).unwrap().scene_id = id;
}

pub(crate) const FIRMAMENT: SceneId = SceneId(103);

/// Stands `player` in the Firmament, closed to co-op until `open_firmament`.
pub(crate) fn into_firmament(world: &mut World, player: Entity) {
    into_scene(world, player, FIRMAMENT, SceneMpType::SingleUntilUnlocked);
}

pub(crate) fn open_firmament(world: &mut World, player: Entity) {
    world.entity_mut(player).insert(ExecState {
        co_op_scenes: BTreeSet::from([FIRMAMENT]),
        ..ExecState::default()
    });
}

pub(crate) const DUNGEON_SCENE: SceneId = SceneId(1001);

/// `player` notified of a transfer from scene 3 to `dest`, before its `EnterSceneReadyReq`.
pub(crate) fn bound_for(world: &mut World, player: Entity, dest: Destination) {
    let origin = Origin::InWorld {
        scene_id: SceneId(3),
        pos: Vec3::default(),
        same_scene: SameScene::No,
    };
    let vision = VisionContext { kind: VisionType::TRANSPORT, param: 0 };
    let entering = Entering {
        token: EnterToken(1000),
        state: EnterState::Notified,
        dest,
        reason: TransferReason::DungeonEnter,
        enter_type: EnterType::ENTER_DUNGEON,
        origin,
        vision,
    };

    world.entity_mut(player).insert(entering);
}

/// `bound_for` dungeon 1's scene.
pub(crate) fn bound_for_dungeon(world: &mut World, player: Entity) {
    let dest = Destination {
        scene_id: DUNGEON_SCENE,
        kind: SceneKind::Dungeon,
        pos: Vec3::default(),
        rot: Vec3::default(),
        dungeon: Some(DungeonId(1)),
    };
    bound_for(world, player, dest);
}

/// At `EnterSceneReadyReq` the player is in no scene until `SceneInitFinishReq`.
pub(crate) fn ready(world: &mut World, player: Entity) {
    world.get_mut::<Entering>(player).unwrap().state = EnterState::Ready;
    world.entity_mut(player).remove::<ScenePresence>();
}

/// An env over the fixture pack with scene 3 laid out, for worlds the directory starts.
pub(crate) fn env() -> RuntimeEnv {
    let mut env = crate::runtime::testing::env(owned_registry());
    env.data = Arc::new(fixture_pack());
    env.preset = Arc::new(scene_three_preset(""));

    env
}

pub(crate) fn set_mp_setting(world: &mut World, uid: Uid, setting: MpSettingType) {
    let player = world.resource::<PlayerIndex>().get(uid).unwrap();
    set_prop(
        world,
        player,
        PlayerProp::MpSettingType,
        i64::from(setting.0),
    );
}

/// Settles the world, then every `E` its signals raised so far.
pub(crate) fn emitted<E: Event + Clone>(world: &mut World, registry: &Registry) -> Vec<E> {
    let mut react = registry.build_react();
    settle(
        world,
        registry.routes(),
        &mut react,
        SettleLimits::default(),
    );

    world
        .get_resource::<Recorded<E>>()
        .map(|recorded| recorded.0.clone())
        .unwrap_or_default()
}

/// Takes every packet the world queued so far, with its recipient, in push order.
pub(crate) fn sent(world: &mut World) -> Vec<(Recipient, Packet)> {
    let outbox = world.resource_mut::<Outbox>().take();
    outbox
        .into_iter()
        .map(|outbound| (outbound.to, outbound.packet))
        .collect()
}

/// The multiplayer flag of each queued `WorldDataNotify`, with its recipient.
pub(crate) fn mp_flags(sent: &[(Recipient, Packet)]) -> Vec<(Recipient, Option<i64>)> {
    sent.iter()
        .filter_map(|(to, packet)| match packet {
            Packet::WorldDataNotify(notify) => Some((to.clone(), mp_flag(notify))),
            _ => None,
        })
        .collect()
}

fn mp_flag(notify: &WorldDataNotify) -> Option<i64> {
    match notify
        .world_prop_map
        .get(&WORLD_PROP_IS_MP)?
        .value
        .as_ref()?
    {
        prop_value::Value::Ival(flag) => Some(*flag),
        _ => None,
    }
}

/// The reason of the host's entry under way, if one is.
pub(crate) fn host_entering(world: &World) -> Option<TransferReason> {
    host_entry(world).map(|entering| entering.reason)
}

pub(crate) fn host_entry(world: &World) -> Option<&Entering> {
    let host = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(host)?;

    world.get::<Entering>(player)
}

/// Sessions from here on are the second game's, through its own gate.
pub(crate) const THERE: u32 = 100;
pub(crate) const PEER: u32 = 2;

/// Stock games with the co-op service and node's `player.locate`, for flows across worlds.
pub(crate) struct Coop {
    pub harness: Harness,
    pub peer: Option<Peer>,
    pub pending: Arc<Mutex<BTreeSet<u32>>>,
    services: Vec<CoopService>,
    locate: JoinHandle<()>,
}

impl Coop {
    pub(crate) async fn start() -> Self {
        Self::launch(false).await
    }

    /// Two games on one bus: sessions below `THERE` reach the first, the rest the second.
    pub(crate) async fn apart() -> Self {
        Self::launch(true).await
    }

    async fn launch(apart: bool) -> Self {
        Self::launch_on(born::stock_harness("").await, apart).await
    }

    /// `start` or `apart` over a harness the caller built, such as one on a real pack.
    pub(crate) async fn launch_on(harness: Harness, apart: bool) -> Self {
        let mut peer = None;
        if apart {
            let registry = crate::GameBuilder::stock().assemble().unwrap().registry;
            let world = (fixture_pack(), scene_three_preset(""));
            peer = Some(harness.peer(PEER, 3, registry, world).await);
        }

        let mut services = vec![super::start(&harness.env).await.unwrap()];
        let mut games = vec![(harness.env.login.clone(), GAME.get())];
        if let Some(peer) = &peer {
            services.push(super::start(&peer.env).await.unwrap());
            games.push((peer.env.login.clone(), PEER));
        }

        let pending = Arc::<Mutex<BTreeSet<u32>>>::default();
        let held = pending.clone();
        let locate = harness
            .serve_locate(move |req| locate(&games, &held.lock().unwrap(), req))
            .await;

        Self { harness, peer, pending, services, locate }
    }

    pub(crate) fn gate(&mut self, session: u32) -> &mut Gate {
        gate_of(&mut self.harness.gate, &mut self.peer, session)
    }

    /// The world holding `uid`, on whichever game it is.
    pub(crate) fn world(&self, uid: Uid) -> WorldHandle {
        let peer = self.peer.iter().map(|peer| &peer.env);
        std::iter::once(&self.harness.env)
            .chain(peer)
            .find_map(|env| env.login.locator.world_of(uid))
            .expect("the player is online")
    }

    /// The host on session 7, the guest on session 8, each alone in its own world.
    pub(crate) async fn pair(setting: MpSettingType) -> Self {
        let mut coop = Self::start().await;
        coop.born(7, HOST).await;
        coop.born(8, GUEST).await;
        coop.mp_setting(HOST, setting).await;

        coop
    }

    /// `pair` with the guest moved into the host's world and placed there on session 9.
    pub(crate) async fn joined() -> Self {
        let mut coop = Self::pair(MpSettingType::ENTER_FREELY).await;
        coop.join().await;

        coop
    }

    /// The guest of a `pair` that admits freely moved into the host's world, on session 9.
    pub(crate) async fn join(&mut self) {
        let apply = PlayerApplyEnterMpReq {
            target_uid: HOST.0,
            ..PlayerApplyEnterMpReq::default()
        };

        self.request(8, apply.into(), MessageKind::PlayerApplyEnterMpRsp)
            .await;
        self.next(8, MessageKind::PlayerApplyEnterMpResultNotify)
            .await;
        self.join_scene(8, HOST).await;
        let (target, blob, version) = self.transferred(8, GUEST).await;
        let packets = self.arrive(9, GUEST, target, (blob, version)).await;
        self.placed(9, &packets).await;
        let token = self.on(HOST, |world| {
            host_entry(world).map(|entering| entering.token.0)
        });

        let token = token.await;
        self.enter(7, token.expect("the host jumps in place")).await;
    }

    /// The guest's `JoinPlayerSceneReq` on `session` after its agreed result, and its retcode.
    pub(crate) async fn join_scene(&mut self, session: u32, host: Uid) -> i32 {
        let req = JoinPlayerSceneReq {
            target_uid: host.0,
            ..JoinPlayerSceneReq::default()
        };

        let last = MessageKind::JoinPlayerSceneRsp;
        let Packet::JoinPlayerSceneRsp(rsp) = self.request(session, req.into(), last).await else {
            unreachable!("request stops at the response");
        };

        rsp.retcode
    }

    /// A new player born and placed in its own world on `session`, with its saves left waiting.
    pub(crate) async fn born(&mut self, session: u32, uid: Uid) {
        self.born_as(session, uid, crate::login::born::tests::HERO)
            .await;
    }

    /// `born` with `avatar_id` as the hero, for a pack without the fixture's.
    pub(crate) async fn born_as(&mut self, session: u32, uid: Uid, avatar_id: u32) {
        self.gate(session)
            .open_login(session, uid.0, u64::from(session));
        let login = PlayerLoginReq { client_token: session, ..PlayerLoginReq::default() };
        self.gate(session).send_packet(session, login.into(), 1);
        self.harness.node.commit().await;
        self.harness.answer_load(None, 0).await;
        self.gate(session)
            .kinds_until(session, MessageKind::PlayerLoginRsp)
            .await;
        let born = SetPlayerBornDataReq {
            avatar_id,
            nick_name: format!("Player{}", uid.0),
            ..SetPlayerBornDataReq::default()
        };

        self.gate(session).send_packet(session, born.into(), 2);
        let last = MessageKind::SetPlayerBornDataRsp;
        let packets = self.gate(session).packets_until(session, last).await;
        self.placed(session, &packets).await;
    }

    /// The client's side of the scene entry in `packets`, up to `PostEnterSceneRsp`.
    pub(crate) async fn placed(&mut self, session: u32, packets: &[Packet]) {
        let token = packets
            .iter()
            .find_map(|packet| match packet {
                Packet::PlayerEnterSceneNotify(notify) => Some(notify.enter_scene_token),
                _ => None,
            })
            .expect("an entry to place");
        self.enter(session, token).await;
    }

    /// The client's side of the scene entry `token`, up to `PostEnterSceneRsp`.
    pub(crate) async fn enter(&mut self, session: u32, token: u32) {
        self.send_entry(session, token);

        let last = MessageKind::PostEnterSceneRsp;
        self.gate(session).packets_until(session, last).await;
    }

    pub(crate) fn send_entry(&mut self, session: u32, token: u32) {
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        self.gate(session).send_packet(session, ready.into(), 3);

        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        self.gate(session).send_packet(session, init.into(), 4);

        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        self.gate(session).send_packet(session, done.into(), 5);

        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        self.gate(session).send_packet(session, post.into(), 6);
    }

    /// Runs `f` on the world holding `uid`.
    pub(crate) async fn on<T: Send + 'static>(
        &self,
        uid: Uid,
        f: impl FnOnce(&mut World) -> T + Send + 'static,
    ) -> T {
        let world = self.world(uid);
        world.run(move |cx| f(cx.world)).await.unwrap()
    }

    pub(crate) async fn mp_setting(&self, uid: Uid, setting: MpSettingType) {
        self.on(uid, move |world| set_mp_setting(world, uid, setting))
            .await;
    }

    /// Sends `packet` on `session` and returns what came back up to and including `last`.
    pub(crate) async fn request(
        &mut self,
        session: u32,
        packet: Packet,
        last: MessageKind,
    ) -> Packet {
        self.gate(session).send_packet(session, packet, 10);
        self.next(session, last).await
    }

    /// The next `kind` reaching `session`, skipping everything else.
    pub(crate) async fn next(&mut self, session: u32, kind: MessageKind) -> Packet {
        let (_, packet, _) = self.gate(session).kinds_until(session, kind).await;
        packet
    }

    /// A second at a time so pings keep answering, `sleep` since `advance` outruns blocking seals.
    pub(crate) async fn pass(&self, secs: u64) {
        for _ in 0..secs {
            tokio::time::sleep(Duration::from_secs(1)).await;
            tokio::task::yield_now().await;
        }
    }

    /// None when no `kind` reaches `session` within a second.
    pub(crate) async fn none(&mut self, session: u32, kind: MessageKind) -> bool {
        let next = self.gate(session).kinds_until(session, kind);
        tokio::time::timeout(Duration::from_secs(1), next)
            .await
            .is_err()
    }

    /// Answers every save until the gate sees `session` transferred.
    ///
    /// Returns its target and `uid`'s blob.
    pub(crate) async fn transferred(
        &mut self,
        session: u32,
        uid: Uid,
    ) -> (TransferTarget, Vec<u8>, u32) {
        let mut saved = None;
        let dbgate = &mut self.harness.dbgate;
        let gate = gate_of(&mut self.harness.gate, &mut self.peer, session);
        loop {
            tokio::select! {
                request = dbgate.next_save() => {
                    let (saved_uid, version) = (request.message.uid, request.message.data_version);
                    let reply = SavePlayerRsp {
                        retcode: Retcode::SUCC.0,
                        result: SaveResult::WRITTEN,
                        stored_data_version: version,
                        ..SavePlayerRsp::default()
                    };

                    let blob = request.message.blob.clone();
                    request.reply(&reply).await.unwrap();
                    if saved_uid == uid.0 {
                        saved = Some((blob, version));
                    }
                }
                event = gate.next() => match event {
                    TunnelEvent::Transfer { session: moved, transfer } if moved.get() == session => {
                        let (blob, version) = saved.expect("a transfer follows the player's save");
                        return (transfer.target.unwrap(), blob, version);
                    }
                    TunnelEvent::Closed { session: closed, reason } if closed.get() == session => {
                        panic!("session {session} closed with {reason:?} instead of a transfer");
                    }
                    _ => {}
                },
            }
        }
    }

    /// The gate's side of a transfer: `session` opened on `target`, login replayed, blob loaded.
    pub(crate) async fn arrive(
        &mut self,
        session: u32,
        uid: Uid,
        target: TransferTarget,
        (blob, version): (Vec<u8>, u32),
    ) -> Vec<Packet> {
        let open = TunnelSessionOpen {
            uid: uid.0,
            account_id: uid.0,
            login_epoch: u64::from(session),
            transfer: Some(target),
            ..TunnelSessionOpen::default()
        };

        self.gate(session).open_with(session, &open, None);
        let login = PlayerLoginReq { client_token: session, ..PlayerLoginReq::default() };
        self.gate(session).send_packet(session, login.into(), 0);
        self.harness.node.commit().await;
        self.harness.answer_load(Some(blob), version).await;

        self.logged_in(session).await
    }

    /// A login of `uid` on `session` while it is still online here: a rebind, nothing loaded.
    pub(crate) async fn relogin(&mut self, session: u32, uid: Uid) -> Vec<Packet> {
        self.gate(session)
            .open_login(session, uid.0, u64::from(session));
        let login = PlayerLoginReq { client_token: session, ..PlayerLoginReq::default() };
        self.gate(session).send_packet(session, login.into(), 0);
        self.harness.node.commit().await;

        self.logged_in(session).await
    }

    /// What reaches `session` up to its `PlayerLoginRsp` and its `PlayerEnterSceneNotify`.
    pub(crate) async fn logged_in(&mut self, session: u32) -> Vec<Packet> {
        let last = MessageKind::PlayerLoginRsp;
        let mut packets = self.gate(session).packets_until(session, last).await;
        if !packets
            .iter()
            .any(|packet| matches!(packet, Packet::PlayerEnterSceneNotify(_)))
        {
            let last = MessageKind::PlayerEnterSceneNotify;
            packets.extend(self.gate(session).packets_until(session, last).await);
        }

        packets
    }

    pub(crate) async fn shutdown(self) {
        for service in self.services {
            service.stop().await;
        }

        self.locate.abort();
        if let Some(peer) = self.peer {
            peer.shutdown().await;
        }

        self.harness.shutdown().await;
    }
}

/// The login retcode, then the scene and reason of the entry, when `packets` hold both.
pub(crate) fn entered(packets: &[Packet]) -> Option<(i32, u32, u32)> {
    let retcode = packets.iter().find_map(|packet| match packet {
        Packet::PlayerLoginRsp(rsp) => Some(rsp.retcode),
        _ => None,
    })?;
    let (scene_id, reason) = packets.iter().find_map(|packet| match packet {
        Packet::PlayerEnterSceneNotify(notify) => Some((notify.scene_id, notify.enter_reason)),
        _ => None,
    })?;

    Some((retcode, scene_id, reason))
}

fn gate_of<'a>(here: &'a mut Gate, peer: &'a mut Option<Peer>, session: u32) -> &'a mut Gate {
    match peer {
        Some(peer) if session >= THERE => &mut peer.gate,
        _ => here,
    }
}

/// Online at the game whose locator holds the player, pending for those the test names.
fn locate(
    games: &[(Arc<LoginService>, u32)],
    pending: &BTreeSet<u32>,
    req: &LocatePlayersReq,
) -> LocatePlayersRsp {
    let mut players = Vec::new();
    for uid in &req.uids {
        let online = games
            .iter()
            .find(|(login, _)| login.locator.get(Uid(*uid)).is_some());
        let (presence, game_id) = match online {
            _ if pending.contains(uid) => (PlayerPresence::PENDING, GAME.get()),
            Some((_, game_id)) => (PlayerPresence::ONLINE, *game_id),
            None => continue,
        };

        players.push(Located { uid: *uid, presence, game_id, ..Located::default() });
    }

    LocatePlayersRsp {
        retcode: Retcode::SUCC.0,
        players,
        ..LocatePlayersRsp::default()
    }
}
