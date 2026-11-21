CREATE TABLE setting (
    `key`      VARCHAR(255) PRIMARY KEY,
    value      TEXT         NOT NULL,           -- JSON, at most 16 KiB
    updated_at BIGINT       NOT NULL,
    updated_by TEXT         NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;

CREATE TABLE admin_audit (
    id         BIGINT AUTO_INCREMENT PRIMARY KEY,
    at         BIGINT NOT NULL,
    caller     TEXT   NOT NULL,
    op         TEXT   NOT NULL,
    region     TEXT   NOT NULL,
    target_uid BIGINT,                          -- NULL: no target
    outcome    TEXT   NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE INDEX admin_audit_at ON admin_audit (at);
