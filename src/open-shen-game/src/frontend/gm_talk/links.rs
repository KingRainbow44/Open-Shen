//! Every link the pack's steps, talks and chapters make, and the walk over mains along them.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

use open_shen_player_quest::exec::ExecParams;
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_resources::{
    ChapterRow, QuestCondType, QuestContent, QuestContentType, QuestExec, QuestExecType,
    QuestTables, SubQuestRow, TalkExecType, TalkRow,
};
use open_shen_types::{ChapterId, MainQuestId, QuestId, TalkId};
use serde::{Serialize, Serializer};

use super::{parent_state, quest_state};

/// The walk's caps on listed mains and stubs, past which it reports itself truncated.
const MAX_MAINS: usize = 32;
const MAX_STUBS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Node {
    Main(MainQuestId),
    Step(QuestId),
    Talk(TalkId),
    QuestVar(MainQuestId, u32),
    GlobalVar(u32),
    Chapter(ChapterId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Requires,
    Writes,
    Reads,
    Progress,
    Talk,
    Rollback,
    Chapter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Group {
    Accept,
    Finish,
    Fail,
    BeginExec,
    FinishExec,
    FailExec,
    TalkBegin,
    TalkExec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Via {
    group: Group,
    index: usize,
}

/// The state a `requires` or state `talk` edge waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Wants {
    state: &'static str,
    negated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Edge {
    kind: Kind,
    pub(super) from: Node,
    pub(super) to: Node,
    #[serde(skip_serializing_if = "Option::is_none")]
    via: Option<Via>,
    #[serde(flatten)]
    wants: Option<Wants>,
}

/// An edge and the mains owning its ends, `None` for a shared node.
pub(super) struct Link {
    pub(super) edge: Edge,
    pub(super) owners: [Option<MainQuestId>; 2],
}

/// Every edge the pack's steps, talks and chapters make, by the mains and shared nodes it touches.
#[derive(Default)]
pub(super) struct Links {
    links: Vec<Link>,
    by_main: HashMap<MainQuestId, Vec<usize>>,
    by_shared: HashMap<Node, Vec<usize>>,
}

/// Where a cond sits: a step's accept, or a talk's begin.
#[derive(Clone, Copy)]
struct CondSite {
    node: Node,
    main: MainQuestId,
    via: Via,
    in_talk: bool,
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Main(main) => write!(f, "main:{main}"),
            Self::Step(quest) => write!(f, "step:{}", quest.0),
            Self::Talk(talk) => write!(f, "talk:{}", talk.0),
            Self::QuestVar(main, index) => write!(f, "qvar:{main}:{index}"),
            Self::GlobalVar(key) => write!(f, "gvar:{key}"),
            Self::Chapter(chapter) => write!(f, "chapter:{}", chapter.0),
        }
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Edge {
    fn new(kind: Kind, from: Node, to: Node, via: Option<Via>) -> Self {
        Self { kind, from, to, via, wants: None }
    }

    fn wanting(self, state: &'static str, negated: bool) -> Self {
        let wants = Some(Wants { state, negated });
        Self { wants, ..self }
    }
}

impl Via {
    fn at(group: Group, index: usize) -> Option<Self> {
        Some(Self { group, index })
    }
}

impl Link {
    /// The edge with a step of an unlisted main drawn as that main.
    pub(super) fn drawn(&self, listed: impl Fn(&MainQuestId) -> bool) -> Edge {
        let draw = |node: Node, owner: Option<MainQuestId>| match (node, owner) {
            (Node::Step(_), Some(main)) if !listed(&main) => Node::Main(main),
            _ => node,
        };

        Edge {
            from: draw(self.edge.from, self.owners[0]),
            to: draw(self.edge.to, self.owners[1]),
            ..self.edge
        }
    }
}

impl Links {
    pub(super) fn of(quests: &QuestTables) -> Self {
        let mut edges = Vec::new();
        for row in quests.subs.iter() {
            step_edges(quests, row, &mut edges);
        }

        for talk in quests.talk.talks.iter() {
            talk_edges(talk, &mut edges);
        }

        for chapter in quests.chapters.iter() {
            chapter_edges(chapter, &mut edges);
        }

        let mut links = Self::default();
        for edge in edges {
            links.add(quests, edge);
        }

        links
    }

    fn add(&mut self, quests: &QuestTables, edge: Edge) {
        let index = self.links.len();
        let owners = [owner(quests, edge.from), owner(quests, edge.to)];
        for (node, owner) in [edge.from, edge.to].into_iter().zip(owners) {
            match owner {
                Some(main) => self.by_main.entry(main).or_default().push(index),
                None => self.by_shared.entry(node).or_default().push(index),
            }
        }

        self.links.push(Link { edge, owners });
    }

    pub(super) fn of_main(&self, main: MainQuestId) -> impl Iterator<Item = &Link> {
        let indexes = self.by_main.get(&main).into_iter().flatten();
        indexes.map(|&index| &self.links[index])
    }

    pub(super) fn of_shared(&self, node: Node) -> impl Iterator<Item = &Link> {
        let indexes = self.by_shared.get(&node).into_iter().flatten();
        indexes.map(|&index| &self.links[index])
    }

    /// Mains one edge away, or two through a shared node read where it is written or vice versa.
    fn neighbours(&self, main: MainQuestId) -> BTreeSet<MainQuestId> {
        let mut found = BTreeSet::new();
        for link in self.of_main(main) {
            found.extend(link.owners.iter().flatten());
            let (from, to) = (link.edge.from, link.edge.to);
            if link.owners[0].is_none() {
                self.through(from, |onward| onward.edge.to == from, &mut found);
            }
            if link.owners[1].is_none() {
                self.through(to, |onward| onward.edge.from == to, &mut found);
            }
        }

        found.remove(&main);

        found
    }

    fn through(
        &self,
        node: Node,
        onward: impl Fn(&Link) -> bool,
        found: &mut BTreeSet<MainQuestId>,
    ) {
        let links = self.of_shared(node).filter(|link| onward(link));
        for link in links {
            found.extend(link.owners.iter().flatten());
        }
    }

    /// Breadth first from `root`, listing mains to `depth` and stubs one past it.
    pub(super) fn reach(
        &self,
        root: MainQuestId,
        depth: u32,
    ) -> (BTreeMap<MainQuestId, u32>, bool) {
        let mut depths = BTreeMap::from([(root, 0)]);
        let (mut listed, mut stubs, mut truncated) = (1, 0, false);
        let mut queue = VecDeque::from([root]);
        while let Some(main) = queue.pop_front() {
            let at = depths[&main];
            if at > depth {
                continue;
            }

            for next in self.neighbours(main) {
                if depths.contains_key(&next) {
                    continue;
                }

                let (count, cap) = match at < depth {
                    true => (&mut listed, MAX_MAINS),
                    false => (&mut stubs, MAX_STUBS),
                };
                if *count >= cap {
                    truncated = true;
                    continue;
                }

                *count += 1;
                depths.insert(next, at + 1);
                queue.push_back(next);
            }
        }

        (depths, truncated)
    }

    /// Lists the walk's stubs in `asked` in request order, stubbing their unseen neighbours.
    pub(super) fn expand(
        &self,
        depths: &mut BTreeMap<MainQuestId, u32>,
        depth: u32,
        asked: &[MainQuestId],
    ) -> (BTreeSet<MainQuestId>, bool) {
        let is_stub = |main: &MainQuestId| depths.get(main).is_some_and(|&at| at > depth);
        let stubs: Vec<MainQuestId> = asked.iter().copied().filter(is_stub).collect();
        let mut listed = depths.values().filter(|&&at| at <= depth).count();
        let mut unlisted = depths.len() - listed;
        let (mut expanded, mut truncated) = (BTreeSet::new(), false);
        for main in stubs {
            if expanded.contains(&main) {
                continue;
            }
            if listed >= MAX_MAINS {
                truncated = true;
                break;
            }

            expanded.insert(main);
            (listed, unlisted) = (listed + 1, unlisted - 1);
            let at = depths[&main];
            for next in self.neighbours(main) {
                if depths.contains_key(&next) {
                    continue;
                }
                if unlisted >= MAX_STUBS {
                    truncated = true;
                    continue;
                }

                unlisted += 1;
                depths.insert(next, at + 1);
            }
        }

        (expanded, truncated)
    }
}

fn owner(quests: &QuestTables, node: Node) -> Option<MainQuestId> {
    match node {
        Node::Main(main) | Node::QuestVar(main, _) => Some(main),
        Node::Step(quest) => quests.subs.get(quest).map(|row| row.main),
        Node::Talk(talk) => {
            let row = quests.talk.talks.get(talk)?;
            (row.quest_id.0 != 0).then_some(row.quest_id)
        }
        Node::GlobalVar(_) | Node::Chapter(_) => None,
    }
}

fn step_edges(quests: &QuestTables, row: &SubQuestRow, edges: &mut Vec<Edge>) {
    let node = Node::Step(row.id);
    if let Some(accept) = &row.accept {
        for (index, cond) in accept.conds.iter().enumerate() {
            let Some(kind) = cond.kind.known() else {
                continue;
            };
            let site = CondSite {
                node,
                main: row.main,
                via: Via { group: Group::Accept, index },
                in_talk: false,
            };
            cond_edges(kind, |at| cond.params.get(at).copied(), site, edges);
        }

        let execs = accept.begin_exec.iter().enumerate();
        for (index, exec) in execs {
            exec_edges(
                quests,
                row.main,
                node,
                exec,
                Via::at(Group::BeginExec, index),
                edges,
            );
        }
    }

    let contents = [
        (Group::Finish, &row.finish_cond),
        (Group::Fail, &row.fail_cond),
    ];
    for (group, contents) in contents {
        for (index, content) in contents.iter().enumerate() {
            content_edges(row.main, node, content, Via::at(group, index), edges);
        }
    }

    let execs = [
        (Group::FinishExec, &row.finish_exec),
        (Group::FailExec, &row.fail_exec),
    ];
    for (group, execs) in execs {
        for (index, exec) in execs.iter().enumerate() {
            exec_edges(quests, row.main, node, exec, Via::at(group, index), edges);
        }
    }
}

fn nonzero(value: Option<i64>) -> Option<u32> {
    value
        .and_then(|value| u32::try_from(value).ok())
        .filter(|&id| id != 0)
}

fn step_state(code: Option<i64>) -> &'static str {
    let code = code.and_then(|code| u32::try_from(code).ok());
    quest_state(code.and_then(QuestState::from_code).unwrap_or_default())
}

/// State, var and talk conds, shared by step accepts and talk begins.
///
/// A talk's quest var cond, like `QUEST_VAR_NOT_EQUAL` anywhere, reads the main in `params[2]`.
fn cond_edges(
    kind: QuestCondType,
    param: impl Fn(usize) -> Option<i64>,
    site: CondSite,
    edges: &mut Vec<Edge>,
) {
    let state_kind = if site.in_talk {
        Kind::Talk
    } else {
        Kind::Requires
    };
    let edge = |kind, from| Edge::new(kind, from, site.node, Some(site.via));
    match kind {
        QuestCondType::StateEqual
        | QuestCondType::StateNotEqual
        | QuestCondType::QuestStateNotEqual => {
            if let Some(quest) = nonzero(param(0)) {
                let negated = kind != QuestCondType::StateEqual;
                let edge = edge(state_kind, Node::Step(QuestId(quest)));
                edges.push(edge.wanting(step_state(param(1)), negated));
            }
        }
        QuestCondType::StateInterval => {
            if let Some(started) = nonzero(param(0)) {
                let edge = edge(state_kind, Node::Step(QuestId(started)));
                edges.push(edge.wanting(quest_state(QuestState::Unfinished), false));
            }
            if let Some(ended) = nonzero(param(1)) {
                let edge = edge(state_kind, Node::Step(QuestId(ended)));
                edges.push(edge.wanting(quest_state(QuestState::Finished), true));
            }
        }
        QuestCondType::QuestNotReceive => {
            if let Some(quest) = nonzero(param(0)) {
                let edge = edge(state_kind, Node::Step(QuestId(quest)));
                edges.push(edge.wanting(quest_state(QuestState::Unstarted), false));
            }
        }
        QuestCondType::QuestVarEqual
        | QuestCondType::QuestVarGreater
        | QuestCondType::QuestVarLess
        | QuestCondType::QuestVarNotEqual => {
            let named = site.in_talk || kind == QuestCondType::QuestVarNotEqual;
            let parent = nonzero(param(2)).filter(|_| named).map(MainQuestId);
            let main = parent.unwrap_or(site.main);
            let index = param(0).and_then(|index| u32::try_from(index).ok());
            if let (Some(index), true) = (index, main.0 != 0) {
                edges.push(edge(Kind::Reads, Node::QuestVar(main, index)));
            }
        }
        QuestCondType::QuestGlobalVarEqual
        | QuestCondType::QuestGlobalVarGreater
        | QuestCondType::QuestGlobalVarLess
        | QuestCondType::QuestGlobalVarNotEqual => {
            if let Some(key) = nonzero(param(0)) {
                edges.push(edge(Kind::Reads, Node::GlobalVar(key)));
            }
        }
        QuestCondType::CompleteTalk => {
            if let Some(talk) = nonzero(param(0)) {
                edges.push(edge(Kind::Talk, Node::Talk(TalkId(talk))));
            }
        }
        _ => {}
    }
}

fn content_edges(
    main: MainQuestId,
    node: Node,
    content: &QuestContent,
    via: Option<Via>,
    edges: &mut Vec<Edge>,
) {
    let Some(kind) = content.kind.known() else {
        return;
    };

    let param = |at: usize| content.params.get(at).copied();
    let edge = |kind, from| Edge::new(kind, from, node, via);
    match kind {
        QuestContentType::QuestStateEqual | QuestContentType::QuestStateNotEqual => {
            if let Some(quest) = nonzero(param(0)) {
                let negated = kind == QuestContentType::QuestStateNotEqual;
                let edge = edge(Kind::Requires, Node::Step(QuestId(quest)));
                edges.push(edge.wanting(step_state(param(1)), negated));
            }
        }
        QuestContentType::ParentQuestStateEqual => {
            if let Some(named) = nonzero(param(0)) {
                let code = param(1).and_then(|code| u32::try_from(code).ok());
                let state = code.and_then(ParentQuestState::from_code);
                let edge = edge(Kind::Requires, Node::Main(MainQuestId(named)));
                edges.push(edge.wanting(parent_state(state.unwrap_or_default()), false));
            }
        }
        QuestContentType::QuestVarEqual
        | QuestContentType::QuestVarGreater
        | QuestContentType::QuestVarLess
        | QuestContentType::QuestVarNotEqual => {
            if let Some(index) = param(0).and_then(|index| u32::try_from(index).ok()) {
                edges.push(edge(Kind::Reads, Node::QuestVar(main, index)));
            }
        }
        QuestContentType::QuestGlobalVarEqual
        | QuestContentType::QuestGlobalVarGreater
        | QuestContentType::QuestGlobalVarLess
        | QuestContentType::QuestGlobalVarNotEqual => {
            if let Some(key) = nonzero(param(0)) {
                edges.push(edge(Kind::Reads, Node::GlobalVar(key)));
            }
        }
        QuestContentType::CompleteTalk => {
            if let Some(talk) = nonzero(param(0)) {
                edges.push(edge(Kind::Talk, Node::Talk(TalkId(talk))));
            }
        }
        QuestContentType::CompleteAnyTalk => {
            let talks = content.param_str.split(',');
            for talk in talks.filter_map(|talk| talk.trim().parse::<u32>().ok()) {
                edges.push(edge(Kind::Talk, Node::Talk(TalkId(talk))));
            }
        }
        _ => {}
    }
}

/// Var writes, progress feeds and rollbacks.
///
/// A quest var exec writes its step's own main.
fn exec_edges(
    quests: &QuestTables,
    main: MainQuestId,
    node: Node,
    exec: &QuestExec,
    via: Option<Via>,
    edges: &mut Vec<Edge>,
) {
    let Some(kind) = exec.kind.known() else {
        return;
    };

    let params = ExecParams::of(exec);
    let edge = |kind, to| Edge::new(kind, node, to, via);
    match kind {
        QuestExecType::SetQuestVar
        | QuestExecType::IncQuestVar
        | QuestExecType::DecQuestVar
        | QuestExecType::RandomQuestVar
        | QuestExecType::RandomClosedQuestVar => {
            if let Ok(index) = params.u32(0) {
                edges.push(edge(Kind::Writes, Node::QuestVar(main, index)));
            }
        }
        QuestExecType::BatchSetQuestVar | QuestExecType::UniqueRandomQuestVar => {
            for index in params.list(0, &[',']).unwrap_or_default() {
                edges.push(edge(Kind::Writes, Node::QuestVar(main, index)));
            }
        }
        QuestExecType::SetQuestGlobalVar
        | QuestExecType::IncQuestGlobalVar
        | QuestExecType::DecQuestGlobalVar => {
            if let Ok(key) = params.u32(0) {
                edges.push(edge(Kind::Writes, Node::GlobalVar(key)));
            }
        }
        QuestExecType::AddQuestProgress => {
            let Ok(id) = params.u32(0) else {
                return;
            };
            let fed = quests.content_candidates(QuestContentType::AddQuestProgress, i64::from(id));
            for &quest in fed {
                edges.push(edge(Kind::Progress, Node::Step(quest)));
            }
        }
        QuestExecType::RollbackQuest => {
            if let Ok(quest) = params.u32(0) {
                edges.push(edge(Kind::Rollback, Node::Step(QuestId(quest))));
            }
        }
        QuestExecType::RollbackParentQuest => {
            edges.push(edge(Kind::Rollback, Node::Main(main)));
        }
        _ => {}
    }
}

/// A talk's quest var exec names its main in `params[2]`.
fn talk_edges(talk: &TalkRow, edges: &mut Vec<Edge>) {
    let node = Node::Talk(talk.id);
    for (index, cond) in talk.begin_cond.iter().enumerate() {
        let Some(kind) = cond.kind.known() else {
            continue;
        };
        let site = CondSite {
            node,
            main: talk.quest_id,
            via: Via { group: Group::TalkBegin, index },
            in_talk: true,
        };
        cond_edges(kind, |at| cond.number(at), site, edges);
    }

    for (index, exec) in talk.finish_exec.iter().enumerate() {
        let params = ExecParams::new(&exec.params);
        let via = Via::at(Group::TalkExec, index);
        let to = match exec.kind.known() {
            Some(
                TalkExecType::SetQuestVar | TalkExecType::IncQuestVar | TalkExecType::DecQuestVar,
            ) => match (params.u32(0), params.u32(2)) {
                (Ok(index), Ok(main)) if main != 0 => Node::QuestVar(MainQuestId(main), index),
                _ => continue,
            },
            Some(
                TalkExecType::SetQuestGlobalVar
                | TalkExecType::IncQuestGlobalVar
                | TalkExecType::DecQuestGlobalVar,
            ) => match params.u32(0) {
                Ok(key) => Node::GlobalVar(key),
                Err(_) => continue,
            },
            _ => continue,
        };
        edges.push(Edge::new(Kind::Writes, node, to, via));
    }

    for &next in &talk.next_talks {
        edges.push(Edge::new(Kind::Talk, node, Node::Talk(next), None));
    }
}

fn chapter_edges(chapter: &ChapterRow, edges: &mut Vec<Edge>) {
    let node = Node::Chapter(chapter.id);
    for step in [chapter.begin_quest_id, chapter.end_quest_id] {
        if step.0 != 0 {
            edges.push(Edge::new(Kind::Chapter, Node::Step(step), node, None));
        }
    }
}
