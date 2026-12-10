//! The `quest_chain` reply: the links around one main, out to a few mains away.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_player_quest::analysis::chain::{ChainCheck, Outcome, Stall};
use open_shen_resources::{
    Lang, NameKind, QuestCondType, ResourcePack, TalkCond, TalkExec, TalkExecType, TalkRow,
};
use open_shen_types::{MainQuestId, TalkId};
use serde::Serialize;

use super::book::{BookReader, EndExecs, MainDetail, quest_main};
use super::links::{Edge, Links, Node};
use super::{GlobalVar, QuestSnapshot, localized, main_row, main_type, type_name};

pub(super) const MAX_DEPTH: u32 = 3;
pub(super) const MAX_EXPAND: usize = 8;
/// With the walk's own caps, these keep the reply well under `MAX_REPLY_BYTES`.
const MAX_TALKS: usize = 2048;
const MAX_EDGES: usize = 16384;

/// The link graph and the chain check each scan the whole pack, so one set is kept per pack.
static PACK_CHAINS: Mutex<Option<Arc<PackChains>>> = Mutex::new(None);

/// One pack's link graph, chain check and each walked main's stall.
pub(super) struct PackChains {
    data: Arc<ResourcePack>,
    pub(super) links: Links,
    check: ChainCheck,
    /// The walk starts a fresh player on a fixed seed, so a main's verdict never changes.
    stalls: Mutex<HashMap<MainQuestId, Option<StallEntry>>>,
}

/// The mains, talks and edges around a root, before any player state is read.
pub(super) struct ChainPlan {
    root: MainQuestId,
    /// Every main the walk reached, by its distance from the root.
    depths: BTreeMap<MainQuestId, u32>,
    /// The mains shown in full; the rest of `depths` are stubs.
    listed: BTreeSet<MainQuestId>,
    talks: BTreeSet<TalkId>,
    edges: Vec<Edge>,
    truncated: bool,
}

/// What the world copies out for a plan.
#[derive(Clone)]
pub(super) struct ChainWants {
    pub(super) mains: Vec<MainQuestId>,
    pub(super) talks: Vec<TalkId>,
    pub(super) global_vars: Vec<u32>,
}

/// The player's side of a plan, read off the world.
pub(super) struct ChainRead {
    pub(super) snapshot: QuestSnapshot,
    pub(super) end: BTreeMap<MainQuestId, EndExecs>,
    pub(super) finished_talks: BTreeSet<TalkId>,
}

#[derive(Debug, Serialize)]
pub(super) struct ChainReply {
    root: u32,
    mains: Vec<ChainMain>,
    stubs: Vec<Stub>,
    talks: Vec<TalkEntry>,
    global_vars: Vec<GlobalVar>,
    edges: Vec<Edge>,
    stalls: Vec<StallEntry>,
    truncated: bool,
}

#[derive(Debug, Serialize)]
struct ChainMain {
    depth: u32,
    #[serde(flatten)]
    detail: MainDetail,
}

#[derive(Debug, Serialize)]
struct Stub {
    id: u32,
    title: String,
    title_hash: u32,
    #[serde(rename = "type")]
    kind: &'static str,
    state: &'static str,
}

#[derive(Debug, Serialize)]
struct TalkEntry {
    id: u32,
    main: u32,
    finished: bool,
    next: Vec<u32>,
    begin: TalkBegin,
    finish_exec: Vec<TypedParams>,
}

#[derive(Debug, Serialize)]
struct TalkBegin {
    comb: &'static str,
    conds: Vec<TypedParams>,
}

