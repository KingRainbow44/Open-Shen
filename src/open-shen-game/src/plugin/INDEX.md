# Index of `plugin/`

Server plugins on the game (feature `plugins`): the event bridge, world instances, the `game`
imports, world timers and plugin GM commands.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `bridge.rs`: `plugin-bridge`, registered after `game-seam` only when a plugin loaded: `Bridged`
  (kind and conversion per game event, the `PlayerEvent` kinds and the first login and leaving
  player hooks included), `KINDS`, `DEFERRED_ONLY`, the sync calls in priority order and the
  deferred hand-off; one conversion golden per event family.
- `check.rs`: The installed `Checks`: each world check asked of the answering world instances
  highest priority first (the first deny stops, a replaced line carries on, a fault allows, a
  denied player told why by the server contact); `admit`, `command.run` asked of the service
  instances with a 1 s wait, then `command.executed`.
- `command.rs`: `PluginCommand`, `command_defs` (one tree per plugin and first word under
  `plugin.<id>.<word>`, player targets on `TargetRule::Online`, a root another command holds
  left out), `run_world_command` on the target's world instance, `run_service_command` on the
  service instance with a 30 s reply timeout, the styled reply.
- `mod.rs`: `GamePlugins` (the process's `PluginHost`, its subscribers per kind highest priority
  first, `entity.damaged` and the kinds no world raises always deferred, `PluginListeners`),
  `attach`, `raise` and its world, save and shutdown events for the service instances, the
  deferred queue of 1024 per plugin dropping its oldest.
- `reads.rs`: The `game` imports through a scoped world pointer set for exactly one world call:
  player, players in the world, entity, entities near, item count, quest state, system message
  from the server contact (feature `feature-social`), world timers.
- `testing.rs`: The SDK fixtures in a temp plugins dir with their config, and a world with the
  bridge attached.
- `world.rs`: `PluginWorld` (each plugin's world instance, made on first call and dropped with
  the world, refused while already mid-call), `call` (freeing the slot on a panic, cancelling the
  timers of a faulted instance), world timers on the world's `Timers` through one trampoline, 256
  per plugin.
