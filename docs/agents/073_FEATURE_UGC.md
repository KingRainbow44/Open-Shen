# Human - UGC

"UGC / custom dungeons, Limited-time activities, Recharge / payment"

"World / player / features"

---

# Agent - UGC

## Scope

Builds `crates/open-shen-feature-ugc` as a stub: every request the client sends from the user
generated content menus (music game beatmaps, the custom dungeon editor "Divine Ingenuity", and
the newer UGC dungeon editor) gets an immediate, well-formed answer, so the client never waits on
a response. Nothing is created, saved, shared or entered.

Left to nobody yet: real UGC storage, sharing codes, recommendation lists and the dungeon editors.
A future plan replaces this crate's handlers one by one; the request list below is its starting
point.

## Depends on

- 020_ECS_CORE: `Plugin`, `Registrar::on_request`, `HandlerCtx`, `Outbox`, `Recipient`.
- 031_GAME_LOGIN_SAVE: `Registrar::login_notify` and `LoginRank` for the login notifies.
- open-shen-player-core only for the dependency rule (a leaf depends on player-core); nothing of
  it is called.
- 061_WATCHER: `add_all`, `WatcherKind::Beyond` and the client type reports, for the handbook.
- 017_RESOURCES_TABLES: `ActivityTables::beyond_handbook_watchers`.
- 003_TYPES: `Retcode`, whose constants are the generated proto names without `RETCODE_`
  (`Retcode::SUCC`, `Retcode::UGC_NOT_OPEN`).

## Design

### Module layout

```
crates/open-shen-feature-ugc/
  src/lib.rs        PLUGIN, the handler registrations
  src/music.rs      UGC (music game and card) requests
  src/custom.rs     custom dungeon requests
  src/dungeon.rs    UGC dungeon requests
  src/handbook.rs   the Beyond handbook's watchers
```

No components and no events; the one table read is the handbook's watchers. Each handler is a plain function from request to response:

```rust
fn get_recommend(_: &mut World, _: &HandlerCtx, req: GetRecommendCustomDungeonReq)
    -> GetRecommendCustomDungeonRsp {
    GetRecommendCustomDungeonRsp { retcode: Retcode::SUCC.into(), ..Default::default() }
}
```

Two answer shapes (agent):

- **Read requests** (lists, state checks, update checks) answer success with empty contents, so
  the menu opens and shows nothing. The custom dungeon reads are the exception: official
  `PlayerCustomDungeonComp` answers `CUSTOM_DUNGEON_NOT_OPEN` to its own list, the stored and
  recommended lists and the code search while the player has no UGC server group, which this
  server never assigns, so they answer that with empty contents.
- **Write and enter requests** answer the feature's "not open" retcode and echo the request's
  identifying fields (type, guid, room id), so the client shows its own refusal message instead
  of a spinner.

### Answers

| Request | Answer |
|---|---|
| `CheckUgcStateReq` | `SUCC` |
| `CheckUgcUpdateReq` | `SUCC`, empty `update_ugc_guid_list`, echo `ugc_type` |
| `GetUgcBriefInfoReq` | `UGC_BRIEF_NOT_FOUND`, echo type and guid |
| `GetUgcReq` | `UGC_DATA_NOT_FOUND`, echo guid, type, usage |
| `SaveUgcReq`, `PublishUgcReq`, `DelUgcReq` | `UGC_NOT_OPEN`, echo type and guid |
| `GetCustomDungeonReq`, `GetRecommendCustomDungeonReq`, `GetStoreCustomDungeonReq`, `SearchCustomDungeonReq` | `CUSTOM_DUNGEON_NOT_OPEN`, empty lists, no ban, no brief |
| `EnterCustomDungeonReq`, `TryCustomDungeonReq`, `SaveCustomDungeonRoomReq`, `ChangeCustomDungeonRoomReq`, `PublishCustomDungeonReq`, `RemoveCustomDungeonReq`, `StoreCustomDungeonReq`, `LikeCustomDungeonReq`, `ReplayCustomDungeonReq`, `BackPlayCustomDungeonOfficialReq`, `ExitCustomDungeonTryReq`, `OutStuckCustomDungeonReq` | `CUSTOM_DUNGEON_NOT_OPEN` |
| `CheckUgcDungeonFeatureSwitchReq` | `SUCC` |
| `GetUgcDungeonBriefListReq` | `SUCC`, empty lists, echo `get_brief_type` |
| `UgcDungeonOpStarredDungeonReq`, `UgcDungeonOpStarredRoomReq` | `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN`, echo fields |
| every other `*Req` of `cmd_ugc_dungeon.proto` (enter, add, save, edit, publish, import, shop, tower, buff, chest, restart, switch room) | `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN` |

