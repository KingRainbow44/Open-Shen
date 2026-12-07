use std::collections::{BTreeMap, HashMap};
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use open_shen_transport::ServiceKind;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

const STOPPED_EARLY: &str = "stopped before shutdown was requested";

/// The all-in-one stages, in start order.
///
/// Shutdown walks it backwards, so the world saves before storage stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    Registry, // node
    Storage,  // dbgate
    Services, // multi, admin
    World,    // game
    Edge,     // gate, sdk, dispatch
}

/// `[server] shutdown_timeout_ms` for every stage together.
///
/// `World` always keeps `world_reserve`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShutdownBudget {
    pub total: Duration,
    /// The game's `save_drain_timeout_ms` and a margin, or zero when the process runs no game.
    pub world_reserve: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RunOutcome {
    Clean,
    Failed { kind: ServiceKind, error: String },
    Overran(Vec<ServiceKind>),
}

#[derive(Default)]
pub struct StageRunner {
    slots: BTreeMap<Stage, Slot>,
}

#[derive(Default)]
struct Slot {
    token: CancellationToken,
    tasks: JoinSet<Result<(), BoxError>>,
    kinds: HashMap<Id, ServiceKind>,
}

impl StageRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// `run` gets its stage's token.
    ///
    /// Returning before that token is cancelled is a failure.
    pub fn spawn<F>(
        &mut self,
        stage: Stage,
        kind: ServiceKind,
        run: impl FnOnce(CancellationToken) -> F,
    ) where
        F: Future<Output = Result<(), BoxError>> + Send + 'static,
    {
        let slot = self.slots.entry(stage).or_default();
        let token = slot.token.clone();
        let server = run(token.clone());
        let task = slot.tasks.spawn(async move {
            let result = server.await;
            if result.is_ok() && !token.is_cancelled() {
                return Err(STOPPED_EARLY.into());
            }
            result
        });

        slot.kinds.insert(task.id(), kind);
    }

    /// Waits for `shutdown` or the first server to end, then tears down in descending order.
    pub async fn wait(mut self, shutdown: CancellationToken, budget: ShutdownBudget) -> RunOutcome {
        let mut failure = tokio::select! {
            () = shutdown.cancelled() => None,
            failed = self.first_failure() => Some(failed),
        };

        let deadline = Instant::now() + budget.total;
        let world = self.slots.contains_key(&Stage::World);
        let mut overran = Vec::new();
        while let Some((stage, mut slot)) = self.slots.pop_last() {
            let mut timeout = deadline.saturating_duration_since(Instant::now());
            if world && stage > Stage::World {
                timeout = timeout.saturating_sub(budget.world_reserve);
            }

            info!("stopping the {stage:?} stage");
            slot.token.cancel();
            if tokio::time::timeout(timeout, slot.drain(&mut failure))
                .await
                .is_err()
            {
                let late: Vec<ServiceKind> = slot.kinds.into_values().collect();
                error!("the {stage:?} stage overran {timeout:?}, aborting {late:?}");
                overran.extend(late);
            }
        }

        match failure {
            Some((kind, error)) => RunOutcome::Failed { kind, error },
            None if overran.is_empty() => RunOutcome::Clean,
            None => RunOutcome::Overran(overran),
        }
    }

    /// The first server to end before its token.
    ///
    /// It no longer counts in `wait`'s outcome.
    pub(super) async fn first_failure(&mut self) -> (ServiceKind, String) {
        loop {
            let (kind, joined) = poll_fn(|cx| {
                for slot in self.slots.values_mut() {
                    if let Poll::Ready(Some(joined)) = slot.tasks.poll_join_next_with_id(cx) {
                        return Poll::Ready(slot.ended(joined));
                    }
                }
                Poll::Pending
            })
            .await;
            if let Some(error) = failure_text(kind, joined) {
                return (kind, error);
            }
        }
    }
}

impl Slot {
    async fn drain(&mut self, failure: &mut Option<(ServiceKind, String)>) {
        while let Some(joined) = self.tasks.join_next_with_id().await {
            let (kind, joined) = self.ended(joined);
            match failure_text(kind, joined) {
                Some(error) => _ = failure.get_or_insert((kind, error)),
                None => info!("{} stopped", kind.label()),
            }
        }
    }

