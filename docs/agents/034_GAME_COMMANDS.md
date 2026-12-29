# Human - Game Commands

"New `admin` binary, gRPC"

"Chat commands, Stdin console, A separate admin CLI built for compose use"

"Permissions on accounts + API tokens"

"Compose-your-own server"

"Set any player prop"

"Unlock map"

"Godmode"

---

# Agent - Game Commands

## Scope

Builds `src/open-shen-game/src/console/`, the game server's side of admin operations:

- the command registry: names, aliases, usage, permission node, target rule and a parser from
  text to 035's `AdminOp`; the stock commands; commands added through the builder;
- the region-wide command table: each game server reports the commands it registered to node, and
  a command runs only on a game server that registered it;
- names in commands: item, monster, gadget, avatar, quest and scene arguments accept a name from
  the resource pack's name index as well as an id (`avatar add` in English only);
- the chat frontend: a built-in server contact in every friend list, private messages to it
  parsed as commands, replies sent back as chat messages;
- the stdin frontend for the game server and the all-in-one binary;
- the permission check for player callers, negated nodes included, and the `@uid` and `target`
  syntax;
- the executor: the broker service that runs an `AdminOp` on the world holding the target player,
  and the dispatch from each op to the logic crate that owns it;
- the `permission` command, which sets or replaces account permission sets through 035's grant
  guard;
- the receiving side of server announcements;
- `RunCommand`: a raw command line from the gRPC API, parsed and run here.

Human decisions this plan follows, in the ledger's words: a new admin binary serves gRPC and
translates to broker requests, and the in-game console and commands inside the game server are
clients of the same admin operations; chat commands go to a built-in server contact and reply as
chat messages, the game server and the all-in-one binary read a stdin prompt, and a separate admin
CLI serves Compose deployments; accounts carry a permission set stored by sdk and chat commands
check the caller's permissions per command; a composed server registers its plugins and commands
through a builder, with no dynamic loading. Three developer commands are required: set any
player prop (`/prop <name> <value>` over the full player property table, bounds checked), unlock
the map (every waypoint, area and map fog for a player), and a per-player godmode toggle, off by
default and behind a permission.

Left to other plans: the admin operation messages, `AdminRouter`, the gRPC API, tokens and the CLI
(`035_ADMIN`); permission node matching and negation (`023_SDK_ACCOUNTS`, `003_TYPES`); the
per-server command list in node (`028_NODE`); building the name index into the pack
(`018_RESOURCE_PACK`) and loading it (`017_RESOURCES_TABLES`); the per-player
permission cache (`AccountPermissions`, `031_GAME_LOGIN_SAVE`); friend list and private chat
handling (`066_FEATURE_SOCIAL`); what each op does in the world (the owning plans in the command
table); offline delivery (`015_SAVE_FORMAT`, `036_MULTI_SERVICES`).

## Depends on

- `035_ADMIN`: `open_shen_transport::admin::{AdminOp, AdminRouter, AdminRequest, AdminOutcome,
  AdminError, Caller, AdminCommandReq, AdminCommandRsp, RunCommandReq, RunCommandRsp,
  ServerAnnounce, op_node, flag_node}`, `AdminRouter::{set_permissions, replace_permissions}`
  with the caller's `held` set, `SetPermissionsReq` and `ReplacePermissionsReq` (023's,
  re-exported), the subjects `R.game.{id}.admin.command`, `R.game.{id}.admin.run` (addressed to
  one game, no queue group) and `R.game.server.announce`; the audit table, written by the router
  methods and by `open_shen_transport::admin::audit::record(&Broker, AuditEntry)` for the rows a
  frontend writes itself (below); `QuestOp` carries `force`; `AdminOp::QuestReport(QuestReportOp
  { json, main_id })`, which the router sends on `R.game.{id}.admin.command` with uid 0
  (`main_id` 0 is every main quest).
- `028_NODE`: `node.proto`'s `CommandInfo { name, aliases, usage, node, CommandTargetRule target
  }` (package `open_shen.transport`), passed in `Presence::start`'s `commands` argument and
  carried in the game's `RegisterServerReq.commands`; `R.node.commands.list` (`ListCommandsReq {}`
  to `ListCommandsRsp { repeated RegisteredCommand commands }`) answers the region's merged table
  for `RemoteCommands`, and `R.node.command.servers { name }` (035's router) the games that
  registered one name.
- `031_GAME_LOGIN_SAVE`: `PlayerLocator::{get, world_of}`, `AccountPermissions`, `LoginService`,
  and a runtime `ClientLanguage` component holding the client's text language.
- `030_GAME_RUNTIME`: `WorldHandle::run`, `RuntimeEnv`, 031's requested `runtime::defer` and
  `WorldCx::env`.
- `020_ECS_CORE`: `Registrar::{on_event, init_world}`, `Outbox::send`, `Recipient`, `PlayerIndex`,
  `WallClock`, the packet trait `Command` (hence the registry type is `CommandSpec`).
- `022_SERVER_FACADE`: `GameBuilder` and `GameServer`. This plan adds
  `GameBuilder::command(CommandSpec)` and `GameServer::console(&self) -> ConsoleHandle`, and
  provides the `open_shen_game::console::run_stdin(handle, shutdown)` that 022 assumed.
- `003_TYPES` (owner of the node grammar: `*`, dotted words, a trailing `.*`, and a leading `-`
  that negates a node): `PermissionNode::parse`, `PermissionSet::{parse, all, allows}`;
  `command.*` grants every `command.` node, `command.give.others` included, and a negated node
  such as `-command.give.others` withholds what it matches from any grant. `023_SDK_ACCOUNTS`
  stores the sets.
- `017_RESOURCES_TABLES` and `018_RESOURCE_PACK`: `open_shen_resources::{NameIndex, NameKind,
  NameMatch, Lang}` (017's `names.rs`), the index the pack builds from the 7.2 text maps (below):
  `NameIndex::lookup(kind, lang, text) -> NameMatch`, which returns every fit, exact names before
  prefixes, in id order, and `NameIndex::has(lang)`.
- `042_WORLD_COMBAT_PROPS`: `heal(world, entity, HealAmount, HpReason) -> HpOutcome`,
  `revive(world, entity, ReviveHp, HpReason)`, `Life`, `HpReason::AddGm`, and the `GmInvincible`
  marker on the player entity, under which no avatar of that player loses HP.
- `041_WORLD_SCENE_ENTER`: `begin_transfer(world, player, TransferDest::Pos { scene_id, pos, rot:
  None }, TransferReason::Gm)`, `CurrentAvatar`, `team::on_field(world, player) -> Vec<Entity>`;
  039's `Transform` for the spawn position.
- `048_WORLD_GADGET` and `049_WORLD_MONSTER_NPC`: `spawn_gadget(world, GadgetSpawn { .. })`,
  `spawn_monster(world, MonsterSpawn { .. })`, both `-> Result<Entity, SpawnError>`.
- `054_PLAYER_BASIC`: `PlayerProp::from_name(&str) -> Option<PlayerProp>`, `PlayerProp::bounds(self)
  -> Option<(i64, i64)>`, `set_prop(world, player, PlayerProp, i64)` (infallible).
- `055_PLAYER_ITEM`: `item::grant(world, player, &[ItemCount], ActionReason) -> GrantReport`.
- `057_PLAYER_TEAM_PROGRESS`: `scene_progress::unlock_all(world, player, scene) -> Unlocked` and
  `map_area::open_all(world, player) -> u32`; 017's scene table lists the scenes to unlock.
- `058_QUEST_CORE`: `force_accept(world, player, QuestId, Gate) -> Result<(), QuestError>` and
  `force_finish(world, player, QuestId) -> Result<(), Retcode>`, with `Gate::{Honour, Skip}`;
  `state(world, player, QuestId) -> QuestState`;
  `report_live(tables, plugins, failures) -> QuestReport`, `render_text` and `render_json`;
  `QuestTables`. Assumed addition: `QuestTables::subs_of(MainQuestId) -> &[QuestId]`, the
  private `by_main` list (sorted by `order`) made public, for quest names (below).
- `064_FEATURE_SHOP`: `grant_product(world, player, Product) -> Result<(), Retcode>`,
  `Product::{Mcoin, Card, BattlePass}`.
- `066_FEATURE_SOCIAL`: `contact::SERVER_CONTACT_UID` (uid 99), the `ContactProfile` resource
  this plan fills from `[game.console]`, the intent `ContactMessage { uid, text }` pushed for
  every line a player sends the contact, executed here, and `contact::reply(world, player,
  text)`, which records and sends each answer line as the contact.

## Design

### Module layout

```
src/open-shen-game/src/console/
  mod.rs        PLUGIN, ConsoleHandle, CommandSpec, TargetRule, SpecKind, AccountCall
  registry.rs   CommandRegistry: lookup by name or alias, help text
  remote.rs     RemoteCommands: the region's command table from node, TargetRule conversion
  args.rs       tokenize, ArgReader, ArgError, name resolution through NameIndex
  frontend.rs   run_line: the shared path from text to AdminRouter for every frontend
  chat.rs       ContactMessage executor, replies through 066's contact::reply, the target memory
  stdin.rs      run_stdin
  serve.rs      R.game.{id}.admin.command, R.game.{id}.admin.run, R.game.server.announce
  exec.rs       exec: AdminOp on a player entity, dispatch to owning crates
  combat.rs     the custom killall, energy, hp and serverbuff commands
  scene.rs      the custom suite, leveltag and dungeon commands
  time.rs       the time command's parser into a Clock op
  commands.rs   the stock CommandSpec list and their parsers
```

### Command specs

```rust
pub struct CommandSpec {
    pub name: &'static str,                 // [a-z0-9_-], unique across names and aliases
    pub aliases: &'static [&'static str],
    pub usage: &'static str,                // "give <item_id> [count]"
    pub summary: &'static str,
    pub node: Option<&'static str>,         // PermissionNode, checked; None only for a Builtin
    pub target: TargetRule,
    pub kind: SpecKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRule {
    None,       // server-wide: list, announce
    Player,     // any existing player; offline targets go through the offline queue
    Online,     // the target must be online somewhere in the region
}

pub enum SpecKind {
    /// Parsed here into a stock op that AdminRouter sends wherever its owner is.
    Op(fn(&mut ArgReader, &Names) -> Result<AdminOp, ArgError>),
    /// A builder command: args travel raw as `AdminOp::Custom` and run on the target's world.
    Custom(CustomExec),
    /// Runs on the game process that read the line, with no target: quest-report.
    Local { check: LocalCheck, exec: LocalExec },
    /// Answered by the frontend itself: help, target.
    Builtin(Builtin),
    /// An account call the frontend makes through the router with the caller's own set.
    Account(fn(&mut ArgReader) -> Result<AccountCall, ArgError>),
}

pub enum AccountCall { Set(SetPermissionsReq), Replace(ReplacePermissionsReq) }

pub type CustomExec = fn(&mut World, Entity, &[String]) -> Result<Vec<String>, String>;
/// Runs in `run_line`, so a bad line answers with its usage and leaves no audit row.
pub type LocalCheck = fn(&mut ArgReader) -> Result<(), ArgError>;
pub type LocalExec = fn(&RuntimeEnv, &[String]) -> Result<Vec<String>, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin { Help, Target }
```

`CommandRegistry` is built once by `GameBuilder::build` from the stock list plus every
`GameBuilder::command` call and stored in `RuntimeEnv` (030 addition) and in a world resource for
the executor. Building fails with `BuildError::Command(CommandError)` on a duplicate name or
alias, a name that is not `[a-z0-9_-]`, an alias that is neither that nor one ASCII punctuation
mark other than `/`, `!`, `@`, `"` and `-` (so `help`'s `?` passes), a node that does not parse,
is negated or is a wildcard (003's `allows` refuses a wildcard requirement, so the command could
never run), a node over 56 bytes (`-<node>.others` must still fit 003's 64-byte node), a
`Custom` spec whose target is `TargetRule::None`, since a custom command runs on
its target's world (agent), or a `Local` or `Account` spec whose target is not
`TargetRule::None` (`CommandError::NoTargetAllowed`), since neither carries one (agent).

```rust
pub struct CommandRegistry { specs: Vec<CommandSpec>, by_name: HashMap<&'static str, usize> }
impl CommandRegistry {
    pub fn get(&self, name: &str) -> Option<&CommandSpec>;          // name or alias, any case
    pub fn custom(&self, name: &str) -> Option<CustomExec>;        // name only, any case
    pub fn visible_to(&self, allowed: impl Fn(&str) -> bool) -> impl Iterator<Item = &CommandSpec>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CommandError {
    #[error("command name {0} is used twice")]
    Duplicate(&'static str),
    #[error("command name {0} is not lowercase ascii")]
    BadName(&'static str),
    #[error("permission node {0} does not parse")]
    BadNode(&'static str),
    #[error("custom command {0} needs a target")]
    CustomNeedsTarget(&'static str),
    #[error("command {0} needs a permission node")]
    MissingNode(&'static str),
    #[error("local or account command {0} runs without a target")]
    NoTargetAllowed(&'static str),
}
```

### Stock commands

| Command | Aliases | Usage | Node | Target | Op | Runs in |
|---|---|---|---|---|---|---|
| `help` | `?` | `help [command]` | `None` | None | builtin | frontend |
| `target` | `t` | `target <uid> \| target off` | `None` | None | builtin | frontend |
| `give` | `g` | `give <item_id> [count]` | `command.give` | Player | `GrantItems` | 055, or offline op |
| `tp` | `teleport` | `tp <x> <y> <z> [scene_id]` | `command.tp` | Online | `Teleport` | 041 |
| `spawn` | | `spawn monster <id> [count [level [affix_id...]]] \| spawn gadget <id> [count]` | `command.spawn` | Online | `Spawn` | 049, 048 |
| `spawn` | | `spawn monster\|gadget <id> ... --ahead <m>` (0 to 100) | `command.spawn` | Online | `Spawn` | 049, 048 |
| `prop` | `setprop` | `prop <prop_name> <value>` | `command.setprop` | Online | `SetProp` | 054 |
| `unlockmap` | | `unlockmap` | `command.unlockmap` | Online | `UnlockMap` | 057 |
| `lockpoint` | | `lockpoint <scene_id> <point_id...>` | `command.lockpoint` | Online | custom | 057 |
| `godmode` | `god` | `godmode on\|off` | `command.godmode` | Online | `Godmode` | 042 |
| `quest` | `q` | `quest accept <player> <quest> [force] \| quest finish\|fail <player> <quest> \| quest clear\|finish-parent\|rollback <player> <main_quest> \| quest var <player> <main_quest> <index> <value> \| quest global <player> <global_var> <value>` | `command.quest.<sub>`; `force` also `command.quest.force` | Online | `Quest` | 058, 087 |
| `quest-report` | `questreport` | `quest-report --live [--json] [--main <id>]` | `command.questreport` | None | local | this game (058) |
| `questblock` | | `questblock unlock\|normal` | `command.questblock` | Online | custom | 033 |
| `talk` | | `talk finish <talk_id>` | `command.talk` | Online | custom | 060 |
| `heal` | `h` | `heal` | `command.heal` | Online | `Heal` | 042 |
| `killall` | `kill_all_monster` | `killall [all\|group_id] [force]` | `command.killall` | Online | custom | 043, 049 |
| `mpblock` | | `mpblock <seconds>` | `command.mpblock` | Online | custom | 033 |
| `energy` | | `energy` | `command.energy` | Online | custom | 042 |
| `hp` | | `hp <percent>` | `command.hp` | Online | custom | 042, 043 |
| `kill` | | `kill self\|<entity_id>\|config <config_id>\|gadget <gadget_id>` | `command.kill` | Online | custom | 043, 049 |
| `serverbuff` | | `serverbuff add\|del <buff_id>` | `command.serverbuff` | Online | custom | 054's intent, 043 |
| `kick` | | `kick` | `command.kick` | Online | `Kick` | node (035) |
| `list` | `online` | `list` | `command.list` | None | `OnlineCount` | node (035) |
| `announce` | | `announce <seconds> <text...>` | `command.announce` | None | `Announce` | every game |
| `mail` | | `mail <title> <body> [item_id:count...] [--item-limit-type <type>]` | `command.mail` | Player | `SendMail` | multi (036) |
| `recharge` | | `recharge mcoin\|card <config_id> \| recharge battle-pass` | `command.recharge` | Online | `GrantProduct` | 064 |
| `openstate` | | `openstate <id> [value] \| openstate all` | `command.openstate` | Online | custom | 054 |
| `relog` | `reconnect` | `relog` | `command.relog` | Online | custom | the target's game |
| `chatban` | | `chatban <seconds> \| chatban off` | `command.chatban` | Online | custom | 033 |
| `avatar` | | `avatar add <avatar_id>` | `command.avatar` | Online | custom | 056 |
| `avatar` | | `avatar level <avatar_id> <level>` | `command.avatar` | Online | custom | 056 |
| `talent` | | `talent unlock <avatar_id> <count>` | `command.talent` | Online | custom | 056 |
| `team` | | `team set <avatar_id...>` | `command.team` | Online | custom | 056 |
| `weather` | | `weather sunny\|cloudy\|rain\|thunderstorm\|snow\|mist\|desert [forecasts] \| weather clear` | `command.weather` | Online | custom | 039, 049 |
| `grouplink` | | `grouplink register <bundle_id> <activity_id> \| grouplink unregister <bundle_id> [force] \| grouplink activate\|finish <bundle_id> \| grouplink clear` | `command.grouplink` | Online | custom | 069 (with `feature-exploration`) |
| `areaexplore` | | `areaexplore <area_id> <points>\|<percent>%` | `command.areaexplore` | Online | custom | 069 (with `feature-exploration`) |
| `actdungeon` | | `actdungeon effigy <challenge_id> <difficulty> [condition_id...] \| actdungeon effigy2 <level_id> <difficulty> [skill_no] \| actdungeon slab <dungeon_index> <difficulty> [condition_id...] \| actdungeon chess <map_id> \| actdungeon fungus <dungeon_id> \| actdungeon fungusplot <dungeon_id> <fungus_id...>` | `command.actdungeon` | Online | custom | 062, 032 |
| `fishing` | | `fishing cast <bait_id> [fish_entity_id]` | `command.fishing` | Online | custom | 048, 069 (with `feature-exploration`) |
| `fungus` | | `fungus capture <fungus_id> \| cultivate <cultivate_id> <step>` | `command.fungus` | Online | custom | 062 |
| `fungustrain` | | `fungustrain select <fungus_id,...> [<backup_id,...>] \| fungustrain backup <fungus_id> \| fungustrain clear <dungeon_id>` | `command.fungustrain` | Online | custom | 062, 051 (with `world-play`) |
| `expedition` | | `expedition start <path_id> <avatar_id...> \| recall <path_id> \| reward <path_id>` | `command.expedition` | Online | custom | 062 |
| `hideandseek` | | `hideandseek start <map_id> \| hideandseek endstage \| hideandseek end` | `command.hideandseek` | Online | custom | 062, 051, 032 |
| `rankedmatch` | | `rankedmatch finish <gallery_id> <score>` | `command.rankedmatch` | Online | custom | 062 |
| `activity` | | `activity score <activity_id> <amount> \| activity setscorelimit <activity_id> <limit>` | `command.activity` | Online | custom | 062 |
| `irodori` | | `irodori flowerfinish <theme_id>` | `command.irodori` | Online | custom | 062 |
| `chess` | | `chess finishmap <map_id> \| chess clearmap \| chess level <level>` | `command.chess` | Online | custom | 062 |
| `vintage` | | `vintage booth <entity_id> [<parent_index>:<config_id>:<slot>...] \| vintage hunt <stage_id>` | `command.vintage` | Online | custom | 062, 051 (with `world-play`) |
| `wintercamp` | | `wintercamp snowman <entity_id> [<parent_index>:<config_id>:<slot>...]` | `command.wintercamp` | Online | custom | 062 (with `world-play`) |
| `widget` | | `widget clearcd \| widget catch <monster_id> \| widget net <monster_id>` | `command.widget` | Online | custom | 072 (with `feature-widget`) |
| `train` | | `train call` | `command.train` | Online | custom | 045, 059 |
| `abysswar` | | `abysswar start <level\|region> <id>` | `command.abysswar` | Online | custom | 059 |
| `gcg` | | `gcg week <guest_id...>` | `command.gcg` | Online | custom | 074 (with `feature-gcg`) |
| `gcg` | | `gcg level <invokation_level>` | `command.gcg` | Online | custom | 074 (with `feature-gcg`) |
| `gcg` | | `gcg deck <char_id,char_id,char_id> [action_card_id...]` | `command.gcg` | Online | custom | 074 (with `feature-gcg`) |
| `gcg` | | `gcg duel const\|week\|world\|boss\|character\|quest\|guide <level_id> [config_id]` | `command.gcg` | Online | custom | 074 (with `feature-gcg`) |
| `gcg` | | `gcg hp <char_id\|card_guid> <hp>` | `command.gcg` | Online | custom | 076, 037 (with `feature-gcg`) |
| `gcg` | | `gcg dice <cryo\|hydro\|pyro\|electro\|anemo\|geo\|dendro\|omni...>` | `command.gcg` | Online | custom | 076, 037 (with `feature-gcg`) |
| `gcg` | | `gcg hand <card_id>` | `command.gcg` | Online | custom | 076, 037 (with `feature-gcg`) |
| `gacha` | | `gacha reload` | `command.gacha` | None | local | this game (063, with `feature-gacha`) |
| `rolecombat` | | `rolecombat win \| rolecombat reset` | `command.rolecombat` | Online | custom | 082, 032 (with `feature-role-combat`) |
| `time` | | `time set <RFC 3339> \| time shift <+-duration> \| time reset` | `command.time` | None | `Clock` | router, sdk (035) |
| `clock` | | `clock <hour>[:<minute>]` | `command.clock` | Online | custom | 039 |
| `suite` | | `suite <group_id> <suite_id>` | `command.suite` | Online | custom | 046 |
| `dynamicgroup` | | `dynamicgroup reg <group_id>` | `command.dynamicgroup` | Online | custom | 046 |
| `group` | | `group event <group_id> <EVENT_NAME> [param1] [param2] [param3] [source] \| group droptag <group_id> <config_id> <drop_tag> [level] \| group setvar <group_id> <name> <value> \| group reload <group_id> \| group suite <group_id> <suite_id>` | `command.group` | Online | custom | 046, 048 |
| `worktop` | | `worktop <config_id\|entity_id> <option_id>` | `command.worktop` | Online | custom | 048, 046 |
| `leveltag` | | `leveltag <level_tag_id>` | `command.leveltag` | Online | custom | 039 |
| `dungeon` | | `dungeon <dungeon_id>` | `command.dungeon` | Online | custom | 050, 032 |
| `dungeonteam` | | `dungeonteam <dungeon_id>` | `command.dungeonteam` | Online | custom | 050 |
| `randtask` | | `randtask <rand_task_id>` | `command.randtask` | Online | custom | 060, 032 |
| `mpplay` | | `mpplay open <play_id> \| close <play_id>` | `command.mpplay` | Online | custom | 071, 032 (with `world-play`) |
| `sceneplay` | | `sceneplay open <play_id> \| close <play_id> \| battle <play_id> <1\|2\|3\|4> [progress]` | `command.sceneplay` | Online | custom | 051, 032 (with `world-play`) |
| `gallery` | | `gallery start <gallery_id> \| gallery stop <gallery_id>` | `command.gallery` | Online | custom | 051 (with `world-play`) |
| `dailytask` | | `dailytask set <daily_task_id...> \| dailytask claim \| dailytask resetvar [daily_task_id]` | `command.dailytask` | Online | custom | 060 |
| `daily` | | `daily refresh` | `command.daily` | Online | custom | 054 |
| `permission` | `perm` | `permission set <account_id> <P,...> \| permission replace <FROM> <TO>` | `admin.account.permissions` | None | account | sdk (035) |

Limits checked by the parsers (agent): `count` 1 to 1,000,000 for items and 1 to 50 for spawns;
`level` 1 to 200; coordinates finite; `announce` 1 to 3600 seconds and 1 to 500 characters; at
most 10 mail attachments. `exec` checks the spawn count and level again, since `admin.command`
also arrives from other senders.

`quest accept <id> --force` passes `Gate::Skip` to 058's `force_accept`, and without the flag
`Gate::Honour`; `quest finish` refuses the flag (`TrailingArgs`), since a finish has no gate, and
runs 058's `force_finish`, official GM `QUEST FINISH`'s `forceFinishQuestByGM`: the normal finish
path, so finish execs run and the next step's accept conds see it. The flag adds
`command.quest.force` to the required nodes, so a set can grant
`command.quest` and withhold the bypass with `-command.quest.force`. `quest-report` renders 058's
`report_live` over this process's tables and failure counters (one game's view, since each game
counts its own failures) with `render_text`, or `render_json` with `--json`, limited to one main
quest with `--main`; `--live` is required, the offline form being the game binary's subcommand
(058). The same function, `commands::quest_report(env, json, Option<MainQuestId>) ->
Result<Vec<String>, String>`, answers 035's `AdminOp::QuestReport` arriving on
`R.game.{id}.admin.command` (below); `--main` keeps that main's rows of the live report, and a
main the pack lacks is an error. `prop` takes the
`PROP_*` name with or without the prefix, in any case: the parser drops a leading `PROP_` and
hands the rest to 054's `PlayerProp::from_name`.

