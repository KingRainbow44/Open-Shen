CREATE TABLE offline_op_trimmed (
    uid INTEGER PRIMARY KEY,
    seq INTEGER NOT NULL              -- highest seq a trim removed for this uid
);
