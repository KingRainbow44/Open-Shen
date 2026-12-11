//! One line run for several players: the calls in flight and the reply they fold into.

use std::collections::HashMap;
use std::time::Duration;

use open_shen_commands::render::message;
use open_shen_commands::text::thousands;
use open_shen_commands::{Reply, Status, Style, Text};
use open_shen_i18n::{FluentValue, Locale};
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
const FAN_OUT_DEADLINE: Duration = Duration::from_secs(RUN_TIMEOUT.as_secs() / 2);

/// The least of `FAN_OUT_DEADLINE` that must be left to send another call.
const MIN_CALL_TIME: Duration = Duration::from_secs(2);

/// The `AdminError::Timeout` subject `track` gives a late call; a `node` timeout keeps its line.
const LATE_CALL: &str = "command";

/// Detail lines shown before the rest fold into "...and N more."
const SHOWN: usize = 5;

/// Runs `launch` on each call, `MAX_FAN_OUT` at once, until `FAN_OUT_DEADLINE`.
///
/// Lowest uid first, `None` for a call never sent.
/// Each call's own deadline is the one `launch` gives it, through `Hooks::track`.
pub(crate) async fn fan_out<T>(
    calls: Vec<(Uid, T)>,
    mut launch: impl FnMut(T) -> BoxFuture<Ran>,
) -> Vec<(Uid, Option<Ran>)> {
    let deadline = Instant::now() + FAN_OUT_DEADLINE;
    let mut waiting = calls.into_iter();
    let mut running = JoinSet::new();
    let mut uid_of = HashMap::new();
    let mut ran = Vec::new();
    loop {
        while running.len() < MAX_FAN_OUT
            && deadline.saturating_duration_since(Instant::now()) >= MIN_CALL_TIME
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
            ran.push((uid, Some(result)));
        }
    }

    ran.extend(uid_of.into_values().map(|uid| (uid, Some(timed_out()))));
    ran.extend(waiting.map(|(uid, _)| (uid, None)));
    ran.sort_by_key(|(uid, _)| *uid);

    ran
}

fn timed_out() -> Ran {
    Err(AdminError::Timeout(LATE_CALL.to_owned()))
}

/// A count line, then the replies: once when all alike, else a line per player, failures first.
///
/// An error reply is a failure and a warning gets its own line; with no failure the worst shows.
pub(crate) fn fold(ran: Vec<(Uid, Option<Ran>)>, locale: Locale) -> Executed {
    let total = ran.len();
    let mut replies = Vec::new();
    let mut warned = Vec::new();
    let mut failed = Vec::new();
    let mut worst = Status::Success;
    let mut out_of_time = 0;
    for (uid, ran) in ran {
        match ran {
            Some(Ok(reply)) if reply.status == Status::Error => {
                failed.push((uid, joined(&reply.lines)));
            }
            Some(Ok(reply)) => {
                worst = worst.max(reply.status);
                match reply.status {
                    Status::Warning => warned.push((uid, joined(&reply.lines))),
                    _ => replies.push((uid, reply.lines)),
                }
            }
            Some(Err(AdminError::Timeout(what))) if what == LATE_CALL => {
                out_of_time += 1;
                failed.push((uid, late(uid, locale)));
            }
            Some(Err(error)) => failed.push((uid, Text::from(error.to_string()))),
            None => {
                out_of_time += 1;
                failed.push((uid, unsent(uid, locale)));
            }
        }
    }

    let answered = replies.len() + warned.len();
    let total_of = [("total", count(total))];
    let mut reply = match (failed.len(), answered) {
        (0, _) => Reply::new(worst, locale.format("commands-fan-ran-all", &total_of)),
        (_, 0) if out_of_time == total => Reply::error(locale.text("commands-fan-none-in-time")),
        (_, 0) => Reply::error(locale.format("commands-fan-failed-all", &total_of)),
        (_, ran) => {
            let ran_of = [("ran", count(ran)), ("total", count(total))];
            Reply::warning(locale.format("commands-fan-ran-some", &ran_of))
        }
    };

    let mut details: Vec<Text> = failed
        .into_iter()
        .map(|(uid, error)| about(uid, error, locale))
        .collect();
    details.extend(
        warned
            .into_iter()
            .map(|(uid, warning)| warning_tinted(&about(uid, warning, locale))),
    );
    match replies.split_first() {
        Some(((_, first), rest))
            if !rest.is_empty() && rest.iter().all(|(_, lines)| reads_alike(lines, first)) =>
        {
            for line in first {
                reply = reply.line(line.clone());
            }
        }
        _ => details.extend(
            replies
                .iter()
                .filter(|(_, lines)| !lines.is_empty())
                .map(|(uid, lines)| about(*uid, joined(lines), locale)),
        ),
    }

    for detail in details.iter().take(SHOWN) {
        reply = reply.line(detail.clone());
    }
    if let Some(more) = details.len().checked_sub(SHOWN).filter(|more| *more > 0) {
        reply = reply.line(locale.format("commands-fan-more", &[("more", count(more))]));
    }

    // A call that ran is an answer: `admin.run` reports an error only when none did.
    let error = (answered == 0).then(|| AdminError::BadArgument(message(&reply)));

    Executed {
        reply,
        error,
        target: TargetChange::Keep,
        remembered: false,
    }
}

