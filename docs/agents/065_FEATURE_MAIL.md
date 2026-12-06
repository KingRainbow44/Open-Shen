# Human - Mail

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"World / player / features"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

---

# Agent - Mail

## Scope

Builds `crates/open-shen-feature-mail` (plugin `feature-mail`): the per-player cache of the
mailbox multi holds, the client's mail requests (list, read, star, delete, claim attachments), the
new-mail badge, the mail sent when a grant overflows the bag (055), and the system mails sent on a
player's first login. Every change goes to multi as an intent the game executes; nothing here is
saved. System mails that carry items travel through the player's offline operation queue as a
`SendMail` op that multi applies, so they survive a multi outage.

Left to other plans: the mailbox itself, caps, expiry, global mail and the claim's exactly-once
grant (`036_MULTI_SERVICES`); applying the claim's offline op (`015_SAVE_FORMAT`,
`031_GAME_LOGIN_SAVE`); the broker calls and push subscriptions (036's game glue in
`src/open-shen-game/src/multi/`); admin and command mail (`034_GAME_COMMANDS`, `035_ADMIN`);
`GetAuthkeyReq`, which shares `cmd_mail.proto` but serves web pages (`063_FEATURE_GACHA`
handles it).

## Depends on

- 020_ECS_CORE: `Plugin`, `Registrar` (`on_notify`, `on_event`, `on_player`), `HandlerCtx`,
  `Outbox::respond`, `Recipient`, `Intent`, `request`, `WallClock`, `PlayerPhase::{Spawned,
  FirstLogin}`.
- 036_MULTI_SERVICES: subjects `R.multi.mail.{list, send, update, claim}`, pushes
  `R.game.{id}.push.mail` (`NewMailNotify`) and `R.game.mail.global`, `MailUpdate`, the claim
  reply `{ claimed, seq, op }`; the cache name `feature_mail::MailboxCache` is 036's.
- 031_GAME_LOGIN_SAVE (assumed by 036): `offline::apply_through`, which grants a claim's items
  before this crate is told the claim succeeded; the offline op run that applies queued ops.
- 015_SAVE_FORMAT: `OfflineOp` field 4 `SendMail send_mail = 4` (`OfflineOpKind::SendMail`, 4,
  whose body this plan defines), the op flow, the runner `run` with the assumed
  `OpOutcome::Handoff` (036), the park step and the dead-letter list; 029_DBGATE:
  `R.dbgate.offline_op.append` with a `request_id`.
- 003_TYPES: `Uid`, `ItemId`, `ItemCount { item, count }`, `UnixMillis`, `Retcode`.
- Base messages: `MailData`, `MailItem`, `EquipParam`, `MailCollectState` (Starlight-Protocol
  `define.proto` and `cmd_mail.proto`).
- 054_PLAYER_BASIC: `player_core::intent::{SendMail, SendOverflowMail, OutgoingMail,
  MailContent, MailAttachment, MailImportance}`, defined in 054's `intent.rs` so any crate can
  send mail (055, 062, 063, 064, 067 do); this crate imports them. 055's `grant_or_mail` pushes
  `SendOverflowMail { uid, items: Vec<ItemCount>, reason: ActionReason }` with the whole reward
  batch when any part of it does not fit (nothing of it reaches the bag).
- 055_PLAYER_ITEM: `item::check_grant(&World, Entity, &[ItemCount], ActionReason) -> Result<(),
  Retcode>`, strict and all or nothing.

Crate dependencies: `open-shen-player-core`, `open-shen-ecs`, `open-shen-proto`, `bevy_ecs`,
`thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-feature-mail/
  src/lib.rs        PLUGIN
  src/cache.rs      MailboxCache, CacheState, merge, counts, pages (pure parts)
  src/intent.rs     FetchMailbox, UpdateMails, ClaimMails, MailOp
  src/reply.rs      on_mailbox_fetched, on_mails_updated, on_mails_claimed, on_new_mail,
                    on_global_mail
  src/handlers.rs   GetAllMailReq, GetAllMailNotify, ReadMailNotify, ChangeMailStarNotify,
                    DelMailReq, GetMailItemReq
  src/system.rs     MailSettings, first-login mails, overflow mails, split_items
```

### The outgoing mail shape (defined in 054's `player_core::intent`)

`SendMail`, `OutgoingMail`, `MailContent` (`Template` with a `MailExcelConfigData` id and
arguments, or `Text` with title, content and sender), `MailAttachment` and `MailImportance` are
054's, imported here; their fields are listed there. Items are at most 50 (036's
`MailError::TooManyItems`); `expire_days` None means the template's `expireDays` or multi's
default.

The game's executor maps it to 036's `SendMailReq { to_uid, mail: MailBody }` (`to` becomes
`to_uid`, the rest of `OutgoingMail` becomes the `MailBody`). When the recipient is a player of
the same world it then pushes `FetchMailbox` for them, so a mail sent during login shows even if
multi's push raced the session.

Two paths, chosen by the executor from the mail itself:

- **No items: best effort.** Straight to `R.multi.mail.send`; a failure is logged at `warn!`
  with the uid and title and dropped. A recipient in this world in its first session
  (`LoginInfo.is_new`, since a submitted save may not land) or never saved (`SaveVersions` player
  version 0) gets every mail on the durable path instead, under a request id hashed from its
  order and body, so the first-login mails a repeated first login sends again are `DUPLICATE`
  (agent).
- **Items: durable.** The executor appends `OfflineOp { send_mail: SendMail { mail } }` to the
  recipient's queue straight through dbgate (`R.dbgate.offline_op.append`, a random request id
  reused on retry, through about a minute and a half of timeouts, missing responders or
  `Unavailable` and `Internal` answers, cut to one last try once the game starts shutting down),
  not through multi, so a multi outage cannot lose it.
  The op is applied by multi, through the recipient's game: when that game runs the queue (031, at login, on
  `OfflineOpNotify`, or at once when the recipient is in this world), 015's runner stops before
  a `SendMail` row (`OpOutcome::Handoff`; the kind has no synchronous `OfflineOpHandler`), and the
  game glue sends `SendMailReq { to_uid, mail, from_offline_op_seq: seq }` to the recipient's
  multi partition. On the reply the cursor moves to `seq` and the run continues, as after a
  confirmed park (036 spells out the steps). Multi inserts the mail once per seq (036's
  `Mailbox.applied_op_seq`), so a resend after a lost reply is harmless.
  - Multi unreachable or timing out: the cursor stays before the op and the run ends; it retries
    on the next push, the next login or 015's 60 s world timer. Later ops wait behind it, which
    keeps their order.
  - Definite refusal (`MAIL_FULL` with nothing removable, an item or text cap): the op is parked
    in 015's dead-letter list with the retcode as its reason, for an operator to replay.
    `PLAYER_NOT_EXIST` holds instead: the queue's owner is logged in here, only not saved yet.

