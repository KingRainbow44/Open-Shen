# Index of `plugin/`

Server plugins on the game (feature `plugins`): the event bridge, world instances, the `game`
imports, world timers, plugin GM commands and packet hooks.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `bridge.rs`: `plugin-bridge`, registered after `game-seam` only when a plugin loaded: `Bridged`
  (kind and conversion per game event, the `PlayerEvent` kinds and the first login and leaving
  player hooks included), `KINDS`, `DEFERRED_ONLY`, the sync calls in priority order and the
  deferred hand-off, the `plugin/data` save part, the `ScriptLib` installer for plugin-defined
  names; one conversion golden per event family.
- `check.rs`: The installed `Checks`: each world check asked of the answering world instances
  highest priority first (the first deny stops, a replaced line carries on, a fault allows, a
  denied player told why by the server contact); `admit`, `command.run` asked of the service
  instances with a 1 s wait, then `command.executed`.
- `command.rs`: `PluginCommand`, `command_defs` (one tree per plugin and first word under
  `plugin.<id>.<word>`, player targets on `TargetRule::Online`, a root another command holds
  left out), `run_world_command` on the target's world instance (a `pending` answer left as a
  `LaterReply` the admin op awaits), `run_service_command` on the service instance, both failing
  after 30 s without an answer, the styled reply in the caller's locale; `follow_reloads`, the
  commands rebuilt after each reload and handed to the console.
- `message.rs`: `GamePlugins::connect`, the plugins' broker link, with plugin messages and
  request replies posted to a world by task id (`try_run`, never awaiting), a reply to the thread
  instance that asked.
- `mod.rs`: `GamePlugins` (the process's `PluginHost`, its `Routing` rebuilt when a reload has
  happened since: subscribers per kind highest priority first, `entity.damaged` and the kinds no
  world raises always deferred, `PluginListeners`), `attach`, `raise` and its world, save and
  shutdown events for the service instances, the deferred queue of 1024 per plugin dropping its
  oldest, each plugin's instance mode and the plugin answering each defined `ScriptLib` name, both
  fixed at load; `of`, a world's `GamePlugins`.
- `op.rs`: `run-op`: `admin::exec` in the calling world with its audit row as `plugin:<id>`,
  else through the `AdminRouter` (with `admin.op`, or for an op no world runs) answered later by
  ticket on `on-reply`, on the thread instance that asked.
- `packet.rs`: Packet hooks over the host's `PacketHooks`: `inbound` at dispatch (a drop, or an
  exclude naming the sender, stops the packet; a replacement is what the next plugin sees and the
  handler gets), `outbound` at flush (drop, exclude and replace on one encoded entry for all its
  receivers), a refused answer passing the packet; `packets.send-to-client` onto the `Outbox`,
  only to players in the calling world, and `packets.inject-from-client` as a
  `WorldInput::Packet` on the world's own handle, tagged so its injector's hooks skip it.
- `reads.rs`: The `game` imports through a scoped world pointer set for exactly one world call:
  player, players in the world, entity, entities near, item count, quest state, system message
  from the server contact (feature `feature-social`), world timers.
- `script.rs`: `script.call` on the world's Vm as the world owner in their scene, and the
  plugin-defined `ScriptLib` names answered by their plugin's `on-script-call` on the world task;
  WIT Lua values converted both ways (tables made first, so a table may hold itself).
- `storage.rs`: `PluginData`, each player's plugin bytes by plugin id, saved as `plugin/data`
  (entries of plugins not loaded kept), 64 KiB per plugin and 256 KiB per player;
  `storage.player-*`.
- `testing.rs`: The SDK fixtures in a temp plugins dir with their config (a 1 s call deadline,
  `threaded` for thread instances, `demo` for the C# demo on them),
  and a world with the bridge attached, optionally with the inbox its plugins inject into.
- `world.rs`: `PluginWorld` (each plugin's world instance, made on first call and dropped with
  the world, or its thread instance, refused while already mid-call, its world-local stores dropped
  with it, the world task's handle, each plugin's wake budget), `call` (skipped past the wake
  budget) and `call_on` for an answer (never skipped; freeing the slot on a panic, cancelling the
  timers of a faulted world instance or one a reload left on the old build), world timers on the
  world's `Timers` through one trampoline, 256 per plugin, floored by the host's `timer_delay`, a
  one-shot one skipped past the budget armed again for the next pass; `wake`, which resets the
  budgets and moves the world's instances to a reloaded build.
