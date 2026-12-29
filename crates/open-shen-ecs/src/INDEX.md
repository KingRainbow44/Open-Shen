# Index of `src/`

Sources of `open-shen-ecs`. Handlers, timer callbacks and subscribers take `&mut World`; systems
are for the tick and react schedules only.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `checks.rs`: `Check` (scene entry, chat line, wish), `Verdict` (allow, deny, replace), the
  `Checks` resource the game installs, and `ask`, which allows when none is installed.
- `convert.rs`: `to_vector` and `from_vector`, `Vec3` to and from the protocol `Vector`.
- `ids.rs`: `PlayerUid` and `ObjectGuid` immutable components, `PlayerIndex` and `GuidIndex` kept
  by hooks, `spawn_player`, `spawn_object`, `owner_of`, `IdError`.
- `lib.rs`: Module list.
- `listeners.rs`: `PluginListeners`, the plugin event kinds (a `u128` bitset) and Rust event
  types some server plugin listens to; `emit_listened`, which builds and queues an event only then,
  and `listened`, its test alone.
- `motion.rs`: `is_gliding`, official `FLY` plus the 7.2 client's `FLY_IDLE`, `FLY_SLOW` and
  `FLY_FAST`.
- `outbox.rs`: `Outbox` (`packets_mut` for what is queued), `Outbound`, `Recipient`, `send`, `respond`, `truncate`.
- `persist/`: Persistence registry, dirty tracking, restore and moves, indexed in `persist/INDEX.md`.
- `plugin.rs`: `PLUGIN_API`, `Plugin`, `Registrar` (`command` registers a `WorldCommand`, run by a
  `WorldExec` on the target's world; `target_uid` its target's uid; `permission` lists a
  `DeclaredNode` checked outside any command), `Registry` (`new_world`, schedules, handlers,
  `commands`, `permissions`, player hooks (each with its plugin's name, in a `hook` span, logged
  when it takes 10 ms or more), `run_login_burst`, `persist`, `restore_player`,
  `snapshot_player`, `extract_player`), `Phase`, `TickSchedule`, `ReactSchedule`, `PlayerPhase`,
  `HandlerCtx`, `LoginRank`, `Handler`, `RegistryError`.
- `prelude.rs`: The allowed `bevy_ecs` re-exports plus this crate's public names.
- `rng.rs`: `WorldRng` over `Pcg64Mcg`: `below`, `range`, `chance`, `pick_weighted`.
- `seam.rs`: Shared seam components: `PlayerLevel`, `WorldLevel`, `ProtocolVersion`, `PlayerRtt`,
  `LastPing`, `Disconnected`, `PlayerCard`, `Avatar`, `AvatarSceneInfo`, `ActiveTeam`,
  `Equipment`, `EquippedBy`, `EquipSummary`,
  `PropSources`, `GrantedAbilities`, `GrantedTalents`, `Stamina`, `SkillCooldowns` and its
  `SkillCooldown` (official `updateCdTime` as `settle`), `AffixCooldowns` and its `AffixCooldown`.
- `signal.rs`: `Event` (`COUNTS_TOWARD_CAP`, `subject`), `Intent`, `SignalQueue`, `emit`, `request`,
  `Routes`, `settle` with its 4096 signal and round guards, `SettleLimits`, `SettleReport`,
  `GuardTrip`.
- `time/clock.rs`: `WallClock`, `PausableClock` (pause never counts), `ClockState`,
  `advance_clocks`, `rewind_wall_clock` (the clock, wall timers and clock anchors moved back
  together, then the `WallClockRewound` event queued with how far, `back_secs` rounding it down),
  `WallClockShifted` (the runtime's event for an admin offset moved either way).
- `time/mod.rs`: Clock and timer module list.
- `time/timer.rs`: `Timers`, `TimerSpec`, `Clock`, `Repeat`, `Fired`, `schedule`, `cancel`,
  `next_deadline`, `fire_due`, `TimerError`.
- `world.rs`: `WorldKind`, `WorldOwner`, `GameData`, `RegistryRef`, `WorldInit`, `WorldParts`.
