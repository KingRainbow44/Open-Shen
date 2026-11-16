CREATE TABLE account_name (
    name       TEXT    PRIMARY KEY,             -- a username, or an email that differs from it
    account_id BIGINT  NOT NULL
);
CREATE INDEX account_name_account ON account_name (account_id);

INSERT INTO account_name (name, account_id) SELECT username, id FROM account;
INSERT INTO account_name (name, account_id)
    SELECT email, id FROM account WHERE email IS NOT NULL AND email <> username;

CREATE FUNCTION account_name_claim() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' THEN
        DELETE FROM account_name WHERE account_id = OLD.id;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        INSERT INTO account_name (name, account_id) VALUES (NEW.username, NEW.id);
        IF NEW.email IS NOT NULL AND NEW.email <> NEW.username THEN
            INSERT INTO account_name (name, account_id) VALUES (NEW.email, NEW.id);
        END IF;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER account_name_claim AFTER INSERT OR DELETE OR UPDATE OF username, email ON account
    FOR EACH ROW EXECUTE FUNCTION account_name_claim();
