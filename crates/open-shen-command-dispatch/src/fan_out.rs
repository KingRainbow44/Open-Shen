//! One line run for several players: the calls in flight and the reply they fold into.

use std::collections::HashMap;

use open_shen_commands::Reply;
use open_shen_commands::text::thousands;
use open_shen_transport::admin::AdminError;
use open_shen_types::Uid;
use tokio::task::JoinSet;

use crate::dispatch::{Executed, TargetChange};
use crate::hook::{BoxFuture, Ran};

/// Calls in flight at once; `@a` on a full region must not flood the router.
pub(crate) const MAX_FAN_OUT: usize = 8;

/// Failure lines shown before the rest fold into "...and N more."
const FAILURES_SHOWN: usize = 5;

/// Runs `launch` on each call, at most `MAX_FAN_OUT` at once, answered lowest uid first.
pub(crate) async fn fan_out<T>(
    calls: Vec<(Uid, T)>,
    mut launch: impl FnMut(T) -> BoxFuture<Ran>,
) -> Vec<(Uid, Ran)> {
    let mut waiting = calls.into_iter();
    let mut running = JoinSet::new();
    let mut uid_of = HashMap::new();
    let mut ran = Vec::new();
    loop {
        while running.len() < MAX_FAN_OUT
            && let Some((uid, call)) = waiting.next()
        {
            let task = running.spawn(launch(call));
            uid_of.insert(task.id(), uid);
        }

        let Some(joined) = running.join_next_with_id().await else {
            break;
        };
        let (task, result) = match joined {
            Ok((task, result)) => (task, result),
            Err(error) => {
                let failed = AdminError::Internal(format!("the command task: {error}"));
                (error.id(), Err(failed))
            }
        };
        ran.push((uid_of[&task], result));
    }

    ran.sort_by_key(|(uid, _)| *uid);

    ran
}

/// The calls' replies as one line, then a line per failure, the tail cut to "...and N more."
pub(crate) fn fold(ran: Vec<(Uid, Ran)>) -> Executed {
    let total = ran.len();
    let failed: Vec<(Uid, AdminError)> = ran
        .into_iter()
        .filter_map(|(uid, ran)| ran.err().map(|error| (uid, error)))
        .collect();

    let mut reply = match (failed.len(), total - failed.len()) {
        (0, _) => Reply::success(format!("The command ran for {} players.", count(total))),
        (_, 0) => Reply::error(format!(
            "The command failed for all {} players.",
            count(total)
        )),
        (_, ran) => Reply::warning(format!(
            "The command ran for {} of {} players.",
            count(ran),
            count(total)
        )),
    };
    for (uid, error) in failed.iter().take(FAILURES_SHOWN) {
        reply = reply.line(format!("{uid}: {error}"));
    }
    if let Some(more) = failed
        .len()
        .checked_sub(FAILURES_SHOWN)
        .filter(|more| *more > 0)
    {
        reply = reply.line(format!("...and {} more.", count(more)));
    }

    // A call that ran is an answer: `admin.run` reports an error only when none did.
    let error = match failed.len() == total {
        true => failed.into_iter().next().map(|(_, error)| error),
        false => None,
    };

    Executed { reply, error, target: TargetChange::Keep }
}

fn count(players: usize) -> String {
    thousands(i64::try_from(players).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use open_shen_commands::Status;
    use open_shen_commands::render::plain;

    use super::*;

    fn uids(count: u32) -> Vec<(Uid, ())> {
        (1..=count).map(|uid| (Uid(uid), ())).collect()
    }

    fn offline(uid: u32) -> (Uid, Ran) {
        (Uid(uid), Err(AdminError::PlayerOffline(Uid(uid))))
    }

    fn ok(uid: u32) -> (Uid, Ran) {
        (Uid(uid), Ok(vec![format!("Healed {uid}.")]))
    }

    #[tokio::test(start_paused = true)]
    async fn no_more_than_eight_calls_are_in_flight_at_once() {
        let (running, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));

        let ran = fan_out(uids(20), |()| {
            let (running, most) = (running.clone(), most.clone());
            Box::pin(async move {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_secs(1)).await;
                running.fetch_sub(1, Ordering::SeqCst);
                Ok(Vec::new())
            })
        })
        .await;

        assert_eq!(most.load(Ordering::SeqCst), MAX_FAN_OUT);
        assert_eq!(ran.len(), 20);
    }

    #[tokio::test(start_paused = true)]
    async fn replies_come_back_lowest_uid_first_whatever_order_they_finish_in() {
        let ran = fan_out(uids(3), |()| Box::pin(async { Ok(Vec::new()) })).await;
        let slow_first = fan_out(vec![(Uid(2), 1), (Uid(1), 3)], |seconds| {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                Ok(vec![seconds.to_string()])
            })
        })
        .await;

        let order: Vec<Uid> = ran.iter().map(|(uid, _)| *uid).collect();
        assert_eq!(order, [Uid(1), Uid(2), Uid(3)]);
        assert_eq!(slow_first[0], (Uid(1), Ok(vec!["3".to_owned()])));
    }

    #[test]
    fn every_call_that_ran_folds_into_one_line() {
        let folded = fold((1..=4).map(ok).collect());

        assert_eq!(plain(&folded.reply), ["The command ran for 4 players."]);
        assert_eq!(folded.reply.status, Status::Success);
        assert_eq!(folded.error, None);
    }

    #[test]
    fn failures_follow_the_count_one_line_each() {
        let folded = fold(vec![ok(1), offline(2), ok(3)]);

        assert_eq!(
            plain(&folded.reply),
            [
                "The command ran for 2 of 3 players.",
                "2: Player 2 is offline. This command needs an online player.",
            ]
        );
        assert_eq!(folded.reply.status, Status::Warning);
        assert_eq!(folded.error, None);
    }

    #[test]
    fn failures_past_five_fold_into_and_n_more() {
        let folded = fold((1..=8).map(offline).collect());

        let lines = plain(&folded.reply);
        assert_eq!(lines[0], "Error: The command failed for all 8 players.");
        assert_eq!(
            lines[5],
            "5: Player 5 is offline. This command needs an online player."
        );
        assert_eq!(lines[6], "...and 3 more.");
        assert_eq!(lines.len(), 7);
        assert_eq!(folded.error, Some(AdminError::PlayerOffline(Uid(1))));
    }

    #[test]
    fn counts_get_thousands_separators() {
        let folded = fold((1..=1_200).map(ok).collect());

        assert_eq!(plain(&folded.reply), ["The command ran for 1,200 players."]);
    }
}
