ALTER TABLE account ADD COLUMN email_verified_at BIGINT;    -- NULL: not verified
ALTER TABLE account_token ADD COLUMN detail VARCHAR(255);   -- the email a token is bound to

CREATE TABLE api_key (
    name       VARCHAR(64)  PRIMARY KEY,
    key_hash   VARCHAR(64)  NOT NULL UNIQUE,    -- lowercase hex SHA-256 of the key
    created_at BIGINT       NOT NULL,
    created_by VARCHAR(255) NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;

CREATE TABLE account_identity (
    provider   VARCHAR(64)  NOT NULL,
    subject    VARCHAR(255) NOT NULL,
    account_id BIGINT       NOT NULL,
    created_at BIGINT       NOT NULL,
    PRIMARY KEY (provider, subject)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE INDEX account_identity_account ON account_identity (account_id);
