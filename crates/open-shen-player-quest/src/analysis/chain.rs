//! Each main's chain run through the real quest code, the client's part assumed done.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_resources::formula::accept_cycle::{StepEvent, cycles};
use open_shen_resources::{
    CoopTables, LogicType, OverlaySource, QuestCond, QuestCondType, QuestContent, QuestContentType,
    QuestExec, QuestExecType, QuestTables, ResourcePack, TalkCond, TalkExec, TalkExecType, TalkRow,
    TypeName,
};
use open_shen_types::{ConfigId, EntityId, GroupId, MainQuestId, QuestId, TalkId, Uid, UnixMillis};

use super::group_scripts::GroupScripts;
use crate::api::{accept, force_accept, parent_state, state};
use crate::cond::{self, CondCx};
use crate::content::reach;
use crate::exec::ExecParams;
use crate::gate::Gate;
use crate::ops::AcceptSource;
use crate::reads::WorldReads;
use crate::state::{ParentQuestState, QuestBook, QuestState};
use crate::story::coop;
use crate::talk::{TalkBook, on_talk};
use crate::trigger::{finish_plot, lua_notify};
use crate::vars::{VarOp, VarWrite, quest_var, write_quest_vars};
use crate::{PLUGIN, tables};

const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC, the real pack tests' clock.
const START: UnixMillis = UnixMillis(1_795_003_200_000);
/// Above every chapter's `needPlayerLevel`, so no chapter holds a step back.
const PLAYER_LEVEL: i64 = 60;
const NPC: EntityId = EntityId::from_raw(0x1000_0002);
/// Eight daily resets per wait, four waits at most.
const WAIT_MS: u64 = 8 * 24 * 3_600_000;
const MAX_WAITS: u32 = 4;
/// A walk taking more actions than this per step is looping.
const ACTIONS_PER_STEP: usize = 10;

/// `Official` when some step carries a 3.4 accept row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Era {
    Official,
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Read from the server's own state by the real handler.
    Server,
    /// Another main's quest or var, assumed. That main is walked on its own.
    External,
    /// A player action the client reports, assumed to happen once.
    Client,
    /// A global var only server group Lua writes, assumed once and needing the group's script.
    Group,
}

/// A client event a step needs.
///
/// Kinds are excel names, `QUEST_CONTENT_GADGET_STATE_CHANGE`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Touch {
    Talk(TalkId),
    Plot(u32),
    LuaNotify(Box<str>),
    Content(Box<str>),
    Cond(Box<str>),
    GroupVar { var: u32, groups: Box<[u32]> },
}

impl Touch {
    /// What the touchpoint totals group by.
    pub fn kind(&self) -> &str {
        match self {
            Self::Talk(_) => "talk",
            Self::Plot(_) => "plot",
            Self::LuaNotify(_) => "Lua notify",
            Self::Content(kind) | Self::Cond(kind) => kind,
            Self::GroupVar { .. } => "group Lua global var",
        }
    }
}

impl fmt::Display for Touch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Talk(talk) => write!(f, "talk {talk}"),
            Self::Plot(plot) => write!(f, "plot {plot}"),
            Self::LuaNotify(key) => write!(f, "Lua notify {key}"),
            Self::Content(kind) | Self::Cond(kind) => f.write_str(kind),
            Self::GroupVar { var, groups } => {
                let groups: Vec<String> = groups.iter().map(u32::to_string).collect();
                write!(f, "global var {var} of group {}", groups.join(", "))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touchpoint {
    pub quest: QuestId,
    pub touch: Touch,
}

/// Why a chain stops.
///
/// A kind is the excel name of the cond or content that never holds.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stall {
    NoAcceptRow,
    AcceptNeverHolds(Box<str>),
    GlobalVarNeverSet(u32),
    /// A `FINISH_ITEM_GIVING` on a giving no exec in the pack opens, so no hand-in is offered.
    GivingNeverOpened(u32),
    TalkMissing(TalkId),
    TalkNeverBegins(TalkId),
    /// The talk an AND still needs, its begin conds clashing with a talk already played.
    ExclusiveTalks(TalkId),
    /// Used up before the step that needs it was live, or no script sends it often enough.
    Spent(Touch),
    ContentNeverHolds(Box<str>),
    Failed,
    NoFinishParent,
    Cycle,
}

impl Stall {
    /// The variant's name, what the report groups by.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NoAcceptRow => "NoAcceptRow",
            Self::AcceptNeverHolds(_) => "AcceptNeverHolds",
            Self::GlobalVarNeverSet(_) => "GlobalVarNeverSet",
            Self::GivingNeverOpened(_) => "GivingNeverOpened",
            Self::TalkMissing(_) => "TalkMissing",
            Self::TalkNeverBegins(_) => "TalkNeverBegins",
            Self::ExclusiveTalks(_) => "ExclusiveTalks",
            Self::Spent(_) => "Spent",
            Self::ContentNeverHolds(_) => "ContentNeverHolds",
            Self::Failed => "Failed",
            Self::NoFinishParent => "NoFinishParent",
            Self::Cycle => "Cycle",
        }
    }
}

