# Index of `team/`

The `player-core/teams` part: team presets and the active team written into the shared
`ActiveTeam` for the world to place on the field.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `active.rs`: `active_avatars`, `fill_avatar_data` (the team fields of `AvatarDataNotify`, the
  temp list of trial avatars included), `TeamMode` and `mode` (specified, then a held co-op
  share, then quest lock, then co-op without a share, then preset; co-op whenever
  `WorldFacts::in_mp`), `MpTeam` with its own lead and `set_mp_team` (official
  `onChangeMpTeamAvatarReq` past its scene checks; when the player's own world turns co-op it
  starts on the quest lock if one is held, else a snapshot of the selected team, dropped on
  leaving co-op; a moved lead starts the switch cooldown), `set_mp_team_after_revive` (the same
  without the cooldown check on the new lead, as official's revive path),
  `revived_share` (official `tryAddAvatarToTeamAfterUseReviveItem`'s share and
  lead), `restore_mp_team` (a kept co-op team put back unchecked, only in co-op),
  `selected_avatars` (the selected preset's own avatars, trials left out), `team_product_avatars`
  (official `getMyAvatarGuidSetForTeamProduct`: the own field avatars, the selected preset's too
  outside co-op; team friendship and avatar exp go to them) and
  `share_grown_field` (a field a co-op leave grew back becomes the co-op share),
  `write_active` (the mode's list led by its lead; for
  a preset official `getAvatarTeamWithTempAvatar`: the preset less avatars a trial stands in for,
  then the trial avatars; a lock or co-op list with no avatar left falls back to it; a new
  current avatar raises `CurrentAvatarChanged`), `place_active` (the same write without the
  event, for the death swap and the scene entry),
  `write_active_without` (a removed lead's `last_current` moved to the new lead), `set_lead`
  (official `changeCurAvatar`, the preset's `last_current` untouched in co-op and by a dungeon's
  lent trial, which official's temp set never holds; in co-op a held lock listing the avatar
  takes the lead too), `lead_with`
  (official `syncCurAvatarTeamToSceneTeam`: in co-op the selected team and its trials replace
  `MpTeam`), `set_dungeon_team` (`DungeonTeam`, the field team of a dungeon's checkpoint, which goes
  with the dungeon's scene), the `Spawned` cleanup of preset guids and the official team fallbacks.
- `counters.rs`: `TeamCounterAvatars` (the moon phase avatars by feature tag 2001, the
  Hexenzirkel passives by topic, inserted by `insert_lists` when the pack has the ability area),
  `counter_levels` and `notify_counters` (`TeamMoonPhaseChangeNotify` and
  `TeamHexenzirkelChangeNotify`, the Hexenzirkel level in the info's first count), which returns the
  `TeamCounters` it told: the Hexenzirkel level, at most 2, and the `MoonPhase`, the party's own or
  the Damselette's under a working `Blessing`.
- `facts.rs`: `WorldFacts` (written per player by the seam, read here) and `FieldAvatars`.
- `lock.rs`: `QuestTeamLock` (unsaved, as official), `lock_avatar_ids` (official
  `lockTeamAvatarByQuest`: formal or stronger trial avatar per id, else the born avatar), its own
  lead, `lock_guids` (in co-op it also becomes the share, as official writes the scene team),
  `unlock` (official `unlockTeamAvatarByQuest`: the first team avatar the lead may switch to
  leads, through `lead_with`, in co-op too; with none the lock stays the share),
  `unlock_to_former_lead` (who led before the lock leads, or the first living avatar),
  `unlock_without_sync` (the lock dropped alone and the share it replaced put back, for the
  seam's candidate team stand-in), `is_locked`. A lock or unlock drops a scene's
  `SpecifiedTeam`, as official replaces the scene team at once.
- `mod.rs`: `register`, `TeamId`, `TeamPreset` (with its name), `Teams`, `TeamLimits` (the
  preset's `[game.player.teams]`), `TeamRules` (those limits with the 7.2
  `CONST_VALUE_CHANGE_AVATAR_CD` and `CONST_VALUE_TEAMNAME_MAX_LENGTH`), `init_first_team`.
- `persist.rs`: `TEAMS`, the `player-core/teams` entry, preset names and backup order included.
- `presets.rs`: The official team requests past the scene checks: `set_up_team` (a leading
  trial avatar may stay current), `takes_new_avatar` and `append_to_current` (official
  `addAvatar`'s `enter_saved_team`, none under a quest lock, the lead kept), `choose_team`,
  `change_avatar` (with the switch cooldown in `LastAvatarChange`), `replace_current` (official
  `replaceWithAliveAvatar`'s switch, no cooldown and no life check), `rename` (official
  `checkStrUtf8Len` on the trimmed name), `move_team` (the party setup list's drag), `add_backup` and `del_backup` (backup ids 5 to 20,
  each change sends `AvatarTeamAllDataNotify` with the current team id); the team notifies carry
  the trial avatars' `temp_avatar_guid_list`.
- `resonance.rs`: `active_resonances` (official `getSatisfiedTeamResonances`), `TeamResonances`
  and `rebuild`, which grants each active row's open config and abilities to the formal field
  avatars under `AbilitySource::TeamResonance` (trial avatars neither count nor get one) and
  rewrites their scene info, then asks for one more react pass, in which world-scene resends the
  scene team when react ran it; it runs when `FieldAvatars` or a field avatar's depot or promote
  level changes, and from the game seam before every team change's scene team update (step 4,
  `grow_field`, `leave_world`, the init burst). No `TeamResonanceChangeNotify`, 7.2 lacks its
  lists.
- `specified.rs`: `SpecifiedTeam` (unsaved), `specified_avatars` (official `initEnterSceneAvatar`'s
  `specified_avatar_list` pick: each listed id's formal avatar in list order, cut to
  `max_specified_avatar_num`), `set_specified` (the pick leads `ActiveTeam` as
  `TeamMode::Specified`, over a quest lock held at entry; a later lock or unlock drops it; none
  owned drops the list), `set_scene_team` (official `setSceneTeamAndAddToScene` for held guids,
  trials included; empty drops it), `set_scene_team_led` (the same with a named lead),
  `set_entry_team` (`set_scene_team` without `CurrentAvatarChanged`, for official
  `initEnterSceneAvatar` and `initEnterDungeonAvatar`), `may_enter` (official `beginEnterScene`: a listed scene needs one owned), `enter_scene`
  (world-scene's `joining` hook: the entered scene row's list, before the field is placed),
  `is_specified`.
- `talents.rs`: `rebuild` (official `TalentComp::onSceneTeamChange`): each field avatar's team
  proud skills (`isTeamTalent`) granted to the same player's other field avatars under
  `AbilitySource::TeamTalent`, run with the resonance; a change rebuilds the mate's `Talent`
  source and scene info, sends `ProudSkillExtraLevelNotify` for each skill a team
  `AddTalentExtraLevel` moved, and asks for one more react pass.