/// A talk cond or exec, its params strings as in the data.
#[derive(Debug, Serialize)]
struct TypedParams {
    #[serde(rename = "type")]
    kind: String,
    params: Vec<Box<str>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct StallEntry {
    node: Node,
    reason: String,
}

impl ChainPlan {
    /// `expand` lists the walk's stubs it names, without walking on from them.
    pub(super) fn new(
        data: &ResourcePack,
        links: &Links,
        root: MainQuestId,
        depth: u32,
        expand: &[MainQuestId],
    ) -> Self {
        let quests = data.quest();
        let (mut depths, mut truncated) = links.reach(root, depth);
        let (expanded, cut) = links.expand(&mut depths, depth, expand);
        truncated |= cut;
        let walked = depths.iter().filter(|&(_, &at)| at <= depth);
        let listed: BTreeSet<MainQuestId> = walked.map(|(&main, _)| main).chain(expanded).collect();

        let mut edges = select(links, &depths, &listed);
        truncated |= edges.len() > MAX_EDGES;
        edges.truncate(MAX_EDGES);

        let owned = listed
            .iter()
            .flat_map(|&main| quests.talk.talks_of(main).iter().copied());
        let named = edges.iter().flat_map(|edge| [edge.from, edge.to]);
        let named = named.filter_map(|node| match node {
            Node::Talk(talk) => Some(talk),
            _ => None,
        });
        let mut talks: BTreeSet<TalkId> = owned.chain(named).collect();
        if talks.len() > MAX_TALKS {
            truncated = true;
            while talks.len() > MAX_TALKS {
                talks.pop_last();
            }
            edges.retain(|edge| {
                [edge.from, edge.to]
                    .iter()
                    .all(|node| !matches!(node, Node::Talk(talk) if !talks.contains(talk)))
            });
        }

        Self { root, depths, listed, talks, edges, truncated }
    }

    fn listed(&self) -> impl Iterator<Item = MainQuestId> + '_ {
        self.listed.iter().copied()
    }

    fn global_vars(&self) -> BTreeSet<u32> {
        let nodes = self.edges.iter().flat_map(|edge| [edge.from, edge.to]);
        let keys = nodes.filter_map(|node| match node {
            Node::GlobalVar(key) => Some(key),
            _ => None,
        });

        keys.collect()
    }

    pub(super) fn wants(&self) -> ChainWants {
        ChainWants {
            mains: self.listed().collect(),
            talks: self.talks.iter().copied().collect(),
            global_vars: self.global_vars().into_iter().collect(),
        }
    }

    /// `None` when the root is neither in the pack nor held.
    pub(super) fn render(
        &self,
        data: &ResourcePack,
        lang: Lang,
        mut read: ChainRead,
        stalls: Vec<StallEntry>,
    ) -> Option<ChainReply> {
        let root_end = read.end.remove(&self.root).unwrap_or_default();
        let root = quest_main(data, self.root, &read.snapshot, root_end)?;

        let mut listed: Vec<(u32, MainQuestId)> = self
            .listed()
            .filter(|&main| main != self.root)
            .map(|main| (self.depths[&main], main))
            .collect();
        listed.sort_unstable();

        let mut mains = vec![ChainMain { depth: 0, detail: root }];
        for (depth, main) in listed {
            let end = read.end.remove(&main).unwrap_or_default();
            if let Some(detail) = quest_main(data, main, &read.snapshot, end) {
                mains.push(ChainMain { depth, detail });
            }
        }

        Some(ChainReply {
            root: self.root.0,
            mains,
            stubs: self.stubs(data, lang, &read.snapshot),
            talks: self.talk_entries(data, &read.finished_talks),
            global_vars: read.snapshot.global_vars,
            edges: self.edges.clone(),
            stalls,
            truncated: self.truncated,
        })
    }

    fn stubs(&self, data: &ResourcePack, lang: Lang, snapshot: &QuestSnapshot) -> Vec<Stub> {
        let reader = BookReader::new(data, snapshot);
        let unlisted = self
            .depths
            .keys()
            .filter(|main| !self.listed.contains(main));
        let stubs = unlisted.filter(|&&main| reader.knows(main));
        let stub = |&main: &MainQuestId| {
            let row = main_row(data, main);
            Stub {
                id: main.0,
                title: localized(data.names(), NameKind::Quest, lang, main.0).to_owned(),
                title_hash: row.map_or(0, |row| row.title_text_map_hash),
                kind: row.map_or("", main_type),
                state: reader.main_state(main),
            }
        };

        stubs.map(stub).collect()
    }

