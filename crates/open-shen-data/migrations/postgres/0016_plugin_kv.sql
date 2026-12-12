-- Server plugins' shared rows, each keyed by the plugin id its host supplies.
CREATE TABLE plugin_kv (
    plugin  TEXT    NOT NULL,
    key     TEXT    NOT NULL,   -- at most 128 bytes
    value   BYTEA   NOT NULL,   -- at most 64 KiB
    version BIGINT  NOT NULL,   -- 1 when first written, raised by each write
    PRIMARY KEY (plugin, key)
);