impl fmt::Display for Stall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.kind();
        match self {
            Self::AcceptNeverHolds(name) | Self::ContentNeverHolds(name) => {
                write!(f, "{kind} `{name}`")
            }
            Self::GlobalVarNeverSet(key) => write!(f, "{kind} global var {key}"),
            Self::GivingNeverOpened(giving) => write!(f, "{kind} giving {giving}"),
            Self::TalkMissing(talk) | Self::TalkNeverBegins(talk) | Self::ExclusiveTalks(talk) => {
                write!(f, "{kind} talk {talk}")
            }
            Self::Spent(touch) => write!(f, "{kind} {touch}"),
            _ => f.write_str(kind),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    ReachesEnd,
    Stalls { step: QuestId, stall: Stall },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainReport {
    pub main: MainQuestId,
    pub era: Era,
    pub outcome: Outcome,
    pub touchpoints: Vec<Touchpoint>,
    pub external: Vec<Touchpoint>,
    /// Global vars group Lua writes, assumed set, each needing its groups' scripts.
    pub server_data: Vec<Touchpoint>,
    /// Times eight days were let pass for a time var.
    pub waits: u32,
    /// Talks whose finish exec the server refused, so no quest heard them.
    pub refused_talks: Vec<TalkId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Missing {
    Quest(QuestId),
    Group(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExecFinding {
    pub main: MainQuestId,
    pub quest: QuestId,
    pub kind: QuestExecType,
    pub missing: Missing,
}

/// One registry and the pack-wide lookups, shared by every main's walk.
pub struct ChainCheck {
    registry: Arc<Registry>,
    data: Arc<ResourcePack>,
    writers: Writers,
    /// The 7.2 client's groups per global var, for the vars no exec writes.
    var_groups: BTreeMap<u32, Box<[u32]>>,
    in_cycle: BTreeSet<QuestId>,
    /// `None` leaves every Lua key sendable and refuses every gadget talk.
    scripts: Option<Arc<GroupScripts>>,
}

impl ChainCheck {
    pub fn new(data: Arc<ResourcePack>) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(PLUGIN);
        let registry = registrar
            .finish()
            .expect("the quest plugin registers on its own");

        let writers = Writers::of(data.quest());
        let var_groups = data
            .quest()
            .global_vars
            .iter()
            .filter(|row| !row.groups.is_empty())
            .map(|row| (row.id, row.groups.as_slice().into()))
            .collect();
        let in_cycle = cycles(data.quest())
            .into_iter()
            .flatten()
            .map(StepEvent::quest)
            .collect();

        Self {
            registry: Arc::new(registry),
            data,
            writers,
            var_groups,
            in_cycle,
            scripts: None,
        }
    }

    pub fn with_scripts(self, scripts: GroupScripts) -> Self {
        Self { scripts: Some(Arc::new(scripts)), ..self }
    }

    pub fn walk(&self, main: MainQuestId) -> ChainReport {
        let mut walk = Walk::start(self, main);
        walk.run();

        walk.report()
    }

    fn cond_class(&self, main: MainQuestId, cond: &QuestCond) -> Class {
        let Some(kind) = cond.kind.known() else {
            return Class::Server;
        };

        let first = cond.params.first().copied().unwrap_or(0);

        match kind {
            QuestCondType::StateEqual
            | QuestCondType::StateNotEqual
            | QuestCondType::QuestStateNotEqual => self.quest_class(main, first),
            QuestCondType::StateInterval => {
                let second = cond.params.get(1).copied().unwrap_or(0);
                match self.quest_class(main, first) {
                    Class::Server => self.quest_class(main, second),
                    class => class,
                }
            }
            // The 3.4 siblings ignore `params[2]`; only this one reads another main's vars.
            QuestCondType::QuestVarNotEqual => match cond.named_parent() {
                Some(parent) if parent != main => Class::External,
                _ => self.quest_var_class(main, first),
            },
            QuestCondType::QuestVarEqual
            | QuestCondType::QuestVarGreater
            | QuestCondType::QuestVarLess => self.quest_var_class(main, first),
            QuestCondType::QuestGlobalVarEqual
            | QuestCondType::QuestGlobalVarGreater
            | QuestCondType::QuestGlobalVarLess
            | QuestCondType::QuestGlobalVarNotEqual => self.global_class(main, first),
            QuestCondType::PackHaveItem
            | QuestCondType::HistoryGotAnyItem
            | QuestCondType::ItemNumEqual
            | QuestCondType::ItemNumGreater => self.item_class(main, first),
            QuestCondType::ItemNumLessThan
            | QuestCondType::ItemNumLess
            | QuestCondType::PlayerLevelEqualGreater
            | QuestCondType::OpenStateEqual => Class::Server,
            QuestCondType::TimeVarGtEq | QuestCondType::TimeVarPassDay => main_class(main, first),
            _ => Class::Client,
        }
    }

    fn content_class(&self, main: MainQuestId, content: &QuestContent) -> Class {
        let Some(kind) = content.kind.known() else {
            return Class::Server;
        };

        let first = content.params.first().copied().unwrap_or(0);

        match kind {
            QuestContentType::QuestStateEqual | QuestContentType::QuestStateNotEqual => {
                self.quest_class(main, first)
            }
            QuestContentType::QuestGlobalVarEqual
            | QuestContentType::QuestGlobalVarGreater
            | QuestContentType::QuestGlobalVarLess
            | QuestContentType::QuestGlobalVarNotEqual => self.global_class(main, first),
            QuestContentType::ObtainItem
            | QuestContentType::ItemNumEqual
            | QuestContentType::ItemNumGreater => self.item_class(main, first),
            QuestContentType::AddQuestProgress => self.progress_class(main, first),
            QuestContentType::TimeVarGtEq
            | QuestContentType::TimeVarPassDay
            | QuestContentType::TimeVarPassRefreshPolicy => main_class(main, first),
            QuestContentType::QuestVarEqual
            | QuestContentType::QuestVarGreater
            | QuestContentType::QuestVarLess
            | QuestContentType::QuestVarNotEqual => self.quest_var_class(main, first),
            QuestContentType::PlayerLevelUp
            | QuestContentType::ItemLessThan
            | QuestContentType::ItemNumLess => Class::Server,
            _ => Class::Client,
        }
    }

    /// A quest of another main is external.
    ///
    /// One with no row stays the server's, a data gap.
    fn quest_class(&self, main: MainQuestId, quest: i64) -> Class {
        let row = u32::try_from(quest)
            .ok()
            .and_then(|quest| self.data.quest().subs.get(QuestId(quest)));
        match row {
            Some(row) if row.main != main => Class::External,
            _ => Class::Server,
        }
    }

    /// A quest var no exec writes is the 7.2 client's quest Lua's: `QuestUpdateQuestVarReq`.
    fn quest_var_class(&self, main: MainQuestId, index: i64) -> Class {
        let written = u32::try_from(index)
            .is_ok_and(|index| self.writers.quest_vars.contains(&(main, index)));
        if written {
            Class::Server
        } else {
            Class::Client
        }
    }

    /// A var no exec writes but the 7.2 client lists groups against is the groups' Lua's to set.
    fn global_class(&self, main: MainQuestId, key: i64) -> Class {
        let group_only = u32::try_from(key).is_ok_and(|key| {
            !self.writers.global_vars.contains_key(&key) && self.var_groups.contains_key(&key)
        });

        if group_only {
            Class::Group
        } else {
            written_elsewhere(&self.writers.global_vars, main, key)
        }
    }

    /// The giving of a `FINISH_ITEM_GIVING` content when nothing in the pack opens it.
    fn unopened_giving(&self, content: &QuestContent) -> Option<u32> {
        if content.kind.known() != Some(QuestContentType::FinishItemGiving) {
            return None;
        }
        let giving = u32::try_from(*content.params.first()?).ok()?;

        (!self.writers.givings.contains(&giving)).then_some(giving)
    }

    fn group_touch(&self, key: i64) -> Touch {
        let var = u32::try_from(key).unwrap_or(0);
        let groups = self.var_groups.get(&var).cloned().unwrap_or_default();

        Touch::GroupVar { var, groups }
    }

    fn progress_class(&self, main: MainQuestId, id: i64) -> Class {
        written_elsewhere(&self.writers.progress, main, id)
    }

    /// An item no step grants comes from the world, so the player picking it up is a touchpoint.
    fn item_class(&self, main: MainQuestId, item: i64) -> Class {
        let granted =
            u32::try_from(item).is_ok_and(|item| self.writers.granted.contains_key(&item));
        if granted {
            written_elsewhere(&self.writers.granted, main, item)
        } else {
            Class::Client
        }
    }
}

/// External when only other mains write `key`.
///
/// Nobody writing it leaves it the server's.
fn written_elsewhere(
    writers: &BTreeMap<u32, BTreeSet<MainQuestId>>,
    main: MainQuestId,
    key: i64,
) -> Class {
    let writers = u32::try_from(key).ok().and_then(|key| writers.get(&key));
    match writers {
        Some(mains) if !mains.contains(&main) => Class::External,
        _ => Class::Server,
    }
}

/// A time var's `params[0]` names its main.
///
/// 0 is the step's own.
fn main_class(main: MainQuestId, named: i64) -> Class {
    if named == 0 || named == i64::from(main.0) {
        Class::Server
    } else {
        Class::External
    }
}

/// Every write the pack's execs can make, read once.
#[derive(Default)]
struct Writers {
    quest_vars: BTreeSet<(MainQuestId, u32)>,
    /// Each global var's writers, by the main of the step or talk that writes it.
    global_vars: BTreeMap<u32, BTreeSet<MainQuestId>>,
    /// Each `ADD_QUEST_PROGRESS` id's producers, by the main of the step whose exec adds it.
    progress: BTreeMap<u32, BTreeSet<MainQuestId>>,
    /// Each item's granters, by the main of the step whose gain items hold it.
    granted: BTreeMap<u32, BTreeSet<MainQuestId>>,
    /// Every giving a quest exec opens. No 7.2 step hands in to one only an activity opens.
    givings: BTreeSet<u32>,
    /// Each on demand group's registrars, by the main of the step or talk whose exec does it.
    registrars: BTreeMap<u32, BTreeSet<MainQuestId>>,
}

impl Writers {
    fn of(tables: &QuestTables) -> Self {
        let mut writers = Self::default();
        for sub in tables.subs.iter() {
            for gain in &sub.gain_items {
                let granters = writers.granted.entry(gain.item.0).or_default();
                granters.insert(sub.main);
            }

            let begin = sub.accept.iter().flat_map(|accept| &accept.begin_exec);

            for exec in begin.chain(&sub.finish_exec).chain(&sub.fail_exec) {
                writers.quest_exec(sub.main, exec);
            }
        }

        for talk in tables.talk.talks.iter() {
            for exec in &talk.finish_exec {
                writers.talk_exec(talk.quest_id, exec);
            }
        }

        // A commission registers its groups itself, so no main is named for them.
        for task in tables.daily.tasks.iter() {
            for group in &task.new_group_vec {
                let registrars = writers.registrars.entry(group.0).or_default();
                registrars.insert(MainQuestId::default());
            }
        }

        writers
    }

    fn quest_exec(&mut self, main: MainQuestId, exec: &QuestExec) {
        for group in registered_groups(exec) {
            self.registrars.entry(group).or_default().insert(main);
        }

        let params = ExecParams::of(exec);
        let indexes = match exec.kind.known() {
            Some(
                QuestExecType::SetQuestVar
                | QuestExecType::IncQuestVar
                | QuestExecType::DecQuestVar
                | QuestExecType::RandomQuestVar
                | QuestExecType::RandomClosedQuestVar,
            ) => params.u32(0).map(|index| vec![index]),
            Some(QuestExecType::BatchSetQuestVar | QuestExecType::UniqueRandomQuestVar) => {
                params.list(0, &[','])
            }
            Some(QuestExecType::ActiveItemGiving) => {
                if let Ok(giving) = params.u32(0) {
                    self.givings.insert(giving);
                }
                return;
            }
            Some(QuestExecType::AddQuestProgress) => {
                if let Ok(id) = params.u32(0) {
                    self.progress.entry(id).or_default().insert(main);
                }
                return;
            }
            Some(
                QuestExecType::SetQuestGlobalVar
                | QuestExecType::IncQuestGlobalVar
                | QuestExecType::DecQuestGlobalVar,
            ) => {
                if let Ok(key) = params.u32(0) {
                    self.global_vars.entry(key).or_default().insert(main);
                }
                return;
            }
            _ => return,
        };

        let indexes = indexes.unwrap_or_default().into_iter();
        self.quest_vars.extend(indexes.map(|index| (main, index)));
    }

    /// A talk's quest var exec names its main in `params[2]`.
    fn talk_exec(&mut self, talk_main: MainQuestId, exec: &TalkExec) {
        let params = ExecParams::new(&exec.params);
        match exec.kind.known() {
            Some(
                TalkExecType::SetQuestVar | TalkExecType::IncQuestVar | TalkExecType::DecQuestVar,
            ) => {
                if let (Ok(index), Ok(main)) = (params.u32(0), params.u32(2)) {
                    self.quest_vars.insert((MainQuestId(main), index));
                }
            }
            Some(
                TalkExecType::SetQuestGlobalVar
                | TalkExecType::IncQuestGlobalVar
                | TalkExecType::DecQuestGlobalVar,
            ) => {
                if let Ok(key) = params.u32(0) {
                    self.global_vars.entry(key).or_default().insert(talk_main);
                }
            }
            _ => {}
        }
    }
}

/// The groups an exec registers, none for any other exec.
fn registered_groups(exec: &QuestExec) -> Vec<u32> {
    let index = match exec.kind.known() {
        Some(QuestExecType::RegisterDynamicGroupOnly) => 0,
        Some(QuestExecType::RegisterDynamicGroup) => 1,
        _ => return Vec::new(),
    };

    let groups = ExecParams::of(exec).trimmed_list(index, &[',']);
    groups.unwrap_or_default()
}

/// What the walk already used: a talk or key fired, a content driven, an accept made.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Spent {
    Talk(TalkId),
    /// A talk heard for a step's finish content.
    Heard(QuestId, TalkId),
    Lua(Box<str>),
    Content(QuestId, usize),
    Accept(QuestId),
}

/// One main's walk in its own world.
struct Walk<'a> {
    check: &'a ChainCheck,
    data: Arc<ResourcePack>,
    main: MainQuestId,
    steps: Vec<QuestId>,
    world: World,
    react: Schedule,
    player: Entity,
    spent: BTreeSet<Spent>,
    touchpoints: Vec<Touchpoint>,
    external: Vec<Touchpoint>,
    server_data: Vec<Touchpoint>,
    refused_talks: Vec<TalkId>,
    waits: u32,
    tripped: bool,
    /// Steps seen finished or failed, so one live again was rolled back.
    ended_once: BTreeSet<QuestId>,
    /// Steps whose finish exec only rolls a quest back, the branch a player declines.
    declines: BTreeSet<QuestId>,
    /// Client accept conds counted true once. As a state, they hold for every later accept.
    held_conds: BTreeSet<CondKey>,
    /// Quest var indexes a played talk's begin conds read, which the client may no longer pick.
    vars_read: BTreeSet<u32>,
    /// Times each Lua key was raised.
    raised: BTreeMap<Box<str>, u32>,
    /// The first step raising a key more often than the scripts send it.
    overdrawn: Option<(QuestId, Box<str>)>,
    /// Groups an ended step's exec unregistered last.
    unregistered: BTreeSet<u32>,
    /// Groups an exec of this walk registered.
    registered: BTreeSet<u32>,
}

/// The pack's group scripts, for `loaded_gadget`.
#[derive(Resource)]
struct LoadedScripts(Arc<GroupScripts>);

/// A cond by kind and params, as `held_conds` remembers it.
type CondKey = (Box<str>, Vec<i64>);

fn cond_key(cond: &QuestCond) -> CondKey {
    (type_name(&cond.kind), cond.params.clone())
}

/// Marks assumable conds true in order until the comb holds, returning the marked indexes.
fn assume_until_met(comb: LogicType, holds: &mut [bool], assumable: &[bool]) -> Vec<usize> {
    let mut used = Vec::new();
    let open: Vec<usize> = (0..assumable.len())
        .filter(|&index| assumable[index] && !holds[index])
        .collect();
    for index in open {
        holds[index] = true;
        used.push(index);

        if comb.eval(holds) {
            break;
        }
    }

    used
}

/// How each cond of an accept row stands.
struct CondProbe {
    holds: Vec<bool>,
    assumable: Vec<bool>,
    leans_on_held: bool,
}

/// Which accepts an action pass may make.
///
/// The server's own come before any player action.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Accepts {
    Unassisted,
    Any,
}

/// Whether a pass fires an event that would fail its step rather than finish it.
///
/// `Wait` holds it until nothing else moves, as a player meets the step's other objectives first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Failing {
    Wait,
    Fire,
}

impl<'a> Walk<'a> {
    fn start(check: &'a ChainCheck, main: MainQuestId) -> Self {
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: check.data.clone(),
            now: START,
        };

        let parts = check.registry.new_world(&init, &|_| {});
        let (mut world, react) = (parts.world, parts.react);
        let reads = WorldReads {
            talk_gadget: loaded_gadget,
            ..WorldReads::of(&world)
        };

        world.insert_resource(reads);
        if let Some(scripts) = &check.scripts {
            world.insert_resource(LoadedScripts(scripts.clone()));
        }

        let player = check
            .registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .expect("an empty save restores");
        set_prop(&mut world, player, PlayerProp::PlayerLevel, PLAYER_LEVEL);

        let steps = check.data.quest().subs_of(main).to_vec();
        let declines = steps
            .iter()
            .copied()
            .filter(|&step| declines(check.data.quest(), step))
            .collect();

