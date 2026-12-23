//! One robot: logs in as a real client would, then runs its scenario until the swarm ends.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use open_shen_crypto::{ServerSeed, SessionSeed, session_pad};
use open_shen_proto::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tokio::sync::watch;
use tokio::time::{Duration, Instant, sleep_until};

use crate::codec::{CodecError, decode_server};
use crate::replay::client::{self, ClientError, GateSession};
use crate::swarm::packets::{self, Burst, Encoded, Position};
use crate::swarm::pings::{PingCounts, Pings};
use crate::swarm::plan::{Scenario, Slot};
use crate::swarm::stats::Histogram;

const PING_EVERY: Duration = Duration::from_secs(5);
const MOVE_EVERY: Duration = Duration::from_millis(100);
const HIT_EVERY: Duration = Duration::from_secs(1);
/// From the gate handshake to `EnterSceneDoneRsp`.
const ENTER_WAIT: Duration = Duration::from_secs(60);
/// Pings answer every 5 s, so this much silence is a dead session.
const SILENCE: Duration = Duration::from_secs(30);
const APPLY_RETRY: Duration = Duration::from_secs(5);
/// The longest a robot sleeps between looks at the stop flag.
const SLICE: Duration = Duration::from_millis(500);
/// For the gate's KCP ack of `PlayerLogoutReq`, not for a reply.
const LOGOUT_WAIT: Duration = Duration::from_secs(1);

/// What every robot of the process shares.
pub(crate) struct Shared {
    /// The client every robot logs in as.
    pub version: Version,
    pub http: reqwest::Client,
    pub sdk: String,
    pub region: String,
    pub prefix: String,
    pub password: String,
    pub start: Instant,
    pub end: Instant,
    pub kcp_tick: Duration,
    pub stop: AtomicBool,
    pub live: Live,
    /// The host's uid per co-op group, 0 until the host is in its world.
    pub hosts: HashMap<u32, watch::Sender<u32>>,
}

/// Running totals the timeline samples.
#[derive(Default)]
pub(crate) struct Live {
    pub online: AtomicU64,
    pub attempts: AtomicU64,
    pub failed: AtomicU64,
    pub swarm_failed: AtomicU64,
    pub sent: AtomicU64,
    pub received: AtomicU64,
    /// The lag probe's worst lateness, wakes and wakes past the limit since the last sample.
    pub lag_max_us: AtomicU64,
    pub lag_wakes: AtomicU64,
    pub lag_late: AtomicU64,
}

/// Counts the robot online while it lives.
struct Online<'a>(&'a Live);

impl<'a> Online<'a> {
    fn enter(live: &'a Live) -> Self {
        live.online.fetch_add(1, Ordering::Relaxed);
        Self(live)
    }
}

