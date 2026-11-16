CREATE TABLE offline_op_dead (
    uid            INTEGER NOT NULL,
    seq            INTEGER NOT NULL,            -- the op's seq in offline_op when it was parked
    kind           INTEGER NOT NULL,
    payload        BLOB    NOT NULL,
    reason         TEXT    NOT NULL,            -- rejection text, at most 1024 bytes
    replay_request INTEGER NOT NULL,            -- random nonzero u64, stored bit for bit as i64
    created_at     INTEGER NOT NULL,            -- when the op was first queued
    parked_at      INTEGER NOT NULL,
    PRIMARY KEY (uid, seq)
);
