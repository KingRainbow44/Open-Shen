//! Ignored by default: what co-op inputs and a guest's leave and rejoin cost, on the real pack.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use open_shen_bootstrap::{LogFormat, LoggingConfig, init_logging};
use open_shen_ecs::convert::to_vector;
use open_shen_ecs::prelude::{PlayerIndex, World};
use open_shen_player_core::basic::open_state;
use open_shen_player_quest::state::QuestBook;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::animator_parameter_value_info::ParaVal;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    AbilityInvocationsNotify, AbilityInvokeEntry, AbilityInvokeEntryHead,
    AbilityMetaModifierDurabilityChange, AiSyncInfo, AnimatorParameterValueInfo,
    ChangeWorldToSingleModeReq, CombatInvocationsNotify, CombatInvokeEntry, EntityAiSyncNotify,
    EntityClientData, EntityMoveInfo, EvtAnimatorParameterInfo, EvtAnimatorStateChangedInfo,
    ForwardType, MotionInfo, MotionState, MpSettingType, PingReq, PlayerApplyEnterMpReq,
    PlayerLoginReq, QueryPathReq, SetEntityClientDataNotify,
};
use open_shen_proto::{MessageKind, Packet};
use open_shen_resources::ResourcesConfig;
use open_shen_transport::tunnel::{ClientSeq, OutFrame};
use open_shen_types::{EntityCategory, SceneId, Uid, UnixMillis, Vec3};
use open_shen_world_scene::authority::{Authority, AuthorityRule, refresh_authority};
use open_shen_world_scene::enter::{TransferDest, TransferReason, TransferStart, begin_transfer};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::peer::uid_of_peer;
use open_shen_world_scene::team::current_avatar;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::WorldHandle;
use super::testing::Harness;
use crate::GameSections;
use crate::config::LoginSaveConfig;
use crate::coop::judge::OPEN_STATE_MULTIPLAYER;
use crate::coop::testing::{Coop, GUEST, HOST, host_entry};
use crate::preset::WorldPreset;

/// A hilichurl camp in Mondstadt, where a slow co-op session was seen.
const CAMP: Vec3 = Vec3::new(1955.9, 210.3, -903.7);
/// Lumine: the fixture's test hero is not in the 7.2 pack.
const HERO: u32 = 10000007;
const BIG_WORLD: SceneId = SceneId(3);
const HOST_SESSION: u32 = 7;
/// The guest's session in its own world, before it joins the host's on `GUEST_SESSION`.
const GUEST_HOME_SESSION: u32 = 8;
const GUEST_SESSION: u32 = 9;
/// Below the 1024 inbox, so a burst never trips the full-inbox kick.
const IN_FLIGHT: u64 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    MonsterMove,
    MonsterParameter,
    MonsterState,
    AvatarMove,
    AbilitySite,
    AbilityDurability,
    AbilityForward,
    AiSync,
    QueryPath,
    ClientData,
    Ping,
}

impl Input {
    const ALL: [Self; 11] = [
        Self::MonsterMove,
        Self::MonsterParameter,
        Self::MonsterState,
        Self::AvatarMove,
        Self::AbilitySite,
        Self::AbilityDurability,
        Self::AbilityForward,
        Self::AiSync,
        Self::QueryPath,
        Self::ClientData,
        Self::Ping,
    ];
}

/// One second of a two-player session at a camp, per sender and kind: about 76 inputs.
const HOST_MIX: &[(Input, u32)] = &[
    (Input::MonsterParameter, 22),
    (Input::MonsterMove, 12),
    (Input::AvatarMove, 5),
    (Input::MonsterState, 2),
    (Input::AbilitySite, 1),
    (Input::AbilityForward, 1),
    (Input::QueryPath, 1),
    (Input::ClientData, 1),
    (Input::AiSync, 1),
    (Input::Ping, 1),
];
const GUEST_MIX: &[(Input, u32)] = &[
    (Input::AvatarMove, 5),
    (Input::MonsterMove, 4),
    (Input::MonsterParameter, 5),
    (Input::MonsterState, 2),
    (Input::AbilitySite, 5),
    (Input::AbilityDurability, 3),
    (Input::AbilityForward, 2),
    (Input::QueryPath, 1),
    (Input::AiSync, 1),
    (Input::Ping, 1),
];

