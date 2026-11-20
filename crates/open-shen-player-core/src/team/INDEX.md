# Index of `team/`

The `player-core/teams` part: team presets and the active team written into the shared
`ActiveTeam` for the world to place on the field.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `active.rs`: `active_avatars`, `fill_avatar_data` (the team fields of `AvatarDataNotify`, the
  temp list of trial avatars included), `TeamMode` and `mode` (quest lock over co-op team over
  preset), `MpTeam` and `set_mp_team` (official `onChangeMpTeamAvatarReq` past its scene checks,
  dropped on leaving co-op), `write_active` (the mode's list; for a preset official
  `getAvatarTeamWithTempAvatar`: the preset less avatars a trial stands in for, then the trial
  avatars), `write_active_without` (a removed lead's `last_current` moved to the new lead),
  `lead_with`, the `Spawned` cleanup of preset guids and the official team fallbacks.
  - [ ] **In-game:** finish the born screen with a fresh account; the traveler stands on the field
    and the party setup screen shows four teams with the traveler in team one.
  - [ ] **In-game:** log out and in again; the party setup screen still shows team one selected
    with the traveler, and the traveler is on the field.
  - [ ] **In-game:** in co-op, change the co-op team from the party screen; your share of the
    field shows the picked avatars led by the picked lead, and leaving co-op brings back team one.
- `counters.rs`: `TeamCounterAvatars` (the moon phase avatars by feature tag 2001, the
  Hexenzirkel avatars by topic) and `counter_levels`; the counter notifies have no 7.2 id.
- `facts.rs`: `WorldFacts` (written per player by the seam, read here) and `FieldAvatars`.
- `lock.rs`: `QuestTeamLock` (unsaved, as official), `lock_avatar_ids` (official
  `lockTeamAvatarByQuest`: formal or stronger trial avatar per id, else the born avatar),
  `lock_guids`, `unlock`, `is_locked`.
  - [ ] **In-game:** reach a quest step that locks the team; the field shows only the locked
    avatars, and the party setup screen refuses changes until the quest unlocks it.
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
  - [ ] **In-game:** add custom teams from the team screen until the client stops offering more,
    then remove one; the client stops at 16 custom teams (20 in all), team 20 can be set up and
    chosen, and the removed team is gone after a relog.
- `resonance.rs`: `active_resonances` (official `getSatisfiedTeamResonances`) and `rebuild`, which
  grants each active row's open config and abilities to the field avatars under
  `AbilitySource::TeamResonance`; no `TeamResonanceChangeNotify`, 7.2 lacks its lists.
  - [ ] **In-game:** put two Pyro avatars in a team of four; the resonance shows in the party
    screen and Pyro attack rises, and swapping one out removes it.