        Self {
            check,
            data: check.data.clone(),
            main,
            steps,
            world,
            react,
            player,
            spent: BTreeSet::new(),
            touchpoints: Vec::new(),
            external: Vec::new(),
            server_data: Vec::new(),
            refused_talks: Vec::new(),
            waits: 0,
            tripped: false,
            ended_once: BTreeSet::new(),
            declines,
            held_conds: BTreeSet::new(),
            vars_read: BTreeSet::new(),
            raised: BTreeMap::new(),
            overdrawn: None,
            unregistered: BTreeSet::new(),
            registered: BTreeSet::new(),
        }
    }

    fn run(&mut self) {
        let entrance = self.data.quest().entrances_of(self.main).first();
        let Some(&first) = entrance.or(self.steps.first()) else {
            return;
        };

        if let Some(point) = entry_point(&self.data.quest().coop, &self.steps, first) {
            coop::enter_reached_point(&mut self.world, self.player, point);
            self.settled();
        }

        if self.state(first) == QuestState::None
            && force_accept(&mut self.world, self.player, first, Gate::Skip).is_err()
        {
            return;
        }

        self.spent.insert(Spent::Accept(first));
        self.hold_client_conds(first);
        self.settled();

        for _ in 0..self.steps.len() * ACTIONS_PER_STEP {
            if self.tripped || self.ended() {
                return;
            }
            if !self.act() && !self.wait() {
                return;
            }
        }

        self.tripped = true;
    }

    fn settled(&mut self) {
        let routes = self.check.registry.routes();
        let report = settle(
            &mut self.world,
            routes,
            &mut self.react,
            SettleLimits::default(),
        );
        self.tripped |= report.tripped.is_some();
    }

    fn ended(&self) -> bool {
        parent_state(&self.world, self.player, self.main)
            .is_some_and(|parent| parent != ParentQuestState::None)
    }

    fn state(&self, quest: QuestId) -> QuestState {
        state(&self.world, self.player, quest)
    }

    /// One action, lowest step first: an unassisted accept, a client event, any accept, the rest.
    ///
    /// The rest: a side talk, an event that fails its step, a decline.
    fn act(&mut self) -> bool {
        self.note_ended();
        let steps = self.steps.clone();
        let (declining, moving): (Vec<QuestId>, Vec<QuestId>) =
            steps.iter().partition(|step| self.declines.contains(step));

        let acted = steps
            .iter()
            .any(|&step| self.try_accept(step, Accepts::Unassisted))
            || moving
                .iter()
                .any(|&step| self.try_finish(step, Failing::Wait))
            || steps
                .iter()
                .any(|&step| self.try_accept(step, Accepts::Any))
            || self.try_side_talk()
            || moving
                .iter()
                .any(|&step| self.try_finish(step, Failing::Fire))
            || declining
                .iter()
                .any(|&step| self.try_finish(step, Failing::Fire));
        if acted {
            self.settled();
        }

        acted
    }

    /// A talk of this main no content names but whose exec writes a var, as players take them.
    fn try_side_talk(&mut self) -> bool {
        let live = self.first_in(QuestState::Unfinished);
        let Some(step) = live.or_else(|| self.first_in(QuestState::None)) else {
            return false;
        };

        let data = self.data.clone();
        let talks = data.quest().talk.talks_of(self.main);

        talks
            .iter()
            .filter(|&&talk| writes_vars(data.quest(), talk))
            .any(|&talk| self.play(step, talk))
    }

    fn note_ended(&mut self) {
        let ended: Vec<QuestId> = self
            .steps
            .iter()
            .copied()
            .filter(|&step| matches!(self.state(step), QuestState::Finished | QuestState::Failed))
            .collect();
        for &step in &ended {
            if !self.ended_once.contains(&step) {
                self.note_group_execs(step);
            }
        }

        self.ended_once.extend(ended);
    }

    /// Tracks the dynamic groups the step's finish or fail exec registers and unregisters.
    fn note_group_execs(&mut self, step: QuestId) {
        let data = self.data.clone();
        let Some(row) = data.quest().subs.get(step) else {
            return;
        };

        let execs = match self.state(step) {
            QuestState::Failed => &row.fail_exec,
            _ => &row.finish_exec,
        };

        for exec in execs {
            for group in registered_groups(exec) {
                self.registered.insert(group);
                self.unregistered.remove(&group);
            }

            if exec.kind.known() == Some(QuestExecType::UnregisterDynamicGroup) {
                let groups = ExecParams::of(exec).trimmed_list(0, &[',']);
                self.unregistered.extend(groups.unwrap_or_default());
            }
        }
    }

    /// Whether the group stands in the scene as far as this walk's execs tell.
    ///
    /// Another main's register is assumed to have run.
    fn stands(&self, group: u32) -> bool {
        if self.unregistered.contains(&group) {
            return false;
        }

        let waits = self
            .check
            .scripts
            .as_ref()
            .is_some_and(|scripts| scripts.waits_for_register(group));
        if !waits || self.registered.contains(&group) || self.begun_registers(group) {
            return true;
        }

        let registrars = self.check.writers.registrars.get(&group);
        registrars.is_some_and(|mains| mains.iter().any(|&main| main != self.main))
    }

    /// Whether a step that began here registers the group with its begin exec.
    fn begun_registers(&self, group: u32) -> bool {
        self.steps.iter().any(|&step| {
            let accept = self
                .data
                .quest()
                .subs
                .get(step)
                .and_then(|row| row.accept.as_ref());
            let begins = accept.iter().flat_map(|accept| &accept.begin_exec);

            self.state(step) != QuestState::None
                && begins
                    .flat_map(registered_groups)
                    .any(|registered| registered == group)
        })
    }

    fn progress(&self, quest: QuestId) -> Vec<u32> {
        let book = self.world.get::<QuestBook>(self.player);
        let live = book.and_then(|book| book.quest(quest));

        live.map_or_else(Vec::new, |live| live.finish_progress.clone())
    }

    /// Whether the step's fail comb holds once `content`'s event counts among its fail contents.
    fn would_fail(&self, step: QuestId, content: &QuestContent) -> bool {
        let Some(row) = self.data.quest().subs.get(step) else {
            return false;
        };

        let book = self.world.get::<QuestBook>(self.player);
        let live = book.and_then(|book| book.quest(step));
        let progress = live.map_or(&[][..], |live| &live.fail_progress[..]);
        let holds: Vec<bool> = row
            .fail_cond
            .iter()
            .enumerate()
            .map(|(index, fail)| {
                let count = progress.get(index).copied().unwrap_or(0);
                same_event(fail, content) || count >= fail.target()
            })
            .collect();

        holds.contains(&true) && row.fail_cond_comb.eval(&holds)
    }

    fn reached(&self, quest: QuestId, contents: &[QuestContent]) -> Vec<bool> {
        let progress = self.progress(quest);
        let reached = |(index, content): (usize, &QuestContent)| {
            progress
                .get(index)
                .is_some_and(|&count| count >= content.target())
        };

        contents.iter().enumerate().map(reached).collect()
    }

    fn try_finish(&mut self, step: QuestId, failing: Failing) -> bool {
        if self.state(step) != QuestState::Unfinished {
            return false;
        }

        let data = self.data.clone();
        let Some(row) = data.quest().subs.get(step) else {
            return false;
        };

        let progress = self.progress(step);
        let reached = self.reached(step, &row.finish_cond);
        for (index, content) in row.finish_cond.iter().enumerate() {
            if reached[index] {
                continue;
            }

            let mut with_it = reached.clone();
            with_it[index] = true;
            let finishes = row.finish_cond_comb.eval(&with_it);
            if failing == Failing::Wait && !finishes && self.would_fail(step, content) {
                continue;
            }

            let count = progress.get(index).copied().unwrap_or(0);
            let times = content.target() - count;
            let acted = match self.check.content_class(self.main, content) {
                Class::Server => false,
                Class::Client => self.drive(step, index, content, times),
                class => self.assume_content(step, index, content, class),
            };

            if acted {
                return true;
            }
        }

        false
    }

    /// Fires the content's event: a plot or Lua key once per content, a talk once per step.
    ///
    /// A plot or Lua key counted `times` more is raised that often.
    fn drive(&mut self, step: QuestId, index: usize, content: &QuestContent, times: u32) -> bool {
        if self.check.unopened_giving(content).is_some() {
            return false;
        }

        // Assumes the client or group sends it again for this step.
        match content.kind.known() {
            Some(QuestContentType::CompleteTalk) => self.hear(step, first_talk(&content.params)),
            Some(QuestContentType::CompleteAnyTalk) => {
                let listed = listed_talks(&content.param_str);
                listed.into_iter().any(|talk| self.hear(step, talk))
            }
            Some(QuestContentType::FinishPlot) => {
                let plot = content.params.first().copied().unwrap_or(0);
                let plot = u32::try_from(plot).unwrap_or(0);
                if plot == 0 || !self.spent.insert(Spent::Content(step, index)) {
                    return false;
                }

                for _ in 0..times {
                    finish_plot(&mut self.world, self.player, plot);
                }

                self.touch(step, Touch::Plot(plot));

                true
            }
            Some(QuestContentType::LuaNotify) => {
                if !self.can_raise(&content.param_str)
                    || !self.spent.insert(Spent::Content(step, index))
                {
                    return false;
                }

                self.raise(step, &content.param_str, times);

                true
            }
            _ => self.assume_content(step, index, content, Class::Client),
        }
    }

    fn assume_content(
        &mut self,
        step: QuestId,
        index: usize,
        content: &QuestContent,
        class: Class,
    ) -> bool {
        if !self.spent.insert(Spent::Content(step, index)) {
            return false;
        }

        reach(&mut self.world, self.player, step, index);

        let touch = Touch::Content(type_name(&content.kind));
        match class {
            Class::External => self.external.push(Touchpoint { quest: step, touch }),
            Class::Group => {
                let first = content.params.first().copied().unwrap_or(0);
                let touch = self.check.group_touch(first);
                self.server_data.push(Touchpoint { quest: step, touch });
            }
            Class::Server | Class::Client => self.touch(step, touch),
        }

        true
    }

    fn touch(&mut self, quest: QuestId, touch: Touch) {
        self.touchpoints.push(Touchpoint { quest, touch });
    }

    /// The talk through `on_talk`, its finish execs run, only once and while its begin conds hold.
    fn play(&mut self, step: QuestId, talk: TalkId) -> bool {
        if self.spent.contains(&Spent::Talk(talk)) {
            return false;
        }

        if !self.can_begin(talk) && !self.pick_client_vars(step, talk) {
            return false;
        }

        self.spent.insert(Spent::Talk(talk));
        self.note_vars_read(talk);
        self.talk_to(step, talk);

        true
    }

    /// Plays a talk a live step finishes on, once per step, again if its begin conds hold.
    fn hear(&mut self, step: QuestId, talk: TalkId) -> bool {
        if self.spent.contains(&Spent::Heard(step, talk)) {
            return false;
        }

        if self.spent.contains(&Spent::Talk(talk)) {
            if !self.can_begin(talk) || self.reads_gadget_talk_state(talk) {
                return false;
            }
            self.talk_to(step, talk);
        } else if !self.play(step, talk) {
            return false;
        }

        self.spent.insert(Spent::Heard(step, talk));

        true
    }

    fn talk_to(&mut self, step: QuestId, talk: TalkId) {
        let refused = on_talk(&mut self.world, self.player, NPC, talk).is_err();
        if refused && !self.refused_talks.contains(&talk) {
            self.refused_talks.push(talk);
        }
        self.touch(step, Touch::Talk(talk));
    }

    /// A replay can't tell whether the first play's `SET_GADGET_STATE` still lets it begin.
    fn reads_gadget_talk_state(&self, talk: TalkId) -> bool {
        let row = self.data.quest().talk.talks.get(talk);
        let conds = row.map_or(&[][..], |row| &row.begin_cond[..]);

        conds
            .iter()
            .any(|cond| cond.kind.known() == Some(QuestCondType::GadgetTalkStateEqual))
    }

    /// Raises a Lua key, noting a raise past what the scripts send.
    fn raise(&mut self, step: QuestId, key: &str, times: u32) {
        self.spent.insert(Spent::Lua(key.into()));
        for _ in 0..times {
            lua_notify(&mut self.world, self.player, key);
        }

        self.touch(step, Touch::LuaNotify(key.into()));

        let raised = self.raised.entry(key.into()).or_default();
        *raised += times;
        let sends = self
            .check
            .scripts
            .as_ref()
            .map(|scripts| scripts.sends(key));
        if self.overdrawn.is_none() && sends.is_some_and(|sends| !sends.covers(*raised)) {
            self.overdrawn = Some((step, key.into()));
        }
    }

    /// Whether a group that sends the key stands there; unnamed keys go by `<group><n>`.
    fn can_raise(&self, key: &str) -> bool {
        let named = self
            .check
            .scripts
            .as_ref()
            .map(|scripts| scripts.senders(key));
        if let Some(senders) = named.filter(|senders| !senders.is_empty()) {
            return senders.iter().any(|&group| self.stands(group));
        }

        let digits = key.bytes().all(|byte| byte.is_ascii_digit());
        let of_group = |group: &u32| {
            let rest = key.strip_prefix(&*group.to_string());
            rest.is_some_and(|rest| !rest.is_empty())
        };

        !(digits && self.unregistered.iter().any(of_group))
    }

    /// Sets the client-only vars a talk lacks, as the client's `QuestUpdateQuestVarReq` would.
    fn pick_client_vars(&mut self, step: QuestId, talk: TalkId) -> bool {
        let data = self.data.clone();
        let Some(row) = data.quest().talk.talks.get(talk) else {
            return false;
        };

        let mut picks = Vec::new();
        let mut holds = Vec::with_capacity(row.begin_cond.len());
        for talk_cond in &row.begin_cond {
            let pick = self.client_var_pick(talk_cond);
            holds.push(pick.is_some() || self.talk_cond_holds(row, talk_cond));
            picks.extend(pick);
        }

        if picks.is_empty() || !row.begin_cond_comb.eval(&holds) {
            return false;
        }

        let writes: Vec<VarWrite> = picks
            .iter()
            .map(|&(index, value)| VarWrite { index, value, op: VarOp::Set })
            .collect();
        if write_quest_vars(&mut self.world, self.player, self.main, &writes).is_err() {
            return false;
        }

        self.settled();

        let touch = Touch::Cond(QuestCondType::QuestVarEqual.excel_name().into());
        self.touch(step, touch);

        true
    }

    /// The index and value of an unmet `QUEST_VAR_EQUAL` on an unset var only the client writes.
    fn client_var_pick(&self, talk_cond: &TalkCond) -> Option<(usize, i32)> {
        if talk_cond.kind.known() != Some(QuestCondType::QuestVarEqual) {
            return None;
        }

        let named = talk_cond.number(2).unwrap_or(0);
        let own = named == 0 || named == i64::from(self.main.0);
        let index = talk_cond.number(0)?;
        let value = i32::try_from(talk_cond.number(1)?).ok()?;
        let client_written = self.check.quest_var_class(self.main, index) == Class::Client;
        let unread = u32::try_from(index).is_ok_and(|index| !self.vars_read.contains(&index));
        let slot = usize::try_from(index).ok()?;
        let unset = quest_var(&self.world, self.player, self.main, slot) == Some(0);

        (own && client_written && unread && unset && value != 0).then_some((slot, value))
    }

    fn note_vars_read(&mut self, talk: TalkId) {
        let Some(row) = self.data.quest().talk.talks.get(talk) else {
            return;
        };

        let read = row.begin_cond.iter().filter(|cond| {
            let kind = cond.kind.known().map(Kind::Cond);
            kind.is_some_and(Kind::reads_quest_var)
        });

        let indexes: Vec<u32> = read
            .filter_map(|cond| u32::try_from(cond.number(0)?).ok())
            .collect();
        self.vars_read.extend(indexes);
    }

    fn can_begin(&self, talk: TalkId) -> bool {
        let Some(row) = self.data.quest().talk.talks.get(talk) else {
            return false;
        };
        let holds: Vec<bool> = row
            .begin_cond
            .iter()
            .map(|cond| self.talk_cond_holds(row, cond))
            .collect();

        row.begin_cond_comb.eval(&holds)
    }

    /// The 7.2 client's begin cond check, through the server's own cond handlers.
    fn talk_cond_holds(&self, row: &TalkRow, talk_cond: &TalkCond) -> bool {
        let main = if row.quest_id.0 == 0 {
            self.main
        } else {
            row.quest_id
        };

        let cond = QuestCond {
            kind: talk_cond.kind.clone(),
            params: (0..talk_cond.params.len())
                .map(|index| talk_cond.number(index).unwrap_or(0))
                .collect(),
            ..QuestCond::default()
        };

        let reads_vars = cond
            .kind
            .known()
            .is_some_and(|kind| Kind::Cond(kind).reads_quest_var());

        // A talk's var cond reads the vars as they stand, so two clashing talks never both begin.
        match self.check.cond_class(self.main, &cond) {
            _ if reads_vars => main != self.main || self.holds(QuestId(0), main, &cond),
            Class::Server => self.holds(QuestId(0), main, &cond),
            Class::External | Class::Client | Class::Group => true,
        }
    }

    fn holds(&self, quest: QuestId, main: MainQuestId, cond: &QuestCond) -> bool {
        let cx = CondCx {
            world: &self.world,
            player: self.player,
            quest,
            main,
        };
        cond::holds(&cx, cond)
    }

    /// Whether a client or external cond can be counted true now.
    fn can_assume(&self, cond: &QuestCond, class: Class) -> bool {
        if class == Class::External {
            return true;
        }

        match cond.kind.known() {
            Some(QuestCondType::CompleteTalk) => {
                let talk = first_talk(&cond.params);
                !self.spent.contains(&Spent::Talk(talk)) && self.can_begin(talk)
            }
            Some(QuestCondType::LuaNotify) => {
                let key = lua_key(cond);
                !self.spent.contains(&Spent::Lua(key.clone())) && self.can_raise(&key)
            }
            _ => true,
        }
    }

    /// Accepts a step whose conds hold, its client and external ones counted true, once each.
    fn try_accept(&mut self, step: QuestId, accepts: Accepts) -> bool {
        if self.spent.contains(&Spent::Accept(step)) || self.state(step) != QuestState::None {
            return false;
        }

        let data = self.data.clone();
        let Some(row) = data
            .quest()
            .subs
            .get(step)
            .and_then(|row| row.accept.as_ref())
        else {
            return false;
        };

        let CondProbe { mut holds, assumable, leans_on_held } = self.probe_conds(step, &row.conds);

        if row.cond_comb.eval(&holds) {
            self.spent.insert(Spent::Accept(step));
            // A held client cond is only assumed, so that accept is a GM one.
            if leans_on_held {
                return force_accept(&mut self.world, self.player, step, Gate::Skip).is_ok();
            }
            return accept(&mut self.world, self.player, step, AcceptSource::Cond).is_ok();
        }

        let used = assume_until_met(row.cond_comb, &mut holds, &assumable);
        if !row.cond_comb.eval(&holds) {
            return false;
        }

        if self.is_assisted(&row.conds, &used) && accepts == Accepts::Unassisted {
            return false;
        }

        self.spent.insert(Spent::Accept(step));
        for index in used {
            self.assume_cond(step, &row.conds[index]);
        }

        self.settled();
        if self.state(step) == QuestState::None {
            let forced = force_accept(&mut self.world, self.player, step, Gate::Skip);
            return forced.is_ok();
        }

        true
    }

    /// Which conds of an accept row hold now, and which could be assumed.
    ///
    /// Also whether one leans on a held client cond.
    fn probe_conds(&self, step: QuestId, conds: &[QuestCond]) -> CondProbe {
        let mut probe = CondProbe {
            holds: Vec::with_capacity(conds.len()),
            assumable: Vec::with_capacity(conds.len()),
            leans_on_held: false,
        };
        for cond in conds {
            match self.check.cond_class(self.main, cond) {
                Class::Server => {
                    probe.holds.push(self.holds(step, self.main, cond));
                    probe.assumable.push(false);
                }
                Class::Group => {
                    probe.holds.push(self.holds(step, self.main, cond));
                    probe.assumable.push(true);
                }
                class => {
                    let held = class == Class::Client && self.held_conds.contains(&cond_key(cond));
                    probe.leans_on_held |= held;
                    probe.holds.push(held);
                    probe.assumable.push(self.can_assume(cond, class));
                }
            }
        }

        probe
    }

    /// Whether an assumed cond is a client or group one, which an unassisted pass refuses.
    fn is_assisted(&self, conds: &[QuestCond], used: &[usize]) -> bool {
        used.iter().any(|&index| {
            let class = self.check.cond_class(self.main, &conds[index]);
            matches!(class, Class::Client | Class::Group)
        })
    }

    fn assume_cond(&mut self, step: QuestId, cond: &QuestCond) {
        let touch = Touch::Cond(type_name(&cond.kind));
        match self.check.cond_class(self.main, cond) {
            Class::External => {
                self.external.push(Touchpoint { quest: step, touch });
                return;
            }
            Class::Group => {
                let first = cond.params.first().copied().unwrap_or(0);
                let touch = self.check.group_touch(first);
                self.server_data.push(Touchpoint { quest: step, touch });
                return;
            }
            Class::Server | Class::Client => {}
        }

        self.hold(cond);

        match cond.kind.known() {
            Some(QuestCondType::CompleteTalk) => {
                self.play(step, first_talk(&cond.params));
            }
            Some(QuestCondType::LuaNotify) => self.raise(step, &lua_key(cond), 1),
            _ => self.touch(step, touch),
        }
    }

    /// A Lua key is an event, not a state, so it is never held past its own accept.
    fn hold(&mut self, cond: &QuestCond) {
        if cond.kind.known() != Some(QuestCondType::LuaNotify) {
            self.held_conds.insert(cond_key(cond));
        }
    }

    /// The first step's client conds hold for the steps co-accepted with it later.
    fn hold_client_conds(&mut self, first: QuestId) {
        let data = self.data.clone();
        let Some(accept) = data
            .quest()
            .subs
            .get(first)
            .and_then(|row| row.accept.as_ref())
        else {
            return;
        };

        for cond in &accept.conds {
            if self.check.cond_class(self.main, cond) == Class::Client {
                self.hold(cond);
            }
        }
    }

    /// Lets eight days pass when a step waits on a time var.
    ///
    /// The time var timer does the rest.
    fn wait(&mut self) -> bool {
        if self.waits >= MAX_WAITS || !self.waits_on_time() {
            return false;
        }

        self.waits += 1;

        let now = self.world.resource::<WallClock>().now();
        let later = UnixMillis(now.0 + WAIT_MS);
        self.world.resource_mut::<WallClock>().set(later);
        fire_due(&mut self.world, &mut |_| {});
        self.settled();

        true
    }

    fn waits_on_time(&self) -> bool {
        let quests = self.data.quest();
        let timed_content = |content: &QuestContent| {
            matches!(
                content.kind.known(),
                Some(
                    QuestContentType::TimeVarGtEq
                        | QuestContentType::TimeVarPassDay
                        | QuestContentType::TimeVarPassRefreshPolicy
                )
            )
        };

        let timed_cond = |cond: &QuestCond| {
            matches!(
                cond.kind.known(),
                Some(QuestCondType::TimeVarGtEq | QuestCondType::TimeVarPassDay)
            )
        };

        self.steps.iter().any(|&step| {
            let Some(row) = quests.subs.get(step) else {
                return false;
            };
            match self.state(step) {
                QuestState::Unfinished => row.finish_cond.iter().any(timed_content),
                QuestState::None => row
                    .accept
                    .as_ref()
                    .is_some_and(|accept| accept.conds.iter().any(timed_cond)),
                _ => false,
            }
        })
    }

    fn report(mut self) -> ChainReport {
        self.note_ended();
        let outcome = self.outcome();

        ChainReport {
            main: self.main,
            era: era(self.data.quest(), self.main),
            outcome,
            touchpoints: self.touchpoints,
            external: self.external,
            server_data: self.server_data,
            waits: self.waits,
            refused_talks: self.refused_talks,
        }
    }

    fn outcome(&self) -> Outcome {
        let parent = parent_state(&self.world, self.player, self.main);
        if parent == Some(ParentQuestState::Finished) {
            return match &self.overdrawn {
                Some((step, key)) => {
                    let stall = Stall::Spent(Touch::LuaNotify(key.clone()));
                    Outcome::Stalls { step: *step, stall }
                }
                None => Outcome::ReachesEnd,
            };
        }

        let failed = self.first_in(QuestState::Failed);
        if parent.is_some_and(|parent| parent != ParentQuestState::None) {
            let step = failed.or(self.steps.first().copied()).unwrap_or(QuestId(0));
            return self.stalled(step, Stall::Failed);
        }

        if let Some(step) = self.first_in(QuestState::Unfinished) {
            return self.stalled(step, self.why_live(step));
        }

        if let Some(step) = self.blocker() {
            return self.stalled(step, self.why_pending(step));
        }

        let last = self.steps.last().copied().unwrap_or(QuestId(0));

        self.stalled(failed.unwrap_or(last), Stall::NoFinishParent)
    }

    fn stalled(&self, step: QuestId, stall: Stall) -> Outcome {
        let again = matches!(self.state(step), QuestState::Unfinished | QuestState::None);
        let rolled_back = again && self.ended_once.contains(&step);
        let looped = self.tripped || rolled_back || self.check.in_cycle.contains(&step);
        let stall = if looped { Stall::Cycle } else { stall };

        Outcome::Stalls { step, stall }
    }

    fn first_in(&self, wanted: QuestState) -> Option<QuestId> {
        let steps = self.steps.iter().copied();
        steps.into_iter().find(|&step| self.state(step) == wanted)
    }

    /// The pending `finishParent` step, followed back through the pending steps it waits on.
    fn blocker(&self) -> Option<QuestId> {
        let quests = self.data.quest();
        let pending = |step: &QuestId| self.state(*step) == QuestState::None;
        let finishes_parent =
            |step: &QuestId| quests.subs.get(*step).is_some_and(|row| row.finish_parent);
        let mut step = self
            .steps
            .iter()
            .copied()
            .filter(pending)
            .find(finishes_parent)
            .or_else(|| self.steps.iter().copied().find(pending))?;

        let mut seen = BTreeSet::new();
        while seen.insert(step) {
            let Some(before) = self.pending_anchor(step) else {
                break;
            };
            step = before;
        }

        Some(step)
    }

    /// A pending step of this main that `step`'s state conds wait on.
    fn pending_anchor(&self, step: QuestId) -> Option<QuestId> {
        let quests = self.data.quest();
        let accept = quests.subs.get(step)?.accept.as_ref()?;
        let named = accept
            .conds
            .iter()
            .filter(|cond| cond.kind.known() == Some(QuestCondType::StateEqual))
            .filter_map(|cond| u32::try_from(*cond.params.first()?).ok())
            .map(QuestId);
        let mut in_main = named.filter(|&quest| {
            quests
                .subs
                .get(quest)
                .is_some_and(|row| row.main == self.main)
        });

        in_main.find(|&quest| self.state(quest) == QuestState::None)
    }

    fn why_live(&self, step: QuestId) -> Stall {
        let Some(row) = self.data.quest().subs.get(step) else {
            return Stall::Cycle;
        };

        let reached = self.reached(step, &row.finish_cond);
        let talked = |(index, content): (usize, &QuestContent)| {
            reached[index] && content.kind.known() == Some(QuestContentType::CompleteTalk)
        };

        let any_talked = row.finish_cond.iter().enumerate().any(talked);

        for (index, content) in row.finish_cond.iter().enumerate() {
            if reached[index] {
                continue;
            }

            let mut others = vec![true; reached.len()];
            others[index] = false;
            let required = !row.finish_cond_comb.eval(&others);

            return self.why_content(content, required && any_talked);
        }

        Stall::Cycle
    }

    fn why_content(&self, content: &QuestContent, after_a_talk: bool) -> Stall {
        if let Some(giving) = self.check.unopened_giving(content) {
            return Stall::GivingNeverOpened(giving);
        }

        let name = type_name(&content.kind);
        let first = content.params.first().copied().unwrap_or(0);

        match self.check.content_class(self.main, content) {
            Class::Server => self.why_server(content.kind.known().map(Kind::Content), first, name),
            Class::External => Stall::Cycle,
            Class::Group => Stall::Spent(self.check.group_touch(first)),
            Class::Client => match content.kind.known() {
                Some(QuestContentType::CompleteTalk) => {
                    self.why_talk(first_talk(&content.params), after_a_talk)
                }
                Some(QuestContentType::CompleteAnyTalk) => {
                    let listed = listed_talks(&content.param_str);
                    let talk = listed.first().copied().unwrap_or(TalkId(0));

                    self.why_talk(talk, after_a_talk)
                }
                Some(QuestContentType::FinishPlot) if first == 0 => Stall::ContentNeverHolds(name),
                Some(QuestContentType::FinishPlot) => {
                    Stall::Spent(Touch::Plot(u32::try_from(first).unwrap_or(0)))
                }
                Some(QuestContentType::LuaNotify) => {
                    Stall::Spent(Touch::LuaNotify(content.param_str.clone()))
                }
                _ => Stall::Spent(Touch::Content(name)),
            },
        }
    }

    fn why_talk(&self, talk: TalkId, after_a_talk: bool) -> Stall {
        if !self.data.quest().talk.talks.contains(talk) {
            Stall::TalkMissing(talk)
        } else if self.spent.contains(&Spent::Talk(talk)) {
            Stall::Spent(Touch::Talk(talk))
        } else if after_a_talk {
            Stall::ExclusiveTalks(talk)
        } else {
            Stall::TalkNeverBegins(talk)
        }
    }

    /// A global var no exec writes is named as such.
    ///
    /// Any other server read just never holds.
    fn why_server(&self, kind: Option<Kind>, first: i64, name: Box<str>) -> Stall {
        let key = u32::try_from(first).unwrap_or(0);
        match kind {
            Some(kind) if kind.reads_global_var() => {
                if self.check.writers.global_vars.contains_key(&key) {
                    kind.never_holds(name)
                } else {
                    Stall::GlobalVarNeverSet(key)
                }
            }
            Some(kind) => kind.never_holds(name),
            None => Stall::ContentNeverHolds(name),
        }
    }

    fn why_pending(&self, step: QuestId) -> Stall {
        let Some(accept) = self
            .data
            .quest()
            .subs
            .get(step)
            .and_then(|row| row.accept.as_ref())
        else {
            return Stall::NoAcceptRow;
        };

        for cond in &accept.conds {
            let class = self.check.cond_class(self.main, cond);
            let holds = match class {
                Class::Server => self.holds(step, self.main, cond),
                class => self.can_assume(cond, class),
            };

            if holds {
                continue;
            }

            let name = type_name(&cond.kind);
            let first = cond.params.first().copied().unwrap_or(0);
            return match cond.kind.known() {
                Some(QuestCondType::CompleteTalk) => self.why_talk(first_talk(&cond.params), false),
                Some(QuestCondType::LuaNotify) => Stall::Spent(Touch::LuaNotify(lua_key(cond))),
                kind => self.why_server(kind.map(Kind::Cond), first, name),
            };
        }

        Stall::Cycle
    }
}