/// A sender's entity ids: its current avatar and the monsters it has authority over.
#[derive(Debug, Default)]
struct Actors {
    avatar: u32,
    monsters: Vec<u32>,
}

/// Builds each packet with fresh positions and sequence numbers, as a client would.
struct Script {
    host: Actors,
    guest: Actors,
    step: u32,
}

impl Script {
    fn packet(&mut self, input: Input, uid: Uid) -> Packet {
        self.step += 1;
        let step = self.step;
        let actors = if uid == HOST { &self.host } else { &self.guest };
        let monster = actors.monsters[step as usize % actors.monsters.len()];
        let wobble = (step % 17) as f32 * 0.1;
        let pos = to_vector(Vec3::new(CAMP.x + wobble, CAMP.y, CAMP.z - wobble));
        let combat = |combat_data| {
            let entry = CombatInvokeEntry {
                combat_data,
                forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
                ..CombatInvokeEntry::default()
            };
            CombatInvocationsNotify {
                invoke_list: vec![entry],
                ..CombatInvocationsNotify::default()
            }
            .into()
        };
        let moved = |entity_id| {
            CombatData::EntityMove(EntityMoveInfo {
                entity_id,
                motion_info: Some(MotionInfo {
                    pos: Some(pos.clone()),
                    rot: Some(to_vector(Vec3::new(0.0, 78.0, 0.0))),
                    speed: Some(to_vector(Vec3::new(0.3, 0.0, 0.06))),
                    state: MotionState::WALK,
                    ..MotionInfo::default()
                }),
                scene_time: step * 100,
                reliable_seq: step,
                ..EntityMoveInfo::default()
            })
        };
        let ability = |entry| {
            AbilityInvocationsNotify {
                invokes: vec![entry],
                ..AbilityInvocationsNotify::default()
            }
            .into()
        };
        match input {
            Input::MonsterMove => combat(moved(monster)),
            Input::AvatarMove => combat(moved(actors.avatar)),
            Input::MonsterParameter => combat(CombatData::AnimatorParameterChanged(
                EvtAnimatorParameterInfo {
                    entity_id: monster,
                    name_id: -1_738_486_318,
                    value: Some(AnimatorParameterValueInfo {
                        para_type: 3,
                        para_val: Some(ParaVal::IntVal(4)),
                        ..AnimatorParameterValueInfo::default()
                    }),
                    ..EvtAnimatorParameterInfo::default()
                },
            )),
            Input::MonsterState => combat(CombatData::AnimatorStateChanged(
                EvtAnimatorStateChangedInfo {
                    entity_id: monster,
                    pos: Some(pos),
                    to_state_hash: 1_234_567,
                    ..EvtAnimatorStateChangedInfo::default()
                },
            )),
            Input::AbilitySite => ability(AbilityInvokeEntry {
                head: Some(AbilityInvokeEntryHead {
                    modifier_config_local_id: 4,
                    instanced_modifier_id: 23,
                    instanced_ability_id: 22,
                    local_id: 100_899,
                    ..AbilityInvokeEntryHead::default()
                }),
                entity_id: actors.avatar,
                forward_type: ForwardType::ONLY_SERVER,
                ..AbilityInvokeEntry::default()
            }),
            Input::AbilityDurability => ability(AbilityInvokeEntry {
                head: Some(AbilityInvokeEntryHead {
                    modifier_config_local_id: 1,
                    instanced_modifier_id: 21,
                    ..AbilityInvokeEntryHead::default()
                }),
                ability_data: AbilityData::AbilityMetaModifierDurabilityChange(
                    AbilityMetaModifierDurabilityChange {
                        remain_durability: 6.25,
                        reduce_durability: 50.0,
                        ..AbilityMetaModifierDurabilityChange::default()
                    },
                ),
                entity_id: monster,
                forward_type: ForwardType::ONLY_SERVER,
                ..AbilityInvokeEntry::default()
            }),
            Input::AbilityForward => ability(AbilityInvokeEntry {
                head: Some(AbilityInvokeEntryHead {
                    target_id: monster,
                    instanced_modifier_id: 6,
                    instanced_ability_id: 22,
                    local_id: 100_010,
                    ..AbilityInvokeEntryHead::default()
                }),
                entity_id: actors.avatar,
                forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
                ..AbilityInvokeEntry::default()
            }),
            Input::AiSync => EntityAiSyncNotify {
                local_avatar_alerted_monster_list: vec![monster],
                info_list: vec![AiSyncInfo {
                    entity_id: monster,
                    has_path_to_target: true,
                    ..AiSyncInfo::default()
                }],
                ..EntityAiSyncNotify::default()
            }
            .into(),
            Input::QueryPath => QueryPathReq {
                source_pos: Some(pos.clone()),
                destination_pos: vec![pos],
                query_id: i32::try_from(step).unwrap_or_default(),
                scene_id: BIG_WORLD.0,
                ..QueryPathReq::default()
            }
            .into(),
            Input::ClientData => SetEntityClientDataNotify {
                entity_id: actors.avatar,
                entity_client_data: Some(EntityClientData::default()),
                ..SetEntityClientDataNotify::default()
            }
            .into(),
            Input::Ping => PingReq {
                seq: step,
                client_time: step,
                ..PingReq::default()
            }
            .into(),
        }
    }
}

