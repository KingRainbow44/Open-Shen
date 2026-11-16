CREATE TABLE offline_op_trimmed (
    uid BIGINT  PRIMARY KEY,
    seq BIGINT  NOT NULL              -- highest seq a trim removed for this uid
);
