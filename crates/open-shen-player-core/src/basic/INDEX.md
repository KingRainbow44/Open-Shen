# Index of `basic/`

The `player-core/basic` part: profile, audits, props, open states, conditions, resin regen, the
daily reset, registration time, guids, born data, the login burst and the save entry.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `born.rs`: `check_born_data` and `set_born_data`: the born avatar from the hero rows, kept as
  `ChooseAvatar`, its first team, the spring auto use percent, the nickname set without an audit.
- `cond.rs`: `CondKind`, `CondKey`, `CondTable`, `register_cond`, `eval`.
- `daily.rs`: `DailyReset`, `DailyRules`, `FirstLoginToday`, `next_boundary`, `last_boundary`,
  `boundaries_crossed` (none for a stamp on a later day), `begin_secs_by_open_day` (official
  `getBeginTimeByOpenDay`), the `Spawned` check and the wall timer at each boundary; a saved
  boundary on a later day holds until the clock passes it, or until the console's
  `force_refresh`.
- `guid.rs`: `GuidSeq`, `next_guid`, `raise_past_objects` (object and stack guids).
- `level.rs`: `apply_exp` and `ExpStep`, the official level walk with its cap and spill;
  `level_limits`, `overflow_items`, `add_exp` and `ExpOutcome`, the world level raise and the
  silent `Login` walk; `LevelRewardsTaken`, the levels whose reward was taken,
  `take_level_reward` and `TakePlayerLevelRewardReq`; `adjust_world_level`, `AdjustOutcome`, `WorldLevelAdjustRules` and `AdjustWorldLevelReq`, whose
  7.2 command id is unrecovered.
- `mod.rs`: `register`, `init_world` with the rules' 7.2 defaults, the `Spawned` and `Login`
  hooks (level walk, then open states, the default name card and the picture repair), a missing
  `Stamina` filled at the limit on `Spawned`,
  `summary` and `ProfileSummary`, `LoginPlatform` (the login's platform type, which the game
  writes), and `ChatBlock` (the chat ban's end, saved, with `until`).
- `notify.rs`: `notify_all`, the basic login burst, with `RegionId`, the taken level rewards and
  official `isFirstLoginToday` from the login times, then the seen red points.
- `open_state.rs`: `OpenStateId`, `OpenStates` (`is_set` at any value), `OpenStateRules`, `set`
  (one-entry change notify, an unset `defaultState` row read as open, so closing it is sent),
  `set_on_login` (stored only, no notify or event), `set_many` (stored silently, one update notify of every stored state, as official GM), `reset` (closed states stored at 0), `recheck`, `recheck_all`, the cond kind mapping and `SetOpenStateReq`.
- `persist.rs`: `BASIC`, the `player-core/basic` entry; an empty blob gives first-login defaults
  (co-op setting `ENTER_AFTER_APPLY` among them); a save with no `IsTransferable` loads it as 1.
- `profile/audit.rs`: Nickname and signature audit: `AuditKind`, `AuditState`, `ContentAudits`,
  `AuditRules`, `submit`, `on_result`, `auto_pass`, `born_audit`, `born_verdict`, the monthly
  submit count reset.
- `profile/birthday.rs`: `BirthdayBenefit` (the year last mailed, saved), `LoginOnBirthday`
  (official `is_login_on_birthday_`, saved, set on the day and never cleared) and `try_grant`,
  official `tryGrantBirthdayBenefit`: the birthday mail in effect with its reward, once a year on
  the day, at login, the daily refresh and `SetPlayerBirthdayReq`, and by a midnight timer those
  three set the day before (official `onBirthdayTimer`, which leaves `LoginOnBirthday` alone).
- `profile/frame.rs`: `ProfileFrameId`, the unlocked frames (the default and each used frame
  item's) and `SetPlayerHeadFrameReq`.
- `profile/mod.rs`: `Profile`, `NameLimits`, `DefaultNameCard`, `ProfileError`, the name and
  signature checks, name cards, profile pictures (`unlock_pictures` by the 7.2 unlock type, the
  `Login` repair of the default, owned avatars' and owned costumes' pictures), the `PlayerCard`
  rebuild with the default head image and its worn picture, `follow_costume` (a head image takes
  its avatar's new costume), and the profile handlers, among them the head image
  (`SetPlayerHeadImageReq`: an unlocked `profile_picture_id`, else the 3.4 `avatar_id` in its
  worn costume) and the special picture list (`GetProfilePictureDataReq`).
- `props.rs`: `PlayerProp`, `PropOwner`, `PlayerProps`, `StaminaRules`, `set_prop`,
  `set_prop_and_notify` (a login burst's unconditional send), `prop` (currency
  props from the item stacks, debt props from `CurrencyDebt`), `all_props`, `is_open`, `add_stamina_limit`, `queue_currency_notify`,
  the batched `PlayerPropNotify` react system and its per-player flush, and `SetPlayerPropReq`
  (co-op permission and the spring props only).
- `red_point.rs`: `SeenRedPoints`, the red points the client marked as seen with its version, kept
  as sent: its login `notify`, empty too, and `MarkSeenRedPointReq`.
- `resin.rs`: `ResinRecord`, `ResinRules`, the pure `regen` (a deadline over one regen ahead,
  left by a clock since set back, waits one regen from now), `on_clock_rewound` (every player's
  deadline capped, rescheduled and resent on `WallClockRewound`), `on_changed` and `send_change`
  with `ResinChangeNotify` (also sent in 055's login burst), the wall regen timer and the
  `Spawned` catch-up, `OPEN_STATE_RESIN` (no regen while it is closed, the regen cap granted when
  it opens, written silently for a player on the born screen), `purchase_price` and
  `count_purchase` (also a 7.2 Primogem claim's price and count), `buy` and its `BuyResinReq`
  handler.
- `testing.rs`: Test-only `Harness`, a world with the plugin and one restored player, over a
  pack with two travelers, two other avatars (one with an unknown initial weapon), their depot,
  skill and proud skill rows, three 7.2 weapons, the store limit constants, the 7.2 level, level
  lock, exp overflow and some open state rows, and quest evaluators fed by `finish_quest`; it logs
  the `SubmitAudit`, `SubmitRenameAudit`, `SendMail`, `SendKeyedMail` and `SendOverflowMail`
  intents. `test_pack_with` takes the constants, `const_values_without` drops one of them.
- `time.rs`: `Registration`, `LoginTimes` (official `last_login_time_` and `cur_login_time_`,
  saved; each `Login` moves `cur` to `last`, stamps now and emits `LoggedIn`), `TickPivot` (the
  game's total tick time pivot and highest total, saved here), `register_time`, the `FirstLogin`
  hook (also both game time and weather lock props at 1), `set_paused`,
  `ClientLockGameTimeNotify` (a runtime client lock, cleared at `Login`, emitting
  `ClientTimeLockChanged`), `is_game_time_locked` and `set_game_time_locked` (the prop shown as
  quest lock or client lock, sent only when that changes),
  `PlayerSetPauseReq`, the `Changed<WorldFacts>` system that resumes a clock in co-op,
  `on_clock_shifted` (login's `ServerTimeNotify` and `PlayerTimeNotify` to every player again)
  and the `PlayerTimeNotify` resend every 10 s of running player clock, started at `Login`.
- `video.rs`: `GetStreamingVideoUrlReq`, answered `FEATURE_CLOSED` with the id echoed: the links
  point at the official CDN.
