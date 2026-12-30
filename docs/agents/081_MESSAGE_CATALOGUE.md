# Human - High Level Summary

After every milestone above, one last multi-agent step: a systematic, component-by-component
analysis of which messages the server uses, built into one master artifact that later agents read
to recover any message from the client. Split the workspace by component (each server binary,
crate and feature), one agent per component, each listing every message its code sends, handles
or forwards: name, direction, the 7.2 cmd id and the fields it reads or writes, whether each is
mapped in `crates/open-shen-proto/v72`, and how it was recovered (or what blocks it). Two
adversarial reviewers check each component's list against the code, then a separate agent merges
the lists into the artifact and a final reviewer checks it against the protocol crate for gaps.
The artifact also names the recovery method per message (cmd id getter, writer tags, sender
match against an older client, logged packets) so the next recovery is mechanical.

---

# Agent - Message Catalogue

Every client message the server code sends, handles or forwards, component by component, refreshed against `main` with the protocol submodule at `effe852`. 1418 rows over 1340 distinct messages: 1183 mapped, 32 partial, 125 missing for 7.2.

## How to use

Find the message in the [Message index](#message-index), then read its row in each component listed. A component marked "(named)" only names the message (a test, a comment, a helper in another crate); the row lives with the component that builds or handles it.

Columns:

- **Message**: the base name (`crates/open-shen-proto/base/proto`).
- **Dir**: `C->S` the component handles a client request or notify; `S->C` it builds and sends it (a Where reading "via" means another crate's helper builds it on this component's call); `both` it reads a client notify and re-sends it whole to other players.
- **7.2 cmd**: the id in `crates/open-shen-proto/v72/proto` (its `// CmdId: N` line), or `none`.
- **Fields used**: base field names the code reads (C->S) or writes (S->C). `*` marks a field the v72 message does not map: the 7.2 client never sends or sees it. On a `missing` row every used field is starred, since no 7.2 id carries it. A parenthesis names nested fields as `Type: field, field*`.
- **7.2 state**: `mapped` (id and every used field mapped), `partial` (id mapped, a used field or a listed nested field not), `missing` (no 7.2 id). A message in several components counts in the distinct totals under its worst state.
- **Recovery / blocker**: for `mapped` and `partial`, how the id and each group of used fields were recovered; for the unmapped part and for `missing`, what blocks it, with any 077 or 079 entry and plan numbers.
- **Where**: file and function, relative to the component folder named under its heading.

Recovery methods. They were derived from the removed v72 generator's `overrides.json` (each entry's `source` and `how`) and from its own pairing; a message or field without an override entry was paired by the generator from the dump.

- `cmd id getter`: the 7.2 client class's cmd id getter (or the client's dispatch case for it) returns the id.
- `writer tags`: the 7.2 client's writer or reader for the class puts the field under that tag, or unmasks it with the field's mask.
- `sender match against an older client`: the 7.2 sender, handler or page matches an older client's one for the named message (2.8, 6.7, 7.0 or 7.1).
- `dump name`: the 7.2 dump names the message or field, or the field carries the same obfuscated name as a named field elsewhere.
- `AstaPS`: AstaPS's 7.2 table gives the same id or field number.
- `logged packets`: read from 7.2 packets the server logged.
- `field shape`: settled by type, position or elimination, or by how the client's handler uses the value.
- `(likely)`: the recovery record itself says likely.

Recovering the next message mechanically:

1. Look the base name up in the dump (`dump name`): a 7.2 type paired by name gives the id and named fields; the comparer does this on its own.
2. For a missing id, find the 7.2 client class whose shape fits and read its cmd id getter; confirm through its sender, compared with an older client's sender of the named message.
3. For an unmapped field, read the class's writer (requests) or reader (replies and notifies) for the tag, then settle same-typed fields by shape or handler use.
4. Where static reading is ambiguous, log the packet from a 7.2 client and decode it.
5. Record the result as a pin in `v72/raw/nameTranslation.txt` (a mask in `v72/mask.json`, a type the dump lacks in `v72/extra.proto`), regenerate `v72/proto` with `scripts/local-ci.ts v72`, and update the row here.

## Summary

| Component | Messages | Mapped | Partial | Missing |
|---|---|---|---|---|
| [open-shen-game](#open-shen-game) | 247 | 234 | 6 | 7 |
| [open-shen-player-core](#open-shen-player-core) | 146 | 139 | 7 | 0 |
| [open-shen-player-watcher](#open-shen-player-watcher) | 13 | 13 | 0 | 0 |
| [open-shen-ecs](#open-shen-ecs) | 0 | 0 | 0 | 0 |
| [open-shen-bootstrap](#open-shen-bootstrap) | 0 | 0 | 0 | 0 |
| [open-shen-crypto](#open-shen-crypto) | 0 | 0 | 0 | 0 |
| [open-shen-transport](#open-shen-transport) | 0 | 0 | 0 | 0 |
| [open-shen-gate](#open-shen-gate) | 10 | 9 | 1 | 0 |
| [open-shen-node](#open-shen-node) | 0 | 0 | 0 | 0 |
| [open-shen-multi](#open-shen-multi) | 6 | 4 | 2 | 0 |
| [open-shen-protobuf-compiler](#open-shen-protobuf-compiler) | 0 | 0 | 0 | 0 |
| [open-shen-protobuf-fixtures](#open-shen-protobuf-fixtures) | 0 | 0 | 0 | 0 |
| [open-shen-resources](#open-shen-resources) | 0 | 0 | 0 | 0 |
| [open-shen-feature-activity](#open-shen-feature-activity) | 137 | 35 | 3 | 99 |
| [open-shen-script-feature-activity](#open-shen-script-feature-activity) | 7 | 5 | 1 | 1 |
| [open-shen-player-quest](#open-shen-player-quest) | 88 | 85 | 2 | 1 |
| [open-shen-script](#open-shen-script) | 14 | 14 | 0 | 0 |
| [open-shen-script-feature-exploration](#open-shen-script-feature-exploration) | 3 | 3 | 0 | 0 |
| [open-shen-script-feature-widget](#open-shen-script-feature-widget) | 0 | 0 | 0 | 0 |
| [open-shen-script-player-quest](#open-shen-script-player-quest) | 0 | 0 | 0 | 0 |
| [open-shen-script-world-ability](#open-shen-script-world-ability) | 0 | 0 | 0 | 0 |
| [open-shen-script-world-gadget](#open-shen-script-world-gadget) | 2 | 2 | 0 | 0 |
| [open-shen-script-world-play](#open-shen-script-world-play) | 0 | 0 | 0 | 0 |
| [open-shen-world-scene](#open-shen-world-scene) | 59 | 59 | 0 | 0 |
| [open-shen-world-group](#open-shen-world-group) | 11 | 11 | 0 | 0 |
| [open-shen-world-gadget](#open-shen-world-gadget) | 34 | 33 | 1 | 0 |
| [open-shen-world-ability](#open-shen-world-ability) | 12 | 11 | 1 | 0 |
| [open-shen-world-combat](#open-shen-world-combat) | 39 | 39 | 0 | 0 |
| [open-shen-world-dungeon](#open-shen-world-dungeon) | 45 | 44 | 1 | 0 |
| [open-shen-world-play](#open-shen-world-play) | 23 | 16 | 0 | 7 |
| [open-shen-world-home](#open-shen-world-home) | 47 | 47 | 0 | 0 |
| [open-shen-feature-home](#open-shen-feature-home) | 69 | 69 | 0 | 0 |
| [open-shen-feature-tower](#open-shen-feature-tower) | 17 | 17 | 0 | 0 |
| [open-shen-feature-exploration](#open-shen-feature-exploration) | 86 | 83 | 3 | 0 |
| [open-shen-feature-craft](#open-shen-feature-craft) | 34 | 33 | 1 | 0 |
| [open-shen-feature-achievement](#open-shen-feature-achievement) | 14 | 13 | 1 | 0 |
| [open-shen-feature-gacha](#open-shen-feature-gacha) | 10 | 10 | 0 | 0 |
| [open-shen-feature-gcg](#open-shen-feature-gcg) | 66 | 64 | 1 | 1 |
| [open-shen-feature-mail](#open-shen-feature-mail) | 12 | 11 | 1 | 0 |
| [open-shen-feature-match](#open-shen-feature-match) | 37 | 31 | 5 | 1 |
| [open-shen-feature-shop](#open-shen-feature-shop) | 34 | 34 | 0 | 0 |
| [open-shen-feature-social](#open-shen-feature-social) | 48 | 48 | 0 | 0 |
| [open-shen-feature-ugc](#open-shen-feature-ugc) | 14 | 4 | 1 | 9 |
| [open-shen-feature-widget](#open-shen-feature-widget) | 34 | 32 | 2 | 0 |
| **All rows** | 1418 | 1252 | 40 | 126 |
| **Distinct messages** | 1340 | 1181 | 34 | 125 |

## open-shen-game

Folder `src/open-shen-game`. The game server: the seam handlers that join the plugin crates, login, co-op, multi forwarding and the console. A row marked "via" is built by another crate's helper that the game calls; its fields are that helper's. The login burst and scene entry are catalogued under player-core and world-scene, the social pushes the game forwards under feature-social, and the notifies its exploration calls trigger under feature-exploration.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `SetUpAvatarTeamReq` | C->S | 28691 | avatar_team_guid_list, cur_avatar_guid, team_id | mapped | id and fields: dump name | src/seam/avatar/team.rs `set_up_avatar_team` |
| `SetUpAvatarTeamRsp` | S->C | 4254 | avatar_team_guid_list, cur_avatar_guid, team_id, retcode | mapped | id and fields: dump name | src/seam/avatar/team.rs `set_up_avatar_team` |
| `ChooseCurAvatarTeamReq` | C->S | 28798 | team_id | mapped | id and fields: dump name | src/seam/avatar/team.rs `choose_cur_avatar_team` |
| `ChooseCurAvatarTeamRsp` | S->C | 8831 | cur_team_id, retcode | mapped | id and fields: dump name | src/seam/avatar/team.rs `choose_cur_avatar_team` |
| `ChangeAvatarReq` | C->S | 4204 | guid, skill_id | mapped | id: cmd id getter, AstaPS; fields: AstaPS, field shape (guid); dump name, AstaPS, field shape (skill_id) | src/seam/avatar/team.rs `change_avatar_req` |
| `ChangeAvatarRsp` | S->C | 23219 | cur_guid, skill_id, retcode | mapped | id and fields: dump name | src/seam/avatar/team.rs `change_avatar_req` |
| `AddBackupAvatarTeamReq` | C->S | 29601 | none | mapped | id: cmd id getter | src/seam/avatar/team.rs `add_backup_avatar_team` |
| `AddBackupAvatarTeamRsp` | S->C | 25919 | retcode | mapped | id: cmd id getter, AstaPS; fields: writer tags, field shape (retcode) | src/seam/avatar/team.rs `add_backup_avatar_team` |
| `DelBackupAvatarTeamReq` | C->S | 2864 | backup_avatar_team_id | mapped | id and fields: dump name | src/seam/avatar/team.rs `del_backup_avatar_team` |
| `DelBackupAvatarTeamRsp` | S->C | 25323 | backup_avatar_team_id, retcode | mapped | id and fields: dump name | src/seam/avatar/team.rs `del_backup_avatar_team` |
| `ChangeTeamNameReq` | C->S | 6665 | team_id, team_name | mapped | id and fields: dump name | src/seam/avatar/team.rs `change_team_name` |
| `ChangeTeamNameRsp` | S->C | 27798 | team_id, team_name, retcode | mapped | id and fields: dump name | src/seam/avatar/team.rs `change_team_name` |
| `ChangeMpTeamAvatarReq` | C->S | 9772 | avatar_guid_list, cur_avatar_guid | mapped | id and fields: dump name | src/seam/avatar/team.rs `change_mp_team_avatar` |
| `ChangeMpTeamAvatarRsp` | S->C | 24314 | avatar_guid_list, cur_avatar_guid, retcode | mapped | id and fields: dump name | src/seam/avatar/team.rs `change_mp_team_avatar` |
| `WearEquipReq` | C->S | 126 | avatar_guid, equip_guid | mapped | id and fields: dump name | src/seam/avatar/equip.rs `wear_equip`, `try_wear` |
| `WearEquipRsp` | S->C | 2481 | avatar_guid, retcode | mapped | id and fields: dump name | src/seam/avatar/equip.rs `wear_equip`, `try_wear` |
| `TakeoffEquipReq` | C->S | 28818 | avatar_guid, slot | mapped | id and fields: dump name | src/seam/avatar/equip.rs `takeoff_equip`, `try_takeoff` |
| `TakeoffEquipRsp` | S->C | 5674 | avatar_guid, slot, retcode | mapped | id and fields: dump name | src/seam/avatar/equip.rs `takeoff_equip`, `try_takeoff` |
| `AvatarUpgradeReq` | C->S | 25279 | avatar_guid, item_param_list, item_id*, count* | partial | id: cmd id getter, AstaPS; fields: writer tags, dump name, AstaPS, field shape (avatar_guid); writer tags, AstaPS, field shape (item_param_list); not mapped: item_id, count; the 7.2 client sends `item_param_list` only | src/seam/avatar/equip.rs `avatar_upgrade`, `upgrade_items` |
| `AvatarUpgradeRsp` | S->C | 29443 | avatar_guid, old_level, cur_level, old_fight_prop_map*, cur_fight_prop_map*, retcode | partial | id: dump name; fields: dump name (avatar_guid, retcode); AstaPS (old_level, cur_level); not mapped: old_fight_prop_map, cur_fight_prop_map, which 7.2's reply does not have | src/seam/avatar/equip.rs `avatar_upgrade` |
| `AvatarEquipChangeNotify` | S->C | 5724 | avatar_guid, equip_type, item_id, equip_guid, weapon, reliquary | mapped | id: dump name; fields: dump name (avatar_guid, equip_guid, weapon, reliquary); field shape (equip_type, item_id) | src/seam/avatar/equip.rs `send_equip_change`; built by player-core `equip_change_notify`, the seam patches `weapon.entity_id` |
| `WeaponUpgradeReq` | C->S | 5955 | none | mapped | id: cmd id getter, AstaPS | src/seam/avatar/item.rs `weapon_upgrade`; fields read by player-core `on_weapon_upgrade` |
| `WeaponUpgradeRsp` | S->C | 26830 | retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `weapon_upgrade`; the rest built by player-core |
| `CalcWeaponUpgradeReturnItemsReq` | C->S | 20346 | none | mapped | id: cmd id getter, AstaPS | src/seam/avatar/item.rs `calc_return_items`; fields read by player-core `on_calc_return_items` |
| `CalcWeaponUpgradeReturnItemsRsp` | S->C | 104 | retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `calc_return_items`; the rest built by player-core |
| `WeaponPromoteReq` | C->S | 2437 | none | mapped | id: dump name | src/seam/avatar/item.rs `weapon_promote`; fields read by player-core `on_weapon_promote` |
| `WeaponPromoteRsp` | S->C | 26301 | retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `weapon_promote`; the rest built by player-core |
| `WeaponAwakenReq` | C->S | 21900 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | src/seam/avatar/item.rs `weapon_awaken`; fields read by player-core `on_weapon_awaken` |
| `WeaponAwakenRsp` | S->C | 6841 | retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `weapon_awaken`; the rest built by player-core |
| `ReliquaryUpgradeReq` | C->S | 27964 | none | mapped | id: cmd id getter, AstaPS | src/seam/avatar/item.rs `reliquary_upgrade`; fields read by player-core `on_reliquary_upgrade` |
| `ReliquaryUpgradeRsp` | S->C | 26976 | retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `reliquary_upgrade`; the rest built by player-core |
| `SetEquipLockStateReq` | C->S | 27421 | target_equip_guid, is_locked | mapped | id and fields: dump name | src/seam/avatar/item.rs `set_equip_lock_state` |
| `SetEquipLockStateRsp` | S->C | 28792 | target_equip_guid, is_locked, retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `set_equip_lock_state` |
| `UseItemReq` | C->S | 2122 | guid, target_guid, count, option_idx | mapped | id and fields: dump name | src/seam/avatar/item.rs `use_item` |
| `UseItemRsp` | S->C | 24995 | guid, target_guid, option_idx, item_id, retcode | mapped | id and fields: dump name | src/seam/avatar/item.rs `use_item` |
| `PathfindingEnterSceneReq` | C->S | 2375 | none | mapped | id: cmd id getter, sender match against an older client | src/seam/scene/pathfinding.rs `pathfinding_enter_scene` |
| `PathfindingEnterSceneRsp` | S->C | 2340 | retcode | mapped | id and fields: dump name | src/seam/scene/pathfinding.rs `pathfinding_enter_scene` |
| `QueryPathReq` | C->S | 2302 | query_id, query_type, source_pos, destination_pos | mapped | id and fields: dump name | src/seam/scene/pathfinding.rs `query_path`, `straight_query_path` |
| `QueryPathRsp` | S->C | 2377 | query_id, corners, query_status, retcode | mapped | id and fields: dump name | src/seam/scene/pathfinding.rs `straight_query_path` |
| `ToTheMoonEnterSceneReq` | C->S | 6191 | none | mapped | id: cmd id getter, sender match against an older client | src/seam/scene/pathfinding.rs `to_the_moon_enter_scene` |
| `ToTheMoonEnterSceneRsp` | S->C | 6179 | retcode | mapped | id and fields: dump name | src/seam/scene/pathfinding.rs `to_the_moon_enter_scene` |
| `ToTheMoonQueryPathReq` | C->S | 6111 | query_id, query_type, source_pos, destination_pos, destination_pos_list | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (query_id, query_type, source_pos); field shape (destination_pos); writer tags, field shape (destination_pos_list) | src/seam/scene/pathfinding.rs `to_the_moon_query_path`, `straight_to_the_moon_query_path` |
| `ToTheMoonQueryPathRsp` | S->C | 6156 | query_id, corners, query_status, retcode | mapped | id and fields: dump name | src/seam/scene/pathfinding.rs `straight_to_the_moon_query_path` |
| `AvatarDieAnimationEndReq` | C->S | 28357 | die_guid, skill_id | mapped | id and fields: dump name; the 7.2 client sends the dead avatar's entity id in `die_guid`, echoed as official | src/seam/avatar/revive.rs `avatar_die_animation_end` |
| `AvatarDieAnimationEndRsp` | S->C | 29820 | die_guid, skill_id, retcode | mapped | id and fields: dump name | src/seam/avatar/revive.rs `avatar_die_animation_end` |
| `WorldPlayerDieNotify` | S->C | 4889 | die_type, monster_id, gadget_id | mapped | id and fields: dump name | src/seam/avatar/revive.rs `all_dead` |
| `DungeonPlayerDieNotify` | S->C | 23481 | revive_count, wait_time, dungeon_id, die_type, murderer_entity_id* | partial | id: dump name; fields: dump name (revive_count, dungeon_id, die_type); AstaPS (wait_time); not mapped: murderer_entity_id | src/seam/avatar/revive.rs `dungeon_all_dead` via world-dungeon `on_all_dead` |
| `WorldPlayerReviveReq` | C->S | 21369 | none | mapped | id: cmd id getter, sender match against an older client | src/seam/avatar/revive.rs `world_player_revive` |
| `WorldPlayerReviveRsp` | S->C | 22826 | retcode | mapped | id and fields: dump name | src/seam/avatar/revive.rs `world_player_revive` |
| `UnlockTransPointReq` | C->S | 20494 | scene_id, point_id | mapped | id and fields: dump name | src/seam/scene/mod.rs `unlock_trans_point` |
| `UnlockTransPointRsp` | S->C | 6339 | retcode | mapped | id and fields: dump name | src/seam/scene/mod.rs `unlock_trans_point` |
| `SceneTransToPointReq` | C->S | 26942 | scene_id, point_id | mapped | id and fields: dump name | src/seam/scene/mod.rs `scene_trans_to_point` |
| `SceneTransToPointRsp` | S->C | 2443 | scene_id, point_id, retcode | mapped | id and fields: dump name | src/seam/scene/mod.rs `scene_trans_to_point` |
| `PersonalSceneJumpReq` | C->S | 21536 | point_id | mapped | id and fields: dump name | src/seam/scene/mod.rs `personal_scene_jump` |
| `PersonalSceneJumpRsp` | S->C | 2882 | dest_scene_id, dest_pos, retcode | mapped | id and fields: dump name | src/seam/scene/mod.rs `personal_scene_jump` |
| `GetScenePointReq` | C->S | 2720 | scene_id, belong_uid | mapped | id and fields: dump name | src/seam/scene/mod.rs `get_scene_point` |
| `GetScenePointRsp` | S->C | 28627 | scene_id, retcode, belong_uid, unlocked_point_list, locked_point_list, unlock_area_list, hide_point_list, unhide_point_list, group_unlimit_point_list | mapped | id: dump name; fields: dump name (scene_id, retcode, belong_uid); writer tags (unlocked_point_list); writer tags, dump name, field shape (locked_point_list); AstaPS (unlock_area_list, group_unlimit_point_list); writer tags, dump name (hide_point_list, unhide_point_list) | src/seam/scene/mod.rs `get_scene_point`; lists filled by player-core `fill_scene_point_rsp` |
| `GetSceneAreaReq` | C->S | 8758 | scene_id, belong_uid | mapped | id and fields: dump name | src/seam/scene/mod.rs `get_scene_area` |
| `GetSceneAreaRsp` | S->C | 4256 | scene_id, retcode, area_id_list, city_info_list | mapped | id and fields: dump name | src/seam/scene/mod.rs `get_scene_area`; lists filled by player-core and feature-exploration `fill_scene_area_rsp` |
| `GetMapAreaReq` | C->S | 29480 | none | mapped | id: cmd id getter, AstaPS | src/seam/scene/mod.rs `get_map_area` |
| `GetMapAreaRsp` | S->C | 25820 | map_area_info_list | mapped | id and fields: dump name | src/seam/scene/mod.rs `get_map_area` |
| `CreateVehicleReq` | C->S | 24169 | scene_point_id, vehicle_id, pos, rot | mapped | id and fields: dump name | src/seam/scene/mod.rs `create_vehicle`, `spawn_vehicle` |
| `CreateVehicleRsp` | S->C | 8641 | retcode, vehicle_id, entity_id | mapped | id and fields: dump name | src/seam/scene/mod.rs `create_vehicle` |
| `AllMarkPointNotify` | S->C | 9998 | mark_list | mapped | id and fields: dump name | src/seam/scene/mod.rs `send_marks`; built by player-core `notify_all_marks` on each `SceneInitFinished` |
| `PlayerEnterDungeonReq` | C->S | 28317 | dungeon_id, point_id | mapped | id and fields: dump name | src/seam/dungeon/mod.rs `player_enter_dungeon` |
| `PlayerEnterDungeonRsp` | S->C | 20811 | dungeon_id, point_id, retcode | mapped | id and fields: dump name | src/seam/dungeon/mod.rs `player_enter_dungeon` |
| `DungeonCandidateTeamInfoNotify` | S->C | 6323 | dungeon_id, match_type, player_state_map, ready_player_uid, avatar_list | mapped | id and fields: dump name | src/seam/dungeon/mod.rs `candidate_team_changed` |
| `DungeonSettleNotify` | S->C | 26907 | dungeon_id, is_success, result, close_time, use_time, create_player_uid, fail_cond_list, tower_level_end_notify | mapped | id: dump name; fields: dump name (dungeon_id, is_success, close_time, use_time, fail_cond_list, tower_level_end_notify); AstaPS (result, create_player_uid) | src/seam/dungeon/mod.rs `settle_notify`, `dungeon_settled`; the tower detail comes from src/seam/dungeon/tower.rs `settle_detail` |
| `DungeonCandidateTeamDismissNotify` | S->C | 4876 | reason, player_uid | mapped | id and fields: dump name | src/save/mod.rs `leave` (on a disconnect) and `force_exit` call world-dungeon `enter::candidate::on_disconnect`, which builds it |
| `DungeonEntryInfoReq` | C->S | 23010 | scene_id, point_id | mapped | id and fields: logged packets | src/seam/dungeon/entry.rs `dungeon_entry_info` |
| `DungeonEntryInfoRsp` | S->C | 25586 | point_id, dungeon_entry_list, recommend_dungeon_id, retcode | mapped | id: dump name; fields: dump name (point_id, dungeon_entry_list, retcode); AstaPS (recommend_dungeon_id) | src/seam/dungeon/entry.rs `dungeon_entry_info` |
| `GetDailyDungeonEntryInfoReq` | C->S | 6912 | none | mapped | id: cmd id getter, sender match against an older client | src/seam/dungeon/entry.rs `daily_dungeon_entry_info` |
| `GetDailyDungeonEntryInfoRsp` | S->C | 27460 | daily_dungeon_info_list, retcode | mapped | id and fields: dump name | src/seam/dungeon/entry.rs `daily_dungeon_entry_info` |
| `StartEffigyChallengeReq` | C->S | none | challenge_id*, difficulty_id*, condition_id_list*, point_id* | missing | no 7.2 type paired with this name; plan 062 notes the client never sends it | src/seam/activity/dungeon.rs `start_effigy_challenge` |
| `StartEffigyChallengeRsp` | S->C | none | retcode*, challenge_id*, difficulty_id*, condition_id_list*, point_id* | missing | no 7.2 type paired with this name | src/seam/activity/dungeon.rs `start_effigy_challenge` |
| `EffigyChallengeV2EnterDungeonReq` | C->S | none | level_id*, challenge_mode_difficulty*, challenge_mode_skill_no* | missing | no 7.2 type paired with this name; plan 062 notes the client never sends it | src/seam/activity/dungeon.rs `effigy_challenge_v2_enter_dungeon` |
| `EffigyChallengeV2EnterDungeonRsp` | S->C | none | retcode*, level_id*, challenge_mode_difficulty*, challenge_mode_skill_no* | missing | no 7.2 type paired with this name | src/seam/activity/dungeon.rs `effigy_challenge_v2_enter_dungeon` |
| `ChannellerSlabEnterLoopDungeonReq` | C->S | none | dungeon_index*, difficulty_id*, condition_id_list*, point_id* | missing | no 7.2 type paired with this name; plan 062 notes the client never sends it | src/seam/activity/dungeon.rs `channeller_slab_enter_loop_dungeon` |
| `ChannellerSlabEnterLoopDungeonRsp` | S->C | none | retcode*, dungeon_index*, difficulty_id*, condition_id_list*, point_id* | missing | no 7.2 type paired with this name | src/seam/activity/dungeon.rs `channeller_slab_enter_loop_dungeon` |
| `CheckArenaChallengeLevelReq` | C->S | 21238 | arena_challenge_id, arena_challenge_level | mapped | 7.2-only base addition (command 1862); id: cmd id getter; fields: writer tags, dump name (the dump's obfuscated names for `ArenaChallengeMonsterLevel`'s id and level) | src/seam/activity/arena_challenge.rs `check_arena_challenge_level` |
| `CheckArenaChallengeLevelRsp` | S->C | 8517 | retcode, arena_challenge_id, arena_challenge_level | mapped | 7.2-only base addition (command 1863); id: cmd id getter; fields: dump name (the dump's obfuscated names for `ArenaChallengeMonsterLevel`'s id and level, and retcode's) | src/seam/activity/arena_challenge.rs `check_arena_challenge_level` |
| `EnterArenaChallengeLevelReq` | C->S | 1151 | arena_challenge_id, arena_challenge_level | mapped | 7.2-only base addition (command 1864); id: cmd id getter; fields: writer tags, dump name (the dump's obfuscated names for `ArenaChallengeMonsterLevel`'s id and level) | src/seam/activity/arena_challenge.rs `enter_arena_challenge_level` |
| `EnterArenaChallengeLevelRsp` | S->C | 28646 | retcode, arena_challenge_id, arena_challenge_level | mapped | 7.2-only base addition (command 1865); id: cmd id getter; fields: dump name (the dump's obfuscated names for `ArenaChallengeMonsterLevel`'s id and level, and retcode's) | src/seam/activity/arena_challenge.rs `enter_arena_challenge_level` |
| `StartFishingReq` | C->S | 28310 | rod_entity_id, fish_pool_id | mapped | id: cmd id getter, sender match against an older client; fields: dump name (fish_pool_id), field shape (rod_entity_id, the obfuscated name of `FishCastRodReq`'s; the client never fills it, so it reads 0) | src/seam/exploration/fishing.rs `start_fishing` |
| `FishCastRodReq` | C->S | 1654 | pos, bait_id, rod_id, rod_entity_id | mapped | id and pos: dump name; fields: writer tags, sender match against an older client (bait_id, rod_id, rod_entity_id) | src/seam/exploration/fishing.rs `cast_rod`, `cast` |
| `FishBattleEndRsp` | S->C | 2697 | reward_item_list, drop_item_list, talent_item_list, retcode, no_reward_reason, is_got_reward, battle_result | mapped | id and fields: dump name; drop_item_list and talent_item_list: writer tags, sender match against an older client (the handler's order and the extra mark on the talent items) | src/seam/exploration/fishing.rs `battle_end`, `grant_catch` |
| `ExitFishingReq` | C->S | 27833 | none | mapped | id: cmd id getter, sender match against an older client | src/seam/exploration/fishing.rs `exit_fishing` |
| `TowerEnterLevelReq` | C->S | 24552 | enter_point_id | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (enter_point_id) | src/seam/dungeon/tower.rs `tower_enter_level` |
| `TowerEnterLevelRsp` | S->C | 28131 | retcode, tower_buff_id_list, floor_id, level_index | mapped | id and fields: dump name | src/seam/dungeon/tower.rs `tower_enter_level`; the success reply is built by feature-tower `progress::enter_level` |
| `TowerLevelEndNotify` | S->C | 9862 | reward_item_list, finished_star_cond_list, is_success, continue_state, next_floor_id | mapped | id: dump name; fields: dump name (reward_item_list, finished_star_cond_list, is_success); writer tags (continue_state, next_floor_id) | src/seam/dungeon/tower.rs `settle_detail`; sent as `DungeonSettleNotify.detail`, built by feature-tower `on_dungeon_settled` |
| `GadgetInteractReq` | C->S | 1891 | gadget_entity_id, gadget_id, op_type, resin_cost_type, claim_times | mapped | id: dump name; fields: dump name (gadget_entity_id, op_type, resin_cost_type); writer tags (gadget_id); logged packets, writer tags (claim_times, the Open Shen name of the 7.2 double claim count at 1) | src/seam/interact.rs `gadget_interact` |
| `GadgetInteractRsp` | S->C | 20297 | gadget_entity_id, gadget_id, interact_type, op_type, retcode | mapped | id: dump name; fields: dump name (gadget_entity_id, interact_type, op_type, retcode); field shape (gadget_id) | src/seam/interact.rs `gadget_interact` |
| `DropHintNotify` | S->C | 24196 | position, item_id_list | mapped | id and fields: dump name | src/seam/interact.rs `send_drop_hints` |
| `StoreItemChangeNotify` | S->C | 7608 | item_list, store_type | mapped | id and fields: dump name | src/seam/interact.rs `flush_item_notifies` after chest, statue and pickup rewards (also src/seam/exploration/mod.rs `grant_bag_roll`, `bundle_reward_drop`; src/seam/monster_drop.rs `drop_for`); built by player-core |
| `ItemAddHintNotify` | S->C | 5662 | item_list, overflow_transformed_item_list, reason | mapped | id: dump name; fields: writer tags, field shape (item_list); writer tags (overflow_transformed_item_list); dump name (reason) | src/seam/interact.rs `flush_item_notifies` (also src/seam/exploration/mod.rs `grant_bag_roll`, `bundle_reward_drop`; src/seam/monster_drop.rs `drop_for`); built by player-core |
| `GetInvestigationMonsterReq` | C->S | 29386 | city_id_list, is_for_mark | mapped | id: cmd id getter, sender match against an older client; fields: field shape (city_id_list); writer tags, field shape (is_for_mark) | src/seam/exploration/mod.rs `on_get_investigation_monster` |
| `GetInvestigationMonsterRsp` | S->C | 22631 | monster_list, is_for_mark | mapped | id and fields: dump name | src/seam/exploration/mod.rs `on_get_investigation_monster` |
| `InvestigationMonsterUpdateNotify` | S->C | 26189 | investigation_monster | mapped | id and fields: dump name | src/seam/exploration/mod.rs `refresh_tracking` |
| `WorldAllRoutineTypeNotify` | S->C | 8889 | world_routine_type_list | mapped | id and fields: dump name | src/seam/exploration/mod.rs `player_joined_world`, `owner_scene_init_finished`; built by feature-exploration `open_world::routine::world_notify` |
| `WorldOwnerBlossomBriefInfoNotify` | S->C | 20409 | brief_info_list | mapped | id and fields: dump name | src/seam/exploration/mod.rs `player_joined_world`, `owner_scene_init_finished`; built by feature-exploration `open_world::blossom::world_notify` |
| `GroupLinkAllNotify` | S->C | 4929 | bundle_list | mapped | id and fields: dump name | src/seam/exploration/mod.rs `player_joined_world`; built by feature-exploration `open_world::group_link::world_notify` |
| `DeathZoneInfoNotify` | S->C | 6911 | death_zone_info_list | mapped | id and fields: dump name | src/seam/exploration/mod.rs `player_joined_world`, `death_zones_on_scene_init_finished`; built by feature-exploration `open_world::regional_play::death_zone::world_notify` |
| `HomeBasicInfoNotify` | S->C | 27499 | basic_info | mapped | id and fields: dump name | src/seam/home/mod.rs `notify_all_data`; src/seam/home/world.rs `entered_home_scene` via world-home `notify_basic_info`; src/seam/home/world.rs `on_update_arrangement` |
| `HomeAvatarRewardEventNotify` | S->C | 748 | reward_event, pending_list, is_event_trigger | mapped | id and fields: dump name | src/seam/home/world.rs `on_scene_init_finish` via feature-home `companion::notify_event_data` |
| `HomeComfortInfoNotify` | S->C | 24226 | module_info_list | mapped | id and fields: dump name | src/seam/home/mod.rs `notify_all_data`; src/seam/home/world.rs `entered_home_scene` via world-home `comfort::info_notify` |
| `PlayerWorldSceneInfoListNotify` | S->C | 29592 | info_list | mapped | id and fields: dump name | src/seam/home/mod.rs `scene_list_sent`; forwards the big world's notify into the loaded home |
| `HomeChangeModuleReq` | C->S | 21043 | target_module_id | mapped | id and fields: dump name | src/seam/home/world.rs `on_change_module` |
| `HomeChangeModuleRsp` | S->C | 6805 | target_module_id, retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_change_module` |
| `HomeUpdateArrangementInfoReq` | C->S | 26470 | scene_arrangement_info | mapped | id and fields: dump name | src/seam/home/world.rs `on_update_arrangement` |
| `HomeUpdateArrangementInfoRsp` | S->C | 4591 | retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_update_arrangement` |
| `HomeEditCustomFurnitureReq` | C->S | 2609 | custom_furniture_info | mapped | id and fields: dump name | src/seam/home/world.rs `on_edit_custom_furniture` |
| `HomeEditCustomFurnitureRsp` | S->C | 20274 | retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_edit_custom_furniture` |
| `HomeLimitedShopBuyGoodsReq` | C->S | 9309 | goods, buy_count | mapped | id and fields: dump name | src/seam/home/world.rs `on_buy_goods` |
| `HomeLimitedShopBuyGoodsRsp` | S->C | 20349 | goods, buy_count, goods_list, retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_buy_goods` |
| `HomeLimitedShopGoodsListReq` | C->S | 8208 | none | mapped | id: cmd id getter, sender match against an older client (6.7, the shop 1049 page) | src/seam/home/world.rs `on_goods_list` |
| `HomeLimitedShopGoodsListRsp` | S->C | 2917 | shop, retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_goods_list` |
| `HomePlantSeedReq` | C->S | 20900 | field_guid, index, seed_id_list | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (field_guid, index); field shape (seed_id_list) | src/seam/home/world.rs `on_plant_seed` |
| `HomePlantSeedRsp` | S->C | 25392 | retcode | mapped | id: cmd id getter, sender match against an older client (6.7 planting dialog handler); fields: writer tags (retcode) | src/seam/home/world.rs `on_plant_seed` |
| `HomeSceneInitFinishReq` | C->S | 9118 | none | mapped | cmd id getter (the fieldless class the home module sends from its scene init; logged sessions send an empty 9118 after every home `SceneInitFinishReq`) | src/seam/home/world.rs `on_scene_init_finish` |
| `HomeSceneInitFinishRsp` | S->C | 2648 | retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_scene_init_finish` |
| `HomePlantInfoNotify` | S->C | 5720 | field_list | mapped | id and fields: dump name | src/seam/home/world.rs `on_scene_init_finish` via world-home `notify_after_init` |
| `HomeCustomFurnitureInfoNotify` | S->C | 22966 | custom_furniture_info_list | mapped | id and fields: dump name | src/seam/home/world.rs `on_scene_init_finish` via world-home `notify_after_init` |
| `HomePictureFrameInfoNotify` | S->C | 3761 | picture_frame_info_list | mapped | id and fields: dump name | src/seam/home/world.rs `on_scene_init_finish` via world-home `notify_after_init` |
| `HomePlantFieldNotify` | S->C | 6600 | field | mapped | id and fields: dump name | src/seam/home/world.rs `on_plant_seed` via world-home `notify_field` |
| `QuickUseWidgetReq` | C->S | 9655 | location_info, creator_info | mapped | id and fields: dump name | src/seam/widget/mod.rs `on_quick_use`, `quick_use_location`; the rest read by feature-widget `check_quick_use` |
| `QuickUseWidgetRsp` | S->C | 27638 | material_id, retcode, detector_data, client_collector_data, client_detector_result | mapped | id and fields: dump name (client_detector_result's success: the detector's use callback) | src/seam/widget/mod.rs `on_quick_use` |
| `WidgetCoolDownNotify` | S->C | 6894 | group_cool_down_data_list | mapped | id: dump name; fields: AstaPS (group_cool_down_data_list) | src/seam/widget/mod.rs `on_quick_use`, `on_do_bag` via feature-widget `cooldown::start_and_notify` |
| `WidgetDoBagReq` | C->S | 8050 | location_info, widget_creator_info, material_id | mapped | id and fields: dump name | src/seam/widget/mod.rs `on_do_bag`, `bag_location`; the rest read by feature-widget `check_bag_use` |
| `WidgetDoBagRsp` | S->C | 5379 | retcode | mapped | id and fields: dump name | src/seam/widget/mod.rs `on_do_bag` |
| `UseWidgetCreateGadgetReq` | C->S | 361 | material_id, pos, rot | mapped | id and fields: dump name | src/seam/widget/mod.rs `on_create_gadget` |
| `UseWidgetCreateGadgetRsp` | S->C | 8019 | retcode, material_id | mapped | id and fields: dump name | src/seam/widget/mod.rs `on_create_gadget` |
| `AnchorPointOpReq` | C->S | 27029 | anchor_point_id, anchor_point_op_type | mapped | id: cmd id getter, AstaPS; fields: writer tags (anchor_point_id, anchor_point_op_type) | src/seam/widget/mod.rs `on_anchor_point_op` |
| `AnchorPointOpRsp` | S->C | 3964 | anchor_point_id, anchor_point_op_type, retcode | mapped | id: dump name; fields: writer tags (anchor_point_id, anchor_point_op_type); dump name (retcode) | src/seam/widget/mod.rs `on_anchor_point_op` |
| `AnchorPointDataNotify` | S->C | 29928 | anchor_point_list, next_usable_time*, anchor_point_material_next_usable_time_list | partial | id: dump name; fields: dump name (anchor_point_list, the list `AllWidgetDataNotify` holds at 11; anchor_point_material_next_usable_time_list); not mapped: next_usable_time, which 7.2 replaces with the per-material list (plan 072) | src/seam/widget/mod.rs `on_anchor_point_op` via feature-widget `on_anchor_op` and `anchor::notify` |
| `WidgetCaptureAnimalReq` | C->S | 29287 | material_id, entity_id, pos | mapped | id and fields: dump name | src/seam/widget/capture/mod.rs `on_capture_animal` |
| `WidgetCaptureAnimalRsp` | S->C | 24436 | material_id, pos, entity_id, retcode | mapped | id and fields: dump name | src/seam/widget/capture/mod.rs `on_capture_animal` |
| `WidgetGadgetAllDataNotify` | S->C | 6583 | widget_gadget_data | mapped | id and fields: dump name | src/seam/widget/mod.rs `notify_all_gadget_data` |
| `WidgetGadgetDataNotify` | S->C | 22808 | widget_gadget_data | mapped | id and fields: dump name | src/seam/widget/mod.rs `notify_gadget_data` |
| `WidgetGadgetDestroyNotify` | S->C | 4046 | entity_id | mapped | id and fields: dump name | src/seam/widget/mod.rs `retract_entity` |
| `QuestCreateEntityReq` | C->S | 8659 | quest_id, parent_quest_id, entity, is_rewind | mapped | id and fields: dump name | src/seam/quest/entity.rs `create_entity` |
| `QuestCreateEntityRsp` | S->C | 3512 | quest_id, parent_quest_id, entity, entity_id, is_rewind, retcode | mapped | id and fields: dump name | src/seam/quest/entity.rs `create_entity` |
| `QuestDestroyEntityReq` | C->S | 9293 | scene_id, entity_id | mapped | id and fields: dump name | src/seam/quest/entity.rs `destroy_entity` |
| `QuestDestroyEntityRsp` | S->C | 20032 | scene_id, entity_id, retcode | mapped | id and fields: dump name | src/seam/quest/entity.rs `destroy_entity` |
| `QuestDestroyNpcReq` | C->S | 21951 | npc_id, parent_quest_id | mapped | id and fields: dump name | src/seam/quest/entity.rs `destroy_npc` |
| `QuestDestroyNpcRsp` | S->C | 3635 | npc_id, parent_quest_id, retcode | mapped | id and fields: dump name | src/seam/quest/entity.rs `destroy_npc` |
| `QuestTransmitReq` | C->S | 8227 | quest_id, point_id | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: dump name (quest_id, point_id) | src/seam/quest/transmit.rs `quest_transmit` |
| `QuestTransmitRsp` | S->C | 3380 | quest_id, point_id, retcode | mapped | id and fields: dump name | src/seam/quest/transmit.rs `quest_transmit` |
| `BackMyWorldReq` | C->S | 28289 | none | mapped | id: cmd id getter, sender match against an older client, logged packets | src/coop/leave.rs `on_back_my_world` |
| `BackMyWorldRsp` | S->C | 606 | retcode | mapped | id and fields: dump name | src/coop/leave.rs `on_back_my_world` |
| `ChangeWorldToSingleModeReq` | C->S | 6686 | none | mapped | id: cmd id getter, field shape (its sender waits out the reply's `quit_mp_valid_time`) | src/coop/leave.rs `on_change_world_to_single_mode` |
| `ChangeWorldToSingleModeRsp` | S->C | 20525 | retcode, quit_mp_valid_time | mapped | id and fields: dump name | src/coop/leave.rs `on_change_world_to_single_mode` |
| `SceneKickPlayerReq` | C->S | 21380 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, AstaPS, field shape (target_uid) | src/coop/leave.rs `on_scene_kick_player` |
| `SceneKickPlayerRsp` | S->C | 7699 | target_uid, retcode | mapped | id and fields: dump name | src/coop/leave.rs `on_scene_kick_player` |
| `SceneKickPlayerNotify` | S->C | 9299 | kicker_uid, target_uid | mapped | id and fields: dump name | src/coop/leave.rs `kick` |
| `PlayerQuitFromMpNotify` | S->C | 6906 | reason | mapped | id and fields: dump name | src/coop/leave.rs `quit`, `go_home`, `quit_now` |
| `ClientReconnectNotify` | S->C | 25625 | reason | mapped | id and fields: dump name | src/coop/leave.rs `quit_now`; src/commands/mod.rs `relog` sends it with no field set |
| `PlayerQuitFromHomeNotify` | S->C | 731 | reason | mapped | id and fields: dump name | src/coop/home/mod.rs `leave_home` |
| `TryEnterHomeRsp` | S->C | 21603 | retcode, target_uid, param_list | mapped | id and fields: dump name | src/coop/home/entry.rs `answer` |
| `GetWorldMpInfoReq` | C->S | 3966 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | src/coop/search.rs `on_world_info` |
| `GetWorldMpInfoRsp` | S->C | 5681 | is_in_mp_mode, quit_mp_valid_time | mapped | id and fields: dump name | src/coop/search.rs `on_world_info` |
| `GetOnlinePlayerInfoReq` | C->S | 22360 | target_uid, online_id, psn_id | mapped | id and fields: dump name | src/coop/search.rs `on_info`, `wanted` |
| `GetOnlinePlayerInfoRsp` | S->C | 8094 | target_uid, target_player_info, retcode | mapped | id and fields: dump name | src/coop/search.rs `info_rsp` |
| `GetOnlinePlayerListReq` | C->S | 22361 | none | mapped | id: cmd id getter, sender match against an older client | src/coop/search.rs `on_list` |
| `GetOnlinePlayerListRsp` | S->C | 24184 | player_info_list, retcode | mapped | id and fields: dump name | src/coop/search.rs `list_rsp` |
| `GetPlayerMpModeAvailabilityReq` | C->S | 3902 | none | mapped | id: cmd id getter, sender match against an older client | src/coop/apply/mod.rs `on_availability` |
| `GetPlayerMpModeAvailabilityRsp` | S->C | 21234 | mp_ret, param_list | mapped | id and fields: dump name | src/coop/apply/mod.rs `on_availability` |
| `JoinPlayerSceneReq` | C->S | 5840 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags (target_uid) | src/coop/apply/mod.rs `on_join_player_scene` |
| `JoinPlayerSceneRsp` | S->C | 5538 | retcode | mapped | id and fields: dump name | src/coop/apply/mod.rs `on_join_player_scene` (answers `JOIN_OTHER_WAIT` and defers the move) |
| `PlayerApplyEnterMpReq` | C->S | 9526 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (target_uid) | src/coop/apply/mod.rs `on_apply` |
| `PlayerApplyEnterMpRsp` | S->C | 28177 | target_uid, retcode | mapped | id and fields: dump name | src/coop/apply/mod.rs `on_apply` |
| `PlayerApplyEnterMpNotify` | S->C | 5948 | src_player_info | mapped | id and fields: dump name | src/coop/apply/mod.rs `on_apply`, `judge_apply` |
| `PlayerApplyEnterMpResultReq` | C->S | 4544 | apply_uid, is_agreed | mapped | id: cmd id getter, sender match against an older client; fields: writer tags (apply_uid, is_agreed) | src/coop/apply/mod.rs `on_apply_result` |
| `PlayerApplyEnterMpResultRsp` | S->C | 9447 | apply_uid, is_agreed, retcode | mapped | id and fields: dump name | src/coop/apply/mod.rs `on_apply_result` |
| `PlayerApplyEnterMpResultNotify` | S->C | 806 | target_uid, target_nickname, is_agreed, reason | mapped | id and fields: dump name | src/coop/apply/mod.rs `apply_result` |
| `PlayerPreEnterMpNotify` | S->C | 25817 | uid, nickname, state | mapped | id and fields: dump name | src/coop/admit.rs `pre_enter` |
| `WorldPlayerInfoNotify` | S->C | 20401 | player_info_list, player_uid_list | mapped | id and fields: dump name | src/coop/admit.rs `entered`; built by world-scene `notify_world_players` |
| `WorldDataNotify` | S->C | 7828 | world_prop_map | mapped | id and fields: dump name | src/coop/admit.rs `to_multi`, src/coop/leave.rs `quit_now`; built by world-scene `notify_mp_mode` |
| `PlayerChatReq` | C->S | 8841 | channel_id, chat_info | mapped | id and fields: dump name | src/coop/chat/world.rs `on_chat`, `chat` |
| `PlayerChatRsp` | S->C | 996 | retcode | mapped | id and fields: dump name | src/coop/chat/world.rs `on_chat` |
| `PlayerChatNotify` | S->C | 21635 | chat_info, channel_id | mapped | id and fields: dump name | src/coop/chat/mod.rs `world_line`, `hint`; src/coop/chat/world.rs `chat`; system hints from src/coop/admit.rs `deliver_lines`, `entered` and src/coop/leave.rs `left` |
| `PrivateChatNotify` | S->C | 28274 | chat_info | mapped | id and fields: dump name | src/frontend/chat.rs `on_contact_message` via feature-social `contact::reply` |
| `PlayerChatCDNotify` | S->C | 21023 | over_time | mapped | id and fields: dump name | src/coop/chat/world.rs `chat` |
| `PlayerPropNotify` | S->C | 22660 | prop_map | mapped | id and fields: dump name | src/coop/availability.rs, via player-core `set_prop_and_notify` for prop 10018 |
| `PlayerMatchAgreedResultNotify` | S->C | 23917 | target_uid, match_type, reason | mapped | id and fields: dump name | src/coop/apply/matchjoin.rs `join_host_world`, `answered`; built by feature-match `agreed_result` |
| `PlayerLoginReq` | C->S | 23172 | language_type, client_token* | partial | id and fields: dump name; not mapped: client_token, which the 7.2 client never sends; the gate fills it from the session's KCP token (b11de853e) and the other starred fields on the way to the game (009) | src/login/enter.rs `enter_world`, `rebind`; waited for in src/login/driver.rs `wait_for_request` |
| `PlayerLoginRsp` | S->C | 20835 | retcode, is_new_player, is_relogin, player_data_version, total_tick_time, is_transfer, target_uid, target_home_owner_uid, game_biz, client_data_version, client_silence_data_version, client_md5, client_silence_md5, client_version_suffix, client_silence_version_suffix, res_version_config, next_res_version_config, next_resource_url | mapped | id: dump name; fields: dump name (retcode, is_relogin, total_tick_time, target_uid, game_biz, client_data_version, client_silence_data_version, client_version_suffix, client_silence_version_suffix, res_version_config, next_res_version_config, next_resource_url; is_transfer and target_home_owner_uid by the obfuscated names they share with the request); AstaPS (client_md5, client_silence_md5); field shape (player_data_version; is_new_player, by elimination among the reply's small bools) | src/login/enter.rs `login_rsp`, `respond`; src/login/hotfix.rs `with_versions`; src/login/driver.rs refusal |
| `PingReq` | C->S | 26605 | seq, client_time, total_tick_time, ue_time | mapped | id: dump name; fields: AstaPS (seq, client_time); dump name (total_tick_time, ue_time) | src/login/ping.rs `on_ping` |
| `PingRsp` | S->C | 25763 | retcode, seq, client_time | mapped | id: dump name; fields: dump name (retcode); AstaPS (seq, client_time) | src/login/ping.rs `on_ping` |
| `PlayerSetLanguageReq` | C->S | 9823 | language_type | mapped | id and fields: dump name | src/login/language.rs `on_set_language` |
| `PlayerSetLanguageRsp` | S->C | 5892 | retcode | mapped | id and fields: dump name | src/login/language.rs `on_set_language` |
| `SetPlayerBornDataReq` | C->S | 8541 | avatar_id, nick_name | mapped | id and fields: dump name | src/login/born.rs `on_set_born_data` |
| `SetPlayerBornDataRsp` | S->C | 414 | retcode | mapped | id and fields: dump name | src/login/born.rs `answer` |
| `DoSetPlayerBornDataNotify` | S->C | 5008 | none | mapped | id: dump name | src/login/enter.rs `enter_or_await_born` |
| `JoinPlayerFailNotify` | S->C | 5129 | retcode | mapped | id and fields: dump name | src/login/enter.rs `join_fail` |
| `JoinHomeWorldFailNotify` | S->C | 23646 | target_uid, retcode | mapped | id and fields: dump name | src/login/enter.rs `join_fail` |
| `PlayerLogoutReq` | C->S | 22252 | none | mapped | id: dump name | src/save/mod.rs `on_logout`; no response |
| `PlayerForceExitReq` | C->S | 22134 | none | mapped | id: logged packets | src/save/mod.rs `on_force_exit` |
| `PlayerForceExitRsp` | S->C | 6417 | none | mapped | id: dump name | src/save/mod.rs `on_force_exit` (empty ack) |
| `ServerAnnounceNotify` | S->C | 2228 | announce_data_list | mapped | id and fields: dump name | src/admin/serve.rs `announce_notify`, `announce_to_all` |
| `GCGAskDuelRsp` | S->C | 27205 | retcode | mapped | id: cmd id getter; fields: dump name (retcode, by the name translation) | src/multi/gcg.rs `ask_answer` |
| `MailChangeNotify` | S->C | 1675 | mail_list | mapped | id and fields: dump name | src/multi/push.rs `deliver_mail`; built by feature-mail `reply::on_new_mail` |
| `ClientNewMailNotify` | S->C | 1412 | not_got_attachment_num*, not_read_num*, AABECKMMEAC | partial | id: dump name; fields: writer tags, field shape (AABECKMMEAC); not mapped: not_got_attachment_num, not_read_num; the 7.2 client draws the red dot from `AABECKMMEAC` alone | src/multi/push.rs `deliver_mail`; built by feature-mail `reply::on_new_mail` |
| `AddRandTaskInfoNotify` | S->C | 6579 | rand_task_id, pos | mapped | id and fields: dump name | src/seam/quest/rand_task.rs `notify_added` |
| `AvatarChangeElementTypeReq` | C->S | 9279 | scene_id, area_id | mapped | id and fields: dump name | src/seam/avatar/mod.rs `change_element_type` |
| `DungeonEntryToBeExploreNotify` | S->C | 26153 | scene_id, dungeon_entry_config_id, dungeon_entry_scene_point_id | mapped | id and fields: dump name | src/seam/dungeon/entry.rs `to_be_explored` |
| `EnterFishingReq` | C->S | 21676 | fish_pool_id | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `enter_fishing` |
| `EnterFishingRsp` | S->C | 20313 | fish_pool_id, retcode | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `enter_fishing` |
| `ExitFishingRsp` | S->C | 24435 | retcode | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `exit_fishing` |
| `FishBattleBeginReq` | C->S | 29630 | none | mapped | id: dump name | src/seam/exploration/fishing.rs `battle_begin` |
| `FishBattleBeginRsp` | S->C | 23871 | retcode | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `battle_begin` |
| `FishBattleEndReq` | C->S | 25815 | battle_result, max_bonus_time | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `battle_end`, `end_battle` |
| `FishBiteReq` | C->S | 26576 | none | mapped | id: dump name | src/seam/exploration/fishing.rs `fish_bite` |
| `FishBiteRsp` | S->C | 8380 | retcode | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `fish_bite` |
| `FishCastRodRsp` | S->C | 20933 | retcode | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `cast_rod` |
| `GCGSettleOptionReq` | C->S | 27669 | none | mapped | id: field shape | src/seam/gcg/tavern.rs `settle_option`; feature-gcg `on_settle_option` reads it |
| `GCGSettleOptionRsp` | S->C | 25780 | none | mapped | id: cmd id getter | src/seam/gcg/tavern.rs `settle_option`; built by feature-gcg `on_settle_option` |
| `GetDungeonEntryExploreConditionReq` | C->S | 22287 | scene_id, dungeon_entry_scene_point_id | mapped | id: field shape; fields: writer tags | src/seam/dungeon/entry.rs `dungeon_entry_explore_condition` |
| `GetDungeonEntryExploreConditionRsp` | S->C | 5635 | retcode, dungeon_entry_cond | mapped | id and fields: dump name | src/seam/dungeon/entry.rs `dungeon_entry_explore_condition` |
| `HideAndSeekSelectAvatarReq` | C->S | 29019 | avatar_id | mapped | id: field shape; fields: field shape | src/seam/activity/hide_and_seek.rs `select_avatar` |
| `HideAndSeekSelectSkillReq` | C->S | 20612 | skill_list | mapped | id: field shape; fields: field shape | src/seam/activity/hide_and_seek.rs `select_skill` |
| `HideAndSeekSelectSkillRsp` | S->C | 2876 | skill_list, retcode | mapped | id: field shape; fields: field shape | src/seam/activity/hide_and_seek.rs `select_skill` |
| `HideAndSeekSetReadyReq` | C->S | 9876 | none | mapped | id: field shape | src/seam/activity/hide_and_seek.rs `set_ready` |
| `HitTreeNotify` | C->S | 27250 | tree_type, tree_pos, drop_pos | mapped | id and fields: dump name | src/seam/tree.rs `on_hit_tree` |
| `HomePreviewBlueprintReq` | C->S | 21622 | none | mapped | id: cmd id getter | src/seam/home/world.rs `on_preview_blueprint`; feature-home `preview` reads it |
| `HomeUpdateFishFarmingInfoReq` | C->S | 7256 | fish_farming_info | mapped | id and fields: dump name | src/seam/home/world.rs `on_update_fish` |
| `HomeUpdateFishFarmingInfoRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | src/seam/home/world.rs `on_update_fish` |
| `HomeUpdateScenePointFishFarmingInfoReq` | C->S | 22050 | fish_farming_info | mapped | id and fields: dump name | src/seam/home/world.rs `on_update_scene_point_fish` |
| `HomeUpdateScenePointFishFarmingInfoRsp` | S->C | 6433 | retcode | mapped | id and fields: dump name | src/seam/home/world.rs `on_update_scene_point_fish` |
| `InteractDailyDungeonInfoNotify` | C->S | 23788 | none | mapped | id: field shape | src/seam/dungeon/entry.rs `interact_daily_dungeon_info` |
| `MistTrialSelectAvatarAndEnterDungeonReq` | C->S | 9887 | enter_point_id, trial_id | mapped | id: cmd id getter, writer tags; fields: writer tags (likely) (enter_point_id); writer tags (trial_id) | src/seam/activity/dungeon.rs `mist_trial_select_avatar_and_enter_dungeon` |
| `MistTrialSelectAvatarAndEnterDungeonRsp` | S->C | 26643 | retcode, trial_id | mapped | id: field shape; fields: field shape (retcode); dump name (trial_id) | src/seam/activity/dungeon.rs `mist_trial_select_avatar_and_enter_dungeon` |
| `PathfindingLeaveSceneReq` | C->S | 2343 | none | mapped | id: field shape | src/seam/scene/pathfinding.rs `pathfinding_leave_scene` |
| `PathfindingLeaveSceneRsp` | S->C | 2359 | retcode | mapped | id: field shape; fields: dump name | src/seam/scene/pathfinding.rs `pathfinding_leave_scene` |
| `PlayerApplyEnterHomeNotify` | S->C | 24164 | src_player_info | mapped | id and fields: dump name | src/coop/home/apply.rs `apply_notify` |
| `PlayerApplyEnterHomeResultNotify` | S->C | 24268 | target_uid, target_nickname, is_agreed, reason | mapped | id and fields: dump name | src/coop/home/apply.rs `visitor_result` |
| `PlayerApplyEnterHomeResultReq` | C->S | 7623 | apply_uid, is_agreed | mapped | id: cmd id getter; fields: writer tags, dump name | src/coop/home/apply.rs `on_result` |
| `PlayerApplyEnterHomeResultRsp` | S->C | 20697 | retcode, apply_uid, is_agreed | mapped | id and fields: dump name | src/coop/home/apply.rs `on_result` |
| `PlayerDeathZoneNotify` | S->C | 22687 | cur_death_zone_id | mapped | id and fields: dump name | src/seam/exploration/mod.rs `check_polygon` |
| `RemoveRandTaskInfoNotify` | S->C | 29932 | rand_task_id, is_succ, reason | mapped | id and fields: dump name | src/seam/quest/rand_task.rs `notify_removed` |
| `SetEquipLockStateBatchReq` | C->S | 26018 | is_locked, equip_guid_list | mapped | id: logged packets; fields: writer tags, dump name (is_locked); dump name, logged packets (equip_guid_list) | src/seam/avatar/item.rs `set_equip_lock_state_batch` |
| `SetEquipLockStateBatchRsp` | S->C | 8244 | retcode, is_locked | mapped | id: cmd id getter; fields: parser tags | src/seam/avatar/item.rs `set_equip_lock_state_batch` |
| `StartFishingRsp` | S->C | 5015 | fish_pool_id, retcode | mapped | id and fields: dump name | src/seam/exploration/fishing.rs `start_fishing` |
| `ToTheMoonLeaveSceneReq` | C->S | 6151 | none | mapped | id: field shape | src/seam/scene/pathfinding.rs `to_the_moon_leave_scene` |
| `ToTheMoonLeaveSceneRsp` | S->C | 6112 | retcode | mapped | id: field shape; fields: dump name | src/seam/scene/pathfinding.rs `to_the_moon_leave_scene` |
| `TreasureMapDetectorDataNotify` | S->C | 9329 | data | mapped | id and fields: dump name | src/seam/widget/detect.rs `search_treasure` |
| `WidgetQuickHitTreeReq` | C->S | 7605 | hit_tree_info_list | mapped | id and fields: dump name | src/seam/widget/hit_tree.rs `on_quick_hit_tree`, `quick_hit_tree` |
| `WidgetQuickHitTreeRsp` | S->C | 24606 | retcode | mapped | id and fields: dump name | src/seam/widget/hit_tree.rs `on_quick_hit_tree` |

Named here, catalogued elsewhere:

- `PlayerNicknameNotify` (20881): login burst, built by player-core; asserted in tests.
- `PlayerDataNotify` (7193): login burst, built by player-core; asserted in tests.
- `AvatarDataNotify` (20143): login burst, built by player-core; asserted in tests.
- `AvatarFightPropNotify` (1629): login burst, built by player-core; asserted in tests.
- `PlayerStoreNotify` (20892): login burst, built by player-core; asserted in tests.
- `ResinChangeNotify` (24057): login burst, built by player-core; asserted in tests.
- `AllWidgetDataNotify` (1743): login burst, built by feature-widget; named in a comment.
- `PlayerEnterSceneNotify` (27748): scene entry, built by world-scene; asserted in tests.
- `SceneInitFinishRsp` (21392): scene entry, world-scene; asserted in tests.
- `PostEnterSceneRsp` (26760): scene entry, world-scene; asserted in tests.
- `EnterSceneReadyRsp` (9948): scene entry, world-scene; asserted in tests.
- `EnterSceneReadyReq` (5046): only a kind in the `KICK_ON_PANIC` list of `src/runtime/guard.rs`; world-scene handles it.
- `SceneInitFinishReq` (4905): only a kind in `KICK_ON_PANIC`; world-scene handles it.
- `EnterSceneDoneReq` (1017): only a kind in `KICK_ON_PANIC`; world-scene handles it.
- `PostEnterSceneReq` (1696): only a kind in `KICK_ON_PANIC`; world-scene handles it.
- `GCGGameBriefDataNotify` (8691): `src/multi/gcg.rs` `brief_data` decodes multi's copy to read `gcg_brief_data`; feature-gcg sends its own.
- `GCGOperationReq` (21496): named only in tests; `src/multi/gcg.rs` `operate_notify` forwards the request feature-gcg decoded.
- `PlayerHomeCompInfoNotify` (25564): asserted in tests; feature-home sends it.
- `FurnitureCurModuleArrangeCountNotify` (27587): asserted in tests.
- `AvatarAddNotify` (3231): asserted in tests; player-core sends it.
- `EntityFightPropChangeReasonNotify` (2257): asserted in tests; world-combat sends it.
- `LifeStateChangeNotify` (7450): asserted in tests.
- `ServerTimeNotify` (8392): asserted in tests.
- `PlayerTimeNotify` (28073): asserted in tests.
- `GCGHeartBeatNotify` (5990): asserted in tests.
- `SceneEntityDrownReq` (1724): asserted in tests; world-combat handles it.
- `SceneEntityDrownRsp` (21549): asserted in tests.
- `TryEnterHomeReq` (1084): named in a comment; feature-home reads it, the game answers with `TryEnterHomeRsp`.
- Same names as internal multi messages, not client messages: `AddBlacklistReq`/`Rsp`, `DeleteFriendReq`/`Rsp`, `RemoveBlacklistReq`/`Rsp`, `PullPrivateChatReq`/`Rsp`, `PullRecentChatReq`/`Rsp` in `src/multi/social.rs`.

## open-shen-player-core

Folder `crates/open-shen-player-core`. Player data: items, avatars, teams, props, scene progress. The weapon, artifact and return-item handlers are `pub` and registered by the game seam; `fill_scene_area_rsp`, `fill_scene_point_rsp` and `fill_avatar_data` fill replies other crates send. Most nested types are shared `define.proto` types; `SceneAvatarInfo` and `SceneWeaponInfo` are per-version types in `define_base.proto` with the official 3.4 numbering and no binary check.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AddNoGachaAvatarCardNotify` | S->C | 8119 | avatar_id, initial_level*, initial_promote_level*, is_transfer_to_item, item_id, reason, transfer_item_list | partial | id and fields: dump name; not mapped: initial_level, initial_promote_level | `src/avatar/obtain.rs` `gain_from_card` / `convert_duplicate` |
| `AdjustWorldLevelReq` | C->S | 4101 | cur_world_level, expect_world_level | mapped | id: field shape (the world level dialog's only sender builds the 4101 class); fields: writer tags; its Rsp is mapped (27417) | `src/basic/level.rs` `on_adjust_world_level` |
| `AdjustWorldLevelRsp` | S->C | 27417 | after_world_level, cd_over_time, retcode | mapped | id and fields: dump name | `src/basic/level.rs` `on_adjust_world_level` |
| `AllMarkPointNotify` | S->C | 9998 | mark_list | mapped | id and fields: dump name | `src/scene_progress/marks/mod.rs` `notify_all_marks` |
| `AvatarAddNotify` | S->C | 3231 | avatar, is_in_team | mapped | id and fields: dump name | `src/avatar/mirror.rs` `snapshot`, `src/avatar/obtain.rs` `send_add_notify`, `src/avatar/trial.rs` `grant` |
| `AvatarChangeCostumeReq` | C->S | 8716 | avatar_guid, costume_id | mapped | id and fields: dump name | `src/avatar/skin/fashion.rs` `on_avatar_change_costume` |
| `AvatarChangeCostumeRsp` | S->C | 6216 | avatar_guid, costume_id, retcode | mapped | id and fields: dump name | `src/avatar/skin/fashion.rs` `on_avatar_change_costume` |
| `AvatarChangeTraceEffectReq` | C->S | 23711 | avatar_guid, trace_effect_id | mapped | id: cmd id getter; fields: writer tags, field shape (avatar_guid, trace_effect_id) | `src/avatar/skin/mod.rs` `on_avatar_change_trace_effect` |
| `AvatarChangeTraceEffectRsp` | S->C | 25284 | avatar_guid, retcode, trace_effect_id | mapped | id: cmd id getter; fields: writer tags, field shape (avatar_guid); writer tags (retcode, trace_effect_id) | `src/avatar/skin/mod.rs` `on_avatar_change_trace_effect` |
| `AvatarChangeWeaponSkinReq` | C->S | 25745 | avatar_guid_list, weapon_skin_id | mapped | id and fields: dump name | `src/avatar/skin/mod.rs` `on_avatar_change_weapon_skin` |
| `AvatarChangeWeaponSkinRsp` | S->C | 9892 | avatar_guid_list, retcode, weapon_skin_id | mapped | id and fields: dump name | `src/avatar/skin/mod.rs` `on_avatar_change_weapon_skin` |
| `AvatarDataNotify` | S->C | 20143 | avatar_list, avatar_rename_list, avatar_team_map, backup_avatar_team_order_list, choose_avatar_guid, cur_avatar_team_id, owned_costume_list, owned_flycloak_list, owned_trails_list, temp_avatar_guid_list | mapped | id: dump name; fields: dump name (avatar_list, avatar_rename_list, avatar_team_map, choose_avatar_guid, cur_avatar_team_id, temp_avatar_guid_list); writer tags, field shape (backup_avatar_team_order_list); writer tags (owned_costume_list, owned_flycloak_list, owned_trails_list); AstaPS (owned_trails_list) | `src/avatar/info.rs` `avatar_data_notify`, `src/team/active.rs` `fill_avatar_data` |
| `AvatarDelNotify` | S->C | 7646 | avatar_guid_list | mapped | id and fields: dump name | `src/avatar/mirror.rs` `despawn_removed`, `src/avatar/trial.rs` `despawn_removed` |
| `AvatarEquipChangeNotify` | S->C | 5724 | avatar_guid, equip_guid, equip_type, item_id, reliquary, weapon | mapped | id: dump name; fields: dump name (avatar_guid, equip_guid, reliquary, weapon); field shape (equip_type, item_id) | `src/equip/mod.rs` `equip_change_notify` |
| `AvatarExpeditionAllDataReq` | C->S | 8434 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | `src/avatar/expedition.rs` `on_all_data` |
| `AvatarExpeditionAllDataRsp` | S->C | 25536 | expedition_count_limit, expedition_info_map, open_expedition_list | mapped | id and fields: dump name | `src/avatar/expedition.rs` `on_all_data` |
| `AvatarExpeditionCallBackReq` | C->S | 6802 | avatar_guid | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: AstaPS, field shape (avatar_guid) | `src/avatar/expedition.rs` `on_call_back` |
| `AvatarExpeditionCallBackRsp` | S->C | 25863 | expedition_info_map | mapped | id and fields: dump name | `src/avatar/expedition.rs` `on_call_back` |
| `AvatarExpeditionDataNotify` | S->C | 28973 | expedition_info_map | mapped | id and fields: dump name | `src/avatar/expedition.rs` `on_finish` / `all_data_notify` |
| `AvatarExpeditionGetRewardReq` | C->S | 20594 | avatar_guid, is_claim_all | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: dump name, field shape (avatar_guid); AstaPS, field shape (is_claim_all) | `src/avatar/expedition.rs` `on_get_reward` |
| `AvatarExpeditionGetRewardRsp` | S->C | 23263 | expedition_info_map, item_data_list, item_list*, retcode, retcode_list, extra_item_list* | partial | id: dump name; fields: dump name (expedition_info_map, item_data_list, retcode); writer tags, dump name, AstaPS (retcode_list); not mapped: item_list, extra_item_list; 7.2 reads `item_data_list`, which the handler also fills | `src/avatar/expedition.rs` `on_get_reward` |
| `AvatarExpeditionStartReq` | C->S | 5111 | avatar_guid*, exp_id*, hour_time*, basic_info_list (AvatarExpeditionBasicInfo: avatar_guid, exp_id, hour_time) | partial | id: dump name; fields: dump name (basic_info_list; AvatarExpeditionBasicInfo: avatar_guid, exp_id, hour_time); not mapped: avatar_guid, exp_id, hour_time (the pre-7.2 single entry, read only when the list is empty) | `src/avatar/expedition.rs` `on_start`, `requested_starts` |
| `AvatarExpeditionStartRsp` | S->C | 7904 | expedition_info_map, retcode, basic_info_list (AvatarExpeditionBasicInfo: avatar_guid, exp_id, hour_time), retcode_list | mapped | id: dump name; fields: dump name (expedition_info_map, retcode, basic_info_list); field shape (retcode_list) | `src/avatar/expedition.rs` `on_start` |
| `AvatarExtraLevelUpgradeReq` | C->S | 3595 | avatar_guid | mapped | id: runtime trace of the confirm; fields: runtime trace (avatar_guid 12; the from-level at 7 has no base field) | `src/avatar/level.rs` `on_avatar_extra_level_upgrade` |
| `AvatarExtraLevelUpgradeRsp` | S->C | 5936 | avatar_guid, cur_level, old_level, retcode | mapped | id and fields: dump name | `src/avatar/level.rs` `on_avatar_extra_level_upgrade` |
| `AvatarFetterDataNotify` | S->C | 7234 | fetter_info_map | mapped | id and fields: dump name | `src/avatar/fetter.rs` `send_fetter_data` |
| `AvatarFetterLevelRewardReq` | C->S | 22668 | avatar_guid, fetter_level | mapped | id and fields: dump name | `src/avatar/fetter.rs` `on_avatar_fetter_level_reward` |
| `AvatarFetterLevelRewardRsp` | S->C | 21503 | avatar_guid, fetter_level, retcode, reward_id, reward_id_list | mapped | id and fields: dump name; client (reward_id_list at 9, the list the 7.2 reward popup reads) | `src/avatar/fetter.rs` `on_avatar_fetter_level_reward` |
| `AvatarGainCostumeNotify` | S->C | 3152 | costume_id | mapped | id and fields: dump name | `src/avatar/skin/fashion.rs` `unlock_costume` |
| `AvatarGainTraceEffectNotify` | S->C | 29672 | trace_effect_id | mapped | id: cmd id getter; fields: writer tags, field shape (trace_effect_id) | `src/avatar/skin/mod.rs` `unlock_trace_effect` |
| `AvatarPromoteGetRewardReq` | C->S | 28280 | avatar_guid, promote_level | mapped | id and fields: dump name | `src/avatar/level.rs` `on_avatar_promote_get_reward` |
| `AvatarPromoteGetRewardRsp` | S->C | 27361 | avatar_guid, promote_level, retcode, reward_id | mapped | id and fields: dump name | `src/avatar/level.rs` `on_avatar_promote_get_reward` |
| `AvatarPromoteReq` | C->S | 6528 | guid | mapped | id: cmd id getter; fields: writer tags, dump name, field shape (guid) | `src/avatar/level.rs` `on_avatar_promote` |
| `AvatarPromoteRsp` | S->C | 6321 | guid, retcode | mapped | id and fields: dump name | `src/avatar/level.rs` `on_avatar_promote` |
| `AvatarPropNotify` | S->C | 561 | avatar_guid, prop_map | mapped | id and fields: dump name | `src/avatar/info.rs` `send_changed_props` |
| `AvatarRenameInfoNotify` | S->C | 24921 | avatar_rename_list | mapped | id and fields: dump name | `src/avatar/rename/mod.rs` `notify_renames` |
| `AvatarSkillChangeNotify` | S->C | 21869 | avatar_guid, avatar_skill_id, cur_level, entity_id, old_level, skill_depot_id | mapped | id: dump name; fields: dump name (avatar_guid, entity_id, skill_depot_id); AstaPS (avatar_skill_id, cur_level, old_level) | `src/avatar/skill/mod.rs` `upgrade_skill` |
| `AvatarSkillDepotChangeNotify` | S->C | 25666 | avatar_guid, core_proud_skill_level, entity_id, proud_skill_extra_level_map, proud_skill_list, skill_depot_id, skill_level_map, talent_id_list, unlocked_skill_depot_id_list | mapped | id and fields: dump name | `src/avatar/skill/depot.rs` `change_element` |
| `AvatarSkillMaxChargeCountNotify` | S->C | 22892 | avatar_guid, max_charge_count, skill_id | mapped | id and fields: dump name | `src/avatar/skill/mod.rs` `send_mixin_notifies` |
| `AvatarSkillUpgradeReq` | C->S | 5959 | avatar_guid, avatar_skill_id, old_level | mapped | id: cmd id getter, AstaPS; fields: writer tags, dump name, AstaPS, field shape (avatar_guid); writer tags, dump name, AstaPS (avatar_skill_id, old_level) | `src/avatar/skill/mod.rs` `on_avatar_skill_upgrade` |
| `AvatarSkillUpgradeRsp` | S->C | 22610 | avatar_guid, avatar_skill_id, cur_level, old_level, retcode | mapped | id: dump name; fields: dump name (avatar_guid, retcode); AstaPS (avatar_skill_id, cur_level, old_level) | `src/avatar/skill/mod.rs` `on_avatar_skill_upgrade` |
| `AvatarTeamAllDataNotify` | S->C | 1108 | avatar_team_map, backup_avatar_team_order_list, cur_avatar_team_id, temp_avatar_guid_list | mapped | id and fields: dump name | `src/team/presets.rs` `send_all_data` |
| `AvatarTeamUpdateNotify` | S->C | 29481 | avatar_team_map, temp_avatar_guid_list | mapped | id and fields: dump name | `src/avatar/trial.rs` `send_temp_team`, `src/team/presets.rs` `set_up_team` |
| `AvatarUnlockTalentNotify` | S->C | 3996 | avatar_guid, entity_id, skill_depot_id, talent_id | mapped | id: dump name; fields: dump name (avatar_guid, entity_id); field shape (skill_depot_id, talent_id) | `src/avatar/skill/mod.rs` `unlock_talent` |
| `AvatarWeaponSkinDataNotify` | S->C | 26932 | record_weapon_skin_id_list, weapon_skin_info_list | mapped | id: cmd id getter; fields: writer tags (record_weapon_skin_id_list, weapon_skin_info_list) | `src/avatar/skin/mod.rs` `weapon_skin_data` |
| `BuyResinReq` | C->S | 20545 | none | mapped | id: cmd id getter | `src/basic/resin.rs` `on_buy_resin` |
| `BuyResinRsp` | S->C | 3194 | cur_value, retcode | mapped | id: cmd id getter; fields: writer tags, field shape (cur_value); writer tags (retcode) | `src/basic/resin.rs` `on_buy_resin` |
| `CalcWeaponUpgradeReturnItemsReq` | C->S | 20346 | food_weapon_guid_list, item_param_list, target_weapon_guid | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (food_weapon_guid_list, item_param_list); writer tags, AstaPS, field shape (target_weapon_guid) | `src/item/weapon/mod.rs` `on_calc_return_items` |
| `CalcWeaponUpgradeReturnItemsRsp` | S->C | 104 | item_param_list, retcode, target_weapon_guid | mapped | id and fields: dump name | `src/item/weapon/mod.rs` `on_calc_return_items` |
| `CheckAddItemExceedLimitNotify` | S->C | 23995 | exceeded_item_list, exceeded_item_type_list, is_drop, msg_type, reason | mapped | id and fields: dump name (the two item lists by the obfuscated names `GCGStartChallengeByCheckRewardRsp` gives them) | `src/item/notify.rs` `send_exceed_limit` |
| `DestroyMaterialReq` | C->S | 26446 | material_list | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: field shape (material_list) | `src/item/destroy.rs` `on_destroy_material` |
| `DestroyMaterialRsp` | S->C | 20672 | item_count_list, item_id_list, retcode | mapped | id: cmd id getter, AstaPS; fields: writer tags (item_count_list, item_id_list); writer tags, field shape (retcode) | `src/item/destroy.rs` `on_destroy_material` |
| `GadgetChainLevelChangeNotify` | S->C | 21874 | gadget_chain_level_map | mapped | id and fields: dump name | `src/scene_progress/chains.rs` `set_chain_level` |
| `GadgetChainLevelUpdateNotify` | S->C | 26386 | gadget_chain_level_map | mapped | id and fields: dump name | `src/scene_progress/chains.rs` `notify_all` |
| `GetAllUnlockNameCardReq` | C->S | 812 | none | mapped | id: cmd id getter, sender match against an older client | `src/basic/profile/mod.rs` `on_get_all_name_cards` |
| `GetAllUnlockNameCardRsp` | S->C | 3306 | name_card_list | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_get_all_name_cards` |
| `GetAvatarRecommendationReq` | C->S | 9775 | none | mapped | id: cmd id getter | `src/avatar/recommend.rs` `on_get_avatar_recommendation` |
| `GetAvatarRecommendationRsp` | S->C | 7342 | none | mapped | id: cmd id getter | `src/avatar/recommend.rs` `on_get_avatar_recommendation` |
| `GetProfilePictureDataReq` | C->S | 21907 | none | mapped | id: cmd id getter | `src/basic/profile/mod.rs` `on_get_profile_picture_data` |
| `GetProfilePictureDataRsp` | S->C | 27386 | special_profile_picture_list | mapped | id: AstaPS, field shape; fields: writer tags (special_profile_picture_list) | `src/basic/profile/mod.rs` `on_get_profile_picture_data` |
| `GetReliquaryRecommendationReq` | C->S | 4111 | avatar_id, element_type | mapped | id: cmd id getter; fields: writer tags (avatar_id, element_type) | `src/avatar/recommend.rs` `on_get_reliquary_recommendation` |
| `GetReliquaryRecommendationRsp` | S->C | 9326 | avatar_id, element_type | mapped | id: cmd id getter, dump name; fields: writer tags (avatar_id, element_type) | `src/avatar/recommend.rs` `on_get_reliquary_recommendation` |
| `GetSceneAreaRsp` | S->C | 4256 | area_id_list, scene_id | mapped | id and fields: dump name | `src/scene_progress/mod.rs` `fill_scene_area_rsp` |
| `GetScenePointRsp` | S->C | 28627 | belong_uid, group_unlimit_point_list, hide_point_list, locked_point_list, scene_id, unhide_point_list, unlock_area_list, unlocked_point_list, not_explored_dungeon_entry_list, not_interact_dungeon_entry_list, to_be_explore_dungeon_entry_list | mapped | id: dump name; fields: dump name (belong_uid, scene_id); AstaPS (group_unlimit_point_list, unlock_area_list); writer tags, dump name (hide_point_list, unhide_point_list); writer tags, dump name, field shape (locked_point_list); writer tags (unlocked_point_list, not_explored_dungeon_entry_list, not_interact_dungeon_entry_list, to_be_explore_dungeon_entry_list) | `src/scene_progress/mod.rs` `fill_scene_point_rsp` |
| `ItemAddHintNotify` | S->C | 5662 | item_list, overflow_transformed_item_list, reason, quest_id | mapped | id: dump name; fields: writer tags, field shape (item_list); writer tags (overflow_transformed_item_list); dump name (reason); also dump name (quest_id) | `src/item/notify.rs` `queue_hint` |
| `ItemCdGroupTimeNotify` | S->C | 1609 | item_cd_map | mapped | id and fields: dump name | `src/item/use_item/cooldown.rs` `send_cooldowns` |
| `MapAreaChangeNotify` | S->C | 5170 | map_area_info_list | mapped | id and fields: dump name | `src/scene_progress/mod.rs` `open_all` / `change_map_area` |
| `MarkMapReq` | C->S | 6510 | mark, old, op | mapped | id and fields: dump name | `src/scene_progress/marks/mod.rs` `on_mark_map` |
| `MarkMapRsp` | S->C | 4145 | mark_list, retcode | mapped | id and fields: dump name | `src/scene_progress/marks/mod.rs` `on_mark_map` |
| `OpenStateChangeNotify` | S->C | 22263 | open_state_map | mapped | id and fields: dump name | `src/basic/open_state.rs` `set` |
| `OpenStateUpdateNotify` | S->C | 5804 | open_state_map | mapped | id and fields: dump name | `src/basic/notify.rs` `notify_all`, `src/basic/open_state.rs` `set_many` |
| `PlayerDataNotify` | S->C | 7193 | is_first_login_today, nick_name, prop_map, region_id, server_time | mapped | id and fields: dump name | `src/basic/notify.rs` `notify_all` |
| `PlayerLevelRewardUpdateNotify` | S->C | 26146 | level_list | mapped | id and fields: dump name | `src/basic/notify.rs` `notify_all` |
| `PlayerNicknameAuditDataNotify` | S->C | 7718 | info | mapped | id and fields: dump name | `src/basic/profile/audit.rs` `send_audit_data` |
| `PlayerNicknameNotify` | S->C | 20881 | nickname | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `set_text` |
| `PlayerPropChangeReasonNotify` | S->C | 27727 | cur_value, old_value, prop_type, reason | mapped | id and fields: dump name | `src/basic/props.rs` `iter` / `queue_reason` |
| `PlayerPropNotify` | S->C | 22660 | prop_map | mapped | id and fields: dump name | `src/basic/props.rs` `set_prop_and_notify` / `flush_prop_notifies` |
| `PlayerSetPauseReq` | C->S | 28734 | is_paused | mapped | id and fields: dump name | `src/basic/time.rs` `on_set_pause` |
| `PlayerSetPauseRsp` | S->C | 24681 | none | mapped | id: dump name | `src/basic/time.rs` `on_set_pause` |
| `PlayerSignatureAuditDataNotify` | S->C | 24086 | info | mapped | id and fields: dump name | `src/basic/profile/audit.rs` `send_audit_data` |
| `PlayerSignatureNotify` | S->C | 344 | signature | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `set_text` |
| `PlayerStoreNotify` | S->C | 20892 | item_list, store_type, weight_limit | mapped | id and fields: dump name | `src/item/notify.rs` `notify_all` |
| `PlayerTimeNotify` | S->C | 28073 | is_paused, player_time, server_time | mapped | id: dump name; fields: dump name (is_paused); field shape (player_time, server_time) | `src/basic/time.rs` `follow_request` |
| `ProudSkillChangeNotify` | S->C | 29161 | avatar_guid, entity_id, proud_skill_list, skill_depot_id | mapped | id and fields: dump name | `src/avatar/level.rs` `send_proud_skill_change` |
| `ProudSkillExtraLevelNotify` | S->C | 4283 | avatar_guid, extra_level, talent_index, talent_type | mapped | id: dump name; fields: dump name (avatar_guid); AstaPS (extra_level); writer tags (talent_index, talent_type) | `src/avatar/skill/mod.rs` `send_mixin_notifies` |
| `ReliquaryUpgradeReq` | C->S | 27964 | food_reliquary_guid_list, item_param_list, target_reliquary_guid | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (food_reliquary_guid_list, item_param_list); writer tags, AstaPS, field shape (target_reliquary_guid) | `src/item/relic/upgrade.rs` `on_reliquary_upgrade` |
| `ReliquaryUpgradeRsp` | S->C | 26976 | cur_append_prop_list, cur_level, old_append_prop_list, old_level, power_up_rate, retcode, target_reliquary_guid | mapped | id: dump name; fields: writer tags (cur_append_prop_list, old_append_prop_list); dump name (retcode, target_reliquary_guid); dump name, field shape (cur_level, old_level); AstaPS (power_up_rate) | `src/item/relic/upgrade.rs` `on_reliquary_upgrade` |
| `ResinChangeNotify` | S->C | 24057 | cur_buy_count, cur_value, next_add_timestamp | mapped | id: dump name; fields: writer tags (cur_buy_count, next_add_timestamp); writer tags, field shape (cur_value) | `src/basic/resin.rs` `send_change` |
| `SceneAreaUnlockNotify` | S->C | 5612 | area_list, scene_id | mapped | id and fields: dump name | `src/scene_progress/mod.rs` `unlock_area` / `unlock_all` |
| `ScenePointUnlockNotify` | S->C | 9454 | hide_point_list, locked_point_list, point_list, scene_id, unhide_point_list | mapped | id: dump name; fields: writer tags (hide_point_list, locked_point_list, point_list, unhide_point_list); dump name (scene_id) | `src/scene_progress/mod.rs` `unlock_point` / `set_points_hidden` / `lock_points` / `relock_points` / `unlock_all` |
| `ServerTimeNotify` | S->C | 8392 | server_time | mapped | id and fields: dump name | `src/basic/daily.rs` `on_boundary` |
| `SetNameCardReq` | C->S | 3230 | name_card_id | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_name_card` |
| `SetNameCardRsp` | S->C | 5735 | name_card_id, retcode | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_name_card` |
| `SetOpenStateReq` | C->S | 20353 | key, value | mapped | id: cmd id getter, sender match against an older client; fields: writer tags (key, value) | `src/basic/open_state.rs` `on_set_open_state` |
| `SetOpenStateRsp` | S->C | 23367 | key, retcode, value | mapped | id and fields: dump name | `src/basic/open_state.rs` `on_set_open_state` |
| `SetPlayerBirthdayReq` | C->S | 26764 | birthday | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_birthday` |
| `SetPlayerBirthdayRsp` | S->C | 459 | birthday, retcode | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_birthday` |
| `SetPlayerHeadImageReq` | C->S | 22526 | avatar_id*, profile_picture_id | partial | id: cmd id getter, sender match against an older client, dump name; fields: writer tags, dump name, field shape (profile_picture_id); not mapped: avatar_id; the 7.2 request carries the picture only | `src/basic/profile/mod.rs` `on_set_head_image` |
| `SetPlayerHeadImageRsp` | S->C | 8692 | profile_picture, retcode | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_head_image` |
| `SetPlayerNameReq` | C->S | 9429 | nick_name | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_name` |
| `SetPlayerNameRsp` | S->C | 21931 | nick_name, retcode | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_name` |
| `SetPlayerPropReq` | C->S | 8505 | prop_list | mapped | id and fields: dump name | `src/basic/props.rs` `on_set_player_prop` |
| `SetPlayerPropRsp` | S->C | 8100 | retcode | mapped | id and fields: dump name | `src/basic/props.rs` `on_set_player_prop` |
| `SetPlayerSignatureReq` | C->S | 4867 | signature | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_signature` |
| `SetPlayerSignatureRsp` | S->C | 1869 | retcode, signature | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `on_set_signature` |
| `StoreItemChangeNotify` | S->C | 7608 | item_list, store_type | mapped | id and fields: dump name | `src/item/notify.rs` `send_store_change` / `flush_store_for` |
| `StoreItemDelNotify` | S->C | 24980 | guid_list, store_type | mapped | id and fields: dump name | `src/item/notify.rs` `flush_store_for` |
| `StoreWeightLimitNotify` | S->C | 22609 | furniture_count_limit, material_count_limit, reliquary_count_limit, store_type, weapon_count_limit, weight_limit | mapped | id: dump name; fields: field shape (furniture_count_limit, material_count_limit, reliquary_count_limit, weapon_count_limit); dump name (store_type, weight_limit) | `src/item/notify.rs` `weight_limit_notify` |
| `TakePlayerLevelRewardReq` | C->S | 8154 | level | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: dump name, field shape (level) | `src/basic/level.rs` `on_take_level_reward` |
| `TakePlayerLevelRewardRsp` | S->C | 24429 | level, retcode | mapped | id and fields: dump name | `src/basic/level.rs` `on_take_level_reward` |
| `UnfreezeGroupLimitNotify` | S->C | 23381 | point_id, scene_id | mapped | id and fields: dump name | `src/scene_progress/mod.rs` `unfreeze_group_limit` |
| `UnlockAvatarTalentReq` | C->S | 9415 | avatar_guid, talent_id | mapped | id and fields: dump name | `src/avatar/skill/mod.rs` `on_unlock_avatar_talent` |
| `UnlockAvatarTalentRsp` | S->C | 1528 | avatar_guid, retcode, talent_id | mapped | id and fields: dump name | `src/avatar/skill/mod.rs` `on_unlock_avatar_talent` |
| `UnlockNameCardNotify` | S->C | 23430 | name_card_id | mapped | id and fields: dump name | `src/basic/profile/mod.rs` `unlock_name_card` |
| `WeaponAwakenReq` | C->S | 21900 | awaken_material_count, item_guid_list, target_weapon_guid | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: AstaPS, field shape (awaken_material_count, item_guid_list); dump name, AstaPS, field shape (target_weapon_guid) | `src/item/weapon/awaken.rs` `on_weapon_awaken` |
| `WeaponAwakenRsp` | S->C | 6841 | avatar_guid, cur_affix_level_map, old_affix_level_map, retcode, target_weapon_awaken_level, target_weapon_guid | mapped | id: dump name; fields: dump name (avatar_guid, retcode, target_weapon_awaken_level, target_weapon_guid); AstaPS (cur_affix_level_map, old_affix_level_map) | `src/item/weapon/awaken.rs` `on_weapon_awaken` |
| `WeaponPromoteReq` | C->S | 2437 | target_weapon_guid | mapped | id and fields: dump name | `src/item/weapon/mod.rs` `on_weapon_promote` |
| `WeaponPromoteRsp` | S->C | 26301 | cur_promote_level, old_promote_level, retcode, target_weapon_guid | mapped | id: dump name; fields: writer tags, field shape (cur_promote_level, old_promote_level); dump name (retcode, target_weapon_guid) | `src/item/weapon/mod.rs` `on_weapon_promote` |
| `WeaponUpgradeReq` | C->S | 5955 | food_weapon_guid_list, item_param_list, target_weapon_guid | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (food_weapon_guid_list, item_param_list); writer tags, AstaPS, field shape (target_weapon_guid) | `src/item/weapon/mod.rs` `on_weapon_upgrade` |
| `WeaponUpgradeRsp` | S->C | 26830 | cur_level, item_param_list, old_level, retcode, target_weapon_guid | mapped | id: dump name; fields: AstaPS (cur_level, old_level); dump name (item_param_list, retcode, target_weapon_guid) | `src/item/weapon/mod.rs` `on_weapon_upgrade` |
| `AvatarFlycloakChangeNotify` | S->C | 29543 | flycloak_id, avatar_guid*, avatar_guid_list | partial | id: dump name; fields: dump name; not mapped: avatar_guid | src/avatar/skin/fashion.rs `wear_flycloak` |
| `AvatarGainFlycloakNotify` | S->C | 5376 | flycloak_id | mapped | id and fields: dump name | src/avatar/skin/fashion.rs `unlock_flycloak` |
| `AvatarPriorityListNotify` | S->C | 27330 | none | mapped | id: field shape | src/avatar/info.rs `notify_all` (sent with empty lists) |
| `AvatarSkillInfoNotify` | S->C | 23069 | guid, skill_map | mapped | id and fields: dump name | src/avatar/info.rs `skill_info_notify` |
| `AvatarWearFlycloakReq` | C->S | 679 | avatar_guid_list, avatar_guid*, flycloak_id | partial | id: dump name; fields: dump name; not mapped: avatar_guid | src/avatar/skin/fashion.rs `on_avatar_wear_flycloak` |
| `AvatarWearFlycloakRsp` | S->C | 3624 | retcode, avatar_guid*, avatar_guid_list, flycloak_id | partial | id: dump name; fields: dump name; not mapped: avatar_guid | src/avatar/skin/fashion.rs `on_avatar_wear_flycloak` |
| `BatchGetGameplayRecommendationReq` | C->S | 23630 | req_list, option_flag, reason, source_page, avatar_id | mapped | id: cmd id getter, logged packets; fields: dump name | src/avatar/recommend.rs `on_batch_get_gameplay_recommendation`, `batch_answer` |
| `BatchGetGameplayRecommendationRsp` | S->C | 9239 | rsp_list, option_flag, reason, source_page, avatar_id | mapped | id: cmd id getter; fields: dump name | src/avatar/recommend.rs `on_batch_get_gameplay_recommendation`, `batch_answer` |
| `ClientLockGameTimeNotify` | C->S | 4743 | is_lock | mapped | id: cmd id getter, sender match against an older client; fields: field shape | src/basic/mod.rs `register`; src/basic/time.rs `on_client_lock_game_time` |
| `DropItemReq` | C->S | 3858 | none | mapped | id: dump name | src/item/destroy.rs `on_drop_item` (official no-op) |
| `DropItemRsp` | S->C | 325 | none | mapped | id: dump name | src/item/destroy.rs `on_drop_item` (sent empty) |
| `GadgetAutoPickDropInfoNotify` | S->C | 6237 | item_list | mapped | id and fields: dump name | src/item/notify.rs `auto_pick_drop_info` |
| `GetGameplayRecommendationReq` | C->S | 3515 | avatar_id | mapped | id and fields: dump name | src/avatar/recommend.rs `unrecommended` |
| `GetGameplayRecommendationRsp` | S->C | 28383 | avatar_id, retcode | mapped | id and fields: dump name | src/avatar/recommend.rs `unrecommended` |
| `ItemRenameAvatarReq` | C->S | 7985 | rename_id, avatar_name | mapped | id and fields: dump name | src/avatar/rename/mod.rs `on_item_rename` |
| `ItemRenameAvatarRsp` | S->C | 29499 | rename_id, retcode | mapped | id and fields: dump name | src/avatar/rename/mod.rs `on_item_rename` |
| `MaterialDeleteReturnNotify` | S->C | 25858 | delete_material_map, return_item_map | mapped | id: dump name; fields: writer tags | src/item/expire.rs `take_returns` |
| `McoinExchangeHcoinReq` | C->S | 6708 | mcoin_cost, hcoin | mapped | id: cmd id getter; fields: writer tags, dump name | src/item/exchange.rs `on_mcoin_exchange_hcoin` |
| `McoinExchangeHcoinRsp` | S->C | 9352 | mcoin_cost, hcoin, retcode | mapped | id and fields: dump name | src/item/exchange.rs `on_mcoin_exchange_hcoin` |
| `ReliquaryPendingDataNotify` | S->C | 229 | none | mapped | id: writer tags | src/item/notify.rs `notify_all` |
| `SceneOwnerGadgetChainLevelNotify` | S->C | 29077 | gadget_chain_level_map, is_enter_world | mapped | id: cmd id getter, writer tags; fields: writer tags | src/scene_progress/chains.rs `send_owner_levels` |
| `SetIsAutoUnlockSpecificEquipReq` | C->S | 9706 | is_auto_unlock_specific_equip | mapped | id: cmd id getter, sender match against an older client; fields: writer tags | src/item/equipment.rs `on_set_is_auto_unlock_specific_equip` |
| `SetIsAutoUnlockSpecificEquipRsp` | S->C | 20116 | none | mapped | id: dump name | src/item/equipment.rs `on_set_is_auto_unlock_specific_equip` |
| `TakeMaterialDeleteReturnReq` | C->S | 5678 | none | mapped | id: dump name | src/item/expire.rs `on_take_material_delete_return` |
| `TakeMaterialDeleteReturnRsp` | S->C | 3007 | none | mapped | id: dump name | src/item/expire.rs `on_take_material_delete_return` |
| `TeamMoonPhaseChangeNotify` | S->C | 29960 | moon_phase_type, moon_phase_level | mapped | id: cmd id getter; fields: field shape | src/team/counters.rs `notify_counters` |

Named here, catalogued elsewhere:

- `PlayerLoginRsp` (20835): named in a comment in `src/basic/time.rs`; the game sends the stored `total_tick_time`.
- `UseItemReq` (2122): named in a comment in `src/event.rs`; the game seam handles it with `check_use` and `consume`.
- `ChangeMpTeamAvatarReq` (9772): named in comments in `src/team/active.rs`; the game seam handles it through `set_mp_team`.

## open-shen-player-watcher

Folder `crates/open-shen-player-watcher`. Watchers and push tips; registered in `src/lib.rs` `build`, the two all-data notifies go out in the login burst.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `GetPushTipsRewardReq` | C->S | 24813 | push_tips_id_list | mapped | id and fields: dump name | `src/global/push_tips.rs` `on_get_reward` |
| `GetPushTipsRewardRsp` | S->C | 9626 | push_tips_id_list, retcode | mapped | id and fields: dump name | `src/global/push_tips.rs` `on_get_reward` |
| `PushTipsAllDataNotify` | S->C | 26129 | push_tips_list | mapped | id and fields: dump name | `src/global/push_tips.rs` `all_data`, `src/lib.rs` `login_burst` |
| `PushTipsChangeNotify` | S->C | 22373 | push_tips_list | mapped | id and fields: dump name | `src/global/push_tips.rs` `start`, `read_finish`, `take_reward` |
| `PushTipsReadFinishReq` | C->S | 23199 | push_tips_id | mapped | id: cmd id getter, sender; fields: field shape (push_tips_id) (009, 11-24-2026) | `src/global/push_tips.rs` `on_read_finish` |
| `PushTipsReadFinishRsp` | S->C | 24454 | retcode, push_tips_id | mapped | id and fields: dump name | `src/global/push_tips.rs` `on_read_finish` |
| `WatcherAllDataNotify` | S->C | 329 | watcher_list | mapped | id and fields: dump name | `src/client/mod.rs` `all_data`, `src/lib.rs` `login_burst` |
| `WatcherChangeNotify` | S->C | 682 | new_watcher_list, removed_watcher_list | mapped | id: dump name; fields: writer tags (new_watcher_list); writer tags, AstaPS (removed_watcher_list) | `src/client/mod.rs` `announce`, `announce_added`, `announce_removed` (callers: `src/global/mod.rs` `finish` and `on_quest_finished`; `src/api.rs`) |
| `WatcherEventNotify` | C->S | 29994 | watcher_id, add_progress | mapped | id and fields: dump name | `src/client/mod.rs` `on_event_notify` |
| `WatcherEventTypeNotify` | C->S | 27620 | param_list, watcher_trigger_type, add_progress | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: dump name (param_list, add_progress); field shape (watcher_trigger_type) | `src/client/mod.rs` `on_event_type_notify` |
| `CataLogFinishedGlobalWatcherAllDataNotify` | S->C | 1703 | finished_global_watcher_data_list | mapped | id and fields: dump name | src/global/mod.rs `catalog_all_data` |
| `CataLogNewFinishedGlobalWatcherNotify` | S->C | 25414 | new_finished_global_watcher_data_list | mapped | id and fields: dump name | src/global/mod.rs `notify_catalog_finished` |
| `WatcherEventStageNotify` | C->S | 6245 | watcher_id, stage, add_progress | mapped | id and fields: dump name | src/client/stage.rs `on_event_stage_notify` |

## open-shen-ecs

Folder `crates/open-shen-ecs`. The plugin runtime. It names client messages only in unit tests.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `PingReq` (26605): test sample in `src/outbox.rs`, `src/plugin.rs`.
- `PingRsp` (25763): test sample.
- `ServerTimeNotify` (8392): test sample.
- `PlayerTimeNotify` (28073): test sample.

## open-shen-bootstrap

Folder `crates/open-shen-bootstrap`. `src/health.rs` uses the internal `server.ping` `PingReq`/`PingRsp`, which share names with the client pair.

No rows: the component sends, handles or forwards no client message.

## open-shen-crypto

Folder `crates/open-shen-crypto`. Produces `server_rand_key`, `sign` and `secret_key_seed`, which the gate writes into `GetPlayerTokenRsp`.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `GetPlayerTokenRsp` (27808): named in the doc comment of `src/mt64.rs`; built in open-shen-gate.

## open-shen-transport

Folder `crates/open-shen-transport`. The tunnel and `GamePayload` carry any client packet by kind and body without reading a field.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `PlayerLoginRsp` (20835): named in the doc comment of `src/hotfix.rs`; the crate holds the `HotfixConfig` the game copies into it.
- `PingReq` (26605), `PingRsp` (25763): internal `server.ping`, which `src/broker/mod.rs` `serve_ping` answers; `PingReq` is also in a `GamePayload` golden test in `src/wire/payload.rs`.
- Internal social messages of the crate's own `proto/multi.proto`, not client commands: `AddBlacklistReq`/`Rsp`, `DeleteFriendReq`/`Rsp`, `RemoveBlacklistReq`/`Rsp`, `PullPrivateChatReq`/`Rsp`, `PullRecentChatReq`/`Rsp`.
- `proto/multi.proto` says the 7.2 client has no id for `GCGOperationRsp`; v72 maps it at 27313, so that comment is stale.

## open-shen-gate

Folder `src/open-shen-gate`. Decodes only the first packet, the login and the union, forwards every other client packet to the game by kind, and counts `CombatInvocationsNotify` and `AbilityInvocationsNotify` entries. It reads `PacketHead` `client_sequence_id`, `sent_ms`, `flags`, `decompressed_len`, `total_chunks_count` and writes the first two; `PacketHead` is the shared `packet_head.proto`.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AbilityInvocationsNotify` | both | 4433 | invokes | mapped | id and fields: dump name | `src/routing/forward.rs` `raw_invoke_arguments`, `src/session/outbound.rs` `left_out_arguments` (entries counted, never changed) |
| `CombatInvocationsNotify` | both | 5791 | invoke_list, client_sequence_id | mapped | id: dump name; fields: dump name (invoke_list); AstaPS (client_sequence_id) | `src/session/outbound.rs` `stamp_combat_seq` (appends the `client_sequence_id` field to a pushed notify, since the 7.2 client orders by it), `left_out_arguments`; `src/routing/forward.rs` `raw_invoke_arguments` |
| `GetPlayerTokenReq` | C->S | 24604 | ticket, client_rand_key, account_uid, account_token, client_ip_str, platform_type, key_id, channel_id, sub_channel_id | mapped | id: dump name; fields: dump name (ticket, client_rand_key, account_uid, account_token, platform_type, key_id, channel_id, sub_channel_id); AstaPS (client_ip_str) | `src/session/detect.rs` `detect_among`, `src/routing/token.rs` `check_request` / `success_response`, `src/routing/mod.rs` `on_client_packet` |
| `GetPlayerTokenRsp` | S->C | 27808 | retcode, uid, account_uid, token, key_id, client_ip_str, platform_type, channel_id, sub_channel_id, country_code, client_version_random_key, secret_key_seed, server_rand_key, sign, black_uid_end_time, msg, account_type, birthday, gm_uid, is_guest, reg_platform, tag | mapped | id: dump name; fields: dump name (retcode, uid, account_uid, token, key_id, platform_type, channel_id, sub_channel_id, secret_key_seed, server_rand_key, black_uid_end_time, msg, account_type, birthday, gm_uid, is_guest, reg_platform, tag); AstaPS (client_ip_str, country_code, client_version_random_key, sign) | `src/routing/token.rs` `success_response` / `refusal_response` / `send_response` |
| `PingReq` | C->S | 26605 | none | mapped | id: dump name | `src/session/inbound.rs` `split` (refused inside a union; otherwise forwarded unread) |
| `PlayerLoginReq` | C->S | 23172 | token, target_uid, account_uid, gm_uid, account_type, channel_id, sub_channel_id, is_guest, tag, country_code*, reg_platform, birthday, is_editor, client_token*, client_port*, is_transfer, target_home_owner_uid, target_home_param* | partial | id: dump name; fields: dump name (token, target_uid, account_uid, channel_id, sub_channel_id, is_guest, tag, birthday; gm_uid, account_type, reg_platform, is_transfer and target_home_owner_uid by the obfuscated names they share with the token and login replies); field shape (is_editor); not mapped: country_code, client_token, client_port, target_home_param; the 7.2 client never sends `client_token`; the gate fills it from the session's KCP token (b11de853e) and the other starred fields on the way to the game (009) | `src/routing/login.rs` `on_login_request` / `overwrite_session_fields` / `zero_transfer_fields`, `src/routing/transfer.rs` `replayed_login` |
| `PlayerLoginRsp` | S->C | 20835 | retcode | mapped | id and fields: dump name | `src/routing/login.rs` `send_login_refusal` |
| `ServerDisconnectClientNotify` | S->C | 94 | data | mapped | id and fields: dump name | `src/routing/kick.rs` `game_kick` (only when the client's version has the id) |
| `UnionCmdNotify` | C->S | 24007 | cmd_list | mapped | id and fields: dump name | `src/session/inbound.rs` `split` |
| `SceneInitFinishReq` | C->S | 4905 | none | mapped | id: dump name | src/session/inbound.rs `rtt_stamp` (stamps the KCP rtt on the head; the body is forwarded unread) |

Named here, catalogued elsewhere:

- `PingRsp` (25763): named in tests.
- `PlayerSetPauseReq` (28734): named in tests.
- `EnterSceneReadyReq` (5046): named in tests.
- `EnterSceneDoneReq` (1017): named in tests.
- `PostEnterSceneReq` (1696): named in tests, and by the `proto remap` command in `src/proto_ops.rs`.

## open-shen-node

Folder `src/open-shen-node`. `src/service.rs` uses the internal `server.ping` pair (`PingReq`/`PingRsp`, which share names with the client pair); the node never reads or writes a client message.

No rows: the component sends, handles or forwards no client message.

## open-shen-multi

Folder `src/open-shen-multi`. Only the card game hosts client messages (`src/gcg/`), built in base encoding for the game server to forward. The social, mail, matching, activity and blueprint services use internal messages.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `GCGAskDuelRsp` | S->C | 27205 | duel (`GCGDuel`, `GCGPlayerField`, `GCGZone`, `GCGCard`, `GCGPhase`, `GCGOpTimer`, `GCGControllerShowInfo`) | mapped | id: cmd id getter; fields: writer tags (duel); `GCGDuel` and the zone, card, phase, timer and show info types `duel_snapshot` fills map every field it writes | `src/gcg/room.rs` `Room::ask`, `src/gcg/wire.rs` `duel_snapshot`, `src/gcg/service.rs` `ask` |
| `GCGGameBriefDataNotify` | S->C | 8691 | gcg_brief_data (GCGGameBriefData: player_brief_list, game_uid*, verify_code*, business_type, game_id; GCGPlayerBriefData: profile_picture, card_id_list, card_face_map, nick_name, controller_id, uid), is_new_game | partial | id: field shape (likely); fields: field shape (gcg_brief_data, is_new_game); not mapped: `GCGGameBriefData.game_uid`, `verify_code` | `src/gcg/service.rs` `brief_payload`, `src/gcg/wire.rs` `brief` |
| `GCGHeartBeatNotify` | S->C | 5990 | server_seq | mapped | id and fields: dump name | `src/gcg/room.rs` `heartbeats` |
| `GCGMessagePackNotify` | S->C | 24089 | msg_pack_list (GCGMessagePack: msg_list, action_type, controller_id; GCGMsgPhaseChange: before_phase, after_phase, allow_controller_list, allow_controller_map*, detail; GCGMsgAddCards: card_guid_list, zone, controller_id, reason; GCGMsgRemoveCards: card_guid_list, controller_id, reason, zone; GCGMsgMoveCard: fail_guid_list, card_guid_list, to, reason, controller_id, from; GCGMsgNewCard: card; GCGMsgCardUpdate: card; GCGMsgCardHenshin: card; GCGCard: skill_id_list, token_list, id, controller_id, face_type, guid, is_show, tag_list; GCGMsgSelectOnStage: reason, controller_id, card_guid; GCGMsgSelectOnStageByEffect: controller_id, skill_id, card_guid; GCGMsgDiceRoll: dice_side_list, controller_id, dice_num; GCGMsgDiceReroll: dice_side_list, select_dice_index_list, controller_id; GCGMsgCostDice: select_dice_index_list, controller_id, reason; GCGMsgAddDice: before_dice_map, dice_map, change_count, controller_id, reason; GCGMsgTokenChange: before, card_guid, reason, after, token_type; GCGMsgUseSkill: skill_id, card_guid; GCGMsgUseSkillEnd: card_guid, skill_id; GCGMsgSkillResult: detail_list, from_result_seq*, last_hp*, result_seq*, before_hp*, skill_id, target_card_guid, damage, effect_element, src_card_guid*; GCGMsgNoDamageSkillResult: detail_list, target_card_guid*, effect_element*, skill_id, src_card_guid*, result_seq*, from_result_seq*; GCGMsgReactionBegin: skill_id, card_guid; GCGMsgReactionEnd: skill_id; GCGMsgModifyAdd: card_guid_list, controller_id, reason, owner_card_guid; GCGMsgModifyRemove: card_guid_list, reason, controller_id, owner_card_guid; GCGMsgPass: controller_id; GCGMsgUpdateController: allow_controller_list, allow_controller_map*; GCGMsgDuelDataChange: round; GCGMsgClientPerform: param_list, perform_type; GCGMsgCharDie: controller_id, card_guid; GCGMsgGameOver: end_reason, win_controller_id; GCGMsgCostRevise: cost_revise, controller_id; GCGMsgPVEIntentionInfo: intention_map; GCGMsgPVEIntentionChange: change_intention_list, change_type; GCGMsgOpTimer: controller_id, time_stamp, phase, begin_time), server_seq | partial | id and fields: dump name; nested fields marked `*` are not mapped | `src/gcg/wire.rs` `pack_notify` / `message_pack` / `message`, `src/gcg/room.rs` `broadcast` |
| `GCGOperationReq` | C->S | 21496 | op, op_seq | mapped | id: dump name; fields: dump name (op); writer tags, dump name (op_seq) | `src/gcg/service.rs` `operate`, `src/gcg/wire.rs` `operation_from` |
| `GCGSkillPreviewNotify` | S->C | 20893 | skill_preview_list, skill_target_preview_list, change_onstage_preview_list, onstage_card_guid, controller_id | mapped | id: sender match against an older client; fields: writer tags (skill_preview_list, change_onstage_preview_list); field shape (skill_target_preview_list); field shape (likely) (onstage_card_guid); dump name (controller_id) | src/gcg/wire.rs `skill_preview_notify` |

Named here, catalogued elsewhere:

- `GCGOperationRsp` (27313): multi returns `op_seq` and `retcode` with each operation's packs; feature-gcg `on_push` sends the reply.
- Internal social messages imported from the transport's proto in `src/social/service.rs`: `AddBlacklistReq`/`Rsp`, `DeleteFriendReq`/`Rsp`, `RemoveBlacklistReq`/`Rsp`, `PullPrivateChatReq`/`Rsp`, `PullRecentChatReq`/`Rsp`.

## open-shen-protobuf-compiler

Folder `crates/open-shen-protobuf-compiler`. A build-time code generator; the names below are test input and manifest data.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `GetPlayerTokenReq` (24604): the `first_packets` entry of every version in `protocol.toml`.
- `CombatInvocationsNotify` (5791): schema fragment in test strings.
- `PingReq` (26605): schema fragment in test strings.
- `PingRsp` (25763): test input in `src/correlate.rs` and `src/ir/mod.rs`.

## open-shen-protobuf-fixtures

Folder `crates/open-shen-protobuf-fixtures`. Synthetic schemas laid out like the real protocol. `PingReq`, `PingRsp`, `CombatInvocationsNotify`, `SceneEntityAppearNotify` and `EnterSceneDoneRsp` there are test definitions with their own numbers.

No rows: the component sends, handles or forwards no client message.

## open-shen-resources

Folder `crates/open-shen-resources`. The pack reader names client messages only in doc comments.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `UnlockTransPointReq` (20494): doc comment of `TransPointType` in `src/binout/scene/point.rs`; the game seam handles it.
- `UseItemReq` (2122): doc comment of `max_use_count` in `src/excel/item/mod.rs`; the game seam handles it.
- `DungeonDataNotify` (29727), `EvtDestroyServerGadgetNotify` (29377), `GetBattlePassProductReq` (21283), `WidgetQuickHitTreeReq` (7605): doc comments in `src/excel/` and `src/binout/`.

## open-shen-feature-activity

Folder `crates/open-shen-feature-activity`. Stub rows come from one macro in `src/handlers/stubs.rs`: every `Req` there is a fallback a plugin handler replaces, every `Rsp` carries only `retcode` `ACTIVITY_CLOSE`. `ActivityInfo` is written by `src/info/mod.rs` `activity_info`, except `is_starting`, which `src/calendar/lifecycle.rs` `send_changes` sets on the start notify.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `ActivityBannerClearReq` | C->S | 26842 | activity_id, schedule_id | mapped | id: cmd id getter, sender match (the banner page's close, 009 11-27); fields: dump name | `src/handlers/mod.rs` `on_banner_clear` |
| `ActivityBannerClearRsp` | S->C | 28239 | activity_id, schedule_id, retcode | mapped | id and fields: dump name | `src/handlers/mod.rs` `on_banner_clear` |
| `ActivityCondStateChangeNotify` | S->C | 26073 | activity_id, schedule_id, meet_cond_list, expire_cond_list, activated_sale_id_list | mapped | id: dump name; fields: dump name (activity_id, schedule_id, activated_sale_id_list); writer tags, sender match against an older client (meet_cond_list, expire_cond_list: the 6.7 handler passes them to the same cond setter) | `src/cond/mod.rs` `update_record_conds` (from `update_conds`, `src/calendar/lifecycle.rs`, `src/activities/vintage/mod.rs`, `src/activities/luminance.rs`, `src/activities/find_hilichurl.rs`); also `src/progress/watcher.rs` `on_progressed`, `take_watcher_reward` and `src/progress/score.rs` `add_score`, `take_score_reward` through `update_conds` |
| `ActivityInfoNotify` | S->C | 3191 | activity_info (ActivityInfo: meet_cond_list, expire_cond_list, is_starting*, is_banner_cleared*) | partial | id and fields: dump name; writer tags (ActivityInfo meet_cond_list, expire_cond_list: the activity apply passes them to the cond setter); nested fields marked `*` are not mapped; 079 "Activity schedules and conditions" | `src/info/mod.rs` `send_info` (kinds: `src/activities/channeller_slab/mod.rs`, `src/activities/char_amusement.rs`, `src/activities/find_hilichurl.rs`, `src/activities/lantern_rite.rs`, `src/activities/luminance.rs`, `src/activities/vintage/mod.rs`, `src/activities/vintage/camp.rs`), `src/handlers/mod.rs` `notify_schedule`, `src/calendar/lifecycle.rs` `send_changes`, `src/info/push_tips.rs`, `src/activities/expedition/mod.rs`, `src/activities/fungus_fighter/mod.rs` |
| `ActivityPlayOpenAnimNotify` | C->S | 1920 | activity_id | mapped | id: cmd id getter, field shape (the activity module's sender, 009 11-27 second pass); fields: dump name; `ActivityInfo` reports the played state at 10 (009 open question 8) | `src/handlers/mod.rs` `on_play_open_anim` |
| `ActivityScheduleInfoNotify` | S->C | 23766 | activity_schedule_list | mapped | id and fields: dump name | `src/handlers/mod.rs` `notify_schedule`, `src/calendar/lifecycle.rs` `send_changes`, `src/info/mod.rs` `schedule_list` |
| `ActivitySelectAvatarCardReq` | C->S | 4473 | activity_id, reward_id | mapped | id and fields: dump name | `src/handlers/mod.rs` `on_select_avatar_card` |
| `ActivitySelectAvatarCardRsp` | S->C | 22998 | activity_id, reward_id, retcode | mapped | id and fields: dump name | `src/handlers/mod.rs` `on_select_avatar_card` |
| `ActivityTakeScoreRewardReq` | C->S | 25112 | activity_id, reward_config_id | mapped | id and fields: dump name | `src/handlers/mod.rs` `on_take_score_reward`, `src/progress/score.rs` `take_score_reward` |
| `ActivityTakeScoreRewardRsp` | S->C | 178 | activity_id, reward_config_id, retcode | mapped | id and fields: dump name | `src/handlers/mod.rs` `on_take_score_reward` |
| `ActivityTakeWatcherRewardBatchReq` | C->S | 24101 | activity_id, watcher_id_list | mapped | id: cmd id getter; fields: dump name (activity_id, watcher_id_list) | `src/handlers/mod.rs` `on_take_watcher_reward_batch` |
| `ActivityTakeWatcherRewardBatchRsp` | S->C | 8777 | activity_id, watcher_id_list, item_list, retcode | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (activity_id, watcher_id_list, item_list, retcode) | `src/handlers/mod.rs` `on_take_watcher_reward_batch` |
| `ActivityTakeWatcherRewardReq` | C->S | 1504 | activity_id, watcher_id | mapped | id: cmd id getter; fields: dump name (activity_id, watcher_id) | `src/handlers/mod.rs` `on_take_watcher_reward`, `src/progress/watcher.rs` `take_watcher_reward` |
| `ActivityTakeWatcherRewardRsp` | S->C | 6246 | activity_id, watcher_id, retcode | mapped | id and fields: dump name | `src/handlers/mod.rs` `on_take_watcher_reward` |
| `ActivityUpdateWatcherNotify` | S->C | 24207 | activity_id, watcher_info | mapped | id and fields: dump name | `src/progress/watcher.rs` `send_watcher` |
| `AkaFesRhythmFinishPlayReq` | C->S | none | none | missing | absent from the 7.2 client: its export class (score, is_success, level_id) has no cmd id, and no command holds the three (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `AkaFesRhythmFinishPlayRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: its export class has no cmd id (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `BartenderCancelOrderReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `BartenderCancelOrderRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `BartenderCompleteOrderReq` | C->S | none | none | missing | no 7.2 type paired with this name; 1054 is `QuestCheckReq` (009 12-03) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `BartenderCompleteOrderRsp` | S->C | none | retcode* | missing | unpaired: the dump's `BartenderCompleteOrderRsp` 22650 is `QuestCheckRsp` (009 12-03) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `BartenderGetFormulaReq` | C->S | none | none | missing | the 7.2 dump has the type but no cmd id, and its Rsp has no 7.2 type | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `BartenderGetFormulaRsp` | S->C | none | retcode* | missing | no 7.2 type: 3364, once paired with it, is the tower defense enter reply (009 11-27 third pass) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `BlessingAcceptGivePicReq` | C->S | none | none | missing | absent from the 7.2 client: the export's two classes holding only `uid` and `index` have no cmd id, and no command holds the pair (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `BlessingAcceptGivePicRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `BonusActivityInfoReq` | C->S | 27856 | none | mapped | id: cmd id getter | `src/activities/op/bonus.rs` `on_bonus_activity_info` |
| `BonusActivityInfoRsp` | S->C | 867 | bonus_activity_info_list (BonusActivityInfo: bonus_activity_id, state) | mapped | id and fields: dump name | `src/activities/op/bonus.rs` `on_bonus_activity_info` |
| `ChannelerSlabEnterLoopDungeonReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannelerSlabEnterLoopDungeonRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ChannelerSlabLoopDungeonSelectConditionReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannelerSlabLoopDungeonSelectConditionRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ChannelerSlabLoopDungeonTakeFirstPassRewardReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannelerSlabLoopDungeonTakeFirstPassRewardRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ChannelerSlabSaveAssistInfoReq` | C->S | none | none | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannelerSlabSaveAssistInfoRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ChannellerSlabLoopDungeonSelectConditionReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannellerSlabLoopDungeonSelectConditionRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ChannellerSlabLoopDungeonTakeFirstPassRewardReq` | C->S | none | none | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannellerSlabLoopDungeonTakeFirstPassRewardRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ChannellerSlabSaveAssistInfoReq` | C->S | none | none | missing | no 7.2 type paired with this name; the dump's one assist save pair is pinned to the `ChannelerSlab` spelling (`v72/raw/nameTranslation.txt`), so this spelling has no 7.2 type | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ChannellerSlabSaveAssistInfoRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name; the dump's one assist save pair is pinned to the `ChannelerSlab` spelling (`v72/raw/nameTranslation.txt`), so this spelling has no 7.2 type | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `CoinCollectChooseSkillReq` | C->S | none | none | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id, and no command holds `choose_skill_no` (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `CoinCollectChooseSkillRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `CrystalLinkEnterDungeonReq` | C->S | none | none | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `CrystalLinkEnterDungeonRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `EchoShellTakeRewardReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `EchoShellTakeRewardRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `EffigyChallengeV2ChooseSkillReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `EffigyChallengeV2ChooseSkillRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ElectroherculesBattleSelectDifficultyReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ElectroherculesBattleSelectDifficultyRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `EnterChessDungeonReq` | C->S | none | none | missing | the 7.2 dump has the type but no cmd id; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `EnterChessDungeonRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `EnterTrialAvatarActivityDungeonReq` | C->S | 20741 | trial_avatar_index_id, activity_id, enter_point_id | mapped | id: field shape (the only 7.2 class holding the obfuscated `trial_avatar_index_id`, `activity_id` and `enter_point_id` together); its Rsp is mapped (29493) | src/seam/activity/dungeon.rs `enter_trial_avatar_activity_dungeon`; src/activities/trial_avatar.rs `start_trial_avatar` |
| `EnterTrialAvatarActivityDungeonRsp` | S->C | 29493 | retcode, activity_id, trial_avatar_index_id | mapped | id and fields: dump name | src/seam/activity/dungeon.rs `enter_trial_avatar_activity_dungeon` |
| `EquipRoguelikeRuneReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `EquipRoguelikeRuneRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ExpeditionChallengeEnterRegionNotify` | S->C | none | id*, is_puzzle_finished* | missing | no 7.2 type paired with this name | `src/activities/expedition/mod.rs` `enter_region` |
| `ExpeditionStartReq` | C->S | none | none | missing | no 7.2 type paired with this name; 062: no 7.2 command, the 7.2 client cannot reach it | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `ExpeditionStartRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `FleurFairMusicGameSettleReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `FleurFairMusicGameSettleRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `FleurFairMusicGameStartReq` | C->S | none | none | missing | absent from the 7.2 client: the export has no class of its shape and no command holds `music_basic_id`'s obfuscated name (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `FleurFairMusicGameStartRsp` | S->C | none | retcode* | missing | absent from the 7.2 client, as its request (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `FleurFairReplayMiniGameReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `FleurFairReplayMiniGameRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `FungusCultivateReq` | C->S | none | none | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `FungusCultivateRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `FungusRenameReq` | C->S | none | none | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `FungusRenameRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `GachaActivityTakeRewardReq` | C->S | none | none | missing | absent from the 7.2 client: its export class (the robot map alone) has no cmd id, and no command holds the map's obfuscated name (009 11-27 census) | `src/activities/gacha_activity.rs` `on_take_reward` (official `onTakeReward`) |
| `GachaActivityTakeRewardRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: its export class (retcode and the robot map) has no cmd id (009 11-27 census) | `src/activities/gacha_activity.rs` `on_take_reward` |
| `GearActivityFinishPlayPictureReq` | C->S | none | none | missing | absent from the 7.2 client: no command has its shape or its reply's field names (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `GearActivityFinishPlayPictureRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `GetActivityInfoReq` | C->S | 22947 | activity_id_list | mapped | id: cmd id getter, logged packets; fields: writer tags, logged packets, field shape (activity_id_list) | `src/handlers/mod.rs` `on_get_activity_info` |
| `GetActivityInfoRsp` | S->C | 26746 | activity_info_list (ActivityInfo: meet_cond_list, expire_cond_list, is_starting*, is_banner_cleared*), activated_sale_id_list | partial | id: cmd id getter; fields: writer tags (activity_info_list, activated_sale_id_list); nested fields marked `*` are not mapped; 079 "Activity schedules and conditions" | `src/handlers/mod.rs` `on_get_activity_info`, `src/info/mod.rs` `activity_info` |
| `GetBonusActivityRewardReq` | C->S | 4668 | bonus_activity_id | mapped | id: cmd id getter; fields: dump name (bonus_activity_id); the uint32 at 1 has no base field and is ignored | `src/activities/op/bonus.rs` `on_get_bonus_activity_reward` |
| `GetBonusActivityRewardRsp` | S->C | 8909 | bonus_activity_info_list, retcode | mapped | id and fields: dump name | `src/activities/op/bonus.rs` `on_get_bonus_activity_reward` |
| `GetSignInRewardReq` | C->S | 7846 | none | mapped | id: dump name | `src/activities/op/sign_in.rs` `on_get_sign_in_reward` |
| `GetSignInRewardRsp` | S->C | 9501 | retcode | mapped | id and fields: dump name | `src/activities/op/sign_in.rs` `on_get_sign_in_reward` (`OP_ACTIVITY_NOT_OPEN`) |
| `GravenInnocencePhotoFinishReq` | C->S | none | none | missing | absent from the 7.2 client: no command holds `object_id` (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `GravenInnocencePhotoFinishRsp` | S->C | none | retcode* | missing | absent from the 7.2 client, as its request (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `LanternRiteDoFireworksReformReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `LanternRiteDoFireworksReformRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ReceivedTrialAvatarActivityRewardReq` | C->S | 20742 | trial_avatar_index_id | mapped | id and fields: client (sender) | src/seam/activity/trial_avatar.rs `received_trial_avatar_activity_reward`; src/activities/trial_avatar.rs `receive_reward` |
| `ReceivedTrialAvatarActivityRewardRsp` | S->C | 23468 | retcode, trial_avatar_index_id, activity_id | mapped | id and fields: dump name | src/seam/activity/trial_avatar.rs `received_trial_avatar_activity_reward` |
| `RogueSwitchAvatarReq` | C->S | 1365 | onstage_avatar_guid_list, cur_avatar_guid, dungeon_id*, cell_id* | partial | id: cmd id getter, sender match (a team page's swap, 009 12-01), AstaPS; fields: writer tags, field shape; the 7.2 class has no dungeon or room id, so the spring check refuses it | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `RogueSwitchAvatarRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SalesmanTakeRewardReq` | C->S | 23930 | none | mapped | id: dump name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE` although 7.2 maps it) |
| `SalesmanTakeRewardRsp` | S->C | 28712 | retcode | mapped | id and fields: dump name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SeaLampContributeItemReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SeaLampContributeItemRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SeaLampTakeContributionRewardReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SeaLampTakeContributionRewardRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SeaLampTakePhaseRewardReq` | C->S | none | none | missing | absent from the 7.2 client: its two shape candidates are a post-3.4 command (34102) and a generic activity module request (25678), 009 11-27 second pass | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SeaLampTakePhaseRewardRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SelectAsterMidDifficultyReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SelectAsterMidDifficultyRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SelectEffigyChallengeConditionReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SelectEffigyChallengeConditionRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SignInInfoReq` | C->S | 28108 | none | mapped | id: cmd id getter | `src/activities/op/sign_in.rs` `on_sign_in_info` |
| `SignInInfoRsp` | S->C | 27018 | none | mapped | id: cmd id getter | `src/activities/op/sign_in.rs` `on_sign_in_info` (empty list) |
| `SpiceActivityFinishMakeSpiceReq` | C->S | none | none | missing | absent from the 7.2 client: its export class has no cmd id, and no command holds its material list or turn count names (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SpiceActivityFinishMakeSpiceRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `StartArenaChallengeLevelReq` | C->S | none | none | missing | the 7.2 client has no such class: 7.1 had it on 26836, and the 7.2 arena levels start on a newer pair, `CheckArenaChallengeLevelReq` (21238) then `EnterArenaChallengeLevelReq` (1151), which the game seam answers (009 11-27) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `StartArenaChallengeLevelRsp` | S->C | none | retcode* | missing | the 7.2 client has no such class: 7.1 had it on 21838, and the 7.2 arena levels start on a newer pair, answered on `CheckArenaChallengeLevelRsp` (8517) and `EnterArenaChallengeLevelRsp` (28646) by the game seam (009 11-27) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `StartBuoyantCombatGalleryReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `StartBuoyantCombatGalleryRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `StartRogueDiaryPlayReq` | C->S | none | none | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `StartRogueDiaryPlayRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name; 062: no 7.2 command | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `SumoSwitchTeamReq` | C->S | none | none | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id, and no command holds `activity_id` with `stage_id` (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `SumoSwitchTeamRsp` | S->C | none | retcode* | missing | absent from the 7.2 client, as its request (009 11-27 census) | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `TakeEffigyFirstPassRewardReq` | C->S | none | none | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `TakeEffigyFirstPassRewardRsp` | S->C | none | retcode* | missing | the 7.2 dump has the type but no cmd id | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `TriggerRoguelikeRuneReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `TriggerRoguelikeRuneRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `UpdateSalvageBundleMarkReq` | C->S | none | none | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id, and no command holds `challenge_type` (009 11-27 census); 062: no 7.2 command, stays stubbed | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `UpdateSalvageBundleMarkRsp` | S->C | none | retcode* | missing | absent from the 7.2 client: the 7.2 dump has the type but no cmd id (009 11-27 census); 062: no 7.2 command, stays stubbed | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `UpgradeRoguelikeShikigamiReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `UpgradeRoguelikeShikigamiRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `VintageMarketDeliverItemReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `VintageMarketDeliverItemRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `VintageMarketFinishStorePlayReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `VintageMarketFinishStorePlayRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `VintageMarketStartStorePlayReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `VintageMarketStartStorePlayRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `VintageMarketStoreChooseStrategyReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `VintageMarketStoreChooseStrategyRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `VintageMarketStoreUnlockSlotReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `VintageMarketStoreUnlockSlotRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `VintageMarketStoreViewStrategyReq` | C->S | none | none | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (fallback; answers `ACTIVITY_CLOSE`) |
| `VintageMarketStoreViewStrategyRsp` | S->C | none | retcode* | missing | no 7.2 type paired with this name | `src/handlers/stubs.rs` `register_stubs` (`ACTIVITY_CLOSE`) |
| `ActivityCoinInfoNotify` | S->C | 2175 | activity_id, schedule_id, activity_coin_map | mapped | id and fields: dump name | src/info/mod.rs `send_coin_info` |
| `ActivitySaleChangeNotify` | S->C | 6654 | sale_id, is_close | mapped | id and fields: dump name | src/sale.rs `change` |
| `MistTrialSelectAvatarAndEnterDungeonReq` | C->S | 9887 | trial_id, select_trial_avatar_id_list, select_avatar_index_list | mapped | id: cmd id getter, writer tags; fields: writer tags (trial_id, select_avatar_index_list); writer tags (likely) (select_trial_avatar_id_list) | src/activities/mist_trial.rs `start_mist_trial`, `picks_of` |
| `MistTrialSettleNotify` | S->C | 1059 | dungeon_scene_id, first_pass_time, best_avatar_list, best_hit_avatar | mapped | id and fields: dump name | src/activities/mist_trial.rs `gallery_settled` |
| `TreasureMapDetectorDataNotify` | S->C | 9329 | data | mapped | id and fields: dump name | src/activities/treasure_map.rs `broadcast` |

Named here, catalogued elsewhere:

- `ChannellerSlabEnterLoopDungeonReq` (no 7.2 id): named in the `src/handlers/stubs.rs` test; the game handles it.
- `EffigyChallengeV2EnterDungeonReq` (no 7.2 id): named in the `src/handlers/stubs.rs` test; the game handles it.
- `StartEffigyChallengeReq` (no 7.2 id): named in the `src/handlers/stubs.rs` test; the game handles it.
- `ExpeditionChallengeFinishedNotify` (no 7.2 id): named in a comment; base gives it no command.
- `VintagePresentFinishNotify` (no 7.2 id): named in a comment; base gives it no command.
- `ItemParam` and `GadgetGeneralRewardInfo` are shared `define.proto` types: one numbering across versions.

## open-shen-script-feature-activity

Folder `crates/open-shen-script-feature-activity`. `ScriptLib` bindings for activities; the notifies are sent from them or by the crates they call.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `ActivityCondStateChangeNotify` | S->C | 26073 | activity_id, schedule_id, meet_cond_list, expire_cond_list, activated_sale_id_list | mapped | id: dump name; fields: dump name (activity_id, schedule_id, activated_sale_id_list); writer tags, sender match against an older client (meet_cond_list, expire_cond_list: the 6.7 handler passes them to the same cond setter) | indirect through `open-shen-feature-activity` `update_record_conds`: `src/activities/find_hilichurl.rs` `finish_hilichurl_level`, `src/bundle_play.rs` (vintage present finish, luminance stage finish); `src/exhibition.rs` exhibition writes, through the watcher |
| `ActivityInfoNotify` | S->C | 3191 | activity_info (ActivityInfo: meet_cond_list, expire_cond_list, is_starting*, is_banner_cleared*) | partial | id and fields: dump name; writer tags (ActivityInfo meet_cond_list, expire_cond_list: the activity apply passes them to the cond setter); nested fields marked `*` are not mapped; 079 "Activity schedules and conditions" | indirect through `open-shen-feature-activity` `send_info`: `src/activity.rs` `try_record_push_tips`, `src/activities/expedition.rs` `finish`, `src/activities/find_hilichurl.rs`, `src/bundle_play.rs` |
| `ActivityUpdateWatcherNotify` | S->C | 24207 | activity_id, watcher_info | mapped | id and fields: dump name | indirect through `open-shen-feature-activity` watchers: `src/exhibition.rs` (exhibition writes move exhibition watchers) |
| `CommonPlayerTipsNotify` | S->C | 25872 | notify_type, text_map_id_list | mapped | id and fields: dump name | `src/activities/find_hilichurl.rs` `finish_hilichurl_level` (to the scene players) |
| `ExpeditionChallengeEnterRegionNotify` | S->C | none | id*, is_puzzle_finished* | missing | no 7.2 type paired with this name | indirect through `open-shen-feature-activity` `activities::expedition::enter_region`: `src/activities/expedition.rs` `enter_region` |
| `MistTrialDunegonFailNotify` | S->C | 22339 | dungeon_id | mapped | id and fields: dump name | `src/activities/mist_trial.rs` `fail_dungeon_challenge` |
| `MistTrialFloorLevelNotify` | S->C | 29696 | dungeon_scene_id, floor_level | mapped | id: field shape (the only 7.2 class beside `MistTrialSettleNotify` holding the obfuscated `dungeon_scene_id`); fields: dump name (dungeon_scene_id); field shape (floor_level) | `src/activities/mist_trial.rs` `set_floor_level` |

Named here, catalogued elsewhere:

- `CrystalLinkEnterDungeonReq` (no 7.2 id): named in an error string; stubbed in feature-activity.
- `DigActivityMarkPointChangeNotify` (no 7.2 id): named in a log line of `src/activities/dig.rs`; not sent.
- `GadgetGeneralRewardInfoNotify` (23495): asserted not sent in `src/activities/aster.rs`, `src/activities/effigy.rs` tests; the gadgets carry `GeneralReward` and world-gadget sends the notify on a co-op take.
- `TreasureSeelieCollectOrbsNotify` (no 7.2 id): named in code; base gives it no command.
- `DisableRoguelikeTrapNotify` (no 7.2 id): named in code; base gives it no command.
- `LunaRiteSacrificeReq` (no 7.2 id): named in code; base gives it no command.

## open-shen-player-quest

Folder `crates/open-shen-player-quest`. Quests, talks, givings, bargains, personal lines and daily tasks; the 24 request handlers are registered in `src/lib.rs`.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AddQuestContentProgressReq` | C->S | 6284 | content_type, param, add_progress | mapped | id and fields: dump name | `src/handlers.rs` `on_add_content_progress` |
| `AddQuestContentProgressRsp` | S->C | 816 | retcode, content_type | mapped | id and fields: dump name | `src/handlers.rs` `on_add_content_progress` |
| `AssociateInferenceWordReq` | C->S | 24350 | page_id, base_word_id, associate_word_id | mapped | id: cmd id getter, dump name, AstaPS; fields: writer tags (page_id); writer tags, field shape (base_word_id); writer tags, dump name, AstaPS (associate_word_id) | `src/pages/inference.rs` `on_associate` |
| `AssociateInferenceWordRsp` | S->C | 29444 | retcode, page_id, base_word_id, associate_word_id | mapped | id and fields: dump name | `src/pages/inference.rs` `on_associate` |
| `BargainOfferPriceReq` | C->S | 29926 | bargain_id, price | mapped | id: cmd id getter, AstaPS; fields: dump name (bargain_id); field shape (price) | `src/pages/bargain.rs` `on_offer_price` |
| `BargainOfferPriceRsp` | S->C | 3140 | retcode, result_param, bargain_result, cur_mood | mapped | id and fields: dump name | `src/pages/bargain.rs` `on_offer_price` |
| `BargainStartNotify` | S->C | 22198 | bargain_id, snapshot | mapped | id and fields: dump name | `src/pages/bargain.rs` `start` |
| `BargainTerminateNotify` | S->C | 5746 | bargain_id | mapped | id and fields: dump name | `src/pages/bargain.rs` `stop` |
| `CancelCoopTaskReq` | C->S | 26546 | chapter_id | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (chapter_id) | `src/story/coop.rs` `on_cancel_task` |
| `CancelCoopTaskRsp` | S->C | 3565 | retcode, chapter_id | mapped | id and fields: dump name | `src/story/coop.rs` `on_cancel_task` |
| `CancelFinishParentQuestNotify` | S->C | 5441 | parent_quest_id | mapped | id and fields: dump name | `src/notify.rs` `send_cancel_finished` |
| `ChapterStateNotify` | S->C | 21105 | chapter_id, chapter_state | mapped | id and fields: dump name | `src/chapter/mod.rs` `send_chapter` |
| `CoopChapterUpdateNotify` | S->C | 21311 | chapter_list | mapped | id and fields: dump name | `src/story/coop.rs` `refresh`, `notify_chapter` |
| `CoopDataNotify` | S->C | 7031 | chapter_list, viewed_chapter_list, cur_coop_point, is_have_progress | mapped | id and fields: dump name | `src/story/coop.rs` `notify_all` |
| `CoopProgressUpdateNotify` | S->C | 8104 | cur_coop_point, is_have_progress | mapped | id and fields: dump name | `src/story/coop.rs` `notify_progress` |
| `DailyTaskDataNotify` | S->C | 26315 | score_reward_id, is_taken_score_reward, finished_num | mapped | id and fields: dump name | `src/daily/mod.rs` `send_data` |
| `DailyTaskFilterCityReq` | C->S | 4468 | city_id | mapped | id: cmd id getter; fields: dump name, field shape (city_id) | `src/daily/mod.rs` `on_filter_city` |
| `DailyTaskFilterCityRsp` | S->C | 27919 | retcode, city_id | mapped | id and fields: dump name | `src/daily/mod.rs` `on_filter_city` |
| `DailyTaskProgressNotify` | S->C | 22202 | info | mapped | id and fields: dump name | `src/daily/mod.rs` `add_progress` |
| `DailyTaskScoreRewardNotify` | S->C | 26619 | reward_id | mapped | id and fields: dump name | `src/daily/mod.rs` `take_score_reward` |
| `DailyTaskUnlockedCitiesNotify` | S->C | 29345 | unlocked_city_list | mapped | id and fields: dump name | `src/daily/mod.rs` `notify_cities` |
| `FinishMainCoopReq` | C->S | 28348 | id, ending_save_point_id | mapped | id and fields: dump name | `src/story/coop.rs` `on_finish_main_coop` |
| `FinishMainCoopRsp` | S->C | 7808 | id, ending_save_point_id, retcode | mapped | id and fields: dump name | `src/story/coop.rs` `on_finish_main_coop` (always `FAIL`: no coop graph in the pack) |
| `FinishedParentQuestNotify` | S->C | 897 | parent_quest_list | mapped | id and fields: dump name | `src/notify.rs` `notify_all` |
| `FinishedParentQuestUpdateNotify` | S->C | 26691 | parent_quest_list | mapped | id and fields: dump name | `src/notify.rs` `send_parent_update` |
| `FinishedTalkIdListNotify` | S->C | 28276 | finished_talk_id_list | mapped | id and fields: dump name | `src/talk/mod.rs` `finished_notify` (login burst) |
| `GetAllActivatedBargainDataReq` | C->S | 26676 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | `src/pages/bargain.rs` `on_get_all_activated` |
| `GetAllActivatedBargainDataRsp` | S->C | 22497 | snapshot_list | mapped | id and fields: dump name | `src/pages/bargain.rs` `on_get_all_activated` |
| `GetBargainDataReq` | C->S | 27398 | bargain_id | mapped | id and fields: dump name | `src/pages/bargain.rs` `on_get_data` |
| `GetBargainDataRsp` | S->C | 25632 | retcode, snapshot, bargain_id | mapped | id and fields: dump name | `src/pages/bargain.rs` `on_get_data` |
| `GetParentQuestVideoKeyReq` | C->S | 2974 | parent_quest_id | mapped | id: cmd id getter; fields: writer tags, field shape (parent_quest_id) | `src/handlers.rs` `on_get_video_key` |
| `GetParentQuestVideoKeyRsp` | S->C | 9768 | retcode, parent_quest_id, video_key*, video_key_text, aes_key_text | partial | id: cmd id getter, AstaPS; fields: writer tags (retcode); writer tags, field shape (parent_quest_id); field shape (video_key_text, aes_key_text); not mapped: video_key; 7.2 carries the key as text in `video_key_text`; 079 "Parent quest video keys" | `src/handlers.rs` `on_get_video_key` |
| `GivingRecordChangeNotify` | S->C | 22665 | giving_record, is_deactive | mapped | id and fields: dump name | `src/giving.rs` `tell` |
| `GivingRecordNotify` | S->C | 27680 | giving_record_list | mapped | id and fields: dump name | `src/giving.rs` `notify_all` |
| `InterpretInferenceWordReq` | C->S | 22523 | page_id, word_id | mapped | id: cmd id getter; fields: writer tags, dump name (page_id, word_id) | `src/pages/inference.rs` `on_interpret` |
| `InterpretInferenceWordRsp` | S->C | 24741 | retcode, word_id, page_id | mapped | id and fields: dump name | `src/pages/inference.rs` `on_interpret` |
| `ItemGivingReq` | C->S | 3192 | giving_id, item_param_list | mapped | id: cmd id getter, dump name, AstaPS; fields: writer tags (giving_id, item_param_list) | `src/giving.rs` `on_item_giving` |
| `ItemGivingRsp` | S->C | 4706 | retcode, giving_id, giving_group_id | mapped | id and fields: dump name | `src/giving.rs` `on_item_giving` |
| `MainCoopFailNotify` | S->C | 22035 | chapter_id, textmap_id | mapped | id and fields: dump name | `src/story/coop.rs` `fail_maincoop` |
| `MainCoopUpdateNotify` | S->C | 29522 | main_coop_list | mapped | id and fields: dump name | `src/story/coop.rs` `notify_all`, `clear_progress` |
| `MetNpcIdListNotify` | S->C | 4368 | npc_first_met_id_list | mapped | id and fields: dump name | `src/talk/mod.rs` `notify_all` |
| `MiscRenameDataNotify` | S->C | 24709 | misc_rename_data (misc_rename_info_list: name, rename_id) | mapped | id: cmd id getter, AstaPS; fields: writer tags (009 12-03) | `src/pages/rename.rs` `on_rename_misc`, `notify_misc_names` |
| `NpcTalkReq` | C->S | 28616 | entity_id, talk_id, npc_entity_id | mapped | id and fields: dump name | `src/talk/mod.rs` `on_npc_talk` |
| `NpcTalkRsp` | S->C | 20221 | retcode, entity_id, cur_talk_id, npc_entity_id | mapped | id: dump name; fields: dump name (retcode, entity_id); field shape (cur_talk_id, npc_entity_id) | `src/talk/mod.rs` `on_npc_talk` |
| `ParentQuestInferenceDataNotify` | S->C | 26333 | parent_quest_id, inference_page_list | mapped | id and fields: dump name | `src/pages/inference.rs` `send_pages` |
| `PersonalLineAllDataReq` | C->S | 23596 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | `src/story/personal_line.rs` `on_all_data` |
| `PersonalLineAllDataRsp` | S->C | 24543 | retcode, can_be_unlocked_personal_line_list, ongoing_personal_line_list, locked_personal_line_list, legendary_key_count, cur_finished_daily_task_count | mapped | id: dump name; fields: dump name (retcode, locked_personal_line_list, legendary_key_count, cur_finished_daily_task_count); writer tags (can_be_unlocked_personal_line_list, ongoing_personal_line_list) | `src/story/personal_line.rs` `all_data` |
| `PersonalLineNewUnlockNotify` | S->C | 160 | personal_line_id_list | mapped | id and fields: dump name | `src/story/personal_line.rs` `refresh` |
| `QuestCheckDataNotify` | S->C | 20814 | parent_quest_id, check_record_list | mapped | id: cmd id getter; fields: writer tags (009 12-03) | `src/pages/check.rs` `clear` |
| `QuestCheckReq` | C->S | 1054 | parent_quest_id, check_id | mapped | id: cmd id getter, sender match against an older client (`ActorUtils.ActiveQuestCheck`); fields: writer tags (009 12-03) | `src/pages/check.rs` `on_check` |
| `QuestCheckRsp` | S->C | 22650 | check_id, total_point, parent_quest_id, retcode, bonus_id_list, is_success | mapped | id: cmd id getter; fields: writer tags, dump name (009 12-03) | `src/pages/check.rs` `on_check` |
| `QuestDelNotify` | S->C | 21564 | quest_id | mapped | id and fields: dump name | `src/notify.rs` `send_del` |
| `QuestGlobalVarNotify` | S->C | 2810 | var_list | mapped | id and fields: dump name | `src/vars/mod.rs` `set_global_var`, `send_all_global_vars` |
| `QuestListNotify` | S->C | 7876 | quest_list | mapped | id and fields: dump name | `src/notify.rs` `notify_all` |
| `QuestListUpdateNotify` | S->C | 24303 | quest_list | mapped | id and fields: dump name | `src/notify.rs` `send_list_update` |
| `QuestProgressUpdateNotify` | S->C | 4955 | quest_id, finish_progress_list, fail_progress_list* | partial | id and fields: dump name; not mapped: fail_progress_list | `src/content/mod.rs` `send_progress` |
| `QuestRenameAvatarReq` | C->S | 20095 | avatar_name, is_check, rename_id | mapped | id and fields: dump name | `src/pages/rename.rs` `on_rename_avatar` |
| `QuestRenameAvatarRsp` | S->C | 24045 | avatar_name, retcode, rename_id, is_check | mapped | id and fields: dump name | `src/pages/rename.rs` `on_rename_avatar` |
| `QuestRenameMiscReq` | C->S | 9338 | misc_rename_info (name, rename_id), is_check | mapped | id: cmd id getter, AstaPS; fields: writer tags (009 12-03) | `src/pages/rename.rs` `on_rename_misc` |
| `QuestRenameMiscRsp` | S->C | 27653 | rename_id, retcode, name, is_check | mapped | id: cmd id getter, AstaPS; fields: writer tags (009 12-03) | `src/pages/rename.rs` `on_rename_misc` |
| `QuestUpdateQuestTimeVarNotify` | S->C | none | time_var_map* | missing | no 7.2 type paired with this name; no 7.2 cmd id: no class with a cmd id getter carries `time_var_map` except `ParentQuest` (009); the gate drops this notify, time vars reach 7.2 only on `ParentQuest.time_var_map` | `src/vars/time.rs` `send_time_vars` (time vars also ride `ParentQuest.time_var_map`, `src/notify.rs`) |
| `QuestUpdateQuestVarNotify` | S->C | 2181 | parent_quest_id, quest_var, parent_quest_var_seq | mapped | id and fields: dump name | `src/vars/mod.rs` `send_quest_vars` |
| `QuestUpdateQuestVarReq` | C->S | 27263 | quest_id, parent_quest_id, parent_quest_var_seq, quest_var_op_list | mapped | id: dump name; fields: writer tags (quest_id, parent_quest_var_seq); writer tags, dump name (parent_quest_id); dump name (quest_var_op_list) | `src/vars/mod.rs` `on_update_quest_var`, `update_by_client` |
| `QuestUpdateQuestVarRsp` | S->C | 25328 | retcode, quest_id, parent_quest_id, parent_quest_var_seq | mapped | id and fields: dump name | `src/vars/mod.rs` `on_update_quest_var` |
| `RedeemLegendaryKeyReq` | C->S | 21489 | none | mapped | id: field shape (the empty 21489 request's only sender is the story key page's redeem action); its Rsp is mapped (25939) | `src/story/personal_line.rs` `on_redeem` |
| `RedeemLegendaryKeyRsp` | S->C | 25939 | legendary_key_count, retcode | mapped | id and fields: dump name | `src/story/personal_line.rs` `on_redeem` |
| `SaveMainCoopReq` | C->S | 20118 | id | mapped | id and fields: dump name | `src/story/coop.rs` `on_save_main_coop` |
| `SaveMainCoopRsp` | S->C | 20536 | id, retcode | mapped | id and fields: dump name | `src/story/coop.rs` `on_save_main_coop` (always `FAIL`: no coop graph in the pack) |
| `ServerCondMeetQuestListUpdateNotify` | S->C | 27761 | add_quest_id_list, del_quest_id_list | mapped | id: dump name; fields: writer tags (add_quest_id_list, del_quest_id_list) | `src/cond/meet.rs` `flush`, `notify_all` |
| `SetCoopChapterViewedReq` | C->S | 29066 | chapter_id | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (chapter_id) | `src/story/coop.rs` `on_set_viewed` |
| `SetCoopChapterViewedRsp` | S->C | 29832 | retcode, chapter_id | mapped | id and fields: dump name | `src/story/coop.rs` `on_set_viewed` |
| `ShowMessageNotify` | S->C | 25545 | msg_id | mapped | id and fields: dump name | `src/daily/mod.rs` `reward_one` |
| `StartCoopPointReq` | C->S | 5660 | coop_point | mapped | id and fields: dump name | `src/story/coop.rs` `on_start_point` |
| `StartCoopPointRsp` | S->C | 7276 | retcode, coop_point | mapped | id and fields: dump name | `src/story/coop.rs` `on_start_point` |
| `SubmitInferenceWordReq` | C->S | 28815 | page_id, word_id | mapped | id: cmd id getter; fields: writer tags (page_id); writer tags, dump name (word_id) | `src/pages/inference.rs` `on_submit` |
| `SubmitInferenceWordRsp` | S->C | 5160 | retcode, page_id, word_id, conclusion_id | mapped | id and fields: dump name | `src/pages/inference.rs` `on_submit` |
| `TakeBackGivingItemReq` | C->S | 9292 | giving_id | mapped | id and fields: dump name | `src/giving.rs` `on_take_back` |
| `TakeBackGivingItemRsp` | S->C | 29228 | retcode, giving_id | mapped | id and fields: dump name | `src/giving.rs` `on_take_back` |
| `TakeCoopRewardReq` | C->S | 2646 | reward_config_id | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (reward_config_id) | `src/story/coop.rs` `on_take_reward` |
| `TakeCoopRewardRsp` | S->C | 3619 | retcode, reward_config_id | mapped | id and fields: dump name | `src/story/coop.rs` `on_take_reward` |
| `TaskVarNotify` | S->C | 2634 | task_var_list | mapped | id and fields: dump name | `src/daily/mod.rs` `notify_vars` |
| `TribalChapterDataNotify` | S->C | 27792 | chapter_list | mapped | id: cmd id getter; fields: writer tags (chapter_list) | `src/chapter/tribal.rs` `notify_all` |
| `TribalChapterUpdateNotify` | S->C | 20150 | chapter | mapped | id: cmd id getter; fields: writer tags (chapter) | `src/chapter/tribal.rs` `chapter_changed` |
| `UnlockCoopChapterReq` | C->S | 687 | chapter_id | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (chapter_id) | `src/story/coop.rs` `on_unlock_chapter` |
| `UnlockCoopChapterRsp` | S->C | 27010 | retcode, chapter_id | mapped | id and fields: dump name | `src/story/coop.rs` `on_unlock_chapter` |
| `UnlockPersonalLineReq` | C->S | 28530 | personal_line_id | mapped | id: cmd id getter; fields: dump name, field shape (personal_line_id) | `src/story/personal_line.rs` `on_unlock` |
| `UnlockPersonalLineRsp` | S->C | 27915 | retcode, personal_line_id, level, chapter_id | mapped | id and fields: dump name | `src/story/personal_line.rs` `on_unlock` |
| `WorldOwnerDailyTaskNotify` | S->C | 27757 | task_list, finished_daily_task_num, filter_city_id | mapped | id: dump name; fields: dump name (task_list); AstaPS (finished_daily_task_num, filter_city_id) | `src/daily/mod.rs` `owner_notify` |
| `CoopPointUpdateNotify` | S->C | 1076 | coop_point | mapped | id and fields: dump name | src/story/coop.rs `finish_point` |
| `DailyAttendanceDataNotify` | S->C | 7297 | max_point, point, taken_reward_num, long_term_point | mapped | id: field shape; fields: field shape | src/daily/mod.rs `send_attendance` |
| `DailyAttendanceTakeRewardReq` | C->S | 27764 | none | mapped | id: cmd id getter | src/daily/mod.rs `on_take_attendance_reward` |
| `DailyAttendanceTakeRewardRsp` | S->C | 4259 | retcode, item_list | mapped | id: field shape; fields: dump name | src/daily/mod.rs `on_take_attendance_reward` |
| `TakeDailyTaskScoreRewardReq` | C->S | 20001 | is_claim_daily_attendance | mapped | id and fields: dump name | src/daily/mod.rs `on_take_score_reward` |
| `TakeDailyTaskScoreRewardRsp` | S->C | 7357 | retcode, item_list, is_claim_daily_attendance | mapped | id and fields: dump name | src/daily/mod.rs `on_take_score_reward` |

Named here, catalogued elsewhere:

- `AvatarAddNotify` (3231): sent by the player-core trial avatar helper (`src/exec/trial/mod.rs`); asserted in tests.
- `AvatarDelNotify` (7646): sent by the player-core trial avatar helper.
- `AvatarTeamUpdateNotify` (29481): sent by the player-core trial avatar helper.
- `AvatarRenameInfoNotify` (24921): sent by player-core `avatar::rename::notify_renames` (`src/pages/rename.rs`).
- `ItemAddHintNotify` (5662): sent by player-core `item::grant` for the parent quest reward (`src/lifecycle/reward.rs`).
- `PlayerPropNotify` (22660): sent by player-core `item::grant`.
- `StoreItemChangeNotify` (7608): sent by player-core `item::grant` (`src/exec/items.rs`, `src/lifecycle/reward.rs`, `src/giving.rs`).
- `StoreItemDelNotify` (24980): sent by player-core `item::remove`.
- `OpenStateChangeNotify` (22263): sent by player-core `open_state::set` (`src/exec/player.rs`).
- `ScenePointUnlockNotify` (9454): sent by player-core `scene_progress` for the point execs (`src/exec/player.rs`).
- `SceneTransToPointReq` (26942): named in a doc comment; the game seam raises the `ManualTransport` trigger `src/trigger.rs` reads.

## open-shen-script

Folder `crates/open-shen-script`. Core `ScriptLib` functions. The list below names the messages the bindings send through another crate where the tests or the function map show it; it is not every message a binding can cause.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `BeginCameraSceneLookNotify` | S->C | 7050 | look_pos, duration, is_force, is_recover_keep_current, is_allow_input, is_set_follow_pos, follow_pos, is_force_walk, is_change_play_mode, screen_x, screen_y, is_set_screen_xy, other_params, keep_rot_type, custom_radius, entity_id, is_abs_follow_pos, disable_protect, blend_type, blend_duration | mapped | id: dump name; fields: writer tags (look_pos, duration, is_force, is_recover_keep_current, is_set_follow_pos, follow_pos, is_force_walk, is_change_play_mode, screen_x, screen_y, is_set_screen_xy, keep_rot_type, custom_radius, entity_id, is_abs_follow_pos, disable_protect, blend_type, blend_duration); writer tags, field shape (is_allow_input, other_params) | `src/fns/client.rs` `begin_camera_scene_look` (`BeginCameraSceneLook`) |
| `BeginCameraSceneLookWithTemplateNotify` | S->C | 20452 | template_id, look_pos, follow_pos, follow_type, other_params, entity_id, duration, blend_duration, exit_duration | mapped | id: dump name; fields: writer tags (template_id, look_pos, follow_pos, follow_type, entity_id, duration, blend_duration, exit_duration); writer tags, field shape (other_params) | `src/fns/client.rs` `begin_camera_scene_look_with_template` (`BeginCameraSceneLookWithTemplate`) |
| `CloseCommonTipsNotify` | S->C | 5764 | none | mapped | id: dump name | `src/fns/client.rs` `close_common_tips` (`sendCloseCommonTipsToClient`) |
| `CommonPlayerTipsNotify` | S->C | 25872 | notify_type, text_map_id_list | mapped | id and fields: dump name | `src/fns/client.rs` `show_common_player_tips` (`ShowCommonPlayerTips`) |
| `DungeonShowReminderNotify` | S->C | 20868 | reminder_id | mapped | id and fields: dump name | `src/fns/client.rs` `show_reminder`, `show_reminder_by_uid`, `show_reminder_radius` (`ShowReminder*`) |
| `LuaEnvironmentEffectNotify` | S->C | 25685 | type, effect_alias, float_param_list, int_param_list | mapped | id and fields: dump name | `src/fns/client.rs` `set_environment_effect_state` (`SetEnvironmentEffectState`) |
| `LuaSetOptionNotify` | S->C | 24883 | lua_set_param, option_type | mapped | id and fields: dump name | `src/fns/client.rs` `set_player_interact_option` (`SetPlayerInteractOption`) |
| `NormalUidOpNotify` | S->C | 8577 | param_index, param_list, param_uid_list, duration | mapped | id and fields: dump name | `src/fns/client.rs` `assign_player_uid_op_notify` (`AssignPlayerUidOpNotify`) |
| `PerformOperationNotify` | S->C | 7546 | entity_id, operate_type, index, pos, rot | mapped | id and fields: dump name | `src/fns/client.rs` `notify_all_player_perform_operation` (`NotifyAllPlayerPerformOperation`) |
| `ScenePlayerSoundNotify` | S->C | 22378 | sound_name, play_pos, play_type | mapped | id and fields: dump name | `src/fns/client.rs` `scene_play_sound` (`ScenePlaySound`) |
| `ShowClientGuideNotify` | S->C | 23660 | guide_name | mapped | id and fields: dump name | `src/fns/client.rs` `show_client_guide` (`ShowClientGuide`) |
| `ShowClientTutorialNotify` | S->C | 21174 | tutorial_id | mapped | id and fields: dump name | `src/fns/client.rs` `show_client_tutorial` (`ShowClientTutorial`) |
| `ShowCommonTipsNotify` | S->C | 9157 | title, content, close_time | mapped | id: dump name; fields: dump name (title, close_time); AstaPS (content) | `src/fns/client.rs` `show_common_tips` (`sendShowCommonTipsToClient`) |
| `ShowTemplateReminderNotify` | S->C | 23631 | template_reminder_id, param_list, param_uid_list, is_need_cache, is_revoke | mapped | id: dump name; fields: dump name (template_reminder_id, param_list, param_uid_list); field shape (is_need_cache, is_revoke) | `src/fns/client.rs` `show_template_reminder`, `assign_player_show_template_reminder`, `revoke_player_show_template_reminder` (`ShowTemplateReminder`, `AssignPlayerShowTemplateReminder`, `RevokePlayerShowTemplateReminder`) |

Named here, catalogued elsewhere:

- `AvatarFollowRouteNotify` (7558): `MoveAvatarByPointArray*` via world-scene `movement::route`.
- `CutSceneBeginNotify` (21974): `PlayCutScene*` via world-scene `scene::cutscene::play_cut_scene`.
- `GadgetChainLevelChangeNotify` (21874): `SetChainLevel` via player-core `scene_progress::set_chain_level`.
- `LevelTagDataNotify` (25174): `ChangeToTargetLevelTag*` via world-scene `scene::tags::change_level_tag_jumping`.
- `PlayerEyePointStateNotify` (28986): `SetPlayerEyePoint*`, `ClearPlayerEyePoint` via world-scene `aoi::eye`.
- `SceneForceLockNotify` (8403): `LockForce` via world-scene and player-core.
- `SceneForceUnlockNotify` (20389): `UnlockForce` via world-scene and player-core.
- `ScenePointUnlockNotify` (9454): point functions via player-core `scene_progress`.
- `UnfreezeGroupLimitNotify` (23381): `UnfreezeGroupLimit` via player-core `scene_progress`.
- `SceneAreaWeatherNotify` (25995): `EnterWeatherArea` via world-scene `weather`.
- `PlayerGameTimeByLuaNotify` (25690): `SkipTeyvatTime` via world-scene `world::time`.
- `GetScenePointRsp` (28627): inspected in `src/fns/scene/points.rs` tests; the seam sends it.

## open-shen-script-feature-exploration

Folder `crates/open-shen-script-feature-exploration`. `ScriptLib` bindings for exploration.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `BlossomChestCreateNotify` | S->C | 1107 | refresh_id, circle_camp_id | mapped | id and fields: dump name | `src/open_world/blossom.rs` `create_blossom_chest` (`CreateBlossomChestByGroupId`) |
| `RegionSearchNotify` | S->C | 28985 | uid | mapped | id and fields: dump name | `src/open_world/region_search.rs` `add_search_progress` (`AddRegionSearchProgress`) |
| `WorldOwnerBlossomScheduleInfoNotify` | S->C | 5954 | schedule_info | mapped | id and fields: dump name | `src/open_world/blossom.rs` `send_schedule` |

Named here, catalogued elsewhere:

- `DeathZoneInfoNotify` (6911): `ChangeDeathZone` via feature-exploration `open_world::regional_play::death_zone::set_switch`.
- `GroupLinkChangeNotify` (22695): `ActivateGroupLinkBundle*`, `DeactivateGroupLinkBundle*` via feature-exploration `open_world::group_link`.
- `GroupLinkMarkUpdateNotify` (5049): `updateBundleMarkShowStateByGroupId` via feature-exploration `open_world::group_link::set_mark_shown`.
- `GroupLinkDeleteNotify` (24562): `FinishGroupLinkBundle`, `FinishGroupLinkBundleByBundleId` via feature-exploration `open_world::group_link`.
- `BlossomBriefInfoNotify` (4404): `RefreshBlossomGroup` via feature-exploration `open_world::blossom::refresh_camp` when the camp moves.
- `WorldOwnerBlossomBriefInfoNotify` (20409): `RefreshBlossomGroup` via feature-exploration `open_world::blossom::refresh_camp` when the camp moves.
- `EnterSceneReadyReq` (5046): built only by the test harness (`src/testing.rs`).
- `SceneInitFinishReq` (4905): built only by the test harness (`src/testing.rs`).
- `EnterSceneDoneReq` (1017): built only by the test harness (`src/testing.rs`).
- `PostEnterSceneReq` (1696): built only by the test harness (`src/testing.rs`).

## open-shen-script-feature-widget

Folder `crates/open-shen-script-feature-widget`. No message is built or handled here.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `WidgetCoolDownNotify` (6894): `SetWidgetClientDetectorCoolDown` via feature-widget `cooldown::set_detector_result`.
- `QuickUseWidgetReq` (9655): named in the index; the seam handles it.

## open-shen-script-player-quest

Folder `crates/open-shen-script-player-quest`. No message is built or handled here.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `GivingRecordChangeNotify` (22665): `ActiveGadgetItemGiving` via player-quest `giving::tell`.
- `ItemGivingReq` (3192): named in the index; the gadget giving hand-in needs it (player-quest).

## open-shen-script-world-ability

Folder `crates/open-shen-script-world-ability`. No message is built or handled here.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `CanUseSkillNotify` (3222): `SetIsAllowUseSkill` via world-ability `set_allow_use_skill`.
- `ServerUpdateGlobalValueNotify` (26688): `Add*GlobalFloatValue*`, `SetTeamEntityGlobalFloatValue` via world-ability.
- `ServerGlobalValueChangeNotify` (21972): `Set*ServerGlobalValue*`, `AddTeamServerGlobalValue` via world-ability.

## open-shen-script-world-gadget

Folder `crates/open-shen-script-world-gadget`. Gadget and monster `ScriptLib` bindings; most of them send through open-shen-world-gadget, which catalogues those messages.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `ExecuteGadgetLuaReq` | C->S | 23979 | source_entity_id, param1, param2, param3 | mapped | id: dump name; fields: dump name (source_entity_id); AstaPS (param1, param2, param3) | `src/controller/mod.rs` `on_execute_gadget_lua_req` |
| `ExecuteGadgetLuaRsp` | S->C | 26984 | retcode | mapped | id and fields: dump name | `src/controller/mod.rs` `on_execute_gadget_lua_req` |

Named here, catalogued elsewhere:

- `MonsterForceAlertNotify` (8523): `SetMonsterBattleByGroup` via world-gadget `force_alert`.
- `ServerGlobalValueChangeNotify` (21972): asserted not sent in tests for a value without the `SGV_` prefix.

## open-shen-script-world-play

Folder `crates/open-shen-script-world-play`. No message is built or handled here.

No rows: the component sends, handles or forwards no client message.

Named here, catalogued elsewhere:

- `GalleryStartNotify` (21594): `StartGallery` via world-play `gallery`.
- `GalleryStopNotify` (20042): `StopGallery`, `StopGalleryByReason` via world-play `gallery`.
- `GalleryPreStartNotify` (28914): `PrestartScenePlayBattle` via world-play `gallery`.
- `SceneGalleryInfoNotify` (8663): gallery bindings via world-play `gallery`.
- `MultistagePlayInfoNotify` (23302): `InitSceneMultistagePlay` via world-play `multistage`.
- `MultistagePlayStageEndNotify` (9751): `EndSceneMultiStagePlayStage` via world-play `multistage`.
- `MultistagePlayEndNotify` (26192): `EndSceneMultiStagePlay` via world-play `multistage`.
- `SealBattleBeginNotify` (7320): `StartSealBattle` via world-play `seal`.
- `SealBattleProgressNotify` (7291): via world-play `seal`.
- `SealBattleEndNotify` (3720): via world-play `seal`.
- `AbilityChangeNotify` (3232): `AttachGalleryAbilityGroup`, `DelGalleryAbilityGroup` via world-ability.
- `MistTrialSelectAvatarAndEnterDungeonReq` (9887): named in the index for the gallery ability check; the game seam and feature-activity handle it.
- `EnterSceneReadyReq` (5046): built only by the test harness (`src/testing.rs`).
- `SceneInitFinishReq` (4905): built only by the test harness (`src/testing.rs`).
- `EnterSceneDoneReq` (1017): built only by the test harness (`src/testing.rs`).
- `PostEnterSceneReq` (1696): built only by the test harness (`src/testing.rs`).

## open-shen-world-scene

Folder `crates/open-shen-world-scene`. Scene entry, visibility, movement, time, weather and areas. A `both` row is a notify the server reads and re-sends whole to the other players.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AvatarChangeCostumeNotify` | S->C | 21746 | entity_info | mapped | id and fields: dump name | `src/info.rs` `sync_avatar_look` |
| `AvatarFollowRouteNotify` | S->C | 7558 | route, client_params, start_scene_time_ms, entity_id, template_id | mapped | id and fields: dump name | `src/movement/route.rs` `move_avatar_by_point_array` |
| `ChangeGameTimeReq` | C->S | 9625 | extra_days, game_time, is_force_set | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: field shape (extra_days, is_force_set); dump name (game_time) | `src/world/time.rs` `on_change_game_time`, `check_change_game_time` |
| `ChangeGameTimeRsp` | S->C | 4965 | retcode, cur_game_time, extra_days | mapped | id: dump name; fields: dump name (retcode); AstaPS (cur_game_time, extra_days) | `src/world/time.rs` `on_change_game_time` |
| `ClientSetGameTimeReq` | C->S | 792 | client_game_time, game_time, is_force_set | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (client_game_time, game_time); AstaPS (is_force_set) | `src/world/time.rs` `on_client_set_game_time` |
| `ClientSetGameTimeRsp` | S->C | 3517 | retcode, client_game_time, game_time | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (retcode, client_game_time, game_time) | `src/world/time.rs` `on_client_set_game_time` |
| `CombatInvocationsNotify` | both | 5791 | invoke_list | mapped | id and fields: dump name | `src/invoke.rs` `on_combat_invocations` |
| `CutSceneBeginNotify` | S->C | 21974 | cutscene_id, is_wait_others, extra_param_list | mapped | id and fields: dump name | `src/scene/cutscene.rs` `play_cut_scene` |
| `CutSceneEndNotify` | S->C | 29046 | cutscene_id, retcode | mapped | id and fields: dump name | `src/scene/cutscene.rs` `end` |
| `CutSceneFinishNotify` | C->S | 25299 | cutscene_id | mapped | id and fields: dump name | `src/scene/cutscene.rs` `on_cut_scene_finish` |
| `DelTeamEntityNotify` | S->C | 22143 | del_entity_id_list, scene_id | mapped | id and fields: dump name | `src/enter/membership.rs` `leave_scene` |
| `EnterSceneDoneReq` | C->S | 1017 | enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_enter_scene_done` |
| `EnterSceneDoneRsp` | S->C | 298 | retcode, enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_enter_scene_done` |
| `EnterScenePeerNotify` | S->C | 28392 | dest_scene_id, enter_scene_token, peer_id, host_peer_id | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_enter_scene_ready` |
| `EnterSceneReadyReq` | C->S | 5046 | enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_enter_scene_ready` |
| `EnterSceneReadyRsp` | S->C | 9948 | retcode, enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_enter_scene_ready` |
| `EnterWorldAreaReq` | C->S | 1142 | area_id, area_type | mapped | id and fields: dump name | `src/area/mod.rs` `on_enter_world_area`, `echo` |
| `EnterWorldAreaRsp` | S->C | 2758 | retcode, area_type, area_id | mapped | id and fields: dump name | `src/area/mod.rs` `on_enter_world_area`, `echo` |
| `EntityAuthorityChangeNotify` | S->C | 3518 | authority_change_list | mapped | id and fields: dump name | `src/authority.rs` `announce` |
| `EntityForceSyncReq` | C->S | 25153 | entity_id, scene_time, motion_info, room_id | mapped | id: cmd id getter, sender match against an older client, AstaPS; fields: dump name (entity_id, scene_time, motion_info, room_id) | `src/movement/mod.rs` `on_entity_force_sync`, `force_sync` |
| `EntityForceSyncRsp` | S->C | 20971 | fail_motion, retcode, entity_id, scene_time | mapped | id and fields: dump name | `src/movement/mod.rs` `on_entity_force_sync` |
| `EntityMoveRoomNotify` | C->S | 8527 | dest_room_id, entity_id | mapped | id: field shape (its only sender fires when the local avatar enters another room); fields: dump name (entity_id); writer tags (dest_room_id) | `src/aoi/system.rs` `on_entity_move_room` |
| `ForceDragAvatarNotify` | S->C | 27804 | is_first_valid, entity_id, motion_info, scene_time, last_move_time_ms, delta_time_ms | mapped | id and fields: dump name (entity_id, motion_info, scene_time); field shape (delta_time_ms and is_first_valid: the client's handler; last_move_time_ms: elimination, likely) | `src/movement/mod.rs` `check_and_drag`, `speed_drag_notify` |
| `ForceDragBackTransferNotify` | C->S | 29057 | none | mapped | id: cmd id getter (the class the `ForceDragAvatarNotify` handler sends) | `src/movement/mod.rs` `on_force_drag_back_transfer` |
| `GuestPostEnterSceneNotify` | S->C | 3660 | scene_id, uid | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_post_enter_scene` |
| `HostPlayerNotify` | S->C | 3672 | host_uid, host_peer_id | mapped | id and fields: dump name | `src/world/players.rs` `host_player` |
| `LevelTagDataNotify` | S->C | 25174 | level_tag_id_list | mapped | id and fields: dump name | `src/enter/handshake/burst.rs` `world_rows`; `src/scene/tags.rs` `change_level_tag_jumping` |
| `PlayerEnterSceneInfoNotify` | S->C | 21761 | team_enter_info, mp_level_entity_info, avatar_enter_info, cur_avatar_entity_id, enter_scene_token | mapped | id: dump name; fields: dump name (team_enter_info, mp_level_entity_info, avatar_enter_info); field shape (cur_avatar_entity_id); writer tags, dump name, field shape (enter_scene_token) | `src/team/notify.rs` `player_enter_scene_info` |
| `PlayerEnterSceneNotify` | S->C | 27748 | scene_id, pos, type, prev_scene_id, prev_pos, enter_reason, target_uid, world_level, enter_scene_token, scene_begin_time, scene_transaction, is_first_login_enter_scene, dungeon_id, scene_tag_id_list, world_type | mapped | id: dump name; fields: dump name (scene_id, type, target_uid, scene_begin_time, scene_transaction, scene_tag_id_list, world_type); writer tags (pos, prev_scene_id, prev_pos, enter_reason, world_level, enter_scene_token, dungeon_id); field shape (is_first_login_enter_scene) | `src/enter/handshake/notify.rs` `player_enter_scene_notify` |
| `PlayerEyePointStateNotify` | S->C | 28986 | eye_point_pos, fix_lod_level, sphere_radius, cubic_size, cylinder_size, polygon_size, is_use_eye_point, is_filter_stream_pos, region_shape, region_config_id, region_entity_id, region_group_id | mapped | id and fields: dump name; is_use_eye_point, is_filter_stream_pos, region_shape, region_entity_id: client handler; region_group_id at 13, region_config_id at 14: 7.2 behaviour (079 "Eye point region ids"), the 7.2 client reads neither | `src/aoi/eye.rs` `eye_notify` |
| `PlayerGameTimeByLuaNotify` | S->C | 25690 | uid, game_time, sim_speed | mapped | id and fields: dump name | `src/world/time.rs` `skip_game_time` |
| `PlayerGameTimeNotify` | S->C | 2518 | is_home, uid, game_time | mapped | id and fields: dump name | `src/world/time.rs` `game_time_notify` |
| `PlayerWorldSceneInfoListNotify` | S->C | 29592 | info_list | mapped | id and fields: dump name | `src/area/mod.rs` `world_scene_info_list` |
| `PostEnterSceneReq` | C->S | 1696 | enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_post_enter_scene` |
| `PostEnterSceneRsp` | S->C | 26760 | retcode, enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_post_enter_scene` |
| `SceneAreaWeatherNotify` | S->C | 25995 | weather_area_id, climate_type, trans_duration | mapped | id and fields: dump name | `src/weather/mod.rs` `weather_notify` |
| `SceneDataNotify` | S->C | 3377 | scene_tag_id_list | mapped | id and fields: dump name | `src/enter/handshake/burst.rs` `world_rows`; `src/scene/tags.rs` `apply_scene_tag_ops` |
| `SceneEntityAppearNotify` | S->C | 4469 | entity_list, appear_type, param | mapped | id and fields: dump name | `src/aoi/batch.rs` `push_appear` |
| `SceneEntityDisappearNotify` | S->C | 1530 | entity_list, disappear_type, param | mapped | id and fields: dump name | `src/aoi/batch.rs` `push_disappear` |
| `SceneEntityMoveNotify` | S->C | 1647 | entity_id, motion_info, scene_time, reliable_seq | mapped | id and fields: dump name | `src/aoi/batch.rs` `push_appear` |
| `SceneForceLockNotify` | S->C | 8403 | force_id_list | mapped | id and fields: dump name | `src/area/mod.rs` `lock_notify` |
| `SceneForceUnlockNotify` | S->C | 20389 | force_id_list, is_add | mapped | id and fields: dump name | `src/area/mod.rs` `unlock_notify`; `src/enter/handshake/burst.rs` `world_rows` |
| `SceneInitFinishReq` | C->S | 4905 | enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_scene_init_finish` |
| `SceneInitFinishRsp` | S->C | 21392 | retcode, enter_scene_token | mapped | id and fields: dump name | `src/enter/handshake/handlers.rs` `on_scene_init_finish` |
| `ScenePlayerBackgroundAvatarRefreshNotify` | S->C | 9170 | entity_list, appear_type, param | mapped | id and fields: dump name | `src/aoi/batch.rs` `push_appear` |
| `ScenePlayerInfoNotify` | S->C | 29039 | player_info_list | mapped | id and fields: dump name | `src/world/players.rs` `scene_player_info` |
| `ScenePlayerLocationNotify` | S->C | 20584 | scene_id, player_loc_list | mapped | id and fields: dump name | `src/movement/location.rs` `scene_locations` |
| `SceneTeamUpdateNotify` | S->C | 1144 | scene_team_avatar_list, is_in_mp | mapped | id and fields: dump name | `src/team/notify.rs` `scene_team_update` |
| `SceneTimeNotify` | S->C | 2094 | is_paused, scene_id, scene_time | mapped | id and fields: dump name | `src/world/time.rs` `scene_time_notify` |
| `ServerTimeNotify` | S->C | 8392 | server_time | mapped | id and fields: dump name | `src/enter/handshake/burst.rs` `world_rows` |
| `SyncScenePlayTeamEntityNotify` | S->C | 25445 | scene_id | mapped | id and fields: dump name | `src/enter/handshake/burst.rs` `scene_init_burst` |
| `SyncTeamEntityNotify` | S->C | 28486 | team_entity_info_list, scene_id | mapped | id and fields: dump name | `src/team/notify.rs` `sync_team_entity` |
| `WorldDataNotify` | S->C | 7828 | world_prop_map | mapped | id and fields: dump name | `src/enter/handshake/burst.rs` `world_rows`; `src/world/mod.rs` `notify_mp_mode` |
| `WorldPlayerInfoNotify` | S->C | 20401 | player_uid_list, player_info_list | mapped | id and fields: dump name | `src/world/players.rs` `world_player_info` |
| `WorldPlayerLocationNotify` | S->C | 486 | player_world_loc_list | mapped | id and fields: dump name | `src/movement/location.rs` `world_locations` |
| `AvatarChangeTraceEffectNotify` | S->C | 1453 | entity_info | mapped | id: cmd id getter, writer tags, sender match against an older client; fields: writer tags | src/info.rs `sync_avatar_look` |
| `SceneWeatherForcastReq` | C->S | 23101 | weather_area_id | mapped | id and fields: dump name | src/weather/forecast.rs `on_scene_weather_forcast`; src/plugin.rs `build` |
| `SceneWeatherForcastRsp` | S->C | 2833 | retcode, forcast_climate_list, next_climate_time | mapped | id and fields: dump name | src/weather/forecast.rs `on_scene_weather_forcast`; src/plugin.rs `build` |
| `WorldPlayerRTTNotify` | S->C | 28137 | player_rtt_list | mapped | id and fields: dump name | src/world/players.rs `world_player_rtt` |

Named here, catalogued elsewhere:

- `TeamResonanceChangeNotify` (1958): named in a comment (`src/info.rs`): the scene team is resent instead.
- `UnlockTransPointReq` (20494): named in a doc comment (`src/enter/points.rs`); the game seam answers it.

## open-shen-world-group

Folder `crates/open-shen-world-group`. Groups, suites, triggers and challenges.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `ChallengeDataNotify` | S->C | 3386 | challenge_index, param_index, value | mapped | id and fields: dump name | `src/challenge/mod.rs` `initial_data`, `notify_data` |
| `ChallengeRecordNotify` | S->C | 28097 | group_id, challenge_record_list | mapped | id and fields: dump name | `src/challenge/record.rs` `notify_records` |
| `ClientScriptEventNotify` | C->S | 2568 | event_type, param_list, source_entity_id, target_entity_id | mapped | id and fields: dump name | `src/event/packet.rs` `on_client_script_event` |
| `DungeonChallengeBeginNotify` | S->C | 5314 | challenge_id, challenge_index, group_id, uid_list, param_list, father_index | mapped | id and fields: dump name | `src/challenge/mod.rs` `begin_notify` |
| `DungeonChallengeFinishNotify` | S->C | 5786 | challenge_record_type, current_value, is_new_record, challenge_index, is_success, finish_type, time_cost | mapped | id: dump name; fields: AstaPS (challenge_record_type, current_value); dump name (is_new_record, challenge_index, is_success, finish_type, time_cost) | `src/challenge/record.rs` `record_finish`; `src/challenge/mod.rs` `finish`, `notify_guest_exit` |
| `DungeonInterruptChallengeReq` | C->S | 2469 | group_id, challenge_index, challenge_id | mapped | id and fields: dump name | `src/challenge/interrupt.rs` `on_interrupt`, `interrupt` |
| `DungeonInterruptChallengeRsp` | S->C | 20455 | retcode, challenge_id, group_id, challenge_index | mapped | id and fields: dump name | `src/challenge/interrupt.rs` `on_interrupt` |
| `ExecuteGroupTriggerReq` | C->S | 28215 | param1, param2, param3, source_entity_id, source_name, target_entity_id | mapped | id: dump name; fields: AstaPS (param1, param2, param3); dump name (source_entity_id, source_name, target_entity_id) | `src/event/packet.rs` `on_execute_group_trigger`, `execute_group_trigger` |
| `ExecuteGroupTriggerRsp` | S->C | 1665 | retcode | mapped | id: cmd id getter, dump name; fields: writer tags, dump name (retcode) | `src/event/packet.rs` `on_execute_group_trigger` |
| `GroupSuiteNotify` | S->C | 22857 | group_map | mapped | id and fields: dump name | `src/load.rs` `notify_suite`, `on_scene_enter_done` |
| `GroupUnloadNotify` | S->C | 23385 | group_list | mapped | id and fields: dump name | `src/load.rs` `on_finish_unload` |

Named here, catalogued elsewhere:

- `SceneEntityAppearNotify` (4469): asserted in tests; world-scene sends it.
- `ServerGlobalValueChangeNotify` (21972): asserted in tests; world-ability sends it.

## open-shen-world-gadget

Folder `crates/open-shen-world-gadget`. Gadgets, monsters, worktops, platforms and gadget rewards.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `BlossomChestInfoNotify` | S->C | 26105 | entity_id, blossom_chest_info | mapped | id and fields: dump name | `src/chest/blossom.rs` `notify_info` |
| `DropHintNotify` | S->C | 24196 | position, item_id_list | mapped | id and fields: dump name | `src/gather.rs` `hint_drop` |
| `EntityPropNotify` | S->C | 27039 | entity_id, prop_map | mapped | id and fields: dump name | `src/gear.rs` `notify_value` |
| `EvtCreateGadgetNotify` | both | 3100 | config_id, entity_id, forward_type, init_euler_angles, init_pos, is_true_life_time_by_owner, owner_entity_id, prop_owner_entity_id, room_id, target_entity_id, camp_id, camp_type, is_async_load*, is_peer_id_from_player, sight_group_with_owner | partial | id: cmd id getter, logged packets; fields: logged packets (config_id, entity_id, forward_type, init_euler_angles, init_pos, owner_entity_id, prop_owner_entity_id, target_entity_id, camp_id, camp_type, is_peer_id_from_player); writer tags, sender match against an older client (is_true_life_time_by_owner, sight_group_with_owner); AstaPS (room_id); not mapped: is_async_load | `src/client.rs` `on_create`, `refuse`, `forward` |
| `EvtDestroyGadgetNotify` | both | 23557 | entity_id, forward_type | mapped | id and fields: dump name | `src/client.rs` `on_destroy`, `forward` |
| `EvtDestroyServerGadgetNotify` | C->S | 29377 | entity_id | mapped | id: cmd id getter; fields: writer tags | `src/client.rs` `on_destroy_server` |
| `EvtLocalGadgetOwnerLeaveSceneNotify` | S->C | 9176 | entity_id | mapped | id and fields: dump name | `src/client.rs` `notify_owner_left` |
| `GadgetGeneralRewardInfoNotify` | S->C | 23495 | entity_id, general_reward_info | mapped | id and fields: dump name | `src/loot/reward.rs` `notify_info` |
| `GadgetStateNotify` | S->C | 4303 | gadget_entity_id, gadget_state, is_enable_interact | mapped | id: dump name; fields: writer tags (gadget_entity_id); writer tags, field shape (gadget_state); dump name (is_enable_interact) | `src/gadget/state.rs` `notify_state` |
| `GadgetTalkChangeNotify` | S->C | 3850 | gadget_entity_id, cur_gadget_talk_state | mapped | id and fields: dump name | `src/gadget/state.rs` `set_talk_state` |
| `LifeStateChangeNotify` | S->C | 7450 | entity_id, life_state | mapped | id: dump name; fields: dump name (entity_id); field shape (life_state) | `src/gadget/mod.rs` `notify_dead` |
| `MonsterAlertChangeNotify` | C->S | 1568 | avatar_entity_id, is_alert, monster_entity_list | mapped | id: cmd id getter, AstaPS; fields: writer tags, dump name, AstaPS (avatar_entity_id); writer tags, AstaPS, field shape (is_alert, monster_entity_list) | `src/monster/alert.rs` `on_alert_change` |
| `MonsterForceAlertNotify` | S->C | 8523 | monster_entity_id | mapped | id and fields: dump name | `src/monster/mod.rs` `force_alert` |
| `MonsterPointArrayRouteUpdateNotify` | S->C | 5997 | entity_id, monster_route | mapped | id and fields: dump name | `src/monster/route.rs` `set_monster_route` |
| `PlatformChangeRouteNotify` | S->C | 1089 | platform, scene_time, entity_id | mapped | id and fields: dump name | `src/platform/mod.rs` `notify` |
| `PlatformStartRouteNotify` | S->C | 28296 | platform, scene_time, entity_id | mapped | id and fields: dump name | `src/platform/mod.rs` `notify` |
| `PlatformStopRouteNotify` | S->C | 25529 | platform, scene_time, entity_id | mapped | id and fields: dump name | `src/platform/mod.rs` `notify` |
| `SelectWorktopOptionReq` | C->S | 23200 | gadget_entity_id, option_id | mapped | id and fields: dump name | `src/interact/worktop.rs` `select_option`, `select` |
| `SelectWorktopOptionRsp` | S->C | 25915 | retcode, gadget_entity_id, option_id | mapped | id and fields: dump name | `src/interact/worktop.rs` `select_option` |
| `TriggerCreateGadgetToEquipPartNotify` | S->C | 23663 | entity_id, gadget_entity_id, gadget_id, equip_part | mapped | id and fields: dump name | `src/ability/equip_parts.rs` `notify_created` |
| `VehicleInteractReq` | C->S | 23392 | entity_id, interact_type, pos | mapped | id and fields: dump name | `src/vehicle/mod.rs` `on_interact` |
| `VehicleInteractRsp` | S->C | 26532 | entity_id, interact_type, member, retcode | mapped | id and fields: dump name | `src/vehicle/mod.rs` `interact_rsp`, `on_interact` |
| `VehicleStaminaNotify` | S->C | 3393 | entity_id, cur_stamina | mapped | id and fields: dump name | `src/vehicle/mod.rs` `drive` |
| `WorktopOptionNotify` | S->C | 5287 | gadget_entity_id, option_list | mapped | id and fields: dump name | `src/interact/worktop.rs` `notify_options` |
| `BossChestActivateNotify` | S->C | 8678 | entity_id, qualify_uid_list | mapped | id and fields: dump name | src/chest/boss.rs `activate_live` |
| `ExitFishingRsp` | S->C | 24435 | none | mapped | id: dump name | src/fish_pool/angler.rs `exit_pool` (sent empty) |
| `FishAttractNotify` | S->C | 2170 | fish_id_list, pos, uid | mapped | id and fields: dump name | src/fish_pool/angler.rs `filter` |
| `FishBaitGoneNotify` | S->C | 28142 | uid | mapped | id and fields: dump name | src/fish_pool/angler.rs `bite`, `fail` |
| `FishBattleEndRsp` | S->C | 2697 | battle_result | mapped | id and fields: dump name | src/fish_pool/angler.rs `fail` |
| `FishChosenNotify` | S->C | 29721 | fish_id | mapped | id and fields: dump name | src/fish_pool/angler.rs `filter` |
| `FishEscapeNotify` | S->C | 7022 | fish_id_list, pos, reason, uid | mapped | id and fields: dump name | src/fish_pool/angler.rs `shock_fish`, `filter` |
| `FishPoolDataNotify` | S->C | 4435 | entity_id, today_fish_num | mapped | id and fields: dump name | src/fish_pool/upkeep.rs `notify_pool_data` |
| `MonsterSummonTagNotify` | S->C | 21355 | monster_entity_id, summon_tag_map | mapped | id and fields: dump name | src/monster/summon.rs `notify_counts` |
| `ScenePlayerLocationNotify` | S->C | 20584 | vehicle_loc_list | mapped | id and fields: dump name | src/vehicle/mod.rs `vehicle_locations` (the vehicles in world-scene's notify) |

Named here, catalogued elsewhere:

- `AbilityInvocationsNotify` (4433): asserted in tests; world-ability sends it.
- `AvatarEquipChangeNotify` (5724): asserted in tests; player-core sends it.
- `CombatInvocationsNotify` (5791): asserted in tests; world-scene routes it.
- `GadgetInteractReq` (1891): named in comments (`src/interact/*.rs`); the game seam handles it.
- `GadgetInteractRsp` (20297): named in a comment; the game seam builds it.
- `SceneEntityAppearNotify` (4469): asserted in tests; world-scene sends it.
- `SceneEntityDisappearNotify` (1530): asserted in tests; world-scene sends it.

## open-shen-world-ability

Folder `crates/open-shen-world-ability`. Ability invocations, init, global values and server buffs. The three client ability notifies are forwarded whole to the other players.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AbilityChangeNotify` | S->C | 3232 | entity_id, ability_control_block | mapped | id and fields: dump name | `src/sync.rs` `send_ability_change` |
| `AbilityInvocationFailNotify` | S->C | 8013 | invoke, reason, entity_id | mapped | id and fields: dump name | `src/invoke/mod.rs` `dispatch` |
| `AbilityInvocationFixedNotify` | C->S | 6391 | invoke1st*, invoke2nd*, invoke3rd*, invoke4th*, invoke5th*, invoke6th* | partial | id: dump name; not mapped: invoke1st, invoke2nd, invoke3rd, invoke4th, invoke5th, invoke6th; none of the six invoke fields has a 7.2 number | `src/invoke/mod.rs` `on_ability_invocation_fixed` |
| `AbilityInvocationsNotify` | both | 4433 | invokes | mapped | id and fields: dump name | `src/invoke/mod.rs` `on_ability_invocations`, `forward` |
| `AvatarEquipAffixStartNotify` | S->C | 27131 | avatar_guid, equip_affix_info | mapped | id and fields: dump name | `src/exec/actions/affix.rs` `equip_affix_start` |
| `CanUseSkillNotify` | S->C | 3222 | is_can_use_skill | mapped | id and fields: dump name | `src/grant/group.rs` `set_allow_use_skill` |
| `ClientAbilitiesInitFinishCombineNotify` | both | 27048 | entity_invoke_list | mapped | id and fields: dump name | `src/invoke/init.rs` `on_init_finish_combine` |
| `ClientAbilityChangeNotify` | both | 29899 | entity_id, invokes | mapped | id and fields: dump name | `src/invoke/init.rs` `on_ability_change` |
| `ClientAbilityInitFinishNotify` | both | 20121 | entity_id, invokes | mapped | id and fields: dump name | `src/invoke/init.rs` `on_init_finish` |
| `EntityTagChangeNotify` | S->C | 23837 | tag, entity_id, is_add | mapped | id and fields: dump name | `src/exec/actions/tag.rs` `change_tag` |
| `ServerGlobalValueChangeNotify` | S->C | 21972 | entity_id, key_hash, value | mapped | id and fields: dump name | `src/values.rs` `write_server_global_value` |
| `ServerUpdateGlobalValueNotify` | S->C | 26688 | entity_id, key_hash, update_type, value, delta | mapped | id and fields: dump name | `src/exec/actions/values.rs` `set_global_value_v2`; `src/values.rs` `send_global_value_update` |

## open-shen-world-combat

Folder `crates/open-shen-world-combat`. Combat invocations, fight props, life state, drowning and element ops.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AnimatorForceSetAirMoveNotify` | both | 21512 | forward_type, entity_id | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `AvatarFightPropNotify` | S->C | 1629 | fight_prop_map, avatar_guid | mapped | id and fields: dump name | `src/props/notify.rs` `send_full_avatar_props` |
| `AvatarFightPropUpdateNotify` | S->C | 6762 | fight_prop_map, avatar_guid | mapped | id and fields: dump name | `src/props/notify.rs` `send_diff`; `src/life/team.rs` `tell_refreshed` |
| `AvatarLifeStateChangeNotify` | S->C | 21416 | attack_tag, life_state, source_entity_id, move_reliable_seq, die_type, avatar_guid, server_buff_list | mapped | id: dump name; fields: dump name (attack_tag, life_state, source_entity_id, die_type, avatar_guid, server_buff_list); AstaPS (move_reliable_seq) | `src/life/mod.rs` `notify`; `src/life/team.rs` `tell_refreshed` |
| `AvatarPropNotify` | S->C | 561 | prop_map, avatar_guid | mapped | id and fields: dump name | `src/vitals/satiation.rs` `notify_props` |
| `AvatarSatiationDataNotify` | S->C | 9478 | satiation_data_list | mapped | id and fields: dump name | `src/vitals/satiation.rs` `add_satiation`, `reset_satiation`, `avatar_satiation_data` (the login entries, sent by player-core `notify_all`) |
| `EntityAiSyncNotify` | both | 9308 | local_avatar_alerted_monster_list | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_entity_ai_sync` |
| `EntityFightPropChangeReasonNotify` | S->C | 2257 | entity_id, prop_type, prop_delta, reason, change_hp_reason, paid_hp_debts, change_hp_debts, param_list, change_energy_reason | mapped | id: dump name; fields: dump name (entity_id, prop_type, param_list, change_energy_reason); client (prop_delta, reason, change_hp_reason, paid_hp_debts, change_hp_debts at 11) | `src/hp/debt.rs` `send_to_viewers`, `heal_paying_debts`, `send_debt_reason`; `src/vitals/energy.rs` `change_energy`; `src/hp/mod.rs` `send_hp_reason` |
| `EntityFightPropUpdateNotify` | S->C | 23211 | fight_prop_map, entity_id | mapped | id and fields: dump name | `src/props/notify.rs` `send_diff`; `src/life/team.rs` `tell_refreshed` |
| `EvtAnimatorParameterNotify` | both | 29059 | forward_type, animator_param_info | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtAnimatorStateChangedNotify` | both | 3267 | forward_type, evt_animator_state_changed_info | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtAvatarEnterFocusNotify` | both | 24033 | forward_type, entity_id, focus_forward | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtAvatarExitFocusNotify` | both | 9718 | forward_type, entity_id, finish_forward | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtAvatarLockChairReq` | C->S | 5375 | chair_id, position | mapped | id and fields: dump name; unread `direction` (11): obfuscated dump name, AstaPS name | `src/invoke/chair.rs` `on_lock_chair` |
| `EvtAvatarLockChairRsp` | S->C | 29981 | position, chair_id, retcode, entity_id | mapped | id and fields: dump name | `src/invoke/chair.rs` `on_lock_chair` |
| `EvtAvatarSitDownNotify` | both | 9888 | chair_id, position | mapped | id and fields: dump name; forwarded `direction` (7): obfuscated dump name, AstaPS name | `src/invoke/chair.rs` `on_sit_down` |
| `EvtAvatarStandUpNotify` | both | 23346 | none | mapped | id: dump name | `src/invoke/chair.rs` `on_stand_up` |
| `EvtAvatarUpdateFocusNotify` | both | 25472 | forward_type, entity_id, focus_forward | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtBeingHitNotify` | both | 28582 | being_hit_info, forward_type | mapped | id and fields: dump name | `src/hit/evt.rs` `on_being_hit` |
| `EvtBeingHitsCombineNotify` | both | 8440 | evt_being_hit_info_list | mapped | id and fields: dump name | `src/hit/evt.rs` `on_being_hits_combine` |
| `EvtBulletDeactiveNotify` | both | 2060 | forward_type, entity_id, disappear_pos | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtBulletHitNotify` | both | 29141 | forward_type, entity_id, hit_point, hit_normal, forward_peer | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtBulletMoveNotify` | both | 2475 | forward_type, entity_id | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtDoSkillSuccNotify` | both | 21893 | caster_id, forward, forward_type, skill_id | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_do_skill_succ` |
| `EvtEntityRenderersChangedNotify` | both | 25907 | forward_type, entity_id | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtEntityStartDieEndNotify` | both | 135 | forward_type, entity_id | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtFaceToDirNotify` | both | 20780 | forward_type, evt_face_to_dir_info | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtFaceToEntityNotify` | both | 7118 | forward_type, entity_id | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtRushMoveNotify` | both | 20119 | forward_type, evt_rush_move_info | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_forwarded` |
| `EvtSetAttackTargetNotify` | both | 29999 | forward_type, evt_set_attack_target_info | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_set_attack_target`, `on_forwarded` |
| `LifeStateChangeNotify` | S->C | 7450 | attack_tag, life_state, source_entity_id, move_reliable_seq, die_type, entity_id, server_buff_list | mapped | id: dump name; fields: dump name (attack_tag, die_type, entity_id, server_buff_list); field shape (life_state, source_entity_id); AstaPS (move_reliable_seq) | `src/life/mod.rs` `notify` |
| `MassiveEntityElementOpBatchNotify` | both | 3101 | source_element_type, user_id, attack_element_durability, op_idx, reaction_source_type, shape_sphere, shape_box | mapped | id and fields: dump name | `src/invoke/forward.rs` `on_massive_element_op` |
| `PlayerPropNotify` | S->C | 22660 | prop_map | mapped | id and fields: dump name | `src/vitals/stamina.rs` `write` |
| `SceneAvatarStaminaStepReq` | C->S | 24614 | rot, use_client_rot | mapped | id and fields: dump name | `src/vitals/stamina.rs` `on_stamina_step` |
| `SceneAvatarStaminaStepRsp` | S->C | 23102 | rot, use_client_rot, retcode | mapped | id and fields: dump name | `src/vitals/stamina.rs` `on_stamina_step` |
| `SceneEntityDrownReq` | C->S | 1724 | entity_id | mapped | id: cmd id getter, sender match against an older client; fields: dump name, field shape (entity_id) | `src/hazard/drown.rs` `on_drown` |
| `SceneEntityDrownRsp` | S->C | 21549 | retcode | mapped | id: cmd id getter, sender match against an older client; fields: dump name, field shape (retcode) | `src/hazard/drown.rs` `on_drown` |
| `ServerBuffChangeNotify` | S->C | 714 | server_buff_change_type, avatar_guid_list, server_buff_list | mapped | id and fields: dump name | `src/buff/mod.rs` `notify` |
| `EvtAnimatorParameterListNotify` | both | 26877 | entity_id | mapped | id: logged packets; fields: dump name, logged packets | src/invoke/forward.rs `register`, its `Forwarded` impl (forwarded whole to the other players) |

Named here, catalogued elsewhere:

- `CombatInvocationsNotify` (5791): named in a comment (`src/invoke/mod.rs`); world-scene routes it, this crate handles the arguments.

## open-shen-world-dungeon

Folder `crates/open-shen-world-dungeon`. Dungeon entry, candidate teams, revive and settle. Every Rsp row lists only the fields the handler sets.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `DungeonCandidateTeamChangeAvatarReq` | C->S | 5316 | avatar_guid_list | mapped | id: cmd id getter, sender match against an older client, dump name; fields: writer tags, field shape (avatar_guid_list) | `src/enter/candidate.rs` `on_change_avatar` |
| `DungeonCandidateTeamChangeAvatarRsp` | S->C | 3491 | retcode | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_change_avatar` |
| `DungeonCandidateTeamCreateReq` | C->S | 9387 | dungeon_id, point_id | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_create`, `create` |
| `DungeonCandidateTeamCreateRsp` | S->C | 5213 | retcode | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_create` |
| `DungeonCandidateTeamInviteReq` | C->S | 28226 | player_uids | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (player_uids) | `src/enter/candidate.rs` `on_invite`, `invite` |
| `DungeonCandidateTeamInviteRsp` | S->C | 9119 | retcode, invalid_player_uids | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_invite` |
| `DungeonCandidateTeamInviteNotify` | S->C | 22038 | player_uid, dungeon_id, valid_deadline_time_sec | mapped | id: dump name; fields: dump name (player_uid, dungeon_id); writer tags (valid_deadline_time_sec) | `src/enter/candidate.rs` `invite` |
| `DungeonCandidateTeamReplyInviteReq` | C->S | 8475 | is_accept | mapped | id: cmd id getter, sender match against an older client, dump name; fields: writer tags, field shape (is_accept) | `src/enter/candidate.rs` `on_reply_invite` |
| `DungeonCandidateTeamReplyInviteRsp` | S->C | 20477 | dungeon_id, retcode, is_trans_point | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_reply_invite` |
| `DungeonCandidateTeamRefuseNotify` | S->C | 28856 | player_uid | mapped | id and fields: dump name | `src/enter/candidate.rs` `reply_invite` |
| `DungeonCandidateTeamKickReq` | C->S | 6833 | player_uid | mapped | id: cmd id getter, sender match against an older client, dump name; fields: writer tags, field shape (player_uid) | `src/enter/candidate.rs` `on_kick` |
| `DungeonCandidateTeamKickRsp` | S->C | 28715 | retcode | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_kick` |
| `DungeonCandidateTeamLeaveReq` | C->S | 3442 | none | mapped | id: cmd id getter, sender match against an older client | `src/enter/candidate.rs` `on_leave` |
| `DungeonCandidateTeamLeaveRsp` | S->C | 6951 | retcode | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_leave` |
| `DungeonCandidateTeamPlayerLeaveNotify` | S->C | 8211 | reason, player_uid | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_member_left` |
| `DungeonCandidateTeamDismissNotify` | S->C | 4876 | reason, player_uid | mapped | id and fields: dump name | `src/enter/candidate.rs` `dismiss` |
| `DungeonCandidateTeamSetReadyReq` | C->S | 21699 | is_ready | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_set_ready` |
| `DungeonCandidateTeamSetReadyRsp` | S->C | 24480 | retcode | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_set_ready` |
| `DungeonCandidateTeamSetChangingAvatarReq` | C->S | 1274 | is_changing_avatar | mapped | id: cmd id getter, sender match against an older client, dump name; fields: writer tags, field shape (is_changing_avatar) | `src/enter/candidate.rs` `on_set_changing_avatar` |
| `DungeonCandidateTeamSetChangingAvatarRsp` | S->C | 26034 | retcode | mapped | id and fields: dump name | `src/enter/candidate.rs` `on_set_changing_avatar` |
| `DungeonDataNotify` | S->C | 29727 | dungeon_data_map | mapped | id and fields: dump name; the map's keys are base `DungeonDataType`, which the 7.2 dump does not carry, so its 3.4 numbers (1 end time, 2 kill count, 4 and 5 tower level config ids) are assumed | `src/instance/data.rs` `on_scene_init_finished`, `notify_end_time`, `notify_kills` |
| `DungeonDieOptionReq` | C->S | 2504 | die_option, is_quit_immediately | mapped | id and fields: dump name | `src/handlers.rs` `on_die_option`, `src/revive/mod.rs` `DieOption::from_req` |
| `DungeonDieOptionRsp` | S->C | 9224 | revive_count, retcode, die_option | mapped | id and fields: dump name | `src/handlers.rs` `on_die_option` |
| `DungeonPlayerDieNotify` | S->C | 23481 | revive_count, wait_time, dungeon_id, die_type, murderer_entity_id* | partial | id: dump name; fields: dump name (revive_count, dungeon_id, die_type); AstaPS (wait_time); not mapped: murderer_entity_id | `src/revive/mod.rs` `on_all_dead` |
| `DungeonPlayerDieReq` | C->S | 2409 | die_type | mapped | id and fields: dump name | `src/handlers.rs` `on_player_die` |
| `DungeonPlayerDieRsp` | S->C | 5880 | retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_player_die` |
| `DungeonRestartReq` | C->S | 7857 | none | mapped | id: cmd id getter, logged packets (the reward panel's Continue Challenge button) | `src/handlers.rs` `on_restart` |
| `DungeonRestartRsp` | S->C | 9666 | retcode, dungeon_id | mapped | id and fields: dump name | `src/handlers.rs` `on_restart` |
| `DungeonReviseLevelNotify` | S->C | 7864 | dungeon_id, revise_level, scene_level | mapped | id and fields: dump name (dungeon_id); field shape (revise_level 3, read by the client's level readers; scene_level 12 by elimination, 7.0's number) | `src/instance/data.rs` `notify_revise_level` |
| `DungeonSlipRevivePointActivateReq` | C->S | 21374 | slip_revive_point_id | mapped | id and fields: dump name | `src/revive/points.rs` `on_slip_revive_point_activate` |
| `DungeonSlipRevivePointActivateRsp` | S->C | 22091 | retcode, slip_revive_point_id | mapped | id and fields: dump name | `src/revive/points.rs` `on_slip_revive_point_activate` |
| `DungeonWayPointActivateReq` | C->S | 27218 | way_point_id | mapped | id and fields: dump name | `src/revive/points.rs` `on_way_point_activate` |
| `DungeonWayPointActivateRsp` | S->C | 21633 | retcode, way_point_id | mapped | id and fields: dump name | `src/revive/points.rs` `on_way_point_activate` |
| `DungeonWayPointNotify` | S->C | 26672 | active_way_point_list, is_add | mapped | id and fields: dump name | `src/revive/points.rs` `broadcast_new_point`, `notify_way_points` |
| `PlayerQuitDungeonReq` | C->S | 6698 | is_quit_immediately, point_id | mapped | id and fields: dump name | `src/handlers.rs` `on_quit` |
| `PlayerQuitDungeonRsp` | S->C | 6314 | retcode, point_id | mapped | id and fields: dump name | `src/handlers.rs` `on_quit` |
| `TowerLevelStarCondNotify` | S->C | 27584 | floor_id, level_index, cond_data_list | mapped | id and fields: dump name | `src/tower.rs` `check_stars` |
| `TowerMiddleLevelChangeTeamNotify` | S->C | 23124 | none | mapped | id: dump name | `src/tower.rs` `set_up_team` |
| `ClientRemoveCombatEndModifierNotify` | C->S | 21875 | combat_end_type_list | mapped | id and fields: dump name | src/combat_end.rs `on_client_removed` |
| `DungeonRestartInviteNotify` | S->C | 452 | player_uid, point_id, dungeon_id, cd | mapped | id and fields: dump name | src/enter/restart_invite.rs `start_invite` |
| `DungeonRestartInviteReplyNotify` | S->C | 8305 | player_uid, is_accept | mapped | id and fields: dump name | src/enter/restart_invite.rs `tell_reply` |
| `DungeonRestartInviteReplyReq` | C->S | 27209 | is_accept | mapped | id: cmd id getter (likely); fields: field shape | src/handlers.rs `on_restart_invite_reply` |
| `DungeonRestartInviteReplyRsp` | S->C | 28710 | retcode | mapped | id and fields: dump name | src/handlers.rs `on_restart_invite_reply` |
| `DungeonRestartResultNotify` | S->C | 7794 | is_add_accept | mapped | id and fields: dump name | src/enter/restart_invite.rs `end_invite` |
| `ServerCombatEndNotify` | S->C | 25135 | combat_end_type_list | mapped | id and fields: dump name | src/combat_end.rs `notify` |

Named here, catalogued elsewhere:

- `DungeonCandidateTeamInfoNotify` (6323): sent by the game seam when `CandidateTeamChanged` fires; named in a doc comment and tests.
- `DungeonSettleNotify` (26907): built and sent by the game seam from `DungeonSettled` (`src/settle/mod.rs`).
- `PlayerEnterSceneNotify` (27748): sent by world-scene on dungeon entry and quit; asserted in tests.
- `SceneForceLockNotify` (8403): sent by world-scene; asserted in a test.
- `EnterSceneReadyReq` (5046): played by the test harness (`src/testing.rs`).
- `SceneInitFinishReq` (4905): played by the test harness (`src/testing.rs`).
- `EnterSceneDoneReq` (1017): played by the test harness (`src/testing.rs`).
- `PostEnterSceneReq` (1696): played by the test harness (`src/testing.rs`).

## open-shen-world-play

Folder `crates/open-shen-world-play`. Galleries, multistage plays and seal battles. The info notify is coalesced to one per changed gallery per tick.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `InterruptGalleryReq` | C->S | 29535 | gallery_id | mapped | id: sender match against an older client; fields: dump name (gallery_id) | `src/handlers.rs` `on_interrupt` |
| `InterruptGalleryRsp` | S->C | 22393 | gallery_id, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_interrupt` |
| `GetAllSceneGalleryInfoReq` | C->S | 346 | none | mapped | id: AstaPS | `src/handlers.rs` `on_get_all` |
| `GetAllSceneGalleryInfoRsp` | S->C | 29016 | gallery_info_list, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_get_all` |
| `SceneGalleryInfoNotify` | S->C | 8663 | gallery_info | mapped | id and fields: dump name | `src/gallery/mod.rs` `send_info_notifies`; the per-kind `fill_info` in `src/gallery/kinds/balloon.rs`, `char_amusement.rs`, `counts.rs`, `flower.rs`, `handball.rs`, `luminance.rs` |
| `GalleryPreStartNotify` | S->C | 28914 | pre_start_end_time, gallery_id | mapped | id and fields: dump name | `src/gallery/mod.rs` `pre_start` |
| `GalleryStartNotify` | S->C | 21594 | gallery_id, player_count, start_time, owner_uid, end_time, flower_start_param | mapped | id and fields: dump name | `src/gallery/mod.rs` `do_start`; the flower param from `src/gallery/kinds/flower.rs` |
| `GalleryStopNotify` | S->C | 20042 | gallery_id, reason | mapped | id and fields: dump name (`reason` by the dump's `stop_reason`); 079 "Common Lua module bodies" | `src/gallery/mod.rs` `stop` |
| `GalleryBalloonShootNotify` | S->C | none | gallery_id*, add_score*, cur_score*, trigger_entity_id*, combo_disable_time*, combo* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not | `src/gallery/kinds/balloon.rs` `update_score` |
| `GalleryBalloonScoreNotify` | S->C | none | uid_score_map*, gallery_id* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not | `src/gallery/kinds/balloon.rs` `update_score` |
| `GalleryBrokenFloorFallNotify` | S->C | none | gallery_id*, fall_count* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not; 079 "Common Lua module bodies" | `src/gallery/kinds/counts.rs` `add_falls` |
| `GalleryBulletHitNotify` | S->C | none | gallery_id*, hit_count* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not; 079 "Common Lua module bodies" | `src/gallery/kinds/counts.rs` `add_hits` |
| `GalleryFallCatchNotify` | S->C | none | ball_catch_count_map*, time_cost*, add_score*, is_ground*, gallery_id*, cur_score* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not; 079 "Common Lua module bodies" | `src/gallery/kinds/fall.rs` `catch_notify` |
| `GalleryFallScoreNotify` | S->C | none | uid_brief_map*, gallery_id* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not | `src/gallery/kinds/fall.rs` `update_score` |
| `GalleryFlowerCatchNotify` | S->C | none | cur_score*, gallery_id* | missing | no 7.2 type paired with this name; plan 051 "Client recovery" lists the seven gallery score notifies; the 7.0 numbering maps them, v72 does not; 079 "Common Lua module bodies" | `src/gallery/kinds/flower.rs` `update_score` |
| `MultistagePlayInfoNotify` | S->C | 23302 | info | mapped | id and fields: dump name | `src/multistage/mod.rs` `notify_stage`, `notify_player`; the info built in `src/multistage/char_amusement.rs` and `hide_and_seek.rs` |
| `MultistagePlayStageEndNotify` | S->C | 9751 | play_index, group_id | mapped | id and fields: dump name | `src/multistage/mod.rs` `end_stage` |
| `MultistagePlayEndNotify` | S->C | 26192 | play_index, group_id | mapped | id and fields: dump name | `src/multistage/mod.rs` `end` |
| `SealBattleBeginNotify` | S->C | 7320 | battle_type, seal_entity_id, seal_max_progress, seal_radius | mapped | id: dump name; fields: dump name (battle_type, seal_entity_id); field shape (seal_max_progress); dump name, field shape (seal_radius) | `src/seal.rs` `start` |
| `SealBattleProgressNotify` | S->C | 7291 | end_time, progress, seal_entity_id, max_progress, seal_radius | mapped | id: dump name; fields: dump name (end_time, progress, seal_entity_id); dump name, field shape (seal_radius); field shape (max_progress) | `src/seal.rs` `progress_notify` |
| `SealBattleEndNotify` | S->C | 3720 | is_win, seal_entity_id | mapped | id and fields: dump name | `src/seal.rs` `end` |
| `HideAndSeekPlayerReadyNotify` | S->C | 27576 | uid_list | mapped | id: field shape; fields: field shape | src/multistage/hide_and_seek.rs `set_ready` |
| `HideAndSeekPlayerSetAvatarNotify` | S->C | 8658 | avatar_id, uid, costume_id | mapped | id: field shape; fields: field shape | src/multistage/hide_and_seek.rs `set_avatar` |

Named here, catalogued elsewhere:

- `CoinCollectChooseSkillReq` (no 7.2 id): named in a doc comment (`src/gallery/kinds/coin_collect.rs`); no handler, `CoinCollectSkills` stays empty.
- `InBattleMechanicusBuildingPointsNotify` (no 7.2 id): named in a comment (`src/multistage/mechanicus.rs`); base gives it no command.
- `EnterSceneReadyReq` (5046): played by the test harness (`src/testing.rs`).
- `SceneInitFinishReq` (4905): played by the test harness (`src/testing.rs`).
- `EnterSceneDoneReq` (1017): played by the test harness (`src/testing.rs`).
- `PostEnterSceneReq` (1696): played by the test harness (`src/testing.rs`).

## open-shen-world-home

Folder `crates/open-shen-world-home`. The home world: arrangement, comfort, plants, frames and the limited shop. Messages the game seam sends from this crate's builders say so in Where.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `HomeChangeEditModeReq` | C->S | 29979 | is_enter_edit_mode | mapped | id and fields: dump name | `src/handlers.rs` `on_change_edit_mode` |
| `HomeChangeEditModeRsp` | S->C | 27429 | is_enter_edit_mode, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_change_edit_mode` |
| `HomePreChangeEditModeNotify` | S->C | 9102 | is_enter_edit_mode | mapped | id and fields: dump name | `src/arrangement/edit.rs` `change_edit_mode` |
| `HomeEnterEditModeFinishReq` | C->S | 7167 | none | mapped | id: cmd id getter | `src/handlers.rs` `on_enter_edit_mode_finish` |
| `HomeEnterEditModeFinishRsp` | S->C | 7570 | retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_enter_edit_mode_finish` |
| `HomeGetArrangementInfoReq` | C->S | 28756 | scene_id_list | mapped | id: cmd id getter, logged packets; fields: list codec tag (scene_id_list 3) | `src/handlers.rs` `on_get_arrangement` |
| `HomeGetArrangementInfoRsp` | S->C | 8885 | scene_arrangement_info_list, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_get_arrangement` |
| `HomeGetBasicInfoReq` | C->S | 28172 | none | mapped | id: cmd id getter, logged packets (an empty class sent by the `HomeBasicInfoNotify` and `HomeGetArrangementInfoRsp` handlers) (009, 11-25-2026) | `src/handlers.rs` `on_get_basic_info` |
| `HomeSceneJumpReq` | C->S | 25477 | is_enter_room_scene | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS, field shape (is_enter_room_scene) | `src/handlers.rs` `on_scene_jump` |
| `HomeSceneJumpRsp` | S->C | 6728 | is_enter_room_scene, retcode | mapped | id: cmd id getter; fields: dump name (retcode), field shape (is_enter_room_scene, the obfuscated name of the Req's) | `src/handlers.rs` `on_scene_jump` |
| `HomeTransferReq` | C->S | 20057 | guid, is_transfer_to_main_house, is_transfer_to_safe_point | mapped | id: cmd id getter; fields: dump name, writer tags (guid); writer tags, sender match against an older client (is_transfer_to_main_house, is_transfer_to_safe_point: the 6.7 map's no-argument and mark senders) | `src/handlers.rs` `on_transfer` |
| `HomeTransferRsp` | S->C | 860 | retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_transfer` |
| `HomeKickPlayerReq` | C->S | 27541 | target_uid, is_kick_all | mapped | id and fields: dump name | `src/handlers.rs` `on_kick`, `kick` |
| `HomeKickPlayerRsp` | S->C | 22527 | target_uid, is_kick_all, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_kick` |
| `HomePlantWeedReq` | C->S | 25383 | field_guid, index | mapped | id and fields: dump name | `src/handlers.rs` `on_plant_weed` |
| `HomePlantWeedRsp` | S->C | 26934 | retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_plant_weed` |
| `HomePlantInfoNotify` | S->C | 5720 | field_list | mapped | id and fields: dump name | `src/handlers.rs` `notify_after_init`; the list from `src/plant/mod.rs` `field_list` |
| `HomePlantFieldNotify` | S->C | 6600 | field | mapped | id and fields: dump name | `src/handlers.rs` `notify_field` |
| `HomeUpdatePictureFrameInfoReq` | C->S | 26542 | picture_frame_info | mapped | id and fields: dump name | `src/handlers.rs` `on_update_picture_frame` |
| `HomeUpdatePictureFrameInfoRsp` | S->C | 685 | picture_frame_info, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_update_picture_frame` |
| `HomePictureFrameInfoNotify` | S->C | 3761 | picture_frame_info_list | mapped | id and fields: dump name | `src/handlers.rs` `on_update_picture_frame`, `notify_after_init`; the list from `src/arrangement/frames.rs` `frame_list` |
| `HomeCustomFurnitureInfoNotify` | S->C | 22966 | custom_furniture_info_list, used_sub_furniture_count_map, delete_custom_furniture_list | mapped | id and fields: dump name | `src/handlers.rs` `notify_after_init`; built by `src/arrangement/frames.rs` `custom_info`, `notify_custom_change` |
| `HomeBasicInfoNotify` | S->C | 27499 | basic_info | mapped | id and fields: dump name | `src/root.rs` `notify_basic_info` (from `src/arrangement/edit.rs` `change_edit_mode`, `src/handlers.rs` `on_get_basic_info`) |
| `HomeComfortInfoNotify` | S->C | 24226 | module_info_list | mapped | id and fields: dump name | `src/arrangement/edit.rs` `change_edit_mode`; built by `src/arrangement/comfort.rs` `info_notify` |
| `HomeLimitedShopInfoChangeNotify` | S->C | 1122 | goods_list | mapped | id and fields: dump name | `src/shop.rs` `apply_buy` |
| `OtherPlayerEnterHomeNotify` | S->C | 6557 | nickname, reason | mapped | id and fields: dump name | `src/visitors.rs` `tell_owner` |
| `PlayerQuitFromHomeNotify` | S->C | 731 | reason | mapped | id and fields: dump name | `src/visitors.rs` `quit_notify` |
| `HomeAvatarCostumeChangeNotify` | S->C | 25647 | avatar_id, costume_id | mapped | id and fields: dump name | src/module.rs `change_companion_costume` |
| `HomeAvatarSummonAllEventNotify` | S->C | 2245 | summon_event_list | mapped | id and fields: dump name | src/summon.rs `running_notify` |
| `HomeAvatarSummonEventReq` | C->S | 25293 | avatar_id, suit_id, guid | mapped | id: cmd id getter; fields: writer tags | src/handlers.rs `on_summon_event` |
| `HomeAvatarSummonEventRsp` | S->C | 449 | event_id, retcode | mapped | id and fields: dump name | src/handlers.rs `on_summon_event` |
| `HomeAvatarSummonFinishReq` | C->S | 2982 | event_id | mapped | id and fields: dump name | src/handlers.rs `on_summon_finish` |
| `HomeAvatarSummonFinishRsp` | S->C | 8997 | event_id, retcode | mapped | id and fields: dump name | src/handlers.rs `on_summon_finish` |
| `HomeChangeBgmNotify` | S->C | 2058 | bgm_id | mapped | id and fields: dump name | src/bgm.rs `change_bgm` |
| `HomeChangeBgmReq` | C->S | 28560 | bgm_id | mapped | id: field shape; fields: dump name | src/handlers.rs `on_change_bgm` |
| `HomeChangeBgmRsp` | S->C | 25773 | retcode | mapped | id: field shape; fields: dump name | src/handlers.rs `on_change_bgm` |
| `HomeClearGroupRecordReq` | C->S | 25578 | group_id | mapped | id: field shape (likely); fields: field shape (likely) | src/handlers.rs `on_clear_group_record` |
| `HomeClearGroupRecordRsp` | S->C | 2906 | group_id, retcode | mapped | id and fields: dump name | src/handlers.rs `on_clear_group_record` |
| `HomeFishFarmingInfoNotify` | S->C | 9502 | fish_farming_info_list | mapped | id and fields: dump name | src/fish.rs `info_notify` |
| `HomeGetGroupRecordReq` | C->S | 26657 | group_id | mapped | id: field shape (likely); fields: field shape (likely) | src/handlers.rs `on_get_group_record` |
| `HomeGetGroupRecordRsp` | S->C | 20025 | retcode, record_type | mapped | id and fields: dump name | src/handlers.rs `on_get_group_record` |
| `HomeGetOnlineStatusReq` | C->S | 3385 | none | mapped | id: cmd id getter, sender match against an older client | src/handlers.rs `on_get_online_status` |
| `HomeGetOnlineStatusRsp` | S->C | 28241 | player_info_list | mapped | id and fields: dump name | src/handlers.rs `on_get_online_status` |
| `HomeMarkPointNotify` | S->C | 5234 | mark_point_data_list | mapped | id and fields: dump name | src/scenes/marks.rs `mark_points`, `current_mark_points` |
| `HomeSaveArrangementNoChangeReq` | C->S | 21325 | scene_id | mapped | id and fields: dump name | src/handlers.rs `on_save_no_change` |
| `HomeSaveArrangementNoChangeRsp` | S->C | 20008 | retcode | mapped | id and fields: dump name | src/handlers.rs `on_save_no_change` |
| `HomeScenePointFishFarmingInfoNotify` | S->C | 2070 | fish_farming_info_list | mapped | id and fields: dump name | src/fish.rs `point_info_notify` |

Named here, catalogued elsewhere:

- `HomeEditCustomFurnitureReq` (2609): the game seam handles it; this crate supplies the checks (`src/arrangement/frames.rs`).
- `HomeUpdateArrangementInfoReq` (26470): the game seam handles it; this crate supplies `src/arrangement/edit.rs` `check_update`.
- `HomePlantSeedReq` (20900): the game seam's transaction; the world half is `src/plant/mod.rs` `seed`.
- `HomePlantInfoRsp` (26057): named in a doc comment of `src/plant/mod.rs`; nothing sends it, `HomePlantInfoNotify` carries the same list.

## open-shen-feature-home

Folder `crates/open-shen-feature-home`. Home progression: realm unlocks, furniture making, resources, companions and wood exchange. Every missing message here is a handler the 7.2 client cannot reach (plan 075 "Client recovery").

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `TryEnterHomeReq` | C->S | 1084 | target_uid, is_transfer_to_main_house, is_transfer_to_safe_point, target_point | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (target_uid, target_point); writer tags, dump name (is_transfer_to_main_house, is_transfer_to_safe_point: the obfuscated names of `HomeTransferReq`'s pair) | `src/enter.rs` `on_try_enter`, `check_enter` |
| `TryEnterHomeRsp` | S->C | 21603 | retcode, target_uid | mapped | id and fields: dump name | `src/enter.rs` `on_try_enter` (refusals only; the success reply is the game seam's) |
| `GetPlayerHomeCompInfoReq` | C->S | 9546 | none | mapped | id: field shape (likely), AstaPS: the fieldless class the realm entry routine sends first; the data also reaches the client through `PlayerHomeCompInfoNotify` | `src/unlock.rs` `on_get_comp_info` (answered with `PlayerHomeCompInfoNotify`, no Rsp type exists) |
| `PlayerHomeCompInfoNotify` | S->C | 25564 | comp_info | mapped | id and fields: dump name | `src/unlock.rs` `notify_comp_info` |
| `HomeChooseModuleReq` | C->S | 8792 | module_id | mapped | id and fields: dump name | `src/unlock.rs` `on_choose_module` |
| `HomeChooseModuleRsp` | S->C | 3766 | module_id, retcode | mapped | id and fields: dump name | `src/unlock.rs` `on_choose_module` |
| `HomeModuleSeenReq` | C->S | 28933 | seen_module_id_list | mapped | id and fields: dump name | `src/unlock.rs` `on_module_seen` |
| `HomeModuleSeenRsp` | S->C | 5295 | seen_module_id_list, retcode | mapped | id and fields: dump name | `src/unlock.rs` `on_module_seen` |
| `HomeModuleUnlockNotify` | S->C | 4238 | module_id | mapped | id and fields: dump name | `src/unlock.rs` `unlock_module` |
| `SetFriendEnterHomeOptionReq` | C->S | 9937 | option | mapped | id and fields: dump name | `src/unlock.rs` `on_set_friend_option` |
| `SetFriendEnterHomeOptionRsp` | S->C | 4710 | retcode | mapped | id and fields: dump name | `src/unlock.rs` `on_set_friend_option` |
| `UnlockedFurnitureFormulaDataNotify` | S->C | 24948 | furniture_id_list, is_all | mapped | id and fields: dump name | `src/unlock.rs` `unlock_formula`, `notify_all_formulas` |
| `UnlockedFurnitureSuiteDataNotify` | S->C | 22804 | furniture_suite_id_list, is_all | mapped | id and fields: dump name | `src/unlock.rs` `unlock_suite`, `notify_all_suites` |
| `HomeNewUnlockedBgmIdListNotify` | S->C | 2838 | new_unlocked_bgm_id_list | mapped | id and fields: dump name | `src/unlock.rs` `unlock_bgm` |
| `HomeAllUnlockedBgmIdListNotify` | S->C | 6736 | all_unlocked_bgm_id_list | mapped | id and fields: dump name | `src/unlock.rs` `notify_all_bgms` |
| `FurnitureMakeReq` | C->S | 28799 | none | mapped | id: field shape (likely), AstaPS: the fieldless class the realm entry routine sends third; its Rsp is mapped (5508) | `src/make/mod.rs` `on_make` |
| `FurnitureMakeRsp` | S->C | 5508 | furniture_make_slot, helped_data_list, make_info_list, furniture_make_slot_num | mapped | id: dump name; fields: dump name; writer tags (furniture_make_slot_num) | `src/make/mod.rs` `on_make` |
| `FurnitureMakeStartReq` | C->S | 23474 | make_id, avatar_id | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (make_id, avatar_id) | `src/make/mod.rs` `on_start` |
| `FurnitureMakeStartRsp` | S->C | 7946 | furniture_make_slot, retcode | mapped | id and fields: dump name | `src/make/mod.rs` `on_start` |
| `TakeFurnitureMakeReq` | C->S | 22440 | make_id, index, is_fast_finish | mapped | id: cmd id getter, dump name, AstaPS; fields: dump name (make_id, index); field shape (is_fast_finish) | `src/make/mod.rs` `on_take` |
| `TakeFurnitureMakeRsp` | S->C | 27476 | make_id, output_item_list, return_item_list, furniture_make_slot, retcode | mapped | id and fields: dump name (the two item lists by the obfuscated names of `TakeAllForgeOutputRsp`'s) | `src/make/mod.rs` `on_take` |
| `FurnitureMakeCancelReq` | C->S | 6034 | make_id, index | mapped | id and fields: dump name | `src/make/mod.rs` `on_cancel` |
| `FurnitureMakeCancelRsp` | S->C | 5970 | make_id, furniture_make_slot, retcode | mapped | id and fields: dump name | `src/make/mod.rs` `on_cancel` |
| `FurnitureMakeBeHelpedNotify` | S->C | 9956 | furniture_make_helped_data, furniture_make_slot | mapped | id and fields: dump name | `src/make/mod.rs` `apply_help` |
| `FurnitureMakeFinishNotify` | S->C | 58 | none | mapped | id: dump name | `src/make/mod.rs` `check_finish` |
| `FunitureMakeMakeInfoChangeNotify` | S->C | 894 | make_info | mapped | id and fields: dump name | `src/make/mod.rs` `take` |
| `FurnitureCurModuleArrangeCountNotify` | S->C | 27587 | furniture_arrange_count_list | mapped | id and fields: dump name | `src/snapshot/mod.rs` `notify_arrange_counts` |
| `GetHomeExchangeWoodInfoReq` | C->S | 4386 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | `src/shop/wood.rs` `on_info` |
| `GetHomeExchangeWoodInfoRsp` | S->C | 25452 | wood_info_list | mapped | id and fields: dump name | `src/shop/wood.rs` `on_info` |
| `HomeExchangeWoodReq` | C->S | 25790 | wood_id, material_count_map | mapped | id: cmd id getter, AstaPS (likely); fields: field shape (the class's only map and only uint32) | `src/shop/wood.rs` `on_exchange` |
| `HomeExchangeWoodRsp` | S->C | 5942 | wood_id, wood_count, retcode, exchanged_count | mapped | id: dump name; fields: dump name (wood_id, by the request's name for it; retcode, exchanged_count); field shape (wood_count); 079 "Home wood exchange limit" | `src/shop/wood.rs` `on_exchange` |
| `HomeResourceNotify` | S->C | 26107 | home_coin, fetter_exp | mapped | id: dump name; fields: reader offsets and the Trust Rank page's reads (home_coin, fetter_exp) | `src/snapshot/resource.rs` `notify` |
| `HomeResourceTakeHomeCoinReq` | C->S | 3464 | none | mapped | id: logged packets, dump name (an empty class sent from the Trust Rank page) | `src/snapshot/resource.rs` `on_take_coin` |
| `HomeResourceTakeHomeCoinRsp` | S->C | 1322 | home_coin, retcode | mapped | id: the Trust Rank page's handler for the home coin take; fields: dump name (the fields carry `HomeResourceNotify`'s and retcode's names) | `src/snapshot/resource.rs` `on_take_coin` |
| `HomeResourceTakeFetterExpReq` | C->S | 1980 | none | mapped | id: logged packets, dump name (an empty class sent from the Trust Rank page) | `src/snapshot/resource.rs` `on_take_fetter` |
| `HomeResourceTakeFetterExpRsp` | S->C | 3653 | fetter_exp, retcode | mapped | id: the Trust Rank page's handler for the companionship exp take; fields: dump name (the fields carry `HomeResourceNotify`'s and retcode's names) | `src/snapshot/resource.rs` `on_take_fetter` |
| `HomeAvatarTalkReq` | C->S | 28860 | avatar_id, talk_id | mapped | id and fields: dump name | `src/snapshot/companion.rs` `on_talk` |
| `HomeAvatarTalkRsp` | S->C | 22912 | avatar_talk_info, retcode | mapped | id and fields: dump name | `src/snapshot/companion.rs` `on_talk` |
| `HomeAvatarTalkFinishInfoNotify` | S->C | 23838 | avatar_talk_info_list | mapped | id and fields: dump name | `src/snapshot/companion.rs` `notify_all` |
| `HomeAvatarRewardEventGetReq` | C->S | 9267 | event_id | mapped | id and fields: dump name | `src/snapshot/companion.rs` `on_reward_get` |
| `HomeAvatarRewardEventGetRsp` | S->C | 28386 | event_id, item_list, retcode | mapped | id and fields: dump name | `src/snapshot/companion.rs` `on_reward_get` |
| `HomeAvatarRewardEventNotify` | S->C | 748 | reward_event, pending_list, is_event_trigger | mapped | id and fields: dump name | `src/snapshot/companion.rs` `notify_events` |
| `HomeAvatarAllFinishRewardNotify` | S->C | 21929 | event_id_list | mapped | id and fields: dump name | `src/snapshot/companion.rs` `notify_finished` |
| `HomeComfortInfoNotify` | S->C | 24226 | module_info_list | mapped | id and fields: dump name | `src/snapshot/mod.rs` `comfort_info` (built here, sent by the game seam) |
| `FurnitureMakeSlotUnlockReq` | C->S | 3084 | furniture_make_slot_num | mapped | id: cmd id getter, logged packets; fields: logged packets | src/make/mod.rs `on_slot_unlock` |
| `FurnitureMakeSlotUnlockRsp` | S->C | 25257 | furniture_make_slot_num | mapped | id: cmd id getter; fields: writer tags | src/make/mod.rs `on_slot_unlock` |
| `GetFurnitureCurModuleArrangeCountReq` | C->S | 498 | none | mapped | id: field shape (likely) | src/snapshot/mod.rs `on_get_arrange_count` |
| `GetHomeLevelUpRewardReq` | C->S | 4857 | level | mapped | id: field shape; fields: field shape | src/snapshot/trust.rs `on_level_reward` |
| `GetHomeLevelUpRewardRsp` | S->C | 2562 | level, retcode | mapped | id: field shape; fields: field shape | src/snapshot/trust.rs `on_level_reward` |
| `HomeBlueprintInfoNotify` | S->C | 22111 | is_allow_friend_copy, is_need_owner_confirm | mapped | id and fields: dump name | src/blueprint.rs `info_notify` |
| `HomeCreateBlueprintReq` | C->S | 21734 | slot_id, scene_arrangement_info | mapped | id and fields: dump name | src/blueprint.rs `on_create` |
| `HomeCreateBlueprintRsp` | S->C | 25045 | retcode, slot_info | mapped | id and fields: dump name | src/blueprint.rs `on_create`, `published`, `create_refusal` |
| `HomeDeleteBlueprintReq` | C->S | 3184 | slot_id | mapped | id and fields: dump name | src/blueprint.rs `on_delete` |
| `HomeDeleteBlueprintRsp` | S->C | 23779 | slot_id, retcode | mapped | id and fields: dump name | src/blueprint.rs `delete_answer` |
| `HomeGetBlueprintSlotInfoReq` | C->S | 1177 | none | mapped | id: logged packets | src/blueprint.rs `on_slot_info` |
| `HomeGetBlueprintSlotInfoRsp` | S->C | 9551 | retcode, slot_info_list | mapped | id and fields: dump name | src/blueprint.rs `on_slot_info` |
| `HomeMarkPointNotify` | S->C | 5234 | none | mapped | id: dump name | src/snapshot/mod.rs `on_owner_left`, `mark_points` (kept and resent whole; world-home builds it) |
| `HomePreviewBlueprintReq` | C->S | 21622 | share_code | mapped | id: cmd id getter; fields: field shape | src/blueprint.rs `preview` |
| `HomePreviewBlueprintRsp` | S->C | 27937 | share_code, retcode, scene_arrangement_info | mapped | id and fields: dump name | src/blueprint.rs `preview`, `previewed` |
| `HomeSearchBlueprintReq` | C->S | 1311 | share_code | mapped | id: field shape; fields: dump name | src/blueprint.rs `on_search` |
| `HomeSearchBlueprintRsp` | S->C | 7944 | search_info, retcode | mapped | id and fields: dump name | src/blueprint.rs `search_answer` |
| `HomeSetBlueprintFriendOptionReq` | C->S | 28739 | is_allow_friend_copy, is_need_owner_confirm | mapped | id: cmd id getter; fields: field shape | src/blueprint.rs `on_set_friend_option` |
| `HomeSetBlueprintFriendOptionRsp` | S->C | 22594 | retcode, is_allow_friend_copy, is_need_owner_confirm | mapped | id and fields: dump name | src/blueprint.rs `on_set_friend_option` |
| `HomeSetBlueprintSlotOptionReq` | C->S | 4917 | slot_id, is_allow_copy | mapped | id and fields: dump name | src/blueprint.rs `on_set_option` |
| `HomeSetBlueprintSlotOptionRsp` | S->C | 9185 | slot_id, is_allow_copy, retcode | mapped | id and fields: dump name | src/blueprint.rs `option_answer` |
| `PlayerApplyCreateBlueprintResultReq` | C->S | 25479 | apply_uid, is_agreed | mapped | id: cmd id getter; fields: dump name | src/blueprint.rs `on_apply_result` |
| `PlayerApplyCreateBlueprintResultRsp` | S->C | 26914 | retcode, apply_uid, is_agreed | mapped | id: cmd id getter; fields: dump name | src/blueprint.rs `on_apply_result` |
| `TakeFurnitureMakeAllReq` | C->S | 29927 | take_info_list | mapped | id: cmd id getter, logged packets; fields: writer tags, logged packets | src/make/mod.rs `on_take_all` |
| `TakeFurnitureMakeAllRsp` | S->C | 23934 | output_item_list, return_item_list, furniture_make_slot, retcode, make_id_list | mapped | id: cmd id getter; fields: writer tags, dump name (output_item_list, return_item_list, furniture_make_slot, retcode); writer tags (make_id_list) | src/make/mod.rs `on_take_all` |

Named here, catalogued elsewhere:

- `AvatarFetterDataNotify` (7234): asserted in a test (`src/snapshot/resource.rs`); player-core sends it.
- `HomeComfortInfoNotify` (24226): built in `src/snapshot/mod.rs` for the game seam to send outside the home.

## open-shen-feature-tower

Folder `crates/open-shen-feature-tower`. Spiral Abyss. `TowerEnterLevelRsp` and `TowerLevelEndNotify` are built here and sent by the game seam.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `TowerAllDataReq` | C->S | 22477 | is_interact | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, field shape (is_interact) | `src/handlers.rs` `on_all_data` |
| `TowerAllDataRsp` | S->C | 5207 | tower_schedule_id, tower_floor_record_list, cur_level_record, next_schedule_change_time, schedule_start_time, floor_open_time_map, is_finished_entrance_floor, is_first_interact, monthly_brief, last_schedule_monthly_brief | mapped | id: dump name; fields: AstaPS (tower_schedule_id); dump name (tower_floor_record_list, cur_level_record, is_finished_entrance_floor, is_first_interact, monthly_brief, last_schedule_monthly_brief); writer tags, sender match against an older client, dump name (next_schedule_change_time, schedule_start_time); writer tags, sender match against an older client (floor_open_time_map) | `src/handlers.rs` `on_all_data` |
| `TowerBriefDataNotify` | S->C | 8853 | tower_schedule_id, next_schedule_change_time, total_star_num, last_floor_index, last_level_index, is_finished_entrance_floor, schedule_start_time | mapped | id: dump name; fields: dump name (tower_schedule_id, is_finished_entrance_floor); sender match against an older client, dump name (next_schedule_change_time, schedule_start_time); writer tags, sender match against an older client (total_star_num); sender match against an older client (last_floor_index, last_level_index) | `src/handlers.rs` `notify_brief` (login burst, `src/lib.rs`) |
| `TowerCurLevelRecordChangeNotify` | S->C | 4645 | cur_level_record | mapped | id and fields: dump name | `src/handlers.rs` `notify_cur_level` |
| `TowerFloorRecordChangeNotify` | S->C | 23941 | tower_floor_record_list, is_finished_entrance_floor | mapped | id and fields: dump name | `src/handlers.rs` `notify_floor_records` |
| `TowerRecordHandbookReq` | C->S | 25739 | none | mapped | id: cmd id getter | `src/handlers.rs` `on_record_handbook` |
| `TowerRecordHandbookRsp` | S->C | 23737 | monthly_detail_list | mapped | id and fields: dump name | `src/handlers.rs` `on_record_handbook` |
| `TowerTeamSelectReq` | C->S | 25913 | floor_id, tower_team_list | mapped | id and fields: dump name | `src/progress/team.rs` `on_team_select`, `select_teams` |
| `TowerTeamSelectRsp` | S->C | 3450 | retcode | mapped | id and fields: dump name | `src/progress/team.rs` `on_team_select` |
| `TowerBuffSelectReq` | C->S | 705 | tower_buff_id | mapped | id and fields: dump name | `src/progress/mod.rs` `on_buff_select` |
| `TowerBuffSelectRsp` | S->C | 8282 | retcode, tower_buff_id | mapped | id and fields: dump name | `src/progress/mod.rs` `on_buff_select` |
| `TowerEnterLevelRsp` | S->C | 28131 | tower_buff_id_list, floor_id, level_index | mapped | id and fields: dump name | `src/progress/mod.rs` `enter_level` (built here, the game seam sends it and fills the retcode) |
| `TowerSurrenderReq` | C->S | 5339 | none | mapped | id: cmd id getter, sender match against an older client | `src/progress/mod.rs` `on_surrender` |
| `TowerSurrenderRsp` | S->C | 2048 | none | mapped | id: dump name | `src/progress/mod.rs` `on_surrender` |
| `TowerGetFloorStarRewardReq` | C->S | 22750 | floor_id | mapped | id and fields: dump name | `src/settle/reward.rs` `on_floor_star_reward` |
| `TowerGetFloorStarRewardRsp` | S->C | 6516 | retcode, floor_id | mapped | id and fields: dump name | `src/settle/reward.rs` `on_floor_star_reward` |
| `TowerLevelEndNotify` | S->C | 9862 | reward_item_list, finished_star_cond_list, is_success, continue_state, next_floor_id | mapped | id: dump name; fields: dump name (reward_item_list, finished_star_cond_list, is_success); writer tags (continue_state, next_floor_id) | `src/settle/mod.rs` `pass_level`, `on_dungeon_settled` (built here, the game seam sends it as `DungeonSettleNotify.tower_level_end_notify`); never sent alone, only inside `DungeonSettleNotify` field `tower_level_end_notify` |

Named here, catalogued elsewhere:

- `DungeonSettleNotify` (26907): not sent here; the tower notify rides in its `tower_level_end_notify`, sent by the game seam.

## open-shen-feature-exploration

Folder `crates/open-shen-feature-exploration`. Reputation, bounties, blossoms, offerings, group links, routines, investigations, Aranara and fishing.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AcceptCityReputationRequestReq` | C->S | 2948 | city_id, request_id | mapped | id: cmd id getter, dump name; fields: writer tags, dump name (city_id, request_id) | `src/city/reputation/request.rs` `on_accept` |
| `AcceptCityReputationRequestRsp` | S->C | 7298 | city_id, request_id, retcode | mapped | id and fields: dump name | `src/city/reputation/request.rs` `on_accept` |
| `AddAranaraCollectionNotify` | S->C | 870 | from_state, collection_type, collection_id, target_state | mapped | id: dump name; fields: writer tags (from_state, target_state); dump name (collection_type, collection_id) | `src/aranara.rs` `change` |
| `AranaraCollectionDataNotify` | S->C | 21372 | collection_suite_list (AranaraCollectionSuite: collection_id_state_map, collection_type) | mapped | id and fields: dump name | `src/aranara.rs` `notify_all` (login burst) |
| `BlossomBriefInfoNotify` | S->C | 4404 | brief_info_list (BlossomBriefInfo: pos, city_id, reward_id, monster_level, state, refresh_id, circle_camp_id, scene_id, is_guide_opened, resin) | mapped | id and fields: dump name | `src/open_world/blossom.rs` `notify_all` (login burst), `broadcast` |
| `CancelCityReputationRequestReq` | C->S | 22728 | city_id, request_id | mapped | id: cmd id getter, dump name; fields: writer tags, dump name (city_id, request_id) | `src/city/reputation/request.rs` `on_cancel` |
| `CancelCityReputationRequestRsp` | S->C | 24345 | city_id, request_id, retcode | mapped | id and fields: dump name | `src/city/reputation/request.rs` `on_cancel` |
| `CityReputationDataNotify` | S->C | 4854 | simple_info_list (CityReputationSimpleInfo: city_id, level) | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `notify_all` (login burst) |
| `CityReputationLevelupNotify` | S->C | 25466 | city_id, level | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `add_exp` |
| `DeathZoneInfoNotify` | S->C | 6911 | death_zone_info_list (DeathZoneInfo: id, is_open) | mapped | id and fields: dump name | `src/open_world/regional_play/death_zone.rs` `world_notify` (sent on world entry by the game seam) |
| `GetAreaExplorePointReq` | C->S | 8137 | area_id_list | mapped | id: cmd id getter, sender match against an older client; fields: field shape (area_id_list) | `src/city/explore.rs` `on_get_area_explore_point` |
| `GetAreaExplorePointRsp` | S->C | 9854 | area_id_list, explore_point_list | mapped | id and fields: dump name | `src/city/explore.rs` `on_get_area_explore_point` |
| `GetBlossomBriefInfoListReq` | C->S | 27168 | city_id_list | mapped | id: AstaPS; fields: field shape (city_id_list) | `src/open_world/blossom.rs` `on_get_brief_info_list` |
| `GetBlossomBriefInfoListRsp` | S->C | 20090 | brief_info_list (`BlossomBriefInfo`), retcode | mapped | id and fields: dump name | `src/open_world/blossom.rs` `on_get_brief_info_list` |
| `GetCityHuntingOfferReq` | C->S | 26957 | city_id | mapped | id: sender match against an older client; fields: dump name, field shape (city_id) | `src/open_world/hunting.rs` `on_get_offer` |
| `GetCityHuntingOfferRsp` | S->C | 22960 | city_id, retcode, hunting_offer_list (HuntingOfferData: hunting_pair, city_id, state), ongoing_hunting_pair, cur_week_finished_count, next_refresh_time | mapped | id and fields: dump name | `src/open_world/hunting.rs` `on_get_offer` |
| `GetCityReputationInfoReq` | C->S | 26100 | city_id | mapped | id: sender match against an older client; fields: dump name, field shape (city_id) | `src/city/reputation/mod.rs` `on_get_info` |
| `GetCityReputationInfoRsp` | S->C | 21262 | city_id, retcode, city_reputation_info (CityReputationInfo: level, exp, taken_level_reward_list, next_refresh_time, explore_info, hunt_info, request_info, quest_info, total_accept_request_num*; CityReputationQuestInfo: is_open, taken_parent_quest_reward_list*, finished_parent_quest_list*) | partial | id and fields: dump name; nested fields marked `*` are not mapped | `src/city/reputation/mod.rs` `on_get_info`, `info` |
| `GetCityReputationMapInfoReq` | C->S | 29401 | none | mapped | id: cmd id getter, sender match against an older client | `src/city/reputation/mod.rs` `on_get_map_info` |
| `GetCityReputationMapInfoRsp` | S->C | 27248 | retcode, reward_info_list (CityReputationRewardInfo: type, reward_city_list, reward_tribe_list), unlock_hunting_city_list*, reward_city_list*, is_new_request*, is_new_hunting* | partial | id: dump name; reward_info_list: dump name, parser tags; not in 7.2: unlock_hunting_city_list, reward_city_list; not mapped: is_new_request, is_new_hunting (bools 2, 3, 10 unread) | `src/city/reputation/mod.rs` `on_get_map_info` |
| `GetHuntingOfferRewardReq` | C->S | 25097 | hunting_pair, city_id | mapped | id: cmd id getter, dump name; fields: writer tags (hunting_pair, city_id) | `src/open_world/hunting.rs` `on_get_reward` |
| `GetHuntingOfferRewardRsp` | S->C | 20985 | city_id, hunting_pair, retcode | mapped | id and fields: dump name | `src/open_world/hunting.rs` `on_get_reward` |
| `GetSceneAreaRsp` | S->C | 4256 | city_info_list (CityInfo: city_id, level, crystal_num), scene_id | mapped | id and fields: dump name | `src/city/mod.rs` `fill_scene_area_rsp` (the scene code sends the reply; `scene_id` is read, not written) |
| `GroupLinkAllNotify` | S->C | 4929 | bundle_list (GroupLinkBundle: bundle_id, radius, center, is_activated, is_show_mark, scene_id) | mapped | id and fields: dump name | `src/open_world/group_link.rs` `world_notify`, `notify_all` (login burst) |
| `GroupLinkChangeNotify` | S->C | 22695 | bundle (GroupLinkBundle: bundle_id, radius, center, is_activated, is_show_mark, scene_id) | mapped | id and fields: dump name | `src/open_world/group_link.rs` `register`, `set_activated` |
| `GroupLinkDeleteNotify` | S->C | 24562 | bundle_id | mapped | id and fields: dump name | `src/open_world/group_link.rs` `unregister` |
| `GroupLinkMarkUpdateNotify` | S->C | 5049 | bundle (GroupLinkBundle: bundle_id, radius, center, is_activated, is_show_mark, scene_id) | mapped | id and fields: dump name | `src/open_world/group_link.rs` `set_mark_shown` |
| `HuntingFailNotify` | S->C | 24546 | hunting_pair | mapped | id and fields: dump name | `src/open_world/hunting.rs` `terminate` |
| `HuntingGiveUpReq` | C->S | 28339 | hunting_pair | mapped | id and fields: dump name | `src/open_world/hunting.rs` `on_give_up`, `give_up` |
| `HuntingGiveUpRsp` | S->C | 23520 | hunting_pair, retcode | mapped | id and fields: dump name | `src/open_world/hunting.rs` `on_give_up` |
| `HuntingOngoingNotify` | S->C | 20887 | hunting_pair, next_position, is_started, is_final, finish_clue_count, fail_time | mapped | id and fields: dump name | `src/open_world/hunting.rs` `notify_ongoing` (login burst) |
| `HuntingRevealClueNotify` | S->C | 9486 | hunting_pair, clue_position, finished_group_id, finish_clue_count | mapped | id and fields: dump name | `src/open_world/hunting.rs` `advance` |
| `HuntingRevealFinalNotify` | S->C | 7247 | hunting_pair, final_position, finished_group_id | mapped | id and fields: dump name | `src/open_world/hunting.rs` `advance` |
| `HuntingStartNotify` | S->C | 9151 | hunting_pair, clue_position, is_final, fail_time | mapped | id and fields: dump name | `src/open_world/hunting.rs` `advance` |
| `HuntingSuccessNotify` | S->C | 23514 | hunting_pair | mapped | id and fields: dump name | `src/open_world/hunting.rs` `succeed` |
| `LevelupCityReq` | C->S | 9518 | area_id, item_num, scene_id | mapped | id and fields: dump name | `src/city/mod.rs` `on_levelup`, `check` |
| `LevelupCityRsp` | S->C | 2872 | scene_id, area_id, city_info (`CityInfo`), retcode | mapped | id and fields: dump name | `src/city/mod.rs` `on_levelup` |
| `MarkTargetInvestigationMonsterNotify` | C->S | 7277 | selected_investigation_id, selected_monster (InvestigationMonsterBasicInfo: group_id, scene_id, monster_id), investigation_monster_id*, scene_id*, group_id*, monster_id* | partial | id and fields: dump name; not mapped: investigation_monster_id, scene_id, group_id, monster_id | `src/investigation.rs` `on_mark_target_monster` |
| `OfferingInteractReq` | C->S | 8367 | offering_id | mapped | id: sender match against an older client; fields: dump name, field shape (offering_id) | `src/offering/mod.rs` `on_interact` |
| `OfferingInteractRsp` | S->C | 8177 | offering_data (PlayerOfferingData: offering_id, level, taken_level_reward_list, is_new_max_level, is_first_interact), retcode | mapped | id and fields: dump name | `src/offering/mod.rs` `on_interact`, `client_data` |
| `OpenBlossomCircleCampGuideNotify` | C->S | 26611 | refresh_id, circle_camp_id_list | mapped | id: AstaPS; fields: dump name, field shape (refresh_id); field shape (circle_camp_id_list) | `src/open_world/blossom.rs` `on_open_guide` |
| `PlayerFishingDataNotify` | S->C | 4851 | last_fish_rod_id | mapped | id and fields: dump name | `src/open_world/fishing.rs` `notify_all` (login burst), `set_last_rod` |
| `PlayerInvestigationAllInfoNotify` | S->C | 507 | investigation_list (Investigation: id, state, progress, total_progress), investigation_target_list (InvestigationTarget: quest_id, investigation_id, state, progress, total_progress) | mapped | id and fields: dump name | `src/investigation.rs` `notify_all` (login burst) |
| `PlayerInvestigationNotify` | S->C | 27147 | investigation_list | mapped | id and fields: dump name | `src/investigation.rs` `notify_chapter` |
| `PlayerInvestigationTargetNotify` | S->C | 24668 | investigation_target_list | mapped | id and fields: dump name | `src/investigation.rs` `notify_targets` |
| `PlayerOfferingDataNotify` | S->C | 8849 | offering_data_list (PlayerOfferingData: offering_id, level, taken_level_reward_list, is_new_max_level, is_first_interact) | mapped | id and fields: dump name | `src/offering/mod.rs` `notify_all` (login burst) |
| `PlayerOfferingReq` | C->S | 148 | offering_id | mapped | id: sender match against an older client; fields: dump name, field shape (offering_id) | `src/offering/mod.rs` `on_offering` |
| `PlayerOfferingRsp` | S->C | 20556 | offering_data (`PlayerOfferingData`), item_list, retcode | mapped | id and fields: dump name | `src/offering/mod.rs` `on_offering` |
| `PlayerRoutineDataNotify` | S->C | 2582 | routine_info_list (PlayerRoutineInfo: finished_num, routine_type) | mapped | id and fields: dump name | `src/open_world/routine.rs` `notify_all` (login burst) |
| `ShowMessageNotify` | S->C | 25545 | msg_id, params (MsgParam: int_param) | mapped | id and fields: dump name | `src/open_world/routine.rs` `show_message` |
| `TakeCityReputationExploreRewardReq` | C->S | 5894 | explore_id_list, city_id | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `on_take_explore_reward` |
| `TakeCityReputationExploreRewardRsp` | S->C | 20679 | city_id, explore_id_list, item_list, retcode | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `on_take_explore_reward` |
| `TakeCityReputationLevelRewardReq` | C->S | 2027 | city_id, level | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `on_take_level_reward` |
| `TakeCityReputationLevelRewardRsp` | S->C | 20351 | city_id, level, item_list, retcode | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `on_take_level_reward` |
| `TakeCityReputationParentQuestReq` | C->S | 3863 | parent_quest_list, city_id | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `on_take_parent_quest_reward` |
| `TakeCityReputationParentQuestRsp` | S->C | 8748 | city_id, parent_quest_list, item_list, retcode | mapped | id and fields: dump name | `src/city/reputation/mod.rs` `on_take_parent_quest_reward` |
| `TakeHuntingOfferReq` | C->S | 22553 | hunting_pair, city_id | mapped | id: cmd id getter, dump name; fields: writer tags (hunting_pair, city_id) | `src/open_world/hunting.rs` `on_take_offer`, `take_offer` |
| `TakeHuntingOfferRsp` | S->C | 27750 | city_id, hunting_pair, retcode | mapped | id and fields: dump name | `src/open_world/hunting.rs` `on_take_offer` |
| `TakeInvestigationRewardReq` | C->S | 9056 | id | mapped | id: AstaPS; fields: dump name, field shape (id) | `src/investigation.rs` `on_take_reward` |
| `TakeInvestigationRewardRsp` | S->C | 21327 | retcode | mapped | id and fields: dump name | `src/investigation.rs` `on_take_reward` |
| `TakeInvestigationTargetRewardReq` | C->S | 29063 | quest_id | mapped | id: AstaPS; fields: dump name, field shape (quest_id) | `src/investigation.rs` `on_take_target_reward` |
| `TakeInvestigationTargetRewardRsp` | S->C | 21430 | retcode | mapped | id and fields: dump name | `src/investigation.rs` `on_take_target_reward` |
| `TakeOfferingLevelRewardReq` | C->S | 26724 | offering_id, level | mapped | id and fields: dump name | `src/offering/mod.rs` `on_take_level_reward` |
| `TakeOfferingLevelRewardRsp` | S->C | 24799 | offering_id, take_level, item_list, retcode | mapped | id and fields: dump name | `src/offering/mod.rs` `on_take_level_reward` |
| `WorldAllRoutineTypeNotify` | S->C | 8889 | world_routine_type_list (WorldRoutineTypeInfo: routine_type, next_refresh_time, world_routine_info_list; WorldRoutineInfo: routine_id, progress, finish_progress, is_finished) | mapped | id and fields: dump name | `src/open_world/routine.rs` `world_notify` (sent on world entry by the game seam) |
| `WorldOwnerBlossomBriefInfoNotify` | S->C | 20409 | brief_info_list (`BlossomBriefInfo`) | mapped | id and fields: dump name | `src/open_world/blossom.rs` `world_notify` (sent on world entry by the game seam), `broadcast` |
| `WorldRoutineChangeNotify` | S->C | 21220 | routine_type, routine_info (`WorldRoutineInfo`) | mapped | id and fields: dump name | `src/open_world/routine.rs` `add_progress` |
| `WorldRoutineTypeCloseNotify` | S->C | 28414 | routine_type | mapped | id and fields: dump name | `src/open_world/routine.rs` `close` |
| `WorldRoutineTypeRefreshNotify` | S->C | 28291 | world_routine_type (`WorldRoutineTypeInfo`) | mapped | id and fields: dump name | `src/open_world/routine.rs` `try_refresh` |
| `CutSceneBeginNotify` | S->C | 21974 | cutscene_id | mapped | id and fields: dump name | src/offering/mod.rs `play_cutscene` |
| `GetHuntingV2OfferReq` | C->S | 26037 | city_id | mapped | id: cmd id getter; fields: dump name | src/natlan/bounty.rs `on_get_offer` |
| `GetHuntingV2OfferRsp` | S->C | 22591 | city_id, retcode, offer_list, next_refresh_time | mapped | id: cmd id getter; fields: dump name | src/natlan/bounty.rs `on_get_offer` |
| `GetTribalReputationInfoReq` | C->S | 2632 | tribe_id | mapped | id: cmd id getter; fields: field shape | src/natlan/tribal.rs `on_get_info` |
| `GetTribalReputationInfoRsp` | S->C | 20531 | tribal_reputation_info, retcode | mapped | id: cmd id getter; fields: field shape | src/natlan/tribal.rs `on_get_info` |
| `HuntingV2GiveUpReq` | C->S | 28326 | region_id, city_id | mapped | id: cmd id getter; fields: dump name | src/natlan/bounty.rs `on_give_up` |
| `HuntingV2GiveUpRsp` | S->C | 25569 | region_id, city_id, retcode | mapped | id: cmd id getter; fields: dump name | src/natlan/bounty.rs `on_give_up` |
| `TakeHuntingV2OfferReq` | C->S | 27080 | city_id, region_id, tribe_id | mapped | id: cmd id getter; fields: dump name | src/natlan/bounty.rs `on_take_offer` |
| `TakeHuntingV2OfferRsp` | S->C | 28842 | tribe_id, city_id, region_id, retcode | mapped | id: cmd id getter; fields: dump name | src/natlan/bounty.rs `on_take_offer` |
| `TakeTribalReputationExploreRewardReq` | C->S | 4488 | tribe_id, explore_id_list | mapped | id: cmd id getter; fields: field shape (tribe_id); dump name (explore_id_list) | src/natlan/tribal.rs `on_take_explore_reward` |
| `TakeTribalReputationExploreRewardRsp` | S->C | 4390 | tribe_id, explore_id_list, item_list, retcode | mapped | id: cmd id getter; fields: field shape (tribe_id, retcode); dump name (explore_id_list, item_list) | src/natlan/tribal.rs `on_take_explore_reward` |
| `TakeTribalReputationLevelRewardReq` | C->S | 8637 | tribe_id, level | mapped | id: cmd id getter; fields: field shape | src/natlan/tribal.rs `on_take_level_reward` |
| `TakeTribalReputationLevelRewardRsp` | S->C | 27642 | tribe_id, level, retcode | mapped | id: cmd id getter; fields: field shape | src/natlan/tribal.rs `on_take_level_reward` |
| `TakeTribalReputationParentQuestReq` | C->S | 27435 | tribe_id, parent_quest_list | mapped | id: cmd id getter; fields: field shape (tribe_id); dump name (parent_quest_list) | src/natlan/tribal.rs `on_take_parent_quest_reward` |
| `TakeTribalReputationParentQuestRsp` | S->C | 1494 | tribe_id, parent_quest_list, item_list, retcode | mapped | id: cmd id getter; fields: field shape (tribe_id, retcode); dump name (parent_quest_list, item_list) | src/natlan/tribal.rs `on_take_parent_quest_reward` |
| `TribalReputationDataNotify` | S->C | 2674 | brief_info_list | mapped | id: cmd id getter; fields: dump name | src/natlan/tribal.rs `notify_all` |
| `TribalReputationExpNotify` | S->C | 9664 | tribe_id, level, exp, old_level | mapped | id: cmd id getter; fields: field shape | src/natlan/tribal.rs `add_exp` |

Named here, catalogued elsewhere:

- `FishCastRodReq` (1654): named in a comment (`src/open_world/fishing.rs`); the game seam handles it (`src/seam/exploration/fishing.rs` `cast_rod`).
- `GadgetChainLevelChangeNotify` (21874): read in tests; player-core sends it.
- `ItemAddHintNotify` (5662): read in tests; player-core sends it.
- `GetInvestigationMonsterReq` (29386): the game seam handles it with `monster_listing` (`src/investigation.rs`).
- `GetInvestigationMonsterRsp` (22631): the game seam sends it from `monster_listing`.
- `InvestigationMonsterUpdateNotify` (26189): the game seam sends it from `retrack`, which reads base `InvestigationMonster` fields 7.2 moved.
- `WorldOwnerBlossomScheduleInfoNotify` (5954): its `BlossomScheduleInfo` comes from `src/open_world/blossom.rs` `schedule_info`; script-feature-exploration sends it.

## open-shen-feature-craft

Folder `crates/open-shen-feature-craft`. Combine, compound, cooking, forging and the Escoffier skill.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AvatarEscoffierSkillCookReq` | C->S | 2787 | none | mapped | id: sender match against an older client | `src/cook/mod.rs` `on_escoffier_cook` |
| `AvatarEscoffierSkillCookRsp` | S->C | 2713 | item_list, last_refresh_time, finished_weekly_cook_num, retcode | mapped | id: AstaPS, field shape; fields: AstaPS (item_list); AstaPS, field shape (retcode); the two counts by their values | `src/cook/mod.rs` `on_escoffier_cook`, `ability_cook` |
| `CombineDataNotify` | S->C | 24832 | combine_id_list | mapped | id and fields: dump name | `src/combine.rs` `notify_all` (login burst) |
| `CombineFormulaDataNotify` | S->C | 263 | combine_id, is_locked | mapped | id and fields: dump name | `src/unlock.rs` `unlock_combine` |
| `CombineReq` | C->S | 3580 | avatar_guid, combine_count, combine_id | mapped | id and fields: dump name | `src/combine.rs` `on_combine`, `combine` |
| `CombineRsp` | S->C | 1150 | combine_id, combine_count, avatar_guid, retcode, cost_item_list, result_item_list, total_random_item_list, total_return_item_list*, total_extra_item_list* | partial | id: dump name; fields: dump name (combine_id, combine_count, avatar_guid, retcode, cost_item_list); writer tags (result_item_list); field shape (total_random_item_list); not mapped: total_return_item_list, total_extra_item_list | `src/combine.rs` `on_combine` |
| `CompoundDataNotify` | S->C | 23233 | unlock_compound_list, compound_que_data_list (CompoundQueueData: wait_count, output_count, compound_id, output_time) | mapped | id and fields: dump name | `src/cook/compound.rs` `notify_all` (login burst) |
| `CookDataNotify` | S->C | 3732 | recipe_data_list (CookRecipeData: recipe_id, proficiency), grade | mapped | id and fields: dump name | `src/cook/mod.rs` `notify_all` (login burst) |
| `CookRecipeDataNotify` | S->C | 3020 | recipe_data (CookRecipeData: recipe_id) | mapped | id and fields: dump name | `src/unlock.rs` `unlock_recipe` |
| `ForgeDataNotify` | S->C | 27588 | forge_id_list, max_queue_num, forge_queue_map (ForgeQueueData: total_finish_timestamp, unfinished_count, next_finish_timestamp, forge_id, avatar_id, finish_count, queue_id) | mapped | id and fields: dump name | `src/forge.rs` `notify_all` (login burst) |
| `ForgeFormulaDataNotify` | S->C | 25150 | forge_id, is_locked | mapped | id and fields: dump name | `src/unlock.rs` `unlock_forge` |
| `ForgeGetQueueDataReq` | C->S | 1147 | none | mapped | id: cmd id getter | `src/forge.rs` `on_forge_get_queue_data` |
| `ForgeGetQueueDataRsp` | S->C | 3970 | forge_queue_map, max_queue_num | mapped | id and fields: dump name | `src/forge.rs` `on_forge_get_queue_data` |
| `ForgeQueueDataNotify` | S->C | 24138 | forge_queue_map, removed_forge_queue_list | mapped | id and fields: dump name | `src/forge.rs` `notify_queues` |
| `ForgeQueueManipulateReq` | C->S | 2494 | manipulate_type, forge_queue_id | mapped | id and fields: dump name | `src/forge.rs` `on_forge_queue_manipulate`, `manipulate` |
| `ForgeQueueManipulateRsp` | S->C | 3772 | manipulate_type, retcode, output_item_list, extra_output_item_list, return_item_list (ItemHint: item_id, count) | mapped | id: dump name; fields: dump name (manipulate_type, retcode); writer tags (output_item_list, return_item_list); AstaPS (extra_output_item_list) | `src/forge.rs` `on_forge_queue_manipulate` |
| `ForgeStartReq` | C->S | 5943 | forge_id, forge_count, avatar_id | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (forge_id, forge_count, avatar_id) | `src/forge.rs` `on_forge_start`, `start` |
| `ForgeStartRsp` | S->C | 1759 | retcode | mapped | id and fields: dump name | `src/forge.rs` `on_forge_start` |
| `GetCompoundDataReq` | C->S | 29739 | none | mapped | id: cmd id getter, AstaPS | `src/cook/compound.rs` `on_get_compound_data` |
| `GetCompoundDataRsp` | S->C | 23550 | unlock_compound_list, compound_que_data_list | mapped | id and fields: dump name | `src/cook/compound.rs` `on_get_compound_data` |
| `MarkNewNotify` | S->C | 21109 | id_list, mark_new_type | mapped | id and fields: dump name | `src/unlock.rs` `mark_new` (from `unlock_forge`, `unlock_combine`) |
| `PlayerCompoundMaterialBoostReq` | C->S | 3054 | is_boost_all, consume_material_id, target_compound_group_id, consume_material_count | mapped | id: cmd id getter, AstaPS; fields: writer tags, field shape (is_boost_all, consume_material_count); writer tags (consume_material_id, target_compound_group_id) | `src/cook/compound.rs` `on_compound_boost`, `boost` |
| `PlayerCompoundMaterialBoostRsp` | S->C | 23127 | take_status, take_item_list, compound_que_data_list, retcode | mapped | id and fields: dump name | `src/cook/compound.rs` `on_compound_boost` |
| `PlayerCompoundMaterialReq` | C->S | 22579 | compound_id, count | mapped | id and fields: dump name | `src/cook/compound.rs` `on_compound_material`, `enqueue` |
| `PlayerCompoundMaterialRsp` | S->C | 1895 | compound_que_data, retcode | mapped | id and fields: dump name | `src/cook/compound.rs` `on_compound_material` |
| `PlayerCookArgsReq` | C->S | 3024 | assist_avatar, recipe_id | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (assist_avatar, recipe_id) | `src/cook/mod.rs` `on_player_cook_args`, `qte_range_ratio` |
| `PlayerCookArgsRsp` | S->C | 6026 | qte_range_ratio, retcode | mapped | id and fields: dump name | `src/cook/mod.rs` `on_player_cook_args` |
| `PlayerCookReq` | C->S | 7106 | assist_avatar, recipe_id, qte_quality, cook_count | mapped | id: dump name; fields: AstaPS (assist_avatar, recipe_id); dump name (qte_quality, cook_count) | `src/cook/mod.rs` `on_player_cook`, `cook` |
| `PlayerCookRsp` | S->C | 8867 | recipe_data (CookRecipeData: recipe_id, proficiency), item_list, extra_item_list, cook_count, qte_quality, retcode | mapped | id and fields: dump name | `src/cook/mod.rs` `on_player_cook` |
| `TakeAllForgeOutputReq` | C->S | 20915 | none | mapped | id: cmd id getter | `src/forge.rs` `on_take_all_forge_output`, `take_all` |
| `TakeAllForgeOutputRsp` | S->C | 5436 | retcode_list, output_item_list, extra_output_item_list, return_item_list | mapped | id: dump name, AstaPS; fields: writer tags (retcode_list, output_item_list, return_item_list); writer tags, dump name (extra_output_item_list) | `src/forge.rs` `on_take_all_forge_output` |
| `TakeCompoundOutputReq` | C->S | 1715 | compound_group_id, compound_id, is_claim_all | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (compound_group_id, compound_id); writer tags, dump name, AstaPS, field shape (is_claim_all) | `src/cook/compound.rs` `on_take_compound_output`, `take`, `take_all` |
| `TakeCompoundOutputRsp` | S->C | 8528 | item_list, retcode_list, retcode | mapped | id: dump name; fields: dump name (item_list, retcode); dump name, AstaPS, field shape (retcode_list) | `src/cook/compound.rs` `on_take_compound_output` |
| `CompoundUnlockNotify` | S->C | 5725 | compound_id | mapped | id and fields: dump name | src/cook/compound.rs `unlock_compound` |

Named here, catalogued elsewhere:

- `ItemAddHintNotify` (5662): read in tests (`src/combine.rs`); player-core sends it.

## open-shen-feature-achievement

Folder `crates/open-shen-feature-achievement`. Achievements and the codex.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AchievementAllDataNotify` | S->C | 4164 | achievement_list (Achievement: id, status, cur_progress, total_progress, finish_timestamp), reward_taken_goal_id_list | mapped | id and fields: dump name | `src/achievement/watch.rs` `notify_all` (login burst) |
| `AchievementUpdateNotify` | S->C | 4301 | achievement_list | mapped | id and fields: dump name | `src/achievement/watch.rs` `send_update` (also after a claim in `src/achievement/claim.rs`) |
| `CodexDataFullNotify` | S->C | 26852 | type_data_list (CodexTypeData: type, have_viewed_list, codex_id_list, weapon_max_promote_level_map), last_read_pushtips_codex_id, last_read_pushtips_type_id, recent_viewed_pushtips_list | mapped | id: dump name; fields: dump name (type_data_list, recent_viewed_pushtips_list); AstaPS (last_read_pushtips_codex_id, last_read_pushtips_type_id) | `src/codex/handlers.rs` `notify_all` (login burst) |
| `CodexDataUpdateNotify` | S->C | 27062 | type, id, weapon_max_promote_level | mapped | id and fields: dump name | `src/codex/record.rs` `unlock`, `raise_promote` |
| `QueryCodexMonsterBeKilledNumReq` | C->S | 2690 | codex_id_list | mapped | id and fields: dump name | `src/codex/handlers.rs` `on_query_kills` |
| `QueryCodexMonsterBeKilledNumRsp` | S->C | 23251 | codex_id_list, retcode, be_killed_num_list, be_captured_num_list | mapped | id, codex_id_list and retcode: dump name; be_killed_num_list (3) and be_captured_num_list (10): writer tags (the codex handler's kill map feeds kill and capture entries, the second map fish entries) | `src/codex/handlers.rs` `on_query_kills` |
| `SetCodexPushtipsReadReq` | C->S | 594 | type_id, codex_id | mapped | id: cmd id getter, AstaPS; fields: writer tags, AstaPS (type_id); writer tags, AstaPS, logged packets (codex_id) | `src/codex/handlers.rs` `on_set_read` |
| `SetCodexPushtipsReadRsp` | S->C | 3881 | retcode, type_id, codex_id | mapped | id: dump name; fields: dump name (retcode); AstaPS (type_id, codex_id) | `src/codex/handlers.rs` `on_set_read` |
| `TakeAchievementGoalRewardReq` | C->S | 29257 | id_list | mapped | id and fields: dump name | `src/achievement/claim.rs` `on_take_goal_reward` |
| `TakeAchievementGoalRewardRsp` | S->C | 9846 | id_list, item_list, retcode | mapped | id and fields: dump name | `src/achievement/claim.rs` `on_take_goal_reward` |
| `TakeAchievementRewardReq` | C->S | 4716 | id_list | mapped | id and fields: dump name | `src/achievement/claim.rs` `on_take_reward` |
| `TakeAchievementRewardRsp` | S->C | 21155 | id_list, item_list, retcode | mapped | id and fields: dump name | `src/achievement/claim.rs` `on_take_reward` |
| `ViewCodexReq` | C->S | 27775 | type_data_list (CodexTypeData: type, codex_id_list) | mapped | id and fields: dump name | `src/codex/handlers.rs` `on_view`, `mark_viewed` |
| `ViewCodexRsp` | S->C | 5820 | type_data_list (CodexTypeData: type, codex_id_list, have_viewed_list), push_tips_read_list*, push_tips_reward_list* | partial | id and fields: dump name; not mapped: push_tips_read_list, push_tips_reward_list | `src/codex/handlers.rs` `on_view`, `read_and_reward` |

## open-shen-feature-gacha

Folder `crates/open-shen-feature-gacha`. Wishes, history and paths.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `DoGachaReq` | C->S | 8150 | gacha_times, gacha_type, gacha_random, gacha_schedule_id | mapped | id: dump name; fields: AstaPS (gacha_times, gacha_type, gacha_random, gacha_schedule_id) | `src/wish/mod.rs` `on_do_gacha`, `do_gacha` |
| `DoGachaRsp` | S->C | 6373 | gacha_item_list (`GachaItem`, `GachaTransferItem`), gacha_times, gacha_type, gacha_schedule_id, cur_schedule_daily_gacha_times, daily_gacha_times, new_gacha_random, cost_item_id, cost_item_num, ten_cost_item_id, ten_cost_item_num, gacha_times_limit, left_gacha_times, wish_item_id, wish_progress, wish_max_progress, retcode, make_win_50_50 | mapped | id: dump name; fields: dump name (gacha_item_list, retcode, make_win_50_50); AstaPS (gacha_times, gacha_type, gacha_schedule_id, cur_schedule_daily_gacha_times, daily_gacha_times, new_gacha_random, cost_item_id, cost_item_num, ten_cost_item_id, ten_cost_item_num, gacha_times_limit, left_gacha_times, wish_item_id, wish_progress, wish_max_progress) | `src/wish/mod.rs` `on_do_gacha`, `do_gacha`, `fill_record_fields`, `apply_grant` |
| `GachaOpenWishNotify` | C->S | 6518 | gacha_type, gacha_schedule_id | mapped | id: cmd id getter, AstaPS; fields: writer tags (gacha_type, gacha_schedule_id) | `src/handlers.rs` `on_gacha_open_wish` |
| `GachaSimpleInfoNotify` | S->C | 1463 | is_new | mapped | id and fields: dump name | `src/handlers.rs` `notify_simple_info` (login burst) |
| `GachaWishReq` | C->S | 24302 | gacha_type, gacha_schedule_id, item_id | mapped | id: cmd id getter, AstaPS; fields: writer tags (gacha_type, gacha_schedule_id, item_id) | `src/handlers.rs` `on_gacha_wish`, `set_wish` |
| `GachaWishRsp` | S->C | 25996 | wish_item_id, wish_max_progress, wish_progress, gacha_type, gacha_schedule_id, retcode | mapped | id: dump name; fields: AstaPS (wish_item_id, wish_max_progress, wish_progress, gacha_type, gacha_schedule_id); dump name (retcode) | `src/handlers.rs` `on_gacha_wish`, `set_wish` |
| `GetAuthkeyReq` | C->S | 24322 | auth_appid, sign_type, authkey_ver | mapped | id and fields: dump name | `src/wish/history.rs` `on_get_authkey` |
| `GetAuthkeyRsp` | S->C | 21983 | authkey, game_biz, auth_appid, retcode, sign_type, authkey_ver | mapped | id and fields: dump name | `src/wish/history.rs` `on_authkey_issued` |
| `GetGachaInfoReq` | C->S | 1481 | none | mapped | id: cmd id getter, AstaPS | `src/handlers.rs` `on_get_gacha_info` |
| `GetGachaInfoRsp` | S->C | 1508 | gacha_info_list (GachaInfo: gacha_record_url_oversea, gacha_prob_url_oversea, gacha_up_info_list, display_up4_item_list, gacha_prob_url, display_up5_item_list, gacha_prefab_path, gacha_preview_prefab_path, gacha_record_url, title_textmap, is_new_wish, begin_time, wish_item_id, end_time, cost_item_id, schedule_id, wish_max_progress, gacha_type, wish_progress, ten_cost_item_id, gacha_times_limit, cur_schedule_daily_gacha_times, left_gacha_times, cost_item_num, ten_cost_item_num, gacha_sort_id; GachaUpInfo: item_id_list, item_parent_type), retcode, daily_gacha_times, gacha_random, is_under_general_restrict | mapped | id: dump name; fields: dump name (gacha_info_list, retcode, is_under_general_restrict by `DoGachaRsp`'s name); AstaPS (daily_gacha_times, gacha_random) | `src/handlers.rs` `on_get_gacha_info`, `gacha_info` |

Named here, catalogued elsewhere:

- `AvatarAddNotify` (3231): player-core builds it through `avatar::obtain` (`src/wish/mod.rs`); asserted in tests.
- `StoreItemChangeNotify` (7608): player-core sends it while granting a pull.
- `AddNoGachaAvatarCardNotify` (8119): player-core sends it while granting a pull.

## open-shen-feature-gcg

Folder `crates/open-shen-feature-gcg`. The card game: decks, levels, challenges and the duel hand-off to multi. "(likely)" means the recovery record itself says likely.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `GCGAskDuelReq` | C->S | 21866 | none | mapped | id: field shape (likely) | `src/duel.rs` `on_ask` |
| `GCGAskDuelRsp` | S->C | 27205 | retcode | mapped | id: cmd id getter; fields: dump name (retcode, by the name translation) | `src/duel.rs` `on_ask` (success answer comes from multi) |
| `GCGBackToDuelReq` | C->S | 1562 | is_back | mapped | id: field shape (likely); fields: field shape (is_back) | `src/duel.rs` `on_back` |
| `GCGBackToDuelRsp` | S->C | 25883 | retcode | mapped | id: cmd id getter (likely); fields: field shape (retcode, the class's only field) | `src/duel.rs` `on_back` |
| `GCGBasicDataNotify` | S->C | 26708 | level_reward_taken_list, exp, level | mapped | id and fields: dump name | `src/progress.rs` `basic_notify`, `src/login.rs` `notify_all` |
| `GCGBossChallengeUpdateNotify` | S->C | 29369 | boss_challenge | mapped | id and fields: dump name | `src/challenge/unlock.rs` `notify_bosses` |
| `GCGDSCardNumChangeNotify` | S->C | 7436 | num, card_id | mapped | id: dump name; fields: dump name (card_id, num, by `GCGDSCardData`'s obfuscated names) | `src/deck/items.rs` `on_player_event` |
| `GCGDSCardProficiencyNotify` | S->C | 7416 | card_id, proficiency | mapped | id: dump name; fields: dump name (card_id, proficiency, by the obfuscated names other classes give them) | `src/duel.rs` `gain_proficiency` |
| `GCGDSChangeCardBackReq` | C->S | 25566 | card_back_id, deck_id | mapped | id: field shape (likely); fields: dump name (likely) (card_back_id, deck_id) | `src/deck/mod.rs` `on_change_card_back` |
| `GCGDSChangeCardBackRsp` | S->C | 22760 | retcode, card_back_id, deck_id | mapped | id: cmd id getter; fields: dump name (by the name translation and `GCGDSDeckData`'s card back); its Req is mapped (25566) | `src/deck/mod.rs` `on_change_card_back` |
| `GCGDSChangeCardFaceReq` | C->S | 27268 | card_id, face_type | mapped | id: field shape (likely); fields: dump name (likely) (card_id, face_type) | `src/deck/mod.rs` `on_change_card_face` |
| `GCGDSChangeCardFaceRsp` | S->C | 625 | card_id, face_type, retcode | mapped | id: dump name; fields: dump name (likely) (card_id); field shape (likely) (face_type); dump name (retcode) | `src/deck/mod.rs` `on_change_card_face` |
| `GCGDSChangeCurDeckReq` | C->S | 3159 | deck_id | mapped | id: field shape (likely); fields: dump name, field shape (likely) (deck_id) | `src/deck/mod.rs` `on_change_current` |
| `GCGDSChangeCurDeckRsp` | S->C | 9624 | retcode, deck_id | mapped | id: field shape (likely); fields: dump name (likely) (retcode, deck_id) | `src/deck/mod.rs` `on_change_current` |
| `GCGDSChangeDeckNameReq` | C->S | 2004 | name, is_only_check, deck_id | mapped | id and fields: dump name (the name translation); its Rsp is mapped (24095) | `src/deck/mod.rs` `on_change_deck_name` |
| `GCGDSChangeDeckNameRsp` | S->C | 24095 | name, deck_id, retcode, is_only_check | mapped | id: dump name; fields: dump name (name, deck_id, retcode); dump name, field shape (likely) (is_only_check) | `src/deck/mod.rs` `on_change_deck_name` |
| `GCGDSChangeFieldReq` | C->S | 258 | deck_id, field_id | mapped | id: field shape (likely); fields: dump name (likely) (deck_id, field_id) | `src/deck/mod.rs` `on_change_field` |
| `GCGDSChangeFieldRsp` | S->C | 4848 | retcode, deck_id, field_id | mapped | id: cmd id getter; fields: dump name (by the name translation and `GCGDSDeckData`'s field); its Req is mapped (258) | `src/deck/mod.rs` `on_change_field` |
| `GCGDSDataNotify` | S->C | 24479 | deck_list, unlock_field_id_list, unlock_deck_id_list, card_list (GCGDSCardData: card_id, proficiency, num, face_type, unlock_face_type_list, proficiency_reward_taken_idx_list), unlock_card_back_id_list, cur_deck_id | mapped | id: dump name; fields: dump name (deck_list, card_list, cur_deck_id; every `GCGDSCardData` field); writer tags (unlock_field_id_list, unlock_deck_id_list, unlock_card_back_id_list) | `src/login.rs` `ds_data_notify`, `src/lib.rs` `send_deck_data` |
| `GCGDSDeckSaveReq` | C->S | 24208 | card_list, name, character_card_list, deck_id | mapped | id and fields: dump name | `src/deck/mod.rs` `on_deck_save` |
| `GCGDSDeckSaveRsp` | S->C | 8471 | retcode, deck_id, create_time, is_valid | mapped | id and fields: dump name | `src/deck/mod.rs` `on_deck_save` |
| `GCGDSDeckUpdateNotify` | S->C | 28711 | deck_id, is_valid | mapped | id and fields: dump name | `src/deck/mod.rs` `on_deck_save` |
| `GCGDSDeleteDeckReq` | C->S | 27455 | deck_id | mapped | id: field shape (likely); fields: dump name, field shape (likely) (deck_id) | `src/deck/mod.rs` `on_delete_deck` |
| `GCGDSDeleteDeckRsp` | S->C | 25230 | retcode, deck_id | mapped | id: field shape (likely); fields: dump name (likely) (retcode, deck_id) | `src/deck/mod.rs` `on_delete_deck` |
| `GCGGameBriefDataNotify` | S->C | 8691 | gcg_brief_data (GCGGameBriefData: game_uid*, verify_code*, business_type, game_id), is_new_game | partial | id: field shape (likely); fields: field shape (gcg_brief_data, is_new_game); not mapped: `GCGGameBriefData.game_uid`, `verify_code` | `src/duel.rs` `on_created`, `src/login.rs` `brief_notify` |
| `GCGGrowthLevelNotify` | S->C | 6893 | level, exp | mapped | id and fields: dump name | `src/progress.rs` `growth_notify` |
| `GCGGrowthLevelRewardNotify` | S->C | 4434 | level_reward_taken_list | mapped | id and fields: dump name | `src/progress.rs` `take_level_reward` |
| `GCGGrowthLevelTakeRewardReq` | C->S | 5850 | level | mapped | id: field shape (likely); fields: field shape (likely) (level) | `src/progress.rs` `on_take_level_reward` |
| `GCGGrowthLevelTakeRewardRsp` | S->C | 25925 | retcode, level | mapped | id: cmd id getter; fields: writer tags (retcode, level) | `src/progress.rs` `on_take_level_reward` |
| `GCGInitFinishReq` | C->S | 28305 | none | mapped | id: field shape (likely) | `src/duel.rs` `on_init_finish` |
| `GCGInitFinishRsp` | S->C | 6879 | retcode | mapped | id: field shape (likely); fields: field shape (retcode, the class's only field) | `src/duel.rs` `on_init_finish` |
| `GCGInviteBattleNotify` | S->C | 9200 | confirm_end_time | mapped | id and fields: dump name | `src/pvp/invite.rs` `invite` |
| `GCGInviteGuestBattleReq` | C->S | 8032 | uid | mapped | id: cmd id getter, AstaPS (likely); fields: field shape (uid) (009, 11-24-2026) | `src/pvp/invite.rs` `on_invite_guest` |
| `GCGInviteGuestBattleRsp` | S->C | 27960 | uid, confirm_end_time, retcode, punish_end_time | mapped | id and fields: dump name | `src/pvp/invite.rs` `on_invite_guest` |
| `GCGLevelChallengeDeleteNotify` | S->C | 4888 | level_id_list | mapped | id: cmd id getter, field shape (the GCG dispatch's handler empties each listed level's finished challenges); fields: reader tags (level_id_list 6) (009, 11-25-2026) | `src/tavern/week.rs` `delete_notify`, `drop_finished_levels` |
| `GCGLevelChallengeNotify` | S->C | 20732 | unlock_boss_challenge_list, level_list, unlock_world_challenge_list | mapped | id and fields: dump name | `src/login.rs` `level_challenge_notify` |
| `GCGOperationReq` | C->S | 21496 | op_seq | mapped | id: dump name; fields: writer tags, dump name (op_seq) | `src/duel.rs` `on_operation`, `src/intent.rs` `ForwardDuelOperation` (`op` and `redirect_uid` ride along to multi, unread here) |
| `GCGPVEStartGameReq` | C->S | 330 | level_id, game_id, affix_list | mapped | id: cmd id getter (the activity module's sender); fields: writer tags (level_id, game_id, affix_list) | `src/duel.rs` `start_pve`, `src/activity/pve.rs` `plan_start` |
| `GCGPVEStartGameRsp` | S->C | none | retcode* | missing | no 7.2 id: no v72 dump entry or override names it, base gives it no command and the older clients' tables none either; client recovery, a runtime read of the reply the official server sends after 330 (074 "Activity duels from the 7.2 client", GCG-103). Never sent, so a refused start is only logged | `src/duel.rs` `start_pve` (not sent) |
| `GCGSettleNotify` | S->C | 2722 | forbid_finish_challenge_list, finished_challenge_id_list, reward_item_list, win_controller_id, reason, game_id, business_type, is_win | mapped | id: cmd id getter, AstaPS; fields: writer tags, dump name (forbid_finish_challenge_list, finished_challenge_id_list, game_id); writer tags, field shape (reward_item_list, is_win); writer tags (win_controller_id, reason, business_type) | `src/duel.rs` `end_duel` |
| `GCGSettleOptionReq` | C->S | 27669 | option | mapped | id: field shape (its sender takes the settle option enum and is called from the settle page); fields: field shape (option) | `src/duel.rs` `on_settle_option` |
| `GCGSettleOptionRsp` | S->C | 25780 | retcode, option | mapped | id: cmd id getter; fields: field shape (retcode, option) | `src/duel.rs` `on_settle_option` |
| `GCGStartChallengeByCheckRewardReq` | C->S | 834 | level_type, level_id, config_id | mapped | id: cmd id getter; fields: writer tags, field shape (level_type); writer tags (level_id, config_id) | `src/duel.rs` `on_start_by_check_reward` |
| `GCGStartChallengeByCheckRewardRsp` | S->C | 730 | exceeded_item_list, exceeded_item_type_list, config_id, retcode, level_type, level_id | mapped | id: dump name; fields: writer tags (exceeded_item_list, exceeded_item_type_list); dump name (config_id, retcode, level_type, level_id) | `src/duel.rs` `on_start_by_check_reward`, `answer_start` |
| `GCGStartChallengeReq` | C->S | 28796 | level_type, level_id, config_id | mapped | id: field shape; fields: writer tags, field shape (level_type); writer tags (level_id, config_id) | `src/duel.rs` `on_start`, `start_duel`; `src/activity/pve.rs` `plan_stage` (level types 12 and 13, the Endless Swarm and puzzle stages, as no 7.2 request is recovered for them) |
| `GCGStartChallengeRsp` | S->C | 20162 | level_type, level_id, retcode, config_id | mapped | id and fields: dump name | `src/duel.rs` `answer_start` |
| `GCGTCTavernChallengeDataNotify` | S->C | 22616 | tavern_challenge_list | mapped | id and fields: dump name | `src/login.rs` `tavern_notify` |
| `GCGWeekChallengeInfoNotify` | S->C | 9792 | challenge_info_list, next_refresh_time, is_notify_npc_change | mapped | id and fields: dump name | `src/tavern/week.rs` `info_notify`, `send_info` |
| `GCGWorldChallengeUnlockNotify` | S->C | 5231 | unlock_id_list | mapped | id: cmd id getter, field shape (the GCG dispatch's handler merges it into the world challenge list); fields: writer tags (unlock_id_list) (009, 11-25-2026) | `src/challenge/unlock.rs` `notify_worlds` |
| `GCGApplyInviteBattleNotify` | S->C | 6791 | is_agree, retcode | mapped | id and fields: dump name | src/pvp/invite.rs `apply` |
| `GCGApplyInviteBattleReq` | C->S | 26351 | is_agree | mapped | id: cmd id getter; fields: dump name | src/pvp/invite.rs `on_apply_invite` |
| `GCGApplyInviteBattleRsp` | S->C | 2160 | retcode, punish_end_time | mapped | id and fields: dump name | src/pvp/invite.rs `on_apply_invite` |
| `GCGDSCardBackUnlockNotify` | S->C | 8953 | card_back_id | mapped | id: cmd id getter; fields: writer tags | src/deck/items.rs `send_gained` |
| `GCGDSCardFaceUnlockNotify` | S->C | 25533 | card_id, face_type | mapped | id: field shape (likely); fields: field shape (likely) | src/deck/items.rs `send_gained` |
| `GCGDSDeckCodeReq` | C->S | 27768 | deck_code | mapped | id: cmd id getter, logged packets; fields: field shape | src/deck/mod.rs `on_deck_code` |
| `GCGDSDeckCodeRsp` | S->C | 5218 | retcode, deck_code | mapped | id: cmd id getter; fields: dump name | src/deck/mod.rs `on_deck_code` |
| `GCGDSFieldUnlockNotify` | S->C | 8809 | field_id | mapped | id: cmd id getter; fields: writer tags | src/deck/items.rs `send_gained` |
| `GCGDuelPrepareReq` | C->S | 21398 | none | mapped | id: cmd id getter, logged packets | src/duel.rs `on_prepare` |
| `GCGDuelPrepareRsp` | S->C | 838 | retcode | mapped | id: cmd id getter; fields: dump name | src/duel.rs `on_prepare` |
| `GCGLevelChallengeFinishNotify` | S->C | 7313 | finished_challenge_id_list, level_id | mapped | id and fields: dump name | src/duel.rs `challenge_finish_notify` |
| `GCGTCInviteReq` | C->S | 8457 | level_id, character_id | mapped | id and fields: dump name | src/tavern/mod.rs `on_invite` |
| `GCGTCInviteRsp` | S->C | 5308 | character_id, retcode | mapped | id and fields: dump name | src/tavern/mod.rs `on_invite` |
| `GCGTCTavernChallengeUpdateNotify` | S->C | 25489 | tavern_challenge | mapped | id and fields: dump name | src/tavern/mod.rs `notify_changed`, `update_notify` |
| `GCGTCTavernInfoNotify` | S->C | 25517 | avatar_id, element_type, character_id, level_id, point_id, is_owner_in_duel, is_last_duel_win | mapped | id: dump name; fields: dump name (avatar_id, element_type, character_id, level_id, point_id); field shape (is_owner_in_duel, is_last_duel_win) | src/tavern/mod.rs `info_of`; `src/intent.rs` `BroadcastTavernInfo` hands it to the game |
| `GCGTavernNpcInfoNotify` | S->C | 28275 | const_npc_list, week_npc_list, character_npc | mapped | id: dump name; fields: writer tags (const_npc_list, week_npc_list); dump name (character_npc) | src/tavern/scene.rs `npc_notify`, `notify_of`; `src/intent.rs` `BroadcastTavernNpcs` hands it to the game |
| `GCGOperationRsp` | S->C | 27313 | retcode, op_seq | mapped | id and fields: field shape (likely): its handler hands the op seq and whether the retcode is 0 to the client's op tracker | src/duel.rs `on_push` (answers multi's `op_seq` so the client clears its pending op) |

Named here, catalogued elsewhere:

- `GCGHeartBeatNotify` (5990): built only in tests; multi sends it.

## open-shen-feature-mail

Folder `crates/open-shen-feature-mail`. Mail on top of multi's mail service.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `ChangeMailStarNotify` | C->S | 4479 | mail_id_list, is_star | mapped | id and fields: dump name | `src/handlers.rs` `on_change_mail_star` |
| `ClientNewMailNotify` | S->C | 1412 | not_got_attachment_num*, not_read_num*, AABECKMMEAC | partial | id: dump name; fields: writer tags, field shape (AABECKMMEAC); not mapped: not_got_attachment_num, not_read_num; the 7.2 client draws the red dot from `AABECKMMEAC` alone | `src/reply.rs` `badge` |
| `DelMailReq` | C->S | 24171 | mail_id_list | mapped | id: cmd id getter; fields: writer tags, field shape (mail_id_list) | `src/handlers.rs` `on_del_mail` |
| `DelMailRsp` | S->C | 21184 | mail_id_list, retcode | mapped | id and fields: dump name | `src/reply.rs` `on_mails_updated` |
| `GetAllMailNotify` | C->S | 8992 | is_collected | mapped | id: dump name, AstaPS, logged packets; fields: logged packets (is_collected) | `src/handlers.rs` `on_get_all_mail_notify` |
| `GetAllMailReq` | C->S | 3607 | is_collected | mapped | id: cmd id getter; fields: dump name; the 7.2 client has no caller for it and opens the mailbox with `GetAllMailNotify` (plan 065); its Rsp is mapped (204) | `src/handlers.rs` `on_get_all_mail` |
| `GetAllMailResultNotify` | S->C | 1293 | mail_list, transaction, total_page_count, is_collected, retcode, page_index | mapped | id and fields: dump name | `src/reply.rs` `answer` |
| `GetAllMailRsp` | S->C | 204 | mail_list, is_collected, retcode | mapped | id and fields: dump name | `src/reply.rs` `answer` |
| `GetMailItemReq` | C->S | 29775 | mail_id_list | mapped | id: cmd id getter; fields: writer tags, field shape (mail_id_list) | `src/handlers.rs` `on_get_mail_item` |
| `GetMailItemRsp` | S->C | 25280 | mail_id_list, item_list, retcode | mapped | id and fields: dump name | `src/reply.rs` `on_mails_claimed`, `refuse` |
| `MailChangeNotify` | S->C | 1675 | mail_list, del_mail_id_list | mapped | id and fields: dump name | `src/reply.rs` `on_mails_updated`, `on_mails_claimed`, `on_new_mail` |
| `ReadMailNotify` | C->S | 6678 | mail_id_list | mapped | id: cmd id getter; fields: writer tags, field shape (mail_id_list) | `src/handlers.rs` `on_read_mail` |

## open-shen-feature-match

Folder `crates/open-shen-feature-match`. Matching, drafts and force quit bans.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `DraftGuestReplyInviteNotify` | S->C | 25009 | guest_uid, is_agree, draft_id | mapped | id and fields: dump name | `src/draft/mod.rs` `guest_reply` |
| `DraftGuestReplyInviteReq` | C->S | 2104 | draft_id, is_agree | mapped | id: cmd id getter, sender match (the invite popup's draft case, the owner invite handler's refusal); fields: writer tags | `src/draft/mod.rs` `on_guest_reply_invite` |
| `DraftGuestReplyInviteRsp` | S->C | 22684 | is_agree, retcode, draft_id | mapped | id and fields: dump name | `src/draft/mod.rs` `on_guest_reply_invite` |
| `DraftGuestReplyTwiceConfirmNotify` | S->C | 27137 | guest_uid, draft_id, is_agree | mapped | id and fields: dump name | `src/draft/mod.rs` `guest_reply` |
| `DraftGuestReplyTwiceConfirmReq` | C->S | 23440 | draft_id, is_agree | mapped | id: cmd id getter, sender match (the invite popup's twice confirm case); fields: writer tags | `src/draft/mod.rs` `on_guest_reply_twice_confirm` |
| `DraftGuestReplyTwiceConfirmRsp` | S->C | 21833 | retcode, is_agree, draft_id | mapped | id and fields: dump name | `src/draft/mod.rs` `on_guest_reply_twice_confirm` |
| `DraftInviteResultNotify` | S->C | 20843 | is_all_agree, draft_id | mapped | id and fields: dump name (draft_id); writer tags (is_all_agree) | `src/draft/mod.rs` `on_outcome` |
| `DraftOwnerInviteNotify` | S->C | 26352 | invite_deadline_time, draft_id | mapped | id and fields: dump name | `src/draft/mod.rs` `start` |
| `DraftOwnerStartInviteReq` | C->S | 27831 | draft_id | mapped | id and fields: dump name | `src/draft/mod.rs` `on_owner_start` |
| `DraftOwnerStartInviteRsp` | S->C | 6369 | draft_id, retcode, wrong_uid | mapped | id and fields: dump name | `src/draft/mod.rs` `on_owner_start` |
| `DraftOwnerTwiceConfirmNotify` | S->C | 9495 | twice_confirm_deadline_time, draft_id | mapped | id and fields: dump name | `src/draft/mod.rs` `twice_confirm` |
| `DraftTwiceConfirmResultNotify` | S->C | 9206 | draft_id, is_all_agree | mapped | id and fields: dump name (draft_id); writer tags (is_all_agree) | `src/draft/mod.rs` `on_outcome` |
| `PlayerCancelMatchReq` | C->S | 2937 | match_type | mapped | id and fields: dump name | `src/request.rs` `on_cancel` |
| `PlayerCancelMatchRsp` | S->C | 28081 | retcode, match_type | mapped | id and fields: dump name | `src/request.rs` `on_cancel` |
| `PlayerConfirmMatchReq` | C->S | 8928 | match_type, is_agreed | mapped | id: cmd id getter, sender match against an older client; fields: writer tags (match_type); writer tags, dump name (is_agreed) | `src/request.rs` `on_confirm` |
| `PlayerConfirmMatchRsp` | S->C | 26126 | retcode, match_type, match_id, is_agreed | mapped | id and fields: dump name | `src/request.rs` `on_confirm` |
| `PlayerGCGMatchConfirmNotify` | S->C | 37 | is_agree, uid, match_id | mapped | id and fields: dump name | `src/match_state/events.rs` `relay_agrees` |
| `PlayerGCGMatchDismissNotify` | S->C | 23926 | uid_list, match_id, reason | mapped | id and fields: dump name | `src/match_state/events.rs` `dismiss` |
| `PlayerGeneralMatchConfirmNotify` | S->C | 26973 | is_agree, uid, match_id | mapped | id and fields: dump name | `src/match_state/events.rs` `relay_agrees` |
| `PlayerGeneralMatchDismissNotify` | S->C | 26019 | uid_list, match_id, reason | mapped | id and fields: dump name | `src/match_state/events.rs` `dismiss` |
| `PlayerGetForceQuitBanInfoReq` | C->S | none | none | missing | no 7.2 type paired with this name; no candidate sender fits (375, 26756 and 7857 ruled out by their senders, 009 11-27; the 26490 handler sends `BackMyWorldReq` when no ban applies, so the request opens the leave flow, 009 11-27 second pass), so no id is pinned (plan 071, plan 009 progress); the handler is registered but unreachable; its Rsp is mapped (26490); 079 "Match punish daily recover" | `src/punish.rs` `on_ban_info` |
| `PlayerGetForceQuitBanInfoRsp` | S->C | 26490 | none | mapped | id: dump name | `src/punish.rs` `on_ban_info` |
| `PlayerMatchAgreedResultNotify` | S->C | 23917 | target_uid, match_type, reason | mapped | id and fields: dump name | `src/match_state/events.rs` `formed`, `src/match_state/join.rs` `agreed_result` |
| `PlayerMatchInfoNotify` | S->C | 29576 | match_param_list, match_id, dungeon_id, host_uid, match_type, mp_play_id, match_begin_time*, estimate_match_cost_time* | partial | id and fields: dump name; not mapped: match_begin_time, estimate_match_cost_time | `src/match_state/mod.rs` `info_notify`, `MatchTarget::info` |
| `PlayerMatchStopNotify` | S->C | 5621 | reason, host_uid | mapped | id and fields: dump name | `src/match_state/mod.rs` `stop` |
| `PlayerMatchSuccNotify` | S->C | 20579 | match_type, dungeon_id, mp_play_id, confirm_end_time, host_uid, general_match_info, gcg_match_info | mapped | id and fields: dump name | `src/match_state/events.rs` `succ_notify`, `offer` |
| `PlayerStartMatchReq` | C->S | 20106 | match_type, dungeon_id, match_id, match_param_list, mp_play_id, mechanicus_difficult_level* | partial | id: cmd id getter, sender match against an older client, AstaPS; fields: writer tags (match_type); writer tags, dump name (dungeon_id, match_id, match_param_list, mp_play_id); not mapped: mechanicus_difficult_level; the unmapped level is only echoed; 079 "Match punish daily recover" | `src/request.rs` `on_start`, `check_start` |
| `PlayerStartMatchRsp` | S->C | 21663 | retcode, punish_end_time, match_type, dungeon_id, mp_play_id, match_id, mechanicus_difficult_level* | partial | id and fields: dump name; not mapped: mechanicus_difficult_level; 079 "Match punish daily recover" | `src/request.rs` `on_start` |
| `ScenePlayInfoListNotify` | S->C | 27732 | play_info_list | mapped | id and fields: dump name | `src/play/mod.rs` `notify_scene_plays` |
| `MpPlayGuestReplyInviteReq` | C->S | 21206 | is_agree, mp_play_id | mapped | id and fields: dump name | src/play/mp.rs `on_guest_reply` |
| `MpPlayGuestReplyInviteRsp` | S->C | 5250 | retcode | mapped | id and fields: dump name | src/play/mp.rs `on_guest_reply` |
| `MpPlayGuestReplyNotify` | S->C | 7881 | is_agree, uid, mp_play_id | mapped | id and fields: dump name | src/play/mp.rs `guest_reply` |
| `MpPlayInviteResultNotify` | S->C | 1747 | all_agree, mp_play_id | mapped | id and fields: dump name | src/play/mp.rs `guest_reply` |
| `MpPlayOwnerCheckReq` | C->S | 29037 | mp_play_id, is_skip_match | mapped | id: field shape; fields: field shape | src/play/mp.rs `on_owner_check` |
| `MpPlayOwnerCheckRsp` | S->C | 7359 | is_skip_match, retcode, wrong_uid, mp_play_id | mapped | id and fields: dump name | src/play/mp.rs `on_owner_check` |
| `MpPlayOwnerStartInviteReq` | C->S | 8549 | mp_play_id, is_skip_match | mapped | id: field shape; fields: field shape | src/play/mp.rs `on_owner_start_invite` |
| `MpPlayOwnerStartInviteRsp` | S->C | 3688 | mp_play_id, retcode, is_skip_match | mapped | id and fields: dump name | src/play/mp.rs `on_owner_start_invite` |

## open-shen-feature-shop

Folder `crates/open-shen-feature-shop`. Shops, the battle pass and recharge.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `BatchBuyGoodsReq` | C->S | 1447 | shop_type, buy_goods_list | mapped | id and fields: client (009, 11-25; plan 064) | `src/shop/handlers.rs` `on_batch_buy_goods` |
| `BatchBuyGoodsRsp` | S->C | 1773 | goods_list, buy_goods_list, retcode, shop_type | mapped | id and fields: dump name | `src/shop/handlers.rs` `on_batch_buy_goods` |
| `BattlePassAllDataNotify` | S->C | 8477 | mission_list, cur_schedule, have_cur_schedule, battle_pass_plan, is_viewed | mapped | id: dump name; fields: dump name (mission_list, cur_schedule); AstaPS (have_cur_schedule, battle_pass_plan); field shape (is_viewed) | `src/battle_pass/handlers.rs` `notify_all` |
| `BattlePassBuySuccNotify` | S->C | 23496 | schedule_id, add_point, item_list, product_play_type | mapped | id and fields: dump name, except field shape (add_point, product_play_type) | `src/battle_pass/handlers.rs` `unlock_paid` |
| `BattlePassCurScheduleUpdateNotify` | S->C | 23165 | cur_schedule, have_cur_schedule, battle_pass_plan, is_viewed | mapped | id: dump name; fields: dump name (cur_schedule); AstaPS (have_cur_schedule, battle_pass_plan); field shape (is_viewed) | `src/battle_pass/handlers.rs` `send_cur_schedule` |
| `BattlePassMissionDelNotify` | S->C | 20285 | del_mission_id_list | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `send_mission_del` |
| `BattlePassMissionUpdateNotify` | S->C | 9580 | mission_list | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `send_missions` |
| `BattlePassSetRewardPlanReq` | C->S | 25062 | battle_pass_plan | mapped | id: dump name, AstaPS; fields: dump name (battle_pass_plan) | `src/battle_pass/handlers.rs` `on_set_reward_plan` |
| `BattlePassSetRewardPlanRsp` | S->C | 3808 | affected_tier_id_list, retcode, battle_pass_plan | mapped | id: AstaPS, field shape; fields: writer tags, field shape (affected_tier_id_list, retcode); writer tags, dump name, AstaPS, field shape (battle_pass_plan) | `src/battle_pass/handlers.rs` `on_set_reward_plan` |
| `BuyBattlePassLevelReq` | C->S | 4815 | buy_level | mapped | id: cmd id getter, logged packets; fields: writer tags, dump name (buy_level) | `src/battle_pass/handlers.rs` `on_buy_level`, `buy_levels` |
| `BuyBattlePassLevelRsp` | S->C | 24050 | retcode | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `on_buy_level` |
| `BuyGoodsReq` | C->S | 26504 | goods, shop_type, buy_count | mapped | id and fields: dump name | `src/shop/handlers.rs` `on_buy_goods` |
| `BuyGoodsRsp` | S->C | 3954 | goods_list, buy_count, retcode, shop_type | mapped | id and fields: dump name | `src/shop/handlers.rs` `on_buy_goods` |
| `CardProductRewardNotify` | S->C | 1938 | product_id, hcoin, remain_days | mapped | id: dump name; fields: dump name (product_id); AstaPS (hcoin, remain_days) | `src/recharge.rs` `card_daily_reward` |
| `GetActivityShopSheetInfoReq` | C->S | 26076 | shop_type | mapped | id and fields: client (009, 11-25; plan 064): cmd id getter, the activity shop page's sender | `src/shop/handlers.rs` `on_get_activity_shop_sheet_info` |
| `GetActivityShopSheetInfoRsp` | S->C | 29854 | shop_type, retcode, sheet_info_list | mapped | id and fields: dump name | `src/shop/handlers.rs` `on_get_activity_shop_sheet_info` |
| `GetBattlePassProductReq` | C->S | 21283 | battle_pass_product_play_type | mapped | id: cmd id getter, logged packets; fields: writer tags, field shape (the obfuscated name of the Rsp's play type) | `src/battle_pass/handlers.rs` `on_get_product` |
| `GetBattlePassProductRsp` | S->C | 20634 | battle_pass_product_play_type, cur_schedule_id, retcode, price_tier, product_id | mapped | id: dump name; fields: AstaPS (battle_pass_product_play_type, cur_schedule_id); dump name (retcode, price_tier, product_id) | `src/battle_pass/handlers.rs` `on_get_product` |
| `GetShopReq` | C->S | 8825 | shop_type | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, dump name (shop_type) | `src/shop/handlers.rs` `on_get_shop` |
| `GetShopRsp` | S->C | 6040 | shop, retcode | mapped | id and fields: dump name | `src/shop/handlers.rs` `on_get_shop` |
| `GetShopmallDataReq` | C->S | 27698 | none | mapped | id: cmd id getter, sender match against an older client | `src/shop/handlers.rs` `on_get_shopmall_data` |
| `GetShopmallDataRsp` | S->C | 23106 | shop_type_list | mapped | id and fields: dump name | `src/shop/handlers.rs` `on_get_shopmall_data` |
| `OrderFinishNotify` | S->C | 28788 | product_id, card_product_remain_days, add_mcoin | mapped | id and fields: dump name; add_mcoin: field shape (009, 11-27, batch 12) | `src/recharge.rs` `finish_order` |
| `PlayerRechargeDataNotify` | S->C | 2678 | product_price_tier_list, card_product_remain_days | mapped | id and fields: dump name | `src/recharge.rs` `notify_all`, `recharge_data` |
| `RechargeReq` | C->S | 7780 | card_product, concert_product, mcoin_product, play_product | mapped | id: cmd id getter, AstaPS, logged packets; fields: writer tags (card_product, concert_product, mcoin_product); writer tags, sender match against an older client (play_product) | `src/recharge.rs` `on_recharge` (the stub answers `FEATURE_CLOSED`) |
| `RechargeRsp` | S->C | 27370 | retcode, product_id | mapped | id and fields: dump name | `src/recharge.rs` `on_recharge` |
| `SetBattlePassViewedReq` | C->S | 21064 | schedule_id | mapped | id: AstaPS, logged packets; fields: writer tags, logged packets, field shape (schedule_id) | `src/battle_pass/handlers.rs` `on_set_viewed` |
| `SetBattlePassViewedRsp` | S->C | 27852 | schedule_id, retcode | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `on_set_viewed` |
| `TakeBattlePassMissionPointReq` | C->S | 4994 | mission_id_list | mapped | id: cmd id getter, AstaPS, logged packets; fields: writer tags, field shape (mission_id_list) | `src/battle_pass/handlers.rs` `on_take_mission_point` |
| `TakeBattlePassMissionPointRsp` | S->C | 21012 | mission_id_list, retcode | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `on_take_mission_point` |
| `TakeBattlePassRewardReq` | C->S | 20588 | take_option_list | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `on_take_reward` |
| `TakeBattlePassRewardRsp` | S->C | 6385 | item_list, take_option_list, retcode | mapped | id and fields: dump name | `src/battle_pass/handlers.rs` `on_take_reward` |
| `TakeResinCardDailyRewardReq` | C->S | 23759 | product_config_id | mapped | id and fields: dump name | `src/recharge.rs` `on_take_resin_card_daily_reward` |
| `TakeResinCardDailyRewardRsp` | S->C | 1395 | retcode, product_config_id | mapped | id and fields: dump name | `src/recharge.rs` `on_take_resin_card_daily_reward` |

## open-shen-feature-social

Folder `crates/open-shen-feature-social`. Friends, chat, profiles, blacklist and reports.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AddBlacklistReq` | C->S | 27219 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, dump name (target_uid) | `src/friends/mod.rs` `on_add_blacklist` |
| `AddBlacklistRsp` | S->C | 22850 | target_friend_brief, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `respond_block` |
| `AddFriendNotify` | S->C | 537 | target_friend_brief, target_uid | mapped | id and fields: dump name | `src/friends/mod.rs` `on_added_push` |
| `AskAddFriendNotify` | S->C | 21995 | target_friend_brief, target_uid | mapped | id and fields: dump name | `src/friends/mod.rs` `on_asked_push` |
| `AskAddFriendReq` | C->S | 29876 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, dump name (target_uid) | `src/friends/mod.rs` `on_ask_add_friend` |
| `AskAddFriendRsp` | S->C | 4237 | target_uid, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `on_asked` |
| `DealAddFriendReq` | C->S | 9350 | target_uid, deal_add_friend_result | mapped | id and fields: dump name | `src/friends/mod.rs` `on_deal_add_friend` |
| `DealAddFriendRsp` | S->C | 7832 | target_uid, deal_add_friend_result, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `respond_deal` |
| `DeleteFriendNotify` | S->C | 23556 | target_uid | mapped | id and fields: dump name | `src/friends/mod.rs` `on_removed_push` |
| `DeleteFriendReq` | C->S | 29990 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, dump name (target_uid) | `src/friends/mod.rs` `on_delete_friend` |
| `DeleteFriendRsp` | S->C | 22275 | target_uid, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `respond_delete` |
| `GetBeyondPlayerInfoReq` | C->S | 25656 | player_uid_list, reason | mapped | id: cmd id getter; fields: writer tags | `src/friends/mod.rs` `on_get_beyond_player_info` |
| `GetBeyondPlayerInfoRsp` | S->C | 22697 | reason, player_info_list | mapped | id: cmd id getter; fields: writer tags, dump name (reason), parser tag and reply handler (player_info_list) | `src/friends/mod.rs` `on_online_briefs` |
| `GetChatEmojiCollectionReq` | C->S | 27745 | none | mapped | id: cmd id getter, sender match against an older client | `src/chat/mod.rs` `on_get_emoji_collection` |
| `GetChatEmojiCollectionRsp` | S->C | 9375 | chat_emoji_collection_data | mapped | id and fields: dump name | `src/chat/mod.rs` `on_get_emoji_collection` |
| `GetFriendShowAvatarInfoReq` | C->S | 5651 | uid | mapped | id: cmd id getter, sender match against an older client; fields: dump name, field shape (uid) | `src/profile/showcase.rs` `on_get_show_avatar_info` |
| `GetFriendShowAvatarInfoRsp` | S->C | 2283 | uid, show_avatar_info_list, retcode | mapped | id and fields: dump name | `src/profile/showcase.rs` `on_show_avatars`, `own_show_avatar_info` |
| `GetPlayerBlacklistReq` | C->S | 20276 | none | mapped | id: cmd id getter, sender match against an older client | `src/friends/mod.rs` `on_get_blacklist` |
| `GetPlayerBlacklistRsp` | S->C | 23647 | blacklist, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `on_blacklist_briefs` |
| `GetPlayerFriendListReq` | C->S | 1684 | none | mapped | id: cmd id getter, sender match against an older client | `src/friends/mod.rs` `on_get_friend_list` |
| `GetPlayerFriendListRsp` | S->C | 29281 | friend_list, ask_friend_list | mapped | id: dump name; fields: writer tags (friend_list, ask_friend_list) | `src/friends/mod.rs` `respond_friend_list` |
| `GetPlayerSocialDetailReq` | C->S | 533 | uid | mapped | id and fields: dump name | `src/profile/mod.rs` `on_get_social_detail` |
| `GetPlayerSocialDetailRsp` | S->C | 9233 | detail_data, retcode | mapped | id and fields: dump name | `src/profile/mod.rs` `respond` |
| `GetRecentMpPlayerListReq` | C->S | 3402 | none | mapped | id: cmd id getter, sender match against an older client | `src/friends/mod.rs` `on_get_recent_mp_players` |
| `GetRecentMpPlayerListRsp` | S->C | 20871 | none | mapped | id: dump name | `src/friends/mod.rs` `on_get_recent_mp_players` |
| `PlayerReportReq` | C->S | 27416 | target_uid, reason | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, dump name (target_uid); dump name (reason) | `src/friends/mod.rs` `on_player_report` |
| `PlayerReportRsp` | S->C | 6611 | target_uid | mapped | id and fields: dump name | `src/friends/mod.rs` `on_player_report` |
| `PrivateChatNotify` | S->C | 28274 | chat_info | mapped | id and fields: dump name | `src/chat/mod.rs` `notify`, `on_chat_push`; `src/chat/contact.rs` `record` |
| `PrivateChatReq` | C->S | 2018 | target_uid, text, icon | mapped | id and fields: dump name | `src/chat/mod.rs` `on_private_chat` |
| `PrivateChatRsp` | S->C | 24603 | retcode | mapped | id and fields: dump name | `src/chat/mod.rs` `respond` |
| `PullPrivateChatReq` | C->S | 9281 | pull_num, target_uid | mapped | id and fields: dump name | `src/chat/mod.rs` `on_pull_private_chat` (`from_sequence` unread) |
| `PullPrivateChatRsp` | S->C | 29757 | chat_info, retcode | mapped | id: dump name; fields: dump name, field shape (chat_info); dump name (retcode) | `src/chat/mod.rs` `respond_pull` |
| `PullRecentChatReq` | C->S | 1556 | none | mapped | id: dump name | `src/chat/mod.rs` `on_pull_recent_chat` (`pull_num` and `begin_sequence` unread) |
| `PullRecentChatRsp` | S->C | 25574 | chat_info | mapped | id: dump name; fields: dump name, field shape (chat_info) | `src/chat/mod.rs` `on_recent` |
| `ReadPrivateChatReq` | C->S | 22944 | target_uid | mapped | id and fields: dump name | `src/chat/mod.rs` `on_read_private_chat` |
| `ReadPrivateChatRsp` | S->C | 23267 | retcode | mapped | id and fields: dump name | `src/chat/mod.rs` `on_read_private_chat` |
| `RemoveBlacklistReq` | C->S | 20093 | target_uid | mapped | id: cmd id getter, sender match against an older client; fields: writer tags, dump name (target_uid) | `src/friends/mod.rs` `on_remove_blacklist` |
| `RemoveBlacklistRsp` | S->C | 5960 | target_uid, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `on_unblocked` |
| `SetChatEmojiCollectionReq` | C->S | 2125 | none | mapped | id: dump name | `src/chat/mod.rs` `on_set_emoji_collection` (accepted, not stored) |
| `SetChatEmojiCollectionRsp` | S->C | 9390 | retcode | mapped | id and fields: dump name | `src/chat/mod.rs` `on_set_emoji_collection` |
| `SetFriendRemarkNameReq` | C->S | 28252 | remark_name, uid | mapped | id and fields: dump name | `src/friends/mod.rs` `on_set_remark` |
| `SetFriendRemarkNameRsp` | S->C | 29846 | remark_name, uid, is_clear_remark, retcode | mapped | id and fields: dump name | `src/friends/mod.rs` `on_remarked` |
| `UpdatePlayerShowAvatarListReq` | C->S | 21087 | show_avatar_id_list, is_show_avatar | mapped | id: cmd id getter, sender match against an older client; fields: field shape (show_avatar_id_list); writer tags, sender match against an older client (is_show_avatar) | `src/profile/showcase.rs` `on_update_show_avatars` |
| `UpdatePlayerShowAvatarListRsp` | S->C | 29078 | show_avatar_id_list, is_show_avatar, retcode | mapped | id and fields: dump name | `src/profile/showcase.rs` `on_update_show_avatars` |
| `UpdatePlayerShowNameCardListReq` | C->S | 28628 | show_name_card_id_list | mapped | id and fields: dump name | `src/profile/showcase.rs` `on_update_show_name_cards` |
| `UpdatePlayerShowNameCardListRsp` | S->C | 21097 | show_name_card_id_list, retcode | mapped | id and fields: dump name | `src/profile/showcase.rs` `on_update_show_name_cards` |
| `GetBeyondPlayerSocialInfoReq` | C->S | 6368 | param | mapped | id: cmd id getter, logged packets; fields: dump name | src/friends/mod.rs `on_get_beyond_player_social_info` |
| `GetBeyondPlayerSocialInfoRsp` | S->C | 24893 | param | mapped | id: cmd id getter; fields: field shape | src/friends/mod.rs `on_get_beyond_player_social_info` |

## open-shen-feature-ugc

Folder `crates/open-shen-feature-ugc`. User-made content; every answer is a stub (`UGC_DATA_NOT_FOUND`, `UGC_NOT_OPEN`, `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN`).

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `GetUgcReq` | C->S | 24446 | ugc_guid, ugc_type, ugc_record_usage | mapped | id: AstaPS; fields: AstaPS, field shape (ugc_guid); AstaPS (ugc_type, ugc_record_usage) | `src/music.rs` `get_ugc` |
| `GetUgcRsp` | S->C | 4052 | ugc_guid, retcode, ugc_type, ugc_record_usage | mapped | id: dump name; fields: AstaPS (ugc_guid); dump name (retcode, ugc_type, ugc_record_usage) | `src/music.rs` `get_ugc` |
| `SaveUgcReq` | C->S | 26822 | ugc_type | mapped | id and fields: dump name | `src/music.rs` `save_ugc` |
| `SaveUgcRsp` | S->C | 8131 | retcode, ugc_type | mapped | id: AstaPS; fields: dump name, field shape (retcode); dump name (ugc_type) | `src/music.rs` `save_ugc` |
| `UgcDungeonCandidateTeamCreateReq` | C->S | none | enter_type* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `create_candidate_team` |
| `UgcDungeonCandidateTeamCreateRsp` | S->C | none | retcode*, enter_type* | missing | no 7.2 type paired with this name | `src/dungeon.rs` `create_candidate_team` |
| `UgcDungeonOpStarredDungeonReq` | C->S | none | is_add*, dungeon_guid* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `op_starred_dungeon` |
| `UgcDungeonOpStarredDungeonRsp` | S->C | none | is_add*, retcode*, dungeon_guid* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `op_starred_dungeon` |
| `UgcDungeonOpStarredRoomReq` | C->S | none | dungeon_guid*, is_add*, room_id* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `op_starred_room` |
| `UgcDungeonOpStarredRoomRsp` | S->C | none | dungeon_guid*, is_add*, retcode*, room_id* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `op_starred_room` |
| `UgcDungeonStarredDungeonAndRoomNotify` | S->C | none | none | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `notify_starred` |
| `UgcNotify` | S->C | 27319 | is_ugc_publish_feature_closed*, is_ugc_link_button_feature_closed* | partial | id: AstaPS; not mapped: is_ugc_publish_feature_closed, is_ugc_link_button_feature_closed; the two flags are among the unrecovered bools 2, 6, 9, 12, 14 and 15 (009) | `src/music.rs` `notify_state` |
| `UgcPlayerBuyItemInShopReq` | C->S | none | shop_guid*, group_id* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `buy_item_in_shop` |
| `UgcPlayerBuyItemInShopRsp` | S->C | none | group_id*, retcode*, shop_guid* | missing | no 7.2 type paired with this name; plan 073 | `src/dungeon.rs` `buy_item_in_shop` |

## open-shen-feature-widget

Folder `crates/open-shen-feature-widget`. Gadget widgets, quick slots, anchors, detectors and fireworks.

| Message | Dir | 7.2 cmd | Fields used | 7.2 state | Recovery / blocker | Where |
|---|---|---|---|---|---|---|
| `AllWidgetBackgroundActiveStateNotify` | S->C | 21236 | background_active_widget_list | mapped | id and fields: dump name | `src/handlers.rs` `change_background` |
| `AllWidgetDataNotify` | S->C | 1743 | oneoff_gather_point_detector_data_list, lunch_box_data, material_id_list, EHHHNEBOJIL, slot_list, cool_down_group_data_list, client_collector_data_list, background_active_widget_list, weather_wizard_data, anchor_point_list, sky_crystal_detector_data, next_anchor_point_usable_time*, anchor_point_material_next_usable_time_list | partial | id: dump name; fields: dump name (oneoff_gather_point_detector_data_list, lunch_box_data, material_id_list, slot_list, client_collector_data_list, background_active_widget_list, weather_wizard_data, sky_crystal_detector_data, anchor_point_material_next_usable_time_list); AstaPS (cool_down_group_data_list, anchor_point_list); client (EHHHNEBOJIL at 340: the quick slot setter's second argument); not mapped: next_anchor_point_usable_time, which 7.2 replaces with the per-material list | `src/handlers.rs` `notify_all` |
| `AnchorPointDataNotify` | S->C | 29928 | anchor_point_list, next_usable_time*, anchor_point_material_next_usable_time_list | partial | id: dump name; fields: dump name (anchor_point_list, the list `AllWidgetDataNotify` holds at 11; anchor_point_material_next_usable_time_list); not mapped: next_usable_time, which 7.2 replaces with the per-material list (plan 072) | `src/widgets/anchor.rs` `notify` |
| `ChangeWidgetBackgroundActiveStateReq` | C->S | 5053 | is_active, material_id | mapped | id and fields: dump name | `src/handlers.rs` `on_change_background` |
| `ChangeWidgetBackgroundActiveStateRsp` | S->C | 20924 | retcode, material_id | mapped | id and fields: dump name | `src/handlers.rs` `on_change_background` |
| `ClientCollectorDataNotify` | S->C | 1432 | client_collector_data_list | mapped | id and fields: dump name | `src/report.rs` `report` |
| `FireworksLaunchDataNotify` | S->C | 8277 | scheme_data_list, last_use_scheme_id | mapped | id and fields: dump name | `src/widgets/fireworks.rs` `notify_launch` |
| `FireworksReformDataNotify` | S->C | 24879 | fireworks_reform_data_list | mapped | id and fields: dump name | `src/widgets/fireworks.rs` `notify_reform` |
| `GetWidgetQuickSlotListReq` | C->S | 6949 | none | mapped | id: cmd id getter, AstaPS | `src/handlers.rs` `on_get_quick_slot_list` |
| `GetWidgetQuickSlotListRsp` | S->C | 9610 | material_id_list, EHHHNEBOJIL | mapped | id: cmd id getter, AstaPS; fields: writer tags (material_id_list); writer tags, dump name, field shape (EHHHNEBOJIL) | `src/handlers.rs` `on_get_quick_slot_list` |
| `GetWidgetSlotReq` | C->S | 20085 | none | mapped | id: cmd id getter, sender match against an older client, AstaPS | `src/handlers.rs` `on_get_slot` |
| `GetWidgetSlotRsp` | S->C | 8352 | slot_list | mapped | id and fields: dump name | `src/handlers.rs` `on_get_slot` |
| `LaunchFireworksReq` | C->S | 3257 | scheme_data | mapped | id and fields: dump name | `src/widgets/fireworks.rs` `on_launch` |
| `LaunchFireworksRsp` | S->C | 2109 | retcode | mapped | id and fields: dump name | `src/widgets/fireworks.rs` `on_launch` |
| `OneoffGatherPointDetectorDataNotify` | S->C | 3178 | oneoff_gather_point_detector_data_list | mapped | id and fields: dump name | `src/report.rs` `notify_detectors` |
| `QuickUseWidgetReq` | C->S | 9655 | is_force_ignore_cd, location_info, camera_info, creator_info, client_detector_info | mapped | id and fields: dump name (`is_force_ignore_cd`: the request's only bool, as in 7.0) | `src/use_plan.rs` `UseParam::of_quick_use`, `check_quick_use` (the game seam answers; `thunder_bird_feather_info` and `sorush_info` read as unhandled) |
| `ReformFireworksReq` | C->S | 73 | fireworks_reform_data | mapped | id and fields: dump name | `src/widgets/fireworks.rs` `on_reform` |
| `ReformFireworksRsp` | S->C | 22328 | retcode | mapped | id and fields: dump name | `src/widgets/fireworks.rs` `on_reform` |
| `SetUpLunchBoxWidgetReq` | C->S | 670 | lunch_box_data | mapped | id and fields: dump name | `src/handlers.rs` `on_set_up_lunch_box` |
| `SetUpLunchBoxWidgetRsp` | S->C | 8439 | lunch_box_data, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_set_up_lunch_box` |
| `SetWidgetQuickSlotListReq` | C->S | 7927 | material_id_list, EHHHNEBOJIL | mapped | id: cmd id getter, AstaPS; fields: writer tags (material_id_list, EHHHNEBOJIL) | `src/handlers.rs` `on_set_quick_slot_list` |
| `SetWidgetQuickSlotListRsp` | S->C | 29311 | material_id_list, EHHHNEBOJIL | mapped | id: cmd id getter; fields: writer tags (material_id_list); writer tags, field shape (EHHHNEBOJIL) | `src/handlers.rs` `on_set_quick_slot_list` |
| `SetWidgetSlotReq` | C->S | 9432 | material_id, op | mapped | id and fields: dump name | `src/slot/mod.rs` `set_slot_req`, `src/handlers.rs` `on_set_slot` (`tag_list` ignored) |
| `SetWidgetSlotRsp` | S->C | 29458 | material_id, op, retcode | mapped | id and fields: dump name | `src/handlers.rs` `on_set_slot` |
| `SkyCrystalDetectorDataUpdateNotify` | S->C | 7152 | sky_crystal_detector_data | mapped | id and fields: dump name | `src/report.rs` `notify_sky_crystal` |
| `WidgetCoolDownNotify` | S->C | 6894 | group_cool_down_data_list | mapped | id: dump name; fields: AstaPS (group_cool_down_data_list) | `src/cooldown.rs` `start_and_notify` |
| `WidgetDoBagReq` | C->S | 8050 | material_id, location_info, widget_creator_info | mapped | id and fields: dump name | `src/use_plan.rs` `UseParam::of_bag`, `check_bag_use` (the game seam answers) |
| `WidgetReportReq` | C->S | 5815 | material_id, weather_wizard_shield_value, is_client_collect, is_clear_hint, is_clear_sky_crystal_hint | mapped | id and fields: dump name (the three flags: the widget module's report sender and its callers) | `src/handlers.rs` `on_report`, `src/report.rs` `report` |
| `WidgetReportRsp` | S->C | 5758 | retcode, material_id | mapped | id and fields: dump name | `src/handlers.rs` `on_report` |
| `WidgetSlotChangeNotify` | S->C | 3081 | slot, op | mapped | id and fields: dump name | `src/slot/mod.rs` `change_notify` |
| `WidgetUpdateExtraCDReq` | C->S | 23717 | cd_group, extra_cd_type, material_id | mapped | id and fields: dump name | `src/widgets/attach_group.rs` `on_update_extra_cd` |
| `WidgetUpdateExtraCDRsp` | S->C | 2955 | cool_data, extra_cd_type, retcode, cd_group, material_id | mapped | id and fields: dump name | `src/widgets/attach_group.rs` `on_update_extra_cd` |
| `WidgetUseAttachAbilityGroupChangeNotify` | S->C | 3683 | material_id, is_attach | mapped | id and fields: dump name | `src/widgets/attach_group.rs` `notify` |
| `WidgetWeatherWizardDataNotify` | S->C | 25712 | shield_value | mapped | id and fields: dump name | `src/widgets/weather_wizard.rs` `refresh` |

Named here, catalogued elsewhere:

- `QuickUseWidgetRsp` (27638): named in a doc comment; the game seam builds it with this crate's detector data.
- `AnchorPointOpReq` (27029): named in doc comments (`src/widgets/anchor.rs`); the game seam decodes it and calls `on_anchor_op`.

## Gaps by priority

Missing or partial messages across every component, the ones a player hits in normal play first.

### Login and the player core

1. `PlayerLoginReq` (game, gate): the 7.2 client never sends `client_token`; the gate fills it from the session's KCP token (b11de853e), and `country_code`, `client_port` and `target_home_param` likewise, so the login itself works. `PlayerLoginRsp` is mapped: `is_use_ability_hash` at 2 and `is_new_player` at 15.
2. `AvatarUpgradeReq`, `AvatarUpgradeRsp` (game): every character level-up: the 3.4 `item_id`/`count` pair is unmapped (the 7.2 client sends `item_param_list`, which the seam reads), and `old_fight_prop_map`/`cur_fight_prop_map` never reach the client: the sixth client batch found that 7.2's reply has no such maps (only the guid, the two levels and the retcode), so there is nothing to recover.
3. `AddNoGachaAvatarCardNotify` (player-core): `initial_level` and `initial_promote_level` are unmapped, so the new character card never shows the granted level.
4. `SetPlayerHeadImageReq`, `AvatarExpeditionGetRewardRsp`, `AvatarWearFlycloakReq`, `AvatarWearFlycloakRsp`, `AvatarFlycloakChangeNotify` (player-core): low impact: `avatar_id`, `item_list`, `extra_item_list` and the single flycloak `avatar_guid` are unmapped, but the 7.2 forms (`profile_picture_id`, `item_data_list`, `avatar_guid_list`) are handled and filled.
5. `GetPlayerTokenRsp` (gate): no 7.2 `is_login_white_list` or `is_watchdog_uid`; the gate never sets them. `gm_uid`, `account_type` and `reg_platform` are mapped and filled.

### Quests and talks

6. `QuestUpdateQuestTimeVarNotify` (player-quest): no 7.2 id, dropped by the gate; time vars reach the client only in `ParentQuest.time_var_map`.
7. `QuestProgressUpdateNotify` (player-quest): `fail_progress_list` is unmapped, so no quest failure counter shows.
8. `GetParentQuestVideoKeyRsp` (player-quest): `video_key` is unmapped; the 7.2 client reads the key as text from `video_key_text`, which the answer fills.
9. `ChapterStateNotify` (player-quest): `need_player_level` and `need_begin_time` have no 7.2 number (058) and are not built, so a locked chapter shows no requirement.

### Home editing and the realm

10. `HomeSceneInitFinishReq` (game, world-home): recovered as 9118, so the seam's after-init plant, custom furniture and frame notifies reach a 7.2 client. `HomeLimitedShopGoodsListReq` (8208) and `HomePlantSeedRsp` (25392) were recovered in the seventh client batch.
11. `HomeTransferReq` (world-home): its two flags were recovered in the seventh client batch (main house 9, safe point 2); the safe point transfer is still answered `HOME_NOT_SUPPORT` (052). `HomeSceneJumpRsp` (6728) and `HomeGetArrangementInfoReq` (28756) were recovered in the sixth client batch.
12. `TryEnterHomeReq` (feature-home): `is_transfer_to_main_house` (14) and `is_transfer_to_safe_point` (2) were recovered in the seventh client batch; nothing is left blocked here.
13. `HomeResourceTakeHomeCoinReq`, `HomeResourceTakeFetterExpReq` and their Rsps (feature-home): recovered as 3464, 1980, 1322 and 3653, so realm currency and companion trust can be taken.
14. `HomeUpdateFishFarmingInfoRsp` (game): no 7.2 type, so the realm fish farming edit gets no reply; the request (7256) and the scene point pair (22050, 6433) are mapped.

### Activities

15. `ActivityBannerClearReq`, `ActivityPlayOpenAnimNotify` (feature-activity): recovered as 26842 and 1920; `ActivityInfo` reports the played state at 10 (009 open question 8).
16. `ActivityInfoNotify`, `GetActivityInfoRsp` (feature-activity, script-feature-activity): `ActivityInfo` has no `is_starting` or `is_banner_cleared` in 7.2 (079 "Activity schedules and conditions"). The cond lists of `ActivityInfo` (3, 12) and `ActivityCondStateChangeNotify` (11, 6) were recovered in the seventh client batch.
17. `SignInInfoReq`, `BonusActivityInfoReq`, `GetBonusActivityRewardReq` (feature-activity): sign-in is mapped but the 7.2 client sends `SignInInfoReq` only for a sign-in entry of `OpActivityStateNotify` (20380), which nothing sends yet; the bonus requests are mapped on 27856 and 4668; schedules are server-only (079).
18. Activity dungeon entry (game): `StartEffigyChallengeReq`/`Rsp`, `EffigyChallengeV2EnterDungeonReq`/`Rsp`, `ChannellerSlabEnterLoopDungeonReq`/`Rsp` have no 7.2 id, so no client reaches the seam handlers; the console `actdungeon` enters through the shared `enter_activity_dungeon`.
19. Trial avatar and bartender (feature-activity): `ReceivedTrialAvatarActivityRewardReq` and `BartenderCompleteOrderReq` have no 7.2 id while their replies are mapped, and the `BartenderGetFormulaReq` pair has none; `EnterTrialAvatarActivityDungeonReq` was recovered (20741); `SalesmanTakeRewardReq` is mapped but stubbed to `ACTIVITY_CLOSE`.
20. Trial avatar and bartender (feature-activity): `BartenderCompleteOrderReq` and `BartenderGetFormulaReq` have no 7.2 id while their replies are mapped; `EnterTrialAvatarActivityDungeonReq` (20741) and `ReceivedTrialAvatarActivityRewardReq` (20742) were recovered; `SalesmanTakeRewardReq` is mapped but stubbed to `ACTIVITY_CLOSE`.
21. `ExpeditionChallengeEnterRegionNotify` (feature-activity, script-feature-activity): no 7.2 type: the expedition region cue never shows. `MistTrialFloorLevelNotify` was recovered (29696), and `MistTrialSelectAvatarAndEnterDungeonReq` (9887) reaches the game seam's handler.
22. Stubbed activity pairs (feature-activity): Sea Lamp, Vintage Market, Fungus cultivate and rename, Lantern Rite fireworks, loop dungeons, rogue diary, Irodori chess, Fleur Fair and the rest have no 7.2 id (062 records the checked ones); `DigActivityMarkPointChangeNotify` is not sent and has no type.
23. `ActivityPlayOpenAnimNotify` (feature-activity): recovered as 1920 in 009's second 11-27 pass, and `ActivityBannerClearReq` as 26842; `ActivityInfo` reports the played state at 10 (009 open question 8).
24. `ActivityInfoNotify`, `GetActivityInfoRsp` (feature-activity, script-feature-activity): `ActivityInfo` has no `is_starting` or `is_banner_cleared` in 7.2 (079 "Activity schedules and conditions"). The cond lists of `ActivityInfo` (3, 12) and `ActivityCondStateChangeNotify` (11, 6) were recovered in the seventh client batch.
25. `SignInInfoReq`, `BonusActivityInfoReq`, `GetBonusActivityRewardReq` (feature-activity): sign-in is mapped but the 7.2 client sends `SignInInfoReq` only for a sign-in entry of `OpActivityStateNotify` (20380), which nothing sends yet; the bonus requests are mapped on 27856 and 4668; schedules are server-only (079).
26. Activity dungeon entry (game): `StartEffigyChallengeReq`/`Rsp`, `EffigyChallengeV2EnterDungeonReq`/`Rsp`, `ChannellerSlabEnterLoopDungeonReq`/`Rsp` have no 7.2 id, so no client reaches the seam handlers; the console `actdungeon` enters through the shared `enter_activity_dungeon`.
27. Trial avatar and bartender (feature-activity): `BartenderCompleteOrderRsp` is mapped while its request is not, and `BartenderGetFormulaRsp` has no 7.2 type; `SalesmanTakeRewardReq` is mapped but stubbed to `ACTIVITY_CLOSE`.
28. `ExpeditionChallengeEnterRegionNotify`, `MistTrialFloorLevelNotify` (feature-activity, script-feature-activity, script-world-play): no 7.2 type: the expedition region cue and the mist trial floor level never show. `MistTrialSelectAvatarAndEnterDungeonReq` is mapped (9887); the mist trial gallery check waits on its handler.
29. Stubbed activity pairs (feature-activity): Sea Lamp, Vintage Market, Fungus cultivate and rename, Lantern Rite fireworks, loop dungeons, rogue diary, Irodori chess, Fleur Fair and the rest have no 7.2 id (062 records the checked ones); `DigActivityMarkPointChangeNotify` is not sent and has no type.
30. 7.2 cmd 4804 (feature-activity): the event page sends it on opening the banner tabs of 5353, 5354, 5356 and 5099 (a schedule id at 4, a `uint32` at 10 and a `uint64` at 15, both 1 when seen); the maintainer-supplied 7.2 version dump gives it no base name, so the gate drops it as undecodable. Its name and reply need a read of the 7.2 client's sender.

### Card game

30. `GCGGameBriefDataNotify` (feature-gcg, multi): `GCGGameBriefData.game_uid` and `verify_code` are unmapped. The duel, back-to-duel, init and settle option replies, the deck rename, card back and field pairs, the card count and proficiency notifies, `GCGDSCardData` and `GCGOperationReq.op_seq` were recovered. `GCGPVEStartGameRsp` has no 7.2 id (client recovery, GCG-103).
31. `GCGMessagePackNotify` (multi): the skill result's `before_hp`, `last_hp`, `result_seq`, `from_result_seq` and `src_card_guid`, the no-damage skill result's guids, element and seqs, and the phase change and controller update `allow_controller_map` have no 7.2 numbers; the controller lists, card moves, token changes and dice adds are mapped.

### World, combat and abilities

32. `PlayerEyePointStateNotify` (world-scene, script): maps all 12 base fields, the region entity id at 15 among them; the group id at 13 and the config id at 14, which the 7.2 client never reads, follow 7.2 behaviour (079 "Eye point region ids").
33. `EvtCreateGadgetNotify` (world-gadget): `is_async_load` is unmapped; `room_id` and `is_true_life_time_by_owner` were recovered, so a monster-fired gadget lands in its room and is tied to its owner.
34. `AbilityInvocationFixedNotify` (world-ability): the id is mapped but none of the six invoke fields, so fixed invocations decode empty.
35. `EntityFightPropChangeReasonNotify` (world-combat): `change_hp_debts` was recovered at 11 (009's field audit batch 2), so HP debt changes now reach the client with their reason.
36. `EvtAvatarEnterFocusNotify` (world-combat): forwarded whole, so 7.2 peers keep the unmapped fields (`fast_focus`, `can_move`, `show_cross_hair`) as unknown fields, while other versions and the server's own reads miss them. `MassiveEntityElementOpBatchNotify` maps all four of its 3.4 fields since 009's fix of PRO-148's batch 28 gap (11-29).

### Dungeons and plays

37. `DungeonPlayerDieNotify` (world-dungeon, game): `murderer_entity_id` is unmapped: no killer entity. `DungeonReviseLevelNotify`'s `revise_level` (3) and `scene_level` (12) were recovered. `DungeonDataNotify`'s map keys are unverified (no 7.2 `DungeonDataType`). `DungeonCandidateTeamInviteNotify.valid_deadline_time_sec` (14), `DungeonRestartReq` (7857) and `DungeonRestartInviteReplyReq` (27209) were recovered.
38. Gallery score notifies (world-play): `GalleryBalloonShootNotify`, `GalleryBalloonScoreNotify`, `GalleryFallCatchNotify`, `GalleryFallScoreNotify`, `GalleryFlowerCatchNotify`, `GalleryBulletHitNotify`, `GalleryBrokenFloorFallNotify` have no 7.2 type, so Fleur Fair, Wind Flora and the bullet game show no per-hit score.
39. `CoinCollectChooseSkillReq` (feature-activity): the coin collect skill choice has a 7.2 type but no id. `GalleryStopNotify.reason` was recovered (14).
40. Play nested fields (world-play): three `SceneGalleryLuminanceStoneChallengeInfo` counts are unmapped; `FallPlayerBrief` and `LuminanceStoneChallengeGallerySettleInfo` have no 7.2 type.
41. `TowerMonthlyCombatRecord` (feature-tower): nested in the handbook reply; its five single pairs were recovered (most kills 11, strongest hit 10, most damage taken 6, most skills 12, most bursts 1) beside `most_reveal_avatar_list` 13, so every summary pair reaches a 7.2 client.
42. Play nested fields (world-play): `FallPlayerBrief` has no 7.2 type; `LuminanceStoneChallengeGallerySettleInfo` has one, but no 7.2 command carries it (009, 11-27-2026 22:21:02).

### Exploration, crafting, codex and wishes

44. `GetCityReputationMapInfoRsp`, `GetCityReputationInfoRsp` (feature-exploration): the map reply's reward entries are mapped (PRO-97), but its two new flags have no 7.2 reader; the info reply's accepted request count and quest lists have no 7.2 number, so they arrive empty.
45. Fishing (game): recovered in the sixth client batch: `StartFishingReq` (28310), `ExitFishingReq` (27833), the `FishCastRodReq` bait, rod and rod entity (3, 6, 4) and the `FishBattleEndRsp` drop and talent lists (6, 2). The 7.2 client never fills `StartFishingReq.rod_entity_id`.
46. `CombineRsp` (feature-craft): `total_return_item_list` and `total_extra_item_list` are unmapped: returned and extra materials are granted but not shown.
47. `AvatarEscoffierSkillCookRsp` (feature-craft): mapped; the rarest dish drop tree is missing (079 "Escoffier cook drops").
48. `ViewCodexRsp` (feature-achievement): the read and rewarded tip lists are unmapped. `QueryCodexMonsterBeKilledNumRsp`'s kill and capture counts were recovered at 3 and 10.
49. `MarkTargetInvestigationMonsterNotify` (feature-exploration): low impact: the base-only fields are unmapped, the tracked enemy still arrives through `selected_*`.

### Mail, matching, shop, widgets and UGC

50. `ClientNewMailNotify` (game, feature-mail): only the red dot flag is mapped: no unread or unclaimed counts.
52. `PlayerMatchInfoNotify`, `PlayerStartMatchReq`, `PlayerStartMatchRsp` (feature-match): no begin time or cost estimate; no `mechanicus_difficult_level` (that mode is refused anyway).
53. `PlayerGetForceQuitBanInfoReq` (feature-match): no 7.2 id, no candidate sender fits (009 11-27; 079 "Match punish daily recover").
54. `GetActivityShopSheetInfoReq` (feature-shop) was recovered (26076, shop type at 1). `GetBattlePassProductReq` (21283) and `BuyBattlePassLevelReq` (4815) were recovered in the sixth client batch; the product reply maps `product_id` (4) and `price_tier` (9), which the server fills, and the schedule's product info maps only the normal and upgrade ids (064).
55. `RechargeReq` (feature-shop): every purchase, the battle pass one included, is refused with `FEATURE_CLOSED` by design.
56. `AllWidgetDataNotify` (feature-widget): lacks `next_anchor_point_usable_time` and `EHHHNEBOJIL`. `AnchorPointDataNotify` (feature-widget, game) maps the anchor list (2) and the per-material usable times (13); only its single `next_usable_time`, which 7.2 replaces with that list, stays off the wire.
57. `UgcNotify` and the UGC dungeon messages (feature-ugc): the publish and link flags are unmapped and all nine UGC dungeon messages have no 7.2 id; every answer is a stub.
58. `GetAllMailReq` (feature-mail): mapped (3607) but not a player gap: the 7.2 client has no caller for it and opens the mailbox with `GetAllMailNotify`.

## Message index

Message, then every component that has it (row, or "(named)" only).

- `AbilityChangeNotify`: world-ability, script-world-play (named), game (named)
- `AbilityInvocationFailNotify`: world-ability
- `AbilityInvocationFixedNotify`: world-ability
- `AbilityInvocationsNotify`: gate, world-ability, world-gadget (named), game (named)
- `AcceptCityReputationRequestReq`: feature-exploration
- `AcceptCityReputationRequestRsp`: feature-exploration
- `AchievementAllDataNotify`: feature-achievement
- `AchievementUpdateNotify`: feature-achievement
- `ActivityBannerClearReq`: feature-activity
- `ActivityBannerClearRsp`: feature-activity
- `ActivityCoinInfoNotify`: feature-activity
- `ActivityCondStateChangeNotify`: feature-activity, script-feature-activity
- `ActivityInfoNotify`: feature-activity, script-feature-activity
- `ActivityPlayOpenAnimNotify`: feature-activity
- `ActivitySaleChangeNotify`: feature-activity
- `ActivityScheduleInfoNotify`: feature-activity
- `ActivitySelectAvatarCardReq`: feature-activity
- `ActivitySelectAvatarCardRsp`: feature-activity
- `ActivityTakeScoreRewardReq`: feature-activity
- `ActivityTakeScoreRewardRsp`: feature-activity
- `ActivityTakeWatcherRewardBatchReq`: feature-activity
- `ActivityTakeWatcherRewardBatchRsp`: feature-activity
- `ActivityTakeWatcherRewardReq`: feature-activity
- `ActivityTakeWatcherRewardRsp`: feature-activity
- `ActivityUpdateWatcherNotify`: feature-activity, script-feature-activity
- `AddAranaraCollectionNotify`: feature-exploration
- `AddBackupAvatarTeamReq`: game
- `AddBackupAvatarTeamRsp`: game
- `AddBlacklistReq`: feature-social
- `AddBlacklistRsp`: feature-social
- `AddFriendNotify`: feature-social
- `AddNoGachaAvatarCardNotify`: player-core, feature-gacha (named)
- `AddQuestContentProgressReq`: player-quest
- `AddQuestContentProgressRsp`: player-quest
- `AddRandTaskInfoNotify`: game
- `AdjustWorldLevelReq`: player-core
- `AdjustWorldLevelRsp`: player-core
- `AkaFesRhythmFinishPlayReq`: feature-activity
- `AkaFesRhythmFinishPlayRsp`: feature-activity
- `AllMarkPointNotify`: game, player-core
- `AllWidgetBackgroundActiveStateNotify`: feature-widget
- `AllWidgetDataNotify`: feature-widget, game (named)
- `AnchorPointDataNotify`: game, feature-widget
- `AnchorPointOpReq`: game, feature-widget (named)
- `AnchorPointOpRsp`: game
- `AnimatorForceSetAirMoveNotify`: world-combat
- `AranaraCollectionDataNotify`: feature-exploration
- `AskAddFriendNotify`: feature-social
- `AskAddFriendReq`: feature-social
- `AskAddFriendRsp`: feature-social
- `AssociateInferenceWordReq`: player-quest
- `AssociateInferenceWordRsp`: player-quest
- `AvatarAddNotify`: player-core, game (named), player-quest (named), feature-gacha (named)
- `AvatarChangeCostumeNotify`: world-scene, game (named)
- `AvatarChangeCostumeReq`: player-core, game (named)
- `AvatarChangeCostumeRsp`: player-core, game (named)
- `AvatarChangeElementTypeReq`: game
- `AvatarChangeTraceEffectNotify`: world-scene
- `AvatarChangeTraceEffectReq`: player-core
- `AvatarChangeTraceEffectRsp`: player-core
- `AvatarChangeWeaponSkinReq`: player-core
- `AvatarChangeWeaponSkinRsp`: player-core
- `AvatarDataNotify`: player-core, game (named)
- `AvatarDelNotify`: player-core, player-quest (named)
- `AvatarDieAnimationEndReq`: game
- `AvatarDieAnimationEndRsp`: game
- `AvatarEquipAffixStartNotify`: world-ability, game (named)
- `AvatarEquipChangeNotify`: game, player-core, world-gadget (named)
- `AvatarEscoffierSkillCookReq`: feature-craft
- `AvatarEscoffierSkillCookRsp`: feature-craft
- `AvatarExpeditionAllDataReq`: player-core
- `AvatarExpeditionAllDataRsp`: player-core
- `AvatarExpeditionCallBackReq`: player-core
- `AvatarExpeditionCallBackRsp`: player-core
- `AvatarExpeditionDataNotify`: player-core
- `AvatarExpeditionGetRewardReq`: player-core
- `AvatarExpeditionGetRewardRsp`: player-core
- `AvatarExpeditionStartReq`: player-core
- `AvatarExpeditionStartRsp`: player-core
- `AvatarExtraLevelUpgradeReq`: player-core
- `AvatarExtraLevelUpgradeRsp`: player-core
- `AvatarFetterDataNotify`: player-core, feature-home (named)
- `AvatarFetterLevelRewardReq`: player-core
- `AvatarFetterLevelRewardRsp`: player-core
- `AvatarFightPropNotify`: world-combat, game (named)
- `AvatarFightPropUpdateNotify`: world-combat, game (named)
- `AvatarFlycloakChangeNotify`: player-core
- `AvatarFollowRouteNotify`: world-scene, script (named)
- `AvatarGainCostumeNotify`: player-core
- `AvatarGainFlycloakNotify`: player-core
- `AvatarGainTraceEffectNotify`: player-core
- `AvatarLifeStateChangeNotify`: world-combat
- `AvatarPriorityListNotify`: player-core
- `AvatarPromoteGetRewardReq`: player-core
- `AvatarPromoteGetRewardRsp`: player-core
- `AvatarPromoteReq`: player-core
- `AvatarPromoteRsp`: player-core
- `AvatarPropNotify`: player-core, world-combat
- `AvatarRenameInfoNotify`: player-core, player-quest (named)
- `AvatarSatiationDataNotify`: world-combat
- `AvatarSkillChangeNotify`: player-core
- `AvatarSkillDepotChangeNotify`: player-core
- `AvatarSkillInfoNotify`: player-core, game (named), world-scene (named)
- `AvatarSkillMaxChargeCountNotify`: player-core
- `AvatarSkillUpgradeReq`: player-core
- `AvatarSkillUpgradeRsp`: player-core
- `AvatarTeamAllDataNotify`: player-core
- `AvatarTeamUpdateNotify`: player-core, player-quest (named)
- `AvatarUnlockTalentNotify`: player-core
- `AvatarUpgradeReq`: game
- `AvatarUpgradeRsp`: game
- `AvatarWeaponSkinDataNotify`: player-core
- `AvatarWearFlycloakReq`: player-core
- `AvatarWearFlycloakRsp`: player-core
- `BackMyWorldReq`: game
- `BackMyWorldRsp`: game
- `BargainOfferPriceReq`: player-quest
- `BargainOfferPriceRsp`: player-quest
- `BargainStartNotify`: player-quest
- `BargainTerminateNotify`: player-quest
- `BartenderCancelOrderReq`: feature-activity
- `BartenderCancelOrderRsp`: feature-activity
- `BartenderCompleteOrderReq`: feature-activity
- `BartenderCompleteOrderRsp`: feature-activity
- `BartenderGetFormulaReq`: feature-activity
- `BartenderGetFormulaRsp`: feature-activity
- `BatchBuyGoodsReq`: feature-shop
- `BatchBuyGoodsRsp`: feature-shop
- `BatchGetGameplayRecommendationReq`: player-core
- `BatchGetGameplayRecommendationRsp`: player-core
- `BattlePassAllDataNotify`: feature-shop
- `BattlePassBuySuccNotify`: feature-shop
- `BattlePassCurScheduleUpdateNotify`: feature-shop
- `BattlePassMissionDelNotify`: feature-shop
- `BattlePassMissionUpdateNotify`: feature-shop
- `BattlePassSetRewardPlanReq`: feature-shop
- `BattlePassSetRewardPlanRsp`: feature-shop
- `BeginCameraSceneLookNotify`: script
- `BeginCameraSceneLookWithTemplateNotify`: script
- `BlessingAcceptGivePicReq`: feature-activity
- `BlessingAcceptGivePicRsp`: feature-activity
- `BlossomBriefInfoNotify`: feature-exploration, script-feature-exploration (named)
- `BlossomChestCreateNotify`: script-feature-exploration
- `BlossomChestInfoNotify`: world-gadget
- `BonusActivityInfoReq`: feature-activity
- `BonusActivityInfoRsp`: feature-activity
- `BossChestActivateNotify`: world-gadget
- `BuyBattlePassLevelReq`: feature-shop
- `BuyBattlePassLevelRsp`: feature-shop
- `BuyGoodsReq`: feature-shop
- `BuyGoodsRsp`: feature-shop
- `BuyResinReq`: player-core, world-gadget (named)
- `BuyResinRsp`: player-core
- `CalcWeaponUpgradeReturnItemsReq`: game, player-core
- `CalcWeaponUpgradeReturnItemsRsp`: game, player-core
- `CancelCityReputationRequestReq`: feature-exploration
- `CancelCityReputationRequestRsp`: feature-exploration
- `CancelCoopTaskReq`: player-quest
- `CancelCoopTaskRsp`: player-quest
- `CancelFinishParentQuestNotify`: player-quest
- `CanUseSkillNotify`: world-ability, script-world-ability (named)
- `CardProductRewardNotify`: feature-shop
- `CataLogFinishedGlobalWatcherAllDataNotify`: player-watcher
- `CataLogNewFinishedGlobalWatcherNotify`: player-watcher
- `ChallengeDataNotify`: world-group
- `ChallengeRecordNotify`: world-group
- `ChangeAvatarReq`: game
- `ChangeAvatarRsp`: game
- `ChangeGameTimeReq`: world-scene
- `ChangeGameTimeRsp`: world-scene
- `ChangeMailStarNotify`: feature-mail
- `ChangeMpTeamAvatarReq`: game, player-core (named)
- `ChangeMpTeamAvatarRsp`: game
- `ChangeTeamNameReq`: game
- `ChangeTeamNameRsp`: game
- `ChangeWidgetBackgroundActiveStateReq`: feature-widget
- `ChangeWidgetBackgroundActiveStateRsp`: feature-widget
- `ChangeWorldToSingleModeReq`: game
- `ChangeWorldToSingleModeRsp`: game
- `ChannelerSlabEnterLoopDungeonReq`: feature-activity
- `ChannelerSlabEnterLoopDungeonRsp`: feature-activity
- `ChannelerSlabLoopDungeonSelectConditionReq`: feature-activity
- `ChannelerSlabLoopDungeonSelectConditionRsp`: feature-activity
- `ChannelerSlabLoopDungeonTakeFirstPassRewardReq`: feature-activity
- `ChannelerSlabLoopDungeonTakeFirstPassRewardRsp`: feature-activity
- `ChannelerSlabSaveAssistInfoReq`: feature-activity
- `ChannelerSlabSaveAssistInfoRsp`: feature-activity
- `ChannellerSlabEnterLoopDungeonReq`: game, feature-activity (named)
- `ChannellerSlabEnterLoopDungeonRsp`: game
- `ChannellerSlabLoopDungeonSelectConditionReq`: feature-activity
- `ChannellerSlabLoopDungeonSelectConditionRsp`: feature-activity
- `ChannellerSlabLoopDungeonTakeFirstPassRewardReq`: feature-activity
- `ChannellerSlabLoopDungeonTakeFirstPassRewardRsp`: feature-activity
- `ChannellerSlabSaveAssistInfoReq`: feature-activity
- `ChannellerSlabSaveAssistInfoRsp`: feature-activity
- `ChapterStateNotify`: player-quest
- `CheckAddItemExceedLimitNotify`: player-core, feature-mail (named)
- `CheckArenaChallengeLevelReq`: game, feature-activity (named)
- `CheckArenaChallengeLevelRsp`: game
- `ChooseCurAvatarTeamReq`: game
- `ChooseCurAvatarTeamRsp`: game
- `CityReputationDataNotify`: feature-exploration
- `CityReputationLevelupNotify`: feature-exploration
- `ClientAbilitiesInitFinishCombineNotify`: world-ability
- `ClientAbilityChangeNotify`: world-ability
- `ClientAbilityInitFinishNotify`: world-ability
- `ClientCollectorDataNotify`: feature-widget
- `ClientLockGameTimeNotify`: player-core
- `ClientNewMailNotify`: game, feature-mail
- `ClientReconnectNotify`: game
- `ClientRemoveCombatEndModifierNotify`: world-dungeon
- `ClientScriptEventNotify`: world-group
- `ClientSetGameTimeReq`: world-scene
- `ClientSetGameTimeRsp`: world-scene
- `CloseCommonTipsNotify`: script
- `CodexDataFullNotify`: feature-achievement
- `CodexDataUpdateNotify`: feature-achievement
- `CoinCollectChooseSkillReq`: feature-activity, world-play (named)
- `CoinCollectChooseSkillRsp`: feature-activity
- `CombatInvocationsNotify`: gate, world-scene, protobuf-compiler (named), world-gadget (named), world-combat (named), game (named)
- `CombineDataNotify`: feature-craft
- `CombineFormulaDataNotify`: feature-craft
- `CombineReq`: feature-craft
- `CombineRsp`: feature-craft
- `CommonPlayerTipsNotify`: script-feature-activity, script
- `CompoundDataNotify`: feature-craft
- `CompoundUnlockNotify`: feature-craft
- `CookDataNotify`: feature-craft
- `CookRecipeDataNotify`: feature-craft
- `CoopChapterUpdateNotify`: player-quest
- `CoopDataNotify`: player-quest
- `CoopPointUpdateNotify`: player-quest
- `CoopProgressUpdateNotify`: player-quest
- `CreateVehicleReq`: game
- `CreateVehicleRsp`: game
- `CrystalLinkEnterDungeonReq`: feature-activity, script-feature-activity (named)
- `CrystalLinkEnterDungeonRsp`: feature-activity
- `CutSceneBeginNotify`: world-scene, feature-exploration, script (named)
- `CutSceneEndNotify`: world-scene
- `CutSceneFinishNotify`: world-scene
- `DailyAttendanceDataNotify`: player-quest
- `DailyAttendanceTakeRewardReq`: player-quest
- `DailyAttendanceTakeRewardRsp`: player-quest
- `DailyTaskDataNotify`: player-quest
- `DailyTaskFilterCityReq`: player-quest
- `DailyTaskFilterCityRsp`: player-quest
- `DailyTaskProgressNotify`: player-quest
- `DailyTaskScoreRewardNotify`: player-quest
- `DailyTaskUnlockedCitiesNotify`: player-quest
- `DealAddFriendReq`: feature-social
- `DealAddFriendRsp`: feature-social
- `DeathZoneInfoNotify`: game, feature-exploration, script-feature-exploration (named)
- `DelBackupAvatarTeamReq`: game
- `DelBackupAvatarTeamRsp`: game
- `DeleteFriendNotify`: feature-social
- `DeleteFriendReq`: feature-social
- `DeleteFriendRsp`: feature-social
- `DelMailReq`: feature-mail
- `DelMailRsp`: feature-mail
- `DelTeamEntityNotify`: world-scene
- `DestroyMaterialReq`: player-core
- `DestroyMaterialRsp`: player-core
- `DigActivityMarkPointChangeNotify`: script-feature-activity (named)
- `DisableRoguelikeTrapNotify`: script-feature-activity (named)
- `DoGachaReq`: feature-gacha
- `DoGachaRsp`: feature-gacha
- `DoSetPlayerBornDataNotify`: game
- `DraftGuestReplyInviteNotify`: feature-match
- `DraftGuestReplyInviteReq`: feature-match
- `DraftGuestReplyInviteRsp`: feature-match
- `DraftGuestReplyTwiceConfirmNotify`: feature-match
- `DraftGuestReplyTwiceConfirmReq`: feature-match
- `DraftGuestReplyTwiceConfirmRsp`: feature-match
- `DraftInviteResultNotify`: feature-match
- `DraftOwnerInviteNotify`: feature-match
- `DraftOwnerStartInviteReq`: feature-match
- `DraftOwnerStartInviteRsp`: feature-match
- `DraftOwnerTwiceConfirmNotify`: feature-match
- `DraftTwiceConfirmResultNotify`: feature-match
- `DropHintNotify`: game, world-gadget
- `DropItemReq`: player-core
- `DropItemRsp`: player-core
- `DungeonCandidateTeamChangeAvatarReq`: world-dungeon
- `DungeonCandidateTeamChangeAvatarRsp`: world-dungeon
- `DungeonCandidateTeamCreateReq`: world-dungeon
- `DungeonCandidateTeamCreateRsp`: world-dungeon
- `DungeonCandidateTeamDismissNotify`: game, world-dungeon
- `DungeonCandidateTeamInfoNotify`: game, world-dungeon (named)
- `DungeonCandidateTeamInviteNotify`: world-dungeon
- `DungeonCandidateTeamInviteReq`: world-dungeon
- `DungeonCandidateTeamInviteRsp`: world-dungeon
- `DungeonCandidateTeamKickReq`: world-dungeon
- `DungeonCandidateTeamKickRsp`: world-dungeon
- `DungeonCandidateTeamLeaveReq`: world-dungeon
- `DungeonCandidateTeamLeaveRsp`: world-dungeon
- `DungeonCandidateTeamPlayerLeaveNotify`: world-dungeon
- `DungeonCandidateTeamRefuseNotify`: world-dungeon
- `DungeonCandidateTeamReplyInviteReq`: world-dungeon
- `DungeonCandidateTeamReplyInviteRsp`: world-dungeon
- `DungeonCandidateTeamSetChangingAvatarReq`: world-dungeon
- `DungeonCandidateTeamSetChangingAvatarRsp`: world-dungeon
- `DungeonCandidateTeamSetReadyReq`: world-dungeon
- `DungeonCandidateTeamSetReadyRsp`: world-dungeon
- `DungeonChallengeBeginNotify`: world-group
- `DungeonChallengeFinishNotify`: world-group
- `DungeonDataNotify`: world-dungeon, resources (named)
- `DungeonDieOptionReq`: world-dungeon
- `DungeonDieOptionRsp`: world-dungeon
- `DungeonEntryInfoReq`: game
- `DungeonEntryInfoRsp`: game
- `DungeonEntryToBeExploreNotify`: game, world-dungeon (named)
- `DungeonInterruptChallengeReq`: world-group
- `DungeonInterruptChallengeRsp`: world-group
- `DungeonPlayerDieNotify`: game, world-dungeon
- `DungeonPlayerDieReq`: world-dungeon
- `DungeonPlayerDieRsp`: world-dungeon
- `DungeonRestartInviteNotify`: world-dungeon
- `DungeonRestartInviteReplyNotify`: world-dungeon
- `DungeonRestartInviteReplyReq`: world-dungeon
- `DungeonRestartInviteReplyRsp`: world-dungeon
- `DungeonRestartReq`: world-dungeon
- `DungeonRestartResultNotify`: world-dungeon
- `DungeonRestartRsp`: world-dungeon
- `DungeonReviseLevelNotify`: world-dungeon
- `DungeonSettleNotify`: game, world-dungeon (named), feature-tower (named)
- `DungeonShowReminderNotify`: script
- `DungeonSlipRevivePointActivateReq`: world-dungeon
- `DungeonSlipRevivePointActivateRsp`: world-dungeon
- `DungeonWayPointActivateReq`: world-dungeon
- `DungeonWayPointActivateRsp`: world-dungeon
- `DungeonWayPointNotify`: world-dungeon
- `EchoShellTakeRewardReq`: feature-activity
- `EchoShellTakeRewardRsp`: feature-activity
- `EffigyChallengeV2ChooseSkillReq`: feature-activity
- `EffigyChallengeV2ChooseSkillRsp`: feature-activity
- `EffigyChallengeV2EnterDungeonReq`: game, feature-activity (named)
- `EffigyChallengeV2EnterDungeonRsp`: game
- `ElectroherculesBattleSelectDifficultyReq`: feature-activity
- `ElectroherculesBattleSelectDifficultyRsp`: feature-activity
- `EnterArenaChallengeLevelReq`: game, feature-activity (named)
- `EnterArenaChallengeLevelRsp`: game
- `EnterChessDungeonReq`: feature-activity
- `EnterChessDungeonRsp`: feature-activity
- `EnterFishingReq`: game
- `EnterFishingRsp`: game
- `EnterSceneDoneReq`: world-scene, game (named), gate (named), script-feature-exploration (named), script-world-play (named), world-dungeon (named), world-play (named)
- `EnterSceneDoneRsp`: world-scene, world-dungeon (named), world-play (named)
- `EnterScenePeerNotify`: world-scene
- `EnterSceneReadyReq`: world-scene, game (named), gate (named), script-feature-exploration (named), script-world-play (named), world-dungeon (named), world-play (named)
- `EnterSceneReadyRsp`: world-scene, game (named), world-dungeon (named), world-play (named)
- `EnterTrialAvatarActivityDungeonReq`: feature-activity
- `EnterTrialAvatarActivityDungeonRsp`: feature-activity
- `EnterWorldAreaReq`: world-scene
- `EnterWorldAreaRsp`: world-scene
- `EntityAiSyncNotify`: world-combat, game (named)
- `EntityAuthorityChangeNotify`: world-scene
- `EntityFightPropChangeReasonNotify`: world-combat, game (named)
- `EntityFightPropUpdateNotify`: world-combat
- `EntityForceSyncReq`: world-scene
- `EntityForceSyncRsp`: world-scene
- `EntityMoveRoomNotify`: world-scene
- `EntityPropNotify`: world-gadget
- `EntityTagChangeNotify`: world-ability, world-gadget (named)
- `EquipRoguelikeRuneReq`: feature-activity
- `EquipRoguelikeRuneRsp`: feature-activity
- `EvtAnimatorParameterListNotify`: world-combat
- `EvtAnimatorParameterNotify`: world-combat
- `EvtAnimatorStateChangedNotify`: world-combat
- `EvtAvatarEnterFocusNotify`: world-combat
- `EvtAvatarExitFocusNotify`: world-combat
- `EvtAvatarLockChairReq`: world-combat
- `EvtAvatarLockChairRsp`: world-combat
- `EvtAvatarSitDownNotify`: world-combat
- `EvtAvatarStandUpNotify`: world-combat
- `EvtAvatarUpdateFocusNotify`: world-combat
- `EvtBeingHitNotify`: world-combat
- `EvtBeingHitsCombineNotify`: world-combat
- `EvtBulletDeactiveNotify`: world-combat
- `EvtBulletHitNotify`: world-combat
- `EvtBulletMoveNotify`: world-combat
- `EvtCreateGadgetNotify`: world-gadget
- `EvtDestroyGadgetNotify`: world-gadget
- `EvtDestroyServerGadgetNotify`: world-gadget, resources (named)
- `EvtDoSkillSuccNotify`: world-combat
- `EvtEntityRenderersChangedNotify`: world-combat
- `EvtEntityStartDieEndNotify`: world-combat
- `EvtFaceToDirNotify`: world-combat
- `EvtFaceToEntityNotify`: world-combat
- `EvtLocalGadgetOwnerLeaveSceneNotify`: world-gadget
- `EvtRushMoveNotify`: world-combat
- `EvtSetAttackTargetNotify`: world-combat
- `ExecuteGadgetLuaReq`: script-world-gadget
- `ExecuteGadgetLuaRsp`: script-world-gadget
- `ExecuteGroupTriggerReq`: world-group
- `ExecuteGroupTriggerRsp`: world-group
- `ExitFishingReq`: game
- `ExitFishingRsp`: game, world-gadget
- `ExpeditionChallengeEnterRegionNotify`: feature-activity, script-feature-activity
- `ExpeditionChallengeFinishedNotify`: feature-activity (named)
- `ExpeditionStartReq`: feature-activity
- `ExpeditionStartRsp`: feature-activity
- `FinishDeliveryNotify`: feature-activity (named)
- `FinishedParentQuestNotify`: player-quest
- `FinishedParentQuestUpdateNotify`: player-quest
- `FinishedTalkIdListNotify`: player-quest
- `FinishMainCoopReq`: player-quest
- `FinishMainCoopRsp`: player-quest
- `FireworksLaunchDataNotify`: feature-widget
- `FireworksReformDataNotify`: feature-widget
- `FishAttractNotify`: world-gadget
- `FishBaitGoneNotify`: world-gadget
- `FishBattleBeginReq`: game
- `FishBattleBeginRsp`: game
- `FishBattleEndReq`: game
- `FishBattleEndRsp`: game, world-gadget
- `FishBiteReq`: game
- `FishBiteRsp`: game
- `FishCastRodReq`: game, feature-exploration (named)
- `FishCastRodRsp`: game
- `FishChosenNotify`: world-gadget
- `FishEscapeNotify`: world-gadget
- `FishPoolDataNotify`: world-gadget
- `FleurFairMusicGameSettleReq`: feature-activity
- `FleurFairMusicGameSettleRsp`: feature-activity
- `FleurFairMusicGameStartReq`: feature-activity
- `FleurFairMusicGameStartRsp`: feature-activity
- `FleurFairReplayMiniGameReq`: feature-activity
- `FleurFairReplayMiniGameRsp`: feature-activity
- `ForceDragAvatarNotify`: world-scene
- `ForceDragBackTransferNotify`: world-scene
- `ForgeDataNotify`: feature-craft
- `ForgeFormulaDataNotify`: feature-craft
- `ForgeGetQueueDataReq`: feature-craft
- `ForgeGetQueueDataRsp`: feature-craft
- `ForgeQueueDataNotify`: feature-craft
- `ForgeQueueManipulateReq`: feature-craft
- `ForgeQueueManipulateRsp`: feature-craft
- `ForgeStartReq`: feature-craft
- `ForgeStartRsp`: feature-craft
- `FungusCultivateReq`: feature-activity
- `FungusCultivateRsp`: feature-activity
- `FungusRenameReq`: feature-activity
- `FungusRenameRsp`: feature-activity
- `FunitureMakeMakeInfoChangeNotify`: feature-home
- `FurnitureCurModuleArrangeCountNotify`: feature-home, game (named)
- `FurnitureMakeBeHelpedNotify`: feature-home
- `FurnitureMakeCancelReq`: feature-home
- `FurnitureMakeCancelRsp`: feature-home
- `FurnitureMakeFinishNotify`: feature-home
- `FurnitureMakeReq`: feature-home
- `FurnitureMakeRsp`: feature-home
- `FurnitureMakeSlotUnlockReq`: feature-home
- `FurnitureMakeSlotUnlockRsp`: feature-home
- `FurnitureMakeStartReq`: feature-home
- `FurnitureMakeStartRsp`: feature-home
- `GachaActivityTakeRewardReq`: feature-activity
- `GachaActivityTakeRewardRsp`: feature-activity
- `GachaOpenWishNotify`: feature-gacha
- `GachaSimpleInfoNotify`: feature-gacha
- `GachaWishReq`: feature-gacha
- `GachaWishRsp`: feature-gacha
- `GadgetAutoPickDropInfoNotify`: player-core, game (named)
- `GadgetChainLevelChangeNotify`: player-core, script (named), feature-exploration (named)
- `GadgetChainLevelUpdateNotify`: player-core
- `GadgetGeneralRewardInfoNotify`: world-gadget, script-feature-activity (named)
- `GadgetInteractReq`: game, world-gadget (named)
- `GadgetInteractRsp`: game, world-gadget (named)
- `GadgetStateNotify`: world-gadget
- `GadgetTalkChangeNotify`: world-gadget
- `GalleryBalloonScoreNotify`: world-play
- `GalleryBalloonShootNotify`: world-play
- `GalleryBrokenFloorFallNotify`: world-play
- `GalleryBulletHitNotify`: world-play
- `GalleryFallCatchNotify`: world-play
- `GalleryFallScoreNotify`: world-play
- `GalleryFlowerCatchNotify`: world-play
- `GalleryPreStartNotify`: world-play, script-world-play (named)
- `GalleryStartNotify`: world-play, script-world-play (named)
- `GalleryStopNotify`: world-play, script-world-play (named)
- `GCGApplyInviteBattleNotify`: feature-gcg
- `GCGApplyInviteBattleReq`: feature-gcg
- `GCGApplyInviteBattleRsp`: feature-gcg
- `GCGAskDuelReq`: feature-gcg
- `GCGAskDuelRsp`: game, multi, feature-gcg
- `GCGBackToDuelReq`: feature-gcg
- `GCGBackToDuelRsp`: feature-gcg
- `GCGBasicDataNotify`: feature-gcg
- `GCGBossChallengeUpdateNotify`: feature-gcg
- `GCGDSCardBackUnlockNotify`: feature-gcg
- `GCGDSCardFaceUnlockNotify`: feature-gcg
- `GCGDSCardNumChangeNotify`: feature-gcg
- `GCGDSCardProficiencyNotify`: feature-gcg
- `GCGDSChangeCardBackReq`: feature-gcg
- `GCGDSChangeCardBackRsp`: feature-gcg
- `GCGDSChangeCardFaceReq`: feature-gcg
- `GCGDSChangeCardFaceRsp`: feature-gcg
- `GCGDSChangeCurDeckReq`: feature-gcg
- `GCGDSChangeCurDeckRsp`: feature-gcg
- `GCGDSChangeDeckNameReq`: feature-gcg
- `GCGDSChangeDeckNameRsp`: feature-gcg
- `GCGDSChangeFieldReq`: feature-gcg
- `GCGDSChangeFieldRsp`: feature-gcg
- `GCGDSDataNotify`: feature-gcg
- `GCGDSDeckCodeReq`: feature-gcg
- `GCGDSDeckCodeRsp`: feature-gcg
- `GCGDSDeckSaveReq`: feature-gcg
- `GCGDSDeckSaveRsp`: feature-gcg
- `GCGDSDeckUpdateNotify`: feature-gcg
- `GCGDSDeleteDeckReq`: feature-gcg
- `GCGDSDeleteDeckRsp`: feature-gcg
- `GCGDSFieldUnlockNotify`: feature-gcg
- `GCGDuelPrepareReq`: feature-gcg
- `GCGDuelPrepareRsp`: feature-gcg
- `GCGGameBriefDataNotify`: multi, feature-gcg, game (named)
- `GCGGrowthLevelNotify`: feature-gcg
- `GCGGrowthLevelRewardNotify`: feature-gcg
- `GCGGrowthLevelTakeRewardReq`: feature-gcg
- `GCGGrowthLevelTakeRewardRsp`: feature-gcg
- `GCGHeartBeatNotify`: multi, game (named), feature-gcg (named)
- `GCGInitFinishReq`: feature-gcg
- `GCGInitFinishRsp`: feature-gcg
- `GCGInviteBattleNotify`: feature-gcg
- `GCGInviteGuestBattleReq`: feature-gcg
- `GCGInviteGuestBattleRsp`: feature-gcg
- `GCGLevelChallengeDeleteNotify`: feature-gcg
- `GCGLevelChallengeFinishNotify`: feature-gcg
- `GCGLevelChallengeNotify`: feature-gcg
- `GCGMessagePackNotify`: multi
- `GCGOperationReq`: multi, feature-gcg, game (named)
- `GCGOperationRsp`: feature-gcg, transport (named), multi (named)
- `GCGPVEStartGameReq`: feature-gcg
- `GCGPVEStartGameRsp`: feature-gcg
- `GCGSettleNotify`: feature-gcg
- `GCGSettleOptionReq`: game, feature-gcg
- `GCGSettleOptionRsp`: game, feature-gcg
- `GCGSkillPreviewNotify`: multi
- `GCGStartChallengeByCheckRewardReq`: feature-gcg
- `GCGStartChallengeByCheckRewardRsp`: feature-gcg
- `GCGStartChallengeReq`: feature-gcg
- `GCGStartChallengeRsp`: feature-gcg
- `GCGTavernNpcInfoNotify`: feature-gcg
- `GCGTCInviteReq`: feature-gcg
- `GCGTCInviteRsp`: feature-gcg
- `GCGTCTavernChallengeDataNotify`: feature-gcg
- `GCGTCTavernChallengeUpdateNotify`: feature-gcg
- `GCGTCTavernInfoNotify`: feature-gcg
- `GCGWeekChallengeInfoNotify`: feature-gcg
- `GCGWorldChallengeUnlockNotify`: feature-gcg
- `GearActivityFinishPlayPictureReq`: feature-activity
- `GearActivityFinishPlayPictureRsp`: feature-activity
- `GetActivityInfoReq`: feature-activity
- `GetActivityInfoRsp`: feature-activity
- `GetActivityShopSheetInfoReq`: feature-shop
- `GetActivityShopSheetInfoRsp`: feature-shop
- `GetAllActivatedBargainDataReq`: player-quest
- `GetAllActivatedBargainDataRsp`: player-quest
- `GetAllMailNotify`: feature-mail
- `GetAllMailReq`: feature-mail
- `GetAllMailResultNotify`: feature-mail
- `GetAllMailRsp`: feature-mail
- `GetAllSceneGalleryInfoReq`: world-play
- `GetAllSceneGalleryInfoRsp`: world-play
- `GetAllUnlockNameCardReq`: player-core
- `GetAllUnlockNameCardRsp`: player-core
- `GetAreaExplorePointReq`: feature-exploration
- `GetAreaExplorePointRsp`: feature-exploration
- `GetAuthkeyReq`: feature-gacha
- `GetAuthkeyRsp`: feature-gacha
- `GetAvatarRecommendationReq`: player-core
- `GetAvatarRecommendationRsp`: player-core
- `GetBargainDataReq`: player-quest
- `GetBargainDataRsp`: player-quest
- `GetBattlePassProductReq`: feature-shop, resources (named)
- `GetBattlePassProductRsp`: feature-shop
- `GetBeyondPlayerInfoReq`: feature-social
- `GetBeyondPlayerInfoRsp`: feature-social
- `GetBeyondPlayerSocialInfoReq`: feature-social
- `GetBeyondPlayerSocialInfoRsp`: feature-social
- `GetBlossomBriefInfoListReq`: feature-exploration
- `GetBlossomBriefInfoListRsp`: feature-exploration
- `GetBonusActivityRewardReq`: feature-activity
- `GetBonusActivityRewardRsp`: feature-activity
- `GetChatEmojiCollectionReq`: feature-social
- `GetChatEmojiCollectionRsp`: feature-social
- `GetCityHuntingOfferReq`: feature-exploration
- `GetCityHuntingOfferRsp`: feature-exploration
- `GetCityReputationInfoReq`: feature-exploration
- `GetCityReputationInfoRsp`: feature-exploration
- `GetCityReputationMapInfoReq`: feature-exploration
- `GetCityReputationMapInfoRsp`: feature-exploration
- `GetCompoundDataReq`: feature-craft
- `GetCompoundDataRsp`: feature-craft
- `GetDailyDungeonEntryInfoReq`: game
- `GetDailyDungeonEntryInfoRsp`: game
- `GetDungeonEntryExploreConditionReq`: game
- `GetDungeonEntryExploreConditionRsp`: game
- `GetFriendShowAvatarInfoReq`: feature-social
- `GetFriendShowAvatarInfoRsp`: feature-social
- `GetFurnitureCurModuleArrangeCountReq`: feature-home
- `GetGachaInfoReq`: feature-gacha
- `GetGachaInfoRsp`: feature-gacha
- `GetGameplayRecommendationReq`: player-core
- `GetGameplayRecommendationRsp`: player-core
- `GetHomeExchangeWoodInfoReq`: feature-home
- `GetHomeExchangeWoodInfoRsp`: feature-home
- `GetHomeLevelUpRewardReq`: feature-home
- `GetHomeLevelUpRewardRsp`: feature-home
- `GetHuntingOfferRewardReq`: feature-exploration
- `GetHuntingOfferRewardRsp`: feature-exploration
- `GetHuntingV2OfferReq`: feature-exploration
- `GetHuntingV2OfferRsp`: feature-exploration
- `GetInvestigationMonsterReq`: game, feature-exploration (named)
- `GetInvestigationMonsterRsp`: game, feature-exploration (named)
- `GetMailItemReq`: feature-mail
- `GetMailItemRsp`: feature-mail
- `GetMapAreaReq`: game
- `GetMapAreaRsp`: game
- `GetOnlinePlayerInfoReq`: game
- `GetOnlinePlayerInfoRsp`: game
- `GetOnlinePlayerListReq`: game
- `GetOnlinePlayerListRsp`: game
- `GetParentQuestVideoKeyReq`: player-quest
- `GetParentQuestVideoKeyRsp`: player-quest
- `GetPlayerBlacklistReq`: feature-social
- `GetPlayerBlacklistRsp`: feature-social
- `GetPlayerFriendListReq`: feature-social
- `GetPlayerFriendListRsp`: feature-social
- `GetPlayerHomeCompInfoReq`: feature-home
- `GetPlayerMpModeAvailabilityReq`: game
- `GetPlayerMpModeAvailabilityRsp`: game
- `GetPlayerSocialDetailReq`: feature-social
- `GetPlayerSocialDetailRsp`: feature-social
- `GetPlayerTokenReq`: gate, protobuf-compiler (named)
- `GetPlayerTokenRsp`: gate, crypto (named)
- `GetProfilePictureDataReq`: player-core
- `GetProfilePictureDataRsp`: player-core
- `GetPushTipsRewardReq`: player-watcher
- `GetPushTipsRewardRsp`: player-watcher
- `GetRecentMpPlayerListReq`: feature-social
- `GetRecentMpPlayerListRsp`: feature-social
- `GetReliquaryRecommendationReq`: player-core
- `GetReliquaryRecommendationRsp`: player-core
- `GetSceneAreaReq`: game
- `GetSceneAreaRsp`: game, player-core, feature-exploration
- `GetScenePointReq`: game
- `GetScenePointRsp`: game, player-core, script (named)
- `GetShopmallDataReq`: feature-shop
- `GetShopmallDataRsp`: feature-shop
- `GetShopReq`: feature-shop
- `GetShopRsp`: feature-shop
- `GetSignInRewardReq`: feature-activity
- `GetSignInRewardRsp`: feature-activity
- `GetTribalReputationInfoReq`: feature-exploration
- `GetTribalReputationInfoRsp`: feature-exploration
- `GetUgcReq`: feature-ugc
- `GetUgcRsp`: feature-ugc
- `GetWidgetQuickSlotListReq`: feature-widget
- `GetWidgetQuickSlotListRsp`: feature-widget
- `GetWidgetSlotReq`: feature-widget
- `GetWidgetSlotRsp`: feature-widget
- `GetWorldMpInfoReq`: game
- `GetWorldMpInfoRsp`: game
- `GivingRecordChangeNotify`: player-quest, script-player-quest (named)
- `GivingRecordNotify`: player-quest
- `GravenInnocencePhotoFinishReq`: feature-activity
- `GravenInnocencePhotoFinishRsp`: feature-activity
- `GroupLinkAllNotify`: game, feature-exploration
- `GroupLinkChangeNotify`: feature-exploration, script-feature-exploration (named)
- `GroupLinkDeleteNotify`: feature-exploration, script-feature-exploration (named)
- `GroupLinkMarkUpdateNotify`: feature-exploration, script-feature-exploration (named)
- `GroupSuiteNotify`: world-group
- `GroupUnloadNotify`: world-group
- `GuestPostEnterSceneNotify`: world-scene
- `HideAndSeekPlayerReadyNotify`: world-play
- `HideAndSeekPlayerSetAvatarNotify`: world-play
- `HideAndSeekSelectAvatarReq`: game
- `HideAndSeekSelectSkillReq`: game, feature-activity (named)
- `HideAndSeekSelectSkillRsp`: game
- `HideAndSeekSetReadyReq`: game
- `HitTreeNotify`: game
- `HomeAllUnlockedBgmIdListNotify`: feature-home
- `HomeAvatarAllFinishRewardNotify`: feature-home
- `HomeAvatarCostumeChangeNotify`: world-home, game (named)
- `HomeAvatarRewardEventGetReq`: feature-home
- `HomeAvatarRewardEventGetRsp`: feature-home
- `HomeAvatarRewardEventNotify`: game, feature-home
- `HomeAvatarSummonAllEventNotify`: world-home
- `HomeAvatarSummonEventReq`: world-home
- `HomeAvatarSummonEventRsp`: world-home
- `HomeAvatarSummonFinishReq`: world-home
- `HomeAvatarSummonFinishRsp`: world-home
- `HomeAvatarTalkFinishInfoNotify`: feature-home
- `HomeAvatarTalkReq`: feature-home
- `HomeAvatarTalkRsp`: feature-home
- `HomeBasicInfoNotify`: game, world-home
- `HomeBlueprintInfoNotify`: feature-home
- `HomeChangeBgmNotify`: world-home
- `HomeChangeBgmReq`: world-home
- `HomeChangeBgmRsp`: world-home
- `HomeChangeEditModeReq`: world-home
- `HomeChangeEditModeRsp`: world-home
- `HomeChangeModuleReq`: game
- `HomeChangeModuleRsp`: game
- `HomeChooseModuleReq`: feature-home
- `HomeChooseModuleRsp`: feature-home
- `HomeClearGroupRecordReq`: world-home
- `HomeClearGroupRecordRsp`: world-home
- `HomeComfortInfoNotify`: game, world-home, feature-home
- `HomeCreateBlueprintReq`: feature-home
- `HomeCreateBlueprintRsp`: feature-home
- `HomeCustomFurnitureInfoNotify`: game, world-home
- `HomeDeleteBlueprintReq`: feature-home
- `HomeDeleteBlueprintRsp`: feature-home
- `HomeEditCustomFurnitureReq`: game, world-home (named)
- `HomeEditCustomFurnitureRsp`: game
- `HomeEnterEditModeFinishReq`: world-home
- `HomeEnterEditModeFinishRsp`: world-home
- `HomeExchangeWoodReq`: feature-home
- `HomeExchangeWoodRsp`: feature-home
- `HomeFishFarmingInfoNotify`: world-home
- `HomeGetArrangementInfoReq`: world-home
- `HomeGetArrangementInfoRsp`: world-home
- `HomeGetBasicInfoReq`: world-home
- `HomeGetBlueprintSlotInfoReq`: feature-home
- `HomeGetBlueprintSlotInfoRsp`: feature-home
- `HomeGetGroupRecordReq`: world-home
- `HomeGetGroupRecordRsp`: world-home
- `HomeGetOnlineStatusReq`: world-home
- `HomeGetOnlineStatusRsp`: world-home
- `HomeKickPlayerReq`: world-home
- `HomeKickPlayerRsp`: world-home
- `HomeLimitedShopBuyGoodsReq`: game
- `HomeLimitedShopBuyGoodsRsp`: game
- `HomeLimitedShopGoodsListReq`: game
- `HomeLimitedShopGoodsListRsp`: game
- `HomeLimitedShopInfoChangeNotify`: world-home
- `HomeMarkPointNotify`: world-home, feature-home, game (named)
- `HomeModuleSeenReq`: feature-home
- `HomeModuleSeenRsp`: feature-home
- `HomeModuleUnlockNotify`: feature-home
- `HomeNewUnlockedBgmIdListNotify`: feature-home
- `HomePictureFrameInfoNotify`: game, world-home
- `HomePlantFieldNotify`: game, world-home
- `HomePlantInfoNotify`: game, world-home
- `HomePlantInfoRsp`: world-home (named)
- `HomePlantSeedReq`: game, world-home (named), feature-home (named)
- `HomePlantSeedRsp`: game
- `HomePlantWeedReq`: world-home
- `HomePlantWeedRsp`: world-home
- `HomePreChangeEditModeNotify`: world-home
- `HomePreviewBlueprintReq`: game, feature-home
- `HomePreviewBlueprintRsp`: feature-home
- `HomeResourceNotify`: feature-home
- `HomeResourceTakeFetterExpReq`: feature-home
- `HomeResourceTakeFetterExpRsp`: feature-home
- `HomeResourceTakeHomeCoinReq`: feature-home
- `HomeResourceTakeHomeCoinRsp`: feature-home
- `HomeSaveArrangementNoChangeReq`: world-home
- `HomeSaveArrangementNoChangeRsp`: world-home
- `HomeSceneInitFinishReq`: game
- `HomeSceneInitFinishRsp`: game
- `HomeSceneJumpReq`: world-home
- `HomeSceneJumpRsp`: world-home
- `HomeScenePointFishFarmingInfoNotify`: world-home
- `HomeSearchBlueprintReq`: feature-home
- `HomeSearchBlueprintRsp`: feature-home
- `HomeSetBlueprintFriendOptionReq`: feature-home
- `HomeSetBlueprintFriendOptionRsp`: feature-home
- `HomeSetBlueprintSlotOptionReq`: feature-home
- `HomeSetBlueprintSlotOptionRsp`: feature-home
- `HomeTransferReq`: world-home
- `HomeTransferRsp`: world-home
- `HomeUpdateArrangementInfoReq`: game, world-home (named)
- `HomeUpdateArrangementInfoRsp`: game
- `HomeUpdateFishFarmingInfoReq`: game, world-home (named)
- `HomeUpdateFishFarmingInfoRsp`: game
- `HomeUpdatePictureFrameInfoReq`: world-home
- `HomeUpdatePictureFrameInfoRsp`: world-home
- `HomeUpdateScenePointFishFarmingInfoReq`: game, world-home (named)
- `HomeUpdateScenePointFishFarmingInfoRsp`: game
- `HostPlayerNotify`: world-scene
- `HuntingFailNotify`: feature-exploration
- `HuntingGiveUpReq`: feature-exploration
- `HuntingGiveUpRsp`: feature-exploration
- `HuntingOngoingNotify`: feature-exploration
- `HuntingRevealClueNotify`: feature-exploration
- `HuntingRevealFinalNotify`: feature-exploration
- `HuntingStartNotify`: feature-exploration
- `HuntingSuccessNotify`: feature-exploration
- `HuntingV2GiveUpReq`: feature-exploration
- `HuntingV2GiveUpRsp`: feature-exploration
- `InBattleMechanicusBuildingPointsNotify`: world-play (named)
- `InteractDailyDungeonInfoNotify`: game
- `InterpretInferenceWordReq`: player-quest
- `InterpretInferenceWordRsp`: player-quest
- `InterruptGalleryReq`: world-play
- `InterruptGalleryRsp`: world-play
- `InvestigationMonsterUpdateNotify`: game, feature-exploration (named)
- `ItemAddHintNotify`: game, player-core, player-quest (named), feature-exploration (named), feature-craft (named)
- `ItemCdGroupTimeNotify`: player-core
- `ItemGivingReq`: player-quest, script-player-quest (named)
- `ItemGivingRsp`: player-quest
- `ItemRenameAvatarReq`: player-core
- `ItemRenameAvatarRsp`: player-core
- `JoinHomeWorldFailNotify`: game
- `JoinPlayerFailNotify`: game
- `JoinPlayerSceneReq`: game
- `JoinPlayerSceneRsp`: game
- `LanternRiteDoFireworksReformReq`: feature-activity
- `LanternRiteDoFireworksReformRsp`: feature-activity
- `LaunchFireworksReq`: feature-widget
- `LaunchFireworksRsp`: feature-widget
- `LevelTagDataNotify`: world-scene, script (named)
- `LevelupCityReq`: feature-exploration
- `LevelupCityRsp`: feature-exploration
- `LifeStateChangeNotify`: world-gadget, world-combat, game (named), world-home (named)
- `LuaEnvironmentEffectNotify`: script
- `LuaSetOptionNotify`: script
- `LunaRiteSacrificeReq`: script-feature-activity (named)
- `MailChangeNotify`: game, feature-mail
- `MainCoopFailNotify`: player-quest
- `MainCoopUpdateNotify`: player-quest
- `MapAreaChangeNotify`: player-core
- `MarkMapReq`: player-core
- `MarkMapRsp`: player-core
- `MarkNewNotify`: feature-craft
- `MarkTargetInvestigationMonsterNotify`: feature-exploration
- `MassiveEntityElementOpBatchNotify`: world-combat
- `MaterialDeleteReturnNotify`: player-core
- `McoinExchangeHcoinReq`: player-core
- `McoinExchangeHcoinRsp`: player-core
- `MetNpcIdListNotify`: player-quest
- `MiscRenameDataNotify`: player-quest
- `MistTrialDunegonFailNotify`: script-feature-activity
- `MistTrialFloorLevelNotify`: script-feature-activity
- `MistTrialSelectAvatarAndEnterDungeonReq`: game, feature-activity, script-world-play (named)
- `MistTrialSelectAvatarAndEnterDungeonRsp`: game
- `MistTrialSettleNotify`: feature-activity
- `MonsterAlertChangeNotify`: world-gadget
- `MonsterForceAlertNotify`: world-gadget, script-world-gadget (named)
- `MonsterPointArrayRouteUpdateNotify`: world-gadget
- `MonsterSummonTagNotify`: world-gadget
- `MpPlayGuestReplyInviteReq`: feature-match
- `MpPlayGuestReplyInviteRsp`: feature-match
- `MpPlayGuestReplyNotify`: feature-match
- `MpPlayInviteResultNotify`: feature-match
- `MpPlayOwnerCheckReq`: feature-match
- `MpPlayOwnerCheckRsp`: feature-match
- `MpPlayOwnerStartInviteReq`: feature-match
- `MpPlayOwnerStartInviteRsp`: feature-match
- `MultistagePlayEndNotify`: world-play, script-world-play (named)
- `MultistagePlayInfoNotify`: world-play, script-world-play (named)
- `MultistagePlayStageEndNotify`: world-play, script-world-play (named)
- `NormalUidOpNotify`: script
- `NpcTalkReq`: player-quest
- `NpcTalkRsp`: player-quest
- `OfferingInteractReq`: feature-exploration
- `OfferingInteractRsp`: feature-exploration
- `OneoffGatherPointDetectorDataNotify`: feature-widget
- `OpenBlossomCircleCampGuideNotify`: feature-exploration
- `OpenStateChangeNotify`: player-core, player-quest (named)
- `OpenStateUpdateNotify`: player-core
- `OrderFinishNotify`: feature-shop
- `OtherPlayerEnterHomeNotify`: world-home
- `ParentQuestInferenceDataNotify`: player-quest
- `PathfindingEnterSceneReq`: game
- `PathfindingEnterSceneRsp`: game
- `PathfindingLeaveSceneReq`: game
- `PathfindingLeaveSceneRsp`: game
- `PerformOperationNotify`: script
- `PersonalLineAllDataReq`: player-quest
- `PersonalLineAllDataRsp`: player-quest
- `PersonalLineNewUnlockNotify`: player-quest
- `PersonalSceneJumpReq`: game
- `PersonalSceneJumpRsp`: game
- `PingReq`: game, gate, ecs (named), transport (named), protobuf-compiler (named), node (named)
- `PingRsp`: game, ecs (named), gate (named), protobuf-compiler (named), node (named), transport (named)
- `PlatformChangeRouteNotify`: world-gadget
- `PlatformStartRouteNotify`: world-gadget
- `PlatformStopRouteNotify`: world-gadget
- `PlayerApplyCreateBlueprintResultReq`: feature-home
- `PlayerApplyCreateBlueprintResultRsp`: feature-home
- `PlayerApplyEnterHomeNotify`: game
- `PlayerApplyEnterHomeResultNotify`: game
- `PlayerApplyEnterHomeResultReq`: game
- `PlayerApplyEnterHomeResultRsp`: game
- `PlayerApplyEnterMpNotify`: game
- `PlayerApplyEnterMpReq`: game
- `PlayerApplyEnterMpResultNotify`: game
- `PlayerApplyEnterMpResultReq`: game
- `PlayerApplyEnterMpResultRsp`: game
- `PlayerApplyEnterMpRsp`: game
- `PlayerCancelMatchReq`: feature-match
- `PlayerCancelMatchRsp`: feature-match
- `PlayerChatCDNotify`: game
- `PlayerChatNotify`: game
- `PlayerChatReq`: game
- `PlayerChatRsp`: game
- `PlayerCompoundMaterialBoostReq`: feature-craft
- `PlayerCompoundMaterialBoostRsp`: feature-craft
- `PlayerCompoundMaterialReq`: feature-craft
- `PlayerCompoundMaterialRsp`: feature-craft
- `PlayerConfirmMatchReq`: feature-match
- `PlayerConfirmMatchRsp`: feature-match
- `PlayerCookArgsReq`: feature-craft
- `PlayerCookArgsRsp`: feature-craft
- `PlayerCookReq`: feature-craft
- `PlayerCookRsp`: feature-craft
- `PlayerDataNotify`: player-core, game (named)
- `PlayerDeathZoneNotify`: game
- `PlayerEnterDungeonReq`: game
- `PlayerEnterDungeonRsp`: game
- `PlayerEnterSceneInfoNotify`: world-scene
- `PlayerEnterSceneNotify`: world-scene, game (named), world-dungeon (named)
- `PlayerEyePointStateNotify`: world-scene, script (named)
- `PlayerFishingDataNotify`: feature-exploration
- `PlayerForceExitReq`: game
- `PlayerForceExitRsp`: game
- `PlayerGameTimeByLuaNotify`: world-scene, script (named)
- `PlayerGameTimeNotify`: world-scene
- `PlayerGCGMatchConfirmNotify`: feature-match
- `PlayerGCGMatchDismissNotify`: feature-match
- `PlayerGeneralMatchConfirmNotify`: feature-match
- `PlayerGeneralMatchDismissNotify`: feature-match
- `PlayerGetForceQuitBanInfoReq`: feature-match
- `PlayerGetForceQuitBanInfoRsp`: feature-match
- `PlayerHomeCompInfoNotify`: feature-home, game (named)
- `PlayerInvestigationAllInfoNotify`: feature-exploration
- `PlayerInvestigationNotify`: feature-exploration
- `PlayerInvestigationTargetNotify`: feature-exploration
- `PlayerLevelRewardUpdateNotify`: player-core
- `PlayerLoginReq`: game, gate
- `PlayerLoginRsp`: game, gate, player-core (named), transport (named)
- `PlayerLogoutReq`: game
- `PlayerMatchAgreedResultNotify`: game, feature-match
- `PlayerMatchInfoNotify`: feature-match
- `PlayerMatchStopNotify`: feature-match
- `PlayerMatchSuccNotify`: feature-match
- `PlayerNicknameAuditDataNotify`: player-core
- `PlayerNicknameNotify`: player-core, game (named)
- `PlayerOfferingDataNotify`: feature-exploration
- `PlayerOfferingReq`: feature-exploration
- `PlayerOfferingRsp`: feature-exploration
- `PlayerPreEnterMpNotify`: game
- `PlayerPropChangeReasonNotify`: player-core
- `PlayerPropNotify`: game, player-core, world-combat, player-quest (named)
- `PlayerQuitDungeonReq`: world-dungeon
- `PlayerQuitDungeonRsp`: world-dungeon
- `PlayerQuitFromHomeNotify`: game, world-home
- `PlayerQuitFromMpNotify`: game
- `PlayerRechargeDataNotify`: feature-shop
- `PlayerReportReq`: feature-social
- `PlayerReportRsp`: feature-social
- `PlayerRoutineDataNotify`: feature-exploration
- `PlayerSetLanguageReq`: game
- `PlayerSetLanguageRsp`: game
- `PlayerSetPauseReq`: player-core, gate (named)
- `PlayerSetPauseRsp`: player-core
- `PlayerSignatureAuditDataNotify`: player-core
- `PlayerSignatureNotify`: player-core
- `PlayerStartMatchReq`: feature-match
- `PlayerStartMatchRsp`: feature-match
- `PlayerStoreNotify`: player-core, game (named)
- `PlayerTimeNotify`: player-core, game (named), ecs (named)
- `PlayerWorldSceneInfoListNotify`: game, world-scene
- `PostEnterSceneReq`: world-scene, game (named), gate (named), script-feature-exploration (named), script-world-play (named), world-dungeon (named), world-play (named)
- `PostEnterSceneRsp`: world-scene, game (named), world-dungeon (named), world-play (named)
- `PrivateChatNotify`: game, feature-social
- `PrivateChatReq`: feature-social
- `PrivateChatRsp`: feature-social
- `ProudSkillChangeNotify`: player-core
- `ProudSkillExtraLevelNotify`: player-core
- `PullPrivateChatReq`: feature-social
- `PullPrivateChatRsp`: feature-social
- `PullRecentChatReq`: feature-social
- `PullRecentChatRsp`: feature-social
- `PushTipsAllDataNotify`: player-watcher
- `PushTipsChangeNotify`: player-watcher
- `PushTipsReadFinishReq`: player-watcher
- `PushTipsReadFinishRsp`: player-watcher
- `QueryCodexMonsterBeKilledNumReq`: feature-achievement
- `QueryCodexMonsterBeKilledNumRsp`: feature-achievement
- `QueryPathReq`: game
- `QueryPathRsp`: game
- `QuestCheckDataNotify`: player-quest
- `QuestCheckReq`: player-quest
- `QuestCheckRsp`: player-quest
- `QuestCreateEntityReq`: game
- `QuestCreateEntityRsp`: game
- `QuestDelNotify`: player-quest
- `QuestDestroyEntityReq`: game
- `QuestDestroyEntityRsp`: game
- `QuestDestroyNpcReq`: game
- `QuestDestroyNpcRsp`: game
- `QuestGlobalVarNotify`: player-quest
- `QuestListNotify`: player-quest
- `QuestListUpdateNotify`: player-quest
- `QuestProgressUpdateNotify`: player-quest
- `QuestRenameAvatarReq`: player-quest
- `QuestRenameAvatarRsp`: player-quest
- `QuestRenameMiscReq`: player-quest
- `QuestRenameMiscRsp`: player-quest
- `QuestTransmitReq`: game
- `QuestTransmitRsp`: game
- `QuestUpdateQuestTimeVarNotify`: player-quest
- `QuestUpdateQuestVarNotify`: player-quest
- `QuestUpdateQuestVarReq`: player-quest
- `QuestUpdateQuestVarRsp`: player-quest
- `QuickUseWidgetReq`: game, feature-widget, script-feature-widget (named)
- `QuickUseWidgetRsp`: game, feature-widget (named)
- `ReadMailNotify`: feature-mail
- `ReadPrivateChatReq`: feature-social
- `ReadPrivateChatRsp`: feature-social
- `ReceivedTrialAvatarActivityRewardReq`: feature-activity
- `ReceivedTrialAvatarActivityRewardRsp`: feature-activity
- `RechargeReq`: feature-shop
- `RechargeRsp`: feature-shop
- `RedeemLegendaryKeyReq`: player-quest
- `RedeemLegendaryKeyRsp`: player-quest
- `ReformFireworksReq`: feature-widget
- `ReformFireworksRsp`: feature-widget
- `RegionSearchNotify`: script-feature-exploration
- `ReliquaryPendingDataNotify`: player-core
- `ReliquaryUpgradeReq`: game, player-core
- `ReliquaryUpgradeRsp`: game, player-core
- `RemoveBlacklistReq`: feature-social
- `RemoveBlacklistRsp`: feature-social
- `RemoveRandTaskInfoNotify`: game
- `ResinChangeNotify`: player-core, game (named)
- `RogueSwitchAvatarReq`: feature-activity
- `RogueSwitchAvatarRsp`: feature-activity
- `SalesmanTakeRewardReq`: feature-activity
- `SalesmanTakeRewardRsp`: feature-activity
- `SaveMainCoopReq`: player-quest
- `SaveMainCoopRsp`: player-quest
- `SaveUgcReq`: feature-ugc
- `SaveUgcRsp`: feature-ugc
- `SceneAreaUnlockNotify`: player-core
- `SceneAreaWeatherNotify`: world-scene, script (named), world-ability (named)
- `SceneAvatarStaminaStepReq`: world-combat
- `SceneAvatarStaminaStepRsp`: world-combat
- `SceneDataNotify`: world-scene
- `SceneEntityAppearNotify`: world-scene, world-group (named), world-gadget (named), game (named)
- `SceneEntityDisappearNotify`: world-scene, world-gadget (named), game (named), world-home (named)
- `SceneEntityDrownReq`: world-combat, game (named)
- `SceneEntityDrownRsp`: world-combat, game (named)
- `SceneEntityMoveNotify`: world-scene
- `SceneForceLockNotify`: world-scene, script (named), world-dungeon (named)
- `SceneForceUnlockNotify`: world-scene, script (named)
- `SceneGalleryInfoNotify`: world-play, script-world-play (named)
- `SceneInitFinishReq`: gate, world-scene, game (named), script-feature-exploration (named), script-world-play (named), world-dungeon (named), world-play (named)
- `SceneInitFinishRsp`: world-scene, game (named), world-dungeon (named), world-play (named)
- `SceneKickPlayerNotify`: game
- `SceneKickPlayerReq`: game
- `SceneKickPlayerRsp`: game
- `SceneOwnerGadgetChainLevelNotify`: player-core
- `ScenePlayerBackgroundAvatarRefreshNotify`: world-scene
- `ScenePlayerInfoNotify`: world-scene
- `ScenePlayerLocationNotify`: world-scene, world-gadget
- `ScenePlayerSoundNotify`: script
- `ScenePlayInfoListNotify`: feature-match
- `ScenePointUnlockNotify`: player-core, player-quest (named), script (named)
- `SceneTeamUpdateNotify`: world-scene, game (named), world-ability (named)
- `SceneTimeNotify`: world-scene
- `SceneTransToPointReq`: game, player-quest (named)
- `SceneTransToPointRsp`: game
- `SceneWeatherForcastReq`: world-scene
- `SceneWeatherForcastRsp`: world-scene
- `SeaLampContributeItemReq`: feature-activity
- `SeaLampContributeItemRsp`: feature-activity
- `SeaLampTakeContributionRewardReq`: feature-activity
- `SeaLampTakeContributionRewardRsp`: feature-activity
- `SeaLampTakePhaseRewardReq`: feature-activity
- `SeaLampTakePhaseRewardRsp`: feature-activity
- `SealBattleBeginNotify`: world-play, script-world-play (named)
- `SealBattleEndNotify`: world-play, script-world-play (named)
- `SealBattleProgressNotify`: world-play, script-world-play (named)
- `SelectAsterMidDifficultyReq`: feature-activity
- `SelectAsterMidDifficultyRsp`: feature-activity
- `SelectEffigyChallengeConditionReq`: feature-activity
- `SelectEffigyChallengeConditionRsp`: feature-activity
- `SelectWorktopOptionReq`: world-gadget
- `SelectWorktopOptionRsp`: world-gadget
- `ServerAnnounceNotify`: game
- `ServerBuffChangeNotify`: world-combat
- `ServerCombatEndNotify`: world-dungeon, game (named)
- `ServerCondMeetQuestListUpdateNotify`: player-quest
- `ServerDisconnectClientNotify`: gate
- `ServerGlobalValueChangeNotify`: world-ability, script-world-ability (named), script-world-gadget (named), world-group (named)
- `ServerTimeNotify`: player-core, world-scene, game (named), ecs (named)
- `ServerUpdateGlobalValueNotify`: world-ability, script-world-ability (named)
- `SetBattlePassViewedReq`: feature-shop
- `SetBattlePassViewedRsp`: feature-shop
- `SetChatEmojiCollectionReq`: feature-social
- `SetChatEmojiCollectionRsp`: feature-social
- `SetCodexPushtipsReadReq`: feature-achievement
- `SetCodexPushtipsReadRsp`: feature-achievement
- `SetCoopChapterViewedReq`: player-quest
- `SetCoopChapterViewedRsp`: player-quest
- `SetEntityClientDataNotify`: game (named)
- `SetEquipLockStateBatchReq`: game
- `SetEquipLockStateBatchRsp`: game
- `SetEquipLockStateReq`: game
- `SetEquipLockStateRsp`: game
- `SetFriendEnterHomeOptionReq`: feature-home
- `SetFriendEnterHomeOptionRsp`: feature-home
- `SetFriendRemarkNameReq`: feature-social
- `SetFriendRemarkNameRsp`: feature-social
- `SetIsAutoUnlockSpecificEquipReq`: player-core
- `SetIsAutoUnlockSpecificEquipRsp`: player-core
- `SetNameCardReq`: player-core
- `SetNameCardRsp`: player-core
- `SetOpenStateReq`: player-core
- `SetOpenStateRsp`: player-core
- `SetPlayerBirthdayReq`: player-core
- `SetPlayerBirthdayRsp`: player-core
- `SetPlayerBornDataReq`: game
- `SetPlayerBornDataRsp`: game
- `SetPlayerHeadImageReq`: player-core
- `SetPlayerHeadImageRsp`: player-core
- `SetPlayerNameReq`: player-core
- `SetPlayerNameRsp`: player-core
- `SetPlayerPropReq`: player-core
- `SetPlayerPropRsp`: player-core
- `SetPlayerSignatureReq`: player-core
- `SetPlayerSignatureRsp`: player-core
- `SetUpAvatarTeamReq`: game
- `SetUpAvatarTeamRsp`: game
- `SetUpLunchBoxWidgetReq`: feature-widget
- `SetUpLunchBoxWidgetRsp`: feature-widget
- `SetWidgetQuickSlotListReq`: feature-widget
- `SetWidgetQuickSlotListRsp`: feature-widget
- `SetWidgetSlotReq`: feature-widget
- `SetWidgetSlotRsp`: feature-widget
- `ShowClientGuideNotify`: script
- `ShowClientTutorialNotify`: script
- `ShowCommonTipsNotify`: script
- `ShowMessageNotify`: player-quest, feature-exploration
- `ShowTemplateReminderNotify`: script
- `SignInInfoReq`: feature-activity
- `SignInInfoRsp`: feature-activity
- `SkyCrystalDetectorDataUpdateNotify`: feature-widget
- `SpiceActivityFinishMakeSpiceReq`: feature-activity
- `SpiceActivityFinishMakeSpiceRsp`: feature-activity
- `StartArenaChallengeLevelReq`: feature-activity
- `StartArenaChallengeLevelRsp`: feature-activity
- `StartBuoyantCombatGalleryReq`: feature-activity
- `StartBuoyantCombatGalleryRsp`: feature-activity
- `StartCoopPointReq`: player-quest
- `StartCoopPointRsp`: player-quest
- `StartEffigyChallengeReq`: game, feature-activity (named)
- `StartEffigyChallengeRsp`: game
- `StartFishingReq`: game
- `StartFishingRsp`: game
- `StartRogueDiaryPlayReq`: feature-activity
- `StartRogueDiaryPlayRsp`: feature-activity
- `StoreItemChangeNotify`: game, player-core, player-quest (named), feature-gacha (named)
- `StoreItemDelNotify`: player-core, player-quest (named)
- `StoreWeightLimitNotify`: player-core
- `SubmitInferenceWordReq`: player-quest
- `SubmitInferenceWordRsp`: player-quest
- `SumoSwitchTeamReq`: feature-activity
- `SumoSwitchTeamRsp`: feature-activity
- `SyncScenePlayTeamEntityNotify`: world-scene
- `SyncTeamEntityNotify`: world-scene
- `TakeAchievementGoalRewardReq`: feature-achievement
- `TakeAchievementGoalRewardRsp`: feature-achievement
- `TakeAchievementRewardReq`: feature-achievement
- `TakeAchievementRewardRsp`: feature-achievement
- `TakeAllForgeOutputReq`: feature-craft
- `TakeAllForgeOutputRsp`: feature-craft
- `TakeBackGivingItemReq`: player-quest
- `TakeBackGivingItemRsp`: player-quest
- `TakeBattlePassMissionPointReq`: feature-shop
- `TakeBattlePassMissionPointRsp`: feature-shop
- `TakeBattlePassRewardReq`: feature-shop
- `TakeBattlePassRewardRsp`: feature-shop
- `TakeCityReputationExploreRewardReq`: feature-exploration
- `TakeCityReputationExploreRewardRsp`: feature-exploration
- `TakeCityReputationLevelRewardReq`: feature-exploration
- `TakeCityReputationLevelRewardRsp`: feature-exploration
- `TakeCityReputationParentQuestReq`: feature-exploration
- `TakeCityReputationParentQuestRsp`: feature-exploration
- `TakeCompoundOutputReq`: feature-craft
- `TakeCompoundOutputRsp`: feature-craft
- `TakeCoopRewardReq`: player-quest
- `TakeCoopRewardRsp`: player-quest
- `TakeDailyTaskScoreRewardReq`: player-quest
- `TakeDailyTaskScoreRewardRsp`: player-quest
- `TakeEffigyFirstPassRewardReq`: feature-activity
- `TakeEffigyFirstPassRewardRsp`: feature-activity
- `TakeFurnitureMakeAllReq`: feature-home
- `TakeFurnitureMakeAllRsp`: feature-home
- `TakeFurnitureMakeReq`: feature-home
- `TakeFurnitureMakeRsp`: feature-home
- `TakeHuntingOfferReq`: feature-exploration
- `TakeHuntingOfferRsp`: feature-exploration
- `TakeHuntingV2OfferReq`: feature-exploration
- `TakeHuntingV2OfferRsp`: feature-exploration
- `TakeInvestigationRewardReq`: feature-exploration
- `TakeInvestigationRewardRsp`: feature-exploration
- `TakeInvestigationTargetRewardReq`: feature-exploration
- `TakeInvestigationTargetRewardRsp`: feature-exploration
- `TakeMaterialDeleteReturnReq`: player-core
- `TakeMaterialDeleteReturnRsp`: player-core
- `TakeoffEquipReq`: game
- `TakeoffEquipRsp`: game
- `TakeOfferingLevelRewardReq`: feature-exploration
- `TakeOfferingLevelRewardRsp`: feature-exploration
- `TakePlayerLevelRewardReq`: player-core
- `TakePlayerLevelRewardRsp`: player-core
- `TakeResinCardDailyRewardReq`: feature-shop
- `TakeResinCardDailyRewardRsp`: feature-shop
- `TakeTribalReputationExploreRewardReq`: feature-exploration
- `TakeTribalReputationExploreRewardRsp`: feature-exploration
- `TakeTribalReputationLevelRewardReq`: feature-exploration
- `TakeTribalReputationLevelRewardRsp`: feature-exploration
- `TakeTribalReputationParentQuestReq`: feature-exploration
- `TakeTribalReputationParentQuestRsp`: feature-exploration
- `TaskVarNotify`: player-quest
- `TeamMoonPhaseChangeNotify`: player-core
- `TeamResonanceChangeNotify`: world-scene (named)
- `ToTheMoonEnterSceneReq`: game
- `ToTheMoonEnterSceneRsp`: game
- `ToTheMoonLeaveSceneReq`: game
- `ToTheMoonLeaveSceneRsp`: game
- `ToTheMoonQueryPathReq`: game
- `ToTheMoonQueryPathRsp`: game
- `TowerAllDataReq`: feature-tower
- `TowerAllDataRsp`: feature-tower
- `TowerBriefDataNotify`: feature-tower
- `TowerBuffSelectReq`: feature-tower
- `TowerBuffSelectRsp`: feature-tower
- `TowerCurLevelRecordChangeNotify`: feature-tower
- `TowerEnterLevelReq`: game
- `TowerEnterLevelRsp`: game, feature-tower
- `TowerFloorRecordChangeNotify`: feature-tower
- `TowerGetFloorStarRewardReq`: feature-tower
- `TowerGetFloorStarRewardRsp`: feature-tower
- `TowerLevelEndNotify`: game, feature-tower
- `TowerLevelStarCondNotify`: world-dungeon
- `TowerMiddleLevelChangeTeamNotify`: world-dungeon
- `TowerRecordHandbookReq`: feature-tower
- `TowerRecordHandbookRsp`: feature-tower
- `TowerSurrenderReq`: feature-tower
- `TowerSurrenderRsp`: feature-tower
- `TowerTeamSelectReq`: feature-tower
- `TowerTeamSelectRsp`: feature-tower
- `TreasureMapBonusChallengeNotify`: feature-activity (named)
- `TreasureMapDetectorDataNotify`: game, feature-activity
- `TreasureSeelieCollectOrbsNotify`: script-feature-activity (named)
- `TribalChapterDataNotify`: player-quest
- `TribalChapterUpdateNotify`: player-quest
- `TribalReputationDataNotify`: feature-exploration
- `TribalReputationExpNotify`: feature-exploration
- `TriggerCreateGadgetToEquipPartNotify`: world-gadget
- `TriggerRoguelikeRuneReq`: feature-activity
- `TriggerRoguelikeRuneRsp`: feature-activity
- `TryEnterHomeReq`: feature-home, game (named)
- `TryEnterHomeRsp`: game, feature-home
- `UgcDungeonCandidateTeamCreateReq`: feature-ugc
- `UgcDungeonCandidateTeamCreateRsp`: feature-ugc
- `UgcDungeonOpStarredDungeonReq`: feature-ugc
- `UgcDungeonOpStarredDungeonRsp`: feature-ugc
- `UgcDungeonOpStarredRoomReq`: feature-ugc
- `UgcDungeonOpStarredRoomRsp`: feature-ugc
- `UgcDungeonStarredDungeonAndRoomNotify`: feature-ugc
- `UgcNotify`: feature-ugc
- `UgcPlayerBuyItemInShopReq`: feature-ugc
- `UgcPlayerBuyItemInShopRsp`: feature-ugc
- `UnfreezeGroupLimitNotify`: player-core, script (named)
- `UnionCmdNotify`: gate
- `UnlockAvatarTalentReq`: player-core
- `UnlockAvatarTalentRsp`: player-core
- `UnlockCoopChapterReq`: player-quest
- `UnlockCoopChapterRsp`: player-quest
- `UnlockedFurnitureFormulaDataNotify`: feature-home
- `UnlockedFurnitureSuiteDataNotify`: feature-home
- `UnlockNameCardNotify`: player-core
- `UnlockPersonalLineReq`: player-quest
- `UnlockPersonalLineRsp`: player-quest
- `UnlockTransPointReq`: game, resources (named), world-scene (named)
- `UnlockTransPointRsp`: game
- `UpdatePlayerShowAvatarListReq`: feature-social
- `UpdatePlayerShowAvatarListRsp`: feature-social
- `UpdatePlayerShowNameCardListReq`: feature-social
- `UpdatePlayerShowNameCardListRsp`: feature-social
- `UpdateSalvageBundleMarkReq`: feature-activity
- `UpdateSalvageBundleMarkRsp`: feature-activity
- `UpgradeRoguelikeShikigamiReq`: feature-activity
- `UpgradeRoguelikeShikigamiRsp`: feature-activity
- `UseItemReq`: game, player-core (named), resources (named)
- `UseItemRsp`: game
- `UseWidgetCreateGadgetReq`: game
- `UseWidgetCreateGadgetRsp`: game
- `VehicleInteractReq`: world-gadget
- `VehicleInteractRsp`: world-gadget
- `VehicleStaminaNotify`: world-gadget
- `ViewCodexReq`: feature-achievement
- `ViewCodexRsp`: feature-achievement
- `VintageMarketDeliverItemReq`: feature-activity
- `VintageMarketDeliverItemRsp`: feature-activity
- `VintageMarketFinishStorePlayReq`: feature-activity
- `VintageMarketFinishStorePlayRsp`: feature-activity
- `VintageMarketStartStorePlayReq`: feature-activity
- `VintageMarketStartStorePlayRsp`: feature-activity
- `VintageMarketStoreChooseStrategyReq`: feature-activity
- `VintageMarketStoreChooseStrategyRsp`: feature-activity
- `VintageMarketStoreUnlockSlotReq`: feature-activity
- `VintageMarketStoreUnlockSlotRsp`: feature-activity
- `VintageMarketStoreViewStrategyReq`: feature-activity
- `VintageMarketStoreViewStrategyRsp`: feature-activity
- `VintagePresentFinishNotify`: feature-activity (named)
- `WatcherAllDataNotify`: player-watcher
- `WatcherChangeNotify`: player-watcher
- `WatcherEventNotify`: player-watcher
- `WatcherEventStageNotify`: player-watcher
- `WatcherEventTypeNotify`: player-watcher
- `WeaponAwakenReq`: game, player-core
- `WeaponAwakenRsp`: game, player-core
- `WeaponPromoteReq`: game, player-core
- `WeaponPromoteRsp`: game, player-core
- `WeaponUpgradeReq`: game, player-core
- `WeaponUpgradeRsp`: game, player-core
- `WearEquipReq`: game
- `WearEquipRsp`: game
- `WidgetCaptureAnimalReq`: game
- `WidgetCaptureAnimalRsp`: game
- `WidgetCoolDownNotify`: game, feature-widget, script-feature-widget (named)
- `WidgetDoBagReq`: game, feature-widget
- `WidgetDoBagRsp`: game
- `WidgetGadgetAllDataNotify`: game
- `WidgetGadgetDataNotify`: game
- `WidgetGadgetDestroyNotify`: game
- `WidgetQuickHitTreeReq`: game, resources (named)
- `WidgetQuickHitTreeRsp`: game
- `WidgetReportReq`: feature-widget
- `WidgetReportRsp`: feature-widget
- `WidgetSlotChangeNotify`: feature-widget
- `WidgetUpdateExtraCDReq`: feature-widget
- `WidgetUpdateExtraCDRsp`: feature-widget
- `WidgetUseAttachAbilityGroupChangeNotify`: feature-widget
- `WidgetWeatherWizardDataNotify`: feature-widget
- `WorktopOptionNotify`: world-gadget
- `WorldAllRoutineTypeNotify`: game, feature-exploration
- `WorldDataNotify`: game, world-scene
- `WorldOwnerBlossomBriefInfoNotify`: game, feature-exploration, script-feature-exploration (named)
- `WorldOwnerBlossomScheduleInfoNotify`: script-feature-exploration, feature-exploration (named)
- `WorldOwnerDailyTaskNotify`: player-quest, game (named)
- `WorldPlayerDieNotify`: game
- `WorldPlayerInfoNotify`: game, world-scene, world-home (named)
- `WorldPlayerLocationNotify`: world-scene
- `WorldPlayerReviveReq`: game
- `WorldPlayerReviveRsp`: game
- `WorldPlayerRTTNotify`: world-scene, world-gadget (named)
- `WorldRoutineChangeNotify`: feature-exploration
- `WorldRoutineTypeCloseNotify`: feature-exploration
- `WorldRoutineTypeRefreshNotify`: feature-exploration

## Progress

- [12-09-2026] (02:24:00) On `feat/feature-shop-unanswered-requests` (PRO-327, the shop, gacha,
  battle pass, costume, watcher reward, exchange, intelligence, widget setting and star state
  share). Design:
  - `GetShopBatchReq` (feature-shop, real): each listed shop type once as `GetShopReq` builds it, in
    request order; a shop `GetShopReq` would refuse is left out and the reply stays `SUCC`, so one
    closed tab doesn't blank the rest. Unit-tested; the request is post-3.4, so the skip is a guess.
  - Refusals, no state kept, the request's ids echoed where the reply has them:
    `BeyondDoGachaReq` `GACHA_INAVAILABLE` (no Beyond banner is ever open; `DoGachaReq`'s answer
    with none open), `TakeBeyondBattlePassMissionPointReq` and `TakeBeyondBattlePassRewardReq`
    `FAIL` (the 3.4 pass's answer with no season), `BeyondActivityTakeWatcherRewardReq` and its
    batch `ACTIVITY_CLOSE` (no Beyond activity record; the activity crate's answer for one it
    lacks), `BeyondDelCostumeSetReq`, `BeyondRenameCostumeSetReq`, `SetFoodStarStateReq`,
    `SetReliquaryStarStateReq` and `SetWidgetSettingReq` `FEATURE_CLOSED` (142).
  - Not real yet: the star states and widget settings have no saved state, and their login sync
    needs base fields the protocol lacks (`Reliquary.is_relic_starred`,
    `AllWidgetDataNotify.widget_setting_list`; `FoodStarNotify` exists).
  - Left: `IntelligenceScanReq` (its reply has no 7.2 id), `GetBeyondGachaInfoReq`,
    `ExchangeItemReq` and `IntelligenceBuyGoodsReq` (no 7.2 id). Both intelligence requests are
    built since 12-30 (FEA-431, 069), the purchase on 7.3 only.
  - In-game: one check per catalogue feature (8 checks over the 11 requests); refusals are
    not unit-tested.
