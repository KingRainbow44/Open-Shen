//! Step events the accept data orders in a loop, so none of them is ever reached.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::QuestId;

use crate::binout::quest::SubQuestRow;
use crate::excel::quest::{LogicType, QuestExec};
use crate::excel::quest_type::{QuestCondType, QuestContentType, QuestExecType};
use crate::quest::QuestTables;

/// `QuestState` codes, as the state conds and contents name them.
const STATE_UNFINISHED: i64 = 2;
const STATE_FINISHED: i64 = 3;

/// Each event with the events that can only come after it.
type Order = BTreeMap<StepEvent, Vec<StepEvent>>;

/// A step's accept or finish, the two moments the accept data orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StepEvent {
    Accept(QuestId),
    Finish(QuestId),
}

impl StepEvent {
    pub fn quest(self) -> QuestId {
        match self {
            Self::Accept(quest) | Self::Finish(quest) => quest,
        }
    }
}

/// One `QUEST_EXEC_ADD_QUEST_PROGRESS`.
///
/// A fail exec has no event, it orders nothing.
struct Producer {
    event: Option<StepEvent>,
    count: u32,
}

/// Every strongly connected set of two or more events, each sorted, the sets in event order.
pub fn cycles(tables: &QuestTables) -> Vec<Vec<StepEvent>> {
    let order = order(tables);
    let mut found: Vec<Vec<StepEvent>> = strongly_connected(&order)
        .into_iter()
        .filter(|set| set.len() > 1)
        .collect();
    for set in &mut found {
        set.sort_unstable();
    }

    found.sort_unstable();

    found
}

fn order(tables: &QuestTables) -> Order {
    let producers = producers(tables);
    let mut order = Order::new();
    let mut before = |first: StepEvent, then: StepEvent| order.entry(first).or_default().push(then);
    for sub in tables.subs.iter() {
        let accept = StepEvent::Accept(sub.id);
        let finish = StepEvent::Finish(sub.id);
        before(accept, finish);

        for event in accept_waits_on(tables, sub) {
            before(event, accept);
        }

        for event in finish_waits_on(tables, sub) {
            before(event, finish);
        }

        for event in fed_by(&producers, sub) {
            before(accept, event);
            before(event, finish);
        }
    }

    order
}

fn accept_waits_on(tables: &QuestTables, sub: &SubQuestRow) -> Vec<StepEvent> {
    let Some(accept) = &sub.accept else {
        return Vec::new();
    };

    required(accept.cond_comb, &accept.conds)
        .filter(|cond| cond.kind.known() == Some(QuestCondType::StateEqual))
        .filter_map(|cond| state_event(tables, &cond.params))
        .collect()
}

fn finish_waits_on(tables: &QuestTables, sub: &SubQuestRow) -> Vec<StepEvent> {
    required(sub.finish_cond_comb, &sub.finish_cond)
        .filter(|content| content.kind.known() == Some(QuestContentType::QuestStateEqual))
        .filter_map(|content| state_event(tables, &content.params))
        .collect()
}

/// `[quest, 3]` waits on its finish, `[quest, 2]` on its accept.
///
/// Other states order nothing.
fn state_event(tables: &QuestTables, params: &[i64]) -> Option<StepEvent> {
    let [quest, state, ..] = params else {
        return None;
    };

    let quest = QuestId(u32::try_from(*quest).ok()?);
    if !tables.subs.contains(quest) {
        return None;
    }

    match *state {
        STATE_FINISHED => Some(StepEvent::Finish(quest)),
        STATE_UNFINISHED => Some(StepEvent::Accept(quest)),
        _ => None,
    }
}

