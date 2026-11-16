ALTER TABLE offline_op ADD COLUMN request_id INTEGER NOT NULL DEFAULT 0;  -- 0: none; else u64 bits
CREATE UNIQUE INDEX offline_op_request ON offline_op (uid, request_id) WHERE request_id <> 0;
