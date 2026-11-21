CREATE TABLE account_name (
    name       VARCHAR(255) PRIMARY KEY,        -- a username, or an email that differs from it
    account_id BIGINT       NOT NULL
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_bin;
CREATE INDEX account_name_account ON account_name (account_id);

INSERT INTO account_name (name, account_id) SELECT username, id FROM account;
INSERT INTO account_name (name, account_id)
    SELECT email, id FROM account WHERE email IS NOT NULL AND email <> username;

CREATE TRIGGER account_name_insert AFTER INSERT ON account FOR EACH ROW BEGIN
    INSERT INTO account_name (name, account_id) VALUES (NEW.username, NEW.id);
    IF NEW.email IS NOT NULL AND NEW.email <> NEW.username THEN
        INSERT INTO account_name (name, account_id) VALUES (NEW.email, NEW.id);
    END IF;
END;

CREATE TRIGGER account_name_update AFTER UPDATE ON account FOR EACH ROW BEGIN
    IF NOT (NEW.username <=> OLD.username AND NEW.email <=> OLD.email) THEN
        DELETE FROM account_name WHERE account_id = OLD.id;
        INSERT INTO account_name (name, account_id) VALUES (NEW.username, NEW.id);
        IF NEW.email IS NOT NULL AND NEW.email <> NEW.username THEN
            INSERT INTO account_name (name, account_id) VALUES (NEW.email, NEW.id);
        END IF;
    END IF;
END;

CREATE TRIGGER account_name_delete AFTER DELETE ON account FOR EACH ROW BEGIN
    DELETE FROM account_name WHERE account_id = OLD.id;
END;