/// The producers a required progress count cannot do without.
///
/// Only live quests feed it.
fn fed_by(producers: &BTreeMap<i64, Vec<Producer>>, sub: &SubQuestRow) -> Vec<StepEvent> {
    let own_finish = StepEvent::Finish(sub.id);
    let mut needed = Vec::new();
    for content in required(sub.finish_cond_comb, &sub.finish_cond) {
        if content.kind.known() != Some(QuestContentType::AddQuestProgress) {
            continue;
        }

        let Some(key) = content.params.first() else {
            continue;
        };

        let feeding: Vec<&Producer> = producers
            .get(key)
            .into_iter()
            .flatten()
            .filter(|producer| producer.event != Some(own_finish))
            .collect();
        let total: u64 = feeding
            .iter()
            .map(|producer| u64::from(producer.count))
            .sum();
        for producer in feeding {
            let Some(event) = producer.event else {
                continue;
            };

            let short = total - u64::from(producer.count) < u64::from(content.target());
            if short && event != StepEvent::Accept(sub.id) {
                needed.push(event);
            }
        }
    }

    needed
}

fn producers(tables: &QuestTables) -> BTreeMap<i64, Vec<Producer>> {
    let mut by_key: BTreeMap<i64, Vec<Producer>> = BTreeMap::new();
    for sub in tables.subs.iter() {
        let begin_exec = sub
            .accept
            .as_ref()
            .map_or(&[][..], |accept| &accept.begin_exec);
        let runs = [
            (Some(StepEvent::Accept(sub.id)), begin_exec),
            (Some(StepEvent::Finish(sub.id)), &sub.finish_exec[..]),
            (None, &sub.fail_exec[..]),
        ];
        for (event, execs) in runs {
            for (key, count) in execs.iter().filter_map(progress_added) {
                by_key
                    .entry(key)
                    .or_default()
                    .push(Producer { event, count });
            }
        }
    }

    by_key
}

/// `["1101929", "1"]`.
///
/// Nothing is added unless both params parse.
fn progress_added(exec: &QuestExec) -> Option<(i64, u32)> {
    if exec.kind.known() != Some(QuestExecType::AddQuestProgress) {
        return None;
    }

    let [key, count, ..] = &exec.params[..] else {
        return None;
    };

    Some((key.parse().ok()?, count.parse().ok()?))
}

/// The entries whose failing alone, the rest holding, fails the comb.
fn required<T>(comb: LogicType, list: &[T]) -> impl Iterator<Item = &T> {
    list.iter().enumerate().filter_map(move |(index, entry)| {
        let mut holds = vec![true; list.len()];
        holds[index] = false;

        (!comb.eval(&holds)).then_some(entry)
    })
}

/// Tarjan's components, walked without recursion: a seeded chain runs thousands of steps deep.
fn strongly_connected(order: &Order) -> Vec<Vec<StepEvent>> {
    let mut tarjan = Tarjan {
        order,
        index: BTreeMap::new(),
        low: BTreeMap::new(),
        stack: Vec::new(),
        on_stack: BTreeSet::new(),
        found: Vec::new(),
    };

    for &root in order.keys() {
        if !tarjan.index.contains_key(&root) {
            tarjan.walk(root);
        }
    }

    tarjan.found
}

struct Tarjan<'a> {
    order: &'a Order,
    index: BTreeMap<StepEvent, usize>,
    low: BTreeMap<StepEvent, usize>,
    stack: Vec<StepEvent>,
    on_stack: BTreeSet<StepEvent>,
    found: Vec<Vec<StepEvent>>,
}