Login (031 burst): `UgcNotify` with `is_ugc_publish_feature_closed: true`
and `is_ugc_link_button_feature_closed: true`, the rest false, and
`UgcDungeonStarredDungeonAndRoomNotify` empty. The entry points open empty: the menu stays
reachable, publishing and share links are hidden. If an in-game check shows a menu that waits on
something the stub cannot answer, `UgcNotify.is_ugc_feature_closed` becomes `true` and the UGC
entry points are hidden instead.
`CustomDungeonOfficialNotify` is not sent: it describes official stages the player has played,
and there are none.

### What the schema lets this build

`Registrar::on_request` takes only messages with a base `command` id, and both the request and
its response need one. The protocol repository gave base commands 1928 to 1969 to the brief,
publish, update, state and delete requests, every custom dungeon request and response, and
`GetUgcDungeonBriefListReq` and `CheckUgcDungeonFeatureSwitchReq`, and 2049 to 2091 to the
remaining UGC dungeon writes and their responses, except three that keep their older base ids
(`SaveUgcDungeonDeploymentReq` 1262, `UgcGetShopGadgetInfoReq` 1545, `UgcPlayerAssembleBuffRsp`
1548), so the crate answers the whole table. Of all
these, the 7.2 numbering maps `GetUgcReq` (24446) and `SaveUgcReq` with both responses
(`GetUgcRsp` 4052, `SaveUgcRsp` 8131), so only those two answer a 7.2 client. Of the UGC dungeon
editor it maps twelve messages (009 12-03): the enter pair, the add, save data, deployment,
import, publish, published setting change and shop gadget info requests, the edit room pair and
the assemble buff reply; a request whose reply has no 7.2 id still decodes but goes unanswered.
The other requests' 7.2 cmd ids are client recovery (Progress 11-28 11:10). Of `UgcNotify` (27319) it maps only `is_ugc_feature_closed` (8), so the
7.2 client reads publishing and share links as open until those flags are recovered from the 7.2
client (protocol repository, v72 overrides); the `is_ugc_feature_closed` fallback reaches it.

| Request | Echoed |
|---|---|
| `GetUgcReq` | `ugc_guid`, `ugc_type`, `ugc_record_usage` |
| `SaveUgcReq` | `ugc_type` (the request has no guid; official `saveUgc` echoes the type only) |
| `UgcDungeonOpStarredDungeonReq` | `dungeon_guid`, `is_add` |
| `UgcDungeonOpStarredRoomReq` | `dungeon_guid`, `room_id`, `is_add` |
| `UgcDungeonCandidateTeamCreateReq` | `enter_type` |
| `UgcPlayerBuyItemInShopReq` | `shop_guid`, `group_id`; no items, as nothing was bought |
| `EnterUgcDungeonReq` | `enter_type` |
| `DelUgcDungeonReq`, `PublishUgcDungeonReq` | `guid` |
| `ChangeUgcDungeonEditRoomReq` | `guid`, `room_id` |
| `ChangePublishedUgcDungeonSettingReq` | `guid`; `is_allow_import` false, as nothing changed |
| `UgcGetShopGadgetInfoReq` | `shop_guid`, `group_id`; no pack or items |
| `UgcPlayerBuyTowerReq` | `group_id`, `tower_guid`; no tower id or state, as nothing was bought |
| `UgcPlayerOpenChestReq` | `chest_guid`, `group_id` |
| `UgcPlayerTowerLevelUpReq`, `UgcPlayerTowerRemoveReq` | `entity_id`; no level |

`AddNewUgcDungeonReq` answers guid 0 and `UgcPlayerAssembleBuffReq` an empty buff list; the other
UGC dungeon writes' responses carry only the retcode.