/// The gadget the talk being played loads on, if its group's script lists it under `gadgets`.
fn loaded_gadget(world: &World, player: Entity, _: EntityId) -> Option<(GroupId, ConfigId)> {
    let talk = world.get::<TalkBook>(player)?.current?;
    let data = tables(world);
    let row = data.quest().talk.talks.get(talk)?;
    let [config, group, ..] = row.extra_load_mark_id[..] else {
        return None;
    };

    let scripts = world.get_resource::<LoadedScripts>()?;

    scripts
        .0
        .has_gadget(group, config)
        .then_some((GroupId(group), ConfigId(config)))
}

/// The main's earliest hangout point upstream of `first`'s.
///
/// The points before it are other mains'.
fn entry_point(coop: &CoopTables, steps: &[QuestId], first: QuestId) -> Option<u32> {
    let listed = |step: &QuestId| coop.quest_points.get(step);
    let points: BTreeSet<u32> = steps.iter().filter_map(listed).flatten().copied().collect();
    let mut point = coop
        .point_of_accept_quest(first)
        .or_else(|| listed(&first)?.first().copied())?;

    let mut seen = BTreeSet::new();
    while seen.insert(point) {
        let Some(&before) = points.iter().find(|&&before| coop.is_edge(before, point)) else {
            break;
        };
        point = before;
    }

    Some(point)
}

