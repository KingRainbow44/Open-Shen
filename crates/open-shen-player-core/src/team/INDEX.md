# Index of `team/`

The `player-core/teams` part: team presets and the active team written into the shared
`ActiveTeam` for the world to place on the field.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `active.rs`: `active_avatars`, `fill_avatar_data` (the team fields of `AvatarDataNotify`, the
  temp list of trial avatars included), `TeamMode` and `mode` (specified over quest lock over
  co-op team over preset; co-op whenever `WorldFacts::in_mp`), `MpTeam` with its own lead and
  `set_mp_team` (official `onChangeMpTeamAvatarReq` past its scene checks; co-op starts on a
  snapshot of the
  selected team, dropped on leaving co-op), `write_active` (the mode's list led by its lead; for
  a preset official `getAvatarTeamWithTempAvatar`: the preset less avatars a trial stands in for,
  then the trial avatars; a lock or co-op list with no avatar left falls back to it),
  `write_active_without` (a removed lead's `last_current` moved to the new lead), `set_lead`
  (official `changeCurAvatar`, the preset's `last_current` untouched in co-op), `lead_with`
  (official `syncCurAvatarTeamToSceneTeam`: in co-op the selected team and its trials replace
  `MpTeam`), the `Spawned` cleanup of preset guids and the official team fallbacks.
  - [x] **In-game:** finish the born screen with a fresh account; the traveler stands on the field
    and the party setup screen shows four teams with the traveler in team one.
  - [ ] **In-game:** log out and in again; the party setup screen still shows team one selected
    with the traveler, and the traveler is on the field.
  - [ ] **In-game:** in co-op, change the co-op team from the party screen; your share of the
    field shows the picked avatars led by the picked lead, and leaving co-op brings back team one.
  - [ ] **In-game:** as host, set a two-avatar co-op team, then let the last guest leave; you keep
    that co-op team and party edits still send `ChangeMpTeamAvatarReq` (official: the world stays
    co-op), and "Return to Single-Player" reconnects you into your selected team.
  - [ ] **In-game:** in co-op, set up the current team on the party screen with other avatars;
    your share of the field does not change until co-op ends.
  - [ ] **In-game:** in co-op, reach a quest step that grants a trial avatar; the trial avatar
    joins your share of the field and leads it.
- `counters.rs`: `TeamCounterAvatars` (the moon phase avatars by feature tag 2001, the
  Hexenzirkel avatars by topic) and `counter_levels`; the counter notifies have no 7.2 id.
- `facts.rs`: `WorldFacts` (written per player by the seam, read here) and `FieldAvatars`.
- `lock.rs`: `QuestTeamLock` (unsaved, as official), `lock_avatar_ids` (official
  `lockTeamAvatarByQuest`: formal or stronger trial avatar per id, else the born avatar), its own
  lead, `lock_guids`, `unlock` (official `unlockTeamAvatarByQuest`: the first team avatar the
  lead may switch to leads, through `lead_with`, in co-op too), `unlock_without_sync` (the lock
  dropped alone, for the seam's candidate team stand-in), `is_locked`. A lock or unlock drops a
  scene's `SpecifiedTeam`, as official replaces the scene team at once.
  - [ ] **In-game:** reach a quest step that locks the team; the field shows only the locked
    avatars, and the party setup screen refuses changes until the quest unlocks it.
  - [ ] **In-game:** 12026 step 1202605, then 1202606 (the trial removed before the unlock); the
    field goes back to your selected team and switching avatars still works.
- `mod.rs`: `register`, `TeamId`, `TeamPreset` (with its name), `Teams`, `TeamLimits` (the
  preset's `[game.player.teams]`), `TeamRules` (those limits with the 7.2
  `CONST_VALUE_CHANGE_AVATAR_CD` and `CONST_VALUE_TEAMNAME_MAX_LENGTH`), `init_first_team`.
- `persist.rs`: `TEAMS`, the `player-core/teams` entry, preset names and backup order included.
- `presets.rs`: The official team requests past the scene checks: `set_up_team` (a leading
  trial avatar may stay current), `takes_new_avatar` and `append_to_current` (official
  `addAvatar`'s `enter_saved_team`, the lead kept), `choose_team`,
  `change_avatar` (with the switch cooldown in `LastAvatarChange`), `replace_current` (official
  `replaceWithAliveAvatar`'s switch, no cooldown and no life check), `rename` (official
  `checkStrUtf8Len` on the trimmed name), `add_backup` and `del_backup` (backup ids 5 to 20,
  each change sends `AvatarTeamAllDataNotify` with the current team id); the team notifies carry
  the trial avatars' `temp_avatar_guid_list`.
  - [x] **In-game:** add custom teams from the team screen until the client stops offering more,
    then remove one; the client stops at 16 custom teams (20 in all), team 20 can be set up and
    chosen, and the removed team is gone after a relog.
- `resonance.rs`: `active_resonances` (official `getSatisfiedTeamResonances`), `TeamResonances`
  and `rebuild`, which grants each active row's open config and abilities to the formal field
  avatars under `AbilitySource::TeamResonance` (trial avatars neither count nor get one) and
  rewrites their scene info, then asks for one more react pass so world-scene resends the
  scene team; it runs when `FieldAvatars` or a field avatar's depot or promote level changes.
  No `TeamResonanceChangeNotify`, 7.2 lacks its lists.
  - [x] **In-game:** put two Pyro avatars in a team of four; the resonance shows in the party
    screen and Pyro attack rises, and swapping one out removes it.
  - [ ] **In-game:** 2001 step 200102 with the traveler and one Anemo avatar in a team of four;
    the Anemo resonance shows once the traveler turns Anemo.
- `specified.rs`: `SpecifiedTeam` (unsaved), `specified_avatars` (official `initEnterSceneAvatar`'s
  `specified_avatar_list` pick: each listed id's formal avatar in list order, cut to
  `max_specified_avatar_num`), `set_specified` (the pick leads `ActiveTeam` as
  `TeamMode::Specified`, over a quest lock held at entry; a later lock or unlock drops it; none
  owned drops the list), `set_scene_team` (official `setSceneTeamAndAddToScene` for held guids,
  trials included; empty drops it), `set_scene_team_led` (the same with a named lead),
  `may_enter` (official `beginEnterScene`: a listed scene needs one owned), `enter_scene`
  (world-scene's `joining` hook: the entered scene row's list, before the field is placed),
  `is_specified`.
  - [ ] **In-game:** with quest 35721 running and a full team, `tp 2252 216 -888 3` into dungeon
    2004 of quest 357 (scene 20020); the party shows only the traveler, and after leaving the
    domain the full team is back.
