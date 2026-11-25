# Index of `basic/`

The `player-core/basic` part: profile, audits, props, open states, conditions, resin regen, the
daily reset, registration time, guids, born data, the login burst and the save entry.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `audit.rs`: Nickname and signature audit: `AuditKind`, `AuditState`, `ContentAudits`,
  `AuditRules`, `submit`, `on_result`, `auto_pass`, `born_audit`, `born_verdict`, the monthly
  submit count reset.
  - [ ] **In-game:** with `[game.audit]` pointing at a test service, rename the player; the profile
    shows the name under review, and after `player audit-result <uid> nickname <name> pass`
    through the admin API the new name shows without relog.
- `born.rs`: `check_born_data` and `set_born_data`: the born avatar from the hero rows, kept as
  `ChooseAvatar`, its first team, the spring auto use percent, the nickname set without an audit.
  - [ ] **In-game:** log in with a fresh account and finish the born screen with a nickname; the
    paimon menu shows that nickname, adventure rank 1 and world level 0.
- `cond.rs`: `CondKind`, `CondKey`, `CondTable`, `register_cond`, `eval`.
- `daily.rs`: `DailyReset`, `DailyRules`, `FirstLoginToday`, `next_boundary`, `last_boundary`,
  `boundaries_crossed`, `on_later_day` and `boundaries_since` (a saved stamp on a later day is
  stale and counts one), the `Spawned` check and the wall timer at each boundary.
- `guid.rs`: `GuidSeq`, `next_guid`, `raise_past_objects` (object and stack guids).
- `level.rs`: `apply_exp` and `ExpStep`, the official level walk with its cap and spill;
  `level_limits`, `overflow_items`, `add_exp` and `ExpOutcome`, the world level raise and the
  silent `Login` walk; `LevelRewardsTaken`, the levels whose reward was taken,
  `take_level_reward` and `TakePlayerLevelRewardReq`; `adjust_world_level`, `AdjustOutcome`, `WorldLevelAdjustRules` and `AdjustWorldLevelReq`, whose
  7.2 command id is unrecovered.
  - [x] **In-game:** at adventure rank 19 gain enough exp to pass rank 20; the rank-up banner
    shows rank 21 and the paimon menu shows world level 1 without a relog.
  - [ ] **In-game:** once the protocol repository maps the 7.2 `AdjustWorldLevelReq`, lower the
    world level from the paimon menu at adventure rank 45; it shows world level 3, a second
    change is refused until the 24 hour cooldown ends, then restoring shows world level 5.
  - [x] **In-game:** at adventure rank 2 or above, claim the rank 2 reward from the adventure
    rank page of the paimon menu; 10000 Mora, 3 Fine Enhancement Ore and 5 Wanderer's Advice
    arrive, and after a relog the rank 2 reward shows as claimed.
- `mod.rs`: `register`, `init_world` with the rules' 7.2 defaults, the `Spawned` and `Login`
  hooks (level walk, then open states, the default name card and the picture repair), a missing
  `Stamina` filled at the limit on `Spawned`,
  `summary` and `ProfileSummary`.
  - [ ] **In-game:** log in with an existing account whose stamina read 0; the stamina wheel is
    full and the avatar can sprint.
- `notify.rs`: `notify_all`, the basic login burst, with `RegionId` and the taken level rewards.
  - [x] **In-game:** log in with an existing account; the paimon menu shows its nickname,
    adventure rank and world level.
  - [ ] **In-game:** set `[game] region_id = 1` and log in with an existing account; the login
    completes and the paimon menu opens as it does with 0.
  - [ ] **In-game:** teleport between two waypoints after login; no Adventure Rank banner appears.
- `open_state.rs`: `OpenStateId`, `OpenStates`, `OpenStateRules`, `set` (one-entry change notify),
  `set_many` (stored silently, one update notify of every stored state, as official GM), `recheck`, `recheck_all`, the cond kind mapping and `SetOpenStateReq`.
  - [x] **In-game:** log in with a fresh account; the paimon menu and the menus opened by default
    are usable without any quest.
- `persist.rs`: `BASIC`, the `player-core/basic` entry; an empty blob gives first-login defaults
  (co-op setting `ENTER_AFTER_APPLY` among them); a save with no `IsTransferable` loads it as 1.
  - [ ] **In-game:** create a fresh account and open the co-op screen; the world permission reads
    "Join after approval".
  - [ ] **In-game:** log in with an account saved before this fix, with main quest 353 finished
    and quest 354 "Wind-Riding Knight" on "Use Amber to defeat the airborne slimes"; on the map,
    pick the unlocked Statue of The Seven at Windrise and press Teleport. No "Cannot teleport in
    Mondstadt's current state" toast shows, the client sends `SceneTransToPointReq` and the
    avatar arrives at the statue.
  - [x] **In-game:** log in with an account saved before this fix and teleport to an unlocked
    Mondstadt domain entrance from the map; no toast shows, the client sends
    `SceneTransToPointReq` and the avatar arrives at the domain door.
