CREATE TABLE account_name (
    name       TEXT    PRIMARY KEY,             -- a username, or an email that differs from it
    account_id INTEGER NOT NULL
);
CREATE INDEX account_name_account ON account_name (account_id);

INSERT INTO account_name (name, account_id) SELECT username, id FROM account;
INSERT INTO account_name (name, account_id)
    SELECT email, id FROM account WHERE email IS NOT NULL AND email <> username;

CREATE TRIGGER account_name_insert AFTER INSERT ON account BEGIN
    INSERT INTO account_name (name, account_id) VALUES (NEW.username, NEW.id);
    INSERT INTO account_name (name, account_id)
        SELECT NEW.email, NEW.id WHERE NEW.email IS NOT NULL AND NEW.email <> NEW.username;
END;

CREATE TRIGGER account_name_update AFTER UPDATE OF username, email ON account BEGIN
    DELETE FROM account_name WHERE account_id = OLD.id;
    INSERT INTO account_name (name, account_id) VALUES (NEW.username, NEW.id);
    INSERT INTO account_name (name, account_id)
        SELECT NEW.email, NEW.id WHERE NEW.email IS NOT NULL AND NEW.email <> NEW.username;
END;

CREATE TRIGGER account_name_delete AFTER DELETE ON account BEGIN
    DELETE FROM account_name WHERE account_id = OLD.id;
END;
