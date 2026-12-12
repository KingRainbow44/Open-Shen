-- One row: the last player uid handed out, starting at the highest stored one.
CREATE TABLE player_uid_seq (
    id       TINYINT NOT NULL PRIMARY KEY,
    last_uid BIGINT  NOT NULL
) ENGINE = InnoDB;
INSERT INTO player_uid_seq (id, last_uid) SELECT 1, COALESCE(MAX(uid), 0) FROM player_uid;