- `profile.rs`: `Profile`, `NameLimits`, `DefaultNameCard`, `ProfileError`, the name and
  signature checks, name cards, profile pictures (`unlock_pictures` by the 7.2 unlock type, the
  `Login` repair of the default, owned avatars' and owned costumes' pictures), the `PlayerCard`
  rebuild with the default head image and its worn picture, `follow_costume` (a head image takes
  its avatar's new costume), and the profile handlers, among them the head image
  (`SetPlayerHeadImageReq`: an unlocked `profile_picture_id`, else the 3.4 `avatar_id` in its
  worn costume) and the special picture list (`GetProfilePictureDataReq`).
  - [x] **In-game:** grant item 340023 (Aether's costume 200501, which has a profile picture) by
    command and open the profile picture page; its picture is listed and can be worn.
  - [x] **In-game:** finish the born screen with a fresh account; the profile page and the paimon
    menu show the chosen traveler as the head image.
  - [x] **In-game:** start the client fresh and log in with a fresh account; the name card page
    marks the default name card as current and lists it as unlocked.
  - [x] **In-game:** change the signature, name card and birthday in the profile page; each change
    is shown after reopening the page and after a relog.
  - [ ] **In-game:** log in on an account made before profile pictures were unlocked; the profile
    page shows the traveler's picture.
  - [x] **In-game:** open the profile picture page; every owned avatar's picture is selectable,
    and the chosen one shows on the profile page, also after a relog.
  - [x] **In-game:** once the protocol repository maps `special_profile_picture_list` to the 7.2
    field 14, grant the profile picture item 320002 through a command, then open the profile
    picture page; picture 200010 is listed and can be worn.
- `props.rs`: `PlayerProp`, `PropOwner`, `PlayerProps`, `StaminaRules`, `set_prop`,
  `set_prop_and_notify` (a login burst's unconditional send), `prop` (currency
  props from the item stacks, debt props from `CurrencyDebt`), `all_props`, `is_open`, `add_stamina_limit`, `queue_currency_notify`,
  the batched `PlayerPropNotify` react system and its per-player flush, and `SetPlayerPropReq`
  (co-op permission and the spring props only).
  - [ ] **In-game:** log in with an account whose save has no `player-core/basic` part yet and
    swim into deep water; the player can dive and the dive stamina bar shows.
  - [ ] **In-game:** offer an Anemoculus at the Statue of The Seven in Mondstadt (scene 3) until it
    levels; the stamina message shows the attributes page value (for example 100 to 107), not 10000.
  - [ ] **In-game:** pick "Join After Approval" in the co-op screen's world permissions; reopen it
    after a relog and it stays selected, and another player's request to join reaches you.
- `resin.rs`: `ResinRecord`, `ResinRules`, the pure `regen` (a deadline over one regen ahead,
  left by a clock since set back, waits one regen from now), `on_changed` and `send_change`
  with `ResinChangeNotify` (also sent in 055's login burst), the wall regen timer and the
  `Spawned` catch-up, `OPEN_STATE_RESIN` (no regen while it is closed, the regen cap granted when
  it opens, written silently for a player on the born screen), `purchase_price` and
  `count_purchase` (also a 7.2 Primogem claim's price and count), `buy` and its `BuyResinReq`
  handler.
  - [x] **In-game:** finish the born screen on a fresh account; the resin menu shows 200 original
    resin and no regen timer.
  - [ ] **In-game:** with original resin below 200, open the resin menu and wait eight minutes;
    the counter rises by one and its timer restarts. Log out for sixteen minutes and back in; two
    more are added and the menu shows the regen timer at once.
  - [x] **In-game:** with resin under 200 (as the 7.2 protocol check), run `give 201 160` if the
    Primogems are under 50, open the map and click the resin counter, then press Buy; resin rises
    by 60, Primogems drop by 50, and the panel shows 1 purchase made today with 100 as the next
    price.
  - [x] **In-game:** buy resin six times in one day (`give 201 1000` first), then press Buy again;
    the panel shows no purchases left and refuses with the client's own message, and the gate
    trace shows no seventh `BuyResinReq`.
- `testing.rs`: Test-only `Harness`, a world with the plugin and one restored player, over a
  pack with two travelers, two other avatars (one with an unknown initial weapon), their depot,
  skill and proud skill rows, three 7.2 weapons, the store limit constants, the 7.2 level, level
  lock, exp overflow and some open state rows, and quest evaluators fed by `finish_quest`; it logs
  the `SubmitAudit` and `SendOverflowMail` intents.
- `time.rs`: `Registration`, `LoginTimes` (official `last_login_time_` and `cur_login_time_`,
  saved; each `Login` moves `cur` to `last`, stamps now and emits `LoggedIn`), `TickPivot` (the
  game's total tick time pivot and highest total, saved here), `register_time`, the `FirstLogin`
  hook (also both game time and weather lock props at 1), `set_paused`,
  `PlayerSetPauseReq` and the `Changed<WorldFacts>` system that resumes a clock in co-op.
  - [x] **In-game:** open the paimon menu alone in your own world; the day clock and the world
    stop, and both run again once the menu closes.
  - [ ] **In-game:** on a fresh account, the day clock stays at 07:18 through the prologue; once
    quest 35722 finishes it advances one game minute per real second.
