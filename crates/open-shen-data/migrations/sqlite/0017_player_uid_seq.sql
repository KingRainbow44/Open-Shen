-- One row: the last player uid handed out, starting at the highest stored one.
CREATE TABLE player_uid_seq (
    id       INTEGER PRIMARY KEY,
    last_uid INTEGER NOT NULL
);
INSERT INTO player_uid_seq (id, last_uid) SELECT 1, COALESCE(MAX(uid), 0) FROM player_uid;
