# Index of `open-shen-feature-mail/`

Mail for one world task (plan 065): the cached mailbox multi holds, the client's mail requests,
the new-mail badge, the first-login mails and the bag overflow mails.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/cache.rs`: `MailboxCache` (runtime only, refetched on every spawn, the latest fetch's
  generation), `CachedMail` (the client's `MailData` with the mail's item limit type),
  `CacheState`, `Collected`, `merge`, `remove`, `counts` for the badge, `list` per tab with
  expired mails left out, `pages`.
- `src/handlers.rs`: `GetAllMailReq`, `GetAllMailNotify`, `ReadMailNotify`, `ChangeMailStarNotify`,
  `DelMailReq` and `GetMailItemReq`, all as notifies answered with `Outbox::respond` (`SVR_ERROR`
  at once past eight waiting for the first fetch); `check_claim` (`MAIL_ITEM_NOT_GET`,
  `MAIL_EXPIRED`, then official `takeMailAttachment`'s strict `check_grant` under
  `MAIL_ATTACHMENT` over each item limit type's items summed by item id and over the whole claim
  `UNLIMITED`, the first refusal's retcode answered; a claim still in flight counts as granted).
- `src/intent.rs`: The multi intents `FetchMailbox`, `UpdateMails`, `ClaimMails` and `MailOp`.
- `src/lib.rs`: `PLUGIN` (`feature-mail`).
- `src/reply.rs`: Multi's answers back on the world task: `on_mailbox_fetched` (drops an older
  fetch's reply, sends the mails a later fetch adds and the ids it drops in `MailChangeNotify`,
  answers the waiting requests, the badge only when a count is above zero or changed),
  `on_mails_updated` (`Updated`), `on_mails_claimed` (`Claimed`: change, badge, then
  `GetMailItemRsp`, then `MailClaimed` while a plugin listens), `on_new_mail` (also the dropped ids), `on_global_mail`, `refetch` (also after
  a change that lands while a fetch is in flight); pages of 100 under one `transaction`. The
  badge's 7.2 red dot flag is set while either count is above zero.
- `src/system.rs`: `MailSettings`, `MAX_ATTACHMENTS`, the `FirstLogin` mails, `split_items` and
  `overflow_mails` (one mail per 50 attachments, the grant's own mail id, else the reason's
  template or the overflow text).
- `src/testing.rs`: Test-only `Harness`: a restored player over a one-material pack (its output
  capped under `CAPPED`), every pushed intent captured.
