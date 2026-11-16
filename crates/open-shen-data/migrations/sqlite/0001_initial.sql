CREATE TABLE account (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    username      TEXT    NOT NULL UNIQUE,      -- stored lowercased
    email         TEXT    UNIQUE,               -- stored lowercased, nullable
    password_hash TEXT    NOT NULL,             -- Argon2 PHC string, written by sdk
    permissions   TEXT    NOT NULL DEFAULT '',  -- PermissionSet::to_db_string, negations included
    banned_until  INTEGER,                      -- NULL: not banned; i64::MAX: permanent
    ban_reason    TEXT,
    deleted_at    INTEGER,                      -- NULL: not deleted
    purge_after   INTEGER,                      -- set with deleted_at
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE TABLE account_token (
    token_key  TEXT    PRIMARY KEY,             -- the token or its hash, sdk's choice
    account_id INTEGER NOT NULL,
    kind       INTEGER NOT NULL,                -- TokenKind
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX account_token_account ON account_token (account_id, kind);

CREATE TABLE player_uid (
    uid          INTEGER PRIMARY KEY,
    account_id   INTEGER NOT NULL UNIQUE,
    banned_until INTEGER,                       -- region ban, same encoding as account
    ban_reason   TEXT,
    deleted_at   INTEGER,
    purge_after  INTEGER,
    created_at   INTEGER NOT NULL
);
CREATE TABLE player (
    uid          INTEGER PRIMARY KEY,
    data_version INTEGER NOT NULL,
    nickname     TEXT    NOT NULL,
    level        INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL
);
CREATE INDEX player_nickname ON player (nickname);
CREATE TABLE block (
    uid          INTEGER NOT NULL,
    block_id     INTEGER NOT NULL,
    data_version INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (uid, block_id)
);
CREATE TABLE home (
    uid          INTEGER PRIMARY KEY,
    data_version INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL
);
CREATE TABLE offline_op (
    uid        INTEGER NOT NULL,
    seq        INTEGER NOT NULL,
    kind       INTEGER NOT NULL,
    payload    BLOB    NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (uid, seq)
);