/// A cond or content kind, for the stall reasons both share.
#[derive(Clone, Copy)]
enum Kind {
    Cond(QuestCondType),
    Content(QuestContentType),
}

impl Kind {
    fn never_holds(self, name: Box<str>) -> Stall {
        match self {
            Self::Cond(_) => Stall::AcceptNeverHolds(name),
            Self::Content(_) => Stall::ContentNeverHolds(name),
        }
    }

    fn reads_quest_var(self) -> bool {
        matches!(
            self,
            Self::Cond(
                QuestCondType::QuestVarEqual
                    | QuestCondType::QuestVarGreater
                    | QuestCondType::QuestVarLess
                    | QuestCondType::QuestVarNotEqual
            ) | Self::Content(
                QuestContentType::QuestVarEqual
                    | QuestContentType::QuestVarGreater
                    | QuestContentType::QuestVarLess
                    | QuestContentType::QuestVarNotEqual
            )
        )
    }

    fn reads_global_var(self) -> bool {
        matches!(
            self,
            Self::Cond(
                QuestCondType::QuestGlobalVarEqual
                    | QuestCondType::QuestGlobalVarGreater
                    | QuestCondType::QuestGlobalVarLess
                    | QuestCondType::QuestGlobalVarNotEqual
            ) | Self::Content(
                QuestContentType::QuestGlobalVarEqual
                    | QuestContentType::QuestGlobalVarGreater
                    | QuestContentType::QuestGlobalVarLess
                    | QuestContentType::QuestGlobalVarNotEqual
            )
        )
    }
}

trait ExcelName: Copy {
    fn excel_name(self) -> &'static str;
}

impl ExcelName for QuestCondType {
    fn excel_name(self) -> &'static str {
        QuestCondType::excel_name(self)
    }
}

impl ExcelName for QuestContentType {
    fn excel_name(self) -> &'static str {
        QuestContentType::excel_name(self)
    }
}

/// The excel name, a known kind or not.
fn type_name<T: ExcelName>(kind: &TypeName<T>) -> Box<str> {
    match kind {
        TypeName::Known(kind) => kind.excel_name().into(),
        TypeName::Unknown(name) => name.clone(),
    }
}

/// A rollback that writes no var or progress is a "not now".
///
/// One that does is a hub's choice.
fn declines(tables: &QuestTables, step: QuestId) -> bool {
    let Some(row) = tables.subs.get(step) else {
        return false;
    };

    let kinds = || row.finish_exec.iter().filter_map(|exec| exec.kind.known());
    let rolls_back = kinds().any(|kind| {
        matches!(
            kind,
            QuestExecType::RollbackQuest | QuestExecType::RollbackParentQuest
        )
    });

    let writes = kinds().any(|kind| {
        matches!(
            kind,
            QuestExecType::SetQuestVar
                | QuestExecType::IncQuestVar
                | QuestExecType::DecQuestVar
                | QuestExecType::BatchSetQuestVar
                | QuestExecType::RandomQuestVar
                | QuestExecType::RandomClosedQuestVar
                | QuestExecType::UniqueRandomQuestVar
                | QuestExecType::SetQuestGlobalVar
                | QuestExecType::IncQuestGlobalVar
                | QuestExecType::DecQuestGlobalVar
                | QuestExecType::AddQuestProgress
        )
    });

    rolls_back && !writes
}

fn writes_vars(tables: &QuestTables, talk: TalkId) -> bool {
    let Some(row) = tables.talk.talks.get(talk) else {
        return false;
    };

    let var_exec = |exec: &TalkExec| {
        matches!(
            exec.kind.known(),
            Some(
                TalkExecType::SetQuestVar
                    | TalkExecType::IncQuestVar
                    | TalkExecType::DecQuestVar
                    | TalkExecType::SetQuestGlobalVar
                    | TalkExecType::IncQuestGlobalVar
                    | TalkExecType::DecQuestGlobalVar
            )
        )
    };

    row.finish_exec.iter().any(var_exec)
}

fn same_event(fail: &QuestContent, finish: &QuestContent) -> bool {
    (&fail.kind, &fail.params, &fail.param_str) == (&finish.kind, &finish.params, &finish.param_str)
}

fn first_talk(params: &[i64]) -> TalkId {
    let first = params.first().copied().unwrap_or(0);
    TalkId(u32::try_from(first).unwrap_or(0))
}

