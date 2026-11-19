CREATE TABLE offline_op_trimmed_request (
    uid        INTEGER NOT NULL,
    request_id INTEGER NOT NULL,              -- the trimmed op's nonzero request id, u64 bits
    seq        INTEGER NOT NULL,              -- the seq it was queued at
    PRIMARY KEY (uid, request_id)
);
