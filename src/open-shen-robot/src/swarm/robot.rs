//! One robot: logs in as the 7.2 client, then runs its scenario until the swarm ends.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use open_shen_crypto::{ServerSeed, SessionSeed, session_pad};
use serde::Serialize;
use serde_json::Value as Json;
use tokio::sync::watch;
use tokio::time::{Duration, Instant, sleep_until};

use crate::codec::{CodecError, decode_server};
use crate::replay::client::{self, ClientError, GateSession};
use crate::swarm::packets::{self, Encoded, Position};
use crate::swarm::plan::{Scenario, Slot};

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

/// What every robot of the process shares.
pub(crate) struct Shared {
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
    pub failed: AtomicU64,
    pub sent: AtomicU64,
    pub received: AtomicU64,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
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
    /// The gate closed the session, or it went silent.
    Kicked {
        stage: Stage,
        reason: String,
    },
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

#[derive(Debug, Serialize)]
pub(crate) struct ClientReport {
    pub index: u32,
    pub scenario: Scenario,
    pub outcome: Outcome,
    pub login: Option<LoginTimes>,
    #[serde(skip)]
    pub rtt_us: Vec<u32>,
    pub sent: u64,
    pub received: u64,
    pub online_s: f64,
    /// Fight only: hits sent on a monster.
    pub hits: u64,
    /// Co-op only: whether the guest reached the host's world, or the host saw its guests arrive.
    pub joined: bool,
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
            _ => Outcome::Failed { stage, error: self.to_string() },
        }
    }
}

