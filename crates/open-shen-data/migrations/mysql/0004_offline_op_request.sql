ALTER TABLE offline_op ADD COLUMN request_id BIGINT;  -- NULL: none; else u64 bits
CREATE UNIQUE INDEX offline_op_request ON offline_op (uid, request_id);