fn session_of(uid: Uid) -> u32 {
    if uid == HOST {
        HOST_SESSION
    } else {
        GUEST_SESSION
    }
}

/// The bench's host and guest, each born fresh or loaded from a saved `player.blob`.
#[derive(Clone, Copy, Debug)]
struct Pair {
    host: Uid,
    guest: Uid,
}

/// `<uid>:<path>` in `var`: a `player.blob` row, which only loads under the uid it was saved for.
fn saved(var: &str) -> Option<(Uid, Vec<u8>)> {
    let value = std::env::var(var).ok()?;
    let (uid, path) = value.split_once(':').expect("a save is <uid>:<path>");
    let uid = Uid(uid.parse().expect("a save's uid is a number"));
    let blob = std::fs::read(path).expect("the save file reads");

    Some((uid, blob))
}

/// The stock game on the real pack, its clock at today's date, nobody logged in yet.
async fn coop_on(pack: std::path::PathBuf) -> Coop {
    let game: GameSections = toml::from_str("tunnel = { listen = \"mem\" }").unwrap();
    let resources = ResourcesConfig { path: pack };
    let (data, layouts, vision, scripts) = crate::load_pack(resources, &game).await.unwrap();
    let built = crate::GameBuilder::stock().assemble().unwrap();
    let preset = WorldPreset::new(&game, layouts, vision, scripts);
    #[cfg(feature = "feature-activity")]
    let preset = preset.with_activity_kinds(built.activity_kinds.clone());
    #[cfg(feature = "feature-exploration")]
    let preset = preset.with_death_zones(&data);
    let data = Arc::into_inner(data).expect("nothing else holds the fresh pack");
    let login_save = LoginSaveConfig::default();
    let harness = Harness::start(built.registry, login_save, data, preset, built.offline_ops).await;

    // The test clock starts in 1970; today's date keeps daily resets and calendars as served.
    let today = UnixMillis::now()
        .0
        .saturating_sub(harness.env.clock.now().0);
    harness
        .env
        .clock
        .set_offset_ms(i64::try_from(today).unwrap_or_default());

    Coop::launch_on(harness, false).await
}

