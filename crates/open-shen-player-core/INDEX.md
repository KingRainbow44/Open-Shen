# Index of `open-shen-player-core/`

The player side's core logic crate: the player entity's own components, its props and profile,
the shared `PlayerEvent` and the player-to-world intents.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.player_core`.
- `proto/save.proto`: Save messages `BasicCompBin`, `ProfileBin`, `ContentAuditBin`,
  `ResinRecordBin`, `AvatarCompBin`, `AvatarBin` (its weapon and artifact guids), `SkillCdBin`,
  `AvatarRenameBin` with `AvatarRenameAuditBin`, `RenameCooldownBin`,
  `EquipAffixCdBin`, `DepotBin`, `TrialAvatarBin` (trial id, grant and granting sub quest only),
  `ItemCompBin`, `DeleteBatchesBin`, `ItemLimitRecordBin`, `ItemLimitCountBin`,
  `DropCountsBin`, `ActivityDropCountsBin`, `GuaranteeDepotBin`, `MainPropGuaranteeBin`, `StackBin`,
  `WeaponBin`,
  `ReliquaryBin`, `TeamCompBin`, `TeamPresetBin`, `SceneProgressCompBin`, `ScenePointsBin`,
  `MapMarkBin`, `DungeonRecordsCompBin` (with `SerialBossChestBin`);
  pinned by `proto/schema.lock`.
- `src/avatar/`: The `player-core/avatars` part, indexed in `src/avatar/INDEX.md`.
- `src/basic/`: The `player-core/basic` part, indexed in `src/basic/INDEX.md`.
- `src/commands/`: The plugin's admin commands, `commands` and `register`: `artifact give`
  (`artifact.rs`), `avatar add|level|skill`, `talent unlock` (`avatar.rs`), `chatban`, `relog`
  (`moderation.rs`), `lockpoint`, `openstate`, `daily refresh` (`progress.rs`).
- `src/dungeon_records/`: The `player-core/dungeon-records` part, indexed in
  `src/dungeon_records/INDEX.md`.
- `src/equip/`: Wearing weapons and artifacts, indexed in `src/equip/INDEX.md`.
- `src/event.rs`: `PlayerEvent`, `PlayerEventKind` (basic, `ItemsObtained`, `ItemsLost`,
  `AvatarObtained`, `AvatarLevelUp`, `AvatarPromoted`, `WeaponUpgraded`, `WeaponPromoted`,
  `WeaponRefined`, `RelicUpgraded`, `SkillUpgraded`, `TalentUnlocked`, `FetterLevelUp`,
  `ExpeditionStarted`,
  `EquipChanged`, `CurrentAvatarChanged` (official `changeCurAvatar`),
  `PointUnlocked`, `AreaUnlocked`, `SceneUnlocked`, `SceneLocked`, `MapLayersChanged`,
  `ForceChanged`,
  `GadgetChainLevelChanged`, `DungeonFinished`, `MonsterSeen` and `LoggedIn`),
  `ProfileField`, `emit_player`.
- `src/intent.rs`: Shared intents `TransferPlayer`, `HealAvatar`, `AddAvatarEnergy`,
  `ReviveAvatar`, `AddServerBuff`, `DelServerBuff`, `UseGainedItem`, `RequestSave`, `SubmitAudit`,
  `SubmitRenameAudit`, `SendMail`, `SendKeyedMail` (appended under a caller's dedup key),
  `SendOverflowMail`, `EnterDungeon`, and the `OutgoingMail` shape.
- `src/item/`: The `player-core/items` part, indexed in `src/item/INDEX.md`.
- `src/lib.rs`: `PLUGIN`.
- `src/proto.rs`: Generated `open_shen.player_core` messages and the lock test.
- `src/scene_progress/`: The `player-core/scene-progress` part, indexed in
  `src/scene_progress/INDEX.md`.
- `src/team/`: The `player-core/teams` part, indexed in `src/team/INDEX.md`.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every item a `解谜低级蒙德` chest can
  drop, at every level up to its top row, classifies, artifacts among them; every Hexenzirkel
  avatar waits on a quest for its counted passive; the 7.2 elementless
  traveler depots grant their normal attack ability; the Amber, Kaeya and Lisa cards classify
  and name their avatars; every 7.2 weapon skin item classifies as used on gain and names known
  skins; all 25 7.2 trace effect items classify as used on gain and unlock their own trace
  effect; all 282 7.2 books classify as used on gain.
