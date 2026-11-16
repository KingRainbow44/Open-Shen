CREATE TABLE gacha_record (
    uid         INTEGER NOT NULL,
    gacha_type  INTEGER NOT NULL,
    seq         INTEGER NOT NULL,
    schedule_id INTEGER NOT NULL,
    item_id     INTEGER NOT NULL,
    at          INTEGER NOT NULL,
    PRIMARY KEY (uid, gacha_type, seq)
);
CREATE INDEX gacha_record_at ON gacha_record (uid, gacha_type, at);