/// The host and the guest in the host's world, both standing at `CAMP` with its monsters loaded.
async fn coop_at_camp(
    pack: std::path::PathBuf,
    saves: [Option<(Uid, Vec<u8>)>; 2],
) -> (Coop, Pair) {
    let mut coop = coop_on(pack).await;
    let [host, guest] = saves;
    let pair = Pair {
        host: host.as_ref().map_or(HOST, |(uid, _)| *uid),
        guest: guest.as_ref().map_or(GUEST, |(uid, _)| *uid),
    };
    log_in(
        &mut coop,
        HOST_SESSION,
        pair.host,
        host.map(|(_, blob)| blob),
    )
    .await;
    log_in(
        &mut coop,
        GUEST_HOME_SESSION,
        pair.guest,
        guest.map(|(_, blob)| blob),
    )
    .await;
    coop.mp_setting(pair.host, MpSettingType::ENTER_FREELY)
        .await;
    join(&mut coop, pair, GUEST_HOME_SESSION).await;
    for (uid, session) in [(pair.host, HOST_SESSION), (pair.guest, GUEST_SESSION)] {
        let token = coop.on(uid, move |world| teleport(world, uid)).await;
        coop.enter(session, token).await;
    }

    (coop, pair)
}

/// Loaded from `blob` when one is given, else born; either way open for co-op.
async fn log_in(coop: &mut Coop, session: u32, uid: Uid, blob: Option<Vec<u8>>) {
    let Some(blob) = blob else {
        coop.born_as(session, uid, HERO).await;
        coop.on(uid, move |world| open_coop(world, uid, Prologue::Drop))
            .await;
        return;
    };

    coop.gate(session)
        .open_login(session, uid.0, u64::from(session));
    let login = PlayerLoginReq {
        client_token: session,
        ..PlayerLoginReq::default()
    };
    coop.gate(session).send_packet(session, login.into(), 1);
    coop.harness.node.commit().await;
    coop.harness.answer_load(Some(blob), 1).await;
    let packets = coop.logged_in(session).await;
    coop.placed(session, &packets).await;
    coop.on(uid, move |world| open_coop(world, uid, Prologue::Keep))
        .await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prologue {
    Keep,
    Drop,
}

/// A fresh player is not open for co-op yet: its prologue quests block it and its level is low.
fn open_coop(world: &mut World, uid: Uid, prologue: Prologue) {
    let player = world.resource::<PlayerIndex>().get(uid).unwrap();
    if prologue == Prologue::Drop {
        world.entity_mut(player).insert(QuestBook::default());
    }
    open_state::set(world, player, OPEN_STATE_MULTIPLAYER, 1);
}

fn teleport(world: &mut World, uid: Uid) -> u32 {
    let player = world.resource::<PlayerIndex>().get(uid).unwrap();
    let dest = TransferDest::Pos {
        scene_id: BIG_WORLD,
        pos: CAMP,
        rot: None,
    };
    match begin_transfer(world, player, dest, TransferReason::Gm).unwrap() {
        TransferStart::Started(token) => token.0,
        TransferStart::OtherWorld => panic!("the camp is in the host's own scene"),
    }
}

/// Each player's avatar and the ids of the monsters each has authority over.
fn actors(world: &mut World) -> (Actors, Actors) {
    let (mut host, mut guest) = (Actors::default(), Actors::default());
    for (uid, actors) in [(HOST, &mut host), (GUEST, &mut guest)] {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        let avatar = current_avatar(world, player).unwrap();
        actors.avatar = world.get::<InScene>(avatar).unwrap().id.raw();
    }

    let mut monsters = world.query::<(&InScene, &EntityKind, &Authority)>();
    let owned: Vec<(u32, Option<Uid>)> = monsters
        .iter(world)
        .filter(|(_, kind, _)| kind.0 == EntityCategory::Monster)
        .map(|(in_scene, _, authority)| (in_scene.id.raw(), uid_of_peer(world, authority.0)))
        .collect();
    for (id, owner) in owned {
        match owner {
            Some(uid) if uid == GUEST => guest.monsters.push(id),
            _ => host.monsters.push(id),
        }
    }

    (host, guest)
}

/// Counts every frame the world sends, so the gate end never backs up.
fn drain(coop: &mut Coop) -> Arc<AtomicU64> {
    let (_, idle) = mpsc::channel(1);
    let mut events = std::mem::replace(&mut coop.harness.gate.events, idle);
    let frames = Arc::new(AtomicU64::default());
    let counted = frames.clone();
    tokio::spawn(async move {
        while events.recv().await.is_some() {
            counted.fetch_add(1, Ordering::Relaxed);
        }
    });
    frames
}

async fn handled(world: &WorldHandle) -> u64 {
    world.run(|cx| cx.stats().inputs).await.unwrap()
}

/// Sends `inputs` in order, never more than `IN_FLIGHT` ahead; the wall time until all are handled.
async fn run(coop: &Coop, script: &mut Script, inputs: &[(Input, Uid)]) -> Duration {
    let world = coop.world(HOST);
    let base = handled(&world).await;
    let started = Instant::now();
    let mut sent = 0;
    for chunk in inputs.chunks(50) {
        while sent > handled(&world).await - base + IN_FLIGHT {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        for &(input, uid) in chunk {
            let packet = script.packet(input, uid);
            let frame = OutFrame::encode(&packet, ClientSeq(script.step));
            coop.harness.gate.send(session_of(uid), &[frame]);
        }
        sent += chunk.len() as u64;
    }
    while handled(&world).await - base < sent {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    started.elapsed()
}

/// The mean of `runs` authority refreshes, the tick's step that grows with the loaded entities.
async fn authority_cost(world: &WorldHandle, runs: u32) -> (Duration, usize) {
    let cost = world.run(move |cx| {
        let started = Instant::now();
        for _ in 0..runs {
            refresh_authority(cx.world);
        }
        let ruled = cx.world.query::<&AuthorityRule>().iter(cx.world).count();

        (started.elapsed() / runs, ruled)
    });

    cost.await.unwrap()
}

fn mixed(rounds: usize) -> Vec<(Input, Uid)> {
    let mut inputs = Vec::new();
    for _ in 0..rounds {
        let host = HOST_MIX.iter().map(|&(input, count)| (input, count, HOST));
        let guest = GUEST_MIX
            .iter()
            .map(|&(input, count)| (input, count, GUEST));
        for (input, count, uid) in host.chain(guest) {
            inputs.extend((0..count).map(|_| (input, uid)));
        }
    }

    inputs
}

fn per_input(elapsed: Duration, count: usize) -> String {
    let count = count as f64;
    let micros = elapsed.as_secs_f64() * 1e6 / count;
    format!(
        "{micros:8.0} us/input, {:6.0} inputs/s",
        count / elapsed.as_secs_f64()
    )
}

/// The actors once the camp's monsters have loaded; a guest owning none sends the host's.
async fn actors_at_camp(world: &WorldHandle) -> Script {
    let mut found = (Actors::default(), Actors::default());
    for _ in 0..100 {
        found = world.run(|cx| actors(cx.world)).await.unwrap();
        if !found.0.monsters.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let (host, mut guest) = found;
    assert!(!host.monsters.is_empty(), "no monster loaded near the camp");
    if guest.monsters.is_empty() {
        guest.monsters.clone_from(&host.monsters);
    }

    Script {
        host,
        guest,
        step: 0,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs OPEN_SHEN_TEST_PACK and minutes; run with --ignored --nocapture"]
async fn coop_inputs_near_a_monster_camp_cost_the_host_world() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };
    let (mut coop, _) = coop_at_camp(pack.into(), [None, None]).await;
    let frames = drain(&mut coop);
    let world = coop.world(HOST);
    let mut script = actors_at_camp(&world).await;
    run(&coop, &mut script, &mixed(3)).await;

    let inputs = mixed(20);
    let elapsed = run(&coop, &mut script, &inputs).await;
    let frames = frames.load(Ordering::Relaxed);
    eprintln!(
        "mixed:              {} ({frames} frames)",
        per_input(elapsed, inputs.len())
    );

    let (refresh, ruled) = authority_cost(&world, 20).await;
    eprintln!("authority refresh:  {refresh:?} over {ruled} entities");

    for input in Input::ALL {
        for uid in [HOST, GUEST] {
            let inputs = vec![(input, uid); 200];
            let elapsed = run(&coop, &mut script, &inputs).await;
            let (kind, sender) = (
                format!("{input:?}"),
                if uid == HOST { "host" } else { "guest" },
            );
            eprintln!(
                "{kind:<18} {sender:>5}: {}",
                per_input(elapsed, inputs.len())
            );
        }
    }

    coop.shutdown().await;
}

/// The mixed inputs' cost, then the ticks and timers of `idle` with no input, per second.
async fn pace(coop: &Coop, script: &mut Script, label: &str, idle: Duration) {
    let world = coop.world(HOST);
    let inputs = mixed(20);
    let elapsed = run(coop, script, &inputs).await;
    let before = world.run(|cx| cx.stats().clone()).await.unwrap();
    tokio::time::sleep(idle).await;
    let after = world.run(|cx| cx.stats().clone()).await.unwrap();
    let secs = idle.as_secs_f64();
    let ticks = (after.ticks - before.ticks) as f64 / secs;
    let timers = (after.timers_fired - before.timers_fired) as f64 / secs;
    eprintln!(
        "{label:<8} {}, {ticks:5.1} ticks/s, {timers:7.1} timers/s",
        per_input(elapsed, inputs.len())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs OPEN_SHEN_TEST_PACK and minutes; run with --ignored --nocapture"]
async fn coop_inputs_near_a_camp_cost_the_same_after_a_clock_shift_and_reset() {
    const SHIFT_MS: i64 = 8 * 3_600_000;

    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };
    let (mut coop, _) = coop_at_camp(pack.into(), [None, None]).await;
    let _frames = drain(&mut coop);
    let world = coop.world(HOST);
    let mut script = actors_at_camp(&world).await;
    run(&coop, &mut script, &mixed(3)).await;
    let clock = coop.harness.env.clock.clone();
    let today = clock.offset_ms();

    pace(&coop, &mut script, "before", Duration::from_secs(5)).await;
    clock.set_offset_ms(today + SHIFT_MS);
    pace(&coop, &mut script, "shifted", Duration::from_secs(15)).await;
    clock.set_offset_ms(today);
    for label in ["reset", "+20s", "+40s", "+60s"] {
        pace(&coop, &mut script, label, Duration::from_secs(10)).await;
    }

    coop.shutdown().await;
}

const PROBE_EVERY: Duration = Duration::from_millis(2);
const SETTLE_IN: Duration = Duration::from_secs(3);

/// The slowest answer of the host world to a call queued every `PROBE_EVERY`, as an input waits.
struct Stall {
    worst: Arc<Mutex<Duration>>,
    probe: JoinHandle<()>,
}

impl Stall {
    fn watch(world: WorldHandle) -> Self {
        let worst = Arc::new(Mutex::new(Duration::ZERO));
        let seen = worst.clone();
        let probe = tokio::spawn(async move {
            loop {
                let sent = Instant::now();
                if world.run(|_| ()).await.is_err() {
                    return;
                }
                record(&seen, sent.elapsed());
                tokio::time::sleep(PROBE_EVERY).await;
            }
        });

        Self { worst, probe }
    }

    fn take(&self) -> Duration {
        std::mem::take(&mut *self.worst.lock().unwrap())
    }
}

fn record(worst: &Mutex<Duration>, waited: Duration) {
    let mut worst = worst.lock().unwrap();
    *worst = (*worst).max(waited);
}

impl Drop for Stall {
    fn drop(&mut self) {
        self.probe.abort();
    }
}

/// The guest on `session` in the host's world goes home and is placed there; its new session.
async fn leave(coop: &mut Coop, guest: Uid, session: u32) -> u32 {
    let quit = ChangeWorldToSingleModeReq::default();
    coop.gate(session).send_packet(session, quit.into(), 10);
    let (target, blob, version) = coop.transferred(session, guest).await;
    let home = session + 1;
    let packets = coop.arrive(home, guest, target, (blob, version)).await;
    coop.placed(home, &packets).await;

    home
}

/// The guest on `session` in its own world joins the host's; its session there.
async fn join(coop: &mut Coop, pair: Pair, session: u32) -> u32 {
    let apply = PlayerApplyEnterMpReq {
        target_uid: pair.host.0,
        ..PlayerApplyEnterMpReq::default()
    };
    let last = MessageKind::PlayerApplyEnterMpRsp;
    coop.request(session, apply.into(), last).await;
    coop.next(session, MessageKind::PlayerApplyEnterMpResultNotify)
        .await;
    coop.join_scene(session, pair.host).await;
    let (target, blob, version) = coop.transferred(session, pair.guest).await;
    let there = session + 1;
    let packets = coop
        .arrive(there, pair.guest, target, (blob, version))
        .await;
    coop.placed(there, &packets).await;

    let token = coop.on(pair.host, |world| {
        host_entry(world).map(|entering| entering.token.0)
    });
    if let Some(token) = token.await {
        coop.enter(HOST_SESSION, token).await;
    }

    there
}

/// Until only the host's world is left, as the guest's own unloads while the guest stays away.
async fn guest_world_unloaded(coop: &Coop) {
    while coop.harness.env.directory.len() > 1 {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs OPEN_SHEN_TEST_PACK and minutes; run with --ignored --nocapture"]
async fn a_guest_leaving_and_rejoining_three_times_stalls_neither_world() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };
    let level = [
        "warn",
        "open_shen_game::login::enter=debug",
        "open_shen_game::save=debug",
        "open_shen_ecs::plugin=debug",
    ]
    .join(",");
    let logging = LoggingConfig {
        level,
        format: LogFormat::Text,
    };
    let _log = init_logging(&logging).unwrap();
    let saves = [
        saved("OPEN_SHEN_TEST_HOST_SAVE"),
        saved("OPEN_SHEN_TEST_GUEST_SAVE"),
    ];
    let (mut coop, pair) = coop_at_camp(pack.into(), saves).await;
    // The camp's groups load over the next ticks; cycle 1 would count them as the leave's.
    tokio::time::sleep(SETTLE_IN).await;
    let stall = Stall::watch(coop.world(pair.host));
    let mut session = GUEST_SESSION;
    for cycle in 1..=3 {
        guest_world_unloaded(&coop).await;
        stall.take();
        let started = Instant::now();
        session = leave(&mut coop, pair.guest, session).await;
        let (home, left) = (started.elapsed(), stall.take());

        let started = Instant::now();
        session = join(&mut coop, pair, session).await;
        let (there, joined) = (started.elapsed(), stall.take());
        eprintln!(
            "cycle {cycle}: leave {home:?} (host stalled {left:?}), rejoin {there:?} (host stalled {joined:?})"
        );
    }

    drop(stall);
    coop.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs OPEN_SHEN_TEST_PACK and minutes; run with --ignored --nocapture"]
async fn a_saved_player_logging_in_to_its_own_world_logs_its_phase_times() {
    let (Some(pack), Some((uid, blob))) = (
        std::env::var_os("OPEN_SHEN_TEST_PACK"),
        saved("OPEN_SHEN_TEST_GUEST_SAVE"),
    ) else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK or OPEN_SHEN_TEST_GUEST_SAVE is unset");
        return;
    };
    let level = [
        "warn",
        "open_shen_game::login::enter=debug",
        "open_shen_ecs::plugin=debug",
    ]
    .join(",");
    let logging = LoggingConfig {
        level,
        format: LogFormat::Text,
    };
    let _log = init_logging(&logging).unwrap();
    let mut coop = coop_on(pack.into()).await;

    // A running server has worked out 058's startabilities before any guest comes home.
    log_in(&mut coop, HOST_SESSION, HOST, None).await;
    log_in(&mut coop, GUEST_HOME_SESSION, uid, Some(blob)).await;

    coop.shutdown().await;
}
