# Index of `open-shen-world-dungeon/`

The world side of dungeons (plan 050, slice A): definitions and pass rules, one instance per
dungeon scene of a world, entering, quitting and restarting, the all-dead revive and way points,
settle and its countdown.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `DungeonConfig` (`[game.dungeon]`, both switches stricter than official and
  off by default).
- `src/def.rs`: `DungeonDef` and `resolve` (017's `DungeonRow` joined with its `DungeonPassRow`),
  `DungeonKind` (`Other` for unnamed types), `SubKind`, `PlayType`, `Involve`,
  `SettleCountdowns`, `ReviveRule` (one shared pool, absent is 0), `StatueDef`, `SettleShow`,
  official `isSpecialReplayDungeon`.
- `src/enter.rs`: `EnterPlan`, `check_enter` (official `enterDungeon`'s world checks: the
  creator's own world, plot dungeons alone, `isCanMulEnter`, no entry into a settled run),
  `enter`, `quit` (a lone player's running instance is cancelled first, failed on giving up),
  `restart` (official `checkRestartDungeon` and `handlePlayerReplayDungeon`'s world checks, every
  member free to transfer, then the reset in place), `ReturnPoint`, `QuitReason`,
  `RestartReason`.
  - [ ] **In-game:** walk to a domain entrance, open it and enter the first difficulty; the
    loading screen clears inside the domain, the objective shows, and the party is the field
    party.
  - [ ] **In-game:** quit a domain from the pause menu; the player returns to the entrance.
    Enter again, log out inside the domain and log in; the player starts at the entrance.
  - [ ] **In-game:** clear a daily domain (talent books or weapon materials) and press challenge
    again on the result screen; a fresh run starts with the objective reset.
- `src/error.rs`: `DungeonError` and its retcodes.
- `src/events.rs`: `DungeonStarted`, `DungeonLeft`, `DungeonStatueClaimed`.
- `src/handlers.rs`: The `PlayerQuitDungeonReq`, `DungeonRestartReq` (a daily restart) and
  `DungeonDieOptionReq` handlers.
- `src/instance.rs`: `DungeonScene` on the scene entity, `DungeonPhase`, `create` (a dynamic level
  dungeon's `DungeonWorldLevel`), `reset` (world-group's `reset_instance_groups`), the start on
  the first `TransferFinished` with the `InTime` timer, an arrival into a closing run sent out,
  the pass inputs (`MonsterDied`, `GroupMonstersCleared`, `ChallengeFinished`, `pass_input`),
  and 039's despawning hook cancelling a run nobody finished.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-dungeon`).
- `src/pass.rs`: `PassRule` from a pass row, `PassCond`, `PassInput`, `PassTracker`, official
  `DungeonCondition` and `checkDungeonResult`.
- `src/points.rs`: `DungeonWayPointActivateReq` and `DungeonSlipRevivePointActivateReq`,
  `DungeonWayPointNotify` (an add to the instance, the whole list on arrival).
- `src/revive.rs`: `on_all_dead` (`DungeonPlayerDieNotify` with the revives used and the const
  wait, `EVENT_DUNGEON_ALL_AVATAR_DIE`), `die_option` (revive at the newest way point with the
  hurt revive percent, replay, give up), `revives_used`, `revives_left`, `ReviveState`,
  `DungeonDeath`, `DieOption`.
  - [ ] **In-game:** let the whole party fall in a domain; the revive prompt shows the remaining
    revives, and choosing revive brings the party back at the last activated way point with
    about a third of their HP.
  - [ ] **In-game:** let the whole party fall in a domain and choose to give up; the player
    returns to the entrance.
- `src/settle.rs`: `settle` (the success revive, `DungeonSettled`, then `EVENT_DUNGEON_SETTLE`,
  then the countdown that quits everyone), `SettleResult`, `PlayerSettle`, `PlayerStats`,
  `DungeonOutcome`, `FailReason`.
  - [ ] **In-game:** clear a domain; the challenge-complete banner and the result screen show,
    and after the countdown the player stands at the domain entrance.
  - [ ] **In-game:** let a timed domain's clock run out; the fail screen shows and after the
    countdown the player stands at the domain entrance.
- `src/statue.rs`: Official `StatueComp`: `is_statue` (a `RewardStatue` gadget), `plan` (the
  statue active state 401, one claim per player, the row's statue cost for one roll or one
  condensed resin for two where it replaces exactly 20 original resin), `apply` (`StatueClaims`
  on the gadget, `EVENT_DUNGEON_REWARD_GET` with the uid, `DungeonStatueClaimed`), `StatuePlan`.
  - [ ] **In-game:** clear a domain and claim the reward tree with original resin; the reward
    list shows, resin drops by the cost, and claiming again is refused.
  - [ ] **In-game:** clear a domain and claim the reward tree with condensed resin; one condensed
    resin is spent and the reward list shows double.
- `src/testing.rs`: The test world: the real plugins, a big world and a dungeon scene, players
  entering through the handshake, a Lua probe on the settle event.