`openstate <id> [value]` is 054's `open_state::set`, one `OpenStateChangeNotify`; `openstate all`
sets every row of the pack to 1 through 054's `set_many`, one `OpenStateUpdateNotify` of every
stored state, as official GM `OPENSTATE all`. `relog` sends the target a
`ClientReconnectNotify` with reason `NONE`, official GM `RECONNECT`; the client drops to the
login screen and logs back in by itself. Named `relog` as requested, with official's
`reconnect` as an alias (agent).

`chatban` needs only its own node on the caller, so a banned player who holds `command.chatban`
can run `chatban off` on itself and lift its own ban. No default set grants the node (new
accounts start with an empty `sdk.default_permissions`), so this reaches only a player an
operator handed the node to (agent).

`lockpoint <scene_id> <point_id...>` repairs an account `unlockmap` reached before it left quest
doors out (057): 057's `relock_points` drops each point's unlock record, so the point is back to
its config's lock until a quest opens it, and the client is told it is locked at once. A point
with no config, or one the config opens, refuses the whole line (`point <id> of scene <id> is
unknown or open from the start`); otherwise it answers `locked <dropped> of <n> points of scene
<id>`, `<n>` the distinct points listed and `<dropped>` those it found unlocked. Official GM
`POINT <scene_id> LOCK <point_id...>` calls `PlayerSceneComp::lockPoint`, a permanent lock into
the locked point list, and there is a scene-wide `POINT <scene_id> REVERT`
(`revertUnlockAllPointByGm`). `lockpoint` diverges on purpose: it only drops the unlock record,
so the client's handling of a running step at the door stays as for an account that never ran
`unlockmap` (057 names the client question). Named after the request (agent).

`talk finish <talk_id>` runs 060's `on_talk`, what the client's `NpcTalkReq` runs (official
`PlayerTalkComp::onTalk`), for a tester who cannot reach the talk's NPC: the finish execs in data
order, then the `COMPLETE_TALK` accept conds and contents. Its begin conds go unchecked, as the
request leaves them to the client. The 3.4 GM table has no talk finish (only `SALESMAN
CLEARTALK`, which clears a salesman's records), so the name follows the request (agent). No NPC entity is passed,
so a `TALK_EXEC_SET_GADGET_STATE`, which needs the talked-to gadget, fails and stops the talk
there as official does, answering `talk <id> stopped at a failing finish exec`; a talk with no
row answers `no talk <id>`, a finished one `finished talk <id>`.

`clock <hour>[:<minute>]` is official GM `PLAYER CHANGE_GAME_TIME <game_time> <extra_days>`
(`procPlayer`), `PlayerBasicComp::forceSetGameTime`, through 039's `set_game_time_by_gm`: the
world's game clock, the one `ChangeGameTimeReq` and `PlayerGameTimeNotify` carry, goes forward to
the next such minute of the day, never back, even when the time is locked; the forecast refresh,
the game time quest contents and `PlayerGameTimeNotify` follow as for the request. As official, a
player who does not own the scene it stands in is refused, so a co-op guest cannot move the
host's clock (`game time of <uid> not set: <uid> does not own the scene it is in`). The time is
`H` or `H:MM`, 00:00 to 23:59, and official's `extra_days` is left out (agent). It answers `set the
game clock to HH:MM of day <n>`. Named `clock` as requested, since `time` is the region's wall
clock (agent).

`avatar add <avatar_id>` is official GM `AVATAR ADD` (`procAvatar`): 056's `obtain` with
`ActionReasonType::GM` and `AddNotify::Send`, official `addFormalAvatar` with `is_notify` set, so
the avatar arrives with its initial weapon and `AvatarAddNotify`, and joins the current team of
three or fewer outside co-op, all without a relog. A player still on the born screen (no avatar
yet) is refused (`<uid> has not chosen a traveler yet`), since the born request then fails on
`REPEAT_SET_PLAYER_BORN_DATA`. An id with no `AvatarExcelConfigData` row is
refused (`no avatar <id>`), and so is an avatar already owned (`avatar <id> is already owned`),
as official `addFormalAvatar` fails on `hasAvatar` rather than converting the duplicate to
constellation items as a card does. Official has no level argument, so none is taken. Official
`ADD` grants a trial avatar for a `TrialAvatarExcelConfigData` id first; 7.2's trial ids never
collide with avatar ids, so they are refused as unknown, and the other `AVATAR` subcommands
(`ADD_BATCH`, `DEL`, `CHANGE`, `ELEM` and the trial and slot ones) are not built. A name
resolves through the pack's name index (`NameKind::Avatar`, `ArgReader::id`) in English only, as
the world running a custom command does not know the caller's language (agent).

`avatar level <avatar_id> <level>` is official GM `BREAK` then `LEVEL` on an owned avatar, free,
through 056's `set_level_by_gm`: official `LEVEL` (`FormalAvatar::setLevelByGm`) only sets the
current avatar's level and clamps it to its promote cap, so the promote level is first raised to
the lowest `AvatarPromoteExcelConfigData` row whose `unlockMaxLevel` holds the level, as official
`BREAK` (`setPromoteLevelByGm`) does, one step at a time and never lowered. A changed level is
set with its exp at 0 (official keeps it) over the same paths an ascension and a level-up take:
the inherent proud skills and depot rows the promote level opens, the rebuilt base props,
`AvatarPropNotify` with the break level and level, `ProudSkillChangeNotify` when a proud skill
opened, an `AvatarPromoted` event for each promote step and the `AvatarLevelUp` event. A level outside 1 to the top row's cap (90 on 7.2) is refused (`level must be in
1..=<cap>`), and so is an avatar not owned (`<uid> has no avatar <id>`); levels 95 and 100 stay
with the extra level path. It answers `avatar <id> of <uid> is level <n>, promote level <p>`.
Testers use it to field own characters at a level, as the Imaginarium Theater's cast pick wants
(C-43).

`talent unlock <avatar_id> <count>` is official GM `TALENT UNLOCK <talent_id>` (`procTalent`,
`TalentComp::forceUnlockTalent`), taken by count as requested: 056's `unlock_constellations`
force unlocks each of the first `count` talents (0 to 6) of the avatar's current skill depot
list (`AvatarSkillDepotExcelConfigData.talents`, zeros skipped) that is still locked, in list
order, through official `internalAddTalent`, the same path as `UnlockAvatarTalentReq` without its
open state, order and cost checks: `AvatarUnlockTalentNotify` to the world, then each new
talent's `ProudSkillExtraLevelNotify` and `AvatarSkillMaxChargeCountNotify` in mixin order, and
the `TalentUnlocked` player event. The avatar is an owned one, by id or English name (`<uid> has
no avatar <id>`). Official removes talents only all at once (`TALENT LOCK ALL`, which also logs
the player out), so a count below the unlocked ones is refused (`<n> constellations are unlocked
already, and none are taken back`), as is one past the depot's list. It answers `unlocked <n>
constellations of avatar <id>, <count> in all`. Named after official's `TALENT UNLOCK` (agent).

`killall [all|group_id] [force]` takes official GM `KILL MONSTER ALL`'s scope bare: in a dungeon every
monster of the target's scene, elsewhere only those in the target's view (`PlayerView.visible`,
our stand-in for official's `getSurroundEntities` around the avatar, so no radius argument). With
`all` it is official `GROUP KILL_ALL_MONSTER all` (`Group::setAllMonsterKilledByGm` on every
group), the whole scene; with a group id, `GROUP KILL_ALL_MONSTER <group_id>`, that group only.
Each monster goes to zero HP through 043's `kill` under `SUB_GM`, so it dies through the normal
path (life state, 049's death pipeline with drops, group records, `ANY_MONSTER_DIE`, 047's
challenge and 051's seal battle counts); one spawned without HP or `Life` goes through
world-gadget's `kill_monster`, the pipeline straight away. It answers `killed <n> monsters`.
`SUB_GM` respects limbo as official `isSubHpLimbo` does, so a monster in its `Limbo` ability
state (the Anemo Hypostasis before its core phase) stops at its limbo floor and is not counted.
A trailing `force` is official `KILL MONSTER ALL FORCE`: the kill goes under `SUB_KILL_SELF`,
which limbo never stops, and the killer stays the current avatar. Official takes `FORCE` only on
`KILL MONSTER`; taking it with `all` and a group id too is an agent pick. A bare `killall`
keeps official's floor (human, 11-28-2026).
Agent picks: the view scope for a bare `killall` (the human asked for nearby monsters), and from
official `KILL MONSTER ALL` in every scope: `MONSTER_PARTNER` monsters are spared, a monster
outside any group (a `spawn`) dies too, and the killer is the target's current avatar, so the
kill and its drops are the player's. Named `killall` as requested, with the official name as its
alias.

`energy` fills every avatar of the target's scene team to its max energy through 042's
`add_energy` under `PropChangeReason::GM`, and a special energy gauge (Mavuika's Fighting
Spirit, Skirk's Serpent's Subtlety, 045) to its size through `add_special_energy`; an avatar has
one pool or the other, so each call fills only the pool the avatar holds. Official GM
`ENERGY INFINITE ON` loops `foreachMyAvatarInSceneTeam` but its lambda fills `context->avatar`,
the current avatar only;
filling every field avatar is an agent pick from the request. Not built: the infinite flag that
keeps it full, and official `ENERGY <elem_type> <delta>` on the current avatar. Official `ADD_ENERGY` belongs to the Muqadas
Potion activity, not to avatar energy.

`hp <percent>` (1 to 100) sets each living field avatar of the target to that percent of its max
HP through 042's `set_hp_ratio` (never below 1 HP), replying `set <n> avatars to <p>% of their
max HP`; a dead avatar stays down and the bench is untouched. Official GM `HP [avatar_id]
<delta>` changes one avatar's HP by a flat delta through `Creature::changeCurHp`; this command
exists to bring a whole team under 043's no-hurt revive cut (CMB-134), so it has no official
twin, and the flat-delta form is not built.

`kill self` takes every living field avatar to 0 HP through the damage path (`SUB_KILL_SELF`,
killed by a monster, current avatar last), so the dungeon's die prompt, revive and settle rules run
as for a real wipe. Official GM `KILL SELF` (`allAvatarDie`) keeps HP, which slips a dungeon team
back in place with no prompt, so this deliberately differs. It replies `the field team is down`,
refuses under godmode and with no current avatar in a scene.

`kill <entity_id>` is official GM `KILL ENTITY <entity_id>`: the entity of that runtime id in the
target's scene dies through `killall`'s path (043's `kill` under `SUB_GM`, the target's current
avatar the killer, so drops, group records, `ANY_MONSTER_DIE` or `ANY_GADGET_DIE` and `OnDie`
run as for a combat kill), and a monster spawned without HP goes through world-gadget's
`kill_monster`. Unlike official, which zeroes any creature, it refuses anything but a monster or
gadget (`entity <id> is not a monster or gadget`), so an avatar is never its target. It exists so
a tester can kill a summoner without its summons (WLD-317), which `killall` cannot. `kill config
<config_id>` kills the one killable member of that group config id in the target's scene: a
monster, or a gadget with HP, still alive (agent: official's `MONSTER <monster_id>` and `GADGET
<gadget_id>` forms match by excel id and kill every match; a config id names a group member).
Config ids repeat across groups, so several matches are refused and listed as `config <c> matches
entities <id> (group <g>), ...; kill one by its id`, as `worktop config` does, rather than one
killed in a group the tester never meant. It replies `killed entity <id>`; it refuses an id not in
the scene, a config with no living match, the already dead (`entity <id> is already dead`), a
gadget with no HP to take, and a monster its limbo floor stops, on the first try and after (no
`force` form; `killall force` has one). Official `KILL`'s `PARTNER` form and the excel id forms
are not built (`killall` covers `MONSTER ALL`). The node stays `command.kill`, so a holder of it
can kill any monster or gadget of the scene with its drops, not only wipe its own team.

`serverbuff add <buff_id>` pushes player-core's `AddServerBuff` intent (054) for the target's
current avatar with `secs` 0, so the seam's executor (032) runs 043's `add_server_buff`
(official `PlayerAvatarComp::addServerBuff`): an avatar row lands on the current avatar, a team
row on the team, the row's own time applies. It replies `pushed server buff <id> for avatar
<guid>`; the executor's refusal of a row of no type or an unknown id only logs, as an intent
carries no reply. No current avatar is refused. Official GM `BUFF ADD` and `BUFF ADDTEAM` call
`BuffComp::addBuff` and `PlayerAvatarComp::addTeamBuff` straight, not `addServerBuff`; this
command exists to reach the intent path, so it has no official twin.

`serverbuff del <buff_id>` pushes player-core's `DelServerBuff` intent (054) for the target's
current avatar, so the seam's executor runs 043's `del_avatar_buff` (official `BuffComp::delBuff`
on that avatar): the buff leaves the current avatar only, and a team buff stays held by the team.
It replies `pushed the removal of server buff <id> from avatar <guid>`, whether or not the avatar
held it, as an intent carries no reply. No current avatar is refused.

```rust
/// Which monsters `killall` kills.
pub enum KillScope { Scene, Group(GroupId), SeenBy(Entity) }

/// `killall`'s kill, public for the group test; returns how many died.
pub fn kill_monsters(world: &mut World, scene: Entity, scope: KillScope,
    killer: Option<Entity>, reason: HpReason) -> usize;
```

`time set <RFC 3339> | time shift <+-duration> | time reset` moves the region's game clock: the
parser (`console/time.rs`) turns the line into 035's `AdminOp::Clock`, whose `ClockOp.change` is
`SetUnixMs` (the instant the clock should read now; before 1970 is refused), `ShiftMs` (a signed
sum of `<n>d`, `<n>h`, `<n>m` and `<n>s` groups, `+7d`, `-1d12h`, `90m`, the sign optional) or
`Reset`. The router stores the result as sdk's `clock/<region>` setting (035) and every game of
the region follows it into 030's `RuntimeClock` offset, so the console and the CLI's `run -- time
...` (agent: no CLI subcommand of its own, `run` reaches it) share one path. Official 3.4 has no
GM time command: `TimeUtils::setTimeOffsetFromFile` reads one offset in seconds from
`../time_offset.txt` when the process starts, refuses a second set, and `getNow`/`getNowMs` add it
to every game-rule clock read, the Lua `os.time` excepted. Ours is the same offset, held by the
region instead of a file and changeable while running, as the request asks (agent). Moving it back
takes running worlds back with it (030); a daily or weekly stamp saved at the later clock holds
until the clock passes it, so no day or week refreshes twice (054's hold rule), and quest time
variables wait out the difference too; a connected 7.2 client keeps forward-dated state (the
resin dialog throttle) until restarted, so the reply says both (human, 11-24-2026; reworded at
the human's answer, 11-28-2026). Two `time shift` at once can lose one (035).

`suite <group_id> <suite_id>` is official GM `GROUP_SUITE ADD_EXTRA` (`procGroupSuite`): the group
must be loaded in the target's scene (`find_group`, official `Scene::findGroup`), else `group <id>
is not loaded in the player's scene`, and gains the suite through 046's `add_extra_suite`, official
`Group::addExtraGroupSuite`; a suite the script lacks is refused with 046's error. It answers
`added suite <s> to group <g>`. Official's `REMOVE_EXTRA`, `KILL_EXTRA` and `GOTO` are not built.

`dynamicgroup reg <group_id>` is official GM `DYNAMICGROUP REG` (`procDynamicGroup`,
`registerGroups` with revise level 0): it registers a `dynamic_load` group of the target's scene
through 046's `register_dynamic_group` with the target as owner, so the group loads by distance
like one a quest registered and `suite` or `group event` can then find it. A group the scene does
not hold as `dynamic_load` (any group of another scene included) registers nothing and is refused
with `group <g> is not a dynamic_load group of scene <s>`; otherwise it answers `registered dynamic
group <g> in scene <s>`. Registrations are runtime only (046), so a relog drops it and the login
clears its save. Official's `UNREG`, `DELAY`, `RELOAD` and the batch forms are not built.

`widget clearcd` (with `feature-widget`) has no official GM twin: 072's `cooldown::clear` drops
every widget cooldown group and the anchor and bonfire uses of the target, sends each group as
ready, and answers `cleared <n> widget cooldown groups`. Testers use it for a cooldown they cannot
wait out, such as one stamped before a `time reset` and saved by a world that ended first.
`widget catch <monster_id>` is ours too: it builds world-ability's `AvatarCaptureRequested` from
the target's current avatar, with Linnea's net tags (1001 to 1003), at the nearest monster of that
id the target sees, and 072's seam settles it at once as her aimed shot would (FEA-385); no
current avatar, no such monster in view or the seam's refusal (another avatar, a spent week, no
bag room) is answered as an error, a catch as `<uid> caught monster <id>`.
`widget net <monster_id>` is ours as well: the `WidgetCaptureAnimalReq` the client sends once the
slotted gadget net hits, built from the quick use slot and the nearest monster of that id the
target sees, handed to 072's handler (`capture_by_console`) as if from the target's client. Every
check runs, the skill armed by the target's own quick use (Z) first among them; only the client's
hit test is skipped. It answers `net <material> caught monster <id>` or `net <material> refused:
retcode <n>`, and sends no `WidgetCaptureAnimalRsp`, as no request is pending.

`gcg week <guest_id...>` (with `feature-gcg`) has no official GM twin (official `GCG
REFRESH_WEEK_CHALLENGE` only rolls again): 074's `week::pin_guests` makes the ids, in order, the
target's weekly guests for this week, refused with 074's `PinError` while 3308 is closed and for
an id that is no weekly guest, a repeated id or more ids than the week holds, and answers `pinned
<n> weekly guests, unlocked now: <ids>`. Testers use it to meet a given guest without waiting on
the roll or moving the clock; listed first, a guest unlocks at once.

`gcg level <invokation_level>` (with `feature-gcg`) is official GM `GCG_GROWTH LEVEL`
(`GCGBasic::onGMSetLevel`) through 074's `progress::gm_set_level`: a level with a
`GCGLevelExcelConfigData` row becomes the target's Invokation level with its exp at 0, a raise
running official `onLevelUp`'s hooks, and `GCGGrowthLevelNotify` is sent either way; it answers
`Invokation level set to <n>`, or `no Invokation level <n>` without a row. Testers lower the level
with it before `gcg week`, as a weekly guest's duel follows the level the week is pinned at.