```proto
// offline_op.proto, field 4 of OfflineOp (015 allocates the kind): SendMail send_mail = 4
message SendMail { MailBody mail = 1; }   // 036's MailBody, items included
```

`SendMail` is persisted, so 010's lock file covers it with the rest of `offline_op.proto`. Its
name follows 015's oneof (`GrantItems`, `SendMail`); admin's `SendMailOp` in `admin.proto` is a
different message.

### The cache

```rust
#[derive(Component, Debug, Default)]
pub struct MailboxCache {
    state: CacheState,
    mails: BTreeMap<u32, CachedMail>,       // by mail id; client shape, built by the game glue
    waiting: Vec<Waiting>,                  // requests that arrived before the first fetch
    claiming: BTreeSet<u32>,                // mail ids with a claim in flight
    next_transaction: u32,
    fetch_gen: u32,                         // the latest fetch; an older one's reply is dropped
}
/// The item limit type multi stored on the mail (`MailBody.item_limit_type`), `NONE` for most.
#[derive(Clone, Debug, Default)]
pub struct CachedMail { pub data: MailData, pub item_limit: ItemLimitType }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheState { #[default] Empty, Loading, Ready, Failed }
#[derive(Clone, Copy, Debug)]
pub(crate) enum Waiting { AllMailReq(HandlerCtx, Collected), AllMailNotify(Collected) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collected { Inbox, Collection }

impl MailboxCache {
    /// Inserts or replaces by mail id, so a push and a refetch of one mail never duplicate.
    pub fn merge(&mut self, mails: impl IntoIterator<Item = CachedMail>);
    pub fn item_limit(&self, id: u32) -> ItemLimitType;     // NONE for a mail the cache lacks
    pub fn remove(&mut self, ids: &[u32]);
    /// (unclaimed attachments, unread) over unexpired inbox mails, for ClientNewMailNotify.
    pub fn counts(&self, now: UnixMillis) -> (u32, u32);
    pub fn list(&self, collected: Collected, now: UnixMillis) -> Vec<&MailData>;
}
pub(crate) fn pages<T>(items: &[T], size: usize) -> impl Iterator<Item = &[T]>;
```

`Collected::Collection` lists mails whose `collect_state` is `MAIL_COLLECTED`; `Inbox` the rest.
Expired mails are filtered by `expire_time` at read time, since multi drops them only on its next
write (agent).

Lifecycle: `PlayerPhase::Spawned` sets `Loading` and pushes `FetchMailbox { uid }`. The reply
replaces the cache (`Ready`) or sets `Failed`; either way every `waiting` entry is answered, with
`SVR_ERROR` on failure. A request that finds `Failed` or `Empty` pushes `FetchMailbox` again and
waits; past eight waiting it is answered `SVR_ERROR` at once (agent). Each fetch carries a new
`generation` and only the latest one's reply is taken; a push, update or claim that lands while a
fetch is in flight fetches again, since the one in flight may predate it. On `Ready` the crate
sends `ClientNewMailNotify { not_got_attachment_num, not_read_num }`.

### Intents and replies

```rust
#[derive(Clone, Debug)] pub struct FetchMailbox { pub uid: Uid, pub generation: u32 }
#[derive(Clone, Debug)] pub struct UpdateMails { pub uid: Uid, pub op: MailOp, pub ids: Vec<u32>,
                                                 pub ctx: Option<HandlerCtx> }
#[derive(Clone, Debug)] pub struct ClaimMails { pub uid: Uid, pub ids: Vec<u32>,
                                                pub ctx: HandlerCtx }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailOp { MarkRead, Star, Unstar, Delete }   // 036 MailUpdate

pub fn on_mailbox_fetched(world: &mut World, player: Entity, generation: u32,
    result: Result<Vec<CachedMail>, Retcode>);
pub fn on_mails_updated(world: &mut World, player: Entity, op: MailOp, ctx: Option<HandlerCtx>,
    result: Result<Updated, Retcode>);              // the changed mails as multi now holds them
pub fn on_mails_claimed(world: &mut World, player: Entity, ctx: HandlerCtx,
    result: Result<Claimed, Retcode>);
pub fn on_new_mail(world: &mut World, player: Entity, mails: Vec<CachedMail>,
    dropped: Vec<u32>);                         // NewMailNotify, dropped_ids: revoked copies
pub fn on_global_mail(world: &mut World);    // GlobalMailNotify: refetch; changes go out
pub struct Updated { pub ids: Vec<u32>, pub mails: Vec<CachedMail> }
pub struct Claimed { pub mails: Vec<CachedMail>, pub items: Vec<MailAttachment> }
```

The game glue (036) turns multi's `Mail` into a `CachedMail` (`cached_mail`: the body's
`item_limit_type` beside the `MailData`) and the `MailData` itself (`mail_text_content`, `item_list`,
times in seconds, `importance` 1 when starred, `is_read`, `is_attachment_got`,
`collect_state`; `mail_text_content` is always set, empty for a template mail, as official
`MailData::toClient` does and the 7.2 client needs) and broker failures into `Retcode::SVR_ERROR`; after a lost update or claim
reply it refetches the mailbox, and after a lost claim lists the offline ops too, since multi may
have applied it. A reply for a player who left the world is dropped by the glue.

Official `ItemParam::toMailItem` and `takeMailAttachment` show an equip at the level it holds:
the stored one in the mail, the created item's in `GetMailItemRsp`. Multi's `GrantItems` carries
counts only, so every mailed weapon or artifact is created at `EquipInit`'s new levels. The glue
therefore shows a weapon or an artifact attachment at those levels, in `MailItem` and in the
claimed items alike, and any other item at its stored levels:

```rust
/// `GrantItems` drops an attachment's levels, so equipment shows the ones it is created with.
fn shown_levels(pack: &ResourcePack, item: ItemId, stored: (u32, u32)) -> (u32, u32);
/// (level, promote level); an artifact has no promote level. In player-core's `EquipInit`.
pub const fn levels(self) -> (u32, u32);
```

Unit tests: a weapon attachment stored at level 0 shows 1 (promote 0) in `mail_data` and in the
claimed items; a material keeps its stored levels. The fixture pack has no rollable artifact, so
the artifact case rides on the in-game check. In-game: mail a weapon
by console; the attachment and the Obtained screen show `Lv. 1`.

### Handlers

