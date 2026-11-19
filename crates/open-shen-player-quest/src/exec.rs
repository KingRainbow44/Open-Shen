//! Begin, finish and fail exec handlers, keyed by `QuestExecType`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use metrics::counter;
use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{MainQuestId, QuestId, Retcode, Uid};
use tracing::{debug, warn};

use crate::handler::{Handlers, Needs, Provenance};
use crate::{bargain, giving};

pub struct ExecCx<'w> {
    pub world: &'w mut World,
    pub player: Entity,
    pub uid: Uid,
    pub quest: QuestId,
    pub main: MainQuestId,
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("param {index} is {raw:?}, expected {want}")]
    BadParam {
        index: usize,
        raw: Box<str>,
        want: &'static str,
    },
    #[error("target refused: {0:?}")]
    Refused(Retcode),
}

pub struct ExecHandler {
    pub kind: QuestExecType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
}

pub(crate) static EXECS: &[ExecHandler] = &[
    official(QuestExecType::ActiveItemGiving, giving::active_item_giving),
    official(QuestExecType::StartBargain, bargain::start_bargain),
    official(QuestExecType::StopBargain, bargain::stop_bargain),
    official(
        QuestExecType::DeactiveItemGiving,
        giving::deactive_item_giving,
    ),
];

const fn official(
    kind: QuestExecType,
    run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
) -> ExecHandler {
    ExecHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run,
    }
}

/// One per process: the game's world preset clones it into every world, so all share one table.
#[derive(Resource, Clone, Debug, Default)]
pub struct QuestExecFailures(Arc<Mutex<BTreeMap<(MainQuestId, QuestExecType), u64>>>);

impl QuestExecFailures {
    pub fn record(&self, main: MainQuestId, kind: QuestExecType) {
        let mut counts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *counts.entry((main, kind)).or_default() += 1;
    }

    pub fn snapshot(&self) -> BTreeMap<(MainQuestId, QuestExecType), u64> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

pub fn exec_handler(kind: QuestExecType) -> Option<&'static ExecHandler> {
    Handlers::BUILT.exec(kind)
}

/// Data order; a failing exec warns and the rest still run, as official `Quest::execAction`.
pub(crate) fn run_execs(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    main: MainQuestId,
    execs: &[QuestExec],
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let handlers = Handlers::of(world);
    for (index, exec) in execs.iter().enumerate() {
        let Some(handler) = exec.kind.known().and_then(|kind| handlers.exec(kind)) else {
            debug!(
                "quest {quest}: exec {index} {:?} has no handler, skipped",
                exec.kind
            );
            continue;
        };
        let mut cx = ExecCx {
            world,
            player,
            uid,
            quest,
            main,
        };
        if let Err(error) = (handler.run)(&mut cx, exec) {
            warn!(
                "quest {quest}: exec {index} {:?} failed: {error}",
                handler.kind
            );
            count_failure(world, main, handler.kind);
        }
    }
}

/// Quest ids stay out of the metric labels so their number stays bounded.
fn count_failure(world: &World, main: MainQuestId, kind: QuestExecType) {
    if let Some(failures) = world.get_resource::<QuestExecFailures>() {
        failures.record(main, kind);
    }
    counter!("open_shen_game_quest_exec_failures_total", "exec" => kind.excel_name()).increment(1);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;
    use crate::handler::is_sorted_without_repeats;

    #[derive(Resource, Default)]
    struct Ran(Vec<Box<str>>);

    fn record(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
        let param = exec.params[0].clone();
        if &*param == "bad" {
            return Err(ExecError::BadParam {
                index: 0,
                raw: param,
                want: "a number",
            });
        }
        cx.world.resource_mut::<Ran>().0.push(param);
        Ok(())
    }

    static TEST_EXECS: &[ExecHandler] = &[ExecHandler {
        kind: QuestExecType::SetQuestVar,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run: record,
    }];

    fn exec(kind: TypeName<QuestExecType>, param: &str) -> QuestExec {
        QuestExec {
            kind,
            params: vec![param.into()],
        }
    }

    #[test]
    fn the_exec_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(EXECS, |handler| handler.kind));
    }

    #[test]
    fn execs_run_in_data_order_past_failing_and_unsupported_ones() {
        let mut world = World::new();
        world.init_resource::<Ran>();
        let player = world.spawn(PlayerUid(Uid(10001))).id();
        let set = TypeName::Known(QuestExecType::SetQuestVar);
        let execs = [
            exec(set.clone(), "1"),
            exec(set.clone(), "bad"),
            exec(TypeName::Known(QuestExecType::RollbackQuest), "9"),
            exec(
                TypeName::Unknown("QUEST_EXEC_FROM_A_LATER_CLIENT".into()),
                "9",
            ),
            exec(set, "2"),
        ];

        world.insert_resource(Handlers {
            execs: TEST_EXECS,
            ..Handlers::BUILT
        });
        run_execs(&mut world, player, QuestId(35100), MainQuestId(351), &execs);

        let ran: Vec<&str> = world.resource::<Ran>().0.iter().map(|p| &**p).collect();
        assert_eq!(ran, ["1", "2"]);
    }

    #[test]
    fn a_failing_exec_is_counted_per_main_quest_and_type() {
        let mut world = World::new();
        world.init_resource::<Ran>();
        world.init_resource::<QuestExecFailures>();
        let player = world.spawn(PlayerUid(Uid(10001))).id();
        let set = TypeName::Known(QuestExecType::SetQuestVar);
        let execs = [
            exec(set.clone(), "bad"),
            exec(set.clone(), "1"),
            exec(set, "bad"),
        ];
        world.insert_resource(Handlers {
            execs: TEST_EXECS,
            ..Handlers::BUILT
        });

        run_execs(&mut world, player, QuestId(35100), MainQuestId(351), &execs);
        run_execs(
            &mut world,
            player,
            QuestId(35200),
            MainQuestId(352),
            &execs[..1],
        );

        let counts = world.resource::<QuestExecFailures>().snapshot();
        let expected = BTreeMap::from([
            ((MainQuestId(351), QuestExecType::SetQuestVar), 2),
            ((MainQuestId(352), QuestExecType::SetQuestVar), 1),
        ]);
        assert_eq!(counts, expected);
    }

    #[test]
    fn clones_of_quest_exec_failures_record_into_one_table() {
        let failures = QuestExecFailures::default();
        let clone = failures.clone();

        clone.record(MainQuestId(351), QuestExecType::RollbackQuest);
        failures.record(MainQuestId(351), QuestExecType::RollbackQuest);

        let key = (MainQuestId(351), QuestExecType::RollbackQuest);
        assert_eq!(failures.snapshot(), BTreeMap::from([(key, 2)]));
    }
}