`gcg deck <char_id,char_id,char_id> [action_card_id...]` (with `feature-gcg`) has no 3.4 console
twin (official `onGMSetDeck` takes a whole deck and deletes an invalid one): 074's
`gm_deck::set_deck` writes the characters and the named cards on the target's highest unlocked
deck slot, fills the deck to its size with fillers, gives every copy the deck uses that the target
lacks and makes the deck current, refused with 074's `GmDeckError` (3304 closed, a wrong
character count, an unknown or repeated id, a copy past the limit, a talent without its
character, too few fillers). It answers `deck <slot> set and active (valid), <n> cards given:
<card ids>`. Testers use it in place of the client's deck builder before a card or guest duel.

`areaexplore <area_id> <points>|<percent>%` (with `feature-exploration`) is official GM
`AREA_EXPLORE` through 069's `explore::set_points_by_gm`: a level 1 area of the target's current
scene gets that many explore points, or that percent of its total rounded up (ours), answered as
`area <id> set to <n> explore points`. Testers use it for an offering or reputation step gated on
an area's exploration percent.

`home level <trust_rank>` (with `feature-home`) is official GM `HOME LEVEL`
(`HomeBasicComp::setLevelByGm`): a rank with a `HomeworldLevelExcelConfigData` row becomes the trust
rank of the target's own home, its exp kept, through the seam's `home::set_level_by_gm` and 052's
`root::set_level_by_gm` in the home world, which the seam starts here first when it is not loaded
(ours: official answers `home_ptr is null` then; testers need it outside the realm). The seam sets
075's copy at once with `snapshot::on_level_by_gm`, which takes a lower rank too. A rank with no row
answers `no trust rank <n>`, a target with no realm `trust rank <n> refused: Retcode(9703)`
(`HOME_TARGE_PLAYER_HAS_NO_HOME`), else `trust rank <n> set on <uid>'s copy; an unloaded home is
started first, a failure there is only logged`. That start runs after the reply: when it fails
(the home hosted on another game, a dbgate or node error) only the copy holds the rank and the
server logs `home level <n> for <uid> copy only: <error>`, and two quick calls may reach an
unloaded home in either order. Testers use it for a realm depot or reward gated on the rank.

`gcg duel const|week|world|boss|character|quest|guide <level_id> [config_id]` (with `feature-gcg`) has
no official GM twin: 074's `duel::start_by_console` hands the target's handler the
`GCGStartChallengeByCheckRewardReq` a cat, board or guest would send, so every start check runs
and a refusal reaches the client as that request's reply. A boss level without a config takes its
boss (`duel::boss_of_level`); `guide 0 <quest_id>` plays that quest's current guide level, as
Diona's talk does for 7066505. It answers `sent the duel start of level <id> (config <c>); a refusal
shows on the client`. Testers use it for a boss whose cat they cannot reach.

`gcg hp <char_id|card_guid> <hp>` and `gcg dice <element...>` (with `feature-gcg`) act inside the
target's running duel, as official multi GM `TOKEN` (HP), `KILL` and `DICE` do: the game sends
`gcg.duel.gm` (`GcgGmReq`) for the target's `GcgActiveDuel`, and the room applies it as 076's
`Operation::Gm`, logged with the operations so a restore replays it, its packs pushed to both seats
as an operation's are. `hp` names a character by its guid, else by its character id on the target's
side, then the other side; the HP is capped at the max, and 0 defeats the character through the
same defeat flow a hit runs (`WouldBeDefeated` guards, `CharDie`, `CharacterDefeated` triggers,
the die select or the duel's end), allowed only during a Main turn, after which the turn reopens as
after a played card. `dice` replaces the target's dice with the named faces (at most 16, sorted as
a roll), sent as `GCGMsgAddDice` with `GCG_REASON_GM`. Both send a fresh `NotifyCost` during a Main
turn. The console answers `sent the change to duel <id>; a refusal shows in the server log` (or `no
card game duel running`); multi's refusal (the operation retcodes) is logged by the game. Testers
use them to defeat a character or set a roll without playing rounds for it (lane C's C-10).

`gcg hand <card_id>` (with `feature-gcg`) is official multi GM `HAND`: through the same
`gcg.duel.gm` request it puts a new card of that id into the target's hand in the running duel
(`NewCard` and `AddCards`, `GCG_REASON_GM`, then a fresh `NotifyCost` in a Main turn), refused when
the id is no action card or the hand is full. Testers use it for a single-card check instead of drawing to
the card (lane C's C-20).

`group event <group_id> <EVENT_NAME> [param1] [param2] [param3] [source]` has no official GM
twin: it lets a tester fire an event the pack never raises (a quest whose `beginExec` naming the
group is server-only data, so `EVENT_QUEST_START` never arrives). The group must be loaded in the
target's scene, as for `suite`. The event name is a script `EventType` member, any case (`no event
<name>` otherwise); the params default to 0 and the source to empty. It raises 046's `GroupEvent`
on that group through `raise` with `uid` the target and the source as `source_name` (a quest
event's source is its quest id, as 032's `NotifyGroupLua` sends it), and answers `raised
<EVENT_NAME> on group <g>`.

`group droptag <group_id> <config_id> <drop_tag> [level]` has no official GM twin either: it lets a
tester try a common chest whose tag has no `Server/ChestDrop` row at its level, which no 7.2 chest
has (every common tag has a row from level 1). The group must be loaded in the target's scene and
the gadget standing (`group <g> has no gadget <c> standing` otherwise). 048's `set_chest_drop_tag`
drops the chest's `chest_drop_id`, sets the tag and, when given, the level the row is picked at;
any chest but a common one is refused (`gadget <c> of group <g> is not a common chest`). It
answers `chest <c> of group <g> now drops <drop_tag>`; the change lasts until the chest respawns.

`group setvar <group_id> <name> <value>` is official GM `GROUP SETVAR` (`Group::setVariableValue`):
046's `set_variable` on a variable the group's script declares, so its `VARIABLE_CHANGE` triggers
run as if a script had written it. The group must be loaded in the target's scene. It answers
`set <name> of group <g> to <value>`; an undeclared name answers world-group's error.

`group reload <group_id>` is official GM `GROUP UNLOAD` (`unloadGroupByGm`) then `GROUP LOAD` in one
call: a loaded group is unloaded with `UnloadReason::Gm`, which saves it, then `find_or_load_group`
finishes that unload and loads it again from its save, so its `GROUP_LOAD` triggers run on the
suites it was saved in. A group the scene would not load now (dead, a `dynamic_load` group not
registered, a load strategy that refuses it) answers `group <g> does not load in the player's scene
now`; else `reloaded group <g>`. Testers use it for a load trigger whose group loaded before the
suite holding the trigger was reached.

`group suite <group_id> <suite_id>` is official GM `GROUP REFRESH <group_id> <suite>`
(`Group::refresh` with a suite): it refreshes a group loaded in the target's scene to that suite
through 046's `refresh` with `SuiteRef::Index`, the path script `RefreshGroup` takes (chest records
cleared, its `GROUP_WILL_REFRESH` and `GROUP_REFRESH` triggers run). Unlike `suite`, which adds an
extra suite, it replaces the group's main suite. A suite the script lacks answers 046's `suite <s>
does not exist`; else `refreshed group <g> to suite <s>`, or, when the current suite bans a refresh
and 046 defers it, `group <g> stays on suite <m> (ban_refresh); its next refresh goes to suite
<s>`. Testers asked for it (lane C8) to put a group back on a suite a quest exec left.

`worktop <config_id|entity_id> <option_id>` selects a worktop option for the target as if its
client sent `SelectWorktopOptionReq`: 048's `select_by_gm` runs the request's own checks (the gadget
visible to the target and within reach, a worktop, the guest rule, the option offered) and on
success raises `EVENT_SELECT_OPTION` on the gadget's group and emits `WorktopSelected` for quests
and watchers; no `SelectWorktopOptionRsp` is sent. A number whose category bits name a gadget
(`4 << 27`, the 7.2 client's layout) is an entity id; any other is a config id, resolved among the
worktops of the target's scene: none answers `no worktop <c> in the player's scene`, more than one
lists their entity ids to pick from. A refusal answers `worktop <e> refused option <o>:
<retcode>`; else `selected option <o> on worktop <e> (config <c> of group <g>): raised
EVENT_SELECT_OPTION`, or `... which is in no group: no event raised`. Official GM `GROUP
WORKTOP_SELECT <group_id> <config_id> <option_id>` calls `WorktopComp::selectOption` directly, past
the visibility and distance checks; this one keeps them, as asked (lane A13's A-32, a worktop
whose prompt the 7.2 client does not draw).

`leveltag <level_tag_id>` is official GM `LEVEL_TAG CHANGE` (`procLevelTag`):
`changeToTargetLevelTag` with `is_check_cd` false, its default, so 039's `change_level_tag` on the
row's scene without the series cooldown. The tags are the world owner's, so only a target in its
own world (`<uid> is not in their own world`), as official changes the player's own; an id with no
row is refused (`no level tag <id>`), an active one with 039's error. It answers `changed level tag
to <id>`. Official `LEVEL_TAG LIST` is not built.

`randtask <rand_task_id>` is official GM `RANDTASK TRYCREATE` (`tryCreateRandTaskByGm`): a task
with a row and a pattern script, the player in a big world scene inside a random task zone with a
possible point; the scene's tasks are cleared, then the task spawns at the point nearest the
avatar (the seam's `create_rand_task_by_gm`, QST-128). It answers `spawned rand task <id>`, or
the refusal. Official `RANDTASK CLEAR` and `REFRESH` are not built.

`dailytask set <daily_task_id...>` is official GM `DAILYTASK` (`PlayerDailyTaskComp`'s GM
calls): `CLEAR`, then `ADD` of each id, through 060's `daily::set_by_gm`. The held commissions
go as a refresh clears them (quest tasks' parents cancelled, scene groups unregistered, vars
kept), then the given ids are held with their level's reward and started as a refresh starts
them, so a quest task's step is accepted through `DAILY_TASK_START`, and the list is broadcast.
Official `CLEAR` zeroes the last refresh time, so the next login would draw a new day over the
added tasks; `set` stamps the refresh as now instead (agent), and a relog the same day keeps
them. The refresh count and the pools are left alone. An id with no row is refused (`no daily
task <id>`) before anything changes, as is a target in another player's world. It answers `set
the daily tasks of <uid> to <ids>`. Named `set` as requested, since official has no one-step
form; official `CLEAR`, `REFRESH`, `ADD`, `FINISH`, `ADDSURE`, `ADDPOSSIBLE`, `SETVAR`,
`SET_CYCLE_REFRESH`, `SETWEIGHT` and `REMOVEWEIGHT` are not built (QST-275).
`dailytask claim` is Katheryne's score reward talk (official `onFinishTalk`, whose simulation GM
also calls `takeScoreReward`) through 060's `daily::claim_by_gm`: the day refreshes if due, then
the reward is taken with every check (own world, the day's commissions finished, not taken yet)
and `DailyTaskScoreRewardNotify` sent. It answers `claimed the daily score reward of <uid>`, or
the refusal's retcode.
`dailytask resetvar [daily_task_id]` is official GM `DAILYTASK RESETVAR` through 060's
`daily::reset_vars_by_gm`. Official never clears daily task vars (not at a refresh, not on
`CLEAR`), so this is the only way back to 0: every index the task holds is set to 0 through the
var write (one `TaskVarNotify` each, the var conditions rechecked), the list kept. Without an id
every task holding vars is reset; a task with no vars changes nothing. A task with vars but no
row stops the reset with `FAIL`, as official. It answers `reset the daily task vars of <uid>`
(with `for <id>` when one is named), `no daily task vars of <uid>` (same suffix) when nothing was
held, or the refusal's retcode.

`daily refresh` has no official GM twin: 054's `daily::force_refresh` runs the target's daily
reset now (one `DailyRefresh` with `boundaries` 1, `bought_today` cleared, the monthly audit roll
when the month moved on, the resin and `ServerTimeNotify` packets, the audit auto pass) and saves
now's boundary over the one it held, even one on a later day. 054's later clock rule still holds
such a save at login and at the boundary timer; this is how a tester clears one a `time shift`
then `time reset` left. It is not everything a crossed boundary undoes: the monthly audit roll
never moves back, and feature stamps the shift pushed forward (forge's `last_point_refresh`)
still hold. It answers `refreshed the day of <uid>; its saved reset was at <ms> ms`. Online
targets only, as every custom command, since the offline op is not built.

`dungeon <dungeon_id>` is official GM `DUNGEON <id>` (`procDungeon`'s last branch):
`PlayerDungeonComp::enterDungeon` with point 0 and no level config, so the seam's
`enter_by_gm`: the same `enter_checked` a `PlayerEnterDungeonReq` runs (the player's own checks,
then 050's), without the request's entrance check; leaving returns the player where they stood
(050's return point without an entrance). It answers `entering dungeon <id>`, or `cannot enter dungeon <id>:
<retcode>`. Official's position arguments and the `QUIT`, `CLEAR`, `COUNT` and other subcommands
are not built.

`dungeonteam <dungeon_id>` has no official GM twin: it forms the host's co-op lobby for a dungeon
the 7.2 client offers no lobby for (an effigy V2 dungeon has no entry point), through 050's
`candidate::form_by_gm`: the create's checks without the entrance, then every other connected
world player an invite would reach and at or above the dungeon's `limitLevel`, all ready with
their slots filled, and the team info notify the create sends. The next `dungeon` or
`actdungeon` entry of that dungeon by the host takes the whole team. It answers `formed a ready
team of <n> for dungeon <id>`, or `cannot form a team for dungeon <id>: <retcode>`.

Other plans' permission nodes, checked by their own code and listed by `help` under
"other nodes": `testing.widget.ignore_cd` (072, the widget cooldown bypass).

### Tokenizing and targets (`args.rs`)

```rust
/// Splits on ASCII whitespace; "double quotes" group, \" escapes a quote.
pub fn tokenize(line: &str) -> Result<Vec<String>, ArgError>;

