//! One line run for several players: the calls in flight and the reply they fold into.

use std::collections::HashMap;
use std::time::Duration;

use open_shen_commands::Reply;
use open_shen_commands::render::message;
use open_shen_commands::text::thousands;
use open_shen_transport::admin::{AdminError, RUN_TIMEOUT};
use open_shen_types::Uid;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};
use tracing::warn;

use crate::dispatch::{Executed, TargetChange};
use crate::hook::{BoxFuture, Ran};

/// Calls in flight at once; `@a` on a full region must not flood the router.
pub(crate) const MAX_FAN_OUT: usize = 8;

/// Half of what `admin.run` waits, leaving the rest for finding the players.
pub(crate) const FAN_OUT_DEADLINE: Duration = Duration::from_secs(RUN_TIMEOUT.as_secs() / 2);

/// Detail lines shown before the rest fold into "...and N more."
const SHOWN: usize = 5;

/// Runs `launch` on each call, `MAX_FAN_OUT` at once, lowest uid first; late ones time out.
pub(crate) async fn fan_out<T>(
    calls: Vec<(Uid, T)>,
    within: Duration,
    mut launch: impl FnMut(T) -> BoxFuture<Ran>,
) -> Vec<(Uid, Ran)> {
    let deadline = Instant::now() + within;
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

        let Ok(Some(joined)) = timeout_at(deadline, running.join_next_with_id()).await else {
            break;
        };
        let (task, result) = match joined {
            Ok((task, result)) => (task, result),
            Err(error) => {
                warn!(%error, "fanned-out command task failed");
                let failed =
                    AdminError::Internal("the command stopped before it answered".to_owned());
                (error.id(), Err(failed))
            }
        };
        if let Some(uid) = uid_of.remove(&task) {
            ran.push((uid, result));
        }
    }

    let late = uid_of.into_values().chain(waiting.map(|(uid, _)| uid));
    ran.extend(late.map(|uid| (uid, Err(AdminError::Timeout("command".to_owned())))));
    ran.sort_by_key(|(uid, _)| *uid);

    ran
}

