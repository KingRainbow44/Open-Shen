-- Startup steps written in code: the server runs each listed one, then deletes its row.
CREATE TABLE pending_data_migration (
    name VARCHAR(64) PRIMARY KEY
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;

INSERT INTO pending_data_migration (name) VALUES ('command_grants');