/// The call kept running where it was sent, so trying again could run it twice.
fn late(uid: Uid, locale: Locale) -> Text {
    locale
        .format("commands-fan-late", &[("uid", uid.to_string().into())])
        .into()
}

fn unsent(uid: Uid, locale: Locale) -> Text {
    locale
        .format("commands-fan-unsent", &[("uid", uid.to_string().into())])
        .into()
}

/// `text` alone when it already names the player, else after the player's uid.
fn about(uid: Uid, text: Text, locale: Locale) -> Text {
    match text.to_plain().contains(&uid.to_string()) {
        true => text,
        false => {
            let player = locale.format("commands-fan-player", &[("uid", uid.to_string().into())]);
            Text::from(format!("{player} ")).append(text)
        }
    }
}

/// Same words, whatever the styles: an older game sends its lines plain.
fn reads_alike(lines: &[Text], other: &[Text]) -> bool {
    lines.len() == other.len()
        && lines
            .iter()
            .zip(other)
            .all(|(line, other)| line.to_plain() == other.to_plain())
}

/// A detail line gets no status tint, so a warning's plain words take the warning color here.
fn warning_tinted(line: &Text) -> Text {
    let mut tinted = Text::new();
    for span in line.spans() {
        let style = match span.style {
            Style::Plain => Style::Warning,
            style => style,
        };
        tinted.push(style, &span.text);
    }

    tinted
}

/// A player's lines on one line, a space between each.
fn joined(lines: &[Text]) -> Text {
    let mut joined = Text::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            joined.push(Style::Plain, " ");
        }
        joined = joined.append(line.clone());
    }

    joined
}

