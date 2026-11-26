# Index of `open-shen-common/`

The `open_shen.common` internal protobuf package: shapes several crates' schemas share, with
conversions to `open-shen-types`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`; hands the directory to dependents through `links`
  metadata (`DEP_OPEN_SHEN_COMMON_PROTO_DIR`).
- `proto/common.proto`: `VecBin`, `CountBin`, `ItemCount`, `PingReq` and `PingRsp` for the
  broker's `server.ping`, multi's `MailBody` (with `MailAttachment`, `MailTemplate`, `MailText`,
  `MailImportance`), `MailBin` (with `MailAttachmentState`, `MailSource`), `CalendarEntryBin`
  (with `EntryConditionBin`), `BlueprintBin`, `PlayerBrief` (with `ShowAvatar`, `BriefStat`,
  `mp_available` added as field 16, `PlayerHomeBrief` as `home`, field 18), `ShowAvatarBlobs`
  (multi's show avatar details, a message so an older publish or row reads as absent), `FriendBin`, `FriendAskBin` and `ChatMessageBin`;
  fields are only ever added.
- `src/lib.rs`: The muip mail text limits, `CHAT_TEXT_MAX_CHARS` and `check_chat_text` (official
  `checkStrUtf8Len` on a private chat line, which the game and multi both run),
  `SHOW_AVATAR_DETAILS` and `shows_avatar_details` (the brief stat 066 and multi both read); `From` between
  `VecBin` and `Vec3`, and between the proto and types `ItemCount`; lock, conversion, chat and
  golden-byte tests.
- `src/proto.rs`: Includes the generated `open_shen.common.rs`.
