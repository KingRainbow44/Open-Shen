CREATE TABLE account (
    id            BIGINT       AUTO_INCREMENT PRIMARY KEY,
    username      VARCHAR(255) NOT NULL UNIQUE,     -- stored lowercased
    email         VARCHAR(255) UNIQUE,              -- stored lowercased, nullable
    password_hash TEXT         NOT NULL,            -- Argon2 PHC string, written by sdk
    permissions   TEXT         NOT NULL DEFAULT (''), -- PermissionSet::to_db_string
    banned_until  BIGINT,                           -- NULL: not banned; i64::MAX: permanent
    ban_reason    TEXT,
    deleted_at    BIGINT,                           -- NULL: not deleted
    purge_after   BIGINT,                           -- set with deleted_at
    created_at    BIGINT       NOT NULL,
    updated_at    BIGINT       NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE TABLE account_token (
    token_key  VARCHAR(255) PRIMARY KEY,            -- the token or its hash, sdk's choice
    account_id BIGINT       NOT NULL,
    kind       BIGINT       NOT NULL,               -- TokenKind
    created_at BIGINT       NOT NULL,
    expires_at BIGINT       NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE INDEX account_token_account ON account_token (account_id, kind);

CREATE TABLE player_uid (
    uid          BIGINT PRIMARY KEY,
    account_id   BIGINT NOT NULL UNIQUE,
    banned_until BIGINT,                            -- region ban, same encoding as account
    ban_reason   TEXT,
    deleted_at   BIGINT,
    purge_after  BIGINT,
    created_at   BIGINT NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE TABLE player (
    uid          BIGINT       PRIMARY KEY,
    data_version BIGINT       NOT NULL,
    nickname     VARCHAR(255) NOT NULL,
    level        BIGINT       NOT NULL,
    `blob`       LONGBLOB     NOT NULL,
    updated_at   BIGINT       NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE INDEX player_nickname ON player (nickname);
CREATE TABLE block (
    uid          BIGINT   NOT NULL,
    block_id     BIGINT   NOT NULL,
    data_version BIGINT   NOT NULL,
    `blob`       LONGBLOB NOT NULL,
    updated_at   BIGINT   NOT NULL,
    PRIMARY KEY (uid, block_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE TABLE home (
    uid          BIGINT   PRIMARY KEY,
    data_version BIGINT   NOT NULL,
    `blob`       LONGBLOB NOT NULL,
    updated_at   BIGINT   NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE TABLE offline_op (
    uid        BIGINT   NOT NULL,
    seq        BIGINT   NOT NULL,
    kind       BIGINT   NOT NULL,
    payload    LONGBLOB NOT NULL,
    created_at BIGINT   NOT NULL,
    PRIMARY KEY (uid, seq)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
