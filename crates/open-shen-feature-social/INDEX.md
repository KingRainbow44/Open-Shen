# Index of `open-shen-feature-social/`

Social for one world task (plan 066): in M2 only the server contact that 034's chat commands talk
through, its friend list row, private chat to it and its pulled history.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/chat.rs`: `PrivateChatReq` (to the contact: echo, `PrivateChatRsp`, then `ContactMessage`;
  an icon is `PRIVATE_CHAT_CONTENT_NOT_SUPPORTED`, a blank line
  `RPIVATE_CHAT_INVALID_CONTENT_TYPE`, one past 500 characters after the trim
  `PRIVATE_CHAT_CONTENT_TOO_LONG`, any other uid `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`),
  `PullPrivateChatReq` (the contact's last `pull_num` lines, at most 100; any other uid
  `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`), `PullRecentChatReq` (its last line) and
  `ReadPrivateChatReq` (`SUCC` for the contact, else `PRIVATE_CHAT_READ_NOT_FRIEND`).
  - [ ] **In-game:** open the server contact's chat twice; the gate trace shows one
    `ReadPrivateChatReq` and `ReadPrivateChatRsp` pair per open and no resends.
  - [ ] **In-game:** send the server contact a line of only spaces; no command runs and no reply
    arrives.
  - [ ] **In-game:** with `command.*` granted, send the server contact `help`; the line shows as
    sent, and the reply lists the commands as chat messages from the contact.
  - [ ] **In-game:** with `command.give` granted, send the server contact `give 104003 10`; the
    reply says `gave 10 x 104003` and ten of item 104003 reach the bag without a relog.
  - [ ] **In-game:** send the server contact a sticker; the client shows the send failed and no
    command runs.
- `src/contact.rs`: `SERVER_CONTACT_UID` (99), `ContactProfile`, `ContactChat` (the last 100
  lines, runtime only), the `ContactMessage` intent, `reply` and the shared `record`.
- `src/friends.rs`: `GetPlayerFriendListReq`, answered with the contact's `FriendBrief` only.
  - [ ] **In-game:** open the friend list; the server contact is first, online, with the
    `[game.console]` nickname, head icon and name card.
- `src/lib.rs`: `PLUGIN` (`feature-social`).