    fn talk_entries(&self, data: &ResourcePack, finished: &BTreeSet<TalkId>) -> Vec<TalkEntry> {
        let blank = TalkRow::default();
        let talks = &data.quest().talk.talks;
        let entry = |&id: &TalkId| {
            let row = talks.get(id).unwrap_or(&blank);
            let cond = |cond: &TalkCond| TypedParams {
                kind: type_name(&cond.kind, QuestCondType::excel_name),
                params: cond.params.clone(),
            };
            let exec = |exec: &TalkExec| TypedParams {
                kind: type_name(&exec.kind, TalkExecType::excel_name),
                params: exec.params.clone(),
            };

            TalkEntry {
                id: id.0,
                main: row.quest_id.0,
                finished: finished.contains(&id),
                next: row.next_talks.iter().map(|next| next.0).collect(),
                begin: TalkBegin {
                    comb: row.begin_cond_comb.excel_name(),
                    conds: row.begin_cond.iter().map(cond).collect(),
                },
                finish_exec: row.finish_exec.iter().map(exec).collect(),
            }
        };

        self.talks.iter().map(entry).collect()
    }
}

impl PackChains {
    pub(super) fn of(data: &Arc<ResourcePack>) -> Arc<Self> {
        let mut cached = PACK_CHAINS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(chains) = cached.as_ref()
            && Arc::ptr_eq(&chains.data, data)
        {
            return chains.clone();
        }

        let chains = Self::new(data);
        *cached = Some(chains.clone());

        chains
    }

    /// Builds a pack's set without caching it, so the dump test leaves the cache alone.
    pub(super) fn new(data: &Arc<ResourcePack>) -> Arc<Self> {
        Arc::new(Self {
            data: data.clone(),
            links: Links::of(data.quest()),
            check: ChainCheck::new(data.clone()),
            stalls: Mutex::default(),
        })
    }

    /// The chain check's verdict on each listed main that stalls, walked from a fresh player.
    pub(super) fn stalls(&self, plan: &ChainPlan) -> Vec<StallEntry> {
        let quests = self.data.quest();
        let walkable = plan
            .listed()
            .filter(|&main| !quests.subs_of(main).is_empty());

        walkable.filter_map(|main| self.stall(main)).collect()
    }

    /// Walks outside the lock; two requests racing on one main both walk and agree.
    fn stall(&self, main: MainQuestId) -> Option<StallEntry> {
        let memo = || self.stalls.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stall) = memo().get(&main) {
            return stall.clone();
        }

        // The walk's own warnings and exec failure counts are about its sandbox, not the server.
        let quiet = tracing::subscriber::NoSubscriber::default();
        let report = tracing::subscriber::with_default(quiet, || {
            metrics::with_local_recorder(&metrics::NoopRecorder, || self.check.walk(main))
        });
        let stall = match report.outcome {
            Outcome::Stalls { step, stall } => {
                Some(StallEntry { node: Node::Step(step), reason: reason(&stall) })
            }
            _ => None,
        };
        memo().insert(main, stall.clone());

        stall
    }
}

/// `AcceptNeverHolds(QUEST_COND_QUEST_VAR_EQUAL)`, the gate report's `Kind(arg)` shape.
fn reason(stall: &Stall) -> String {
    let kind = stall.kind();
    match stall {
        Stall::AcceptNeverHolds(name) | Stall::ContentNeverHolds(name) => format!("{kind}({name})"),
        Stall::GlobalVarNeverSet(id) | Stall::GivingNeverOpened(id) => format!("{kind}({id})"),
        Stall::TalkMissing(talk) | Stall::TalkNeverBegins(talk) | Stall::ExclusiveTalks(talk) => {
            format!("{kind}({})", talk.0)
        }
        Stall::Spent(touch) => format!("{kind}({touch})"),
        _ => kind.to_owned(),
    }
}