/// Waits for the slot's turn, then logs in and plays until the swarm's end or its stop flag.
pub(crate) async fn run(slot: Slot, starts_at: Instant, shared: &Shared) -> ClientReport {
    sleep_until(starts_at).await;

    let mut report = ClientReport {
        index: slot.index,
        scenario: slot.scenario,
        outcome: Outcome::Finished,
        login: None,
        rtt_us: Vec::new(),
        sent: 0,
        received: 0,
        online_s: 0.0,
        hits: 0,
        joined: false,
    };
    if shared.stop.load(Ordering::Relaxed) || Instant::now() >= shared.end {
        report.outcome = Outcome::NotStarted;
        return report;
    }

    if let Err(outcome) = login_and_play(slot, shared, &mut report).await {
        shared.live.failed.fetch_add(1, Ordering::Relaxed);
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
    let region = client::query_region(&shared.http, &shared.sdk, &shared.region)
        .await
        .map_err(|error| RobotError::from(error).outcome(Stage::Dispatch))?;
    times.dispatch_us = micros(started.elapsed());

    let started = Instant::now();
    let mut gate = GateSession::connect(region.gate, region.pad)
        .await
        .map_err(|error| RobotError::from(error).outcome(Stage::Gate))?;
    gate.set_tick(shared.kcp_tick);

    let mut robot = Robot::new(slot, shared, gate);
    let entered = robot.enter(&login, &region.ticket).await;
    report.sent = robot.sent;
    report.received = robot.received;
    entered.map_err(|error| error.outcome(Stage::Enter))?;

    times.enter_us = micros(started.elapsed());
    report.login = Some(times);

    let online = Online::enter(&shared.live);
    let in_world = Instant::now();
    let played = robot.play().await;
    report.online_s = in_world.elapsed().as_secs_f64();
    drop(online);

    report.sent = robot.sent;
    report.received = robot.received;
    report.joined = robot.joined;
    report.hits = robot.hits;
    report.rtt_us = std::mem::take(&mut robot.rtt_us);
    played.map_err(|error| error.outcome(Stage::Play))?;

    if let Err(error) = robot.gate.disconnect().await {
        return Err(RobotError::from(error).outcome(Stage::Play));
    }

    Ok(())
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
    slot: Slot,
    shared: &'a Shared,
    gate: GateSession,
    uid: u32,
    entry: Entry,
    entered_at: Instant,
    origin: Position,
    avatar: Option<u32>,
    monsters: Vec<u32>,
    ping_seq: u32,
    ping_sent: Option<Instant>,
    rtt_us: Vec<u32>,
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
            slot,
            shared,
            gate,
            uid: 0,
            entry: Entry::Outside,
            entered_at: Instant::now(),
            origin: Position::default(),
            avatar: None,
            monsters: Vec::new(),
            ping_seq: 0,
            ping_sent: None,
            rtt_us: Vec::new(),
            move_seq: 0,
            sent: 0,
            received: 0,
            last_frame: Instant::now(),
            apply_at: Some(Instant::now()),
            joined: false,
            hits: 0,
        }
    }

    async fn send(&mut self, (cmd_id, body): Encoded) -> Result<(), RobotError> {
        self.gate.send(cmd_id, &body).await?;
        self.sent += 1;
        self.shared.live.sent.fetch_add(1, Ordering::Relaxed);

        Ok(())
    }

    /// Token, login and the first scene entry, answering the born screen on the way.
    async fn enter(&mut self, login: &client::Login, ticket: &str) -> Result<(), RobotError> {
        self.send(packets::token_req(login, ticket)?).await?;

        let deadline = Instant::now() + ENTER_WAIT;
        let mut login_sent = false;
        while self.entry != Entry::InScene {
            if Instant::now() >= deadline {
                return Err(RobotError::EnterTimeout);
            }

            self.pump(Instant::now() + SLICE).await?;
            if self.uid != 0 && !login_sent {
                self.send(packets::login_req(login)?).await?;
                login_sent = true;
            }
        }

        Ok(())
    }

    /// Runs the scenario until the swarm's end.
    async fn play(&mut self) -> Result<(), RobotError> {
        let now = Instant::now();
        let mut next_ping = now;
        let mut next_move = now + MOVE_EVERY;
        let mut next_hit = now + HIT_EVERY;
        let host = self.host_watch();

        if self.slot.scenario == Scenario::Coop4 {
            self.send(packets::open_coop_req()?).await?;
        }

        loop {
            let now = Instant::now();
            if now >= self.shared.end || self.shared.stop.load(Ordering::Relaxed) {
                return Ok(());
            }

            if now >= next_ping {
                self.ping().await?;
                next_ping = now + PING_EVERY;
            }

            let walking = matches!(self.slot.scenario, Scenario::Walk | Scenario::Fight);
            if walking && now >= next_move && self.entry == Entry::InScene {
                self.walk().await?;
                next_move = now + MOVE_EVERY;
            }

            if self.slot.scenario == Scenario::Fight && now >= next_hit {
                self.hit().await?;
                next_hit = now + HIT_EVERY;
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
        self.send(packets::apply_req(host_uid)?).await
    }

    async fn ping(&mut self) -> Result<(), RobotError> {
        self.ping_seq += 1;
        let client_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.send(packets::ping_req(self.ping_seq, client_time)?)
            .await?;
        self.ping_sent = Some(Instant::now());

        Ok(())
    }

    async fn walk(&mut self) -> Result<(), RobotError> {
        let Some(avatar) = self.avatar else {
            return Ok(());
        };

        self.move_seq += 1;
        let walked = self.entered_at.elapsed();
        self.send(packets::walk_union(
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
        self.send(packets::hit_union(avatar, monster)?).await?;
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
            // Bodies the 7.2 numbering can't decode carry nothing a robot answers.
            let Ok((kind, body)) = decode_server(frame.cmd_id, &frame.body) else {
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

        match kind {
            "GetPlayerTokenRsp" => {
                let seed = integer(&body["secret_key_seed"]).ok_or(RobotError::NoSeed)?;
                self.gate
                    .switch_to_session(session_pad(SessionSeed::plain(ServerSeed(seed))));
                self.uid = entity_id(&body["uid"]).unwrap_or_default();
            }
            "DoSetPlayerBornDataNotify" => self.send(packets::born_req()?).await?,
            "PlayerEnterSceneNotify" => {
                let token = integer(&body["enter_scene_token"]).unwrap_or_default();
                self.origin = Position::from_json(&body["pos"]);
                self.entry = Entry::Ready { token };
                self.send(packets::scene_step("EnterSceneReadyReq", token)?)
                    .await?;
            }
            "EnterSceneReadyRsp" => self.next_step(kind).await?,
            "SceneInitFinishRsp" => self.next_step(kind).await?,
            "EnterSceneDoneRsp" => self.next_step(kind).await?,
            "PingRsp" => {
                if let Some(sent) = self.ping_sent.take() {
                    self.rtt_us.push(micros(sent.elapsed()));
                }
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
                self.send(packets::agree_req(guest)?).await?;
                self.joined = true;
            }
            "PlayerApplyEnterMpResultNotify" if body["is_agreed"].as_bool() == Some(true) => {
                let host = integer(&body["target_uid"]).unwrap_or_default();
                self.send(packets::join_req(host)?).await?;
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

        self.send(packets::scene_step(next, token)?).await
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

fn integer(json: &Json) -> Option<u64> {
    json.as_u64().or_else(|| json.as_str()?.parse().ok())
}

fn entity_id(json: &Json) -> Option<u32> {
    integer(json).and_then(|id| u32::try_from(id).ok())
}

fn list(json: &Json) -> impl Iterator<Item = &Json> {
    json.as_array().into_iter().flatten()
}
