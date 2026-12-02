//! One challenge condition per official `ChallengeCondition` class, as pure state.

use open_shen_world_combat::ReactionType;

use crate::challenge::kind::{CondKind, CondSpec};

/// Official `CrystallizeFire` to `CrystallizeIce`, in the order of the include params.
const CRYSTALLIZE: [ReactionType; 4] = [
    ReactionType::CRYSTALLIZE_FIRE,
    ReactionType::CRYSTALLIZE_WATER,
    ReactionType::CRYSTALLIZE_ELECTRIC,
    ReactionType::CRYSTALLIZE_ICE,
];

/// Official `SwirlFire` to `SwirlIce`, in the order of the include params.
const SWIRL: [ReactionType; 4] = [
    ReactionType::SWIRL_FIRE,
    ReactionType::SWIRL_WATER,
    ReactionType::SWIRL_ELECTRIC,
    ReactionType::SWIRL_ICE,
];

/// Official `CHALLENGE_COND_STATE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondState {
    None,
    Meet,
    MeetFinished,
    NotMeet,
}

/// Official `ChallengeRelaxTimeType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelaxKind {
    Inc = 0,
    Dec = 1,
}

/// Official `data::FatherChallengeProperty`, the Lua table `FatherChallengeProperty`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FatherProperty {
    Duration = 0,
    CurSucc = 1,
    CurFail = 2,
    SumSucc = 3,
    SumFail = 4,
}

impl FatherProperty {
    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::Duration,
            1 => Self::CurSucc,
            2 => Self::CurFail,
            3 => Self::SumSucc,
            4 => Self::SumFail,
            _ => return None,
        })
    }
}

/// What a condition asks of its challenge, in the order official does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// `internalNotifyChallengeData` with this value.
    Notify(u32),
    /// `relaxChallengeTimeRestriction` on every condition of the challenge.
    Relax { seconds: u32, kind: RelaxKind },
    /// `setMeet`: the challenge succeeds once every condition is met.
    Met,
    /// `setNotMeet`: the challenge fails.
    Broken { timeout: bool },
    /// A counted trigger: official `tryTriggerMarkedEvent`, before the verdict.
    Marked,
}

#[derive(Clone, Debug, PartialEq)]
enum Body {
    InTime(Window),
    /// Limit 0 on a child: its own start, the rest copied from the father by `inherit`.
    InheritedTime(Window),
    AllTime(Window),
    KillCount {
        group: u32,
        limit: u32,
        count: u32,
    },
    TimeInc {
        group: u32,
        seconds: u32,
        kills: u32,
    },
    TimeDec {
        seconds: u32,
    },
    KillFast {
        group: u32,
        interval_ms: u64,
        last_ms: u64,
    },
    KillMonster {
        group: u32,
        config: u32,
        count: u32,
    },
    Survive {
        all_dead: bool,
    },
    FrozenLess {
        limit: u32,
        count: u32,
    },
    DieLess {
        limit: u32,
        count: u32,
    },
    DownLess {
        limit: u32,
        count: u32,
    },
    BeatenLess {
        limit: u32,
        count: u32,
    },
    Trigger(Counter),
    Lua(Counter),
    GuardHp {
        group: u32,
        config: u32,
        limit: u32,
        percent: f32,
    },
    ChildSucc(Points),
    ChildFail(Points),
    MonsterDamageCount {
        target: u32,
        damage: u32,
    },
    SheildAbsorbDamageCount {
        target: u32,
        absorbed: u32,
    },
    ElementReactionCount {
        reaction: ReactionType,
        limit: u32,
        count: u32,
    },
    FreezeEnemyInTime {
        interval_ms: u64,
        limit: u32,
        freezes_ms: Vec<u64>,
    },
    CrystalReactionCount(Picked),
    SwirlReactionCount(Picked),
}

