ALTER TABLE account ADD COLUMN password_changed_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE account ADD COLUMN country TEXT NOT NULL DEFAULT '';   -- ISO 3166 alpha-2, '' unknown
