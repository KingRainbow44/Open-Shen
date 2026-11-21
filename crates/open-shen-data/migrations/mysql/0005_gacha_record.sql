CREATE TABLE gacha_record (
    uid         BIGINT NOT NULL,
    gacha_type  BIGINT NOT NULL,
    seq         BIGINT NOT NULL,
    schedule_id BIGINT NOT NULL,
    item_id     BIGINT NOT NULL,
    at          BIGINT NOT NULL,
    PRIMARY KEY (uid, gacha_type, seq)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE INDEX gacha_record_at ON gacha_record (uid, gacha_type, at);
