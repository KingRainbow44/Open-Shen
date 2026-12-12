-- Hands out player uids; starts at the highest stored one so the next lands above it.
CREATE SEQUENCE player_uid_seq AS BIGINT;
SELECT setval('player_uid_seq', MAX(uid)) FROM player_uid HAVING MAX(uid) IS NOT NULL;
