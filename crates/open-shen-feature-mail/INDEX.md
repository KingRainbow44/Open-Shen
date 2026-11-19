# Index of `open-shen-feature-mail/`

Mail for one world task (plan 065): the cached mailbox multi holds, the client's mail requests,
the new-mail badge, the first-login mails and the bag overflow mails.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/cache.rs`: `MailboxCache` (runtime only, refetched on every spawn), `CacheState`,
  `Collected`, `merge`, `remove`, `counts` for the badge, `list` per tab with expired mails left
  out, `pages`.
- `src/handlers.rs`: `GetAllMailReq`, `GetAllMailNotify`, `ReadMailNotify`, `ChangeMailStarNotify`,
  `DelMailReq` and `GetMailItemReq`, all as notifies answered with `Outbox::respond`; `check_claim`
  (`MAIL_ITEM_NOT_GET`, `MAIL_EXPIRED`, a strict `check_grant` under `MAIL_ATTACHMENT` refused as
  `ITEM_EXCEED_LIMIT`).
  - [ ] **In-game:** open a mail with items and press claim; the items fly into the bag, the mail
    shows as claimed, and the badge count drops.
  - [ ] **In-game:** delete all read mails with the batch delete button; mails with unclaimed items
    and starred mails stay.
  - [ ] **In-game:** star a mail, relog, open the mailbox; the star is still there.
- `src/intent.rs`: The multi intents `FetchMailbox`, `UpdateMails`, `ClaimMails` and `MailOp`.
- `src/lib.rs`: `PLUGIN` (`feature-mail`).
- `src/reply.rs`: Multi's answers back on the world task: `on_mailbox_fetched` (answers the
  waiting requests, the badge only when a count is above zero), `on_mails_updated` (`Updated`),
  `on_mails_claimed` (`Claimed`: change, badge, then `GetMailItemRsp`), `on_new_mail`,
  `on_global_mail`, `refetch`; pages of 100 under one `transaction`.
- `src/system.rs`: `MailSettings`, `MAX_ATTACHMENTS`, the `FirstLogin` mails, `split_items` and
  `overflow_mails` (one mail per 50 attachments, the reason's template or the overflow text).
  - [ ] **In-game:** with one first-login mail configured, create a new account; after the first
    login the mail icon shows a badge and the mail with its items is in the inbox.
  - [ ] **In-game:** fill the weapon bag, then grant one more weapon with an admin command; a bag
    overflow mail arrives carrying the weapon.
  - [ ] **In-game:** stop multi, fill the weapon bag and grant one more weapon, start multi again;
    within a minute the overflow mail arrives once, carrying the weapon.
- `src/testing.rs`: Test-only `Harness`: a restored player over a one-material pack, every pushed
  intent captured.
