CREATE TABLE offline_op_trimmed_request (
    uid        BIGINT NOT NULL,
    request_id BIGINT NOT NULL,               -- the trimmed op's request id, u64 bits
    seq        BIGINT NOT NULL,               -- the seq it was queued at
    PRIMARY KEY (uid, request_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