All `on_notify` (the response may wait for multi; 036's rule), answering with `Outbox::respond`.

- `GetAllMailReq { is_collected }`: `GetAllMailRsp { mail_list, is_collected, is_truncated:
  false }` from the cache, or queued until `Ready`.
- `GetAllMailNotify { is_collected }` (the paged form the 7.x client uses): one
  `GetAllMailResultNotify` per page of 100 mails (agent, verify against
  `sendGetAllMailResultNotifyToClient`), `page_index` from 1, `total_page_count`, `transaction`
  the decimal `next_transaction`, the same value on every page of one answer. An empty mailbox is
  one page with no mails.
- `ReadMailNotify { mail_id_list }` and `ChangeMailStarNotify { mail_id_list, is_star }`: ids not
  in the cache are dropped; push `UpdateMails` with no ctx; the reply sends `MailChangeNotify
  { mail_list }` with the changed mails and a new `ClientNewMailNotify` when the counts moved.
- `DelMailReq { mail_id_list }`: push `UpdateMails { Delete, ctx }`; the reply removes the ids
  multi deleted (a mail being claimed, and with `strict_delete` unclaimed and starred mails,
  stay), sends `MailChangeNotify
  { del_mail_id_list }`, then `DelMailRsp { mail_id_list }` with those ids.
- `GetMailItemReq { mail_id_list }`: `check_claim` (below), then mark the ids `claiming` and push
  `ClaimMails`. `on_mails_claimed` clears `claiming`, merges the mails, sends `MailChangeNotify`,
  `ClientNewMailNotify`, then `GetMailItemRsp { mail_id_list, item_list }` with the claimed items
  as `EquipParam`. A failure answers its retcode with empty lists.

```rust
/// Ids that may be claimed now, or the first refusal of official `takeMailAttachment`'s checks.
pub(crate) fn check_claim(cache: &MailboxCache, ids: &[u32], now: UnixMillis,
    fits: impl FnMut(&[ItemCount], ItemLimitType) -> Result<(), Retcode>)
    -> Result<Vec<u32>, Retcode>;
```

`check_claim` keeps ids that are in the cache, have attachments not yet got, are unexpired and
not already `claiming`; none left is `MAIL_ITEM_NOT_GET` (all expired: `MAIL_EXPIRED`). Then, as
official `takeMailAttachment`, the kept mails' items are summed by item id per item limit type
(official's `map<ItemLimitType, map<item_id, count>>`) and checked strictly (`fits` wraps
`check_grant` with `ActionReason::limited(MAIL_ATTACHMENT, limit)`): first each type's sums, in
ascending type order, under that type (a sum past twice its cap answers
`ITEM_EXCEED_OUTPUT_LIMIT`), then the whole claim's sums under `UNLIMITED` (the bag alone). The
first refusal's retcode is the answer, passed through as official sets `checkAddItemBatch`'s ret
(a full stack `ITEM_EXCEED_LIMIT`, a currency its own exceed code, an unknown item `FAIL`), and
nothing is claimed, rather than letting the claim overflow into another mail; the player frees
space and claims again. A claim never goes through `grant_or_mail`.

Official checks and grants in one step; here the grant lands after multi answers, so two rules
(agent) keep that gap from losing items:

- The mails of a claim still in flight (`claiming`) count as granted: their items join their
  type's sums when the new claim checks that type, and the whole claim's sums always. A second
  claim of one capped type sent before the first's answer is refused as official would refuse it
  after the first grant.
- Multi splits a claim into one `GrantItems` op per item limit type, each carrying its type
  (036). The game's `GrantItems` executor checks the bag alone, then counts the op's items under
  its type and grants them whole (`count_output`, 055): a line past its cap since the claim's
  check (another grant under the type, an op applied at a later login, a claim multi settles
  again) is counted, never cut, so `GetMailItemRsp`'s `item_list`, the claimed mails' attachments,
  is what was added, as official answers with the added items. A bag refusal at apply time parks
  the op, as before.

A claim multi settles only in part (one type's append confirmed, another's refused or left
unsettled) is answered as a failure, as official answers a claim one of whose checks fails: the
game answers `SVR_ERROR` with empty lists, then refetches the mailbox and lists the offline ops,
so the confirmed part's grant still applies and its mails show claimed. Official's rebate mails
(limit type 64) and its `OUTPUT_CONTROL_OTHER` count for limit type 41 are not built; no mail
here carries either type.

### System mails

```rust
#[derive(Resource, Clone, Debug, Default)]
pub struct MailSettings {
    pub first_login: Vec<OutgoingMail>,
    pub overflow: MailContent,
    /// A `MailExcelConfigData` template per grant reason; a reason not listed uses `overflow`.
    pub overflow_by_reason: BTreeMap<ActionReason, MailContent>,
    pub overflow_expire_days: u32,
}
/// Chunks of at most 50 attachments, in input order, equal item ids merged up to `u32::MAX`.
pub(crate) fn split_items(items: &[ItemCount], max: usize) -> Vec<Vec<MailAttachment>>;
/// The game's `SendOverflowMail` executor sends each of these like a `SendMail`.
pub fn overflow_mails(settings: &MailSettings, overflow: &SendOverflowMail) -> Vec<OutgoingMail>;
```

The game inserts `MailSettings` from its config (`[game.mail]`, the `mail` section of 030's `GameConfig`): the
first-login list and the overflow mail text. The stock config has no first-login mails, so a new
player gets no welcome mail until an operator adds entries:

```toml
[game.mail]
overflow_expire_days = 30
# [game.mail.overflow_by_reason]             # none by default
# <ActionReason name> = <MailExcelConfigData id>

# [[game.mail.first_login]]                 # none by default
# text = { title = "Welcome", content = "...", sender = "Paimon" }
# items = [{ item = 201, count = 1600 }]
```

- `PlayerPhase::FirstLogin`: push one `SendMail` per `first_login` entry, in order; the player
  was never saved, so every one takes the durable path under a repeatable request id (above).
  A text longer than multi's caps (title 300, content 3000, sender 60 bytes) fails the config
  check.
- 055's `SendOverflowMail { uid, items, reason, item_limit, mail_config_id }` is an intent, so
  the game executes it. `items` is the whole reward batch `grant_or_mail` refused to split, not a
  remainder, so the mails carry every item of it: `overflow_mails` makes one mail per
  `split_items(items, 50)` chunk. A nonzero `mail_config_id` (official `grantRewardsOrSendMail`'s
  caller's mail, through 055's `grant_or_send_mail`) is the template, with its row's expiry and
  star (the game's executor runs `template_expiry_and_star` on it); else the reason's template (`overflow_by_reason`, else `overflow`) and `overflow_expire_days`.
  Each goes on the durable path. Without this plugin the executor falls back to one plain text
  mail per chunk (agent), also durable.
- The birthday mail is player-core's (054's `basic/birthday.rs`, official
  `PlayerSocialComp::tryGrantBirthdayBenefit`): on the local calendar day of the player's birthday
  (Feb 29 on Feb 28 in a common year), at login, at the daily refresh and when the birthday is
  set, a `SendKeyedMail` keyed on the uid and year (a mail replayed before the year is saved
  lands once) of the client `BirthdayMailExcelConfigData` row in effect (the latest
  `effectiveDate` at or before now, in the region zone) with its reward's items, the month and day
  as arguments, `GRANT_BIRTHDAY_BENEFIT` and `ITEM_LIMIT_BIRTHDAY_BENEFIT` (67); the calendar year
  is saved (`BasicCompBin.birthday_benefit_year`), so one a year. When the day is not the
  birthday but the next local calendar day is, the same three points set a runtime wall timer for
  the next local midnight (official `birthday_timer_`, `isTimeBirthday(now + 1 day)`), replacing
  any earlier one. Its firing mails the birthday if the day is the birthday (official
  `onBirthdayTimer`, `tryGrantBirthdayBenefit` alone), so a player online across midnight gets the
  mail at midnight; `LoginOnBirthday` and the fetter refresh wait for the next login, reset or
  birthday set, as official. Not built: official's pre-release register
  time branch, which no account here reaches.
- The other official `addMailById` callers: the rename mails (056) and the overflow mails above
  are built; the Welkin reminder has no mail in official 3.4 data (its remind mail id and day are
  blank), and the gift card, PSN compensation, package, concert and rebate mails follow payments
  and promotions this server does not have.

## Persistence

None in the player save. The mailbox is multi's (036, `BlobKind::Mailbox`); 015 keeps mail out of
the player save. An item-carrying system mail waits in the recipient's `offline_op` rows (015)
until multi has inserted it. `MailboxCache` is refetched on every `PlayerPhase::Spawned`,
including after a co-op transfer.

## Events and intents

Pushed (mechanism 2, executed by the game through `ServerCalls`): `FetchMailbox`, `UpdateMails`,
`ClaimMails` (this crate) and `SendMail` (player-core), the last appended as an offline op when
it carries items. Each reply re-enters through the
functions above on the world task. Consumed: `PlayerPhase::{Spawned, FirstLogin}`. Provided to
the game: `overflow_mails` for 055's `SendOverflowMail`. Published: none.

Executor contract for 036's glue:

| Intent | Broker call | Then |
|---|---|---|
| `FetchMailbox` | `R.multi.mail.list` | `on_mailbox_fetched` |
| `UpdateMails` | `R.multi.mail.update` | `on_mails_updated` |
| `ClaimMails` | `R.multi.mail.claim` | `offline::apply_through(seq, op)`, then `on_mails_claimed` |
| `SendMail`, no items | `R.multi.mail.send` | `FetchMailbox` when the recipient is in this world |
| `SendMail`, items | `R.dbgate.offline_op.append` (`send_mail`) | the recipient's game applies it through `R.multi.mail.send`, then `FetchMailbox` |
| `SendOverflowMail` (055) | as `SendMail` with items, per `overflow_mails` entry | as above |
| offline op `SendMail` (015 run, `Handoff`) | `R.multi.mail.send` with `from_offline_op_seq`, to `of_uid(to_uid)` | cursor moves on a reply and the run resumes; parked on a refusal |
| push `NewMailNotify` | none | `on_new_mail`: merges the mails, removes `dropped_ids`, one `MailChangeNotify` with both, then the badge |
| push `GlobalMailNotify` | none | `on_global_mail` on each world, then `on_mailbox_fetched` sends the added mails and the dropped ids in `MailChangeNotify` |

## Packets

Handled: `GetAllMailReq`, `GetAllMailNotify`, `ReadMailNotify`, `ChangeMailStarNotify`,
`DelMailReq`, `GetMailItemReq`. Sent: `GetAllMailRsp`, `GetAllMailResultNotify`,
`MailChangeNotify`, `ClientNewMailNotify`, `DelMailRsp`, `GetMailItemRsp`.

Orderings, per receiver: a claim sends the item notifies (from the offline op grant), then
`MailChangeNotify`, then `ClientNewMailNotify`, then `GetMailItemRsp` (036 fixes the first
step). A delete sends `MailChangeNotify` before `DelMailRsp`. The badge notify at login comes
after the login response, when the first fetch returns.

## Data

None read here. `ConstValueExcelConfigData` mail caps are read by multi (036). Template mails
carry their config id, and the client renders the text. The game's `SendMail` executor reads the
template's `MailExcelConfigData` row (official `addExcelMail`): a mail sent without
`expire_days` takes the row's `expireDays`, a row with `isStar` (7.2 `OAOJAGPMNPM`, the same
seven ids) stars the mail, and one sent without items takes the row's `rewardId` items; a reward
with no row drops the mail. The executor checks no output limit. Official runs
`checkAndRecordBeforeReward` only in `addExcelMailAndTryAttachRewardWhenAvailable`, whose callers
are the activity cond and battle pass notify mails; those senders run 055's
`check_and_record_mail_reward` themselves before they mark the mail sent (062, 064), so a refused
reward leaves it unsent and is retried, as official. Official `addExcelMail`, which every other
template sender reaches, attaches no row reward; here they carry it, unchecked.

## Tests

Unit tests:

- `cache.rs`: `merge_replaces_a_mail_with_the_same_id`,
  `counts_ignore_expired_and_collected_mails`, `list_splits_inbox_from_collection`,
  `pages_of_an_empty_list_are_one_empty_page`.
- `handlers.rs` (in-process world, intents captured, no client):
  `a_mail_request_before_the_first_fetch_is_answered_when_the_fetch_returns`,
  `a_failed_fetch_answers_waiting_requests_with_svr_error`,
  `claiming_an_expired_mail_fails_with_mail_expired`,
  `claiming_a_mail_already_in_flight_is_refused`,
  `a_claim_that_does_not_fit_the_bag_claims_nothing`,
  `a_claim_checks_each_limit_type_then_the_whole_claim_unlimited`,
  `the_first_refused_check_answers_its_retcode`,
  `an_attachment_past_its_output_cap_is_refused_and_an_uncapped_one_claimed`,
  `two_capped_mails_claimed_together_are_checked_as_their_sum`,
  `a_claim_counts_the_items_of_a_claim_still_in_flight`,
  `a_delete_answers_only_the_ids_multi_deleted`,
  `a_claim_reply_sends_change_then_badge_then_response`,
  `a_revoked_global_mail_leaves_an_open_mailbox_as_a_delete_then_the_cleared_badge`,
  `an_expired_mail_a_refetch_drops_leaves_as_a_delete_with_no_badge`,
  `a_pushed_drop_leaves_an_open_mailbox_as_a_delete_then_the_badge`.
- `system.rs`: `split_items_merges_equal_ids_and_keeps_chunks_at_fifty`,
  `first_login_pushes_one_send_per_configured_mail`,
  `an_overflow_of_120_items_becomes_three_mails`, `the_stock_config_has_no_first_login_mails`,
  `an_overflow_mail_carries_the_whole_batch`, `an_overflow_reason_with_a_template_uses_it`.
- Game glue (`src/open-shen-game/src/multi/`, in-process broker, fake dbgate and multi, time
  paused): `a_mail_with_items_is_appended_to_the_queue_not_sent`,
  `a_mail_without_items_is_sent_straight_to_multi`,
  `a_send_mail_op_waits_for_multi_before_the_cursor_moves`,
  `multi_down_leaves_the_op_queued_and_the_retry_inserts_it_once`,
  `a_full_mailbox_parks_the_op_with_its_retcode`,
  `an_overflow_mail_keeps_the_item_limit_type_and_reason_of_its_grant`,
  `a_cached_mail_keeps_the_item_limit_type_multi_stored`,
  `a_claim_over_two_limit_types_applies_both_grants_before_the_reply`,
  `a_grant_applied_after_its_cap_filled_arrives_whole_and_is_counted`.

In-game checks live in `docs/CATALOGUE.md` (10.5) under the feature each proves:

- First-login mails: FEA-75.
- Claiming attachments: FEA-72.
- Batch delete: FEA-71.
- Stars across a relog: FEA-70.
- Bag overflow mails, with multi up and with multi stopped: FEA-76.

## References

- hk4e-sources: `gameserver/src/player/mail/player_mail_comp.cpp` (`onGetAllMailReq`,
  `onGetAllMailNotify`, `sendGetAllMailResultNotifyToClient`, `onReadMailNotify`,
  `onChangeMailStarNotify`, `onDelMailReq`, `onGetMailItemReq`, `checkTakeAttachment`,
  `takeMailAttachment`, `sendClientNewMailNotify`, `onRedisMailChangeNotify`, `addExcelMail`),
  `multiserver/src/handler/mail_handler.cpp`, `MailBin` in `hk4e_proto/src/server_only/
  bin_common.server.pb.cc`, `PlayerMailCompBin` in `bin.server.pb.cc`.
- Grasscutter: `src/main/java/emu/grasscutter/game/mail/MailHandler.java`, `Mail.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerGetMailItemReq.java`,
  `HandlerGetAllMailNotify.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/mail/SystemMailHelper.java` (system mails),
  `src/main/java/emu/grasscutter/game/mail/MailHandler.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_mail.proto`, `define.proto` (`MailData`,
  `MailCollectState`).

## Tasks

- [x] Report to the lead: the executor table for 036's glue; for 015 and 031, `OpOutcome::Handoff`
  for `SendMail` rows, which the game hands to multi, waiting for the reply before the cursor
  passes them.
- [x] `cache.rs`: tests with `todo!()` bodies, then implementation.
- [x] `intent.rs`, `reply.rs`; handler tests on an in-process world, then `handlers.rs`.
- [x] `system.rs`: tests, then first-login and overflow mails.
- [x] `SendMail` in `offline_op.proto` with its golden test; the durable path in the glue and
  the `SendMail` handoff in the run, tests first.
- [x] Create `crates/open-shen-feature-mail/INDEX.md` with the in-game items; full gate.
- [x] 7.2 mailbox open (M6 exit run): `GetAllMailNotify` on 8992 (`is_collected` at 1) and
  `GetAllMailResultNotify`'s `total_page_count` at 4 and `page_index` at 14, in the protocol's v72
  overrides. The handlers already answered the paged form.
- [x] 7.2 client recovery: `ClientNewMailNotify` (1412) holds a uint32 at 14, a bool at 7 and a
  uint32 at 13, and nothing says which count is which, so v72 sends it empty and the mail icon
  never shows a badge. Needs a static read of the 7.2 client's consumer, or a runtime check with
  two different counts.
- [x] 7.2 client recovery: `GetMailItemReq`, `DelMailReq` and `ReadMailNotify` have no 7.2 cmd
  id. The 7.2 dump holds three commands with one repeated uint32 under `mail_id_list`'s
  obfuscated name, 24171 (at 7), 29775 (at 15) and 6678 (at 6); the gate's undecodable-packet
  line on a claim, a delete and a read names which is which.
- [x] Set `ClientNewMailNotify`'s 7.2 red dot flag in `reply.rs`'s badge while either count is
  nonzero (open question 1), test first.
- [x] Show mailed equipment at the levels the grant creates it with (`shown_levels` in the game
  glue), tests first. Built: `src/open-shen-game/src/multi/mailbox.rs`.

## Open questions

1. Answered (human, 11-23-2026): yes. The 7.2 client's mailbox red dot follows only
   `ClientNewMailNotify`'s bool at 7 (base `AABECKMMEAC`, no official 3.4 field); the notify sets
   it whenever either count is nonzero, the rule the client applies itself after a fetch.

## Progress

- [11-19-2026] (16:34:05) Built `crates/open-shen-feature-mail` (cache, intents, replies,
  handlers, first-login and overflow mails, 23 tests), `SendMail send_mail = 4` with its lock lines
  and golden test, retcodes `MAIL_ITEM_NOT_GET` (616), `ITEM_EXCEED_LIMIT` (617) and
  `MAIL_EXPIRED` (628), and the game's sending glue in `src/open-shen-game/src/multi/`: the
  `SendMail` and `SendOverflowMail` executors, the durable append to dbgate and the offline op
  relay (`OpOutcome::Handoff`, `OfflineOpKind::is_handoff`, `RunStop::Relay`), with `[game.mail]`
  read into `MailSettings`. Glue tests were seen failing on `todo!()` first; the two run tests in
  `save/offline.rs` were written with the code.
  - Picks the plan left open: multi's update answer is `reply::Updated { ids, mails }`;
    `on_mails_claimed` takes the asked ids so `claiming` clears whatever multi answers; an empty
    claim answers `MAIL_ITEM_NOT_GET`; the badge after a fetch is sent only when a count is
    nonzero, as official `sendClientNewMailNotify`; the default overflow text is "Bag full" from
    "System"; transactions are a decimal counter, pages hold 100 mails.
  - Addressing: no `ServerCalls` yet, so each send asks node's `server.list` for the partition
    (`multi::partition_of`). The append to dbgate tries three times a second apart, then logs the
    lost items at `error`.
  - `[game.mail]`: `overflow_expire_days`, `overflow` (text), `overflow_by_reason` (reason name to
    template id), `[[game.mail.first_login]]` with `text` or `template`, `items` and
    `expire_days`; unknown reason names and more than 50 item lines fail the config check.
  - Not built (036's glue task): `ServerCalls`, the `FetchMailbox`, `UpdateMails` and `ClaimMails`
    executors, the `MailBin` to `MailData` conversion and the `push.mail` and `mail.global`
    subscriptions. Until then a mailbox stays loading and the client gets no mailbox answers. A
    recipient on another game gets an appended `SendMail` op at its next login, not at once.
  - In-game checks recorded unticked in the crate's `INDEX.md`; none run.
- [11-19-2026] (17:07:27) Review fixes: the `FetchMailbox`, `UpdateMails` and `ClaimMails`
  executors (`src/open-shen-game/src/multi/mailbox.rs`, `MailBin` to `MailData`, the claim's
  grant through `apply_through` first) so the mailbox answers; fetch generations; at most eight
  waiting requests; first-login mails durable under repeatable request ids; a relayed
  `PLAYER_NOT_EXIST` holds and multi skips its player lookup for an op's send; the append retries
  about a minute and a half; `split_items` keeps counts above `u32::MAX`; `[game.mail]` text caps
  checked. The push subscriptions and `ServerCalls` stay 036's.
- [11-19-2026] (17:19:21) Second review fixes: a new player's whole first session takes the
  durable path (`LoginInfo.is_new`), not just until its first save is submitted; the append's
  retries stop at one last try once the game shuts down (`LoginService::stopping`); a claim or
  update whose reply is lost refetches the mailbox, and a lost claim lists the offline ops. New
  tests were seen failing first. One in-game check added on `src/multi/` for a claim's grant,
  unrun.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#mail-by-reason`.
- [11-20-2026] (01:03:16) Answer batch (human, 2026-11-19): multi's plain `mail.send` asks dbgate's new
  `player.exists` (the `player_uid` row, official `isUidExist`) instead of `player.find`, so a
  best-effort mail to a player in its first session, not yet saved, now lands as official rather
  than answering `PLAYER_NOT_EXIST`. The durable path for a first session stays: its request ids
  still make a repeated first login's mails `DUPLICATE`. Admin and global mails carry at most 20
  items (official muip); the game's mails keep 50. A delivered global mail expires at its window's
  end (built before, official `expire_time`).
- [11-23-2026] (05:42:19) M6 exit run fix (`fix/game-m6-m7-exit-findings`): the 7.2 client opens
  the mailbox with cmd 8992, an empty body, then 0801; the 7.2 dump's 8992 holds one bool at 1
  under the obfuscated name of `GetAllMailResultNotify.is_collected`, and AstaPS names it
  `GetAllMailNotify`. Mapped in the protocol's v72 overrides with the result's page fields (the
  7.2 dump's offsets match the 7.0 layout Starlight V70 names), golden tests added. No change here:
  official 3.4 `sendGetAllMailResultNotifyToClient` pages from 1, as `reply.rs` does. The badge:
  `MailChangeNotify` and `ClientNewMailNotify` reached B, but v72 maps no field of the latter, so
  the client read zero counts; which uint32 is which is not recovered (task box above). The claim
  still waits on `GetMailItemReq`'s 7.2 cmd id (task box above). Not run in-game.
- [11-23-2026] (06:27:23) Client recovery on `fix/proto-v72-client-recovered-ids-2`, static analysis of the 7.2 client,
  no code change. `GetMailItemReq` 29775, `DelMailReq` 24171 and `ReadMailNotify` 6678 now map in
  v72 (009), so the 7.2 client's claim, delete and read reach the handlers; its Claim All sends
  `ReadMailNotify` for the unread mails it claims before `GetMailItemReq`. The 7.2
  `ClientNewMailNotify` handler keeps only the bool at 7 (base `AABECKMMEAC`) as the mailbox red
  dot and reads neither count; after a fetch the client sets the dot itself when any mail is unread
  or holds unclaimed attachments. The server never sets the bool (open question 1).
- [11-23-2026] (06:34:49) `reply.rs`'s badge sets `ClientNewMailNotify`'s 7.2 red dot flag (base
  `AABECKMMEAC`, bool at 7) while either count is nonzero (open question 1), test first; the
  silent zero-count fetch rule is unchanged. In-game check added to the crate index, not run.
- [11-23-2026] (18:55:41) In-game fix agent: a console-mailed weapon showed `Lv. 0` in the
  attachment and the Obtained screen while the bag got level 1, since `GrantItems` drops levels.
  The glue now shows mailed weapons and artifacts at `EquipInit`'s new levels (design under
  Intents and replies), tests first.
- [11-25-2026] (12:15:42) Template mail rewards (`fix/feature-mail-template-rewards`): the game's
  `SendMail` executor now does official `addExcelMailAndTryAttachRewardWhenAvailable` for every
  caller: a template mail sent without items takes its `MailExcelConfigData` row's `rewardId`
  items (`reward::items`, equal ids merged), a template with no reward or no row stays as sent,
  and a reward id without a `RewardExcelConfigData` row drops the mail with a warning, as
  official returns -1. Official's `checkAndRecordBeforeReward` (item output limits) is not built;
  official checks no item cap here and 7.2 rewards hold at most 15 lines, under multi's 50.
  Overflow mails always carry items, so they never take a reward. So "Template mails carry only
  their config id" under Data no longer holds for item-less templates. Tests seen failing on a
  `todo!()` stub first; in-game check FEA-350.
- [11-25-2026] (15:05:41) In-game fail B-28 (`fix/game-template-mail-content`): the 7.2 mailbox
  hung on "Receiving Mail" once it listed a template mail, whose `MailData` had no
  `mail_text_content`. The game glue now always sets it, empty for a template, as official
  `MailData::toClient`. The `SendMail` executor also does official `addExcelMail`: a template
  mail sent without `expire_days` takes the row's `expireDays` (3 days for 84, not multi's 30),
  and a row with `isStar` stars it. A sender's own `expire_days` (first-login config, overflow)
  still wins, an Open Shen addition. Tests seen failing first; in-game checks FEA-350 and FEA-75
  stay unticked for a rerun.
- [11-26-2026] (21:09:08) In-game fail B12-1 (`fix/feature-mail-full-stack-claim-notice`): a claim
  at a full stack answered 617 and kept the attachment, but the 7.2 client showed no message.
  Official 3.4 `takeMailAttachment` refuses the whole claim (no partial claim) with the retcode of
  `checkAddItemBatch`, which sends `CheckAddItemExceedLimitNotify` (reason `MAIL_ATTACHMENT`,
  default message type) before the response; ours already did. The tested build's v72 schema
  dropped the notify's item list (B12-2), which current main maps at 9 and 5. No code change; the
  refusal test now pins the notify before the response. FEA-72's check stays unticked for a rerun.
- [11-28-2026] (09:32:35) Coverage sweep of the 7 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`). No GAP, so no code changed.
  - DONE, mailed equipment levels: built on 11-23 in `src/open-shen-game/src/multi/mailbox.rs`,
    test `mailed_equipment_shows_the_levels_the_grant_creates_it_with` (FEA-73, whose check is
    ticked).
  - STALE, the 6 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-70, FEA-71, FEA-72, FEA-75 and FEA-76, where their state lives (the first
    four are ticked there, FEA-76's two open; none was run in this task). The list now names the
    catalogue features.
- [11-28-2026] (20:26:34) Item limit types on mail claims (`feat/feature-mail-item-limit-types`,
  ACC-101's follow-up), as official 3.4 `takeMailAttachment`: `MailBody.item_limit_type` (6)
  carries an overflow mail's limit type from `SendOverflowMail` through multi's stored mail to the
  cache (`CachedMail`); `check_claim` checks each type's items under it, then the whole claim
  under `UNLIMITED`, and answers the first refusal's retcode (`ITEM_EXCEED_OUTPUT_LIMIT` past a
  cap); multi takes one claim, and one `GrantItems` op carrying its `item_limit_type` (3), per
  type; the game's executor checks the bag alone and cuts a line past its cap from the grant.
  Said seen failing on `todo!()` stubs first, but the branch's commits hold no stub, so the
  history shows only the finished tests. FEA-72's three ticked checks are unticked (the claim
  path changed) and a capped claim check added; none was run.
- [11-28-2026] (20:48:04) Review fixes, same branch: `check_claim` sums each type's items by item
  id before the checks, as official, and counts the mails of a claim still in flight as granted;
  the `GrantItems` executor counts the op's items under its type (`count_output`, 055) and
  grants them whole instead of cutting a line past its cap, so nothing that left a mail is lost
  and `GetMailItemRsp`'s items are what was added (design (b) of the review: reserve, then grant
  uncut; parking on `ITEM_EXCEED_OUTPUT_LIMIT` was not chosen, since a parked op leaves a claimed
  mail's items in the dead-letter list); a claim multi settles only in part now fails (036). An
  overflow mail the cap refused keeps its limit type: official `addMailById` stamps it too (055).
  The feature-mail tests (`a_claim_checks_each_limit_type_then_the_whole_claim_unlimited` fixed,
  `two_capped_mails_claimed_together_are_checked_as_their_sum`,
  `a_claim_counts_the_items_of_a_claim_still_in_flight`) and player-core's `count_output` test
  were seen failing first; the game's executor test and multi's two were written with the fix
  and not seen failing, and the game's mixed claim test pins behaviour that already held. No
  in-game check added; FEA-72's stay unticked and unrun.
- [11-29-2026] (00:06:35) `feat/player-item-limit-type-sources`: an overflow mail carries its grant's
  reason in `MailBody.reason_type` (official `addMailById` keeps it), and multi grants a claim
  under it (036). The claim's bag check still runs under `MAIL_ATTACHMENT`, as official checks
  it; only the grant takes the mail's reason. `an_overflow_mail_keeps_the_item_limit_type_and_reason_of_its_grant` was
  extended with the change, not seen failing first.
- [11-29-2026] (01:39:59) `feat/player-item-limit-type-sources` fixes: every item mail the server
  sends now carries its sender's reason and item limit type on `OutgoingMail` (official
  `addMailById`): overflow mails their grant's, the activity cond mail `ACTIVITY_COND` with
  `ACTIVITY_CONDITION_MAIL_REWARD`, the battle pass notify mail `BATTLE_PASS_NOTIFY` with
  `BATTLE_PASS_NOTIFY_MAIL_REWARD`, the rename audit fail and IP reset mails their rename reason
  with `AVATAR_RENAME`, the other rename resets `AVATAR_RENAME_RESET` alone. First-login and admin
  mails carry none, as official's MUIP mails, so they claim as `MAIL_ATTACHMENT`. Multi reads a
  body's reason as `GrantReason`, none or one past `i32` as `MAIL_ATTACHMENT` (logged). The cond,
  notify, rename and multi tests were seen failing first; no mail is left sending reason 0 that
  official sends with one.
- [11-29-2026] (02:30:21) In-game fail L27-3 (`fix/feature-mail-global-online-list`): a global mail
  reached an online player only as `ClientNewMailNotify`, and the open 7.2 mailbox kept its cached
  list until a relog. Official 3.4 tells an online player of a mail muip adds through multi's
  `notifyRedisMailChange`: the game turns its `RedisMailChangeNotify` into one `MailChangeNotify`
  carrying the new mail, per mailbox, and nothing else (official sends `ClientNewMailNotify` only
  after the login fetch). Ours delivers a global mail on the mailbox's next list, so
  `on_mailbox_fetched` now sends the mails a fetch adds to the cache in `MailChangeNotify`, then
  the badge as `on_new_mail` does; the first fetch since spawn sends none, since the client lists
  that one itself (`MailboxCache::replace` returns the added mails). Keeping the badge after the
  change is an agent pick, matching our other mail pushes. `AABECKMMEAC` re-read in the 7.2
  client: the 1412 handler stores only the bool and, when it changes, redraws red dot node 1023;
  it never refetches or relists, so the flag stays the red dot, set while a count is nonzero.
  Tests seen failing on a `todo!()` stub first. FEA-74's check stays unticked, with the fail and
  the fix nested under it for a rerun.
- [11-30-2026] (03:58:19) ACC-98 on `feat/account-items-mail`: official 3.4 has two callers of
  `grantRewardsOrSendMail`, each naming its mail: the Spiral Abyss first pass reward
  (`CONST_VALUE_TOWER_OVERFLOW_FIRST_PASS`, mail 3) and the battle pass Chorus delivery (the
  schedule's server column `overLimitMailId`, 6 in 3.4). `SendOverflowMail` carries the caller's
  `mail_config_id` (055 `grant_or_send_mail`; `grant_or_mail` names none), `overflow_mails` sends
  it as the template with the row's expiry, and the reason map and text stay for every other
  overflow, which official never mails. The Chorus delivery checks the bag first, as official
  `takePlayProduct`, so its mail only catches a bag filled in between; its grant no longer
  rechecks. The `overLimitMailId` seed waits on the next pack (079#mail-by-reason). Tests seen
  failing first: player-core `grant_or_send_mail_mails_a_refused_batch_under_the_callers_mail`,
  feature-mail
  `a_grant_naming_its_mail_takes_that_template_and_its_expiry_over_the_reason_s`, feature-shop
  `a_chorus_the_bag_refuses_is_mailed_under_the_schedules_over_limit_mail`.
- [11-30-2026] (05:19:59) `feat/account-items-mail` (FEA-77): the birthday mail built as
  official `tryGrantBirthdayBenefit` (System mails), from the client birthday mail rows the
  resources crate now loads; every other official `addMailById` caller is built or has nothing to
  send here (System mails). Tests seen failing first: player-core
  `a_birthday_set_on_the_day_is_mailed_once_that_year`,
  `a_login_on_the_birthday_mails_it_and_the_next_year_mails_it_again`,
  `the_daily_refresh_on_the_birthday_mails_it`,
  `a_feb_29_birthday_falls_on_feb_28_in_a_common_year_only`,
  `no_mail_goes_out_without_a_birthday`; resources
  `the_latest_birthday_mail_in_effect_is_picked_and_none_before_the_first` was written against
  the stub but first run with the implementation in.
- [11-30-2026] `feat/account-items-mail` review fixes (FEA-77, ACC-98): the birthday mail goes
  as a `SendKeyedMail` keyed on the uid and year, so a crash between the send and the save mails
  once; a named overflow mail takes its row's expiry and star through the game's
  `template_expiry_and_star`, as `send_mail` does. Tests seen failing first: player-core
  `birthday_mail_keys_differ_per_player_and_year` and the three birthday tests now reading keyed
  mails, game `a_named_overflow_mail_takes_its_rows_expiry_and_star`;
  `a_birthday_mail_replayed_before_its_year_is_saved_carries_the_same_key` passed empty against
  the stub, so it now asserts one mail first, and passes with the implementation.
- [12-02-2026] (02:32:32) `feat/feature-mail-item-limit-type` (FEA-72's capped claim check): a
  mail sent by hand can carry an item limit type, as official 3.4's GM `ADD_MAIL` (`doAddMail`)
  sets any `MailBin.item_limit_type` from its JSON. Admin's `SendMail` and the admin op
  `SendMailOp` take `item_limit_type` (6), which `text_mail` stores as `MailBody.item_limit_type`
  (admin's global mails too); the CLI's `player mail` takes `--item-limit-type <type>`, and the
  game console's `mail` `--item-limit-type <type>` anywhere on the line. Left out it is 0, none,
  as official's MUIP mails; official GM `MAIL` (`gmMail`) stamps type 1, `ITEM_LIMIT_UNLIMITED`,
  instead, which ours does not copy. The claim under the type is FEA-72's; its in-game check, recorded there,
  is not run. Tests seen failing first: transport `a_text_mail_keeps_the_ops_item_limit_type`, admin
  `every_run_op_variant_converts_to_the_internal_op` and
  `a_global_mail_carries_its_window_and_text_body`, game
  `mail_takes_an_item_limit_type_wherever_it_stands` and
  `a_valued_flag_is_read_wherever_it_stands_and_needs_its_value`; cli
  `a_mail_takes_an_item_limit_type_and_none_when_left_out` only failed to compile before its field.
- [12-06-2026] `fix/player-core-global-mail-revoke` (D-32, PLT-208): a revoked global mail stayed
  in an open 7.2 mailbox. `MailboxCache::replace` now also returns the ids a refetch drops, and
  `on_mailbox_fetched` sends them in the same `MailChangeNotify` as the added mails
  (`del_mail_id_list`, as official `onRedisMailChangeNotify`), then the badge even at zero so
  the red dot clears. Test seen failing first:
  `a_revoked_global_mail_leaves_an_open_mailbox_as_a_delete_then_the_cleared_badge`;
  `a_later_fetch_reports_the_mails_it_adds_and_the_ids_it_drops` replaces
  `a_later_fetch_reports_only_the_mails_the_cache_lacked`. Not run in-game (PLT-208).
- [12-06-2026] Review fixes, same branch: official `onRedisMailChangeNotify` sends no
  `ClientNewMailNotify` on a muip delete; ours sends the badge after a fetch when a count is
  nonzero or changed, since the 7.2 red dot clears only on a badge whose flag is off (agent pick,
  unverified until PLT-208's rerun). A mail a refetch drops only because it expired moves no
  count, so it goes out in `del_mail_id_list` with no badge. `on_new_mail` takes the ids multi's
  `update` or `claim` dropped (`NewMailNotify.dropped_ids`, 036) and sends them in the same
  `MailChangeNotify`, so a revoked copy the player touched before any refetch leaves at once
  instead of at the next relog. Still open: a co-op move while the revoke is announced (036's
  known gap, `docs/release/KNOWN_ISSUES.md`). The rewritten fetch path is FEA-74's too, so its
  check is unticked for a rerun with PLT-208's. Tests seen failing first:
  `an_expired_mail_a_refetch_drops_leaves_as_a_delete_with_no_badge`,
  `a_pushed_drop_leaves_an_open_mailbox_as_a_delete_then_the_badge`.
- [12-06-2026] `feat/feature-activity-partials` (FEA-350): the template reward a mail takes now
  passes official `checkAndRecordBeforeReward` first (`attach_checked_reward`), for a receiver in
  the sender's world, under the mail's item limit type; a refused reward drops the mail. Tests
  seen failing on a `todo!()` stub first: game
  `a_template_reward_past_its_output_limit_drops_the_mail`,
  `a_template_reward_for_a_receiver_in_another_world_is_not_counted_here`. In-game checks under
  FEA-350 (and FEA-349's notify mail, unticked), not run.
- [12-06-2026] `feat/feature-activity-partials` (FEA-77): the birthday mail's midnight timer
  (official `birthday_timer_` and `onBirthdayTimer`), set at login, at the daily refresh and when
  the birthday is set, on the day before the birthday. Tests seen failing on a `todo!()` stub
  first: player-core `a_player_online_across_midnight_into_the_birthday_is_mailed_at_midnight`,
  `a_login_the_day_before_sets_the_midnight_mail`,
  `the_reset_the_day_before_sets_the_midnight_mail_and_none_comes_earlier`. In-game check under
  FEA-77, not run.
- [12-06-2026] `feat/feature-activity-partials`, after review: the reward check left the mail
  executor (`attach_checked_reward` and its two tests are gone) for the two senders official runs
  it for, which now check before they mark the mail sent (062, 064), so a refused reward is
  retried instead of lost; other template mails, first-login and rename mails included, are no
  longer checked or counted. FEA-350's checks are back to main's. Tests seen failing first:
  player-core `a_template_s_reward_past_its_counts_refuses_the_mail_and_counts_nothing`,
  `a_template_without_a_reward_passes_and_one_naming_no_reward_row_is_refused` (062 and 064 list
  the senders' own).
- [12-06-2026] `feat/feature-activity-partials`, after review (FEA-77): the midnight timer now
  mails only (official `onBirthdayTimer`), leaving `LoginOnBirthday` and the fetter refresh to the
  next login or reset. Test seen failing first: player-core
  `the_midnight_mail_leaves_the_birthday_login_mark_to_the_next_login`; also
  `a_second_login_the_day_before_replaces_the_midnight_timer`, which pins behaviour already built.