impl Tarjan<'_> {
    fn walk(&mut self, root: StepEvent) {
        let order = self.order;

        self.enter(root);

        let mut path = vec![(root, 0)];
        while let Some(top) = path.last_mut() {
            let (event, next) = *top;

            top.1 += 1;

            let after = order.get(&event).map_or(&[][..], Vec::as_slice);
            match after.get(next) {
                Some(&then) if !self.index.contains_key(&then) => {
                    self.enter(then);
                    path.push((then, 0));
                }
                Some(then) if self.on_stack.contains(then) => self.lower(event, self.index[then]),
                Some(_) => {}
                None => {
                    path.pop();
                    self.leave(event, path.last().map(|&(parent, _)| parent));
                }
            }
        }
    }

    fn enter(&mut self, event: StepEvent) {
        let index = self.index.len();
        self.index.insert(event, index);
        self.low.insert(event, index);
        self.stack.push(event);
        self.on_stack.insert(event);
    }

    fn lower(&mut self, event: StepEvent, to: usize) {
        let low = self
            .low
            .get_mut(&event)
            .expect("every walked event was entered");
        *low = (*low).min(to);
    }

    fn leave(&mut self, event: StepEvent, parent: Option<StepEvent>) {
        let low = self.low[&event];
        if let Some(parent) = parent {
            self.lower(parent, low);
        }

        if low != self.index[&event] {
            return;
        }

        let mut set = Vec::new();
        while let Some(member) = self.stack.pop() {
            self.on_stack.remove(&member);
            set.push(member);
            if member == event {
                break;
            }
        }

        self.found.push(set);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::MainQuestId;

    use super::StepEvent::{Accept, Finish};
    use super::*;
    use crate::binout::quest::SubQuestRow;
    use crate::excel::quest::{LogicType, QuestCond, QuestContent, QuestExec};
    use crate::excel::quest_type::{QuestCondType, QuestContentType, QuestExecType, TypeName};
    use crate::server::quest::accept::{AcceptData, OverlaySource};
    use crate::table::Table;

    const MAIN: MainQuestId = MainQuestId(11019);

    fn step(id: u32) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MAIN,
            order: id % 100,
            ..SubQuestRow::default()
        }
    }

    fn waits_on(mut sub: SubQuestRow, comb: LogicType, before: &[(u32, i64)]) -> SubQuestRow {
        let conds = before
            .iter()
            .map(|&(quest, state)| QuestCond {
                kind: TypeName::Known(QuestCondType::StateEqual),
                params: vec![i64::from(quest), state],
                ..QuestCond::default()
            })
            .collect();
        sub.accept = Some(AcceptData {
            cond_comb: comb,
            conds,
            begin_exec: Vec::new(),
            source: OverlaySource::FanSeed,
        });

        sub
    }

    fn after_finished(sub: SubQuestRow, before: u32) -> SubQuestRow {
        waits_on(sub, LogicType::None, &[(before, 3)])
    }

    fn counts(mut sub: SubQuestRow, key: i64, count: u32) -> SubQuestRow {
        sub.finish_cond.push(QuestContent {
            kind: TypeName::Known(QuestContentType::AddQuestProgress),
            params: vec![key, 0],
            count,
            ..QuestContent::default()
        });
        sub
    }

    fn progress(key: u32, count: u32) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(QuestExecType::AddQuestProgress),
            params: vec![key.to_string().into(), count.to_string().into()],
        }
    }

    fn feeds(mut sub: SubQuestRow, key: u32, count: u32) -> SubQuestRow {
        sub.finish_exec.push(progress(key, count));
        sub
    }

    fn cycles_of(subs: Vec<SubQuestRow>) -> Vec<Vec<StepEvent>> {
        let tables = QuestTables::new(
            Table::default(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        );

        cycles(&tables)
    }

    fn quest(id: u32) -> QuestId {
        QuestId(id)
    }

    #[test]
    fn a_chain_of_finished_steps_has_no_cycle() {
        let found = cycles_of(vec![
            step(1101921),
            after_finished(step(1101922), 1101921),
            after_finished(step(1101925), 1101922),
        ]);

        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn two_steps_waiting_on_each_other_s_finish_are_a_cycle() {
        let found = cycles_of(vec![
            after_finished(step(1101901), 1101902),
            after_finished(step(1101902), 1101901),
        ]);

        let events = vec![
            Accept(quest(1101901)),
            Accept(quest(1101902)),
            Finish(quest(1101901)),
            Finish(quest(1101902)),
        ];
        assert_eq!(found, [events]);
    }

    #[test]
    fn a_counter_accepted_after_its_only_producer_finished_is_a_cycle() {
        let found = cycles_of(vec![
            step(1101922),
            feeds(after_finished(step(1101929), 1101922), 1101923, 1),
            counts(after_finished(step(1101923), 1101929), 1101923, 1),
        ]);

        let events = vec![Accept(quest(1101923)), Finish(quest(1101929))];
        assert_eq!(found, [events]);
    }

    #[test]
    fn a_counter_accepted_with_its_producer_has_no_cycle() {
        let found = cycles_of(vec![
            step(1101922),
            feeds(after_finished(step(1101929), 1101922), 1101923, 1),
            counts(after_finished(step(1101923), 1101922), 1101923, 1),
        ]);

        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_producer_another_can_stand_in_for_orders_nothing() {
        let found = cycles_of(vec![
            step(1101922),
            feeds(after_finished(step(1101925), 1101922), 1101929, 1),
            feeds(after_finished(step(1101926), 1101922), 1101929, 1),
            counts(after_finished(step(1101929), 1101925), 1101929, 1),
        ]);

        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn every_producer_a_count_needs_is_required() {
        let found = cycles_of(vec![
            step(1101922),
            feeds(after_finished(step(1101925), 1101922), 1101929, 1),
            feeds(after_finished(step(1101926), 1101922), 1101929, 1),
            counts(after_finished(step(1101929), 1101925), 1101929, 2),
        ]);

        let events = vec![Accept(quest(1101929)), Finish(quest(1101925))];
        assert_eq!(found, [events]);
    }

    #[test]
    fn a_begin_exec_produces_at_its_step_s_accept() {
        let mut producer = after_finished(step(1101925), 1101922);
        let accept = producer.accept.as_mut().unwrap();
        accept.begin_exec.push(progress(1101929, 1));

        let found = cycles_of(vec![
            step(1101922),
            producer,
            counts(after_finished(step(1101929), 1101925), 1101929, 1),
        ]);

        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains(&Accept(quest(1101925))), "{found:?}");
        assert!(found[0].contains(&Accept(quest(1101929))), "{found:?}");
    }

    #[test]
    fn a_fail_exec_producer_stands_in_but_orders_nothing() {
        let mut fallback = after_finished(step(1101926), 1101922);
        fallback.fail_exec.push(progress(1101923, 1));

        let found = cycles_of(vec![
            step(1101922),
            feeds(after_finished(step(1101929), 1101922), 1101923, 1),
            fallback,
            counts(after_finished(step(1101923), 1101929), 1101923, 1),
        ]);

        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_or_accept_list_orders_nothing() {
        let found = cycles_of(vec![
            step(1101921),
            waits_on(step(1101901), LogicType::Or, &[(1101902, 3), (1101921, 3)]),
            after_finished(step(1101902), 1101901),
        ]);

        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_finish_watching_a_step_that_waits_on_it_is_a_cycle() {
        let mut watcher = after_finished(step(303534), 303527);
        watcher.finish_cond.push(QuestContent {
            kind: TypeName::Known(QuestContentType::QuestStateEqual),
            params: vec![303533, 3],
            ..QuestContent::default()
        });

        let found = cycles_of(vec![
            step(303527),
            watcher,
            after_finished(step(303533), 303534),
        ]);

        let events = vec![
            Accept(quest(303533)),
            Finish(quest(303533)),
            Finish(quest(303534)),
        ];
        assert_eq!(found, [events]);
    }

    #[test]
    fn an_accept_waiting_on_a_live_step_orders_after_its_accept() {
        let found = cycles_of(vec![
            waits_on(step(1101901), LogicType::None, &[(1101902, 2)]),
            after_finished(step(1101902), 1101901),
        ]);

        let events = vec![
            Accept(quest(1101901)),
            Accept(quest(1101902)),
            Finish(quest(1101901)),
        ];
        assert_eq!(found, [events]);
        assert_eq!(found[0][2].quest(), quest(1101901));
    }
}