    fn ended(
        &mut self,
        joined: Result<(Id, Result<(), BoxError>), JoinError>,
    ) -> (ServiceKind, Result<Result<(), BoxError>, JoinError>) {
        let (id, joined) = match joined {
            Ok((id, result)) => (id, Ok(result)),
            Err(error) => (error.id(), Err(error)),
        };
        let kind = self
            .kinds
            .remove(&id)
            .expect("every task is spawned with its kind");

        (kind, joined)
    }
}

/// Logged here, so a failure during teardown is not lost behind the first one.
fn failure_text(
    kind: ServiceKind,
    joined: Result<Result<(), BoxError>, JoinError>,
) -> Option<String> {
    let error = match joined {
        Ok(Ok(())) => return None,
        Ok(Err(error)) => error.to_string(),
        Err(error) if error.is_panic() => "panicked".to_owned(),
        Err(_) => return None,
    };
    error!("{} failed: {error}", kind.label());

    Some(error)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::time::sleep;

    use super::*;

    const BUDGET: ShutdownBudget = ShutdownBudget {
        total: Duration::from_secs(90),
        world_reserve: Duration::from_secs(60),
    };

    type Stops = Arc<Mutex<Vec<ServiceKind>>>;

    /// Records its kind once its token is cancelled, then returns `Ok`.
    fn polite(
        stops: &Stops,
        kind: ServiceKind,
    ) -> impl FnOnce(
        CancellationToken,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send>> {
        let stops = stops.clone();
        move |token| {
            Box::pin(async move {
                token.cancelled().await;
                stops.lock().unwrap().push(kind);
                Ok(())
            })
        }
    }

    /// Takes `took` to stop once its token is cancelled, then records its kind.
    fn slow(
        stops: &Stops,
        kind: ServiceKind,
        took: Duration,
    ) -> impl FnOnce(
        CancellationToken,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send>> {
        let stops = stops.clone();
        move |token| {
            Box::pin(async move {
                token.cancelled().await;
                sleep(took).await;
                stops.lock().unwrap().push(kind);
                Ok(())
            })
        }
    }

    fn stopped(stops: &Stops) -> Vec<ServiceKind> {
        stops.lock().unwrap().clone()
    }

    #[tokio::test(start_paused = true)]
    async fn stages_stop_in_descending_order_whatever_the_spawn_order() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        runner.spawn(
            Stage::Edge,
            ServiceKind::Gate,
            polite(&stops, ServiceKind::Gate),
        );
        runner.spawn(
            Stage::Registry,
            ServiceKind::Node,
            polite(&stops, ServiceKind::Node),
        );
        runner.spawn(
            Stage::World,
            ServiceKind::Game,
            polite(&stops, ServiceKind::Game),
        );
        runner.spawn(
            Stage::Storage,
            ServiceKind::Dbgate,
            polite(&stops, ServiceKind::Dbgate),
        );
        runner.spawn(
            Stage::Edge,
            ServiceKind::Dispatch,
            polite(&stops, ServiceKind::Dispatch),
        );
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let outcome = runner.wait(shutdown, BUDGET).await;

        assert_eq!(outcome, RunOutcome::Clean);
        let order = stopped(&stops);
        assert_eq!(order.len(), 5);
        let edge = [ServiceKind::Gate, ServiceKind::Dispatch];
        assert!(
            order[..2].iter().all(|kind| edge.contains(kind)),
            "{order:?}"
        );
        let rest = [ServiceKind::Game, ServiceKind::Dbgate, ServiceKind::Node];
        assert_eq!(order[2..], rest);
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_fails_triggers_the_ordered_shutdown_of_the_rest() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        runner.spawn(
            Stage::Registry,
            ServiceKind::Node,
            polite(&stops, ServiceKind::Node),
        );
        runner.spawn(
            Stage::Storage,
            ServiceKind::Dbgate,
            polite(&stops, ServiceKind::Dbgate),
        );
        runner.spawn(Stage::World, ServiceKind::Game, |_| async {
            sleep(Duration::from_secs(1)).await;
            Err::<(), BoxError>("world task died".into())
        });

        runner.spawn(
            Stage::Edge,
            ServiceKind::Gate,
            polite(&stops, ServiceKind::Gate),
        );

        let outcome = runner.wait(CancellationToken::new(), BUDGET).await;

        let failed = RunOutcome::Failed {
            kind: ServiceKind::Game,
            error: "world task died".into(),
        };

        assert_eq!(outcome, failed);
        let order = [ServiceKind::Gate, ServiceKind::Dbgate, ServiceKind::Node];
        assert_eq!(stopped(&stops), order);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stage_that_overruns_its_timeout_is_aborted_and_teardown_continues() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        runner.spawn(
            Stage::Registry,
            ServiceKind::Node,
            polite(&stops, ServiceKind::Node),
        );
        runner.spawn(
            Stage::World,
            ServiceKind::Game,
            polite(&stops, ServiceKind::Game),
        );
        runner.spawn(Stage::Edge, ServiceKind::Gate, |_| async {
            sleep(Duration::from_secs(3600)).await;
            Ok(())
        });

        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let outcome = runner.wait(shutdown, BUDGET).await;

        assert_eq!(outcome, RunOutcome::Overran(vec![ServiceKind::Gate]));
        assert_eq!(stopped(&stops), [ServiceKind::Game, ServiceKind::Node]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_returns_before_shutdown_is_reported_as_failed() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        runner.spawn(
            Stage::Registry,
            ServiceKind::Node,
            polite(&stops, ServiceKind::Node),
        );
        runner.spawn(Stage::Storage, ServiceKind::Dbgate, |_| async { Ok(()) });

        let outcome = runner.wait(CancellationToken::new(), BUDGET).await;

        assert!(
            matches!(
                &outcome,
                RunOutcome::Failed { kind: ServiceKind::Dbgate, .. }
            ),
            "{outcome:?}"
        );
        assert_eq!(stopped(&stops), [ServiceKind::Node]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stage_before_world_is_cut_short_to_leave_world_its_reserve() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        runner.spawn(
            Stage::Registry,
            ServiceKind::Node,
            polite(&stops, ServiceKind::Node),
        );
        let drain = Duration::from_secs(59);
        let game = slow(&stops, ServiceKind::Game, drain);
        runner.spawn(Stage::World, ServiceKind::Game, game);
        runner.spawn(Stage::Edge, ServiceKind::Gate, |_| async {
            sleep(Duration::from_secs(3600)).await;
            Ok(())
        });

        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let from = Instant::now();

        let outcome = runner.wait(shutdown, BUDGET).await;

        assert_eq!(outcome, RunOutcome::Overran(vec![ServiceKind::Gate]));
        assert_eq!(stopped(&stops), [ServiceKind::Game, ServiceKind::Node]);
        assert_eq!(from.elapsed(), Duration::from_secs(30) + drain);
    }

    #[tokio::test(start_paused = true)]
    async fn stages_share_one_budget_so_later_stages_get_what_is_left() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        let gate = slow(&stops, ServiceKind::Gate, Duration::from_secs(10));
        runner.spawn(Stage::Edge, ServiceKind::Gate, gate);
        let game = slow(&stops, ServiceKind::Game, Duration::from_secs(70));
        runner.spawn(Stage::World, ServiceKind::Game, game);
        let dbgate = slow(&stops, ServiceKind::Dbgate, Duration::from_secs(20));
        runner.spawn(Stage::Storage, ServiceKind::Dbgate, dbgate);
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let from = Instant::now();

        let outcome = runner.wait(shutdown, BUDGET).await;

        assert_eq!(outcome, RunOutcome::Overran(vec![ServiceKind::Dbgate]));
        assert_eq!(stopped(&stops), [ServiceKind::Gate, ServiceKind::Game]);
        assert_eq!(from.elapsed(), BUDGET.total);
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_world_stage_the_edge_gets_the_whole_budget() {
        let stops = Stops::default();
        let mut runner = StageRunner::new();
        let gate = slow(&stops, ServiceKind::Gate, Duration::from_secs(80));
        runner.spawn(Stage::Edge, ServiceKind::Gate, gate);
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let outcome = runner.wait(shutdown, BUDGET).await;

        assert_eq!(outcome, RunOutcome::Clean);
        assert_eq!(stopped(&stops), [ServiceKind::Gate]);
    }
}
