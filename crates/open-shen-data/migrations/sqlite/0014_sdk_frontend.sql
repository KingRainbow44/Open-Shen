ALTER TABLE account ADD COLUMN email_verified_at INTEGER;   -- NULL: not verified
ALTER TABLE account_token ADD COLUMN detail TEXT;           -- the email a token is bound to

CREATE TABLE api_key (
    name       TEXT    PRIMARY KEY,
    key_hash   TEXT    NOT NULL UNIQUE,     -- lowercase hex SHA-256 of the key
    created_at INTEGER NOT NULL,
    created_by TEXT    NOT NULL
);

CREATE TABLE account_identity (
    provider   TEXT    NOT NULL,
    subject    TEXT    NOT NULL,
    account_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (provider, subject)
);
CREATE INDEX account_identity_account ON account_identity (account_id);