pub struct ArgReader<'a> { args: Vec<&'a str>, at: usize }   // a Vec, so `flag` can remove
impl<'a> ArgReader<'a> {
    pub fn u32(&mut self, what: &'static str) -> Result<u32, ArgError>;
    pub fn opt_u32(&mut self, what: &'static str, default: u32, range: RangeInclusive<u32>)
        -> Result<u32, ArgError>;
    pub fn f32(&mut self, what: &'static str) -> Result<f32, ArgError>;
    pub fn word(&mut self, what: &'static str) -> Result<&'a str, ArgError>;
    /// A decimal id, or a name looked up in the pack's name index for `kind`.
    pub fn id(&mut self, what: &'static str, kind: NameKind, names: &Names<'_>)
        -> Result<u32, ArgError>;
    /// A sub quest id, or a quest name taken to its main's first sub quest (finish refuses it).
    pub fn quest(&mut self, action: QuestAction, names: &Names<'_>) -> Result<u32, ArgError>;
    /// Removes `--<name>` wherever it stands among the unread args; true when it was present.
    pub fn flag(&mut self, name: &'static str) -> bool;
    pub fn rest(&mut self) -> &[&'a str];
    pub fn finish(self) -> Result<(), ArgError>;  // TrailingArgs when anything is left
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ArgError {
    #[error("missing {0}")]
    Missing(&'static str),
    #[error("{what} must be a number, got {got}")]
    NotANumber { what: &'static str, got: String },
    #[error("{what} must be in {min}..={max}")]
    OutOfRange { what: &'static str, min: i64, max: i64 },
    #[error("unexpected {0}")]
    TrailingArgs(String),
    #[error("unclosed quote")]
    UnclosedQuote,
    #[error("unknown choice {0}")]
    UnknownChoice(String),
    #[error("no {what} is called {name}")]
    UnknownName { what: &'static str, name: String },
    #[error("{name} could be {}", .candidates.join(", "))]
    AmbiguousName { name: String, candidates: Vec<String> },
    #[error("{name} is main quest {main}; finish one of its sub quests: {}", .subs.join(", "))]
    MainQuestName { name: String, main: u32, subs: Vec<String> },
}
```

### Names (`args.rs`)

The pack ships a compact name index built from the 7.2 text maps (018), so an argument that is
not a number is looked up by name:

```rust
use open_shen_resources::{Lang, NameIndex, NameKind, NameMatch};

/// The pack's name index, the language the caller reads, and the quest tables for quest names.
pub struct Names<'a> { pub index: &'a NameIndex, pub lang: Lang, pub quests: &'a QuestTables }
```

- Matching is 017's `lookup`: case and runs of whitespace are ignored, and exact names come
  before prefixes. `One` is that id. `Many` answers `AmbiguousName` with the first five of its
  fits (id order) as `name (id)`; `None` answers `UnknownName`.
- Gadget names are the untranslated `jsonName` (018), the same in every language. Scene names
  are dungeon names under their `sceneId` plus each scene's untranslated `scriptData`. About half
  the monsters have a name (those with a `describeId`); the rest take an id.
- A quest name is a main quest title, so it resolves to a `MainQuestId`, while `quest accept` and
  `quest finish` take a sub quest id. `quest accept <name>` accepts the main quest's first sub
  quest (`QuestTables::subs_of(main)`, lowest `order`), which is how the main quest starts.
  `quest finish <name>` answers `ArgError::MainQuestName`, listing the main's sub quest ids, since
  only the caller knows which step to finish. A decimal argument stays a sub quest id, so an
  ambiguous title lists each main by its first sub quest id (`main <id>` when it has none), and
  a title whose main has no sub quests answers `UnknownName` for both actions.
- Multi-word names are quoted (`give "Mystic Enhancement Ore" 10`).
- The language is the caller's client language when the pack carries it (`NameIndex::has`;
  player callers, from the `ClientLanguage` component 031 keeps from
  `PlayerLoginReq.language_type` and `PlayerSetLanguageReq`), else `[game.console] language`
  (default `EN`, parsed into a `Lang` at startup, an unknown name failing the config load).
  The stdin operator and token callers use the config language.
- `give`, `spawn`, `quest`, `tp`'s scene and `avatar add` take names; ids keep working
  unchanged.

Line grammar, the same in every frontend (agent, after Grasscutter's `@uid`):

```
line    = [ "/" | "!" ] name { arg } [ "@" uid ] { arg }
```

A leading `/` or `!` is dropped. For a `Player` or `Online` command, one token of the form
`@<digits>` anywhere after the name sets the target for this line and is removed before parsing;
a `TargetRule::None` command keeps it as an ordinary argument, so `announce 30 ask @10001 for
help` announces all five words (agent). Without it, the target is the caller's
remembered `target`, else the caller itself (players only). `target <uid>` remembers a target for
the caller (per player, in that player's chat worker's `TargetMemory`; per process for stdin);
`target off` forgets it. A stdin line for a `Player` or `Online` command without any target is
`ArgError::Missing("@uid")`. A token of the form `--<word>` is a flag, read by the command's
parser with `ArgReader::flag`; an unknown flag is `TrailingArgs`.

### Permissions

Checked by the frontend before anything is sent (agent): the broker is trusted, so executors do
not check again.

```rust
/// The node the caller must hold for `spec` aimed at `target`.
pub fn required(spec: &CommandSpec, caller: &Caller, target: Option<Uid>) -> Vec<PermissionNode>;
```

- The spec's `node` always.
- `<node>.others` when the target is a player other than the caller, Grasscutter's targeted
  permission, which lets an operator hand out self-only cheats for testing. A console or token
  caller has no uid, so every target is another player and both nodes are required; `command.*`
  or `*` covers both.
- A flag's own node when the flag is given (`command.quest.force`).
- Each required node goes through 003's `PermissionSet::allows`, so a negated node in the set
  refuses it whatever grants it: `command.*` with `-command.give.others` gives self-only `give`.
- `help` lists only commands whose `node` the caller is allowed; `help` and `target` need
  nothing.
- Player callers: `AccountPermissions` on their entity (031). The console caller holds
  `PermissionSet::all()` (`*`). `RunCommand` callers: the permission set the token carries (035).
- The same set is the `held` set an `Account` spec passes to `AdminRouter::set_permissions` or
  `replace_permissions`, so 035's grant guard lets a caller grant only nodes it holds; the console
  may grant anything.
- A refusal replies `You do not have the permission <node>, which this command needs.`

Audit: every chat, stdin and `RunCommand` line that reaches a decision leaves one row in 035's
audit table. A routed op or account call is recorded by the router method itself. A permission
refusal and a `Local` run are recorded by the frontend with
`open_shen_transport::admin::audit::record(&broker, entry)` (caller, command name, target,
outcome), awaited before it replies; a failed append only logs `warn!` (035). Builtins and parse
errors leave none.

### The shared path (`frontend.rs`)

```rust
pub struct LineInput<'a> {
    pub caller: Caller,
    pub permissions: &'a PermissionSet,    // the stdin operator passes PermissionSet::all()
    pub remembered: Option<Uid>,
    pub names: Names<'a>,
    pub remote: &'a RemoteCommands,         // custom commands other game servers registered
    pub line: &'a str,
}

pub enum LineResult {
    /// Needs the router; the frontend awaits it off the world task.
    Route(AdminRequest),
    /// Answered locally: help text.
    Reply(Vec<String>),
    Invalid { error: String, usage: Option<&'static str> },
    SetTarget(Option<Uid>),
    /// Refused before anything was sent; the frontend writes the audit row.
    Denied { command: String, target: Option<Uid>, node: PermissionNode },
    Unknown(String),
    /// A `Local` spec: the frontend runs it on this process with `RuntimeEnv`.
    Local { command: &'static str, exec: LocalExec, args: Vec<String> },
    /// An `Account` spec: the frontend awaits the router call with `permissions` as `held`.
    Account(AccountCall),
}

/// Pure: tokenize, resolve the target, look up the spec (local, then remote), check
/// permissions, parse.
pub fn run_line(registry: &CommandRegistry, input: LineInput<'_>) -> LineResult;

/// Lines a finished request prints; errors become one line, "error: ...".
pub fn render(result: Result<AdminOutcome, AdminError>) -> Vec<String>;
```

`run_line` is a pure function so every rule above is unit tested without a world.

### Commands other game servers registered (`remote.rs`)

Composed servers may differ, and a rolling upgrade mixes builds (008), so a custom command runs
only where it is registered:

```rust
// node.proto's message (028); one per custom spec, stock commands are on every game.
use open_shen_transport::proto::{CommandInfo, CommandTargetRule};

/// `None` travels as `COMMAND_TARGET_RULE_SERVER`; `COMMAND_TARGET_RULE_NONE` (0) is unset (010).
impl From<TargetRule> for CommandTargetRule { /* None -> SERVER, Player, Online */ }
/// An unset or unknown rule is an error; `from_listing` skips that row, and a `SERVER` row, with
/// `warn!`, since a custom command runs on its target's world.
impl TryFrom<CommandTargetRule> for TargetRule { /* .. */ }

pub fn command_info(spec: &CommandSpec) -> CommandInfo;

/// Rows keyed by name and alias in any case; a name always beats another row's alias, and on an
/// alias clash between two rows the first row wins.
pub struct RemoteCommands { rows: Vec<RemoteCommand>, by_name: HashMap<String, usize> }
struct RemoteCommand { info: CommandInfo, target: TargetRule, servers: BTreeSet<ServerId> }
impl RemoteCommands {
    /// A non-zero retcode is refused, so a failed refresh keeps the previous table.
    pub fn from_listing(listing: ListCommandsRsp) -> Result<Self, Retcode>;
    pub fn get(&self, name: &str) -> Option<(&CommandInfo, TargetRule, &BTreeSet<ServerId>)>;
    pub fn registered_on(&self, name: &str, server: ServerId) -> bool;
}
```

- At start the game passes `command_info` of every `Custom` spec to `Presence::start`'s `commands`
  argument (028), which sends them in its registration, and the console fetches
  `R.node.commands.list` into `RemoteCommands`, refreshed every 30 s and once on a name it does not
  know, at most every 5 s (`UNKNOWN_REFRESH_GAP`), since any player can chat one (agent).
- `run_line` finds a name in the local registry first, then in `RemoteCommands`. A remote name
  parses into `AdminOp::Custom { name, args }` with the info's node and target rule, checked as
  any spec is. `name` is the matched row's canonical `CommandInfo.name` (lowercase, as the game's
  registry guarantees), never the typed token, since node's `command.servers` compares names and
  aliases case-sensitively.
- 035's router sends a `Custom` op to the target's game only if node lists the name for that
  game; otherwise it answers `AdminError::UnknownCommand("<name> is not registered on game
  <id>")` without sending. A game that receives a `Custom` it does not know (the table was
  stale) answers the same error. A game executes a received `Custom` by canonical name only
  (`CommandRegistry::custom` skips aliases), so a name that is another row's alias on that game
  answers `UnknownCommand` and never runs that row's command. Node's `command.servers` must
  likewise match names only for a `Custom` route (035/028).
- `RunCommandReq` from the gRPC API arrives on `R.game.{id}.admin.run` of the one game 035's
  router picked from `R.node.command.servers` (the target's game when it registered the command,
  else the lowest id), which parses it with its registry plus `RemoteCommands`.

### Chat frontend (`chat.rs`)

```rust
/// One player's remembered `target`, kept by that player's chat worker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TargetMemory(Option<Uid>);
impl TargetMemory { fn get(self) -> Option<Uid>; fn apply(&mut self, change: TargetChange); }

/// `[game.console] chat`; false makes the executor drop every `ContactMessage`.
#[derive(Resource, Clone, Copy, Debug)]
pub(crate) struct ChatFrontend { pub enabled: bool }

pub(crate) fn contact_profile(config: &ConsoleConfig) -> ContactProfile;
/// `PlayerLoginReq.language_type` to its text map; `None` for `NONE` and unknown values.
pub(crate) fn text_map(language: LanguageType) -> Option<Lang>;
/// Output lines joined by `\n` into chat messages, at most `MESSAGE_CHARS` each.
pub(crate) fn split_reply(lines: &[String]) -> Vec<String>;
```

`chat.rs` is compiled only with the `feature-social` Cargo feature (022); without it the chat
frontend is absent and stdin and the admin CLI remain.

- `WorldPreset` inserts `contact_profile` (066's `ContactProfile`) and `ChatFrontend` from
  `[game.console]`: nickname `contact_name` (default `"Server"`), `head_avatar_id` and
  `name_card_id` from config (default the traveler's icon and the starting name card 210001),
  signature `"Type help"` (agent). The
  contact keeps uid 99, below every real uid (`dbgate.first_uid`, 014), so no player can ever hold
  it. 066 lists the contact first in the friend list, always online, and keeps its chat history.
- The executor of 066's `ContactMessage { uid, text }` (mechanism 2, registered by `game-seam`
  when `feature-social` is registered) hands the line, with the player's `ClientLanguage`, to
  that player's chat worker through a bounded channel (4 lines) held in a `ContactLines`
  component; the first line creates both, the worker spawned on `RuntimeEnv.audits` from a
  deferred effect, which takes the login's `OnlineEntry.epoch`. A full channel answers `busy:
  wait for the last answer` at once (agent). Chat workers run on `RuntimeEnv.audits`, so
  shutdown drains them.
- The worker runs one line at a time, so a `target` is seen by the next line and answers keep
  line order (agent; this replaces answering `Reply` and `SetTarget` in the same settle). Per line:
  the caller is `Caller::Player(uid)`, the permissions are the locator's
  `OnlineEntry.permissions` read then, the language is `text_map` of the client language when
  the pack's name index has it (else `[game.console] language`), the remembered target is the
  worker's `TargetMemory`; `Console::execute` (parse, check, route with `reply_timeout_ms`,
  render), then the locator entry's world and `world.run` to call `contact::reply` per chunk. A
  line or answer whose login ended (no locator entry, or another epoch) is dropped, logged at
  `debug!`, so a worker left from an earlier login never runs in a newer one. A `Login` player
  hook, which a rebind of the same entity runs too, removes `ContactLines`, so the next line
  starts a worker on the new epoch. The worker ends when the channel's sender is gone (logout or
  a new login).
- Replies: `split_reply` joins the output lines by `\n` into messages of at most 500 characters
  (`MESSAGE_CHARS`), cutting a longer line, at most 10 per command; longer output keeps the first
  10 with the last cut to end in `\n... (truncated)` (agent). 066 turns each into a
  `PrivateChatNotify` from uid 99 and keeps it in the contact's history.

Ordering per caller: 066 sends the echo of the player's own line and `PrivateChatRsp`, then pushes
`ContactMessage`; the reply notifies arrive afterwards, in output order.

### Stdin frontend (`stdin.rs`)

```rust
#[derive(Clone)]
pub struct ConsoleHandle {
    registry: Arc<CommandRegistry>,
    router: AdminRouter,
    broker: Broker,             // node fetches and the frontend's own audit rows
    server: ServerId,
    env: RuntimeEnv,            // Local specs and the name index
    remote: Arc<RwLock<Arc<RemoteCommands>>>,   // std; refreshed from node every 30 s
}

/// Reads lines until EOF or shutdown; prints each reply line to stdout.
pub async fn run_stdin(handle: ConsoleHandle, shutdown: CancellationToken);
```

The caller is `Caller::Console { server }`. Lines are read with `tokio::io::stdin` through
`BufReader::lines`; there is no prompt or line editor, since log lines share the terminal (agent).
EOF ends the loop quietly, so a container without a TTY does not spin. One command runs at a time;
a second line waits for the first. `Local` specs run with the handle's `RuntimeEnv`; `Account`
specs pass `PermissionSet::all()` as `held`.

### Executor (`serve.rs`, `exec.rs`)

`serve.rs` serves, on each game process:

| Subject | Delivery | Message | Behaviour |
|---|---|---|---|
| `R.game.{id}.admin.command` | direct | `AdminCommandReq { uid, caller, op }` | run `op` on the uid's world; `QuestReport` (uid 0) runs here |
| `R.game.{id}.admin.run` | direct, no queue group | `RunCommandReq { caller, permissions, target_uid, line }` | `run_line` with the given permissions, then `AdminRouter::run`, the account call (`held` is the carried set) or the `Local` function here |
| `R.game.server.announce` | topic, fan-out | `ServerAnnounce { text, seconds, config_id }` | `ServerAnnounceNotify` to every online player |

`admin.command`: a `QuestReport` op needs no player (035 sends it with uid 0), so it is answered
first: `commands::quest_report(env, json, main_id)` over this process's `RuntimeEnv`, the lines
in `AdminCommandRsp.output`. Every other op: `locator.get(uid)`; absent is `AdminError::NotHere`,
which makes the router locate again once (035). Present: `world.run(|cx| exec(cx.world, entity,
&op))` and the outcome lines in `AdminCommandRsp`.

```rust
/// Runs one online op; the caller already resolved `player` in this world.
pub fn exec(world: &mut World, player: Entity, op: &AdminOp) -> Result<Vec<String>, ExecError>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ExecError {
    #[error("rejected with retcode {0:?}")]
    Rejected(Retcode),
    #[error("{0}")]
    Custom(String),
    #[error("op {0} does not run on a game server")]
    WrongServer(&'static str),
    #[error("spawn failed: {0}")]
    Spawn(#[from] SpawnError),
}
```

Dispatch, each a call into the owning crate as a transaction (032 mechanism 5), so a rejected op
changes nothing:

| Op | Call | Output |
|---|---|---|
| `GrantItems` | `item::grant(.., ActionReason::Gm)` | `gave 1000 x 202 to 100000001` |
| `Teleport` | `begin_transfer(.., TransferDest::Pos { .. }, TransferReason::Gm)`, keeping the avatar's rotation as official GM `GOTO` does | `teleported to scene 3 (x, y, z)` |
| `Spawn` | `spawn_monster` (its `affixes` joining the excel's, official GM `-X`) or `spawn_gadget` at the `CurrentAvatar`'s `Transform`, `count` times; a failure despawns the earlier ones, a monster's weapons too | `spawned 3 x 21010101` |
| `SetProp` | bounds check, then `set_prop`, a currency or debt prop, or a stamina prop (below) | `set PROP_PLAYER_LEVEL to 60`, the value read back |
| `UnlockMap` | 057 `scene_progress::unlock_all(.., scene)` (every point but the doors a quest owns) for every scene of 017's scene table, summing the points and areas, each of its `Unlocked::events` emitted from its own `defer` call so the settle guard drops none, then `scene_progress::open_all` | `unlocked 312 points, 94 areas, 40 map areas` |
| `Godmode { on }` | insert or remove 042's `GmInvincible` on the player entity | `godmode on` |
| `Quest { force }` | `force_accept(.., Gate::Skip` with `force`, else `Gate::Honour)` or `force_finish` | `finished quest 35104`; a blocked main lists its block reasons |
| `Heal` | per field avatar of the player (041's `team::on_field`, official GM `REVIVE`'s team): `revive(e, ReviveHp::Ratio(1.0), HpReason::AddGm)` when dead, then `heal(e, HealAmount::MaxHpRatio(1.0), HpReason::AddGm)` | `healed 4 avatars` |
| `GrantProduct` | `grant_product(.., Product::Mcoin { config_id })`, `Card` or `BattlePass` (its `config_id` ignored) | `granted product 2 to 100000001`, `granted the paid battle pass to 100000001` |
| `Custom { name, args }` | the registry's `CustomExec`, by canonical name only; a name this game does not have, or has only as an alias, is `AdminError::UnknownCommand` | its lines |
| anything else (`QuestReport` never reaches `exec`) | none | `WrongServer` |

`prop` takes any `PlayerProp` name `PlayerProp::from_name` knows, the full table, not a short list.
The 12 currency props and the 2 stamina props are set too (human, 2026-11-19: "Build them"),
bounded to the `u32` range where `PlayerProp::bounds()` names none (Resin keeps 0 to 2000). A
currency prop above the held count grants the difference on its virtual item through
`check_grant` and `grant` under `ActionReasonType::GM`, as official GM `SCOIN` runs
`checkAddItem` and `addItem`, so a debt is repaid first; below it pays the difference through
`check_cost` and `pay`, which refuse while a debt is held, as official `checkSubScoin`. A refusal is
`Rejected` with the bag's code; Genesis (`PLAYER_MCOIN`) refuses to rise (`FAIL`), since `grant`
never adds it. A debt prop (`PLAYER_WAIT_SUB_*`) writes player-core's `CurrencyDebt` through
`item::set_debt`. `CUR_PERSIST_STAMINA` moves by the difference through world-combat's
`change_avatar_stamina` on the current avatar (`force_zero_die` false, as official GM `STAMINA`
calls `Avatar::changeStamina`; `change_stamina` when there is no current avatar), so it stops at
the stamina limit and a swimming team at 0 drowns; `CUR_TEMPORARY_STAMINA`, which no official path sets, is written as given through
`set_temporary_stamina`. The reply reads the prop back, so a capped or repaid value shows.
`GmInvincible` is a runtime marker on the player entity (not saved, so off after a relog); 042's
`change_hp` refuses damage to every avatar of a player that carries it, so an avatar added under
godmode is covered with no system here.

`set_prop` cannot fail, so the executor refuses a value outside `PlayerProp::bounds()` (054's
table; `None` means unbounded) with `Rejected(Retcode::FAIL)` and a reply naming the bound before
calling it. A `SpawnError` (unknown id, no free
entity id) becomes `ExecError::Spawn`, naming which spawn of the `count` failed.

Change notifies from the call go out with the world's normal flush, so the target's client sees a
grant exactly as it sees a chest reward.

Announcements: the receiving game pushes, to each online player of each world through
`world.run`, `ServerAnnounceNotify { announce_data_list: [AnnounceData { config_id,
center_system_text: text, count_down_text: text, begin_time: now, end_time: now + seconds,
center_system_frequency: 1, count_down_frequency: 1 }] }`. Which text field the 7.2 client draws is
an in-game check. `config_id` is chosen by the router so that every server shows one announcement
once.

### Config

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default)]
pub struct ConsoleConfig {          // [game.console]
    pub chat: bool,                 // true; false makes the executor ignore ContactMessage
    pub stdin: bool,                // true; the stock binary skips run_stdin when false
    pub contact_name: String,       // "Server"
    pub contact_avatar_id: u32,     // 10000005, ContactProfile.head_avatar_id
    pub contact_name_card_id: u32,  // 210001, ContactProfile.name_card_id
    pub reply_timeout_ms: u64,      // 10000
    pub language: String,           // "EN"; name lookups for callers with no client language
}
```

### Custom commands from a composed server

```rust
GameBuilder::stock()
    .command(CommandSpec {
        name: "rain", aliases: &[], usage: "rain <seconds>", summary: "start rain",
        node: "command.rain", target: TargetRule::Online,
        kind: SpecKind::Custom(my_weather::rain_command),
    })
```

The game reports `rain` to node with its registration, so any game's console can parse it, and
the router sends it only to a target whose game registered it (above). Game servers in one region
may be built with different commands. `CommandSpec`, `SpecKind` and `GameBuilder::command` are
part of the versioned plugin interface (022), so a change to them is a `CHANGELOG.md` entry.

## Persistence

None. `TargetMemory`, `RemoteCommands` and the console's remembered target are runtime only.

## Events and intents

- Executes 066's `ContactMessage` intent (mechanism 2).
- Pushes 054's `AddServerBuff` (`serverbuff add`) and `DelServerBuff` (`serverbuff del`); otherwise the work each op does raises the
  owning crate's own events.

## Packets

Sent: `ServerAnnounceNotify`; the replies from uid 99 are `PrivateChatNotify`s sent by 066's
`contact::reply`. Handled: none directly; `PrivateChatReq` and `GetPlayerFriendListReq` stay with
066, which pushes `ContactMessage`. Order: the echo and `PrivateChatRsp` from 066, then the reply
notifies in output order.

## Data

`NameIndex` (pack `Index/Names/<LANG>.json`, built by 018, loaded by 017; 15 languages). In the
7.2 dump the names live in the `TextMap_Medium<LANG>` set. Coverage on 7.2 English (018's
table): items through `nameTextMapHash` (nearly all), avatars all 169, monsters 1,871 of 3,518
through `describeId`, gadgets only as untranslated `jsonName` (no gadget `nameTextMapHash`
resolves), quests as main quest titles keyed by main quest id (2,661 of 4,543), scenes as dungeon
names under their `sceneId` plus untranslated `scriptData`. An entry without a name is typed by
id. Item, monster, gadget, quest and prop ids are validated by the crate each op calls, and an
unknown id comes back as a `Rejected` retcode the reply names.

## Tests

Unit tests:

- `args.rs`: `quoted_words_stay_together`, `an_escaped_quote_is_kept_inside_a_quoted_word`,
  `an_unclosed_quote_is_an_error`, `a_missing_count_takes_the_default`,
  `a_count_over_the_limit_is_out_of_range`, `leftover_arguments_are_refused`.
- `registry.rs`: `a_command_is_found_by_any_alias_in_any_case`,
  `a_duplicate_alias_fails_the_build`, `a_command_with_an_unparsable_node_fails_the_build`,
  `a_custom_command_without_a_target_fails_the_build`,
  `a_local_or_account_command_with_a_target_fails_the_build`,
  `a_custom_command_runs_by_its_name_in_any_case_but_never_by_alias`,
  `help_lists_only_commands_the_caller_may_run`.
- `frontend.rs`: `a_leading_slash_or_bang_is_ignored`, `an_at_uid_anywhere_sets_the_target`,
  `a_player_without_a_target_targets_themselves`, `a_remembered_target_is_used_until_target_off`,
  `targeting_another_player_needs_the_others_node`, `the_console_needs_no_permission_nodes`,
  `a_stdin_line_without_a_target_for_a_player_command_is_refused`,
  `give_parses_into_a_grant_of_one_item`, `spawn_gadget_parses_into_a_gadget_spawn`,
  `mail_attachments_parse_as_item_and_count_pairs`, `an_unknown_command_suggests_help`,
  `recharge_parses_into_a_product_grant`, `prop_and_setprop_are_one_command`,
  `prop_takes_the_name_with_or_without_its_prefix`, `godmode_parses_on_and_off_only`,
  `permission_set_parses_into_an_account_call` (the parser tests live in `commands.rs`),
  `a_local_command_with_bad_arguments_answers_its_usage_before_it_runs`,
  `server_wide_commands_route_without_a_target_or_the_others_node` (an `@uid` stays in
  `announce`'s text and `permission`'s set),
  `a_negated_node_refuses_what_a_wildcard_grants`, `force_needs_its_own_node`,
  `quest_report_without_live_is_refused`, `a_remote_custom_command_parses_with_its_reported_node`,
  `an_unknown_name_everywhere_suggests_help`.
- `args.rs` (names, over a small test index): `a_name_resolves_to_its_id`,
  `an_exact_name_beats_a_longer_prefix`, `an_ambiguous_prefix_lists_five_candidates`,
  `an_id_skips_the_name_lookup`, `a_quoted_multi_word_name_resolves`,
  `a_flag_is_read_wherever_it_stands`, `a_quest_name_accepts_the_first_sub_quest_of_its_main`,
  `finishing_by_quest_name_lists_the_sub_quests`.
- `remote.rs`: `a_custom_command_is_registered_only_on_the_servers_that_reported_it`,
  `target_rule_none_travels_as_server`,
  `a_row_without_a_player_target_is_skipped`, `a_name_beats_another_rows_alias`,
  `a_refused_listing_is_an_error`.
- `chat.rs`: `long_output_is_split_into_500_character_messages`,
  `output_past_ten_messages_is_truncated`, `the_contact_profile_is_filled_from_config`,
  `a_contact_message_with_chat_off_is_ignored`, `a_first_contact_message_starts_the_worker`,
  `a_full_line_queue_answers_busy`, `a_target_is_remembered_until_target_off`,
  `every_client_language_reads_its_own_text_map`,
  `a_chat_line_is_checked_against_the_players_online_permissions`,
  `a_dead_worker_is_replaced_by_the_next_line`,
  `a_worker_from_an_earlier_login_neither_runs_nor_answers`.
- `handle.rs`: `unknown_names_fetch_the_command_table_at_most_once_per_gap`,
  `a_refusal_writes_one_audit_row`, `a_local_run_writes_one_audit_row`,
  `an_account_call_passes_the_callers_own_set_as_held`, `a_refresh_replaces_the_table` (through
  `Console::refresh`).
- `commands.rs` (test world over the fixture pack plus a Xingqiu row and name):
  `avatar_add_obtains_a_new_avatar` (the `AvatarAddNotify` included),
  `avatar_add_takes_an_english_avatar_name`,
  `avatar_add_refuses_a_player_still_on_the_born_screen`,
  `avatar_add_refuses_an_owned_or_unknown_avatar_and_a_bad_line`,
  `lockpoint_relocks_the_listed_points_and_refuses_a_bad_line`; argument tests
  `clock_reads_an_hour_or_an_hour_and_minute_of_the_day` and
  `talent_reads_unlock_an_avatar_and_a_count_up_to_six`. Their worlds are tested where they live:
  world-scene's `a_gm_time_set_moves_a_locked_clock_to_the_next_such_minute_and_refuses_a_guest`,
  player-core's `constellation_talents_are_the_depots_first_ids_and_none_past_its_list`,
  `unlocking_up_to_two_constellations_is_free_and_adds_the_second_s_extra_level` and
  `unlocking_constellations_adds_only_the_missing_and_refuses_fewer_or_past_the_depot`.
- `exec.rs` (test world built with the real owning plugins and a test resource pack):
  `a_rejected_grant_leaves_the_bag_unchanged`, `heal_restores_every_team_avatar`,
  `a_currency_prop_grants_or_pays_the_difference`,
  `a_debt_prop_sets_the_debt_that_a_later_raise_repays_first`,
  `a_currency_the_bag_or_the_wallet_refuses_is_rejected_unchanged`,
  `persist_stamina_moves_under_its_limit_and_temporary_is_written_as_given`,
  `a_prop_value_out_of_bounds_is_rejected`, `unlock_map_unlocks_every_point_of_the_tables`,
  `godmode_on_and_off_insert_and_remove_the_marker_on_the_player`,
  `a_custom_op_runs_its_registered_function`,
  `a_battle_pass_product_reaches_the_paid_track_unlock`,
  `an_op_owned_by_another_server_is_wrong_server`,
  `talk_finish_runs_the_talks_execs_and_finishes_the_step_waiting_on_it` (`commands.rs`'s `talk`
  on the quest plugin's world).
- `serve.rs` (in-process broker, paused time): `a_command_for_a_uid_not_here_is_not_here`,
  `run_command_checks_the_tokens_permissions`, `an_announcement_reaches_every_online_player_once`,
  `a_custom_op_for_a_game_without_it_is_unknown_command`,
  `a_quest_report_op_for_uid_zero_returns_the_rendered_report`.
- `combat.rs`: `killall_kills_the_scenes_monsters_but_spares_partners_and_other_scenes`,
  `killall_takes_at_most_one_group_id_or_all`,
  `killall_in_the_big_world_kills_what_the_player_sees_as_the_current_avatar`,
  `killall_all_and_killall_in_a_dungeon_kill_the_whole_scene`,
  `killall_outside_a_scene_is_refused`,
  `killall_force_kills_through_limbo_where_a_plain_killall_stops_at_the_floor`,
  `energy_fills_every_field_avatar_and_leaves_the_bench`,
  `energy_fills_a_special_gauge_to_its_size`, `energy_takes_no_arguments`,
  `hp_sets_the_living_field_avatars_and_leaves_the_bench_and_the_drowned`,
  `hp_takes_one_percent_from_1_to_100`,
  `kill_config_kills_its_one_killable_member_in_the_scene`,
  `kill_config_lists_several_killable_members_and_kills_none`,
  `kill_an_entity_id_kills_that_monster_or_gadget_alone_as_the_current_avatar`,
  `kill_an_hp_less_monster_runs_the_script_kill_pipeline`,
  `kill_refuses_an_avatar_an_unknown_id_and_the_dead`,
  `kill_refuses_the_scene_a_gadget_with_no_hp_and_a_monster_at_its_limbo_floor`,
  `kill_takes_self_an_entity_id_or_a_config_and_self_needs_a_current_avatar`,
  `serverbuff_add_pushes_add_server_buff_for_the_current_avatar`,
  `serverbuff_del_pushes_del_server_buff_for_the_current_avatar`,
  `serverbuff_takes_add_or_del_and_one_buff_id`, `serverbuff_without_a_current_avatar_is_refused`.
- `time.rs`: `time_set_takes_an_rfc_3339_instant_after_1970`,
  `time_shift_sums_day_hour_minute_and_second_groups`,
  `time_shift_refuses_a_bare_number_an_unknown_unit_or_an_overflow`,
  `time_reset_takes_no_arguments`.
- `commands.rs` (with `feature-widget`): `widget_takes_clearcd_or_catch_or_net_and_one_monster_id`.
- `commands.rs` (with `feature-gcg`): `gcg_takes_week_and_one_or_more_guest_ids`.
- `scene.rs`: `suite_takes_a_group_and_a_suite_id`, `leveltag_and_dungeon_take_one_id`,
  `dynamicgroup_takes_reg_and_a_group_id`,
  `group_event_takes_a_group_an_event_name_and_optional_params_and_source`,
  `group_event_refuses_an_unknown_event_or_a_bad_param`,
  `group_setvar_takes_a_group_a_variable_name_and_a_value`, `group_reload_takes_one_group`,
  `group_suite_takes_a_group_and_a_suite_id`,
  `worktop_reads_a_gadget_entity_id_by_its_category_else_a_config_id` (its world path in
  world-gadget's `a_gm_select_runs_the_request_checks_and_raises_select_option`).
- `tests/groups.rs` (the real group, gadget and script plugins):
  `killall_unlocks_the_camp_chest_through_the_death_pipeline`,
  `killall_runs_the_pipeline_for_monsters_spawned_without_hp`.

In-game checks live in `docs/CATALOGUE.md` (1.39 to 1.44, and 10.6 for the contact) under the
feature each proves:

- `chat.rs`: FEA-95, ACC-209, ACC-211.
- `args.rs`: ACC-212.
- `commands.rs` and `exec.rs`: ACC-211, ACC-216, ACC-217, ACC-218, ACC-219, ACC-222, ACC-223,
  ACC-227, ACC-229, ACC-237, ACC-238, ACC-239, ACC-242, ACC-272.
- `combat.rs`: ACC-224, ACC-225.
- `time.rs`: ACC-240.
- `scene.rs`: ACC-232, ACC-233, ACC-291, ACC-327, ACC-328.

## References

- Grasscutter:
  - `src/main/java/emu/grasscutter/command/Command.java` (label, aliases, usage, permission,
    `permissionTargeted`, `TargetRequirement`), `command/CommandMap.java` (`invoke`, `@uid`
    parsing, remembered targets, `logCommands`), `command/DefaultPermissionHandler.java`.
  - `src/main/java/emu/grasscutter/GameConstants.java` (`SERVER_CONSOLE_UID`),
    `game/chat/ChatSystem.java` (private chat to the console uid runs a command),
    `server/packet/send/PacketGetPlayerFriendListRsp.java` (the console contact in the list).
  - `command/commands/GiveCommand.java`, `command/commands/AnnounceCommand.java`,
    `command/commands/PermissionCommand.java` (grant and revoke from chat),
    `server/packet/send/PacketServerAnnounceNotify.java` (the text fields set for a banner).
- Grasscutter: `command/DefaultPermissionHandler.java` and `game/Account.java`
  (`hasPermission`: a `-` prefixed node removes what a wildcard grants).
- hk4e-sources (paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `gameserver/src/player/gm/player_gm_comp.cpp` (official GM commands on a player),
  `muipserver/src/handler/request_handler.cpp` (operator commands routed to the owning server).
- Starlight: `Source/Starlight/Commands/ICommand.cs`,
  `Source/Starlight/Commands/CommandRegistry.cs`, `Source/Starlight/Console/ConsoleService.cs`
  (stdin console loop).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_chat.proto` (`PrivateChatNotify`, `ChatInfo`),
  `cmd_social.proto` (`FriendBrief`), `cmd_activity.proto` (`ServerAnnounceNotify`,
  `AnnounceData`).

## Tasks

- [x] Report to the lead: `QuestTables::subs_of` for 058.
- [x] `args.rs`: tokenizer, flag and reader tests with `todo!()` bodies, watch them fail,
  implement; then the name tests over a test index and `ArgReader::id`.
- [x] `args.rs`, after 058's `QuestTables`: `ArgReader::quest`, `Names.quests`,
  `ArgError::MainQuestName` and `ArgError::UnknownChoice`, with
  `a_quest_name_accepts_the_first_sub_quest_of_its_main` and
  `finishing_by_quest_name_lists_the_sub_quests`.
- [x] `registry.rs` and `mod.rs` types: registry tests, then `CommandRegistry` and the build
  checks; `GameBuilder::command` and `BuildError::Command` in 022's builder.
- [x] `commands.rs` and `frontend.rs`: `run_line`, `required`, `render` and parser tests against
  035's `AdminOp`, then the stock `help`, `target`, `give`, `tp`, `spawn` and `prop` specs.
- [x] `commands.rs` and `frontend.rs`: `SpecKind::{Local, Account}`, `AccountCall` and the stock
  `unlockmap`, `godmode`, `quest`, `quest-report`, `heal`, `kick`, `list`, `announce`, `mail` and
  `permission`.
- [x] `commands.rs` and `frontend.rs`: the stock `recharge`, once 064's `GrantProduct` op lands.
- [x] `recharge battle-pass` in `commands.rs` and `exec.rs`, granting 064's
  `Product::BattlePass` (the paid track's only unlock); `frontend.rs` routes it by its spec.
- [x] `exec.rs`: dispatch tests on a test world, then `exec` for grants, teleports, monster and
  gadget spawns, `Basic` and `Feature` props and custom ops.
- [x] `exec.rs`: `UnlockMap`.
- [x] `exec.rs`: `GrantProduct`, once 064 lands.
- [x] `exec.rs`: currency, debt and stamina props.
- [x] `remote.rs`: table tests, then the node fetch and refresh.
- [x] `serve.rs`: the three subjects and the 30 s refresh, tested by calling the handlers.
- [x] `serve.rs`: in-process broker test with paused time,
  `an_announcement_reaches_every_online_player_once`.
- [x] `serve.rs`: after `quest-report`, `a_quest_report_op_for_uid_zero_returns_the_rendered_report`.
- [x] `chat.rs`: split, profile, target memory, language and permission tests, then the
  `ContactMessage` executor and the per-player worker (after 066's M2 contact slice). It reaches
  the console through `RuntimeEnv.console` and runs on `RuntimeEnv.audits`, drained at shutdown.
- [x] `stdin.rs` and `GameServer::console`; wire `run_stdin` into the stock binary and 022's
  all-in-one entry.
- [x] Create `src/open-shen-game/src/console/INDEX.md` with the in-game items; run the full gate.
- [x] `combat.rs`: the stock `killall` and `energy` custom commands, with their tests.
- [x] `combat.rs`: `energy` also fills a special energy gauge (045), with its test.
- [x] `combat.rs`: the stock `serverbuff add` custom command over 054's `AddServerBuff` intent,
  with its tests.
- [x] `combat.rs`: `serverbuff del` over 054's `DelServerBuff` intent, with its tests.
- [x] `combat.rs`: the stock `hp <percent>` custom command over 042's `set_hp_ratio`, with its
  tests.
- [x] `commands.rs`: the stock `lockpoint` custom command over 057's `relock_points`.
- [x] `time.rs`: parser tests with `todo!()` bodies, watch them fail, then the `time` command
  over 035's `AdminOp::Clock`.
- [x] `scene.rs`: argument tests, then the stock `suite`, `leveltag` and `dungeon` custom
  commands (the seam's `enter_by_gm` for `dungeon`).
- [x] `scene.rs`: argument tests, then the stock `group event` custom command over 046's `raise`.
- [x] `commands.rs`: the argument test, then the stock `widget clearcd` custom command over 072's
  `cooldown::clear`.
- [x] `commands.rs`: the argument test, then the stock `gcg week` custom command over 074's
  `week::pin_guests`.
- [x] `commands.rs`: the argument test, then the stock `gcg level` custom command over 074's
  `progress::gm_set_level`.
- [x] `exec.rs`: `unlockmap` emits each point and area event from its own deferred call (the
  full map tripped the settle guard and left achievement 80031 at 0/23); compile and gate.
- [x] `commands.rs`: the argument test, then the stock `daily refresh` custom command over 054's
  `daily::force_refresh`.
- [x] `commands.rs`: the stock `talk finish` custom command over 060's `on_talk`, its test in
  `exec.rs`'s quest world.
- [x] `commands.rs`: the argument test, then the stock `clock` custom command over 039's
  `set_game_time_by_gm`, tested in world-scene.
- [x] `commands.rs`: the argument test, then the stock `talent unlock` custom command over 056's
  `unlock_constellations`, tested in player-core.
- [x] `commands.rs`: the argument test, then the stock `avatar level` custom command over 056's
  `set_level_by_gm`, tested in player-core.
- [x] `scene.rs`: the argument test, then `group suite` over 046's `refresh` with
  `SuiteRef::Index`.
- [x] `scene.rs`: the argument test, then the stock `worktop` custom command over 048's
  `select_by_gm`, tested in world-gadget.

## Open questions

None.

## Progress

- [11-18-2026] (13:51:52) M2 slice, pure layers only: `console/args.rs` (`tokenize`, `ArgReader`
  with `id` over the pack's `NameIndex`, `ArgError`, `Names` without `quests`), `mod.rs`
  (`CommandSpec`, `TargetRule`, `SpecKind::{Custom, Builtin}`, `CustomExec`, `Builtin`),
  `registry.rs` (`CommandRegistry`, the build checks, `CommandError`) and `remote.rs`
  (`RemoteCommands::from_listing`, `command_info`, the target rule conversions), with the
  corrections above. Blocked and not built: everything on 035's `AdminOp`, `AdminRouter`,
  `Caller` and `admin::audit` (none of it is on main), so `SpecKind::{Op, Account}`,
  `AccountCall`, `SpecKind::Local` (its one spec, `quest-report`, also needs 058), `commands.rs` and its stock specs, `frontend.rs` and `required`, `exec.rs`,
  `serve.rs`, `stdin.rs`, `ConsoleHandle` and `GameServer::console`; `GameBuilder::command` and
  `BuildError::Command` (022's `GameBuilder` is not on main either), hence also reporting custom
  specs through `Presence::start` and the node fetch and 30 s refresh of `RemoteCommands`, which
  `ConsoleHandle` owns; `chat.rs` and `CONSOLE_UID` (066's contact is not on main);
  `ArgReader::quest`, `ArgError::MainQuestName` and `Names.quests` (058's `QuestTables` is not
  on main); `ArgError::UnknownChoice` until a parser reads a choice; `[game.console]`. No
  in-game check applies to this slice; `console/INDEX.md` holds none yet. Undecided for the
  `commands.rs` slice: how `help` and `target`, which need no node, pass the registry's node
  check (see Open questions).
- [11-18-2026] (14:02:31) Review fixes: `RemoteCommands::from_listing` returns
  `Result<Self, Retcode>` and refuses a non-zero retcode, skips `SERVER` rows like unset ones, and
  indexes every name before any alias, so a name beats another row's alias. The registry refuses a
  node over 56 bytes. `run_line` must put the canonical name into `AdminOp::Custom`. The args.rs
  task is split: the quest name part waits on 058. The help/target node question moved to Open
  questions.
- [11-18-2026] (14:10:10) Review fixes: `CommandRegistry::custom` matches a canonical name only,
  never an alias, so a received `Custom` whose name is another row's alias answers
  `UnknownCommand`. Node's `command.servers` still matches aliases; reported to 035/028.
- [11-18-2026] (23:52:07) M2 slice, with the human decision to pull a minimal 035 admin slice into
  M2 (035's `admin.proto` subset, `Caller`, `AdminRouter::run`, the `admin.command` subject):
  - Built: `CommandSpec.node: Option<&'static str>` (agent pick on the open question; `None` only
    for a builtin, `CommandError::MissingNode` otherwise, always shown by `visible_to`, never in
    `required`); `SpecKind::{Op, Custom, Builtin}`, `Op` taking `Names` too, since `give`, `tp`
    and `spawn` resolve names; the stock `help`, `target`, `give`, `tp`, `spawn` and `prop`, in
    every registry ahead of the builder's commands; `run_line` with `LineResult::{Route, Reply,
    Invalid, SetTarget, Denied, Unknown}`, `required(node, caller, target)` and `render`; `exec`
    for `GrantItems` (`check_grant` then `grant`, `ActionReasonType::GM`), `Teleport`
    (`begin_transfer`, `TransferDest::Pos`, scene 0 the current one, `TransferReason::Gm`),
    `Spawn` (`spawn_monster` or `spawn_gadget` at the player's `PlayerLocation` in its
    `ScenePresence` scene, monster level default 1), `SetProp` (only `Basic` and `Feature` props,
    bounds refused naming them) and `Custom` (the `Commands` world resource, names only);
    `serve.rs` on `R.game.{id}.admin.command`, `R.game.{id}.admin.run` (each request its own
    task, since a line routes back to this game's `admin.command`) and `R.game.server.announce`
    (`ServerAnnounceNotify` per world, both text fields), plus the 30 s `commands.list` refresh
    and one more on an unknown name; custom specs reported through `Presence::start`;
    `ConsoleHandle` (attached when `run` starts serving, lines before that answer "the game is
    still starting"), `run_stdin` and `serve_with_stdin` in the game binary and the all-in-one;
    `OnlineEntry.permissions` from sdk's `account.get` at login, replaced on `AccountChangedNotify`
    `PERMISSIONS` (the locator entry is the one cache: no `AccountPermissions` component, which
    would need a world call per change); `[game.console]` as `ConsoleConfig`; a refusal's audit
    row through `AdminRouter::audit`.
  - Agent picks: stdin is read on a plain thread, since tokio's stdin read cannot be cancelled and
    holds up runtime shutdown until the next newline; `handle.rs` holds `ConsoleHandle` and
    `Console`, the one path (`execute`, `outcome`) the chat frontend will call with its player's
    `LineCall`; a custom command's error and a spawn error reach the caller as `BadArgument` with
    the text; an out-of-bounds prop is `BadArgument` naming the bound, so the reply carries it.
  - Not built: the chat frontend (`chat.rs`, `CONSOLE_UID`, `TargetMemory`, the contact profile;
    its own branch on 066's contact), `SpecKind::{Local, Account}`, `AccountCall`, the stock
    `unlockmap`, `godmode`, `quest`, `quest-report`, `heal`, `kick`, `list`, `announce`, `mail`,
    `recharge` and `permission` commands and their ops (035's other ops, 042, 057, 058, 064);
    `ArgReader::quest`; player client languages for names (chat only); an offline `give` (035
    routes it through multi's `offline_op.add`, which is not built, so it answers player offline).
  - A grant that lands between a login's `account.get` and its attach is lost until the next
    change or relogin.
- [11-19-2026] (00:19:38) Review fixes: `Console::route` runs `AdminRouter::run` on its own task,
  so an op past `reply_timeout_ms` still finishes and writes its audit row; `exec` checks a
  spawn's count (1..=50) and monster level (1..=200) itself and names how many spawned before a
  failure; a permissions change during a login is kept on the attempt and applied when `attach`
  inserts the locator entry, so the grant above is no longer lost; `run_stdin` drops a pending
  line on shutdown and is not started in a shell's background job (SIGTTIN would stop the
  server); `prop` refuses currency and stamina props in the parser (new Open question);
  `RuntimeEnv.console` is the `ConsoleHandle`, weak since `Console` holds the env, and lines
  outside `run` answer `The game is not accepting commands right now. Wait until the game is
  running, then try again.` The Tasks list is split into built and open parts.
- [11-19-2026] (00:33:58) Review fixes: `Console::route` spawns the router call on
  `RuntimeEnv.audits`, so shutdown's audit drain also waits for a routed op's row; the stdin
  reader ignores SIGTTIN instead of checking for a background job at start, so a server sent to
  the background later (Ctrl-Z, `bg`) ends its reader on EIO rather than stopping; a `Spawn` that
  fails partway despawns the earlier spawns (a monster's weapons too), keeping the transaction
  rule.
- [11-19-2026] (01:14:31) Chat frontend, with the human decision (2026-11-19) to build 066's
  contact slice in M2: `console/chat.rs` (feature `feature-social`) as designed above; the
  `ContactMessage` executor registered by `game-seam` when `feature-social` is; `WorldPreset`
  inserts `ContactProfile` and `ChatFrontend` from `[game.console]`. Agent picks: one worker per
  player on `RuntimeEnv.audits`, so answers keep line order and `target` is seen by the next line
  (replacing `TargetMemory` as a world resource and same-settle answers); `busy: wait for the
  last answer` past 4 waiting lines; a line from a player who left before it ran is dropped.
  Not built: `CONSOLE_UID`, which nothing reads (066's `SERVER_CONTACT_UID` is the one name);
  the chat answers are in English whatever the client language, which only picks the name
  index. A player moving to another world task starts a new worker there and forgets `target`.
  In-game checks recorded unticked in `console/INDEX.md` and 066's index.
- [11-19-2026] (01:37:46) Chat review fixes: a chat worker takes its login's epoch and drops a
  line or answer once the locator holds another epoch or none, so lines from a session that
  logged out never run in the next; an unknown name fetches node's table at most every 5 s
  (agent); the contact's name card defaults to 210001, the starting card; a test covers a dead
  worker's restart. The design text no longer names `CONSOLE_UID`, a world `TargetMemory`
  resource or a `ConsoleHandle` task tracker. A move to another world task keeps the epoch, so a
  few lines queued in the old world's worker can still answer between the new worker's.
- [11-19-2026] (01:46:17) Chat review fix: a relogin or reconnect that rebinds the same player
  entity kept the old worker and its sender, so every later line was dropped on the epoch check;
  a `Login` player hook from `game-seam` now removes `ContactLines`, and a test covers a rebound
  login getting its own worker.
- [11-19-2026] (03:30:00) Human answers (2026-11-19): `help` and `target` keep `node: None`,
  allowed only for `SpecKind::Builtin` (the agent pick is confirmed); `prop` sets the currency and
  stamina props ("Build them"). Built: the parser no longer refuses them (`ArgError::NotSettable`
  and `ExecError::NotSettable` are gone); `exec` grants or pays the difference on the virtual
  item, writes a debt prop through player-core's new `item::set_debt`, moves persist stamina with
  `change_stamina` (new `StaminaReason::Gm`) and writes temporary stamina with world-combat's new
  `set_temporary_stamina`. Missing M2 tests added: `a_refusal_writes_one_audit_row` and
  `a_refresh_replaces_the_table` in `handle.rs`, `an_announcement_reaches_every_online_player_once`
  in `serve.rs` (in-process broker, paused time); they cover code that already existed, so they
  passed when first run. `the_operator_permission_set_parses` belongs to the unbuilt `permission`
  command (`SpecKind::Account`) and is not written. The missing M2 console checks are recorded in
  `console/INDEX.md`.
- [11-19-2026] (09:56:00) `godmode` on `feat/game-godmode`: the stock spec (alias `god`,
  `command.godmode`, `Online`) parses `on` or `off` into 035's `GodmodeOp` (field 14, added to
  `admin.proto` here with its `schema.lock` line and the router's `godmode` audit name); `exec`
  inserts or removes 042's `GmInvincible` on the player and answers `godmode on` or `godmode off`.
  The exec test checks the marker, not damage
  (`godmode_on_and_off_insert_and_remove_the_marker_on_the_player`); 042's
  `gm_invincible_blocks_avatar_damage_for_every_reason` covers the block. Tests seen failing on
  `todo!()` stubs first. The in-game check is recorded unticked in `console/INDEX.md`.
- [11-19-2026] (22:37:11) Human request from the in-game session: `openstate all` sent one change
  notify per row (about 700 in 7.2) and the client's frame burst in reply tripped gate's
  `packets_per_window`, closing the session (cause in 054's Progress); it now calls
  054's `open_state::set_many`, one `OpenStateChangeNotify` holding every changed state. The console
  check in `console/INDEX.md` now also expects the session to stay open; unticked.
- [11-20-2026] (07:12:43) `quest` and `heal` on `feat/game-console-quest-heal`: 035's `QuestOp`
  (`QuestAction`, field 5) and `HealOp` (field 6) added to `admin.proto` with their `schema.lock`
  lines, the router's `quest` and `heal` audit names and `op_node`'s `command.quest` and
  `command.heal`; transport's new `flag_node` names `command.quest.force` for a forced accept,
  which `required_nodes` adds for gRPC callers and `run_line` checks once the line has parsed
  (`force_needs_its_own_node`). `ArgReader::quest`, `Names.quests` and `ArgError::MainQuestName`
  are built (`ArgError::UnknownChoice` was already there), the args task ticked; a main quest
  title with no sub quests answers `UnknownName` (agent). `exec` answers `accepted quest <id>`,
  `finished quest <id>`, or `quest refused: <reason>` (`ExecError::QuestRefused`, a blocked main
  listing its block reasons, a finish of a quest that is not running `quest <id> is not live`).
  `heal` follows official GM `REVIVE` over the field team rather than `team::active_avatars`;
  it does not switch the current avatar to each one in turn as official does (it ends on the same
  avatar), and `revive` writes HP before the life state where official sets the state first. Tests
  seen failing on `todo!()` stubs first: the args, parser and frontend tests above, exec's
  `a_quest_op_accepts_and_finishes_into_the_quest_book`,
  `a_blocked_main_is_accepted_only_when_forced`,
  `finishing_a_quest_that_is_not_running_is_refused` and `heal_restores_every_team_avatar`, and
  transport's `a_forced_quest_accept_also_needs_the_force_node`. The admin gRPC mapping and CLI
  commands for the two ops (035's task) are not built. In-game checks recorded unticked in
  `console/INDEX.md`.
- [11-20-2026] (07:31:51) Review fixes on `feat/game-console-quest-heal`: `quest finish` of a
  step that is not running (finished or failed steps stay in the book until their main ends)
  now answers `quest <id> is not live` instead of a `finished` line for a finish that does
  nothing; a main quest title with no sub quests answers `UnknownName` for `finish` too, not an
  empty `MainQuestName`; an ambiguous quest title lists each main by its first sub quest id, so
  a listed id typed back works. `heal_restores_every_team_avatar` now asserts the `ADD_GM`
  `EntityFightPropChangeReasonNotify` for each healed avatar and the `LifeStateChangeNotify` for
  the revived one. The Depends on lines name `flag_node`, `team::on_field`, 058's `state` and
  the real return types. Since `heal` does not switch to each avatar as official `REVIVE` does,
  a second unticked check in `console/INDEX.md` covers a fallen member's portrait after `heal`.
- [11-20-2026] (07:38:23) Second review fix on `feat/game-console-quest-heal`: the comment on
  `args.rs`'s `lookup` no longer claims every listed id resolves when typed back, since a main
  with no sub quests is listed as `main <id>`. No behaviour change.
- [11-20-2026] (15:40:59) `CUR_PERSIST_STAMINA` now moves through world-combat's `change_avatar_stamina` on
  the current avatar (043), so a swimming team set to 0 drowns; its in-game check in
  `console/INDEX.md` is unticked until it is run again.
- [11-20-2026] (23:22:03) From 035's `feat/transport-admin-router-ops`: `AdminOp` gained
  `unlock_map` (13), `quest_report` (15), `audit_result` (16) and `charge_back` (17), and
  `AdminRequest` a `server` field (the console sets `None`). `exec` answers `UnlockMap` with
  `WrongServer` for now, and a uid 0 `QuestReport` never reaches `exec`: `serve.rs` looks up the
  world of uid 0 first and answers `NotHere`, so it has to branch on uid 0 before that lookup.
  The `UnlockMap` executor and that branch are still this plan's tasks; `AuditResult` and
  `ChargeBack` never reach a game.
- [11-21-2026] (02:08:59) The remaining stock commands on `feat/game-console-specs`:
  `SpecKind::Local(LocalExec)` and `SpecKind::Account(AccountParser)` with `AccountCall`;
  `run_line` answers `LineResult::Local { command, exec, args }` and `LineResult::Account` after
  the permission check; `Console` runs a `Local` on `spawn_blocking` inside the audit tracker and
  writes its row (outcome `ok` or the error), and sends an `Account` call to
  `AdminRouter::{set_permissions, replace_permissions}` with the caller's own set as `held`,
  which the router audits. Stock specs added: `unlockmap`, `quest-report` (alias `questreport`,
  `--live` required, `--json`, `--main <id>`), `kick`, `list` (alias `online`), `announce`
  (1 to 3600 s, 1 to 500 characters, the rest of the line joined by single spaces), `mail` (title,
  body, at most 10 `item_id:count` attachments, ids only) and `permission` (alias `perm`).
  `exec` runs `UnlockMap`, answering `unlocked <n> points, <n> areas, <n> map areas`; `serve.rs`
  answers a `QuestReport` op before any player lookup, on `spawn_blocking`. Agent picks: the
  permission set is sent as typed and the router parses it (a bad set answers its parse error),
  so the parser does not check it; `mail`'s sender is blank, as the CLI's default;
  `quest-report`'s argument errors surface when it runs, so they write an audit row; the frontend
  changes live in `handle.rs` (where `Console` is) and the live failures are read through a new
  `WorldPreset::quest_exec_failures`. `the_operator_permission_set_parses` is covered by
  `permission_set_parses_into_an_account_call`; `a_refusal_and_a_local_run_each_write_one_audit_row`'s
  local half is `handle.rs`'s `a_local_run_writes_one_audit_row`. Tests seen failing on `todo!()`
  stubs first: the parser tests in `commands.rs`, `frontend.rs`'s local, account, server-wide and
  others-node tests, `handle.rs`'s `a_local_run_writes_one_audit_row` and
  `an_account_call_passes_the_callers_own_set_as_held`, `exec.rs`'s
  `unlock_map_unlocks_every_point_of_the_tables` and `serve.rs`'s two quest report tests. Not
  built: `recharge` and `GrantProduct` (064). In-game checks for `announce`, `mail`, `kick` and
  `list`, `permission` and `unlockmap` recorded unticked in `console/INDEX.md`, not run.
- [11-21-2026] (02:44:08) Review fixes: `SpecKind::Local` is `{ check: LocalCheck, exec }` and
  `run_line` runs the check, so a bad `quest-report` line answers `Invalid` with its usage and
  writes no audit row, replacing the earlier pick that audited it; the registry refuses a `Local`
  or `Account` spec with a target (`CommandError::NoTargetAllowed`); an `@uid` word is taken out
  of the arguments only for a `Player` or `Online` command, so `announce` and `permission` keep
  it. The CHANGELOG lists the new kinds and reserved names. Tests seen failing first:
  `a_local_command_with_bad_arguments_answers_its_usage_before_it_runs`,
  `a_local_or_account_command_with_a_target_fails_the_build` and the announce text in
  `server_wide_commands_route_without_a_target_or_the_others_node`. No new in-game check.
- [11-21-2026] (07:06:18) From 064: `grant_product` returns `Result<(), Retcode>` (Depends on
  updated), and the paid battle pass track waits on a `recharge battle-pass` command (task added).
- [11-21-2026] (12:17:46) `recharge mcoin|card <config_id>` (node `command.recharge`, target
  Online) parses into 035's `GrantProductOp`, and `exec` runs it through 064's `grant_product`,
  answering `granted product <config_id> to <uid>` or `Rejected` with the shop's retcode. Agent
  picks: an unset product kind answers `Custom`, and a game built without `feature-shop` answers
  `Custom` too rather than `WrongServer`, since the op does belong on a game. Tests seen failing on
  `todo!()` stubs first: `recharge_parses_into_a_product_grant`, `exec.rs`'s
  `a_card_product_runs_the_shops_grant` and
  `a_product_the_shop_refuses_or_an_unset_kind_is_refused`. 064 refuses every mcoin product (7.2
  hides their crystal amounts), so the `recharge mcoin` in-game check above cannot pass until it
  grants them; the `recharge card` check is recorded unticked in `console/INDEX.md`, not run.
- [11-21-2026] (14:02:22) Human requests (2026-11-21) on `fix/game-console-openstate-relog`:
  `openstate all` now reaches the client as one `OpenStateUpdateNotify` of every stored state
  through 054's reworked `set_many`, as official GM `OPENSTATE all`; `openstate <id>` is
  unchanged. New stock `relog` (alias `reconnect`, node `command.relog`, Online, custom) sends
  the target a `ClientReconnectNotify` with reason `NONE`, as official GM `RECONNECT`
  (hk4e-sources `procReconnect`); it takes no arguments. Agent picks: the name `relog` with the
  official name as its alias, and no unit test for `relog`, a single send whose effect only shows
  on a client. `openstate` and `relog` added to the stock table. The `openstate all` check in
  `console/INDEX.md` is unticked and the `relog` check recorded unticked; neither run.
- [11-21-2026] (15:25:09) Human request (2026-11-21, testers need a character of a given element)
  on `feat/game-console-avatar-add`: new stock `avatar add <avatar_id>` (node `command.avatar`,
  Online, custom), official GM `AVATAR ADD` through 056's `obtain` with `AddNotify::Send`,
  refusing an id without an avatar row and an avatar already owned. Agent picks: no alias, since
  `avatar add` is already official's own spelling; no level argument, as official has none; ids
  only, no names, since a custom command's args reach the world raw; official's trial branch and
  the other `AVATAR` subcommands not built. Tests seen failing on a `todo!()` stub first:
  `avatar_add_obtains_a_new_avatar` and
  `avatar_add_refuses_an_owned_or_unknown_id_and_a_bad_line`. The in-game check is recorded
  unticked in `console/INDEX.md`, not run.
- [11-21-2026] (16:42:54) Review fixes on `feat/game-console-avatar-add`: `avatar add` refuses a
  player still on the born screen (no avatar yet), whose born request would then fail; and a
  non-numeric argument resolves as an English avatar name through the pack's name index,
  replacing the earlier ids-only pick. Tests seen failing first:
  `avatar_add_refuses_a_player_still_on_the_born_screen`,
  `avatar_add_takes_an_english_avatar_name` and the unknown-name case of
  `avatar_add_refuses_an_owned_or_unknown_avatar_and_a_bad_line`. In-game check still unticked,
- [11-21-2026] (15:37:19) Human request (2026-11-21) on `feat/game-console-kill-energy`, for
  testers to finish a seal battle: new stock `killall [group_id]` (alias `kill_all_monster`,
  node `command.killall`, Online, custom), official GM `GROUP KILL_ALL_MONSTER`, killing through
  043's `kill` under `SUB_GM` so 049's pipeline, group records, 047's challenges and 051's seal
  battles count each death; and `energy` (node `command.energy`, Online, custom), the fill of
  official GM `ENERGY INFINITE ON`, through 042's `add_energy`. Both live in `console/combat.rs`.
  Agent picks (Stock commands above): partners spared, ungrouped monsters killed, the current
  avatar as killer, no radius, no infinite flag. Tests seen failing on `todo!()` stubs first: the
  five `combat.rs` tests and `tests/groups.rs`'s
  `killall_unlocks_the_camp_chest_through_the_death_pipeline`. Three in-game checks recorded
  unticked in `console/INDEX.md`, not run.
- [11-21-2026] (16:56:11) Review fixes on `feat/game-console-kill-energy`: a bare `killall` now
  takes official `KILL MONSTER ALL`'s scope (the whole scene in a dungeon, elsewhere the target's
  `PlayerView.visible`, superseding the scene-wide pick above), `killall all` is official
  `GROUP KILL_ALL_MONSTER all` over the scene, and a monster spawned without HP dies through
  world-gadget's `kill_monster`. New `KillScope` replaces `kill_monsters`'s group argument.
  `energy` reworded: official `ENERGY INFINITE ON` fills only the current avatar, filling the
  field team is an agent pick. Tests seen failing first: the two new `combat.rs` scope tests on
  `todo!()` stubs, `killall_runs_the_pipeline_for_monsters_spawned_without_hp` without the
  fallback. The first `killall` in-game check reworded to clear the view first; still unticked,
  not run.
- [11-21-2026] (16:46:05) Design on `fix/player-quest-rollback-target`: `quest clear <main_id>`,
  official GM `QUEST CLEAR FATHER <parent_quest_id>`, for a save a broken rollback left stuck
  (058 Progress has the cause). Official `procQuest` has `ACCEPT`, `FINISH`, `FINISH FATHER`,
  `FAIL`, `FAIL FATHER`, `CANCEL FATHER`, `CLEAR`, `CLEAR FATHER`, `RANDOM`, `SET_GLOBAL`,
  `SET_TIMEVAR`, `STATE`, `BLOCK` and `UNLOCK`; no rollback and no single-step removal, so
  `CLEAR FATHER` is the official repair. 035's `QuestAction` gains `QUEST_ACTION_CLEAR = 3`,
  whose `QuestOp.quest_id` is the main quest id; the main is a decimal id or a main quest title
  (`ArgReader::id` with `NameKind::Quest`); `--force` is refused as for `finish`. `exec` runs
  058's `clear_parent` and answers `cleared main quest <id>`; a main with no row is refused.
  The missing action word now reads `accept, finish or clear`. Test (`commands.rs`):
  `quest_parses_accept_and_finish_with_force_for_accept_only` gains the clear forms. The admin
  HTTP API and the CLI keep accept and finish only.
- [11-21-2026] (17:22:19) Review fix on `fix/player-quest-rollback-reaccept`: `quest clear`
  refuses only a main with no row, answering `main quest <id> does not exist`, as official
  `forceClearParentQuestByGM`; a main with no live parent is cleared (live steps removed, the
  accepts rerun). Repair for the stuck 357 save: `quest clear 357 @<uid>`, then
  `quest accept 35721 @<uid>` only if 35721 did not come back.
- [11-21-2026] (20:58:10) Request on `feat/game-weather-command`, so in-game checks that need rain
  can be set up: new stock `weather <climate>|clear` (node `command.weather`, Online, custom),
  official GM `WEATHER` (hk4e-sources `procWeather`, `setCurrentWeatherTypeByGm`) through 039's
  new `force_climate`: the climate of the height area the target stands in, for everyone standing
  in it, replies `forced weather area <id> to CLIMATE_<NAME>` or `cleared weather area <id>`, and
  refuses a target outside every weather area. Agent picks: exact `ClimateType` names in any
  case, with or without `CLIMATE_`, in place of official's substring aliases (`HEAT`, `STORM`,
  `FREEZE` and others); `clear` returns the area to its row's default, which official lacks as
  its forecast refresh overwrites a GM climate; official's forecast count and `PRINT` not built.
  Test seen failing on a `todo!()` stub first: `weather_takes_a_climate_name_in_any_case_or_clear`.
  The in-game check is recorded unticked in `console/INDEX.md`, not run.
- [11-21-2026] (21:22:24) `weather` review fixes: group weather loads and ScriptLib
  `GetCurrentGroupWeather` now read the forced climate, and closing a weather area drops it (039).
  The env animal rain check in `crates/open-shen-world-gadget/INDEX.md` uses the command now.
- [11-22-2026] (00:25:00) Design on `feat/script-group-link-bindings`, so group link bundles can
  be registered without the activity kinds that register them officially: stock `grouplink`
  (node `command.grouplink`, Online, custom, built with `feature-exploration`), official GM
  `GROUP_LINK` (`REGISTER`, `UNREGISTER`, `ACTIVATE`, `FINISH`, `CLEAR`) over 069's
  `group_link` on the target, which must stand in its own world (the record is the world
  owner's). Replies `registered`, `unregistered`, `activated` or `finished bundle <id>` on
  success and `bundle <id> refused` otherwise; `clear` replies `cleared every group link bundle`.
- [11-22-2026] (01:10:00) `grouplink` built in `console/commands.rs`, its spec present only with
  `feature-exploration`; `grouplink_acts_only_in_the_targets_own_world` covers the own world
  refusal, the replies and the usage errors.
- [11-21-2026] (23:55:14) Design, for 062's effigy and slab dungeons (`feat/script-effigy-channeller-bindings`):
  new stock `actdungeon effigy <challenge_id> <difficulty> [condition_id...] | actdungeon effigy2
  <level_id> <difficulty> [skill_no] | actdungeon slab <dungeon_index> <difficulty>
  [condition_id...]` (node `command.actdungeon`, Online, custom), official's start requests
  run through 032's `enter_activity_dungeon`, as none has a 7.2 command id. Test:
  `actdungeon_parses_each_kind_and_refuses_a_bad_line`.
- [11-22-2026] (00:35:02) On `feat/script-effigy-channeller-bindings`: `actdungeon` as designed, behind the
  game's `feature-activity`. Parser test seen failing on `todo!()` first. Not run in-game.
- [11-22-2026] (04:35:02) Design on `feat/game-quest-npc-spawn`, so home checks need no Serenitea
  Pot quest: stock `home unlock_module <module_id>` (node `command.home`, Online, custom, built
  with `feature-home`), official GM `HOME UNLOCK_MODULE` (`PlayerHomeComp::unlockModule`, no
  notify flag): 075's `unlock_module` on the target, which also makes the module the first realm
  when none is chosen. An id with no `HomeModuleExcelConfigData` row is refused (`no home module
  <id>`). Replies `unlocked home module <id>`. Test: `home_takes_unlock_module_and_an_id` pins the
  parse; 075's unit test pins the effect.
- [11-22-2026] (04:43:07) `home unlock_module` built as designed, its spec present only with
  `feature-home`; `home_takes_unlock_module_and_an_id` seen failing on `todo!()` first. Not run
  in-game.
- [11-22-2026] (05:08:32) Review fix: `home unlock_module` no longer refuses an id with no
  `HomeModuleExcelConfigData` row, matching official GM `unlockModule(id, 0)`.
- [11-22-2026] (03:56:48) Design, for 062's fungus fighter kind (`feat/script-fungus-fighter-bindings`):
  `actdungeon fungus <dungeon_id>` and `actdungeon fungusplot <dungeon_id> <fungus_id...>` run
  062's `start_training` and `start_plot` through 032's `enter_activity_dungeon` (point 0), as no
  fungus fighter request has a 7.2 command id; new stock `fungus capture|cultivate <fungus_id>`
  (node `command.fungus`, Online, custom, with `feature-activity`), official GM `FUNGUS_FIGHTER`
  `CAPTURE` and `CULTIVATE` over 062's `capture_by_gm` and `cultivate_by_gm`, replying
  `captured fungus <id>` or `cultivated fungus <id>`, else `fungus <id> refused: <retcode>`.
  Tests: `actdungeon_parses_each_kind_and_refuses_a_bad_line` gains both kinds;
  `fungus_parses_capture_and_cultivate_and_refuses_a_bad_line`.
- [11-22-2026] (04:16:06) On `feat/script-fungus-fighter-bindings`: `actdungeon fungus|fungusplot`
  and `fungus` as designed, behind the game's `feature-activity`. Parser tests seen failing on
  `todo!()` first. Not run in-game.
- [11-22-2026] (06:07:08) Design, for 051's hide and seek kind (`feat/script-hide-and-seek-bindings`): new
  stock `hideandseek start <map_id> | hideandseek endstage | hideandseek end` (node
  `command.hideandseek`, Online, custom, with `feature-activity`), official GM `HIDE_AND_SEEK`
  `START`, `END_STAGE` and `END`: `start` runs 032's `start_hide_and_seek` and replies
  `hide and seek play <index> started on map <map_id>`, else `hide and seek refused: <retcode>`;
  `endstage` ends the target's world's running play's stage as a success and `end` ends the play
  as failed, both replying `no hide and seek play is running` without one. Test:
  `hideandseek_parses_each_action_and_refuses_a_bad_line`.
- [11-22-2026] (10:50:48) Design change, same branch: `hideandseek` needs world-play as well as
  feature-activity (032's seam module is behind both); `endstage` replies `hide and seek stage
  ended`, `end` replies `hide and seek play ended`.
- [11-22-2026] (10:50:48) Built `hideandseek` on `feat/script-hide-and-seek-bindings` as designed, behind
  world-play and feature-activity; the parser test written alongside the code. Not run in-game.
- [11-22-2026] (11:14:13) Review fix on `feat/script-hide-and-seek`: `hideandseek end` during the
  play's `Settle` stage ends nothing and replies `hide and seek play is settling`, as official
  `handleExceptionQuitSettle` settles only up to the seek. In-game check added unticked on
  world-play's index; not run.
- [11-22-2026] (19:58:06) New stock `lockpoint <scene_id> <point_id...>` (node
  `command.lockpoint`, Online, custom) on `fix/world-dungeon-plot-entry-visibility`, over 057's
  `relock_points`, to repair an account whose `unlockmap` opened plot doors; `unlockmap` itself
  now leaves those doors out (057). Test
  `lockpoint_relocks_the_listed_points_and_refuses_a_bad_line` seen failing on a `todo!()` stub
  first, then passing; full gate green. In-game check added unticked on the console index; not
  run.
- [11-22-2026] (21:45:00) Review fixes on `fix/player-core-plot-door-review`: `lockpoint` lists
  each point once and answers `locked <dropped> of <n> points of scene <id>`; `unlockmap` leaves
  out every quest-owned door (057); the `lockpoint` section names official GM `POINT <scene> LOCK`
  and `REVERT` and why `lockpoint` differs. Test
  `lockpoint_relocks_the_listed_points_and_refuses_a_bad_line` updated and passing; in-game check
  now covers 113, unticked, not run.
- [11-23-2026] (02:32:08) `recharge battle-pass` built on `feat/feature-shop-battle-pass-unlock`:
  the parser reads no config id, `exec` grants 064's `Product::BattlePass` and replies `granted
  the paid battle pass to <uid>`. Gate passed; the in-game check is unticked, not run.
- [11-23-2026] (12:37:42) Design on `feat/game-admin-clock-and-gm-commands`, for the in-game test
  plan's admin commands: the stock `time` (035's `AdminOp::Clock`, the region's `clock/<region>`
  setting, 030's offset on `RuntimeClock`), and the custom `suite` (official `GROUP_SUITE
  ADD_EXTRA`), `leveltag` (official `LEVEL_TAG CHANGE`) and `dungeon` (official `DUNGEON <id>`).
- [11-23-2026] (13:09:19) Built on `feat/game-admin-clock-and-gm-commands`: `time.rs` and
  `scene.rs` with their tests, the seam's `enter_by_gm`; gate green. The stubs were written
  before a compile slot was free, so the red run was never seen.
- [11-23-2026] (15:58:10) Lead in-game R02.2 failed: `unlockmap` on a fresh account sent no
  `AchievementUpdateNotify` and 80031 stayed at 0/23 until a relog, because 057's `unlock_all`
  emitted 1,803 `PointUnlocked` in one call and the settle guard dropped 3,245 signals.
  `unlock_map` now defers each `Unlocked::events` entry (`fix/game-ingame-r01-r03-fails`); the
  in-game check is in `console/INDEX.md`, not run.
- [11-23-2026] (16:12:55) on `fix/game-integration-r-review`: `time reset` and a lower `time set` take running worlds
  back with them (030); the reply's warning now names saved times instead of asking for a logout,
  and the in-game checks no longer rely on a 30 s logout unloading the world.
- [11-23-2026] (18:05:15) on `feat/world-ability-special-energy`: `energy` fills special energy
  gauges too (Mavuika, Skirk) through 042's new `add_special_energy`; test
  `energy_fills_a_special_gauge_to_its_size` added, not yet compiled. The
  in-game checks are in `console/INDEX.md`, not run.
- [11-23-2026] (23:05:00) On `feat/m8-small-leftovers`: the custom `group event <group_id>
  <EVENT_NAME> [param1] [param2] [param3] [source]` (`console/scene.rs`), raising a script event
  on a group loaded in the target's scene so testers can fire `EVENT_QUEST_START` where the pack
  lacks the quest exec. Argument tests written first, seen failing on a `todo!()` parser. In-game
  check (gallery 9001 on group 133217160) recorded on the console index, not run.
- [11-23-2026] (23:25:00) On `feat/m8-small-leftovers`: the custom `widget clearcd` (with
  `feature-widget`) over 072's `cooldown::clear`, for testers stuck behind a cooldown stamped on
  a rewound clock. Argument test written first, seen failing on a `todo!()` parser. In-game check
  on the console index, not run.
- [11-24-2026] (12:05:00) Godmode follows the player on `fix/game-coop-guest-revive`: a co-op
  join is a save and a load, so the runtime-only `GmInvincible` was lost on joining another
  world. Official's `PlayerGmComp` invincibility has no rule for a join, so 042's
  `GmInvincible` is now saved on the player as part `world-combat/gm-invincible`
  (`GmInvincibleCompBin`), and survives a relog as well; the "not saved, so off after a relog"
  sentence above no longer holds. Test `godmode_round_trips_on_the_player_and_stays_off_when_off`,
  seen failing first. In-game check on world-combat's index (`persist.rs`), not run.
- [11-25-2026] (12:36:41) On `fix/game-gm-killall-awake-boss`: `killall` answered `killed 0
  monsters` beside an awake Anemo Hypostasis. The selection found it; its `Limbo` ability state
  held `SUB_GM` at the limbo floor, as official `isSubHpLimbo` does. New trailing `force`, official
  `KILL MONSTER ALL FORCE`, kills under `SUB_KILL_SELF`; `kill_monsters` takes the reason. Test
  `killall_force_kills_through_limbo_where_a_plain_killall_stops_at_the_floor`, seen failing on a
  `todo!()` stub first. In-game check added under ACC-224, not run.
- [11-25-2026] (20:31:25) `weather` now runs world-gadget's `on_weather_change` on the target's scene after
  forcing or clearing the climate, so env animals the new climate excludes fly off (WLD-288).
  Agent pick, not official: GM `WEATHER` only sets the area's climate, and official runs
  `onWeatherChange` from the forecast refresh alone, which is not built (039).
- [11-25-2026] (21:59:11) On `feat/world-scene-weather-forecast-req`: `weather` takes official GM
  `WEATHER`'s count, `weather <climate> [forecasts]`: after `force_climate` it runs 039's
  `force_forecast`, so the first that many forecast climates of the area become the climate
  (official `setCurrentWeatherTypeByGm`), and the reply adds `and its next <n> forecasts` when it
  overwrote any. `clear` takes no count; a count that is no number is refused. Test
  `weather_takes_a_climate_name_in_any_case_and_a_forecast_count_or_clear`, seen failing on a
  `todo!()` stub first. In-game check added under ACC-231, not run.
- [11-26-2026] (03:00:31) On `feat/feature-gcg-pin-week-guests`: the custom `gcg week
  <guest_id...>` (with `feature-gcg`) over 074's `week::pin_guests`, so the weekly guest checks
  start from a pinned week instead of a lucky roll or repeated `time shift`. Argument test written
  first, seen failing on a `todo!()` parser. In-game check under ACC-289, not run.
- [11-26-2026] (15:29:23) On `feat/feature-activity-irodori-kinds`: the custom `irodori flowerfinish <theme_id>`
  (node `command.irodori`, Online, with `feature-activity`), official GM `IRODORI
  FLOWER_FINISH` over 062's `finish_flower_theme_by_gm`, replying `finished flower theme <id>`
  or `flower theme <id> refused: <retcode>`, so QST-58's flower steps can be finished while the
  flower edit request has no 7.2 command id. Parser test seen failing on a `todo!()` stub first.
  In-game check under FEA-357, not run.
- [11-26-2026] (17:29:46) `fungus cultivate` takes official GM `FUNGUS_FIGHTER CULTIVATE`'s
  arguments, `<cultivate_id> <step>` (a `FungusCultivateExcelConfigData` row), for 062's
  `cultivate_by_gm`, which now raises the cultivate watcher event on every call (062 open question,
  official reading taken pending human confirmation). Replies `cultivated row <id> at step <step>`
  or `cultivate row <id> refused: <retcode>`; `fungus capture <fungus_id>` is unchanged. The parser
  returns `FungusAction`; `fungus_parses_capture_and_cultivate_and_refuses_a_bad_line` covers both
  forms. In-game checks under FEA-254, FEA-266 and QST-273, not run.
- [11-26-2026] (21:34:34) L18-9 on `fix/node-cli-stock-commands-and-player-find` (PLT-206): `reported` now sends
  node every spec, not only the custom ones, with `CommandInfo.stock` set for any kind but
  `Custom` (028's entry of the same time), so a `RunCommandReq` for `give`, `heal` or `help`
  reaches a game. Node keeps stock rows out of `commands.list`, so `RemoteCommands` is unchanged.
  Test: `every_spec_is_reported_and_only_a_custom_one_is_not_stock`. In-game reruns under PLT-206,
  not run.
- [11-26-2026] (23:30:00) L18-14 on `fix/world-dungeon-countdown-and-suite-dynamic` (ACC-232): no
  server change. `suite 133004441 1` answered `group 133004441 is not loaded` because block 3004
  marks the group `dynamic_load`. Official 3.4 `procGroupSuite` answers `findGroup failed.` for an
  unloaded group too and leaves dynamic groups to its separate `DYNAMICGROUP` command, which is not
  built here. The check moves to distance-loaded group 133222301 (init suite 4 empty, suite 1 the
  pedestal and worktop 301003 with option 177). In-game rerun under ACC-232, not run.
- [11-27-2026] (01:16:43) L18-14 on `fix/game-suite-command-dynamic-group` (ACC-232, ACC-291): the
  `suite` lookup is right, since a `dynamic_load` group loads only once something registers it
  (046) and official 3.4 `procGroupSuite` refuses an unloaded group too. Built official GM
  `DYNAMICGROUP REG` as the custom `dynamicgroup reg <group_id>` over 046's
  `register_dynamic_group`, refused for a group the target's scene does not hold as
  `dynamic_load`, so group 133004441 can be registered, then given its suite. Parser test
  `dynamicgroup_takes_reg_and_a_group_id` seen failing on a `todo!()` stub first. In-game check
  under ACC-291, not run.
- [11-27-2026] (09:34:00) `spawn monster <id> [count] [level] [affix_id...]` on
  `feat/game-spawn-monster-affix`: every word after the level is an affix id, official GM
  `createMonster`'s `-X` list, carried in `SpawnOp.affixes` and handed to 049's
  `MonsterSpawn.affixes`, which joins the script's in the monster's affix set, so the affix
  abilities and `SceneMonsterInfo.affix_list` follow as for a group monster. An affix the pack lacks
  is not refused, as official; the monster then spawns with no abilities and a warning. No
  reachable open-world monster of the 7.2 pack carries an affix with `ServerCreateGadgetOnKillMixin`
  (group 133003550's crucible affixes load only through its activity), so WLD-264's and CMB-113's
  on-kill checks spawn a hilichurl with affix 8005. Tests
  `spawn_monster_takes_every_word_after_the_level_as_an_affix` and
  `a_spawned_monster_carries_the_ops_affixes_beside_its_excel_ones`, seen failing first. In-game
  checks under WLD-264 and CMB-113, not run.
- [11-27-2026] (10:12:00) Review fixes on `feat/game-spawn-monster-affix`: the usage reads
  `spawn monster <id> [count [level [affix_id...]]]`, since affix ids come only after a count and a
  level. The exec test is now `a_spawned_monster_gets_the_ops_affixes_and_their_abilities_once`:
  a GM affix's ability reaches the monster's abilities, and a GM affix equal to an excel one is
  kept once; seen failing with the GM affixes left out of the embryo list. ACC-223's in-game check
  is unticked, as its parser changed.
- [11-28-2026] (07:18:36) Coverage sweep of the 32 open items against main
  (`docs/plan-sweep-069-034-052`). No GAP, so no code changed.
  - DONE, `unlockmap`'s deferred events: `announce` in `console/exec.rs` defers one call per
    event (`fix(game): defer each unlockmap event past the settle guard`), and ACC-229's ticked
    in-game check saw 80031 finish at 23/23 with no `settle guard tripped` line.
  - STALE, the 31 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-209 to ACC-291 and FEA-95, where their state lives (one was ticked here, none
    was run in this task). The list now names the catalogue features per file.
- [11-29-2026] (12:41:30) On `feat/game-console-daily-refresh`: the stock `daily refresh` custom
  command over 054's new `daily::force_refresh`, for an account whose saved daily reset sits on a
  later day (both test accounts, so FEA-151's 20737 never came back). Tests
  `daily_takes_only_refresh` and player-core's
  `a_forced_refresh_pulls_a_later_saved_boundary_back_and_refreshes_once`, seen failing on
  `todo!()` stubs first. In-game check under ACC-294, not run.
- [11-30-2026] (06:52:43) `expedition start|recall|reward` (node `command.expedition`, Online,
  custom, with `feature-activity`), as 062's "Expedition paths" designs it: the 7.2 client has
  none of the path requests, so this runs 062's `start` (no assist), `recall` and `take_reward`,
  replying `started path <id>`, `recalled path <id>` or `took path <id>'s reward at level <n>`,
  else `the expedition refused: <retcode>`. `expedition_parses_start_recall_and_reward_and_refuses_a_bad_line`
  seen failing on a `todo!()` parser first. In-game checks under FEA-259, not run.
- [11-30-2026] `sceneplay` on `feat/world-play-scene-play-battles` (WLD-352), official GM
  `SCENEPLAY`: `open <play_id>` runs its `CREATE`, `ACTIVATE` and `OPEN` (the play's
  `MpPlayMatchExcelConfigData` row and entry required, a live play refused) and resends the scene
  play list, `close <play_id>` its `CLOSE`, `battle <play_id> 1` a direct battle, `2` a lose, `3`
  a win and `4 <progress>` an add, through 051's seam (`seam/scene_play.rs`). Replies `opened
  scene play <id>`, `closed scene play <id>` or `scene play <id> battle: <op>`, else the refusal.
  `sceneplay_parses_each_action_and_refuses_a_bad_line` seen failing on a `todo!()` parser first.
  In-game checks under WLD-352, not run.
- [11-30-2026] `sceneplay` review fix on `feat/world-play-scene-play-battles`: every action is
  refused outside the GM's own world (official acts on the own world's plays), and `battle
  <play_id> 1` needs the play open, as `enableBattle`. In-game check under WLD-352, not run.
- [11-30-2026] (16:29:59) `vintage booth|hunt` (node `command.vintage`, Online, custom, with
  `world-play` and `feature-activity`): neither `VintageDecorateBoothReq` nor
  `VintageHuntingStartGalleryReq` has a command id, so this runs the game seam's handlers as the
  requests would, replying `decorated booth <id>` or `transferring to hunting stage <id>`, else
  `<what> refused: <retcode>`. `the_console_line_reads_the_booth_entity_and_its_nodes` covers
  the parser. In-game checks under FEA-263 and FEA-340, not run.
- [12-01-2026] `fungustrain select|backup|clear` (node `command.fungustrain`, Online, custom, with
  `world-play` and `feature-activity`): the fungus training select, backup and clear snapshot
  requests have no 7.2 command id, so this runs 062's training runtime as they would (the select
  also raises the training gallery's select done event), replying `picked ...`, `sent in backup
  <id>` or `cleared dungeon <id>'s snapshot`, else `refused: <retcode>`.
  `the_console_parses_each_request_and_refuses_a_bad_line` covers the parser. In-game checks
  under FEA-267, not run.
- [12-01-2026] `wintercamp snowman` (node `command.wintercamp`, Online, custom, with `world-play`
  and `feature-activity`): `WinterCampEditSnowmanCombinationReq` has no command id, so this runs
  the game seam's handler as the request would (062 "Winter camp snowmen"), replying `edited
  snowman <id>`, else `snowman <id> refused: <retcode>`. The node words are `vintage booth`'s.
  `the_console_line_reads_the_snowman_entity_and_its_nodes` covers the parser. In-game check
  under FEA-343, not run.
- [12-01-2026] `activity score|setscorelimit` (node `command.activity`, Online, custom, with
  `feature-activity`, ACC-300): `score <activity_id> <amount>` runs 062's `add_score_by_gm`
  (`add_score`, official `addScoreWithLimit`, on an opening record), replying `activity <id>:
  added <n>, score <s> of limit <l>`; `setscorelimit <activity_id> <limit>` runs
  `set_score_limit_by_gm` (official GM `ACTIVITY SETSCORELIMIT`), replying `activity <id>: score
  limit set to <l>`; a refusal answers `activity <id> refused: <retcode>`. Official's `SETSCORE`
  (the score set outright, no watcher moved) is not built.
  `activity_parses_score_and_setscorelimit_and_refuses_a_bad_line` covers the parser. In-game
  checks under FEA-228, FEA-234 and FEA-363, not run.
- [12-01-2026] `serverbuff add <buff_id>` (node `command.serverbuff`, Online, custom, CMB-164):
  pushes player-core's `AddServerBuff` for the target's current avatar with the row's own time,
  so the seam's executor runs 043's `add_server_buff` (official
  `PlayerAvatarComp::addServerBuff`); see "Stock commands". Tests in "Tests" (`combat.rs`). The
  in-game check under CMB-164, not run.
- [12-01-2026] (23:11:19) Design, for CMB-33 on `feat/world-play-gallery-team-abilities`: new stock
  `gallery start <gallery_id> | gallery stop <gallery_id>` (node `command.gallery`, Online,
  custom, with `world-play`), official GM `GALLERY` in the target's current scene. `start` runs
  its `INIT` and `START` together through 051's `gallery::start` (the scene's players join, the
  row's `abilityGroupList` and `teamAbilityGroupList` attach as official
  `addAbilityGroupToAllPlayer`) and replies `started gallery <id>`; `stop` is its `STOP`, official
  `forceStopAndClearGallery` with no interrupt and reason `GALLERY_STOP_NONE`, replying `stopped
  gallery <id>`, else `gallery <id> is not running in the player's scene`. A refused start
  answers the play error. Test: `gallery_parses_start_and_stop_and_refuses_a_bad_line`.
- [12-01-2026] `train call` (node `command.train`, Online, custom): the 7.2 train call trigger
  gadget is placed by no group the pack carries (079 "Server group, block and scene Lua"), so
  this emits world-ability's `PlayerTrainCalled` for the target as the gadget's
  `CallPlayerSnezhnayaTrain` would (045), moving a `CALL_PLAYER_TRAIN_IN_RANGE` step whose range
  holds the player (059), and replies `called the train of <uid>`. In-game check under QST-59,
  not run.
- [12-02-2026] `abysswar start <level|region> <id>` (node `command.abysswar`, Online, custom):
  what starts an Abyss war level or limit region in play is unknown (079 "Post-3.4 quest, talk
  and watcher server types"), so this writes state 3 (the 7.2 client's level `Running`, region
  `Start`) through player-quest's `set_abyss_war_state`, moving the steps that wait on it (059),
  and replies `started Abyss war <Level|LimitRegion> <id>`. Test:
  `abysswar_takes_start_a_map_and_one_id`. In-game checks under QST-59 and QST-286, not run.
- [12-02-2026] Design, for CMB-134's drown check on `feat/world-combat-drown-team-kill`: new stock
  `hp <percent>` (node `command.hp`, Online, custom, ACC-302), each living field avatar set to
  that percent of its max HP through 042's `set_hp_ratio`; see "Stock commands". Tests
  `hp_sets_the_living_field_avatars_and_leaves_the_bench_and_the_drowned` and
  `hp_takes_one_percent_from_1_to_100`, seen failing on a `todo!()` stub first. In-game checks
  under ACC-302 and CMB-134, not run.
- [12-02-2026] (02:32:32) `feat/feature-mail-item-limit-type`: `mail` takes
  `--item-limit-type <type>` anywhere on the line (`ArgReader::option_u32`), stored on the mail
  so its claim counts under that type, none when left out (065's entry of this date). Test:
  `mail_takes_an_item_limit_type_wherever_it_stands`. In-game check under FEA-72, not run.
- [12-02-2026] On `feat/feature-exploration-avatar-animal-capture`: `widget catch <monster_id>`
  (with `feature-widget`), the GM twin of Linnea's own net (072, FEA-385). Test:
  `widget_takes_clearcd_or_catch_and_one_monster_id`, seen failing on `todo!()` first. In-game
  checks under FEA-385 and QST-59, not run.
- [12-02-2026] Review fix on the same branch: `widget catch` settles through the seam at once and
  answers its refusal (another avatar, a spent week, no bag room) instead of queuing the request.
- [12-02-2026] On `fix/game-small-followups` (ACC-283): `serverbuff del <buff_id>` pushes
  player-core's `DelServerBuff` for the target's current avatar, so the seam's executor runs
  043's `del_avatar_buff`; see "Stock commands". Tests
  `serverbuff_del_pushes_del_server_buff_for_the_current_avatar` and
  `serverbuff_takes_add_or_del_and_one_buff_id`, seen failing on a `todo!()` stub first. In-game
  check under ACC-283, not run.
- [12-03-2026] (06:30:00) `feat/feature-social-chat-ban`: new stock `chatban <seconds> | chatban
  off` (node `command.chatban`, Online, custom) stands in for the operator's
  `ServerBlockPlayerChatNotify`: it sets player-core's saved `ChatBlock` to now plus the seconds,
  or clears it with `off` (official `is_unlock`); a zero or unreadable count is refused with the
  usage. Both chats then answer 798 until the end (033, MP-75). Test
  `chatban_sets_the_end_from_now_and_off_lifts_it`, seen failing on a `todo!()` stub first.
  In-game check under MP-75, not run.
- [12-03-2026] (12:07:54) On `feat/game-waiting-builds-b`: the custom `group droptag <group_id>
  <config_id> <drop_tag> [level]` over 048's `set_chest_drop_tag` (WLD-224). Tests
  `group_droptag_takes_a_group_a_chest_a_tag_and_an_optional_level`, and world-gadget's
  `a_gm_drop_tag_replaces_the_chest_drop_and_a_level_below_its_rows_fails` and
  `a_gm_drop_tag_leaves_a_boss_chest_alone`, seen failing on `todo!()` stubs first. In-game
  check under WLD-224, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: the custom `gcg deck <char_id,char_id,char_id>
  [action_card_id...]` over 074's `gm_deck::set_deck` (ACC-311), so the card duel checks skip the
  client's deck builder. Argument test `gcg_deck_takes_comma_separated_characters_then_action_cards`,
  written with the parser, not seen failing first. In-game check under ACC-311, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: the custom `areaexplore <area_id>
  <points>|<percent>%` over 069's `explore::set_points_by_gm` (ACC-312). Argument test
  `areaexplore_takes_an_area_and_points_or_a_percent`, written with the parser, not seen failing
  first. In-game check under ACC-312, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: the custom `gcg duel <level_type> <level_id>
  [config_id]` over 074's `duel::start_by_console` (ACC-313). Argument test
  `gcg_duel_takes_a_level_type_a_level_and_an_optional_config`, written with the parser, not seen
  failing first. In-game check under ACC-313, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: `spawn ... --ahead <m>` (ACC-314), `SpawnOp`'s new
  `ahead_m`: the spawn lands that many metres along the avatar's yaw instead of at its feet, so a
  tester whose camera cannot be turned still finds the animal under an aimed shot or a thrown net.
  Tests `a_spawn_ahead_lands_that_far_along_the_avatars_yaw` and the `--ahead` lines of
  `spawn_parses_monsters_with_a_level_and_gadgets_without`, written with the code, not seen failing
  first. In-game check under ACC-314, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: `group setvar <group_id> <name> <value>` (official
  GM `GROUP SETVAR`, ACC-315) and `group reload <group_id>` (official GM `GROUP UNLOAD` then `LOAD`,
  ACC-316), for WLD-172's variable trigger and WLD-178's load trigger. Tests
  `group_setvar_takes_a_group_a_variable_name_and_a_value`, `group_reload_takes_one_group`, seen
  failing on `todo!()` first. In-game checks under ACC-315 and ACC-316, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: `home level <trust_rank>` (official GM `HOME
  LEVEL`, ACC-317) beside `home unlock_module`, for FEA-376's trust rank limits. Test
  `home_takes_unlock_module_and_an_id_or_level_and_a_rank`, seen failing on `todo!()` first.
  In-game check under ACC-317, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: `widget net <monster_id>` (ACC-318), the slotted
  net's capture request built for a monster that flees before a thrown net lands (FEA-195). Test
  `widget_takes_clearcd_or_catch_or_net_and_one_monster_id`, seen failing first. In-game check under
  ACC-318, not run.
- [12-03-2026] On `fix/game-unassigned-fails-12-03`: `questblock unlock|normal` (node
  `command.questblock`, Online, custom, ACC-319) is official GM `QUEST BLOCK UNLOCK|NORMAL`: unlock
  marks the target so 033's `checkMpModeAvailability` skips the started `isMpBlock` quests (the
  domain checks and home entry's quest check stay) and refreshes `IS_MP_MODE_AVAILABLE`; normal
  drops the mark without a refresh. In memory, like official GM set values. Tests
  `questblock_unlock_marks_the_player_and_normal_clears_it` and
  `the_gm_quest_block_unlock_lifts_the_quest_block_until_normal`, seen failing on `todo!()` first.
  In-game check under ACC-319, not run.
- [12-03-2026] On `fix/game-unassigned-fails-12-03`: `team set <avatar_id...>` (node `command.team`,
  Online, custom, ACC-320), no official GM twin: the Party Setup's `SetUpAvatarTeamReq` on the
  current team through the seam's `set_up_current_team` (official `setUpAvatarTeam` with its safe
  state check), the first id leading, so combat checks need no Party Setup clicks. Tests
  `team_guids_follow_the_given_order_and_refuse_an_avatar_not_owned` and
  `team_takes_set_and_at_least_one_avatar`, seen failing on `todo!()` first. In-game check under
  ACC-320, not run.
- [12-03-2026] (18:54:12) On `fix/game-dungeon-start-and-wavebinder`: `kill self` (node
  `command.kill`, Online, custom, ACC-322) is official GM `KILL SELF`, 043's new
  `all_avatar_die_as` with `PLAYER_DIE_KILL_BY_MONSTER`. No dungeon challenge start command: official
  GM has none (challenges start from group Lua; `group event` raises the event that does), and
  dungeon 4069's `DUNGEON_COND_IN_TIME` timer already runs from the instance's creation. Tests
  `kill_self_drops_the_living_field_team_as_killed_by_a_monster` and
  `kill_takes_only_self_and_needs_a_current_avatar_in_a_scene`, seen failing on `todo!()` first.
  In-game check under ACC-322, not run.
- [12-03-2026] On `feat/game-gcg-duel-console-aids`: `gcg hp <char_id|card_guid> <hp>` and `gcg
  dice <element...>` (official multi GM `TOKEN`, `KILL` and `DICE`) over the new `gcg.duel.gm`
  subject and 076's `Operation::Gm` (in-game checks under ACC-313). Tests
  `gcg_hp_takes_a_character_and_an_hp_and_gcg_dice_takes_element_names`, the engine's `gm` tests
  and multi's `gm` room and replay tests, seen failing on `todo!()` stubs first. In-game checks
  under ACC-313, not run.
- [12-04-2026] On `fix/game-quest-teleport-and-galleries`: `fishing cast <bait_id> [fish_entity_id]`
  (node `command.fishing`, Online, custom, ACC-323) is official GM `FISHING CAST`'s
  `castRodByGm`, for clients that cannot aim a cast: the angler's pool chooses the named fish, else
  its first, as if a cast landed on the pool, with the angler state (none or ended) and the bait
  checks kept and `FishChosenNotify` sent; the bite, the battle and the catch stay the client's
  requests. Tests `a_gm_cast_chooses_the_first_fish_or_the_named_one_as_if_cast_at_the_pool` and
  `a_gm_cast_keeps_officials_angler_state_and_bait_checks` (world-gadget, seen failing on `todo!()`
  first) and `fishing_takes_cast_a_bait_and_an_optional_fish`. In-game check under ACC-323, not run.
- [12-04-2026] On `fix/game-quest-teleport-and-galleries` (D-21): `dailytask claim` takes the
  day's commission score reward as Katheryne's talk does, for testers who cannot reach her claim
  option (QST-275). Tests `a_gm_claim_takes_the_score_reward_once_the_day_is_done` (player-quest)
  and `dailytask_takes_set_with_task_ids_or_a_bare_claim`, both seen failing on `todo!()` first.
  In-game check under QST-275, not run.
- [12-03-2026] (21:57:55) On `fix/game-kill-self-whole-team`: `kill self` no longer calls
  `all_avatar_die_as`. Official GM `KILL SELF` (`allAvatarDie`) keeps each avatar's HP, so after
  the die animation `isRevivableAfterAllDead` holds and a dungeon team only slips back
  (`reviveBySlip`) with no prompt, and a settled run slips back instead of quitting, which is
  what ACC-322, DUN-94 and DUN-119 saw in-game. The command now takes each living
  field avatar to 0 HP through 043's `change_hp` under `SUB_KILL_SELF` (past limbo) with
  `PLAYER_DIE_KILL_BY_MONSTER`, the current avatar last so its `AvatarDied` marks the wipe, and
  refuses when godmode keeps the team up; the die prompt, DUN-94 and DUN-119 then follow a real
  wipe. 043's `all_avatar_die_as`, left unused, folded back into `all_avatar_die`. Tests
  `kill_self_takes_the_living_field_team_to_zero_hp_as_killed_by_a_monster`,
  `kill_self_takes_the_current_avatar_last_so_its_death_marks_the_wipe` and
  `kill_self_under_godmode_says_the_team_is_still_up`, seen failing on `todo!()` first. In-game
  check under ACC-322, not run.
- [12-04-2026] (16:36:51) On `fix/game-talk-finish-command`: `talk finish <talk_id>` (node
  `command.talk`, Online, custom, ACC-324) runs 060's `on_talk` with no NPC entity, so a tester
  can finish talk 35801 (ACC-70) without NPC 1006. Test
  `talk_finish_runs_the_talks_execs_and_finishes_the_step_waiting_on_it`, seen failing on
  `todo!()` first. In-game check under ACC-324, not run.
- [12-04-2026] (17:32:00) On `feat/game-clock-and-const-commands`: `clock <hour>[:<minute>]`
  (node `command.clock`, Online, custom, ACC-325), official GM `PLAYER CHANGE_GAME_TIME` through
  world-scene's new `set_game_time_by_gm`, so a tester can reach night-only content (QST-286).
  Tests `a_gm_time_set_moves_a_locked_clock_to_the_next_such_minute_and_refuses_a_guest` and
  `clock_reads_an_hour_or_an_hour_and_minute_of_the_day`, seen failing on `todo!()` first. In-game
  checks under ACC-325, not run.
- [12-04-2026] (17:32:00) On `feat/game-clock-and-const-commands`: `talent unlock <avatar_id>
  <count>` (node `command.talent`, Online, custom, ACC-326), official GM `TALENT UNLOCK` by count
  through player-core's new `unlock_constellations`, for CMB-88's constellation check. Official
  `TALENT LOCK ALL` (every talent off, then a logout) is not built, so a count below the unlocked
  ones is refused. Tests `constellation_talents_are_the_depots_first_ids_and_none_past_its_list`,
  `unlocking_up_to_two_constellations_is_free_and_adds_the_second_s_extra_level`,
  `unlocking_constellations_adds_only_the_missing_and_refuses_fewer_or_past_the_depot` and
  `talent_reads_unlock_an_avatar_and_a_count_up_to_six`, seen failing on `todo!()` first. In-game
  checks under ACC-326, not run.
- [12-04-2026] (18:45:00) On `fix/game-tp-inside-dungeon`: B8 saw `tp 494 613 -1601` inside
  dungeon 1139 (scene 20134) leave the avatar in a void. The server is not at fault on the
  position: a same-scene `tp` is a `Pos` transfer of reason `GM` that keeps the dungeon, sent as
  `ENTER_GOTO` with the requested spot, and the avatar's `SceneEntityAppearNotify` carries it.
  The avatar then fell to y 441 (scene `die_y` 450) and died `ABYSS`; revives at waypoint 7's
  `tranPos` (499, 609.3, -1646), official's revive spot, fell too, while the born point, on
  checkpoint gadget 76001, held. No gadget forms that floor, so the 7.2 client seems not to draw
  the level there; the scene row is in use (`Level_DreamIsland_Mona01`), unlike L13-3's maze.
  Official GM `GOTO` (`transToPos`) jumps within the current scene keeping the avatar's
  rotation; ours sent a zero rotation and now keeps it. Test
  `a_teleport_in_the_current_scene_lands_on_the_spot_facing_the_avatars_way`, seen failing first.
  In-game check under ACC-222, failed once, rerun not run.
- [12-04-2026] (14:20:00) On `docs/client-dream-scene-and-resistance`, B8's missing floor in
  scene 20134 (ACC-222, QST-108), read against official and the 7.2 client. The server owes no
  field: `SceneTagConfigData` gives 20134 no tag in 3.4 or 7.2 (its neighbours 20133, 20136 and
  20139 have `DI_` tags, default ones sent), official `fillSceneDataNotify` drops the scene row's
  own `Level_DreamDungeon_Mona` from `level_config_name_list` as ours does, no map layer row names
  the scene, and `PlayerEnterSceneNotify` carries every field official `Player` sets (`is_skip_ui`
  only for `ENTER_REASON_LUA_SKIP_UI`). Nothing else the server sends names a level, so whether
  the 7.2 install still ships the row's `Level_DreamIsland_Mona01` is a runtime read: the client
  recovery line in `docs/CHECKLIST.md` section 4 names the Unity scene loader RVAs to trace. No
  code change.
- [12-04-2026] (14:40:00) On `feat/game-gm-group-suite-worktop`, two tester aids (lane C8, lane
  A13's A-32): `group suite <group_id> <suite_id>` (official GM `GROUP REFRESH <group> <suite>`,
  046's `refresh` with `SuiteRef::Index`, ACC-327) and `worktop <config_id|entity_id>
  <option_id>` (node `command.worktop`, Online, custom, ACC-328) over 048's new `select_by_gm`,
  which runs `SelectWorktopOptionReq`'s checks and events without the response. Official GM
  `GROUP WORKTOP_SELECT` skips the visibility and reach checks; this one keeps them, as asked.
  Tests `group_suite_takes_a_group_and_a_suite_id`,
  `worktop_reads_a_gadget_entity_id_by_its_category_else_a_config_id` and world-gadget's
  `a_gm_select_runs_the_request_checks_and_raises_select_option`, seen failing on `todo!()`
  first. In-game checks under ACC-327 and ACC-328, not run.
- [12-04-2026] On `fix/game-fishing-cast-mid-rod` (A-33): `fishing cast` also acts while the
  target's rod is cast and no fish is chosen, choosing at once at the bobber (048), since the 7.2
  client bites only with a bobber out. The ACC-323 check now casts the rod first; not run.
- [12-05-2026] (00:24:46) On `fix/game-console-quest-finish-parent`: `quest finish-parent
  <main_id>` (a title resolves to its main), official GM `QUEST FINISH FATHER <parent_quest_id>`
  over 058's new `force_finish_parent`; refuses `--force` like `finish` and `clear`, and a main the
  player never started (`main quest <id> was never started`, official's `findParentQuest` check).
  The reply is `finished main quest <id>` once the parent reads finished, else a line saying a step
  refused its accept or finish. 035's `QuestAction` gains `QUEST_ACTION_FINISH_PARENT = 4`, with
  `quest_id` a main id as for `clear`; node `command.quest` as for the other actions. Tests
  `quest_parses_accept_and_finish_with_force_for_accept_only` (widened) and
  `finishing_a_parent_finishes_its_steps_and_refuses_a_main_never_started`, seen failing on
  `todo!()` first. In-game checks under ACC-329, not run.
- [12-05-2026] (07:07:18) `quest finish-parent` replies `main quest <id> was already finished`
  for a main that ended before and whose walk ended nothing, and `main quest <id> has no row` for a
  main with no row (058's `QuestError::UnknownMain`), apart from one never started. Tests
  `finishing_a_parent_finishes_its_steps_and_refuses_a_main_never_started` (widened) and
  `finishing_a_parent_names_a_main_with_no_row_and_one_no_step_ended`, seen failing on `todo!()`
  first. No new in-game check: console reply text only.
- [12-05-2026] On `feat/game-console-kill-one` (C-41): `kill <entity_id>` (official GM `KILL
  ENTITY`) and `kill config <config_id>` (the nearest living member of that group config) kill one
  monster or gadget through `killall`'s death path, refusing any other kind, so WLD-317's Cryo
  Cicin Mage can die while her cicins stand. Tests
  `kill_config_takes_the_nearest_living_monster_of_that_config_in_the_scene`,
  `kill_an_entity_id_kills_that_monster_or_gadget_alone_as_the_current_avatar`,
  `kill_refuses_an_avatar_an_unknown_id_and_the_dead` and
  `kill_takes_self_an_entity_id_or_a_config_and_self_needs_a_current_avatar` (renamed from
  `kill_takes_only_self_and_needs_a_current_avatar_in_a_scene`), seen failing on `todo!()` first.
  In-game check under ACC-343, not run.
- [12-06-2026] On `feat/game-console-kill-one` (review fixes): `kill config` no longer picks the
  nearest match; HP-less gadgets are no candidates, one killable member dies and several are
  listed with their groups for `kill <entity_id>`. Error replies name the typed id (the scene's
  own id no longer reads as 0), and a second kill on a monster held at its limbo floor says so
  instead of `ZeroDelta`. Tests `kill_config_kills_its_one_killable_member_in_the_scene`,
  `kill_config_lists_several_killable_members_and_kills_none` (replacing
  `kill_config_takes_the_nearest_living_monster_of_that_config_in_the_scene`),
  `kill_refuses_the_scene_a_gadget_with_no_hp_and_a_monster_at_its_limbo_floor` and
  `kill_an_hp_less_monster_runs_the_script_kill_pipeline`, seen failing on the old code first.
- [12-06-2026] On `fix/feature-vintage-hunt-scene-check` (D-18's FEA-265 run): `kill gadget
  <gadget_id>` is official GM `KILL GADGET`, whose `foreachEntity` stops at its first match: one
  gadget a call, the living one of that gadget id with the lowest entity id in the player's scene
  (official's map is unordered, so the lowest id stands in for its first; another loaded group's
  gadget may come first). It dies through `kill`'s path (`SUB_GM`, the current avatar the killer),
  so group `ANY_GADGET_DIE` triggers run as for a real kill; when that first match has no HP, the
  command is refused and nothing dies, as official's `subCurHpToZero` leaves it. Escort stops that
  wait on abyss cores (5079's challenge 2009006) are cleared with one call per core. Tests
  `kill_gadget_takes_the_lowest_entity_id_of_that_gadget_id_in_the_scene_and_stops` and
  `kill_takes_self_an_entity_id_a_config_or_a_gadget_id_and_self_needs_a_current_avatar`
  (renamed, widened), seen failing first. In-game check under ACC-343, not run.
- [12-06-2026] On `fix/world-home-gm-level` (B27, FEA-376): `home level` lowered the realm's rank
  but not 075's copy the realm depot reads (`on_level` took the lower rank for a late event), and
  did nothing with the home unloaded. The seam now starts an unloaded home (`start_home`), sets the
  rank there and the owner's copy through `snapshot::on_level_by_gm`; a target with no realm is
  refused. Tests `a_gm_level_in_the_owners_home_lowers_the_home_and_the_owners_copy`,
  `a_gm_level_outside_the_home_starts_it_and_lowers_the_owners_copy`,
  `a_gm_level_for_a_player_with_no_realm_starts_no_home` and feature-home
  `a_gm_level_below_the_snapshot_still_lowers_it`, seen failing on `todo!()` first. ACC-317's
  check unticked and a second added for the unloaded home; not run.
- [12-06-2026] On `fix/feature-gcg-level-gm` (C21 GCG-67): `gcg level <invokation_level>` sets
  the target's Invokation level as official GM `GCG_GROWTH LEVEL` (074's `progress::gm_set_level`),
  so a weekly guest can be pinned on a lower level's duel. Test `gcg_level_takes_one_level`, seen
  failing on `todo!()` first. ACC-345 added with an unticked check; not run.
- [12-06-2026] On `fix/game-avatar-level-gm` (C22 C-43): `avatar level <avatar_id> <level>` sets
  an owned avatar's level as official GM `BREAK` then `LEVEL` (056's `set_level_by_gm`), so the
  Theater's cast pick can be given Lv. 60 own characters. Tests
  `avatar_level_raises_an_owned_avatar_and_the_promote_level_it_needs` and
  `avatar_level_refuses_an_unowned_avatar_a_level_past_the_cap_and_a_bad_line`, seen failing on
  `todo!()` first. ACC-346 added with an unticked check; not run.
- [12-09-2026] (09:30:33) Plan 088 removed `CommandSpec`, `SpecKind`, `ArgReader` and
  `commands/args.rs`: every command is a `CommandDef` on the command tree, its words parsed by
  `open-shen-commands`.
- [12-09-2026] (10:58:08) The chat busy reply past 4 waiting lines is now "Too many lines are
  waiting for an answer. Wait for an answer, then send this line again." instead of `busy: wait
  for the last answer`.
- [12-10-2026] (12:48:24) On `feat/quest-state-verbs`, for the GM panel's quest graph:
  `quest state <player> <quest> <unstarted|running|finished|failed>` (`command.quest.state`) and
  `quest content <player> <running_quest> <finish|fail> <index> <progress>`
  (`command.quest.content`), over player-quest's new `set_state` and `set_content`; `QuestOp`
  gains `state` and `list`, `QuestAction` gains `STATE` and `CONTENT`. `running` drops an ended
  main's record (the `quest clear` removal without its accept-by-cond, plus
  `CancelFinishParentQuestNotify` for a finished one) before the forced accept, refused first if
  that accept would be; `finished` and `failed` on a step an ended main recorded only rewrite the
  record; a step that settles on its own in another state is refused naming it; `unstarted`
  cancels a live main no other step holds unless it has finishes or vars. `tp <player> scene
  <scene>` teleports to the scene's born point through `TransferDest::Born` (`TeleportOp.born`,
  field 6, as 088's position design holds field 5 for `to_uid`). Behaviour tests in
  player-quest `api.rs`, parse and node tests in `commands/quest.rs` and `player_ops.rs`, reply
  tests in `admin/exec.rs`. ACC-387, ACC-388 and ACC-389 added with unticked checks; not run.
- [12-13-2026] (02:32:38) On `fix/game-tp-guest-dungeon`, design: `tp` let a co-op guest move into
  any scene of the host's world, a dungeon included, while `PlayerEnterDungeonReq` and the
  `dungeon` command refuse a guest (`MP_IN_MP_MODE`, `EntryLead::Owner`). Every `tp` form ends in
  `admin::exec::teleport` (a teleport to a player is made a `TeleportOp` on the target's game), so
  the rule lives there: when the target is not `WorldOwner` and the destination resolves to a
  scene of this world other than the one the target stands in, the reply is
  `admin-teleport-guest-scene` and no transfer starts. A position or born point in the current
  scene stays allowed, and so does a scene of another world kind, which `reachable` already limits
  to the guest's own big world. A guest may still reach other world and room scenes through
  unlocked trans points; `tp` is stricter, as the brief asks. Operators do not bypass the rule
  with `.others` or from the console: it guards the host's world state (dungeon instances, scene
  lifetimes), not a permission, and the `dungeon` command refuses a guest for any caller too; an
  operator can move the host, or the guest after leaving co-op. Tests in `admin/exec.rs`: a
  guest's position and born teleports into a dungeon scene are refused with the reply, the host's
  own works, a guest's position teleport in the current scene works. A new unticked check under
  ACC-222; not run.
- [12-27-2026] (00:32:00) On `feat/server-0114`: `tp` from outside into a dungeon's scene is refused
  with `admin-teleport-dungeon-scene`, which names the dungeon and the `dungeon` line to use, or with
  `admin-teleport-dungeon-scene-shared` and all the ids where several share the scene. To a player inside
  a dungeon it is `admin-teleport-target-in-dungeon`, unless both stand in that scene. The scene
  loads without its dungeon's instance, so quest states can't be read there and its scripts do nothing.
  Only a scene of type `SCENE_DUNGEON` that a dungeon row names counts: the pack's other dungeon scenes
  have no dungeon to enter, and scenes 20261 (a world scene) and 50020 (a room) are entered as before.
  Within the scene `tp` works, after the guest rule. Only `en-US` has the message, the other languages
  fall back to it. Tests in `admin/exec.rs`; the checks under ACC-222 that went to such a scene by `tp`
  alone now enter the dungeon first. Not run in the game.
