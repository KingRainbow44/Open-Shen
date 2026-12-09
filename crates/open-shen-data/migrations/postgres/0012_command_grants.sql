-- Startup steps written in code: the server runs each listed one, then deletes its row.
CREATE TABLE pending_data_migration (
    name TEXT PRIMARY KEY
);

INSERT INTO pending_data_migration (name) VALUES ('command_grants');