/// 7.2 lists the talks in `param_str`: `"201753,201754,202201"`.
fn listed_talks(param_str: &str) -> Vec<TalkId> {
    let pieces = param_str.split(',');
    pieces
        .filter_map(|piece| piece.trim().parse().ok())
        .map(TalkId)
        .collect()
}

/// The key a `LUA_NOTIFY` cond waits on, as group Lua raises it.
fn lua_key(cond: &QuestCond) -> Box<str> {
    let key = cond.params.first().copied().unwrap_or(0);
    key.to_string().into()
}

pub fn era(tables: &QuestTables, main: MainQuestId) -> Era {
    let rows = tables.subs_of(main).iter();
    let accepts = rows.filter_map(|&quest| tables.subs.get(quest)?.accept.as_ref());
    let official = accepts
        .into_iter()
        .any(|accept| accept.source == OverlaySource::Official);

    if official { Era::Official } else { Era::Later }
}

/// Rollbacks to a quest with no row and group execs naming a group outside `groups`.
pub fn broken_execs(
    tables: &QuestTables,
    main: MainQuestId,
    groups: &BTreeSet<u32>,
) -> Vec<ExecFinding> {
    let mut found = Vec::new();
    for &quest in tables.subs_of(main) {
        let Some(row) = tables.subs.get(quest) else {
            continue;
        };

        let begin = row.accept.iter().flat_map(|accept| &accept.begin_exec);

        for exec in begin.chain(&row.finish_exec).chain(&row.fail_exec) {
            let Some(kind) = exec.kind.known() else {
                continue;
            };
            for missing in missing_targets(tables, exec, kind, groups) {
                found.push(ExecFinding { main, quest, kind, missing });
            }
        }
    }

    found
}

/// Params as the exec handlers read them.
///
/// A param they would refuse names nothing.
fn missing_targets(
    tables: &QuestTables,
    exec: &QuestExec,
    kind: QuestExecType,
    groups: &BTreeSet<u32>,
) -> Vec<Missing> {
    let params = ExecParams::of(exec);
    let named = match kind {
        QuestExecType::RollbackQuest => {
            let to = params.u32(0).map(QuestId).ok();
            let missing = to.filter(|&to| !tables.subs.contains(to));
            return missing.map(Missing::Quest).into_iter().collect();
        }
        QuestExecType::RefreshGroupSuite => params
            .trimmed_list(1, &[',', ';'])
            .map(|pairs| pairs.into_iter().step_by(2).collect()),
        QuestExecType::RegisterDynamicGroup | QuestExecType::NotifyGroupLua => {
            params.trimmed_list(1, &[','])
        }
        QuestExecType::RegisterDynamicGroupOnly | QuestExecType::UnregisterDynamicGroup => {
            params.trimmed_list(0, &[','])
        }
        QuestExecType::RefreshGroupMonster => params.u32(0).map(|group| vec![group]),
        _ => return Vec::new(),
    };

    let named = named.unwrap_or_default().into_iter();

    named
        .filter(|group| !groups.contains(group))
        .map(Missing::Group)
        .collect()
}

fn touch_json(touchpoint: &Touchpoint) -> serde_json::Value {
    serde_json::json!({
        "quest": touchpoint.quest.0,
        "kind": touchpoint.touch.kind(),
        "touch": touchpoint.touch.to_string(),
    })
}

fn exec_json(finding: &ExecFinding) -> serde_json::Value {
    let (missing, id) = match finding.missing {
        Missing::Quest(quest) => ("quest", quest.0),
        Missing::Group(group) => ("group", group),
    };

    serde_json::json!({
        "quest": finding.quest.0,
        "exec": finding.kind.excel_name(),
        "missing": missing,
        "id": id,
    })
}

