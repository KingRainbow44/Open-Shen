# Index of `open-shen-feature-mail/`

Mail for one world task (plan 065): the cached mailbox multi holds, the client's mail requests,
the new-mail badge, the first-login mails and the bag overflow mails.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/cache.rs`: `MailboxCache` (runtime only, refetched on every spawn, the latest fetch's
  generation), `CacheState`, `Collected`, `merge`, `remove`, `counts` for the badge, `list` per
  tab with expired mails left out, `pages`.
- `src/handlers.rs`: `GetAllMailReq`, `GetAllMailNotify`, `ReadMailNotify`, `ChangeMailStarNotify`,
  `DelMailReq` and `GetMailItemReq`, all as notifies answered with `Outbox::respond` (`SVR_ERROR`
  at once past eight waiting for the first fetch); `check_claim` (`MAIL_ITEM_NOT_GET`,
  `MAIL_EXPIRED`, a strict `check_grant` under `MAIL_ATTACHMENT` refused as `ITEM_EXCEED_LIMIT`).
  - [x] **In-game:** open a mail with items and press claim; the items fly into the bag, the mail
    shows as claimed, and the badge count drops.
  - [ ] **In-game:** delete all read mails with the batch delete button; mails with unclaimed items
    and starred mails stay.
  - [ ] **In-game:** star a mail, relog, open the mailbox; the star is still there.
  - [x] **In-game:** with two 7.2 clients on two game servers, A sends B a mail with an item
    from Server chat (`mail Hello FromA 202:100 @<B>`); B opens the mailbox without a relog and
    the mail is listed (`GetAllMailNotify` answered by `GetAllMailResultNotify` page 1 of 1),
    not stuck on "Receiving Mail".
- `src/intent.rs`: The multi intents `FetchMailbox`, `UpdateMails`, `ClaimMails` and `MailOp`.
- `src/lib.rs`: `PLUGIN` (`feature-mail`).
- `src/reply.rs`: Multi's answers back on the world task: `on_mailbox_fetched` (drops an older
  fetch's reply, answers the waiting requests, the badge only when a count is above zero),
  `on_mails_updated` (`Updated`), `on_mails_claimed` (`Claimed`: change, badge, then
  `GetMailItemRsp`), `on_new_mail`, `on_global_mail`, `refetch` (also after a change that lands
  while a fetch is in flight); pages of 100 under one `transaction`. The badge's 7.2 red dot
  flag is set while either count is above zero.
  - [x] **In-game:** with the mailbox closed, have a mail sent to the player; the mailbox icon
    shows its red dot, and it clears once every mail is read and claimed.
- `src/system.rs`: `MailSettings`, `MAX_ATTACHMENTS`, the `FirstLogin` mails, `split_items` and
  `overflow_mails` (one mail per 50 attachments, the reason's template or the overflow text).
  - [ ] **In-game:** with one first-login mail configured, create a new account; after the first
    login the mail icon shows a badge and the mail with its items is in the inbox.
- `src/testing.rs`: Test-only `Harness`: a restored player over a one-material pack, every pushed
  intent captured.