/// A listed main's edges, and a stub's that reach a listed main or a shared node one touches.
///
/// A stub's step is drawn as its main.
fn select(
    links: &Links,
    depths: &BTreeMap<MainQuestId, u32>,
    listed: &BTreeSet<MainQuestId>,
) -> Vec<Edge> {
    let listed = |main: &MainQuestId| listed.contains(main);
    let known = |main: &MainQuestId| depths.contains_key(main);

    let mut near = BTreeSet::new();
    for link in depths
        .keys()
        .filter(|main| listed(main))
        .flat_map(|&main| links.of_main(main))
    {
        let ends = [link.edge.from, link.edge.to].into_iter().zip(link.owners);
        near.extend(
            ends.filter(|(_, owner)| owner.is_none())
                .map(|(node, _)| node),
        );
    }

    let owned = depths.keys().flat_map(|&main| links.of_main(main));
    let shared = near.iter().flat_map(|&node| links.of_shared(node));
    let mut edges = BTreeSet::new();
    for link in owned.chain(shared) {
        let owners = link.owners.iter().flatten();
        let touches_near = [link.edge.from, link.edge.to]
            .into_iter()
            .zip(link.owners)
            .any(|(node, owner)| owner.is_none() && near.contains(&node));
        if owners.clone().all(known) && (owners.clone().any(listed) || touches_near) {
            edges.insert(link.drawn(listed));
        }
    }

    edges.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::state::{ParentQuest, QuestBook};
    use open_shen_resources::{
        AcceptData, ChapterRow, LogicType, MainQuestRow, OverlaySource, QuestCond, QuestContent,
        QuestContentType, QuestExec, QuestExecType, QuestTables, SubQuestRow, Table, TalkTables,
        TypeName,
    };
    use open_shen_types::{ChapterId, QuestId};
    use serde_json::{Value, json};

    use super::*;
    use crate::runtime::testing::test_pack;

    const ROOT: MainQuestId = MainQuestId(351);

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        let mut params = params.to_vec();
        params.resize(5, 0);
        QuestCond {
            kind: TypeName::Known(kind),
            params,
            ..QuestCond::default()
        }
    }

    fn content(kind: QuestContentType, params: &[i64]) -> QuestContent {
        QuestContent {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            count: 1,
            ..QuestContent::default()
        }
    }

    fn exec(kind: QuestExecType, params: &[&str]) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(kind),
            params: params.iter().map(|&param| param.into()).collect(),
        }
    }

    fn step(id: u32, conds: Vec<QuestCond>) -> SubQuestRow {
        let accept = AcceptData {
            cond_comb: LogicType::And,
            conds,
            begin_exec: Vec::new(),
            source: OverlaySource::FanSeed,
        };

        SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(id / 100),
            order: id % 100,
            accept: Some(accept),
            ..SubQuestRow::default()
        }
    }

    fn talk(id: u32, begin_cond: Vec<TalkCond>, finish_exec: Vec<TalkExec>) -> TalkRow {
        TalkRow {
            id: TalkId(id),
            quest_id: ROOT,
            begin_cond,
            finish_exec,
            ..TalkRow::default()
        }
    }

    /// 351 -> 352 on a step state, 352 -> 353 on global var 1001, 354 -> 353 on progress 77.
    ///
    /// 351's two steps also link through quest var 0, its talks, a rollback and chapter 1001.
    fn chain_pack() -> ResourcePack {
        let first = SubQuestRow {
            finish_cond: vec![content(QuestContentType::CompleteTalk, &[3510101])],
            finish_exec: vec![exec(QuestExecType::SetQuestVar, &["0", "1"])],
            ..step(35101, Vec::new())
        };
        let after_first = vec![
            cond(QuestCondType::StateEqual, &[35101, 3]),
            cond(QuestCondType::QuestVarEqual, &[0, 1]),
        ];
        let second = SubQuestRow {
            fail_exec: vec![exec(QuestExecType::RollbackQuest, &["35101"])],
            ..step(35102, after_first)
        };
        let not_second = vec![cond(QuestCondType::StateNotEqual, &[35102, 3])];
        let writer = SubQuestRow {
            finish_exec: vec![exec(QuestExecType::SetQuestGlobalVar, &["1001", "1"])],
            ..step(35201, not_second)
        };
        let on_var = vec![cond(QuestCondType::QuestGlobalVarEqual, &[1001, 1])];
        let reader = SubQuestRow {
            finish_cond: vec![content(QuestContentType::AddQuestProgress, &[77])],
            ..step(35301, on_var)
        };
        let feeder = SubQuestRow {
            finish_exec: vec![exec(QuestExecType::AddQuestProgress, &["77", "1"])],
            ..step(35401, Vec::new())
        };
        let subs = vec![first, second, writer, reader, feeder];

        let running_first = TalkCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec!["35101".into(), "2".into()],
        };
        let set_var = TalkExec {
            kind: TypeName::Known(TalkExecType::SetQuestVar),
            params: vec!["1".into(), "1".into(), "351".into()],
        };
        let opening = TalkRow {
            next_talks: vec![TalkId(3510102)],
            ..talk(3510101, vec![running_first], vec![set_var])
        };
        let talks = vec![opening, talk(3510102, Vec::new(), Vec::new())];

        let chapter = ChapterRow {
            id: ChapterId(1001),
            begin_quest_id: QuestId(35101),
            end_quest_id: QuestId(35102),
            ..ChapterRow::default()
        };

        pack_of(&[351, 352, 353, 354], subs, talks, vec![chapter])
    }

    fn pack_of(
        mains: &[u32],
        subs: Vec<SubQuestRow>,
        talks: Vec<TalkRow>,
        chapters: Vec<ChapterRow>,
    ) -> ResourcePack {
        let main = |&id: &u32| MainQuestRow { id: MainQuestId(id), ..MainQuestRow::default() };
        let mains = mains.iter().map(main).collect();

        let mut quests = QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::from_rows("chapters", chapters).unwrap(),
            Table::default(),
        );
        quests.talk = TalkTables::new(Table::from_rows("talks", talks).unwrap());

        let mut pack = test_pack();
        pack.set_quest(quests);

        pack
    }

    fn read(finished: &[u32]) -> ChainRead {
        ChainRead {
            snapshot: QuestSnapshot {
                global_vars: vec![GlobalVar { id: 1001, value: 2 }],
                ..QuestSnapshot::default()
            },
            end: BTreeMap::new(),
            finished_talks: finished.iter().map(|&talk| TalkId(talk)).collect(),
        }
    }

    fn plan(pack: &ResourcePack, root: u32, depth: u32, expand: &[u32]) -> ChainPlan {
        let expand: Vec<MainQuestId> = expand.iter().map(|&main| MainQuestId(main)).collect();

        ChainPlan::new(
            pack,
            &Links::of(pack.quest()),
            MainQuestId(root),
            depth,
            &expand,
        )
    }

    fn expanded(pack: &ResourcePack, root: u32, depth: u32, expand: &[u32]) -> Value {
        let plan = plan(pack, root, depth, expand);
        let reply = plan.render(pack, Lang::En, read(&[3510101]), Vec::new());

        serde_json::to_value(reply.unwrap()).unwrap()
    }

    fn reply(pack: &ResourcePack, depth: u32) -> Value {
        expanded(pack, ROOT.0, depth, &[])
    }

    fn ids(list: &Value) -> Vec<&Value> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|entry| &entry["id"])
            .collect()
    }

    fn edges(reply: &Value) -> &Vec<Value> {
        reply["edges"].as_array().unwrap()
    }

    #[test]
    fn one_main_out_lists_its_neighbour_and_stubs_the_next_with_each_edge_kind() {
        let pack = chain_pack();

        let reply = reply(&pack, 1);

        let depths: Vec<&Value> = reply["mains"]
            .as_array()
            .unwrap()
            .iter()
            .map(|main| &main["depth"])
            .collect();
        assert_eq!(ids(&reply["mains"]), [351, 352]);
        assert_eq!(depths, [0, 1]);
        assert_eq!(ids(&reply["stubs"]), [353]);
        assert_eq!(ids(&reply["talks"]), [3510101, 3510102]);
        let expected = [
            json!({ "kind": "requires", "from": "step:35101", "to": "step:35102",
                    "via": { "group": "accept", "index": 0 }, "state": "finished",
                    "negated": false }),
            json!({ "kind": "requires", "from": "step:35102", "to": "step:35201",
                    "via": { "group": "accept", "index": 0 }, "state": "finished",
                    "negated": true }),
            json!({ "kind": "writes", "from": "step:35101", "to": "qvar:351:0",
                    "via": { "group": "finish_exec", "index": 0 } }),
            json!({ "kind": "reads", "from": "qvar:351:0", "to": "step:35102",
                    "via": { "group": "accept", "index": 1 } }),
            json!({ "kind": "talk", "from": "talk:3510101", "to": "step:35101",
                    "via": { "group": "finish", "index": 0 } }),
            json!({ "kind": "talk", "from": "step:35101", "to": "talk:3510101",
                    "via": { "group": "talk_begin", "index": 0 }, "state": "running",
                    "negated": false }),
            json!({ "kind": "talk", "from": "talk:3510101", "to": "talk:3510102" }),
            json!({ "kind": "writes", "from": "talk:3510101", "to": "qvar:351:1",
                    "via": { "group": "talk_exec", "index": 0 } }),
            json!({ "kind": "rollback", "from": "step:35102", "to": "step:35101",
                    "via": { "group": "fail_exec", "index": 0 } }),
            json!({ "kind": "chapter", "from": "step:35101", "to": "chapter:1001" }),
            json!({ "kind": "chapter", "from": "step:35102", "to": "chapter:1001" }),
            json!({ "kind": "writes", "from": "step:35201", "to": "gvar:1001",
                    "via": { "group": "finish_exec", "index": 0 } }),
            json!({ "kind": "reads", "from": "gvar:1001", "to": "main:353",
                    "via": { "group": "accept", "index": 0 } }),
        ];
        let edges = edges(&reply);
        for edge in &expected {
            assert!(edges.contains(edge), "{edge} missing from {edges:#?}");
        }
        assert_eq!(edges.len(), expected.len(), "{edges:#?}");
    }

    #[test]
    fn a_stub_s_steps_are_drawn_as_its_main_and_its_own_links_stay_out() {
        let pack = chain_pack();
        let plan = plan(&pack, ROOT.0, 0, &[]);

        let reply = reply(&pack, 0);

        let to_stub = json!({ "kind": "requires", "from": "step:35102", "to": "main:352",
                              "via": { "group": "accept", "index": 0 }, "state": "finished",
                              "negated": true });
        assert_eq!(ids(&reply["mains"]), [351]);
        assert_eq!(ids(&reply["stubs"]), [352]);
        assert!(edges(&reply).contains(&to_stub));
        assert!(!reply["edges"].to_string().contains("35201"));
        assert!(!reply["edges"].to_string().contains("gvar"));
        assert!(plan.wants().global_vars.is_empty());
    }

    #[test]
    fn the_widest_depth_reaches_a_progress_feed_two_mains_past_a_global_var() {
        let pack = chain_pack();
        let plan = plan(&pack, ROOT.0, MAX_DEPTH, &[]);

        let reply = reply(&pack, MAX_DEPTH);

        let feed = json!({ "kind": "progress", "from": "step:35401", "to": "step:35301",
                           "via": { "group": "finish_exec", "index": 0 } });
        assert_eq!(ids(&reply["mains"]), [351, 352, 353, 354]);
        assert_eq!(reply["stubs"], json!([]));
        assert!(edges(&reply).contains(&feed));
        assert_eq!(plan.wants().global_vars, [1001]);
    }

    #[test]
    fn the_reply_carries_the_root_its_stubs_talks_and_vars_as_the_document_spells_them() {
        let pack = chain_pack();

        let reply = reply(&pack, 0);

        let talk = json!({
            "id": 3510101, "main": 351, "finished": true, "next": [3510102],
            "begin": { "comb": "LOGIC_NONE",
                       "conds": [ { "type": "QUEST_COND_STATE_EQUAL",
                                    "params": ["35101", "2"] } ] },
            "finish_exec": [ { "type": "TALK_EXEC_SET_QUEST_VAR", "params": ["1", "1", "351"] } ]
        });
        let stub =
            json!({ "id": 352, "title": "", "title_hash": 0, "type": "AQ", "state": "none" });
        assert_eq!(reply["root"], 351);
        assert_eq!(reply["mains"][0]["depth"], 0);
        assert_eq!(reply["mains"][0]["state"], "none");
        assert_eq!(reply["mains"][0]["steps"][1]["id"], 35102);
        assert_eq!(reply["stubs"][0], stub);
        assert_eq!(reply["talks"][0], talk);
        assert_eq!(reply["talks"][1]["finished"], false);
        assert_eq!(reply["global_vars"], json!([{ "id": 1001, "value": 2 }]));
        assert_eq!(reply["stalls"], json!([]));
        assert_eq!(reply["truncated"], false);
    }

    #[test]
    fn a_main_neither_in_the_pack_nor_held_is_not_found() {
        let pack = chain_pack();
        let plan = plan(&pack, 999, 1, &[]);

        let reply = plan.render(&pack, Lang::En, read(&[]), Vec::new());

        assert!(reply.is_none());
    }

    /// 361's step writes vars 1 and 2 and its talk waits for it unstarted; 360 has no row.
    fn unique_pack() -> ResourcePack {
        let unique = exec(QuestExecType::UniqueRandomQuestVar, &["1,2", "1", "6"]);
        let writer = SubQuestRow {
            finish_exec: vec![unique],
            ..step(36101, Vec::new())
        };
        let begin = |kind| TalkCond {
            kind: TypeName::Known(kind),
            params: vec!["36101".into(), "1".into()],
        };
        let not_received = TalkRow {
            quest_id: MainQuestId(361),
            ..talk(3610101, vec![begin(QuestCondType::QuestNotReceive)], vec![])
        };
        let unknown = TalkRow {
            quest_id: MainQuestId(360),
            ..talk(3600101, vec![begin(QuestCondType::StateEqual)], Vec::new())
        };

        let talks = vec![not_received, unknown];

        pack_of(&[361], vec![writer], talks, Vec::new())
    }

    #[test]
    fn a_not_received_cond_and_a_unique_random_var_make_their_edges() {
        let pack = unique_pack();
        let plan = plan(&pack, 361, 0, &[]);

        let reply = plan.render(&pack, Lang::En, read(&[]), Vec::new());

        let reply = serde_json::to_value(reply.unwrap()).unwrap();
        let expected = [
            json!({ "kind": "writes", "from": "step:36101", "to": "qvar:361:1",
                    "via": { "group": "finish_exec", "index": 0 } }),
            json!({ "kind": "writes", "from": "step:36101", "to": "qvar:361:2",
                    "via": { "group": "finish_exec", "index": 0 } }),
            json!({ "kind": "talk", "from": "step:36101", "to": "talk:3610101",
                    "via": { "group": "talk_begin", "index": 0 }, "state": "unstarted",
                    "negated": false }),
        ];
        let edges = edges(&reply);
        for edge in &expected {
            assert!(edges.contains(edge), "{edge} missing from {edges:#?}");
        }
    }

    #[test]
    fn a_stub_neither_in_the_pack_nor_held_is_left_out() {
        let pack = unique_pack();
        let plan = plan(&pack, 361, 0, &[]);
        let mut held = read(&[]);
        held.snapshot.book = QuestBook::with_parents([ParentQuest::new(MainQuestId(360))]);

        let unknown = plan.render(&pack, Lang::En, read(&[]), Vec::new()).unwrap();
        let held = plan.render(&pack, Lang::En, held, Vec::new()).unwrap();

        let unknown = serde_json::to_value(unknown).unwrap();
        let held = serde_json::to_value(held).unwrap();
        assert_eq!(unknown["stubs"], json!([]));
        assert_eq!(ids(&held["stubs"]), [360]);
    }

    #[test]
    fn a_stall_reads_as_its_kind_and_what_it_names() {
        let never = Stall::AcceptNeverHolds("QUEST_COND_QUEST_VAR_EQUAL".into());
        let entry = StallEntry {
            node: Node::Step(QuestId(35105)),
            reason: reason(&never),
        };

        let entry = serde_json::to_value(entry).unwrap();

        let expected = json!({ "node": "step:35105",
                               "reason": "AcceptNeverHolds(QUEST_COND_QUEST_VAR_EQUAL)" });
        assert_eq!(entry, expected);
        assert_eq!(
            reason(&Stall::GlobalVarNeverSet(1001)),
            "GlobalVarNeverSet(1001)"
        );
        assert_eq!(reason(&Stall::Failed), "Failed");
    }

    #[test]
    fn an_expanded_stub_is_listed_in_full_and_stubs_its_own_neighbours() {
        let pack = chain_pack();

        let one_out = expanded(&pack, 351, 0, &[352]);
        let further = expanded(&pack, 351, 1, &[353]);

        assert_eq!(one_out, reply(&pack, 1));
        assert_eq!(ids(&further["mains"]), [351, 352, 353]);
        assert_eq!(further["mains"][2]["depth"], 2);
        assert_eq!(ids(&further["stubs"]), [354]);
        assert!(further["edges"].to_string().contains("main:354"));
    }

    #[test]
    fn an_expand_the_walk_never_reached_or_already_listed_changes_nothing() {
        let pack = chain_pack();

        let unreached = expanded(&pack, 351, 0, &[353, 354, 999]);
        let listed = expanded(&pack, 351, 1, &[351, 352]);

        assert_eq!(unreached, reply(&pack, 0));
        assert_eq!(listed, reply(&pack, 1));
    }

    /// 400 feeds 401 to 430; 401 feeds 450 to 452.
    fn wide_pack() -> ResourcePack {
        let after =
            |id: u32, quest: i64| step(id, vec![cond(QuestCondType::StateEqual, &[quest, 3])]);
        let mut subs = vec![step(40001, Vec::new())];
        subs.extend((401..=430).map(|main| after(main * 100 + 1, 40001)));
        subs.extend((450..=452).map(|main| after(main * 100 + 1, 40101)));
        let mains: Vec<u32> = [400]
            .into_iter()
            .chain(401..=430)
            .chain(450..=452)
            .collect();

        pack_of(&mains, subs, Vec::new(), Vec::new())
    }

    #[test]
    fn expansions_past_the_main_cap_are_dropped_in_request_order() {
        let pack = wide_pack();

        let walked = expanded(&pack, 400, 1, &[]);
        let capped = expanded(&pack, 400, 1, &[452, 450, 451]);

        assert_eq!(walked["mains"].as_array().unwrap().len(), 31);
        assert_eq!(walked["truncated"], false);
        assert_eq!(capped["mains"].as_array().unwrap().len(), 32);
        assert_eq!(capped["mains"][31]["id"], 452);
        assert_eq!(ids(&capped["stubs"]), [450, 451]);
        assert_eq!(capped["truncated"], true);
    }

    #[test]
    fn a_second_chain_reuses_the_pack_s_links_and_stall_verdicts() {
        let pack = Arc::new(chain_pack());
        let first = PackChains::of(&pack);
        let plan = ChainPlan::new(&pack, &first.links, ROOT, 0, &[]);
        first.stalls(&plan);
        let planted = StallEntry {
            node: Node::Main(ROOT),
            reason: "planted".to_owned(),
        };
        first
            .stalls
            .lock()
            .unwrap()
            .insert(ROOT, Some(planted.clone()));

        let second = PackChains::of(&pack);

        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(second.stalls(&plan), [planted]);
    }
}
