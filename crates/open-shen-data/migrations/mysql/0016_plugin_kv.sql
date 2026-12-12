-- Server plugins' shared rows, each keyed by the plugin id its host supplies.
CREATE TABLE plugin_kv (
    plugin  VARCHAR(32)    NOT NULL,
    `key`   VARBINARY(128) NOT NULL,   -- binary, as utf8mb4_bin pads: 'k' would equal 'k '
    value   MEDIUMBLOB     NOT NULL,   -- at most 64 KiB, a byte more than a BLOB holds
    version BIGINT         NOT NULL,   -- clock-seeded when first written, raised by each write
    PRIMARY KEY (plugin, `key`)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
