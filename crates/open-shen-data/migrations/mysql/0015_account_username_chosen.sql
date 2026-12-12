ALTER TABLE account ADD COLUMN username_chosen BIGINT NOT NULL DEFAULT 1;

-- Social sign-ins named their accounts `<provider>-<10 letters or digits>`.
UPDATE account SET username_chosen = 0
    WHERE EXISTS (
        SELECT 1 FROM account_identity AS identity
        WHERE identity.account_id = account.id
            AND account.username LIKE CONCAT(identity.provider, '-__________')
    );
