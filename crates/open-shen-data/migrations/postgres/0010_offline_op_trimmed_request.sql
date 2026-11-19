CREATE TABLE offline_op_trimmed_request (
    uid        BIGINT NOT NULL,
    request_id BIGINT NOT NULL,               -- the trimmed op's nonzero request id, u64 bits
    seq        BIGINT NOT NULL,               -- the seq it was queued at
    PRIMARY KEY (uid, request_id)
);