/// Grouped as English groups it, so the count reads `1,200` and selects no plural.
fn count(players: usize) -> FluentValue<'static> {
    thousands(i64::try_from(players).unwrap_or(i64::MAX)).into()
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use open_shen_commands::render::plain;
    use open_shen_commands::text;

    use super::*;

    /// The game's default `reply_timeout_ms`.
    const PER_CALL: Duration = Duration::from_secs(10);

    fn uids(count: u32) -> Vec<(Uid, ())> {
        (1..=count).map(|uid| (Uid(uid), ())).collect()
    }

    fn offline(uid: u32) -> (Uid, Option<Ran>) {
        (Uid(uid), Some(Err(AdminError::PlayerOffline(Uid(uid)))))
    }

    fn healed(uid: u32) -> (Uid, Option<Ran>) {
        (
            Uid(uid),
            Some(Ok(Reply::success(text!(
                "Healed {n:value} avatars.",
                n = 4
            )))),
        )
    }

    fn gave(uid: u32) -> (Uid, Option<Ran>) {
        (
            Uid(uid),
            Some(Ok(Reply::success(format!("Gave 1 Mora to {uid}.")))),
        )
    }

    /// Never answers when `stuck`, else answers after `after`.
    fn answer(stuck: bool, after: Duration) -> BoxFuture<Ran> {
        Box::pin(async move {
            if stuck {
                pending::<()>().await;
            }
            tokio::time::sleep(after).await;
            Ok(silent())
        })
    }

    /// A reply with no lines, as a call that printed nothing answers.
    fn silent() -> Reply {
        Reply {
            status: Status::Success,
            lines: Vec::new(),
            breaks: Vec::new(),
        }
    }

    /// What the game's `Hooks::track` makes of a call that takes longer than `within`.
    fn track(within: Duration, call: BoxFuture<Ran>) -> BoxFuture<Ran> {
        Box::pin(async move {
            let ran = tokio::time::timeout(within, call).await;
            ran.unwrap_or_else(|_| timed_out())
        })
    }

    fn answered(ran: &[(Uid, Option<Ran>)]) -> usize {
        ran.iter()
            .filter(|(_, ran)| *ran == Some(Ok(silent())))
            .count()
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
                Ok(silent())
            })
        })
        .await;

        assert_eq!(most.load(Ordering::SeqCst), MAX_FAN_OUT);
        assert_eq!(ran.len(), 20);
    }

    #[tokio::test(start_paused = true)]
    async fn replies_come_back_lowest_uid_first_whatever_order_they_finish_in() {
        let ran = fan_out(uids(3), |()| Box::pin(async { Ok(silent()) })).await;
        let slow_first = fan_out(vec![(Uid(2), 1), (Uid(1), 3)], |seconds| {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                Ok(Reply::success(seconds.to_string()))
            })
        })
        .await;

        let order: Vec<Uid> = ran.iter().map(|(uid, _)| *uid).collect();
        assert_eq!(order, [Uid(1), Uid(2), Uid(3)]);
        assert_eq!(slow_first[0], (Uid(1), Some(Ok(Reply::success("3")))));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stuck_call_times_out_alone_after_its_own_deadline() {
        let started = Instant::now();

        let calls = vec![(Uid(1), true), (Uid(2), false), (Uid(3), true)];
        let stuck = fan_out(calls, |stuck| {
            track(PER_CALL, answer(stuck, Duration::ZERO))
        })
        .await;

        let answered = [
            (Uid(1), Some(timed_out())),
            (Uid(2), Some(Ok(silent()))),
            (Uid(3), Some(timed_out())),
        ];
        assert_eq!(stuck, answered);
        assert_eq!(started.elapsed(), PER_CALL);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hundred_one_second_calls_all_answer_within_the_fan_out() {
        let second = Duration::from_secs(1);

        let ran = fan_out(uids(100), |()| track(PER_CALL, answer(false, second))).await;

        assert_eq!(answered(&ran), 100);
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_timeout_past_the_fan_outs_still_reaches_more_than_eight_players() {
        let (second, within) = (
            Duration::from_secs(1),
            FAN_OUT_DEADLINE + Duration::from_secs(5),
        );

        let ran = fan_out(uids(100), |()| track(within, answer(false, second))).await;

        assert_eq!(answered(&ran), 100);
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_is_sent_while_two_seconds_of_the_fan_out_remain() {
        let started = Instant::now();
        let freed = FAN_OUT_DEADLINE - MIN_CALL_TIME;
        let last = MIN_CALL_TIME - Duration::from_secs(1);

        let mut calls: Vec<(Uid, Duration)> = (1..=8).map(|uid| (Uid(uid), freed)).collect();
        calls.push((Uid(9), last));
        let ran = fan_out(calls, |after| answer(false, after)).await;

        assert_eq!(answered(&ran), 9);
        assert_eq!(started.elapsed(), freed + last);
    }

    #[tokio::test(start_paused = true)]
    async fn no_call_is_sent_with_under_two_seconds_of_the_fan_out_left() {
        let started = Instant::now();
        let launched = AtomicUsize::new(0);
        let freed = FAN_OUT_DEADLINE - MIN_CALL_TIME + Duration::from_secs(1);

        let ran = fan_out(uids(30), |()| {
            launched.fetch_add(1, Ordering::SeqCst);
            answer(false, freed)
        })
        .await;

        assert_eq!(launched.load(Ordering::SeqCst), MAX_FAN_OUT);
        assert_eq!(answered(&ran[..MAX_FAN_OUT]), MAX_FAN_OUT);
        assert!(ran[MAX_FAN_OUT..].iter().all(|(_, ran)| ran.is_none()));
        assert_eq!(ran.len(), 30);
        assert_eq!(started.elapsed(), freed);
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_sent_late_is_cut_off_at_the_fan_outs_deadline() {
        let started = Instant::now();
        let freed = FAN_OUT_DEADLINE - PER_CALL + Duration::from_secs(1);

        let mut calls: Vec<(Uid, bool)> = (1..=8).map(|uid| (Uid(uid), false)).collect();
        calls.push((Uid(9), true));
        let ran = fan_out(calls, |stuck| track(PER_CALL, answer(stuck, freed))).await;

        assert_eq!(answered(&ran), 8);
        assert_eq!(ran[8], (Uid(9), Some(timed_out())));
        assert_eq!(started.elapsed(), FAN_OUT_DEADLINE);
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_answering_after_its_deadline_may_still_finish_there() {
        let late = PER_CALL + Duration::from_secs(2);

        let ran = fan_out(vec![(Uid(1), late), (Uid(2), Duration::ZERO)], |after| {
            track(PER_CALL, answer(false, after))
        })
        .await;

        assert_eq!(
            plain(&fold(ran, Locale::EnUs).reply),
            [
                "The command ran for 1 of 2 players.",
                "Player 1 did not answer in time. The command may still finish there; check \
                 before running it again.",
            ]
        );
    }

    #[test]
    fn when_no_call_answered_in_time_the_count_line_says_so() {
        let folded = fold(
            vec![(Uid(1), Some(timed_out())), (Uid(2), None)],
            Locale::EnUs,
        );

        let lines = plain(&folded.reply);
        assert_eq!(lines[0], "Error: No player confirmed the command in time.");
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn a_remote_timeout_keeps_its_own_line() {
        let node = (Uid(2), Some(Err(AdminError::Timeout("node".to_owned()))));

        let folded = fold(vec![(Uid(1), Some(timed_out())), node], Locale::EnUs);

        assert_eq!(
            plain(&folded.reply),
            [
                "Error: The command failed for all 2 players.",
                "Player 1 did not answer in time. The command may still finish there; check \
                 before running it again.",
                "Player 2: The node did not answer in time. Try again later.",
            ]
        );
    }

    #[test]
    fn an_unsent_call_gets_a_line_naming_its_player() {
        let folded = fold(vec![healed(1), (Uid(2), None)], Locale::EnUs);

        assert_eq!(
            plain(&folded.reply),
            [
                "The command ran for 1 of 2 players.",
                "The command ran out of time before it reached player 2. Run it again for that \
                 player.",
                "Player 1: Healed 4 avatars.",
            ]
        );
        assert_eq!(folded.reply.status, Status::Warning);
    }

    #[test]
    fn replies_that_are_all_alike_show_once_under_the_count() {
        let folded = fold((1..=4).map(healed).collect(), Locale::EnUs);

        assert_eq!(
            plain(&folded.reply),
            ["The command ran for 4 players.", "Healed 4 avatars."]
        );
        assert_eq!(folded.reply.status, Status::Success);
        assert_eq!(folded.error, None);
    }

    #[test]
    fn a_plain_reply_and_its_styled_twin_show_once_with_the_first_ones_styles() {
        let plain_heal = (Uid(2), Some(Ok(Reply::success("Healed 4 avatars."))));

        let folded = fold(vec![healed(1), plain_heal], Locale::EnUs);

        assert_eq!(
            folded.reply.lines[1..],
            [text!("Healed {n:value} avatars.", n = 4)]
        );
    }

    #[test]
    fn replies_that_differ_show_one_line_per_player_after_the_failures() {
        let folded = fold(
            vec![
                gave(1),
                offline(2),
                (Uid(3), Some(Ok(Reply::success("a").line("b")))),
            ],
            Locale::EnUs,
        );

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
    fn an_error_reply_is_a_failure_and_a_warning_is_listed_in_the_warning_color() {
        let refused = (
            Uid(2),
            Some(Ok(Reply::error("Snow needs a depth above 0."))),
        );
        let warned = (Uid(3), Some(Ok(Reply::warning("It is already raining."))));

        let folded = fold(vec![healed(1), refused, warned], Locale::EnUs);

        assert_eq!(
            plain(&folded.reply),
            [
                "The command ran for 2 of 3 players.",
                "Player 2: Snow needs a depth above 0.",
                "Player 3: It is already raining.",
                "Player 1: Healed 4 avatars.",
            ]
        );
        assert_eq!(folded.reply.status, Status::Warning);
        assert_eq!(folded.reply.lines[2].spans()[0].style, Style::Warning);
        assert_eq!(folded.error, None);
    }

    #[test]
    fn the_fold_takes_the_worst_status_of_the_replies() {
        let warned = (Uid(2), Some(Ok(Reply::warning("It is already raining."))));
        let refused = |uid| {
            (
                Uid(uid),
                Some(Ok(Reply::error("Snow needs a depth above 0."))),
            )
        };

        let some_warned = fold(vec![healed(1), warned], Locale::EnUs);
        let all_refused = fold(vec![refused(1), refused(2)], Locale::EnUs);

        assert_eq!(some_warned.reply.status, Status::Warning);
        assert_eq!(
            plain(&some_warned.reply)[0],
            "The command ran for 2 players."
        );
        assert_eq!(all_refused.reply.status, Status::Error);
        assert!(all_refused.error.is_some());
    }

    #[test]
    fn details_past_five_fold_into_and_n_more_and_carry_the_error() {
        let folded = fold((1..=8).map(offline).collect(), Locale::EnUs);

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
    fn folded_lines_keep_each_replys_styles_after_a_plain_count_and_player() {
        let folded = fold(vec![healed(1), (Uid(2), None)], Locale::EnUs);

        let lines = &folded.reply.lines;
        assert_eq!(lines[0], Text::from("The command ran for 1 of 2 players."));
        assert_eq!(
            lines[1],
            Text::from(
                "The command ran out of time before it reached player 2. Run it again for that \
                 player."
            )
        );
        assert_eq!(
            lines[2],
            Text::from("Player 1: ").append(text!("Healed {n:value} avatars.", n = 4))
        );
    }

    #[test]
    fn counts_get_thousands_separators() {
        let folded = fold((1..=1_200).map(healed).collect(), Locale::EnUs);

        assert_eq!(
            plain(&folded.reply)[0],
            "The command ran for 1,200 players."
        );
    }
}