/// A crystal or swirl count: which of fire, water, electric and ice it counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Picked {
    included: [bool; 4],
    limit: u32,
    count: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub start_ms: u64,
    pub limit_ms: u64,
    pub relax_ms: u64,
    pub reduce_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Counter {
    event: u32,
    tag: u32,
    limit: u32,
    is_succ: bool,
    count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Points {
    limit: u32,
    points: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cond {
    pub kind: CondKind,
    pub param_index: u32,
    pub state: CondState,
    body: Body,
}

/// What a condition reads at init besides its params.
#[derive(Clone, Copy, Debug)]
pub struct InitCx {
    pub now_ms: u64,
    pub is_child: bool,
    /// HP percent of the guarded gadget, `None` when it is not spawned.
    pub guarded_hp: Option<f32>,
}

impl Cond {
    /// Official `initChallengeCond`; `None` is its -1.
    pub fn new(spec: &CondSpec, cx: InitCx) -> Option<Self> {
        let params = &spec.params;
        let at = |index: usize| params.get(index).copied();
        let window = |limit_s: u32| Window {
            start_ms: cx.now_ms,
            limit_ms: 1000 * u64::from(limit_s),
            relax_ms: 0,
            reduce_ms: 0,
        };
        let (state, body) = match spec.kind {
            CondKind::InTime if at(0)? == 0 && cx.is_child => {
                (CondState::Meet, Body::InheritedTime(window(0)))
            }
            CondKind::InTime => (CondState::Meet, Body::InTime(window(at(0)?))),
            CondKind::AllTime => (CondState::None, Body::AllTime(window(at(0)?))),
            CondKind::KillCount | CondKind::UnnaturalCount => {
                let (group, limit) = (at(0)?, at(1)?);
                let body = Body::KillCount {
                    group,
                    limit,
                    count: 0,
                };
                // Official `ChallengeCondUnnaturalCount`: a `KillCount` that `setMeet`s at init.
                let state = if spec.kind == CondKind::UnnaturalCount {
                    CondState::MeetFinished
                } else {
                    CondState::None
                };
                (state, body)
            }
            CondKind::TimeInc => {
                let (group, seconds) = (at(0)?, at(1)?);
                let body = Body::TimeInc {
                    group,
                    seconds,
                    kills: 0,
                };
                (CondState::Meet, body)
            }
            CondKind::TimeDec => (CondState::Meet, Body::TimeDec { seconds: at(0)? }),
            CondKind::KillFast => {
                let body = Body::KillFast {
                    group: at(0)?,
                    interval_ms: 1000 * u64::from(at(1)?),
                    last_ms: cx.now_ms,
                };
                (CondState::Meet, body)
            }
            CondKind::KillMonster => {
                let (group, config) = (at(0)?, at(1)?);
                let body = Body::KillMonster {
                    group,
                    config,
                    count: 0,
                };
                (CondState::None, body)
            }
            CondKind::Survive => (CondState::Meet, Body::Survive { all_dead: false }),
            CondKind::FrozenLess => {
                let body = Body::FrozenLess {
                    limit: at(0)?,
                    count: 0,
                };
                (CondState::Meet, body)
            }
            CondKind::DownLess => {
                let body = Body::DownLess {
                    limit: at(0)?,
                    count: 0,
                };
                (CondState::Meet, body)
            }
            CondKind::BeatenLess => {
                // Official 3.4 sets the count, not the limit, so the first hit fails it.
                let body = Body::BeatenLess {
                    limit: 0,
                    count: at(0)?,
                };
                (CondState::Meet, body)
            }
            CondKind::DieLess => {
                let body = Body::DieLess {
                    limit: at(0)?,
                    count: 0,
                };
                (CondState::Meet, body)
            }
            CondKind::Trigger => {
                let counter = Counter {
                    event: at(0)?,
                    tag: at(1)?,
                    limit: at(2)?,
                    is_succ: at(3)? != 0,
                    count: at(4).unwrap_or(0),
                };
                if params.len() > 4 && counter.count >= counter.limit {
                    return None;
                }
                (CondState::None, Body::Trigger(counter))
            }
            CondKind::Lua => {
                let counter = Counter {
                    event: 0,
                    tag: 0,
                    limit: at(0)?,
                    is_succ: at(1)? != 0,
                    count: at(2).unwrap_or(0),
                };
                if params.len() > 2 && counter.count >= counter.limit {
                    return None;
                }
                (CondState::None, Body::Lua(counter))
            }
            CondKind::GuardHp => {
                let body = Body::GuardHp {
                    group: at(0)?,
                    config: at(1)?,
                    limit: at(2)?,
                    percent: cx.guarded_hp.unwrap_or(0.0),
                };
                (CondState::Meet, body)
            }
            CondKind::ChildSucc => {
                let points = Points {
                    limit: at(0)?,
                    points: 0,
                };
                (CondState::Meet, Body::ChildSucc(points))
            }
            CondKind::ChildFail => {
                let points = Points {
                    limit: at(0)?,
                    points: 0,
                };
                (CondState::Meet, Body::ChildFail(points))
            }
            CondKind::MonsterDamageCount => {
                let body = Body::MonsterDamageCount {
                    target: at(0)?,
                    damage: 0,
                };
                (CondState::None, body)
            }
            CondKind::SheildAbsorbDamageCount => {
                let body = Body::SheildAbsorbDamageCount {
                    target: at(0)?,
                    absorbed: 0,
                };
                (CondState::None, body)
            }
            CondKind::ElementReactionCount => {
                let (reaction, limit) = (ReactionType(at(0)?), at(1)?);
                let body = Body::ElementReactionCount {
                    reaction,
                    limit,
                    count: 0,
                };
                (CondState::None, body)
            }
            CondKind::FreezeEnemyInTime => {
                let body = Body::FreezeEnemyInTime {
                    interval_ms: 1000 * u64::from(at(0)?),
                    limit: at(1)?,
                    freezes_ms: Vec::new(),
                };
                (CondState::None, body)
            }
            CondKind::CrystalElementReactionCount => {
                let picked = Picked::new(params)?;
                (CondState::None, Body::CrystalReactionCount(picked))
            }
            CondKind::SwirlElementReactionCount => {
                let picked = Picked::new(params)?;
                (CondState::None, Body::SwirlReactionCount(picked))
            }
        };
        Some(Self {
            kind: spec.kind,
            param_index: spec.param_index,
            state,
            body,
        })
    }

    /// Official `isMeet`.
    pub fn is_meet(&self) -> bool {
        matches!(self.state, CondState::Meet | CondState::MeetFinished)
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.state, CondState::MeetFinished | CondState::NotMeet)
    }

    pub fn window(&self) -> Option<Window> {
        match self.body {
            Body::InTime(window) => Some(window),
            _ => None,
        }
    }

    pub fn inherits_time(&self) -> bool {
        matches!(self.body, Body::InheritedTime(_))
    }

    /// Official `getFatherTimeInfo`: a father without `InTime` lends zeros, so the child times out.
    pub fn inherit(&mut self, father: Option<Window>) {
        if let Body::InheritedTime(window) = &mut self.body {
            *window = Window {
                start_ms: window.start_ms,
                ..father.unwrap_or_default()
            };
        }
    }

    /// The value official `notifyChallengeData` sends; `None` for classes that send nothing.
    pub fn notify_value(&self) -> Option<u32> {
        Some(match &self.body {
            Body::InTime(window) => window.deadline_s(),
            Body::AllTime(window) => seconds_of(window.start_ms + window.limit_ms, window.relax_ms),
            Body::KillCount { count, .. } => *count,
            Body::TimeInc { kills, .. } => *kills,
            Body::KillFast {
                interval_ms,
                last_ms,
                ..
            } => seconds(last_ms + interval_ms),
            Body::FrozenLess { count, .. }
            | Body::DieLess { count, .. }
            | Body::DownLess { count, .. }
            | Body::BeatenLess { count, .. } => *count,
            Body::Trigger(counter) | Body::Lua(counter) => counter.count,
            Body::GuardHp { percent, .. } => hp_progress(*percent),
            Body::ChildSucc(points) | Body::ChildFail(points) => points.points,
            Body::MonsterDamageCount { damage, .. } => *damage,
            Body::SheildAbsorbDamageCount { absorbed, .. } => *absorbed,
            Body::ElementReactionCount { count, .. } => *count,
            Body::CrystalReactionCount(picked) | Body::SwirlReactionCount(picked) => picked.count,
            Body::FreezeEnemyInTime { .. }
            | Body::InheritedTime(_)
            | Body::TimeDec { .. }
            | Body::KillMonster { .. }
            | Body::Survive { .. } => return None,
        })
    }

    /// Official `getProgress`.
    pub fn progress(&self, now_ms: u64) -> u32 {
        match &self.body {
            Body::InTime(window) => {
                let elapsed = now_ms.saturating_sub(window.start_ms);
                let cap = (window.limit_ms + window.relax_ms).saturating_sub(window.reduce_ms);
                clamp_u32(elapsed.min(cap))
            }
            Body::AllTime(window) => clamp_u32(now_ms.saturating_sub(window.start_ms)),
            Body::KillFast { last_ms, .. } => clamp_u32(now_ms.saturating_sub(*last_ms)),
            Body::KillMonster { count, .. } => *count,
            Body::Survive { all_dead } => u32::from(*all_dead),
            _ => self.notify_value().unwrap_or(0),
        }
    }

    /// Official `checkAndGetLeftTime`, in seconds; only `InTime` keeps one.
    pub fn left_time_s(&self, now_ms: u64) -> Option<u32> {
        let (Body::InTime(window) | Body::InheritedTime(window)) = &self.body else {
            return None;
        };
        let left = (window.end_ms() + 500).saturating_sub(now_ms + window.reduce_ms);
        Some(if window.end_ms() > now_ms + window.reduce_ms {
            clamp_u32(left / 1000)
        } else {
            0
        })
    }

    /// Official `isRecordTypeMatch`: record type 1 (`IN_TIME`) is `InTime`'s elapsed time.
    pub fn records(&self, record_type: u32) -> bool {
        record_type == 1 && matches!(self.body, Body::InTime(_) | Body::InheritedTime(_))
    }

    /// Official `ChallengeCondition::onChallengeBegin`; only `GuardHp` checks anything.
    pub fn on_begin(&mut self) -> Vec<Effect> {
        match &self.body {
            Body::GuardHp { limit, percent, .. } if *limit as f32 > *percent => {
                self.not_meet(false)
            }
            _ => Vec::new(),
        }
    }

    pub fn on_timer(&mut self, now_ms: u64) -> Vec<Effect> {
        match &self.body {
            Body::InTime(window) | Body::InheritedTime(window)
                if window.reduce_ms + now_ms + 200 > window.end_ms() =>
            {
                self.not_meet(true)
            }
            Body::AllTime(window)
                if now_ms > (window.start_ms + window.limit_ms).saturating_sub(window.relax_ms) =>
            {
                self.meet()
            }
            Body::KillFast {
                interval_ms,
                last_ms,
                ..
            } if *last_ms != 0 && now_ms > last_ms + interval_ms => self.not_meet(false),
            _ => Vec::new(),
        }
    }

    /// `own_group` is the challenge's group, which `TimeDec` counts.
    pub fn on_monster_die(
        &mut self,
        group: u32,
        config: u32,
        own_group: u32,
        now_ms: u64,
    ) -> Vec<Effect> {
        let matches = |target: u32, value: u32| target == 0 || target == value;
        match &mut self.body {
            Body::KillCount {
                group: target,
                limit,
                count,
            } if matches(*target, group) => {
                *count += 1;
                let done = *count >= *limit;
                let mut effects = vec![Effect::Notify(*count)];
                if done {
                    effects.extend(self.meet());
                }
                effects
            }
            Body::TimeInc {
                group: target,
                seconds,
                kills,
            } if matches(*target, group) => {
                *kills += 1;
                let relax = Effect::Relax {
                    seconds: *seconds,
                    kind: RelaxKind::Inc,
                };
                vec![relax, Effect::Notify(*kills)]
            }
            Body::TimeDec { seconds } if group == own_group => vec![Effect::Relax {
                seconds: *seconds,
                kind: RelaxKind::Dec,
            }],
            Body::KillFast {
                group: target,
                interval_ms,
                last_ms,
            } if matches(*target, group) => {
                *last_ms = now_ms;
                vec![Effect::Notify(seconds(*last_ms + *interval_ms))]
            }
            Body::KillMonster {
                group: target_group,
                config: target_config,
                count,
            } if matches(*target_group, group) && matches(*target_config, config) => {
                *count += 1;
                self.meet()
            }
            _ => Vec::new(),
        }
    }

    /// `all_dead`: every avatar of the dead avatar's player is dead.
    pub fn on_avatar_die(&mut self, all_dead: bool) -> Vec<Effect> {
        match &mut self.body {
            Body::Survive { all_dead: dead } if all_dead => {
                *dead = true;
                self.not_meet(false)
            }
            Body::DieLess { limit, count } => {
                *count += 1;
                let broken = *count > *limit;
                let mut effects = vec![Effect::Notify(*count)];
                if broken {
                    effects.extend(self.not_meet(false));
                }
                effects
            }
            _ => Vec::new(),
        }
    }

    pub fn on_avatar_frozen(&mut self) -> Vec<Effect> {
        let Body::FrozenLess { limit, count } = &mut self.body else {
            return Vec::new();
        };
        *count += 1;
        let broken = *count >= *limit;
        let mut effects = vec![Effect::Notify(*count)];
        if broken {
            effects.extend(self.not_meet(false));
        }
        effects
    }

    pub fn on_avatar_down(&mut self) -> Vec<Effect> {
        let Body::DownLess { limit, count } = &mut self.body else {
            return Vec::new();
        };
        *count = count.saturating_add(1);
        let notify = Effect::Notify(*count);
        let verdict = (*count >= *limit).then_some(false);

        self.count_verdict(notify, verdict)
    }

    pub fn on_avatar_beaten(&mut self) -> Vec<Effect> {
        let Body::BeatenLess { limit, count } = &mut self.body else {
            return Vec::new();
        };
        *count = count.saturating_add(1);
        let notify = Effect::Notify(*count);
        let verdict = (*count >= *limit).then_some(false);

        self.count_verdict(notify, verdict)
    }

    pub fn on_gadget_hp(&mut self, group: u32, config: u32, died: bool, hp: f32) -> Vec<Effect> {
        let Body::GuardHp {
            group: target_group,
            config: target_config,
            limit,
            percent,
        } = &mut self.body
        else {
            return Vec::new();
        };
        if group != *target_group || config != *target_config || (!died && *percent == hp) {
            return Vec::new();
        }
        if died {
            return self.not_meet(false);
        }
        *percent = hp;
        let broken = *limit as f32 > hp;
        let mut effects = vec![Effect::Notify(hp_progress(hp))];
        if broken {
            effects.extend(self.not_meet(false));
        }
        effects
    }

    /// Official `ChallengeCondMonsterDamageCount::onCreatureHurt`; callers pass avatar hits only.
    pub fn on_creature_hurt(&mut self, final_damage: f32) -> Vec<Effect> {
        let Body::MonsterDamageCount { target, damage } = &mut self.body else {
            return Vec::new();
        };
        let whole = final_damage as i32;
        if whole <= 0 {
            return Vec::new();
        }
        *damage = damage.saturating_add(whole.unsigned_abs());
        let met = *damage >= *target;
        let mut effects = vec![Effect::Notify(*damage)];
        if met {
            effects.extend(self.meet());
        }
        effects
    }

    /// Official `onShieldAbsorbDamage`; the caller passes only absorbs on an avatar.
    pub fn on_shield_absorb(&mut self, absorbed: f32) -> Vec<Effect> {
        let Body::SheildAbsorbDamageCount {
            target,
            absorbed: count,
        } = &mut self.body
        else {
            return Vec::new();
        };
        let whole = absorbed as i32;
        if whole <= 0 {
            return Vec::new();
        }
        *count = count.saturating_add(whole.unsigned_abs());
        let met = *count >= *target;
        let mut effects = vec![Effect::Notify(*count)];
        if met {
            effects.extend(self.meet());
        }
        effects
    }

    /// Official `onTriggerElementReaction`; `by_avatar`: the trigger's top owner is an avatar.
    pub fn on_element_reaction(
        &mut self,
        reaction: ReactionType,
        by_avatar: bool,
        now_ms: u64,
    ) -> Vec<Effect> {
        match &mut self.body {
            Body::ElementReactionCount {
                reaction: target,
                limit,
                count,
            } if by_avatar && reaction == *target => {
                *count = count.saturating_add(1);
                let notify = Effect::Notify(*count);
                let verdict = (*count >= *limit).then_some(true);
                self.count_verdict(notify, verdict)
            }
            Body::FreezeEnemyInTime {
                interval_ms,
                limit,
                freezes_ms,
            } if by_avatar && reaction == ReactionType::FREEZE => {
                record_freeze(freezes_ms, *interval_ms, now_ms);
                if freezes_ms.len() >= *limit as usize {
                    return self.meet();
                }
                Vec::new()
            }
            Body::CrystalReactionCount(picked) if by_avatar => {
                let Some(counted) = picked.on_reaction(&CRYSTALLIZE, reaction) else {
                    return Vec::new();
                };
                self.picked_verdict(counted)
            }
            Body::SwirlReactionCount(picked) => {
                let Some(counted) = picked.on_reaction(&SWIRL, reaction) else {
                    return Vec::new();
                };
                self.picked_verdict(counted)
            }
            _ => Vec::new(),
        }
    }

    pub fn on_trigger(&mut self, events: &[u32], tag: &str) -> Vec<Effect> {
        if !self.counts_trigger(events, tag) {
            return Vec::new();
        }
        self.count_trigger()
    }

    /// Official `getTriggerFireCountAndLimit` of a trigger condition counting `event`.
    pub fn fire_count_and_limit(&self, event: u32) -> Option<(u32, u32)> {
        match &self.body {
            Body::Trigger(counter) if counter.event == event => {
                Some((counter.count, counter.limit))
            }
            _ => None,
        }
    }

    /// Whether a fired trigger of `events` and `tag` would count here, as `on_trigger` matches.
    pub fn counts_trigger(&self, events: &[u32], tag: &str) -> bool {
        let Body::Trigger(counter) = &self.body else {
            return false;
        };
        let event_matches = counter.event == 0 || events.contains(&counter.event);
        let tag_matches = tag == counter.tag.to_string() || (counter.tag == 0 && tag.is_empty());
        event_matches && tag_matches
    }

    /// One count a pack `ChallengeCount` row stands in for: a counted trigger or one Lua progress.
    pub fn on_table_count(&mut self) -> Vec<Effect> {
        match self.body {
            Body::Trigger(_) => self.count_trigger(),
            Body::Lua(_) => self.on_add_progress(1),
            _ => Vec::new(),
        }
    }

    pub fn on_add_progress(&mut self, count: u32) -> Vec<Effect> {
        let Body::Lua(counter) = &mut self.body else {
            return Vec::new();
        };
        counter.count = counter.count.saturating_add(count);
        let notify = Effect::Notify(counter.count);
        let verdict = (counter.count >= counter.limit).then_some(counter.is_succ);
        self.count_verdict(notify, verdict)
    }

    /// Official `relaxTimeRestriction`: `Inc` moves an `InTime` deadline, `Dec` an `AllTime` one.
    pub fn relax(
        &mut self,
        seconds: u32,
        kind: RelaxKind,
        can_exceed: bool,
        now_ms: u64,
    ) -> Vec<Effect> {
        let relax_ms = 1000 * u64::from(seconds);
        match (&mut self.body, kind) {
            (Body::InTime(window), RelaxKind::Inc) => {
                window.relax_ms += relax_ms;
                if !can_exceed && window.start_ms + window.relax_ms > window.reduce_ms + now_ms {
                    window.reduce_ms = window.start_ms + window.relax_ms - now_ms;
                }
                vec![Effect::Notify(window.deadline_s())]
            }
            (Body::AllTime(window), RelaxKind::Dec) => {
                window.relax_ms += relax_ms;
                let notify = seconds_of(window.start_ms + window.limit_ms, window.relax_ms);
                let mut effects = vec![Effect::Notify(notify)];
                effects.extend(self.on_timer(now_ms));
                effects
            }
            _ => Vec::new(),
        }
    }

    /// Official `onModifyProperty`, from `AddChallengeDuration` and `ModifyFatherChallengeProperty`.
    pub fn on_modify(
        &mut self,
        property: FatherProperty,
        value: i32,
        can_exceed: bool,
        now_ms: u64,
    ) -> Vec<Effect> {
        if value == 0 {
            return Vec::new();
        }
        match (&mut self.body, property) {
            (Body::InTime(_), FatherProperty::Duration) if value > 0 => {
                self.relax(value.unsigned_abs(), RelaxKind::Inc, can_exceed, now_ms)
            }
            (Body::InTime(window), FatherProperty::Duration) => {
                window.reduce_ms += 1000 * u64::from(value.unsigned_abs());
                window.reduce_ms = window.reduce_ms.min(window.end_ms());
                vec![Effect::Notify(window.deadline_s())]
            }
            (Body::ChildSucc(points), FatherProperty::CurSucc) => {
                let met = points.add(value);
                self.points_verdict(met, true)
            }
            (Body::ChildSucc(points), FatherProperty::SumSucc) => {
                let met = points.resize(value);
                self.points_verdict(met, true)
            }
            (Body::ChildFail(points), FatherProperty::CurFail) => {
                let broken = points.add(value);
                self.points_verdict(broken, false)
            }
            (Body::ChildFail(points), FatherProperty::SumFail) => {
                let broken = points.resize(value);
                self.points_verdict(broken, false)
            }
            _ => Vec::new(),
        }
    }

    /// Official `onSetDuration`: whatever was left, `left_s` is left now.
    pub fn on_set_duration(&mut self, left_s: u32, now_ms: u64) -> Vec<Effect> {
        let Body::InTime(window) = &mut self.body else {
            return Vec::new();
        };
        let end_ms = window.end_ms();
        window.relax_ms += 1000 * u64::from(left_s);
        if end_ms > window.reduce_ms + now_ms {
            window.reduce_ms = end_ms - now_ms;
        }
        vec![Effect::Notify(window.deadline_s())]
    }

    /// Official `onChildSettle` of `ChildSucc` and `ChildFail`.
    pub fn on_child_settle(
        &mut self,
        success: bool,
        succ_points: u32,
        fail_points: u32,
    ) -> Vec<Effect> {
        match &mut self.body {
            Body::ChildSucc(points) if success && succ_points != 0 => {
                points.points = points.points.saturating_add(succ_points).min(points.limit);
                let met = points.points >= points.limit;
                self.points_verdict(met, true)
            }
            Body::ChildFail(points) if !success && fail_points != 0 => {
                points.points = points.points.saturating_add(fail_points).min(points.limit);
                let broken = points.points >= points.limit;
                self.points_verdict(broken, false)
            }
            _ => Vec::new(),
        }
    }

    fn count_trigger(&mut self) -> Vec<Effect> {
        let Body::Trigger(counter) = &mut self.body else {
            return Vec::new();
        };
        counter.count += 1;
        let notify = Effect::Notify(counter.count);
        let verdict = (counter.count >= counter.limit).then_some(counter.is_succ);

        let mut effects = self.count_verdict(notify, verdict);
        effects.insert(1, Effect::Marked);
        effects
    }

    fn meet(&mut self) -> Vec<Effect> {
        self.state = CondState::MeetFinished;
        vec![Effect::Met]
    }

    fn not_meet(&mut self, timeout: bool) -> Vec<Effect> {
        self.state = CondState::NotMeet;
        vec![Effect::Broken { timeout }]
    }

    fn count_verdict(&mut self, notify: Effect, verdict: Option<bool>) -> Vec<Effect> {
        let mut effects = vec![notify];
        match verdict {
            Some(true) => effects.extend(self.meet()),
            Some(false) => effects.extend(self.not_meet(false)),
            None => {}
        }
        effects
    }

    /// A crystal or swirl count: notify a counted reaction, then meet once at the limit.
    fn picked_verdict(&mut self, counted: bool) -> Vec<Effect> {
        let (Body::CrystalReactionCount(picked) | Body::SwirlReactionCount(picked)) = self.body
        else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        if counted {
            effects.push(Effect::Notify(picked.count));
        }
        if picked.count >= picked.limit {
            effects.extend(self.meet());
        }

        effects
    }

    /// Notify the points, then meet (`ChildSucc`) or break (`ChildFail`) when `reached`.
    fn points_verdict(&mut self, reached: bool, succ: bool) -> Vec<Effect> {
        let points = match &self.body {
            Body::ChildSucc(points) | Body::ChildFail(points) => points.points,
            _ => 0,
        };
        let verdict = reached.then_some(succ);
        self.count_verdict(Effect::Notify(points), verdict)
    }
}

/// Official `processFreezeReaction`: drops the freezes older than the window, then adds now.
fn record_freeze(freezes_ms: &mut Vec<u64>, interval_ms: u64, now_ms: u64) {
    let oldest_ms = now_ms.saturating_sub(interval_ms);
    freezes_ms.retain(|at| *at >= oldest_ms);
    freezes_ms.push(now_ms);
}

impl Picked {
    /// Fire, water, electric and ice each counted when 1, then the limit.
    fn new(params: &[u32]) -> Option<Self> {
        let [fire, water, electric, ice, limit] = params.get(..5)?.try_into().ok()?;
        Some(Self {
            included: [fire, water, electric, ice].map(|value| value == 1),
            limit,
            count: 0,
        })
    }

    /// `None` for a reaction outside `set`, else whether it counted.
    fn on_reaction(&mut self, set: &[ReactionType; 4], reaction: ReactionType) -> Option<bool> {
        let slot = set.iter().position(|kind| *kind == reaction)?;
        if self.included[slot] {
            self.count = self.count.saturating_add(1);
        }
        Some(self.included[slot])
    }
}

impl Window {
    fn end_ms(&self) -> u64 {
        self.start_ms + self.limit_ms + self.relax_ms
    }

    /// Official `getTimestamp`: the scene-clock second the time runs out.
    pub fn deadline_s(&self) -> u32 {
        seconds_of(self.end_ms(), self.reduce_ms)
    }
}

impl Points {
    /// `CUR_*`: true when the points reach the limit.
    fn add(&mut self, value: i32) -> bool {
        let sum = i64::from(self.points) + i64::from(value);
        if sum < 0 {
            self.points = 0;
            return false;
        }
        self.points = u32::try_from(sum).unwrap_or(u32::MAX);
        if self.points >= self.limit {
            self.points = self.limit;
            return true;
        }
        false
    }

    /// `SUM_*`: official checks the points only when the limit bottoms out at 1.
    fn resize(&mut self, value: i32) -> bool {
        let sum = i64::from(self.limit) + i64::from(value);
        if sum > 0 {
            self.limit = u32::try_from(sum).unwrap_or(u32::MAX);
            return false;
        }
        self.limit = 1;
        if self.points >= self.limit {
            self.points = self.limit;
            return true;
        }
        false
    }
}

fn seconds(ms: u64) -> u32 {
    clamp_u32(ms / 1000)
}

fn seconds_of(ms: u64, minus_ms: u64) -> u32 {
    seconds(ms.saturating_sub(minus_ms))
}

fn clamp_u32(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Official `ChallengeCondGuardHp::getProgress`: at least 1 while the gadget has any HP.
fn hp_progress(percent: f32) -> u32 {
    if percent == 0.0 {
        return 0;
    }
    ((percent + f32::EPSILON) as u32).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10_000;

    fn cond(kind: CondKind, params: &[u32]) -> Cond {
        cond_with(kind, params, None)
    }

    fn cond_with(kind: CondKind, params: &[u32], guarded_hp: Option<f32>) -> Cond {
        let spec = CondSpec {
            kind,
            param_index: 1,
            params: params.to_vec(),
        };
        let cx = InitCx {
            now_ms: NOW,
            is_child: false,
            guarded_hp,
        };
        Cond::new(&spec, cx).unwrap()
    }

    #[test]
    fn in_time_breaks_at_its_deadline() {
        let mut in_time = cond(CondKind::InTime, &[30]);
        assert_eq!(in_time.state, CondState::Meet);
        assert_eq!(in_time.notify_value(), Some(40));
        assert!(in_time.on_timer(NOW + 29_700).is_empty());
        assert_eq!(
            in_time.on_timer(NOW + 29_801),
            [Effect::Broken { timeout: true }]
        );
        assert_eq!(in_time.state, CondState::NotMeet);
    }

    #[test]
    fn in_time_reports_the_seconds_left_rounded_to_the_nearest() {
        let in_time = cond(CondKind::InTime, &[30]);
        assert_eq!(in_time.left_time_s(NOW + 10_400), Some(20));
        assert_eq!(in_time.left_time_s(NOW + 10_600), Some(19));
        assert_eq!(in_time.left_time_s(NOW + 40_000), Some(0));
        assert_eq!(in_time.progress(NOW + 12_000), 12_000);
        assert_eq!(in_time.progress(NOW + 90_000), 30_000);
    }

    #[test]
    fn all_time_is_met_at_its_deadline() {
        let mut all_time = cond(CondKind::AllTime, &[30]);
        assert_eq!(all_time.state, CondState::None);
        assert!(all_time.on_timer(NOW + 30_000).is_empty());
        assert_eq!(all_time.on_timer(NOW + 30_001), [Effect::Met]);
        assert_eq!(all_time.state, CondState::MeetFinished);
    }

    #[test]
    fn a_dec_relax_brings_the_all_time_deadline_forward_and_can_meet_it() {
        let mut all_time = cond(CondKind::AllTime, &[30]);
        assert_eq!(
            all_time.relax(10, RelaxKind::Dec, true, NOW + 25_000),
            [Effect::Notify(30), Effect::Met]
        );
        assert!(
            cond(CondKind::AllTime, &[30])
                .relax(10, RelaxKind::Inc, true, NOW)
                .is_empty()
        );
    }

    #[test]
    fn kill_count_counts_only_its_group() {
        let mut kills = cond(CondKind::KillCount, &[133, 2]);
        assert!(kills.on_monster_die(134, 1, 133, NOW).is_empty());
        assert_eq!(kills.on_monster_die(133, 1, 133, NOW), [Effect::Notify(1)]);
        assert_eq!(
            kills.on_monster_die(133, 2, 133, NOW),
            [Effect::Notify(2), Effect::Met]
        );
    }

    #[test]
    fn a_zero_group_kill_count_counts_every_monster() {
        let mut kills = cond(CondKind::KillCount, &[0, 1]);
        assert_eq!(
            kills.on_monster_die(5, 1, 133, NOW),
            [Effect::Notify(1), Effect::Met]
        );
    }

    #[test]
    fn unnatural_count_starts_met_and_counts_its_group_to_its_limit() {
        let mut deaths = cond(CondKind::UnnaturalCount, &[133, 2]);
        assert_eq!(deaths.state, CondState::MeetFinished);
        assert!(deaths.is_meet() && deaths.is_finished());
        assert_eq!(deaths.notify_value(), Some(0));
        assert!(deaths.on_monster_die(134, 1, 133, NOW).is_empty());
        assert_eq!(deaths.on_monster_die(133, 1, 133, NOW), [Effect::Notify(1)]);
        assert_eq!(
            deaths.on_monster_die(133, 2, 133, NOW),
            [Effect::Notify(2), Effect::Met]
        );
        assert_eq!(deaths.progress(NOW), 2);
        let short = CondSpec {
            kind: CondKind::UnnaturalCount,
            param_index: 1,
            params: vec![133],
        };
        let cx = InitCx {
            now_ms: NOW,
            is_child: false,
            guarded_hp: None,
        };
        assert!(Cond::new(&short, cx).is_none());
    }

    #[test]
    fn kill_fast_breaks_when_a_kill_is_too_slow() {
        let mut fast = cond(CondKind::KillFast, &[133, 10]);
        assert_eq!(fast.notify_value(), Some(20));
        assert_eq!(
            fast.on_monster_die(133, 1, 133, NOW + 8_000),
            [Effect::Notify(28)]
        );
        assert!(fast.on_timer(NOW + 18_000).is_empty());
        assert_eq!(
            fast.on_timer(NOW + 18_001),
            [Effect::Broken { timeout: false }]
        );
    }

    #[test]
    fn kill_monster_is_met_by_its_config_only() {
        let mut target = cond(CondKind::KillMonster, &[133, 7]);
        assert!(target.on_monster_die(133, 6, 133, NOW).is_empty());
        assert_eq!(target.on_monster_die(133, 7, 133, NOW), [Effect::Met]);
        assert_eq!(target.notify_value(), None);
    }

    #[test]
    fn time_inc_relaxes_the_challenge_for_each_kill_of_its_group() {
        let mut inc = cond(CondKind::TimeInc, &[133, 5]);
        assert_eq!(
            inc.on_monster_die(133, 1, 133, NOW),
            [
                Effect::Relax {
                    seconds: 5,
                    kind: RelaxKind::Inc
                },
                Effect::Notify(1)
            ]
        );
    }

    #[test]
    fn time_dec_counts_only_monsters_of_the_challenge_group() {
        let mut dec = cond(CondKind::TimeDec, &[5]);
        assert!(dec.on_monster_die(134, 1, 133, NOW).is_empty());
        assert_eq!(
            dec.on_monster_die(133, 1, 133, NOW),
            [Effect::Relax {
                seconds: 5,
                kind: RelaxKind::Dec
            }]
        );
    }

    #[test]
    fn time_inc_moves_the_in_time_deadline() {
        let mut in_time = cond(CondKind::InTime, &[30]);
        assert_eq!(
            in_time.relax(5, RelaxKind::Inc, true, NOW),
            [Effect::Notify(45)]
        );
        assert!(in_time.on_timer(NOW + 34_000).is_empty());
    }

    #[test]
    fn a_capped_relax_never_leaves_more_than_the_limit() {
        let mut in_time = cond(CondKind::InTime, &[30]);
        assert_eq!(
            in_time.relax(20, RelaxKind::Inc, false, NOW + 5_000),
            [Effect::Notify(45)]
        );
    }

    #[test]
    fn a_negative_duration_change_shortens_the_in_time_deadline() {
        let mut in_time = cond(CondKind::InTime, &[30]);
        assert_eq!(
            in_time.on_modify(FatherProperty::Duration, -10, false, NOW),
            [Effect::Notify(30)]
        );
        assert_eq!(
            in_time.on_modify(FatherProperty::Duration, -100, false, NOW),
            [Effect::Notify(0)]
        );
    }

    #[test]
    fn set_duration_leaves_exactly_the_given_seconds() {
        let mut in_time = cond(CondKind::InTime, &[30]);
        assert_eq!(
            in_time.on_set_duration(50, NOW + 10_000),
            [Effect::Notify(70)]
        );
        assert_eq!(in_time.left_time_s(NOW + 10_000), Some(50));
    }

    #[test]
    fn die_less_breaks_on_one_more_than_allowed() {
        let mut die_less = cond(CondKind::DieLess, &[1]);
        assert_eq!(die_less.on_avatar_die(false), [Effect::Notify(1)]);
        assert_eq!(
            die_less.on_avatar_die(false),
            [Effect::Notify(2), Effect::Broken { timeout: false }]
        );
    }

    #[test]
    fn survive_breaks_only_when_the_whole_team_is_dead() {
        let mut survive = cond(CondKind::Survive, &[]);
        assert!(survive.on_avatar_die(false).is_empty());
        assert_eq!(
            survive.on_avatar_die(true),
            [Effect::Broken { timeout: false }]
        );
        assert_eq!(survive.progress(NOW), 1);
    }

    #[test]
    fn frozen_less_breaks_at_its_limit() {
        let mut frozen = cond(CondKind::FrozenLess, &[2]);
        assert_eq!(frozen.on_avatar_frozen(), [Effect::Notify(1)]);
        assert_eq!(
            frozen.on_avatar_frozen(),
            [Effect::Notify(2), Effect::Broken { timeout: false }]
        );
    }

    #[test]
    fn down_less_breaks_at_its_limit() {
        let mut down = cond(CondKind::DownLess, &[2]);
        assert_eq!(down.state, CondState::Meet);
        assert_eq!(down.notify_value(), Some(0));
        assert!(down.on_avatar_beaten().is_empty());
        assert_eq!(down.on_avatar_down(), [Effect::Notify(1)]);
        assert_eq!(
            down.on_avatar_down(),
            [Effect::Notify(2), Effect::Broken { timeout: false }]
        );
        assert_eq!(down.progress(NOW), 2);
    }

    #[test]
    fn beaten_less_starts_at_its_param_and_breaks_on_the_first_hit() {
        let mut beaten = cond(CondKind::BeatenLess, &[3]);
        assert_eq!(beaten.state, CondState::Meet);
        assert_eq!(beaten.notify_value(), Some(3));
        assert!(beaten.on_avatar_down().is_empty());
        assert_eq!(
            beaten.on_avatar_beaten(),
            [Effect::Notify(4), Effect::Broken { timeout: false }]
        );
        assert_eq!(beaten.state, CondState::NotMeet);
    }

    #[test]
    fn down_and_beaten_less_need_their_param() {
        let cx = InitCx {
            now_ms: NOW,
            is_child: false,
            guarded_hp: None,
        };
        for kind in [CondKind::DownLess, CondKind::BeatenLess] {
            let spec = CondSpec {
                kind,
                param_index: 2,
                params: Vec::new(),
            };
            assert!(Cond::new(&spec, cx).is_none(), "{kind:?}");
        }
    }

    #[test]
    fn monster_damage_count_adds_whole_damage_and_meets_at_its_target() {
        let mut damage = cond(CondKind::MonsterDamageCount, &[100]);
        assert_eq!(damage.state, CondState::None);
        assert_eq!(damage.notify_value(), Some(0));
        assert!(damage.on_creature_hurt(0.9).is_empty());
        assert_eq!(damage.on_creature_hurt(60.7), [Effect::Notify(60)]);
        assert_eq!(
            damage.on_creature_hurt(40.0),
            [Effect::Notify(100), Effect::Met]
        );
        assert_eq!(damage.progress(NOW), 100);
    }

    #[test]
    fn shield_absorb_damage_count_adds_whole_absorbs_and_meets_at_its_target() {
        let mut absorbed = cond(CondKind::SheildAbsorbDamageCount, &[100]);
        assert_eq!(absorbed.state, CondState::None);
        assert_eq!(absorbed.notify_value(), Some(0));
        assert!(absorbed.on_shield_absorb(0.9).is_empty());
        assert_eq!(absorbed.on_shield_absorb(60.7), [Effect::Notify(60)]);
        assert_eq!(
            absorbed.on_shield_absorb(40.0),
            [Effect::Notify(100), Effect::Met]
        );
        assert_eq!(absorbed.progress(NOW), 100);
    }

    #[test]
    fn element_reaction_count_counts_only_its_reaction_by_an_avatar() {
        let mut count = cond(CondKind::ElementReactionCount, &[8, 2]);
        assert_eq!(count.state, CondState::None);
        assert_eq!(count.notify_value(), Some(0));

        assert!(
            count
                .on_element_reaction(ReactionType::MELT, true, NOW)
                .is_empty()
        );
        assert!(
            count
                .on_element_reaction(ReactionType::FREEZE, false, NOW)
                .is_empty()
        );
        let first = count.on_element_reaction(ReactionType::FREEZE, true, NOW);
        assert_eq!(first, [Effect::Notify(1)]);
        let second = count.on_element_reaction(ReactionType::FREEZE, true, NOW);
        assert_eq!(second, [Effect::Notify(2), Effect::Met]);
        assert_eq!(count.progress(NOW), 2);
    }

    #[test]
    fn element_reaction_count_accepts_a_reaction_3_4_cannot_name() {
        let spec = |reaction| CondSpec {
            kind: CondKind::ElementReactionCount,
            param_index: 1,
            params: vec![reaction, 5],
        };
        let cx = InitCx {
            now_ms: NOW,
            is_child: false,
            guarded_hp: None,
        };

        assert!(Cond::new(&spec(37), cx).is_some());
        assert!(Cond::new(&spec(38), cx).is_some());
        assert!(Cond::new(&spec(u32::MAX), cx).is_some());
    }

    #[test]
    fn crystal_counts_its_included_crystallize_reactions_by_an_avatar_only() {
        let mut crystal = cond(CondKind::CrystalElementReactionCount, &[1, 0, 0, 1, 2]);
        assert_eq!(crystal.state, CondState::None);
        assert_eq!(crystal.notify_value(), Some(0));
        let (fire, water, ice) = (
            ReactionType::CRYSTALLIZE_FIRE,
            ReactionType::CRYSTALLIZE_WATER,
            ReactionType::CRYSTALLIZE_ICE,
        );

        assert!(crystal.on_element_reaction(water, true, NOW).is_empty());
        assert!(crystal.on_element_reaction(fire, false, NOW).is_empty());
        assert!(
            crystal
                .on_element_reaction(ReactionType::SWIRL_FIRE, true, NOW)
                .is_empty()
        );
        assert_eq!(
            crystal.on_element_reaction(fire, true, NOW),
            [Effect::Notify(1)]
        );
        assert_eq!(
            crystal.on_element_reaction(ice, true, NOW),
            [Effect::Notify(2), Effect::Met]
        );
    }

    #[test]
    fn swirl_counts_its_included_swirls_from_any_trigger() {
        let mut swirl = cond(CondKind::SwirlElementReactionCount, &[0, 1, 0, 0, 2]);
        let water = ReactionType::SWIRL_WATER;

        assert!(
            swirl
                .on_element_reaction(ReactionType::SWIRL_FIRE, true, NOW)
                .is_empty()
        );
        assert!(
            swirl
                .on_element_reaction(ReactionType::CRYSTALLIZE_WATER, true, NOW)
                .is_empty()
        );
        assert_eq!(
            swirl.on_element_reaction(water, false, NOW),
            [Effect::Notify(1)]
        );
        assert_eq!(
            swirl.on_element_reaction(water, true, NOW),
            [Effect::Notify(2), Effect::Met]
        );
    }

    #[test]
    fn an_excluded_reaction_of_the_set_meets_a_zero_limit_as_official() {
        let mut crystal = cond(CondKind::CrystalElementReactionCount, &[0, 0, 0, 0, 0]);
        let mut swirl = cond(CondKind::SwirlElementReactionCount, &[0, 0, 0, 0, 0]);

        assert!(
            crystal
                .on_element_reaction(ReactionType::MELT, true, NOW)
                .is_empty()
        );
        let met = crystal.on_element_reaction(ReactionType::CRYSTALLIZE_ELECTRIC, true, NOW);
        assert_eq!(met, [Effect::Met]);
        let met = swirl.on_element_reaction(ReactionType::SWIRL_ICE, false, NOW);
        assert_eq!(met, [Effect::Met]);
    }

    #[test]
    fn the_freeze_window_keeps_only_freezes_inside_the_interval() {
        let mut freezes = Vec::new();
        record_freeze(&mut freezes, 2_000, 500);
        assert_eq!(freezes, [500]);
        record_freeze(&mut freezes, 2_000, 1_500);
        assert_eq!(freezes, [500, 1_500]);
        record_freeze(&mut freezes, 2_000, 2_500);
        assert_eq!(freezes, [500, 1_500, 2_500]);
        record_freeze(&mut freezes, 2_000, 3_500);
        assert_eq!(freezes, [1_500, 2_500, 3_500]);
        record_freeze(&mut freezes, 2_000, 9_000);
        assert_eq!(freezes, [9_000]);
    }

    #[test]
    fn freeze_enemy_in_time_meets_on_enough_avatar_freezes_inside_its_window() {
        let mut freeze = cond(CondKind::FreezeEnemyInTime, &[2, 3]);
        assert_eq!(freeze.state, CondState::None);
        assert_eq!(freeze.notify_value(), None);

        assert!(
            freeze
                .on_element_reaction(ReactionType::FREEZE, true, NOW)
                .is_empty()
        );
        let later = NOW + 1_000;
        assert!(
            freeze
                .on_element_reaction(ReactionType::MELT, true, later)
                .is_empty()
        );
        assert!(
            freeze
                .on_element_reaction(ReactionType::FREEZE, false, later)
                .is_empty()
        );
        assert!(
            freeze
                .on_element_reaction(ReactionType::FREEZE, true, later)
                .is_empty()
        );
        let expired = NOW + 3_500;
        assert!(
            freeze
                .on_element_reaction(ReactionType::FREEZE, true, expired)
                .is_empty()
        );
        let next = expired + 500;
        assert!(
            freeze
                .on_element_reaction(ReactionType::FREEZE, true, next)
                .is_empty()
        );
        let met = freeze.on_element_reaction(ReactionType::FREEZE, true, next + 1_000);
        assert_eq!(met, [Effect::Met]);
        assert_eq!(freeze.progress(next), 0);
    }

    #[test]
    fn a_trigger_condition_counts_only_its_tag() {
        let mut trigger = cond(CondKind::Trigger, &[0, 2, 2, 1, 0]);
        assert!(trigger.on_trigger(&[1], "").is_empty());
        assert!(trigger.on_trigger(&[1], "3").is_empty());
        assert_eq!(
            trigger.on_trigger(&[1], "2"),
            [Effect::Notify(1), Effect::Marked]
        );
        assert_eq!(
            trigger.on_trigger(&[1], "2"),
            [Effect::Notify(2), Effect::Marked, Effect::Met]
        );
    }

    #[test]
    fn an_untagged_trigger_condition_counts_untagged_and_zero_tagged_triggers() {
        let mut trigger = cond(CondKind::Trigger, &[18, 0, 3, 1, 0]);
        assert!(trigger.on_trigger(&[19], "").is_empty());
        assert_eq!(
            trigger.on_trigger(&[18], ""),
            [Effect::Notify(1), Effect::Marked]
        );
        assert_eq!(
            trigger.on_trigger(&[18], "0"),
            [Effect::Notify(2), Effect::Marked]
        );
        assert!(trigger.on_trigger(&[18], "5").is_empty());
    }

    #[test]
    fn the_avoid_trigger_breaks_on_its_first_fire() {
        let mut avoid = cond(CondKind::Trigger, &[0, 4, 1, 0, 0]);
        assert_eq!(
            avoid.on_trigger(&[1], "4"),
            [
                Effect::Notify(1),
                Effect::Marked,
                Effect::Broken { timeout: false }
            ]
        );
    }

    #[test]
    fn only_a_trigger_of_its_event_reports_a_fire_count_and_limit() {
        let mut gather = cond(CondKind::Trigger, &[2, 0, 5, 1, 0]);
        gather.on_trigger(&[2], "");
        let lua = cond(CondKind::Lua, &[5, 1]);

        assert_eq!(gather.fire_count_and_limit(2), Some((1, 5)));
        assert_eq!(gather.fire_count_and_limit(1), None);
        assert_eq!(lua.fire_count_and_limit(0), None);
    }

    #[test]
    fn a_trigger_starting_at_its_limit_fails_to_init() {
        let spec = CondSpec {
            kind: CondKind::Trigger,
            param_index: 1,
            params: vec![0, 1, 2, 1, 2],
        };
        let cx = InitCx {
            now_ms: NOW,
            is_child: false,
            guarded_hp: None,
        };
        assert!(Cond::new(&spec, cx).is_none());
    }

    #[test]
    fn lua_progress_adds_and_meets_at_its_limit() {
        let mut lua = cond(CondKind::Lua, &[5, 1, 2]);
        assert_eq!(lua.notify_value(), Some(2));
        assert_eq!(lua.on_add_progress(2), [Effect::Notify(4)]);
        assert_eq!(lua.on_add_progress(1), [Effect::Notify(5), Effect::Met]);
    }

    #[test]
    fn a_table_count_counts_a_trigger_condition_as_a_fired_trigger() {
        let mut trigger = cond(CondKind::Trigger, &[2, 7, 2, 1, 0]);
        assert_eq!(
            trigger.on_table_count(),
            [Effect::Notify(1), Effect::Marked]
        );
        assert_eq!(
            trigger.on_table_count(),
            [Effect::Notify(2), Effect::Marked, Effect::Met]
        );

        let mut avoid = cond(CondKind::Trigger, &[0, 4, 1, 0, 0]);
        let broken = Effect::Broken { timeout: false };
        assert_eq!(
            avoid.on_table_count(),
            [Effect::Notify(1), Effect::Marked, broken]
        );
    }

    #[test]
    fn a_table_count_adds_one_lua_progress_and_moves_no_other_condition() {
        let mut lua = cond(CondKind::Lua, &[2, 1]);
        assert_eq!(lua.on_table_count(), [Effect::Notify(1)]);
        assert_eq!(lua.on_table_count(), [Effect::Notify(2), Effect::Met]);

        let mut kills = cond(CondKind::KillCount, &[0, 2]);
        assert!(kills.on_table_count().is_empty());
        assert_eq!(kills.notify_value(), Some(0));
    }

    #[test]
    fn counts_trigger_matches_what_on_trigger_counts() {
        let tagged = cond(CondKind::Trigger, &[2, 7, 3, 1, 0]);
        assert!(tagged.counts_trigger(&[2], "7"));
        assert!(!tagged.counts_trigger(&[2], "8"));
        assert!(!tagged.counts_trigger(&[7], "7"));

        let any_event = cond(CondKind::Trigger, &[0, 0, 3, 1, 0]);
        assert!(any_event.counts_trigger(&[1], ""));
        assert!(any_event.counts_trigger(&[9], "0"));
        assert!(!any_event.counts_trigger(&[9], "5"));

        let lua = cond(CondKind::Lua, &[3, 1]);
        assert!(!lua.counts_trigger(&[0], ""));
    }

    #[test]
    fn guard_hp_breaks_below_its_percent() {
        let mut guard = cond_with(CondKind::GuardHp, &[133, 2, 50], Some(100.0));
        assert!(guard.on_begin().is_empty());
        assert!(guard.on_gadget_hp(134, 2, false, 10.0).is_empty());
        assert_eq!(
            guard.on_gadget_hp(133, 2, false, 60.5),
            [Effect::Notify(60)]
        );
        assert_eq!(
            guard.on_gadget_hp(133, 2, false, 49.0),
            [Effect::Notify(49), Effect::Broken { timeout: false }]
        );
    }

    #[test]
    fn guard_hp_fails_at_begin_without_its_gadget() {
        let mut guard = cond_with(CondKind::GuardHp, &[133, 2, 50], None);
        assert_eq!(guard.progress(NOW), 0);
        assert_eq!(guard.on_begin(), [Effect::Broken { timeout: false }]);
    }

    #[test]
    fn guard_hp_breaks_when_its_gadget_dies() {
        let mut guard = cond_with(CondKind::GuardHp, &[133, 2, 50], Some(100.0));
        assert_eq!(
            guard.on_gadget_hp(133, 2, true, 0.0),
            [Effect::Broken { timeout: false }]
        );
    }

    #[test]
    fn child_successes_add_points_up_to_the_limit() {
        let mut succ = cond(CondKind::ChildSucc, &[3]);
        assert!(succ.on_child_settle(false, 2, 1).is_empty());
        assert_eq!(succ.on_child_settle(true, 2, 1), [Effect::Notify(2)]);
        assert_eq!(
            succ.on_child_settle(true, 2, 1),
            [Effect::Notify(3), Effect::Met]
        );
    }

    #[test]
    fn child_failures_break_at_the_fail_limit() {
        let mut fail = cond(CondKind::ChildFail, &[1]);
        assert_eq!(
            fail.on_child_settle(false, 1, 1),
            [Effect::Notify(1), Effect::Broken { timeout: false }]
        );
    }

    #[test]
    fn cur_succ_sets_points_and_sum_succ_only_lowers_to_one() {
        let mut succ = cond(CondKind::ChildSucc, &[3]);
        assert_eq!(
            succ.on_modify(FatherProperty::CurSucc, 100, true, NOW),
            [Effect::Notify(3), Effect::Met]
        );
        let mut sum = cond(CondKind::ChildSucc, &[3]);
        assert_eq!(
            sum.on_modify(FatherProperty::SumSucc, 2, true, NOW),
            [Effect::Notify(0)]
        );
        assert!(
            sum.on_modify(FatherProperty::CurFail, 2, true, NOW)
                .is_empty()
        );
    }

    fn inherited() -> Cond {
        let spec = CondSpec {
            kind: CondKind::InTime,
            param_index: 1,
            params: vec![0],
        };
        let cx = InitCx {
            now_ms: NOW,
            is_child: true,
            guarded_hp: None,
        };
        Cond::new(&spec, cx).unwrap()
    }

    #[test]
    fn an_inherited_in_time_runs_the_father_limit_from_its_own_start() {
        let father = Window {
            start_ms: NOW - 10_000,
            limit_ms: 30_000,
            relax_ms: 0,
            reduce_ms: 0,
        };
        let mut child = inherited();
        assert!(child.inherits_time());
        assert!(child.records(1));
        child.inherit(Some(father));
        assert_eq!(child.left_time_s(NOW + 10_400), Some(20));
        assert!(child.on_timer(NOW + 29_700).is_empty());
        assert_eq!(
            child.on_timer(NOW + 29_801),
            [Effect::Broken { timeout: true }]
        );
    }

    #[test]
    fn an_inherited_in_time_without_a_father_window_times_out_at_once() {
        let mut child = inherited();
        child.inherit(None);
        assert_eq!(child.on_timer(NOW), [Effect::Broken { timeout: true }]);
    }

    #[test]
    fn child_points_saturate_instead_of_overflowing() {
        let mut succ = cond(CondKind::ChildSucc, &[u32::MAX]);
        assert_eq!(
            succ.on_child_settle(true, u32::MAX - 1, 0),
            [Effect::Notify(u32::MAX - 1)]
        );
        assert_eq!(
            succ.on_child_settle(true, 5, 0),
            [Effect::Notify(u32::MAX), Effect::Met]
        );
    }
}
