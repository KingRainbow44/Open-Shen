CREATE TABLE multi_blob (
    kind         BIGINT  NOT NULL,   -- multi's BlobKind
    owner        BIGINT  NOT NULL,   -- uid, or 0 for region-wide records
    key          BIGINT  NOT NULL,   -- 0 unless the kind has several records per owner
    data_version BIGINT  NOT NULL,
    blob         BYTEA   NOT NULL,
    updated_at   BIGINT  NOT NULL,
    PRIMARY KEY (kind, owner, key)
);
