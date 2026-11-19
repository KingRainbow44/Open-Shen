CREATE TABLE multi_blob (
    kind         INTEGER NOT NULL,   -- multi's BlobKind
    owner        INTEGER NOT NULL,   -- uid, or 0 for region-wide records
    key          INTEGER NOT NULL,   -- 0 unless the kind has several records per owner
    data_version INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (kind, owner, key)
);
