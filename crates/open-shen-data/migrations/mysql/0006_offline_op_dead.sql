CREATE TABLE offline_op_dead (
    uid            BIGINT   NOT NULL,
    seq            BIGINT   NOT NULL,           -- the op's seq in offline_op when it was parked
    kind           BIGINT   NOT NULL,
    payload        LONGBLOB NOT NULL,
    reason         TEXT     NOT NULL,           -- rejection text, at most 1024 bytes
    replay_request BIGINT   NOT NULL,           -- random nonzero u64, stored bit for bit as i64
    created_at     BIGINT   NOT NULL,           -- when the op was first queued
    parked_at      BIGINT   NOT NULL,
    PRIMARY KEY (uid, seq)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