impl Drop for Online<'_> {
    fn drop(&mut self) {
        self.0.online.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stage {
    Sdk,
    Dispatch,
    Gate,
    Enter,
    Play,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Outcome {
    Finished,
    /// The run ended or was stopped before the robot's turn in the ramp.
    NotStarted,
    Failed {
        stage: Stage,
        error: String,
    },
    /// The robot's fault, not the region's: a socket it couldn't open, a body it couldn't encode.
    SwarmFailed {
        stage: Stage,
        error: String,
    },
    /// The gate closed the session, or it went silent.
    Kicked {
        stage: Stage,
        reason: String,
    },
    /// Still running when the grace after the end ran out.
    Aborted,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(crate) struct LoginTimes {
    pub sdk_us: u32,
    pub dispatch_us: u32,
    pub enter_us: u32,
}

impl LoginTimes {
    pub fn total_us(self) -> u32 {
        self.sdk_us
            .saturating_add(self.dispatch_us)
            .saturating_add(self.enter_us)
    }
}

#[derive(Debug)]
pub(crate) struct ClientReport {
    pub index: u32,
    pub scenario: Scenario,
    pub outcome: Outcome,
    pub login: Option<LoginTimes>,
    pub rtt: Histogram,
    pub pings: PingCounts,
    pub handshake_retries: u32,
    pub sent: u64,
    pub received: u64,
    pub online_s: f64,
    /// Fight only: hits sent on a monster.
    pub hits: u64,
    /// Co-op only: whether the guest reached the host's world, or the host saw its guests arrive.
    pub joined: bool,
}

impl ClientReport {
    pub fn new(slot: Slot, outcome: Outcome) -> Self {
        Self {
            index: slot.index,
            scenario: slot.scenario,
            outcome,
            login: None,
            rtt: Histogram::default(),
            pings: PingCounts::default(),
            handshake_retries: 0,
            sent: 0,
            received: 0,
            online_s: 0.0,
            hits: 0,
            joined: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum RobotError {
    #[error("{0}")]
    Client(#[from] ClientError),
    #[error("{0}")]
    Codec(#[from] CodecError),
    #[error("{kind} retcode {retcode}")]
    Refused { kind: String, retcode: i64 },
    #[error("no scene entry within {ENTER_WAIT:?}")]
    EnterTimeout,
    #[error("silent for {SILENCE:?}")]
    Silent,
    #[error("GetPlayerTokenRsp without a seed")]
    NoSeed,
}

impl RobotError {
    fn outcome(&self, stage: Stage) -> Outcome {
        match self {
            Self::Client(ClientError::Closed(reason)) => {
                Outcome::Kicked { stage, reason: reason.clone() }
            }
            Self::Silent => Outcome::Kicked { stage, reason: self.to_string() },
            Self::Client(ClientError::Io(_)) | Self::Codec(_) => {
                Outcome::SwarmFailed { stage, error: self.to_string() }
            }
            _ => Outcome::Failed { stage, error: self.to_string() },
        }
    }
}

/// Waits for the slot's turn, then logs in and plays until the swarm's end or its stop flag.
pub(crate) async fn run(slot: Slot, starts_at: Instant, shared: &Shared) -> ClientReport {
    sleep_until(starts_at).await;

    if shared.stop.load(Ordering::Relaxed) || Instant::now() >= shared.end {
        return ClientReport::new(slot, Outcome::NotStarted);
    }

    let mut report = ClientReport::new(slot, Outcome::Finished);
    shared.live.attempts.fetch_add(1, Ordering::Relaxed);
    if let Err(outcome) = login_and_play(slot, shared, &mut report).await {
        let live = &shared.live;
        let counter = match outcome {
            Outcome::SwarmFailed { .. } => &live.swarm_failed,
            _ => &live.failed,
        };
        counter.fetch_add(1, Ordering::Relaxed);
        report.outcome = outcome;
    }

    report
}

async fn login_and_play(
    slot: Slot,
    shared: &Shared,
    report: &mut ClientReport,
) -> Result<(), Outcome> {
    let mut times = LoginTimes::default();
    let username = format!("{}-{:06}", shared.prefix, slot.index);

    let started = Instant::now();
    let login = client::sdk_login(&shared.http, &shared.sdk, &username, &shared.password)
        .await
        .map_err(|error| RobotError::from(error).outcome(Stage::Sdk))?;
    times.sdk_us = micros(started.elapsed());

    let started = Instant::now();
    let region = client::query_region(&shared.http, &shared.sdk, &shared.region, shared.version)
        .await
        .map_err(|error| RobotError::from(error).outcome(Stage::Dispatch))?;
    times.dispatch_us = micros(started.elapsed());

    let started = Instant::now();
    let mut gate = GateSession::connect(region.gate, region.pad)
        .await
        .map_err(|error| RobotError::from(error).outcome(Stage::Gate))?;
    gate.set_tick(shared.kcp_tick);
    report.handshake_retries = gate.retries;

    let mut robot = Robot::new(slot, shared, gate);
    let entered = robot.enter(&login, &region.ticket).await;
    if let Err(error) = entered {
        robot.file(report);
        return Err(error.outcome(Stage::Enter));
    }

    times.enter_us = micros(started.elapsed());
    report.login = Some(times);

    let online = Online::enter(&shared.live);
    let in_world = Instant::now();
    let played = robot.play().await;
    report.online_s = in_world.elapsed().as_secs_f64();
    drop(online);

    let left = match played {
        Ok(()) => robot.log_out().await,
        Err(error) => Err(error),
    };

    robot.file(report);

    left.map_err(|error| error.outcome(Stage::Play))
}

fn micros(elapsed: Duration) -> u32 {
    u32::try_from(elapsed.as_micros()).unwrap_or(u32::MAX)
}

/// Where scene entry stands. Each step waits on the answer to the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Outside,
    Ready { token: u64 },
    InitFinish { token: u64 },
    Done { token: u64 },
    InScene,
}

struct Robot<'a> {
    version: Version,
    slot: Slot,
    shared: &'a Shared,
    gate: GateSession,
    uid: u32,
    entry: Entry,
    entered_at: Instant,
    origin: Position,
    avatar: Option<u32>,
    monsters: Vec<u32>,
    scene_id: u32,
    /// The client's request burst still goes out on the first scene entry.
    burst: bool,
    ping_seq: u32,
    pings: Pings,
    move_seq: u32,
    sent: u64,
    received: u64,
    last_frame: Instant,
    /// When a guest may apply to its host, None once it has applied.
    apply_at: Option<Instant>,
    joined: bool,
    hits: u64,
}

impl<'a> Robot<'a> {
    fn new(slot: Slot, shared: &'a Shared, gate: GateSession) -> Self {
        Self {
            version: shared.version,
            slot,
            shared,
            gate,
            uid: 0,
            entry: Entry::Outside,
            entered_at: Instant::now(),
            origin: Position::default(),
            avatar: None,
            monsters: Vec::new(),
            scene_id: 0,
            burst: true,
            ping_seq: 0,
            pings: Pings::default(),
            move_seq: 0,
            sent: 0,
            received: 0,
            last_frame: Instant::now(),
            apply_at: Some(Instant::now()),
            joined: false,
            hits: 0,
        }
    }

    /// Copies what the robot counted into its report.
    fn file(&mut self, report: &mut ClientReport) {
        self.pings.finish(Instant::now());
        report.rtt = std::mem::take(&mut self.pings.rtt);
        report.pings = self.pings.counts.clone();
        report.sent = self.sent;
        report.received = self.received;
        report.joined = self.joined;
        report.hits = self.hits;
    }

    /// A bare disconnect leaves the player held in the game for its reconnect grace.
    async fn log_out(&mut self) -> Result<(), RobotError> {
        self.send(packets::logout_req(self.version)?).await?;
        self.gate.wait_acked(Instant::now() + LOGOUT_WAIT).await?;
        self.gate.disconnect().await?;

        Ok(())
    }

    async fn send(&mut self, (cmd_id, body): Encoded) -> Result<(), RobotError> {
        self.gate.send(cmd_id, &body).await?;
        self.sent += 1;
        self.shared.live.sent.fetch_add(1, Ordering::Relaxed);

        Ok(())
    }

    /// Token, login and the first scene entry, answering the born screen on the way.
    async fn enter(&mut self, login: &client::Login, ticket: &str) -> Result<(), RobotError> {
        self.send(packets::token_req(self.version, login, ticket)?)
            .await?;

        let deadline = Instant::now() + ENTER_WAIT;
        let mut login_sent = false;
        while self.entry != Entry::InScene {
            if Instant::now() >= deadline {
                return Err(RobotError::EnterTimeout);
            }

            self.pump(Instant::now() + SLICE).await?;
            if self.uid != 0 && !login_sent {
                self.send(packets::login_req(self.version, login)?).await?;
                login_sent = true;
            }
        }

        Ok(())
    }

    /// Runs the scenario until the swarm's end, each action on a fixed schedule.
    async fn play(&mut self) -> Result<(), RobotError> {
        let now = Instant::now();
        let mut next_ping = now;
        let mut next_move = now + MOVE_EVERY;
        let mut next_hit = now + HIT_EVERY;
        let host = self.host_watch();

        if self.slot.scenario == Scenario::Coop4 {
            self.send(packets::open_coop_req(self.version)?).await?;
        }

        loop {
            let now = Instant::now();
            if now >= self.shared.end || self.shared.stop.load(Ordering::Relaxed) {
                return Ok(());
            }

            if now >= next_ping {
                self.ping(next_ping).await?;
                next_ping = next_due(next_ping, PING_EVERY, now);
            }

            let walking = matches!(self.slot.scenario, Scenario::Walk | Scenario::Fight);
            if walking && now >= next_move && self.entry == Entry::InScene {
                self.walk().await?;
                next_move = next_due(next_move, MOVE_EVERY, now);
            }

            if self.slot.scenario == Scenario::Fight && now >= next_hit {
                self.hit().await?;
                next_hit = next_due(next_hit, HIT_EVERY, now);
            }

            if let Some(host) = &host {
                self.apply_when_hosted(host).await?;
            }

            let mut until = next_ping.min(self.shared.end).min(now + SLICE);
            if walking {
                until = until.min(next_move);
            }
            self.pump(until).await?;
        }
    }

    /// The group's host uid watch for a guest, None for the host and every other scenario.
    fn host_watch(&self) -> Option<watch::Receiver<u32>> {
        let seat = self.slot.seat?;
        let host = self.shared.hosts.get(&seat.group)?;
        if seat.member == 0 {
            host.send_replace(self.uid);
            return None;
        }

        Some(host.subscribe())
    }

    /// A guest whose host never logs in stays in its own world and reports no join.
    async fn apply_when_hosted(&mut self, host: &watch::Receiver<u32>) -> Result<(), RobotError> {
        let host_uid = *host.borrow();
        let due = self.apply_at.is_some_and(|at| Instant::now() >= at);
        if !due || host_uid == 0 || self.joined {
            return Ok(());
        }

        self.apply_at = None;
        self.send(packets::apply_req(self.version, host_uid)?).await
    }

    /// Timed from `due`, so a robot that got round to it late still counts the wait.
    async fn ping(&mut self, due: Instant) -> Result<(), RobotError> {
        self.ping_seq += 1;
        let client_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.send(packets::ping_req(self.version, self.ping_seq, client_time)?)
            .await?;
        self.pings.sent(self.ping_seq, due);

        Ok(())
    }

    async fn walk(&mut self) -> Result<(), RobotError> {
        let Some(avatar) = self.avatar else {
            return Ok(());
        };

        self.move_seq += 1;
        let walked = self.entered_at.elapsed();
        self.send(packets::walk_union(
            self.version,
            avatar,
            self.origin,
            walked,
            self.move_seq,
        )?)
        .await
    }

    async fn hit(&mut self) -> Result<(), RobotError> {
        let (Some(avatar), Some(&monster)) = (self.avatar, self.monsters.first()) else {
            return Ok(());
        };
        self.send(packets::hit_union(self.version, avatar, monster)?)
            .await?;
        self.hits += 1;

        Ok(())
    }

    /// Reads the gate until frames arrive or `until`, and answers what the client would.
    async fn pump(&mut self, until: Instant) -> Result<(), RobotError> {
        let frames = self.gate.poll_some(until).await?;
        if frames.is_empty() {
            if self.last_frame.elapsed() > SILENCE {
                return Err(RobotError::Silent);
            }
            return Ok(());
        }

        self.last_frame = Instant::now();
        self.received += frames.len() as u64;
        self.shared
            .live
            .received
            .fetch_add(frames.len() as u64, Ordering::Relaxed);

        for frame in frames {
            // Most of what the gate sends needs no answer, so it is never decoded.
            let wanted = self
                .version
                .kind(frame.cmd_id)
                .is_some_and(|kind| answers(kind.name()));
            if !wanted {
                continue;
            }

            // Bodies the version's numbering can't decode carry nothing a robot answers.
            let Ok((kind, body)) = decode_server(self.version, frame.cmd_id, &frame.body) else {
                continue;
            };
            self.answer(&kind, &body).await?;
        }

        Ok(())
    }

    async fn answer(&mut self, kind: &str, body: &Json) -> Result<(), RobotError> {
        let retcode = body["retcode"].as_i64().unwrap_or_default();
        let login_step = matches!(
            kind,
            "GetPlayerTokenRsp"
                | "PlayerLoginRsp"
                | "EnterSceneReadyRsp"
                | "SceneInitFinishRsp"
                | "EnterSceneDoneRsp"
        );
        if login_step && retcode != 0 {
            return Err(RobotError::Refused { kind: kind.to_owned(), retcode });
        }

        if self.slot.seat.is_some() && in_co_op(self.uid, kind, body) {
            self.joined = true;
        }

        match kind {
            "GetPlayerTokenRsp" => {
                let seed = integer(&body["secret_key_seed"]).ok_or(RobotError::NoSeed)?;
                self.gate
                    .switch_to_session(session_pad(SessionSeed::plain(ServerSeed(seed))));
                self.uid = entity_id(&body["uid"]).unwrap_or_default();
            }
            "PlayerLoginRsp" if self.burst => self.send_burst(Burst::AfterLogin).await?,
            "DoSetPlayerBornDataNotify" => self.send(packets::born_req(self.version)?).await?,
            "PlayerEnterSceneNotify" => {
                let token = integer(&body["enter_scene_token"]).unwrap_or_default();
                self.scene_id = entity_id(&body["scene_id"]).unwrap_or_default();
                self.origin = Position::from_json(&body["pos"]);
                self.entry = Entry::Ready { token };
                self.send(packets::scene_step(
                    self.version,
                    "EnterSceneReadyReq",
                    token,
                )?)
                .await?;
            }
            "EnterSceneReadyRsp" => self.next_step(kind).await?,
            "SceneInitFinishRsp" => self.next_step(kind).await?,
            "EnterSceneDoneRsp" => self.next_step(kind).await?,
            "PingRsp" => {
                let seq = entity_id(&body["seq"]).unwrap_or_default();
                self.pings.answered(seq, Instant::now());
            }
            "SceneTeamUpdateNotify" => self.learn_avatar(body),
            "SceneEntityAppearNotify" => self.learn_monsters(body),
            "SceneEntityDisappearNotify" => {
                let gone: Vec<u64> = list(&body["entity_list"]).filter_map(integer).collect();
                self.monsters
                    .retain(|monster| !gone.contains(&u64::from(*monster)));
            }
            "PlayerApplyEnterMpNotify" => {
                let guest = integer(&body["src_player_info"]["uid"]).unwrap_or_default();
                self.send(packets::agree_req(self.version, guest)?).await?;
                self.joined = true;
            }
            "PlayerApplyEnterMpResultNotify" if body["is_agreed"].as_bool() == Some(true) => {
                let host = integer(&body["target_uid"]).unwrap_or_default();
                self.send(packets::join_req(self.version, host)?).await?;
                self.joined = true;
            }
            // The host may be busy admitting another guest, so a refused guest asks again.
            "PlayerApplyEnterMpResultNotify" => self.apply_at = Some(Instant::now() + APPLY_RETRY),
            "PlayerApplyEnterMpRsp" if retcode != 0 => {
                self.apply_at = Some(Instant::now() + APPLY_RETRY);
            }
            _ => {}
        }

        Ok(())
    }

    /// Sends the scene entry step that follows the answer `kind`.
    async fn next_step(&mut self, kind: &str) -> Result<(), RobotError> {
        let (token, entry, next) = match (self.entry, kind) {
            (Entry::Ready { token }, "EnterSceneReadyRsp") => {
                (token, Entry::InitFinish { token }, "SceneInitFinishReq")
            }
            (Entry::InitFinish { token }, "SceneInitFinishRsp") => {
                (token, Entry::Done { token }, "EnterSceneDoneReq")
            }
            (Entry::Done { token }, "EnterSceneDoneRsp") => {
                (token, Entry::InScene, "PostEnterSceneReq")
            }
            _ => return Ok(()),
        };

        self.entry = entry;
        if entry == Entry::InScene {
            self.entered_at = Instant::now();
        }

        if self.burst && next == "SceneInitFinishReq" {
            self.send_burst(Burst::BeforeInitFinish).await?;
        }
        if self.burst && next == "PostEnterSceneReq" {
            self.send_burst(Burst::BeforePostEnter).await?;
        }
        self.send(packets::scene_step(self.version, next, token)?)
            .await?;
        if self.burst && next == "PostEnterSceneReq" {
            self.send_burst(Burst::AfterPostEnter).await?;
            self.burst = false;
        }

        Ok(())
    }

    async fn send_burst(&mut self, at: Burst) -> Result<(), RobotError> {
        for encoded in packets::login_burst(self.version, at, self.uid, self.scene_id)? {
            self.send(encoded).await?;
        }

        Ok(())
    }

    fn learn_avatar(&mut self, body: &Json) {
        for avatar in list(&body["scene_team_avatar_list"]) {
            let mine = integer(&avatar["player_uid"]) == Some(u64::from(self.uid));
            if mine && avatar["is_player_cur_avatar"].as_bool() == Some(true) {
                self.avatar = entity_id(&avatar["entity_id"]);
            }
        }
    }

    fn learn_monsters(&mut self, body: &Json) {
        for entity in list(&body["entity_list"]) {
            let monster = entity["entity_type"]
                .as_str()
                .is_some_and(|kind| kind.ends_with("MONSTER"));
            if let Some(id) = entity_id(&entity["entity_id"]).filter(|_| monster) {
                self.monsters.push(id);
            }
        }
    }
}

/// The kinds `answer` acts on.
fn answers(kind: &str) -> bool {
    matches!(
        kind,
        "GetPlayerTokenRsp"
            | "PlayerLoginRsp"
            | "DoSetPlayerBornDataNotify"
            | "PlayerEnterSceneNotify"
            | "EnterSceneReadyRsp"
            | "SceneInitFinishRsp"
            | "EnterSceneDoneRsp"
            | "PingRsp"
            | "SceneTeamUpdateNotify"
            | "SceneEntityAppearNotify"
            | "SceneEntityDisappearNotify"
            | "PlayerApplyEnterMpNotify"
            | "PlayerApplyEnterMpResultNotify"
            | "PlayerApplyEnterMpRsp"
            | "WorldPlayerInfoNotify"
    )
}

/// Whether `kind` shows the robot sharing a world with another player.
fn in_co_op(uid: u32, kind: &str, body: &Json) -> bool {
    match kind {
        // A guest back within the server's 120 s co-op hold logs straight into its host's world.
        "PlayerEnterSceneNotify" => {
            entity_id(&body["target_uid"]).is_some_and(|owner| owner != 0 && owner != uid)
        }
        "WorldPlayerInfoNotify" => list(&body["player_uid_list"]).count() > 1,
        _ => false,
    }
}

/// The next slot of a schedule every `period` from `due`, skipping slots already past at `now`.
fn next_due(due: Instant, period: Duration, now: Instant) -> Instant {
    let missed = now.saturating_duration_since(due).as_nanos() / period.as_nanos();
    due + period * (u32::try_from(missed).unwrap_or(u32::MAX - 1) + 1)
}

fn integer(json: &Json) -> Option<u64> {
    json.as_u64().or_else(|| json.as_str()?.parse().ok())
}

fn entity_id(json: &Json) -> Option<u32> {
    integer(json).and_then(|id| u32::try_from(id).ok())
}

fn list(json: &Json) -> impl Iterator<Item = &Json> {
    json.as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_schedule_keeps_its_slots_and_skips_the_ones_already_missed() {
        let start = Instant::now();
        let period = Duration::from_millis(100);
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(next_due(start, period, at(3)), at(100));
        assert_eq!(next_due(start, period, at(100)), at(200));
        assert_eq!(next_due(start, period, at(350)), at(400));
    }

    #[test]
    fn a_closed_session_is_kicked_and_a_robot_side_fault_is_the_swarm_s() {
        let closed = RobotError::Client(ClientError::Closed("ServerKick".into()));
        assert!(matches!(
            closed.outcome(Stage::Play),
            Outcome::Kicked { .. }
        ));
        let socket = RobotError::Client(ClientError::Io(std::io::ErrorKind::Other.into()));
        assert!(matches!(
            socket.outcome(Stage::Gate),
            Outcome::SwarmFailed { .. }
        ));
        let refused = RobotError::Refused { kind: "PlayerLoginRsp".into(), retcode: 1 };
        assert!(matches!(
            refused.outcome(Stage::Enter),
            Outcome::Failed { .. }
        ));
    }

    #[test]
    fn a_guest_logged_into_its_hosts_world_and_a_host_with_company_count_as_co_op() {
        let entered = |owner: u32| json!({ "scene_id": 3, "target_uid": owner });
        assert!(in_co_op(GUEST, "PlayerEnterSceneNotify", &entered(HOST)));
        assert!(!in_co_op(GUEST, "PlayerEnterSceneNotify", &entered(GUEST)));
        assert!(!in_co_op(
            GUEST,
            "PlayerEnterSceneNotify",
            &json!({ "scene_id": 3 })
        ));

        let players = |uids: &[u32]| json!({ "player_uid_list": uids });
        assert!(in_co_op(
            HOST,
            "WorldPlayerInfoNotify",
            &players(&[HOST, GUEST])
        ));
        assert!(!in_co_op(HOST, "WorldPlayerInfoNotify", &players(&[HOST])));
    }

    const HOST: u32 = 100_000_020;
    const GUEST: u32 = 100_000_021;
}