Both login notifies go out at `RANK_UGC` (6300 in 031's table: official `PlayerUgcComp` is the
63rd component built), `UgcNotify` first. `PlayerPhase::Login` output is dropped on a fresh
login, so the login burst (`login_notify`) carries them.

Which requests the 7.2 client sends when opening each menu is not recorded anywhere locally.
The in-game checks below find out; a request that turns out to be missing from the table is added
with the same two rules. A request the base schema lacks (7.2 only) enters base when this plan's
milestone is built, by 009's "Base gaps" hand edit under its recovered name or an Open Shen name
recorded in 008's `names.toml`, and is then answered the same way.

### Beyond handbook watchers

`src/handbook.rs` owns the Beyond handbook's watchers (`BeyondHandbookWatcherExcelConfigData`,
017's `ActivityTables::beyond_handbook_watchers`, `BeyondHandbookWatcherRow`). On
`PlayerPhase::Login` it adds every row not `isDisuse` as `WatcherKind::Beyond`
(`watcher::add_all`), so the client's `CLIENT_SUBSCRIBE_BEYOND_LEVEL` (6111) and
`CLIENT_OPEN_EDIT_BEYOND_PERSONAL` (6113) reports reach a live watcher through 061's
`client.rs`. The add is idempotent, so a relogin keeps the progress. No 3.4 class exists for
the handbook; when the official server adds the rows is server-held
([079](079_SERVER_DATA.md#post-34-quest-talk-and-watcher-server-types), agent pick: every player
at every login). The handbook's score, rewards and messages are not built.

```rust
fn handbook_watchers(rows: &Table<BeyondHandbookWatcherRow>) -> Vec<(WatcherId, WatcherConfig)>;
pub(crate) fn on_login(world: &mut World, player: Entity);
```

Tests: `handbook_watchers` (a disused row is left out, the rest keyed `Beyond` with their
trigger and progress) and `tests/answers.rs` (a login adds them, a 6111 report steps the
subscribe watcher, a 6113 report finishes the edit one). In-game: QST-148's handbook check.

### Custom dungeon script reads (053 batch 22)

Official `PlayerCustomDungeonComp` keeps the custom dungeon a player is in (`cur_dungeon_ptr_`:
the stage's rooms and bricks, its setting of time limit, coin limit, lives, arrive-finish,
forbidden skills and open rooms, the enter and try types), set by entering or trying one. Five
`ScriptLib` names read it. Nothing here builds it: 073 answers every custom dungeon request "not
open", the 7.2 numbering maps none of them, and no source holds the custom dungeon tables or
stages (`079#custom-dungeon-tables-and-stages`), so no player is ever in a custom dungeon. 053's
`open-shen-script-feature-ugc` answers official's values for that state: `{}`, false, 0, and
`NOT_IN_CUSTOM_DUNGEON` (11057) from `EnterCustomDungeonOfficialEdit` in a dungeon scene.

## Persistence

None. The official `PlayerUgcCompBin` (60) and `PlayerCustomDungeonCompBin` (58) are not modelled;
a stub has nothing to keep (agent).

## Events and intents

None.

## Packets

Handled with `on_request`: every request of the answer table, each on its base `command` (see
"What the schema lets this build"). Sent: `UgcNotify` and
`UgcDungeonStarredDungeonAndRoomNotify` at login. No ordering constraints: each response is the
only packet its request causes.

## Data

`BeyondHandbookWatcherExcelConfigData` (18 7.2 rows, one disused) for the handbook's watchers.
The `Ugc*` and `UGC*` excel tables (31 in 7.2) are not read.

## Tests

One unit test file, `tests/answers.rs`, building the plugin into a test world and calling each
handler:

- `read_requests_answer_success_with_nothing_in_them`
- `a_brief_lookup_by_guid_finds_nothing`
- `custom_dungeon_reads_answer_not_open_with_nothing_in_them`
- `beatmap_publish_and_delete_answer_ugc_not_open`
- `every_custom_dungeon_write_answers_not_open_and_echoes_its_ids`
- `every_write_request_answers_its_features_not_open_retcode`
- `every_ugc_dungeon_editor_write_answers_edit_closed_and_echoes_its_ids`
- `answers_echo_the_requests_identifying_fields`
- `login_sends_ugc_notify_with_publishing_closed`
- `a_login_adds_every_handbook_watcher_but_the_disused_one`
- `the_clients_subscribe_and_edit_reports_step_the_handbook_watchers`

`src/handbook.rs` tests `every_handbook_row_but_a_disused_one_is_a_beyond_watcher`.

`src/lib.rs` pins `RANK_UGC` to the game's `burst.rs` with `the_burst_rank_matches_the_game_table`.

In-game checks live in `docs/CATALOGUE.md` (10.18 User-generated content) under the feature
each proves: FEA-222 (the beatmap browser and the UGC dungeon editor entry), FEA-223 (the custom
dungeon menu).

## References

- hk4e-sources: `gameserver/src/player/ugc/player_ugc_comp.cpp`,
  `gameserver/src/player/ugc/base_ugc.cpp`,
  `gameserver/src/player/ugc/music_game_ugc.cpp`,
  `gameserver/src/player/custom_dungeon/player_custom_dungeon_comp.cpp` (the requests and their
  real flows, for the future plan), `hk4e_proto` `bin.server` `PlayerUgcCompBin`,
  `PlayerCustomDungeonCompBin`.
- AstaPS: `src/main/java/emu/grasscutter/server/packet/recv/HandlerCheckUgcStateReq.java`,
  `HandlerCheckUgcUpdateReq.java`, `HandlerGetUgcBriefInfoReq.java`, `HandlerGetUgcReq.java`
  (the same stub answers on 7.2).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_ugc.proto`, `cmd_custom_dungeon.proto`,
  `cmd_ugc_dungeon.proto`, `retcode.proto`.

## Tasks

- [x] Create the crate with `PLUGIN` and add it to the workspace and `crates/INDEX.md`.
- [x] Write `tests/answers.rs` against `todo!()` handlers; watch it fail.
- [x] Implement the handlers in `music.rs` and `dungeon.rs` for the six requests the schema
  routes, and the login notifies.
- [x] Give the brief, publish, update, state and delete requests, the custom dungeon requests,
  `GetUgcDungeonBriefListReq` and `CheckUgcDungeonFeatureSwitchReq` a base `command`, then answer
  them by the two rules in `music.rs`, `custom.rs` and `dungeon.rs` (FEA-223).
- [x] Give the remaining UGC dungeon writes a base `command` and answer them
  `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN` (FEA-222).
- [ ] Map the 7.2 cmd ids of the requests answered on base commands only. Twelve UGC dungeon
  editor messages are mapped (009 12-03, FEA-222); the music game and custom dungeon requests
  have none mapped (only the responses `GetUgcBriefInfoRsp`, `PublishUgcRsp`, `CheckUgcUpdateRsp`
  and `RemoveCustomDungeonRsp`), and the other editor messages share shapes a static read cannot
  tell apart. Waiting: client recovery by a runtime read of the 7.2 client (FEA-222, FEA-223).
- [ ] Add each 7.2-only request the in-game checks find to base (009's "Base gaps"), then answer
  it by the two rules. Blocked: waits on the FEA-222 and FEA-223 in-game checks.
- [x] Record the in-game items in the crate's `INDEX.md`; full gate.
- [x] Add the retcodes used here to 003's `retcodes!` list (report to 003's owner).
- [x] Add the Beyond handbook's watchers at login (`handbook.rs`, QST-148).

## Open questions

None.

## Progress

- [11-21-2026] (07:47:48) Built `crates/open-shen-feature-ugc` (plugin `feature-ugc`, Cargo
  feature `feature-ugc` in `all-logic`): `GetUgcReq`, `SaveUgcReq`, the two starred ops, the
  candidate team and the shop buy answered by the two rules, `UgcNotify` and an empty
  `UgcDungeonStarredDungeonAndRoomNotify` at burst rank 6300 (`RANK_UGC` in 031), retcodes
  `UGC_DATA_NOT_FOUND` (11152) and `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN` (13151). The other
  requests have no base `command`, so they and `custom.rs` wait on the new task 4. In-game
  checks recorded unticked.
- [11-21-2026] (08:06:33) Review fixes: noted that the 7.2 numbering maps no `UgcNotify`
  field, said what each in-game check waits on, worded the `RANK_UGC` slot as 031 counts it (63rd
  component), and brought "Depends on" and "Packets" in line with the six answered requests.
- [11-21-2026] (09:15:00) The 7.2 numbering now maps `GetUgcReq` 24446, `SaveUgcRsp` 8131 and
  `GetUgcRsp.ugc_guid` 8, and `UgcNotify` moved to 27319 with `is_ugc_feature_closed` at 8 (009);
  its other three flags, `SaveUgcRsp`'s brief infos and `LanV5CardBriefInfo.ugc_guid` (5, which
  base lacks) are still unmapped.
- [11-22-2026] (12:11:18) Custom dungeon play state designed as not built on
  `feat/script-ugc-home-records`: no request enters a custom dungeon and its tables and stages
  have no source (079); 053's five custom dungeon reads answer official's values with none.
- [11-23-2026] (02:59:37) 053's `open-shen-script-feature-ugc` built and gated on
  `feat/script-ugc-home-records`: the five custom dungeon reads answer official's values with no
  custom dungeon.
- [11-28-2026] (09:57:37) Coverage sweep of the 5 open items against main
  (`docs/plan-sweep-small-plans`). No GAP, so no code changed.
  - STALE, the 3 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-222 and FEA-223, where their state lives (all unticked; none was run in this
    task). The list now names the catalogue features.
  - BLOCKED, kept open: the base `command` task. No other request has a base `command` with its
    response: four responses do (`GetUgcBriefInfoRsp`, `PublishUgcRsp`, `CheckUgcUpdateRsp`,
    `RemoveCustomDungeonRsp`) without their requests, and `SaveUgcDungeonDeploymentReq` and
    `UgcGetShopGadgetInfoReq` do without their responses. The 7.2 numbering maps the same four
    responses and none of the requests, so answering them waits on recovering the requests' 7.2
    command ids (protocol repository).
  - BLOCKED, kept open: the 7.2-only requests, which the in-game checks have to find first.
- [11-28-2026] (11:10:39) `feat/proto-v72-ugc-requests`, static analysis of the 7.2 client for
  the requests' command ids. Nothing was settled, so no base `command`, v72 line or handler
  changed; the base `command` task stays blocked.
  - Candidates, from the single-file export's shapes, each with a cmd id getter in the client:
    `ugc_type` alone 25527, 24329 and 23153 (one is `CheckUgcUpdateReq`); `ugc_type` and a guid
    alone 2688, 26369 and 7662 (the shape of `GetUgcBriefInfoReq`, `PublishUgcReq` and
    `DelUgcReq`).
  - 2688 and 26369 are both share code searches: each sender parses at most 20 digits into the
    guid and sends type 1, 2688 from the music module (0x149835A80, guid 4, type 9), 26369 from
    the general UGC module (0x14ED149D0, guid 4, type 12). With two searches and two search
    replies (`GetUgcBriefInfoRsp` 24012, and 29889 with a music info oneof at 12), which one is
    `GetUgcBriefInfoReq` is not settled.
  - 7662 (type 14, guid 5) goes out from a confirm dialog with the selected beatmap's guid
    (0x149836710 from 0x1536825C0); publish or delete is not settled. No 7.2 class has
    `DelUgcRsp`'s shape: 6215 and 1814 carry it plus a bool.
  - Reply events: the music module's event ids are the 7.1 client's plus 6 (Genshin-Reverse 7.1
    metadata). `CheckUgcUpdateRsp` 8003 raises 1349 (7.1 `CheckHistorySavesUpdateNotify`),
    `PublishUgcRsp` 8483 raises 1351 (`MusicGameRefreshUgcArchivesNotify`), 1189 raises 1367
    (`GetUgcRecordBriefInfoRsp`) and 29889 raises 1365 (`GetSearchUgcInfoRsp`). The UGC reply
    dispatcher is 0x14ED85190. The music handlers of 8003, 8483, 6215 and 29889 show a non-zero
    retcode through 0x14CD33EA0 and stop, so a refusal reaches the client as a tip.
  - Custom dungeon: the 7.2 client keeps the `CustomDungeon`, `CustomDungeonBrief`,
    `CustomDungeonSetting` and `CustomDungeonAbstract` classes, but no command carries them and no
    class has `OtherCustomDungeonBrief`'s shape (the setting class is held only by the first two),
    so the menu's list, enter and save requests have no 7.2 counterpart. `RemoveCustomDungeonRsp`
    5971 is the one named command; 29612 (`dungeon_guid` 2 alone, sender 0x150338150) is the only
    class shaped like `RemoveCustomDungeonReq`, and which menu sends it is not settled.
  - Not reached: the UGC dungeon requests, and `CheckUgcStateReq` (an empty request with a
    retcode-only reply, which the shapes alone cannot pick out).
- [11-30-2026] (07:08:51) FEA-223 built on `feat/activity-requests-rest`: base commands 1928 to
  1969 in the protocol repository, `custom.rs` and the rest of `music.rs` and `dungeon.rs`
  answering by the two rules, retcodes `CUSTOM_DUNGEON_NOT_FOUND` (11073),
  `CUSTOM_DUNGEON_NOT_OPEN` (11093) and `UGC_BRIEF_NOT_FOUND` (11153). The other UGC dungeon
  writes and every 7.2 request id stay open as two tasks.
- [11-30-2026] (09:27:54) Review fix on `feat/activity-requests-rest` (FEA-223): the custom
  dungeon reads (`GetCustomDungeonReq`, `GetRecommendCustomDungeonReq`,
  `GetStoreCustomDungeonReq`, `SearchCustomDungeonReq`) answer `CUSTOM_DUNGEON_NOT_OPEN` (11093)
  as official does without a UGC server group, no longer success or `CUSTOM_DUNGEON_NOT_FOUND`.
  Test seen failing first. The 7.2 cmd ids of these requests are still client recovery.
- [12-02-2026] (QST-148) Beyond handbook watcher owner on
  `feat/feature-ugc-beyond-handbook-watchers`: 017 loads `BeyondHandbookWatcherExcelConfigData`
  as `ActivityTables::beyond_handbook_watchers`, and `handbook.rs` adds every row not disused as a
  `WatcherKind::Beyond` watcher on `PlayerPhase::Login`, so the client's 6111 and 6113 reports
  step a live watcher. No 3.4 class exists; when official adds them is an agent pick (every login,
  079 dated line). Tests seen failing on `todo!()` first. QST-148's handbook check is runnable;
  not run.
- [12-03-2026] (02:27:53) (FEA-222) UGC dungeon writes on `feat/feature-ugc-dungeon-writes`:
  base commands 2049 to 2091 in the protocol repository for the 23 remaining requests and their
  responses, except three that keep their older base ids (`SaveUgcDungeonDeploymentReq` 1262,
  `UgcGetShopGadgetInfoReq` 1545, `UgcPlayerAssembleBuffRsp` 1548), and
  `dungeon.rs` answering each `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN` with the echoes in "What the
  schema lets this build" (agent pick: ids echoed, the values a write would change left out). No
  3.4 class exists for the UGC dungeon. Test seen failing on `todo!()` first. Their 7.2 cmd ids
  are still client recovery, so a 7.2 client reaches none of them.
- [12-03-2026] (04:50:00) Client recovery on `feat/protocol-client-recovery-batch-12-03` (FEA-222): twelve UGC dungeon
  editor messages mapped on their 7.2 ids in the protocol repository with goldens (009 12-03),
  so a 7.2 client's enter, add, save data, deployment, import, publish, setting change, edit room
  and shop gadget info requests decode. The other editor messages wait on a runtime read.
- [12-04-2026] (05:00:00) Client recovery on `fix/proto-client-recovery-12-04b` (FEA-222,
  FEA-223), mapped in the protocol repository with goldens (009 12-04): `GetUgcBriefInfoReq`
  26369, `CheckUgcUpdateReq` 23153, `DelUgcReq` 7662 and `DelUgcRsp` 8483 (the dump's
  `PublishUgcRsp`) now decode on a 7.2 client, and 1365 is `UgcSetUpAvatarTeamReq`. The 7.2
  client has no `PublishUgcReq`, `CheckUgcStateReq` or `RemoveCustomDungeonReq`; they stay on base
  commands. The answers in the table above are unchanged.
