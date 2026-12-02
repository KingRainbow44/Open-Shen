-- Little-endian u32 ids; NULL on a row no save has written it to yet.
ALTER TABLE player ADD COLUMN finished_res_collections BYTEA;
