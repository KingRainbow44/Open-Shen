CREATE TABLE setting (
    key        TEXT    PRIMARY KEY,
    value      TEXT    NOT NULL,           -- JSON, at most 16 KiB
    updated_at INTEGER NOT NULL,
    updated_by TEXT    NOT NULL
);

CREATE TABLE admin_audit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    at         INTEGER NOT NULL,
    caller     TEXT    NOT NULL,
    op         TEXT    NOT NULL,
    region     TEXT    NOT NULL,
    target_uid INTEGER,                    -- NULL: no target
    outcome    TEXT    NOT NULL
);
CREATE INDEX admin_audit_at ON admin_audit (at);