/// A count line, then the replies: once when all alike, else a line per player, failures first.
pub(crate) fn fold(ran: Vec<(Uid, Ran)>) -> Executed {
    let total = ran.len();
    let mut replies = Vec::new();
    let mut failed = Vec::new();
    for (uid, ran) in ran {
        match ran {
            Ok(lines) => replies.push((uid, lines)),
            Err(error) => failed.push((uid, error)),
        }
    }

    let mut reply = match (failed.len(), replies.len()) {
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

    let mut details: Vec<String> = failed
        .iter()
        .map(|(uid, error)| about(*uid, &error.to_string()))
        .collect();
    match replies.split_first() {
        Some(((_, first), rest))
            if !rest.is_empty() && rest.iter().all(|(_, lines)| lines == first) =>
        {
            for line in first {
                reply = reply.line(line.as_str());
            }
        }
        _ => details.extend(
            replies
                .iter()
                .filter(|(_, lines)| !lines.is_empty())
                .map(|(uid, lines)| about(*uid, &lines.join(" "))),
        ),
    }

    for detail in details.iter().take(SHOWN) {
        reply = reply.line(detail.as_str());
    }
    if let Some(more) = details.len().checked_sub(SHOWN).filter(|more| *more > 0) {
        reply = reply.line(format!("...and {} more.", count(more)));
    }

    // A call that ran is an answer: `admin.run` reports an error only when none did.
    let error = replies
        .is_empty()
        .then(|| AdminError::BadArgument(message(&reply)));

    Executed {
        reply,
        error,
        target: TargetChange::Keep,
        remembered: false,
    }
}

/// `text` alone when it already names the player, else after the player's uid.
fn about(uid: Uid, text: &str) -> String {
    match text.contains(&uid.to_string()) {
        true => text.to_owned(),
        false => format!("Player {uid}: {text}"),
    }
}

fn count(players: usize) -> String {
    thousands(i64::try_from(players).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use open_shen_commands::Status;
    use open_shen_commands::render::plain;

    use super::*;

    fn uids(count: u32) -> Vec<(Uid, ())> {
        (1..=count).map(|uid| (Uid(uid), ())).collect()
    }

    fn offline(uid: u32) -> (Uid, Ran) {
        (Uid(uid), Err(AdminError::PlayerOffline(Uid(uid))))
    }

    fn healed(uid: u32) -> (Uid, Ran) {
        (Uid(uid), Ok(vec!["Healed 4 avatars.".to_owned()]))
    }

    fn gave(uid: u32) -> (Uid, Ran) {
        (Uid(uid), Ok(vec![format!("Gave 1 Mora to {uid}.")]))
    }

    fn timed_out() -> Ran {
        Err(AdminError::Timeout("command".to_owned()))
    }

    #[tokio::test(start_paused = true)]
    async fn no_more_than_eight_calls_are_in_flight_at_once() {
        let (running, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));

        let ran = fan_out(uids(20), FAN_OUT_DEADLINE, |()| {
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
        let ran = fan_out(uids(3), FAN_OUT_DEADLINE, |()| {
            Box::pin(async { Ok(Vec::new()) })
        })
        .await;
        let slow_first = fan_out(
            vec![(Uid(2), 1), (Uid(1), 3)],
            FAN_OUT_DEADLINE,
            |seconds| {
                Box::pin(async move {
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                    Ok(vec![seconds.to_string()])
                })
            },
        )
        .await;

        let order: Vec<Uid> = ran.iter().map(|(uid, _)| *uid).collect();
        assert_eq!(order, [Uid(1), Uid(2), Uid(3)]);
        assert_eq!(slow_first[0], (Uid(1), Ok(vec!["3".to_owned()])));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stuck_call_times_out_alone_after_one_deadline() {
        let started = Instant::now();

        let calls = vec![(Uid(1), true), (Uid(2), false), (Uid(3), true)];
        let stuck = fan_out(calls, FAN_OUT_DEADLINE, |stuck| {
            Box::pin(async move {
                if stuck {
                    pending::<()>().await;
                }
                Ok(Vec::new())
            })
        })
        .await;

        let answered = [
            (Uid(1), timed_out()),
            (Uid(2), Ok(Vec::new())),
            (Uid(3), timed_out()),
        ];
        assert_eq!(stuck, answered);
        assert_eq!(started.elapsed(), FAN_OUT_DEADLINE);
    }

    #[tokio::test(start_paused = true)]
    async fn calls_still_waiting_for_a_slot_at_the_deadline_time_out_unlaunched() {
        let launched = AtomicUsize::new(0);

        let ran = fan_out(uids(9), FAN_OUT_DEADLINE, |()| {
            launched.fetch_add(1, Ordering::SeqCst);
            Box::pin(pending())
        })
        .await;

        assert_eq!(launched.load(Ordering::SeqCst), MAX_FAN_OUT);
        assert_eq!(ran.len(), 9);
        assert!(ran.iter().all(|(_, ran)| *ran == timed_out()));
    }

    #[test]
    fn replies_that_are_all_alike_show_once_under_the_count() {
        let folded = fold((1..=4).map(healed).collect());

        assert_eq!(
            plain(&folded.reply),
            ["The command ran for 4 players.", "Healed 4 avatars."]
        );
        assert_eq!(folded.reply.status, Status::Success);
        assert_eq!(folded.error, None);
    }

    #[test]
    fn replies_that_differ_show_one_line_per_player_after_the_failures() {
        let folded = fold(vec![
            gave(1),
            offline(2),
            (Uid(3), Ok(vec!["a".into(), "b".into()])),
        ]);

        assert_eq!(
            plain(&folded.reply),
            [
                "The command ran for 2 of 3 players.",
                "Player 2 is offline. This command needs an online player.",
                "Gave 1 Mora to 1.",
                "Player 3: a b",
            ]
        );
        assert_eq!(folded.reply.status, Status::Warning);
        assert_eq!(folded.error, None);
    }

    #[test]
    fn details_past_five_fold_into_and_n_more_and_carry_the_error() {
        let folded = fold((1..=8).map(offline).collect());

        let lines = plain(&folded.reply);
        assert_eq!(lines[0], "Error: The command failed for all 8 players.");
        assert_eq!(
            lines[5],
            "Player 5 is offline. This command needs an online player."
        );
        assert_eq!(lines[6], "...and 3 more.");
        assert_eq!(lines.len(), 7);
        let Some(AdminError::BadArgument(error)) = folded.error else {
            panic!("{:?}", folded.error);
        };
        assert!(error.starts_with("The command failed for all 8 players.\n"));
        assert!(error.ends_with("\n...and 3 more."));
    }

    #[test]
    fn counts_get_thousands_separators() {
        let folded = fold((1..=1_200).map(healed).collect());

        assert_eq!(
            plain(&folded.reply)[0],
            "The command ran for 1,200 players."
        );
    }
}
