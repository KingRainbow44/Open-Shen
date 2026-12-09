-- The line as typed and as the target ran it; NULL on rows written before them.
ALTER TABLE admin_audit ADD COLUMN line TEXT;
ALTER TABLE admin_audit ADD COLUMN canonical_line TEXT;
