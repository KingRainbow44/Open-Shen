//! Ignored by default: what one co-op input costs the host world, on the real pack.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use open_shen_ecs::convert::to_vector;
use open_shen_ecs::prelude::{PlayerIndex, World};
use open_shen_player_core::basic::open_state;
use open_shen_player_quest::state::QuestBook;
use open_shen_proto::Packet;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::animator_parameter_value_info::ParaVal;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    AbilityInvocationsNotify, AbilityInvokeEntry, AbilityInvokeEntryHead,
    AbilityMetaModifierDurabilityChange, AiSyncInfo, AnimatorParameterValueInfo,
    CombatInvocationsNotify, CombatInvokeEntry, EntityAiSyncNotify, EntityClientData,
    EntityMoveInfo, EvtAnimatorParameterInfo, EvtAnimatorStateChangedInfo, ForwardType, MotionInfo,
    MotionState, MpSettingType, PingReq, QueryPathReq, SetEntityClientDataNotify,
};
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

use super::WorldHandle;
use super::testing::Harness;
use crate::GameSections;
use crate::config::LoginSaveConfig;
use crate::coop::judge::OPEN_STATE_MULTIPLAYER;
use crate::coop::testing::{Coop, GUEST, HOST};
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

/// The host and the guest in the host's world, both standing at `CAMP` with its monsters loaded.
async fn coop_at_camp(pack: std::path::PathBuf) -> Coop {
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
    let mut coop = Coop::launch_on(harness, false).await;
    coop.born_as(HOST_SESSION, HOST, HERO).await;
    coop.born_as(GUEST_HOME_SESSION, GUEST, HERO).await;
    for uid in [HOST, GUEST] {
        coop.on(uid, move |world| open_coop(world, uid)).await;
    }
    coop.mp_setting(HOST, MpSettingType::ENTER_FREELY).await;
    coop.join().await;
    for uid in [HOST, GUEST] {
        let token = coop.on(uid, move |world| teleport(world, uid)).await;
        coop.enter(session_of(uid), token).await;
    }

    coop
}

/// A fresh player is not open for co-op yet: its prologue quests block it and its level is low.
fn open_coop(world: &mut World, uid: Uid) {
    let player = world.resource::<PlayerIndex>().get(uid).unwrap();
    world.entity_mut(player).insert(QuestBook::default());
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
    let mut coop = coop_at_camp(pack.into()).await;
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
    let mut coop = coop_at_camp(pack.into()).await;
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