/// One object per main: outcome, touchpoints per step, external assumptions and broken execs.
pub fn render_json(reports: &[ChainReport], execs: &[ExecFinding]) -> String {
    let mains: Vec<serde_json::Value> = reports
        .iter()
        .map(|report| {
            let (step, stall) = match &report.outcome {
                Outcome::ReachesEnd => (None, None),
                Outcome::Stalls { step, stall } => (Some(step.0), Some(stall.to_string())),
            };
            let broken: Vec<serde_json::Value> = execs
                .iter()
                .filter(|finding| finding.main == report.main)
                .map(exec_json)
                .collect();

            serde_json::json!({
                "main": report.main.0,
                "era": format!("{:?}", report.era),
                "reaches_end": report.outcome == Outcome::ReachesEnd,
                "stalled_step": step,
                "stall": stall,
                "touchpoints": report.touchpoints.iter().map(touch_json).collect::<Vec<_>>(),
                "external": report.external.iter().map(touch_json).collect::<Vec<_>>(),
                "server_data": report.server_data.iter().map(touch_json).collect::<Vec<_>>(),
                "waits": report.waits,
                "refused_talks": report.refused_talks.iter().map(|talk| talk.0).collect::<Vec<_>>(),
                "broken_execs": broken,
            })
        })
        .collect();

    serde_json::Value::from(mains).to_string()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AcceptData, AvatarTables, CoopChapterRow, CoopPointRow, CoopPointType, CoopTables,
        ItemTables, LogicType, MainCoopConfig, MainQuestRow, OverlaySource, QuestCond,
        QuestCondType, QuestContent, QuestContentType, QuestExec, QuestGlobalVarRow, SceneTables,
        SubQuestRow, Table, TalkCond, TalkExec, TalkExecType, TalkRow, TalkTables, TypeName,
        WeaponTables,
    };

    use super::*;
    use crate::state::QuestState;

    const MAIN: MainQuestId = MainQuestId(901);
    const FIRST: QuestId = QuestId(90101);
    const LAST: QuestId = QuestId(90102);
    const TALK: TalkId = TalkId(9010101);
    const OTHER_TALK: TalkId = TalkId(9010102);
    const GROUP_VAR: u32 = 9001;
    const GROUP: u32 = 133001;
    const GIVING: u32 = 9010201;
    const COOP_CHAPTER: u32 = 9014;
    const COOP_START: u32 = 901401;
    const COOP_MIDDLE: u32 = 901402;

    fn step(id: QuestId, conds: Vec<QuestCond>, finish: Vec<QuestContent>) -> SubQuestRow {
        SubQuestRow {
            id,
            main: MAIN,
            order: id.0 % 100,
            accept: Some(AcceptData {
                cond_comb: LogicType::None,
                conds,
                begin_exec: Vec::new(),
                source: OverlaySource::Official,
            }),
            finish_cond: finish,
            ..SubQuestRow::default()
        }
    }

    fn last(finish: Vec<QuestContent>) -> SubQuestRow {
        let after_first = QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![FIRST.0.into(), QuestState::Finished.code().into()],
            ..QuestCond::default()
        };
        SubQuestRow {
            finish_parent: true,
            ..step(LAST, vec![after_first], finish)
        }
    }

    fn content(kind: QuestContentType, params: &[i64]) -> QuestContent {
        QuestContent {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestContent::default()
        }
    }

    fn plot(quest: QuestId) -> QuestContent {
        content(QuestContentType::FinishPlot, &[quest.0.into()])
    }

    fn talked(talk: TalkId) -> QuestContent {
        content(QuestContentType::CompleteTalk, &[talk.0.into()])
    }

    /// Talk begin conds and execs are strings in the excel: `["0", "1", "901"]`.
    fn strings(params: &[&str]) -> Vec<Box<str>> {
        params.iter().map(|&param| param.into()).collect()
    }

    fn var_is(value: &str) -> TalkCond {
        TalkCond {
            kind: TypeName::Known(QuestCondType::QuestVarEqual),
            params: strings(&["0", value]),
        }
    }

    fn talk(id: TalkId, begin_cond: Vec<TalkCond>, finish_exec: Vec<TalkExec>) -> TalkRow {
        TalkRow {
            id,
            quest_id: MAIN,
            begin_cond,
            finish_exec,
            ..TalkRow::default()
        }
    }

    fn check(subs: Vec<SubQuestRow>, talks: Vec<TalkRow>) -> ChainCheck {
        check_with_vars(subs, talks, Vec::new())
    }

    fn check_with_vars(
        subs: Vec<SubQuestRow>,
        talks: Vec<TalkRow>,
        global_vars: Vec<QuestGlobalVarRow>,
    ) -> ChainCheck {
        let mut quests = quests(subs, global_vars);
        quests.talk = TalkTables::new(Table::from_rows("talks", talks).unwrap());

        check_quests(quests)
    }

    fn quests(subs: Vec<SubQuestRow>, global_vars: Vec<QuestGlobalVarRow>) -> QuestTables {
        let main = MainQuestRow { id: MAIN, ..MainQuestRow::default() };
        QuestTables::new(
            Table::from_rows("mains", vec![main]).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::from_rows("global vars", global_vars).unwrap(),
        )
    }

    fn check_quests(quests: QuestTables) -> ChainCheck {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables::default());
        pack.set_scene(SceneTables::default());
        pack.set_quest(quests);

        ChainCheck::new(Arc::new(pack))
    }

    /// A hangout chapter: a start point, then a middle point, each step at the point named.
    fn hangout(start_quest: QuestId, middle_quest: QuestId, at: [u32; 2]) -> CoopTables {
        let point = |id, point_type, accept_quest, post_point_list| CoopPointRow {
            id,
            chapter_id: COOP_CHAPTER,
            point_type,
            accept_quest,
            post_point_list,
            ..CoopPointRow::default()
        };

        let points = vec![
            point(
                COOP_START,
                CoopPointType::Start,
                start_quest,
                vec![COOP_MIDDLE],
            ),
            point(COOP_MIDDLE, CoopPointType::Middle, middle_quest, Vec::new()),
        ];
        let chapter = CoopChapterRow {
            id: COOP_CHAPTER,
            begin_time_str: "2021-03-16 00:00:00".to_owned(),
            ..CoopChapterRow::default()
        };

        let config = MainCoopConfig { default_confidence: 1, ..MainCoopConfig::default() };

        CoopTables {
            chapters: Table::from_rows("coop chapters", vec![chapter]).unwrap(),
            points: Table::from_rows("coop points", points).unwrap(),
            configs: BTreeMap::from([(COOP_CHAPTER, config)]),
            quest_points: BTreeMap::from([(FIRST, vec![at[0]]), (LAST, vec![at[1]])]),
            ..CoopTables::default()
        }
    }

    fn walk_in_hangout(subs: Vec<SubQuestRow>, coop: CoopTables) -> ChainReport {
        let mut quests = quests(subs, Vec::new());
        quests.coop = coop;

        check_quests(quests).walk(MAIN)
    }

    /// A point's quest is refused outside a running coop.
    #[test]
    fn a_hangout_chain_from_its_start_point_reaches_its_end() {
        let coop_start = QuestCond {
            kind: TypeName::Known(QuestCondType::MainCoopStart),
            params: vec![COOP_CHAPTER.into()],
            ..QuestCond::default()
        };
        let subs = vec![
            step(FIRST, vec![coop_start], vec![plot(FIRST)]),
            last(vec![plot(LAST)]),
        ];

        let report = walk_in_hangout(subs, hangout(FIRST, QuestId(0), [COOP_START; 2]));

        assert_eq!(report.outcome, Outcome::ReachesEnd);
    }

    #[test]
    fn a_hangout_chain_from_a_middle_point_s_quest_reaches_its_end() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![plot(LAST)]),
        ];

        let report = walk_in_hangout(subs, hangout(QuestId(0), FIRST, [COOP_MIDDLE; 2]));

        assert_eq!(report.outcome, Outcome::ReachesEnd);
    }

    /// A later point has no edge back, so the main's earliest point is where the coop begins.
    #[test]
    fn a_hangout_chain_whose_first_step_sits_at_a_later_point_enters_at_the_earliest() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![plot(LAST)]),
        ];
        let coop = hangout(LAST, QuestId(0), [COOP_MIDDLE, COOP_START]);

        let report = walk_in_hangout(subs, coop);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
    }

    #[test]
    fn a_chain_of_plots_reaches_its_end() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![plot(LAST)]),
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let touched: Vec<Touchpoint> = [FIRST, LAST]
            .map(|quest| Touchpoint { quest, touch: Touch::Plot(quest.0) })
            .into();
        assert_eq!(report.touchpoints, touched);
        assert_eq!(report.era, Era::Official);
    }

    /// 3.4 holds it at any hour, so no client event stands behind it.
    #[test]
    fn an_is_daytime_accept_cond_is_the_server_s_and_no_touchpoint() {
        let daytime = QuestCond {
            kind: TypeName::Known(QuestCondType::IsDaytime),
            params: vec![1],
            ..QuestCond::default()
        };

        let mut waiting = last(vec![plot(LAST)]);
        if let Some(accept) = waiting.accept.as_mut() {
            accept.conds.push(daytime);
        }

        let subs = vec![step(FIRST, Vec::new(), vec![plot(FIRST)]), waiting];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let plots: Vec<Touchpoint> = [FIRST, LAST]
            .map(|quest| Touchpoint { quest, touch: Touch::Plot(quest.0) })
            .into();
        assert_eq!(report.touchpoints, plots);
    }

    /// 3.4 holds a kind it has no case for, so no client event either.
    #[test]
    fn an_unsupported_or_unknown_accept_cond_holds_and_is_no_touchpoint() {
        let unsupported = QuestCond {
            kind: TypeName::Known(QuestCondType::AchievementStateEqual),
            params: vec![1],
            ..QuestCond::default()
        };

        let unknown = QuestCond {
            kind: TypeName::Unknown("QUEST_COND_FROM_A_LATER_CLIENT".into()),
            ..QuestCond::default()
        };

        let mut waiting = last(vec![plot(LAST)]);
        if let Some(accept) = waiting.accept.as_mut() {
            accept.conds.extend([unsupported, unknown]);
        }

        let subs = vec![step(FIRST, Vec::new(), vec![plot(FIRST)]), waiting];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let plots: Vec<Touchpoint> = [FIRST, LAST]
            .map(|quest| Touchpoint { quest, touch: Touch::Plot(quest.0) })
            .into();
        assert_eq!(report.touchpoints, plots);
    }

    fn handed_in() -> QuestContent {
        content(QuestContentType::FinishItemGiving, &[GIVING.into()])
    }

    fn opens_giving() -> QuestExec {
        QuestExec {
            kind: TypeName::Known(QuestExecType::ActiveItemGiving),
            params: vec![GIVING.to_string().into()],
        }
    }

    #[test]
    fn a_step_finished_on_a_giving_nothing_opens_stalls_there() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![handed_in()]),
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        let stall = Stall::GivingNeverOpened(GIVING);
        assert_eq!(report.outcome, Outcome::Stalls { step: LAST, stall });
    }

    #[test]
    fn a_giving_the_step_s_begin_exec_opens_is_handed_in_as_a_touchpoint() {
        let mut handing_in = last(vec![handed_in()]);
        handing_in.accept.as_mut().unwrap().begin_exec = vec![opens_giving()];
        let subs = vec![step(FIRST, Vec::new(), vec![plot(FIRST)]), handing_in];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let handed = Touchpoint {
            quest: LAST,
            touch: Touch::Content("QUEST_CONTENT_FINISH_ITEM_GIVING".into()),
        };

        assert_eq!(report.touchpoints.last(), Some(&handed));
    }

    #[test]
    fn a_step_waiting_on_a_global_var_no_exec_sets_stalls_there() {
        let var_set = content(QuestContentType::QuestGlobalVarEqual, &[9001, 1]);
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![var_set]),
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        let stall = Stall::GlobalVarNeverSet(9001);
        assert_eq!(report.outcome, Outcome::Stalls { step: LAST, stall });
    }

    fn group_written() -> Vec<QuestGlobalVarRow> {
        let row = QuestGlobalVarRow {
            id: GROUP_VAR,
            groups: vec![GROUP],
            ..QuestGlobalVarRow::default()
        };
        vec![row]
    }

    fn group_touchpoint(quest: QuestId) -> Touchpoint {
        let touch = Touch::GroupVar { var: GROUP_VAR, groups: [GROUP].into() };
        Touchpoint { quest, touch }
    }

    #[test]
    fn a_step_waiting_on_a_global_var_only_group_lua_writes_is_a_server_data_touchpoint() {
        let var_set = content(
            QuestContentType::QuestGlobalVarEqual,
            &[GROUP_VAR.into(), 1],
        );
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![var_set]),
        ];

        let report = check_with_vars(subs, Vec::new(), group_written()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        assert_eq!(report.server_data, [group_touchpoint(LAST)]);
        let plotted = Touchpoint { quest: FIRST, touch: Touch::Plot(FIRST.0) };
        assert_eq!(report.touchpoints, [plotted]);
    }

    #[test]
    fn a_step_accepted_on_a_global_var_only_group_lua_writes_names_the_group() {
        let var_set = QuestCond {
            kind: TypeName::Known(QuestCondType::QuestGlobalVarEqual),
            params: vec![GROUP_VAR.into(), 1],
            ..QuestCond::default()
        };

        let mut next = last(vec![plot(LAST)]);
        next.accept.as_mut().unwrap().conds.push(var_set);
        let subs = vec![step(FIRST, Vec::new(), vec![plot(FIRST)]), next];

        let report = check_with_vars(subs, Vec::new(), group_written()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        assert_eq!(report.server_data, [group_touchpoint(LAST)]);
    }

    /// The 7.2 client's quest Lua writes it through `QuestUpdateQuestVarReq`.
    #[test]
    fn a_quest_var_no_exec_writes_is_the_client_s_touchpoint() {
        let var_set = content(QuestContentType::QuestVarEqual, &[0, 1]);
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![var_set]),
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let written = Touchpoint {
            quest: LAST,
            touch: Touch::Content("QUEST_CONTENT_QUEST_VAR_EQUAL".into()),
        };

        assert_eq!(report.touchpoints.last(), Some(&written));
    }

    #[test]
    fn a_talk_s_exec_sets_the_var_the_next_step_waits_on_and_is_a_touchpoint() {
        let set_var = TalkExec {
            kind: TypeName::Known(TalkExecType::SetQuestVar),
            params: strings(&["0", "1", "901"]),
        };

        let var_set = QuestCond {
            kind: TypeName::Known(QuestCondType::QuestVarEqual),
            params: vec![0, 1],
            ..QuestCond::default()
        };

        let mut next = last(vec![plot(LAST)]);
        next.accept.as_mut().unwrap().conds = vec![var_set];
        let subs = vec![step(FIRST, Vec::new(), vec![talked(TALK)]), next];
        let talks = vec![talk(TALK, Vec::new(), vec![set_var])];

        let report = check(subs, talks).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let first = Touchpoint { quest: FIRST, touch: Touch::Talk(TALK) };
        assert_eq!(report.touchpoints.first(), Some(&first));
    }

    #[test]
    fn an_and_over_two_talks_whose_begin_conds_clash_stalls() {
        let mut only = step(FIRST, Vec::new(), vec![talked(TALK), talked(OTHER_TALK)]);
        only.finish_parent = true;
        let talks = vec![
            talk(TALK, vec![var_is("0")], Vec::new()),
            talk(OTHER_TALK, vec![var_is("1")], Vec::new()),
        ];

        let report = check(vec![only], talks).walk(MAIN);

        let stall = Stall::ExclusiveTalks(OTHER_TALK);
        assert_eq!(report.outcome, Outcome::Stalls { step: FIRST, stall });
        let played = Touchpoint { quest: FIRST, touch: Touch::Talk(TALK) };
        assert_eq!(report.touchpoints, [played]);
    }

    fn after(quest: QuestId) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![quest.0.into(), QuestState::Finished.code().into()],
            ..QuestCond::default()
        }
    }

    fn daily_started() -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::DailyTaskStart),
            params: vec![21000],
            ..QuestCond::default()
        }
    }

    /// Every step whose conds hold on one event is accepted, so both hear the talk.
    #[test]
    fn steps_co_accepted_on_a_client_state_cond_are_all_live_before_one_moves() {
        let side = QuestId(90103);
        let mut parent_step = last(vec![talked(TALK)]);
        parent_step.order = 4;
        parent_step.accept.as_mut().unwrap().conds = vec![daily_started(), after(FIRST)];
        let subs = vec![
            step(FIRST, vec![daily_started()], vec![plot(FIRST)]),
            step(
                side,
                vec![daily_started(), after(FIRST)],
                vec![talked(TALK)],
            ),
            parent_step,
        ];
        let talks = vec![talk(TALK, Vec::new(), Vec::new())];

        let report = check(subs, talks).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
    }

    /// A player takes the step on, not the decline that rolls the chain back to replay it.
    #[test]
    fn a_step_rolling_its_chain_back_is_driven_after_the_step_that_moves_on() {
        let decline = QuestId(90103);
        let mut declined = step(decline, vec![after(FIRST)], vec![plot(decline)]);
        declined.order = 2;
        declined.finish_exec = vec![QuestExec {
            kind: TypeName::Known(QuestExecType::RollbackQuest),
            params: strings(&[&FIRST.0.to_string()]),
        }];

        let mut first = step(FIRST, Vec::new(), vec![plot(FIRST)]);
        first.is_rewind = true;
        let subs = vec![
            first,
            declined,
            SubQuestRow { order: 3, ..last(vec![plot(LAST)]) },
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
    }

    /// The 7.2 client's quest Lua picks the var a talk begins on, as no exec writes it.
    #[test]
    fn a_talk_beginning_on_a_quest_var_only_the_client_writes_is_played_once_it_is_set() {
        let mut only = step(FIRST, Vec::new(), vec![talked(TALK)]);
        only.finish_parent = true;
        let talks = vec![talk(TALK, vec![var_is("2")], Vec::new())];

        let report = check(vec![only], talks).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let written = Touchpoint {
            quest: FIRST,
            touch: Touch::Cond("QUEST_COND_QUEST_VAR_EQUAL".into()),
        };

        assert_eq!(report.touchpoints.first(), Some(&written));
    }

    #[test]
    fn a_side_talk_setting_the_var_a_pending_step_waits_on_is_played_with_no_step_live() {
        let set_var = TalkExec {
            kind: TypeName::Known(TalkExecType::SetQuestVar),
            params: strings(&["0", "1", "901"]),
        };

        let var_set = QuestCond {
            kind: TypeName::Known(QuestCondType::QuestVarEqual),
            params: vec![0, 1],
            ..QuestCond::default()
        };

        let mut next = last(vec![plot(LAST)]);
        next.accept.as_mut().unwrap().conds.push(var_set);
        let subs = vec![step(FIRST, Vec::new(), vec![plot(FIRST)]), next];
        let talks = vec![talk(TALK, Vec::new(), vec![set_var])];

        let report = check(subs, talks).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let chosen = Touchpoint { quest: LAST, touch: Touch::Talk(TALK) };
        assert!(report.touchpoints.contains(&chosen));
    }

    fn live(quest: QuestId) -> TalkCond {
        let unfinished = QuestState::Unfinished.code().to_string();
        TalkCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: strings(&[&quest.0.to_string(), &unfinished]),
        }
    }

    fn touched(quests: [QuestId; 2], touch: Touch) -> Vec<Touchpoint> {
        let touch = |quest| Touchpoint { quest, touch: touch.clone() };
        quests.map(touch).into()
    }

    /// The 7.2 client offers a talk again whenever its begin conds hold.
    #[test]
    fn a_talk_two_steps_finish_on_is_played_again_once_its_begin_conds_hold_for_the_later_one() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![talked(TALK)]),
            last(vec![talked(TALK)]),
        ];
        let mut shared = talk(TALK, vec![live(FIRST), live(LAST)], Vec::new());
        shared.begin_cond_comb = LogicType::Or;

        let report = check(subs, vec![shared]).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        assert_eq!(
            report.touchpoints,
            touched([FIRST, LAST], Touch::Talk(TALK))
        );
    }

    #[test]
    fn a_talk_beginning_only_while_the_earlier_step_is_live_is_not_played_again() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![talked(TALK)]),
            last(vec![talked(TALK)]),
        ];
        let talks = vec![talk(TALK, vec![live(FIRST)], Vec::new())];

        let report = check(subs, talks).walk(MAIN);

        let stall = Stall::Spent(Touch::Talk(TALK));
        assert_eq!(report.outcome, Outcome::Stalls { step: LAST, stall });
    }

    /// Group `GROUP`'s key, as its scripts name it.
    const KEY: &str = "1330011";

    /// Sends `KEY` from a trigger with the given `trigger_count`, the field left out for `None`.
    fn sending(count: Option<u32>) -> String {
        let count = count.map_or_else(String::new, |count| format!(", trigger_count = {count}"));
        format!(
            "triggers = {{\n\t{{ config_id = 1, name = \"SENDS\", event = 0, source = \"\", \
             condition = \"\", action = \"action_SENDS\"{count} }}\n}}\n\n\
             function action_SENDS(context, evt)\n\
             \tScriptLib.AddQuestProgress(context, \"{KEY}\")\n\
             \treturn 0\nend\n"
        )
    }

    fn scripted(check: ChainCheck, groups: &[(u32, &str)]) -> ChainCheck {
        let mut scripts = GroupScripts::default();
        for &(group, script) in groups {
            scripts.add_group(group, script, &BTreeMap::new());
        }

        check.with_scripts(scripts)
    }

    fn notified() -> QuestContent {
        QuestContent {
            param_str: KEY.into(),
            ..content(QuestContentType::LuaNotify, &[0, 0])
        }
    }

    fn unregisters(group: u32) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(QuestExecType::UnregisterDynamicGroup),
            params: strings(&[&group.to_string()]),
        }
    }

    fn key_stall(step: QuestId) -> Outcome {
        let stall = Stall::Spent(Touch::LuaNotify(KEY.into()));
        Outcome::Stalls { step, stall }
    }

    #[test]
    fn a_lua_key_two_steps_finish_on_is_raised_again_for_the_later_one() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![notified()]),
            last(vec![notified()]),
        ];
        let repeating = sending(Some(0));

        let report = scripted(check(subs, Vec::new()), &[(GROUP, &repeating)]).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        let raised = Touch::LuaNotify(KEY.into());
        assert_eq!(report.touchpoints, touched([FIRST, LAST], raised));
    }

    #[test]
    fn a_lua_key_needed_more_often_than_its_sites_send_it_is_no_clean_end() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![notified()]),
            last(vec![notified()]),
        ];
        let once = sending(None);

        let report = scripted(check(subs, Vec::new()), &[(GROUP, &once)]).walk(MAIN);

        assert_eq!(report.outcome, key_stall(LAST));
    }

    #[test]
    fn a_main_ending_on_a_lua_key_no_script_sends_is_no_clean_end() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![notified()]),
        ];

        let report = scripted(check(subs, Vec::new()), &[]).walk(MAIN);

        assert_eq!(report.outcome, key_stall(LAST));
    }

    #[test]
    fn a_lua_key_whose_group_an_ended_step_unregistered_is_not_raised_again() {
        let mut first = step(FIRST, Vec::new(), vec![notified()]);
        first.finish_exec = vec![unregisters(GROUP)];
        let subs = vec![first, last(vec![notified()])];
        let repeating = sending(Some(0));

        let report = scripted(check(subs, Vec::new()), &[(GROUP, &repeating)]).walk(MAIN);

        assert_eq!(report.outcome, key_stall(LAST));
    }

    fn registers(group: u32) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(QuestExecType::RegisterDynamicGroup),
            params: strings(&["3", &group.to_string()]),
        }
    }

    /// The walk of a main ending on `KEY`, whose group its block loads on demand.
    fn walk_on_demand(first: SubQuestRow) -> Outcome {
        let subs = vec![first, last(vec![notified()])];
        let mut scripts = GroupScripts::default();
        scripts.add_group(GROUP, &sending(Some(0)), &BTreeMap::new());
        scripts.add_block(&format!("\t{{ id = {GROUP}, dynamic_load = true }},\n"));

        let check = check(subs, Vec::new()).with_scripts(scripts);
        check.walk(MAIN).outcome
    }

    #[test]
    fn a_lua_key_of_an_on_demand_group_nothing_registers_is_never_raised() {
        let first = step(FIRST, Vec::new(), vec![plot(FIRST)]);

        assert_eq!(walk_on_demand(first), key_stall(LAST));
    }

    #[test]
    fn a_lua_key_of_an_on_demand_group_is_raised_once_a_step_registered_it() {
        let mut ending = step(FIRST, Vec::new(), vec![plot(FIRST)]);
        ending.finish_exec = vec![registers(GROUP)];
        let mut beginning = step(FIRST, Vec::new(), vec![plot(FIRST)]);
        beginning.accept.as_mut().unwrap().begin_exec = vec![registers(GROUP)];

        assert_eq!(walk_on_demand(ending), Outcome::ReachesEnd);
        assert_eq!(walk_on_demand(beginning), Outcome::ReachesEnd);
    }

    /// `1330011` is group 133001's key though no script of it is in the pack.
    #[test]
    fn a_lua_key_named_after_an_unregistered_group_is_not_raised_again() {
        let mut first = step(FIRST, Vec::new(), vec![notified()]);
        first.finish_exec = vec![unregisters(GROUP)];
        let subs = vec![first, last(vec![notified()])];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, key_stall(LAST));
    }

    #[test]
    fn a_step_finishing_on_plot_0_stalls_on_the_content() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![plot(QuestId(0))]),
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        let stall = Stall::ContentNeverHolds("QUEST_CONTENT_FINISH_PLOT".into());
        assert_eq!(report.outcome, Outcome::Stalls { step: LAST, stall });
    }

    #[test]
    fn a_plot_two_steps_finish_on_is_raised_again_for_the_later_one() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            last(vec![plot(FIRST)]),
        ];

        let report = check(subs, Vec::new()).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        assert_eq!(
            report.touchpoints,
            touched([FIRST, LAST], Touch::Plot(FIRST.0))
        );
    }

    /// The player finishes the side step first, as a talk before it fails the step.
    #[test]
    fn a_talk_a_step_also_fails_on_waits_for_the_step_s_other_objectives() {
        let side = QuestId(90103);
        let side_finished = [side.0.into(), QuestState::Finished.code().into()];
        let mut waiting = last(vec![
            content(QuestContentType::QuestStateEqual, &side_finished),
            talked(TALK),
        ]);
        waiting.fail_cond = vec![
            talked(TALK),
            content(QuestContentType::QuestStateNotEqual, &side_finished),
        ];

        let subs = vec![
            step(FIRST, Vec::new(), vec![plot(FIRST)]),
            waiting,
            step(side, vec![after(FIRST)], vec![plot(side)]),
        ];
        let talks = vec![talk(TALK, Vec::new(), Vec::new())];

        let report = check(subs, talks).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
    }

    /// Config 1001 is a gadget, 1004 an NPC.
    const GADGET_GROUP: &str = "npcs = {\n\t{ config_id = 1004, npc_id = 12948 }\n}\n\n\
                                gadgets = {\n\t{ config_id = 1001, gadget_id = 70360001 }\n}\n";

    /// A one-step main finishing on a talk that sets the state of the gadget `marks` names.
    fn walk_gadget_talk(marks: [u32; 2], groups: &[(u32, &str)]) -> ChainReport {
        let set_state = TalkExec {
            kind: TypeName::Known(TalkExecType::SetGadgetState),
            params: strings(&["201"]),
        };

        let mut gadget_talk = talk(TALK, Vec::new(), vec![set_state]);
        gadget_talk.extra_load_mark_id = marks.into();
        let mut only = step(FIRST, Vec::new(), vec![talked(TALK)]);
        only.finish_parent = true;

        scripted(check(vec![only], vec![gadget_talk]), groups).walk(MAIN)
    }

    /// The talk row's `extraLoadMarkId` names the gadget, config then group.
    #[test]
    fn a_gadget_talk_on_a_gadget_its_group_lists_finishes_its_step() {
        let report = walk_gadget_talk([1001, GROUP], &[(GROUP, GADGET_GROUP)]);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        assert_eq!(report.refused_talks, []);
    }

    #[test]
    fn a_gadget_talk_on_a_group_with_no_script_is_refused() {
        let report = walk_gadget_talk([1001, GROUP], &[]);

        let stall = Stall::Spent(Touch::Talk(TALK));
        assert_eq!(report.outcome, Outcome::Stalls { step: FIRST, stall });
        assert_eq!(report.refused_talks, [TALK]);
    }

    #[test]
    fn a_gadget_talk_on_a_config_its_group_lists_as_an_npc_is_refused() {
        let report = walk_gadget_talk([1004, GROUP], &[(GROUP, GADGET_GROUP)]);

        let stall = Stall::Spent(Touch::Talk(TALK));
        assert_eq!(report.outcome, Outcome::Stalls { step: FIRST, stall });
        assert_eq!(report.refused_talks, [TALK]);
    }

    /// The first play set the gadget's talk state, which the walk can't read back.
    #[test]
    fn a_talk_beginning_on_its_gadget_s_talk_state_is_not_played_again() {
        let subs = vec![
            step(FIRST, Vec::new(), vec![talked(TALK)]),
            last(vec![talked(TALK)]),
        ];
        let talk_state = TalkCond {
            kind: TypeName::Known(QuestCondType::GadgetTalkStateEqual),
            params: strings(&["1001", &GROUP.to_string(), "0"]),
        };
        let talks = vec![talk(TALK, vec![talk_state], Vec::new())];

        let report = check(subs, talks).walk(MAIN);

        let stall = Stall::Spent(Touch::Talk(TALK));
        assert_eq!(report.outcome, Outcome::Stalls { step: LAST, stall });
    }

    /// A talk on a gadget off any group fails as official, so the player takes the other.
    #[test]
    fn an_any_talk_content_plays_its_next_talk_once_the_first_is_refused() {
        let set_state = TalkExec {
            kind: TypeName::Known(TalkExecType::SetGadgetState),
            params: strings(&["201"]),
        };

        let mut groupless = talk(TALK, Vec::new(), vec![set_state]);
        groupless.extra_load_mark_id = vec![1001, 0];
        let either = QuestContent {
            param_str: format!("{TALK},{OTHER_TALK}").into(),
            ..content(QuestContentType::CompleteAnyTalk, &[])
        };
        let mut only = step(FIRST, Vec::new(), vec![either]);
        only.finish_parent = true;
        let talks = vec![groupless, talk(OTHER_TALK, Vec::new(), Vec::new())];

        let report = check(vec![only], talks).walk(MAIN);

        assert_eq!(report.outcome, Outcome::ReachesEnd);
        assert_eq!(report.refused_talks, [TALK]);
    }

    #[test]
    fn a_rollback_to_a_rowless_quest_and_a_scriptless_group_are_broken_execs() {
        let exec = |kind, params: &[&str]| QuestExec {
            kind: TypeName::Known(kind),
            params: strings(params),
        };

        let mut first = step(FIRST, Vec::new(), vec![plot(FIRST)]);
        first.finish_exec = vec![
            exec(QuestExecType::RollbackQuest, &["90199"]),
            exec(QuestExecType::RollbackQuest, &["90102"]),
            exec(
                QuestExecType::RefreshGroupSuite,
                &["3", "133001,2;133002,1"],
            ),
        ];
        let quests = QuestTables::new(
            Table::default(),
            Table::from_rows("subs", vec![first, last(Vec::new())]).unwrap(),
            Table::default(),
            Table::default(),
        );

        let found = broken_execs(&quests, MAIN, &BTreeSet::from([133001]));

        let broken = |kind, missing| ExecFinding { main: MAIN, quest: FIRST, kind, missing };
        assert_eq!(
            found,
            [
                broken(QuestExecType::RollbackQuest, Missing::Quest(QuestId(90199))),
                broken(QuestExecType::RefreshGroupSuite, Missing::Group(133002)),
            ]
        );
    }
}
