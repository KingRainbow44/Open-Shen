//! Offline op runner: which queued ops apply, and where a run has to stop.

use open_shen_data::{OfflineOpRow, OfflineOpSeq};

/// Byte cap on the reason a parked op carries to dbgate.
const MAX_PARK_REASON: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpOutcome {
    Applied,
    Rejected { reason: String },
}

/// Why a run stopped: every pending op applied, or an op to park before the cursor passes it.
#[derive(Debug, PartialEq, Eq)]
pub enum RunStop<'a> {
    Done,
    Park {
        op: &'a OfflineOpRow,
        reason: String,
    },
}

/// Ops past the cursor in rising seq order; a seq at or below one already yielded is skipped.
pub fn pending(
    mut cursor: OfflineOpSeq,
    rows: &[OfflineOpRow],
) -> impl Iterator<Item = &OfflineOpRow> {
    rows.iter().filter(move |row| {
        let next = row.seq > cursor;
        if next {
            cursor = row.seq;
        }
        next
    })
}

/// Applies ops past the cursor as it moves, until one is rejected; the cursor never passes it.
pub fn run<'a>(
    mut cursor: OfflineOpSeq,
    rows: &'a [OfflineOpRow],
    mut apply: impl FnMut(&OfflineOpRow) -> OpOutcome,
) -> (OfflineOpSeq, RunStop<'a>) {
    for op in pending(cursor, rows) {
        match apply(op) {
            OpOutcome::Applied => cursor = op.seq,
            OpOutcome::Rejected { mut reason } => {
                reason.truncate(reason.floor_char_boundary(MAX_PARK_REASON));
                return (cursor, RunStop::Park { op, reason });
            }
        }
    }
    (cursor, RunStop::Done)
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;

    fn op(seq: u64) -> OfflineOpRow {
        OfflineOpRow {
            seq: OfflineOpSeq(seq),
            kind: 1,
            payload: Vec::new(),
            created_at: UnixMillis(0),
        }
    }

    fn rejected(reason: &str) -> OpOutcome {
        OpOutcome::Rejected {
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn offline_ops_at_or_below_the_cursor_are_skipped() {
        let rows = [op(3), op(4), op(5), op(5), op(4), op(6)];
        let seqs: Vec<u64> = pending(OfflineOpSeq(4), &rows).map(|op| op.seq.0).collect();
        assert_eq!(seqs, [5, 6]);
    }

    #[test]
    fn offline_ops_apply_in_sequence_order_and_advance_the_cursor() {
        let rows = [op(1), op(2), op(5)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            OpOutcome::Applied
        });
        assert_eq!(applied, [1, 2, 5]);
        assert_eq!((cursor, stop), (OfflineOpSeq(5), RunStop::Done));
    }

    #[test]
    fn a_rejected_offline_op_is_parked_before_the_cursor_passes_it() {
        let rows = [op(1), op(2)];
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| match op.seq.0 {
            2 => rejected("bag full"),
            _ => OpOutcome::Applied,
        });
        assert_eq!(cursor, OfflineOpSeq(1));
        let reason = "bag full".to_owned();
        assert_eq!(
            stop,
            RunStop::Park {
                op: &rows[1],
                reason
            }
        );
    }

    #[test]
    fn ops_after_a_rejected_op_wait_for_its_park() {
        let rows = [op(1), op(2), op(3)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            match op.seq.0 {
                2 => rejected("unknown item"),
                _ => OpOutcome::Applied,
            }
        });
        assert_eq!(applied, [1, 2]);
        let RunStop::Park { op: parked, .. } = stop else {
            panic!("op 2 should stop the run, got {stop:?}");
        };
        assert_eq!(cursor, OfflineOpSeq(1));

        let (cursor, stop) = run(parked.seq, &rows, |op| {
            applied.push(op.seq.0);
            OpOutcome::Applied
        });
        assert_eq!(applied, [1, 2, 3]);
        assert_eq!((cursor, stop), (OfflineOpSeq(3), RunStop::Done));
    }

    #[test]
    fn a_seq_the_run_already_passed_is_skipped() {
        let rows = [op(5), op(5), op(3), op(6)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            OpOutcome::Applied
        });
        assert_eq!(applied, [5, 6]);
        assert_eq!((cursor, stop), (OfflineOpSeq(6), RunStop::Done));
    }

    fn parked_reason(reason: &str) -> String {
        let rows = [op(1)];
        match run(OfflineOpSeq(0), &rows, |_| rejected(reason)) {
            (_, RunStop::Park { reason, .. }) => reason,
            (_, RunStop::Done) => panic!("a rejected op should stop the run"),
        }
    }

    #[test]
    fn a_long_rejection_reason_is_cut_at_1024_bytes_on_a_char_boundary() {
        let reason = format!("{}{}", "a".repeat(1023), "é".repeat(10));
        let cut = parked_reason(&reason);
        assert_eq!(cut.len(), 1023);
        assert!(reason.starts_with(&cut));

        let ascii = "b".repeat(2000);
        assert_eq!(parked_reason(&ascii).len(), 1024);
        assert_eq!(parked_reason("short"), "short");
    }
}
