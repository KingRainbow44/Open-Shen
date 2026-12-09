# Commands

This page lists every command the game server accepts, in alphabetical order.

> [!IMPORTANT]
> This page is generated from the command tree. Do not edit it by hand. Regenerate it
> with `OPEN_SHEN_BLESS_COMMANDS=1 cargo test -p open-shen -p open-shen-game command_reference`.

Each usage line is one form of the command:

- a plain word is typed as shown;
- `<name>` is a value the line must give, and `[name]` is one it may leave out;
- `<name>...` takes one or more words, `<name...>` takes the rest of the line, and `[name...]` is
  either but may be left out;
- `[x=<count>]` is a named parameter, written `x5`, `x=5` or `count=5`, after the other values and
  in any order;
- a value with spaces, or one that would read as a named parameter, goes in double quotes:
  `"Mystic Enhancement Ore"`;
- `<player>` is `@<uid>`, `@s` (the player who runs the line), `@a` (every online player), `@w`
  (every player in the caller's world), or the uid or nickname of an online player. An offline
  player takes `@<uid>`. `@a` and `@w` need `command.selector.many`. After `target`, a line may
  leave `<player>` out.

Each section ends with the permission nodes of its command: the command's own node, those of its
subcommands and of the words and named parameters that need their own grant, and `.others`, which
a line aimed at another player needs. [Permissions](ADMINISTRATION.md#permissions) describes how
nodes are granted.

A command that is not yet on the command tree still reads its line with its previous parser, and
its usage follows that parser's notation. It takes its player as `@<uid>`, `@s`, `@a` or `@w`
anywhere in the line. A line with none runs on the player set with `target`, else on the caller.

## abysswar

Start an Abyss war level or limit region for the player.

- `abysswar start <level|region> <id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.abysswar`, `command.abysswar.others`.

## actdungeon

Start an effigy, effigy challenge V2, channeller slab, char amusement, chess, Irodori chess or fungus fighter dungeon.

- `actdungeon effigy <challenge_id> <difficulty> [condition_id...]`
- `actdungeon effigy2 <level_id> <difficulty> [skill_no]`
- `actdungeon slab <dungeon_index> <difficulty> [condition_id...]`
- `actdungeon amusement <stage_id>`
- `actdungeon chess <map_id>`
- `actdungeon irodori <level_id> [--hard] [card_id...]`
- `actdungeon fungus <dungeon_id>`
- `actdungeon fungusplot <dungeon_id> <fungus_id...>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.actdungeon`, `command.actdungeon.others`.

## activity

Add score to an opening activity, or set its score limit.

- `activity score <activity_id> <amount>`
- `activity setscorelimit <activity_id> <limit>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.activity`, `command.activity.others`.

## announce

Show a banner to every online player for some seconds.

- `announce <seconds> <text...>`

Permissions: `command.announce`.

## areaexplore

Set the explore points or percent of a level 1 area of a player's scene.

- `areaexplore <player> <area> <amount>`

Targets an online player.

Permissions: `command.areaexplore`, `command.areaexplore.others`.

## avatar

Give the player an avatar, or set an owned avatar's level.

- `avatar add <avatar_id>`
- `avatar level <avatar_id> <level>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.avatar`, `command.avatar.others`.

## chatban

Keep the player from world and private chat for a time, or lift it.

- `chatban <seconds>`
- `chatban off`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.chatban`, `command.chatban.others`.

## chess

Finish or clear chess maps, or set the chess level, of the opening chess activity.

- `chess finishmap <map_id>`
- `chess clearmap`
- `chess level <level>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.chess`, `command.chess.others`.

## clock

Move the player's in-world clock forward to a time of day.

- `clock <hour>[:<minute>]`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.clock`, `command.clock.others`.

## daily

Run the player's daily reset now, even before a saved reset on a later day.

- `daily refresh`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.daily`, `command.daily.others`.

## dailytask

Replace the player's commissions, claim the score reward or zero task vars.

- `dailytask set <daily_task_id...>`
- `dailytask claim`
- `dailytask resetvar [daily_task_id]`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.dailytask`, `command.dailytask.others`.

## dungeon

Enter a dungeon by id from where the player stands.

- `dungeon <dungeon_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.dungeon`, `command.dungeon.others`.

## dungeonteam

Form the host's ready co-op team of every world player for a dungeon.

- `dungeonteam <dungeon_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.dungeonteam`, `command.dungeonteam.others`.

## dynamicgroup

Register a dynamic\_load group of the player's scene so it loads by distance.

- `dynamicgroup reg <group_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.dynamicgroup`, `command.dynamicgroup.others`.

## energy

Fill the field team's elemental burst energy.

- `energy`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.energy`, `command.energy.others`.

## expedition

Start, recall or take the reward of a path of the opening expedition activity.

- `expedition start <path_id> <avatar_id...>`
- `expedition recall <path_id>`
- `expedition reward <path_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.expedition`, `command.expedition.others`.

## fishing

Make a player's fishing pool choose a fish for the next bite.

- `fishing cast <player> <bait> [fish]`: Choose the named fish entity, else the pool's first, for that bait.

Targets an online player.

Permissions: `command.fishing`, `command.fishing.cast`, `command.fishing.others`.

## fungus

Capture or cultivate a fungus of the opening fungus fighter activity.

- `fungus capture <fungus_id>`
- `fungus cultivate <cultivate_id> <step>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.fungus`, `command.fungus.others`.

## fungustrain

Pick, back up or clear a fungus training run, as the requests would.

- `fungustrain select <fungus_id,...> [<backup_id,...>]`
- `fungustrain backup <fungus_id>`
- `fungustrain clear <dungeon_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.fungustrain`, `command.fungustrain.others`.

## gacha

Read the pack's gacha tables again and swap them into every world on this game.

- `gacha reload`

This command is not yet on the command tree. The usage above is that of its previous parser.

Permissions: `command.gacha`.

## gallery

Start or stop a gallery in a player's scene.

- `gallery start <player> <gallery>`: Initialise and start a gallery for every player in the scene.
- `gallery stop <player> <gallery>`: Stop a running or only initialised gallery, uninterrupted.

Targets an online player.

Permissions: `command.gallery`, `command.gallery.start`, `command.gallery.stop`, `command.gallery.others`.

## gcg

Drive a player's card game: weekly guests, level, deck, duels and duel changes.

- `gcg week <player> <guests>...`: Pin this week's weekly guests, in order, until the Monday reset.
- `gcg level <player> <level>`: Set the Invokation level, its experience at 0.
- `gcg deck <player> <characters> [cards...]`: Write and activate a test deck, filled with legal cards.
- `gcg duel <player> <level_type> <level> [config]`: Start a duel as its cat, board or guest would.
- `gcg hp <player> char <character> <hp>`: A character id; a card whose guid equals it is set instead.
- `gcg hp <player> card <guid> <hp>`: Set the HP of a character card in the running duel.
- `gcg dice <player> <dice>...`: Replace the dice in the running duel.
- `gcg hand <player> <card>`: Add an action card to the hand in the running duel.

Targets an online player.

Permissions: `command.gcg`, `command.gcg.week`, `command.gcg.level`, `command.gcg.deck`, `command.gcg.duel`, `command.gcg.hp`, `command.gcg.dice`, `command.gcg.hand`, `command.gcg.others`.

## give

Give an item to a player.

- `give <player> <item> [count]`

Aliases: `g`.

Targets a player, online or offline.

Permissions: `command.give`, `command.give.others`.

## godmode

Make a player's avatars take no damage, or end it.

- `godmode <player> on`
- `godmode <player> off`

Aliases: `god`.

Targets an online player.

Permissions: `command.godmode`, `command.godmode.others`.

## group

Raise a Lua event on, or retag a chest in, a group in the player's scene.

- `group event <group_id> <EVENT_NAME> [param1] [param2] [param3] [source]`
- `group droptag <group_id> <config_id> <drop_tag> [level]`
- `group setvar <group_id> <name> <value>`
- `group reload <group_id>`
- `group suite <group_id> <suite_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.group`, `command.group.others`.

## grouplink

Drive the group link bundles of a player in their own world.

- `grouplink register <player> <bundle> <activity>`: Register a bundle under an open activity, asking for its groups.
- `grouplink unregister <player> <bundle> [force]`: Drop a bundle and its groups; force unloads them at once.
- `grouplink activate <player> <bundle>`: Activate a registered bundle.
- `grouplink finish <player> <bundle>`: Finish a registered bundle, paying its reward.
- `grouplink clear <player>`: Unregister every bundle and wipe the record.

Targets an online player.

Permissions: `command.grouplink`, `command.grouplink.register`, `command.grouplink.unregister`, `command.grouplink.activate`, `command.grouplink.finish`, `command.grouplink.clear`, `command.grouplink.others`.

## heal

Revive a player's field team and refill its HP.

- `heal <player>`

Aliases: `h`.

Targets an online player.

Permissions: `command.heal`, `command.heal.others`.

## help

List the commands you may run, or describe one.

- `help [page]`
- `help [command] [subcommands...]`

Aliases: `?`.

Any caller may run this command.

## hideandseek

Start a hide and seek play on a map, or end its stage or the play.

- `hideandseek start <map_id>`
- `hideandseek match <map_id> <match_id>`
- `hideandseek endstage`
- `hideandseek end`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.hideandseek`, `command.hideandseek.others`.

## home

Unlock a Serenitea Pot realm, or set the home trust rank of a player.

- `home unlock_module <player> <module>`: Unlock a realm module; the first one also creates the home.
- `home level <player> <rank>`: Set the trust rank of the player's own home.

Targets an online player.

Permissions: `command.home`, `command.home.unlock_module`, `command.home.level`, `command.home.others`.

## hp

Set the living field team's HP to a percent of its max.

- `hp <percent>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.hp`, `command.hp.others`.

## irodori

Finish a flower theme of the opening Irodori activity.

- `irodori flowerfinish <theme_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.irodori`, `command.irodori.others`.

## kick

Disconnect a player.

- `kick <player>`

Targets an online player.

Permissions: `command.kick`, `command.kick.others`.

## kill

Let the field team fall as if a monster killed it, or kill one monster or gadget.

- `kill self|<entity_id>|config <config_id>|gadget <gadget_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.kill`, `command.kill.others`.

## killall

Kill the monsters in sight, or in the scene or one group; force past limbo.

- `killall [all|group_id] [force]`

This command is not yet on the command tree. The usage above is that of its previous parser.

Aliases: `kill_all_monster`.

Targets an online player.

Permissions: `command.killall`, `command.killall.others`.

## leveltag

Change to a level tag in the player's own world.

- `leveltag <level_tag_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.leveltag`, `command.leveltag.others`.

## list

Count the players online on each game.

- `list`

Aliases: `online`.

Permissions: `command.list`.

## lockpoint

Lock scene points again, as before an unlock, until a quest opens them.

- `lockpoint <scene_id> <point_id...>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.lockpoint`, `command.lockpoint.others`.

## mail

Send a player a mail with up to 10 attachments.

- `mail <player> <title> <body> [attachments...] [limit=<limit_type>]`

Named parameters:

- `limit=<limit_type>` or `limit_type=<limit_type>`: The item limit the attachments count against.

Targets a player, online or offline.

Permissions: `command.mail`, `command.mail.others`.

## mpblock

Block the player from co-op for some seconds, kicking its guests; 0 lifts it.

- `mpblock <seconds>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.mpblock`, `command.mpblock.others`.

## mpplay

Open, close, match or clear a player's mp plays.

- `mpplay open <player> <play>`: Open an mp play; its entry's groups load on the own main world.
- `mpplay close <player> <play>`: Close an mp play and cancel its match.
- `mpplay match <player> <play>`: Start matching an open mp play.
- `mpplay clear <player>`: Clear every mp play battle of the player.

Targets an online player.

Permissions: `command.mpplay`, `command.mpplay.open`, `command.mpplay.close`, `command.mpplay.match`, `command.mpplay.clear`, `command.mpplay.others`.

## openstate

Set an open state, open every one, or reset to what a fresh login opens.

- `openstate <id> [value]`
- `openstate all`
- `openstate reset`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.openstate`, `command.openstate.others`.

## permission

Set an account's permissions, or swap one set for another on every account.

- `permission set <account> <permissions>`: Replace one account's permissions.
- `permission replace <from> <to>`: Swap one permission set for another on every account holding it.

Aliases: `perm`.

Permissions: `admin.account.permissions`, `admin.account.permissions.set`, `admin.account.permissions.replace`.

## prop

Set one of a player's properties.

- `prop <player> <prop> <value>`

Aliases: `setprop`.

Targets an online player.

Permissions: `command.setprop`, `command.setprop.others`.

## quest

Accept or finish a player's quests, or clear or finish a main quest.

- `quest accept <player> <quest> [force]`: Accept a quest step; force skips the startability gate.
- `quest finish <player> <quest>`: Finish a running quest step, as its own finish would.
- `quest clear <player> <main_quest>`: Clear a main quest and its steps, so it can start again.
- `quest finish-parent <player> <main_quest>`: Finish a running main quest and its open steps.

Aliases: `q`.

Targets an online player.

Permissions: `command.quest`, `command.quest.accept`, `command.quest.force`, `command.quest.finish`, `command.quest.clear`, `command.quest.finish_parent`, `command.quest.others`.

## quest-report

List the main quests the gate blocks, with this game's failed execs.

- `quest-report --live [--json] [--main <id>]`

This command is not yet on the command tree. The usage above is that of its previous parser.

Aliases: `questreport`.

Permissions: `command.questreport`.

## questblock

Let the player into co-op past its co-op blocking quests, or restore the block.

- `questblock unlock|normal`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.questblock`, `command.questblock.others`.

## randtask

Spawn a random task at the nearest point of the player's zone.

- `randtask <rand_task_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.randtask`, `command.randtask.others`.

## rankedmatch

Win the ranked match level of a gallery with a score.

- `rankedmatch finish <gallery_id> <score>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.rankedmatch`, `command.rankedmatch.others`.

## recharge

Grant a recharge product as if the player had bought it.

- `recharge <player> mcoin <product>`
- `recharge <player> card <product>`
- `recharge <player> battle-pass`

Targets an online player.

Permissions: `command.recharge`, `command.recharge.others`.

## relog

Send the player back to the login screen to log in again.

- `relog`

This command is not yet on the command tree. The usage above is that of its previous parser.

Aliases: `reconnect`.

Targets an online player.

Permissions: `command.relog`, `command.relog.others`.

## rolecombat

Win the Imaginarium Theater act the player stands in, or clear the run.

- `rolecombat win`
- `rolecombat reset`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.rolecombat`, `command.rolecombat.others`.

## sceneplay

Open or close one of a player's scene plays, or drive its battle.

- `sceneplay open <player> <play>`: Create, activate and open a scene play in one go.
- `sceneplay close <player> <play>`: Close a scene play, interrupting its battle.
- `sceneplay battle <player> <play> <step>`: Start a battle (1), lose (2) or win (3) it, or add progress (4).
- `sceneplay battle <player> <play> <step> <progress>`: Start a battle (1), lose (2) or win (3) it, or add progress (4).

Targets an online player.

Permissions: `command.sceneplay`, `command.sceneplay.open`, `command.sceneplay.close`, `command.sceneplay.battle`, `command.sceneplay.others`.

## serverbuff

Add a server buff to the current avatar or its team, or remove one.

- `serverbuff add|del <buff_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.serverbuff`, `command.serverbuff.others`.

## spawn

Spawn monsters or gadgets at a player.

- `spawn monster <player> <monster> [affixes...] [x=<count>] [lv=<level>] [ah=<ahead>]`: Spawn monsters, with affixes, at a level.
- `spawn gadget <player> <gadget> [x=<count>] [ah=<ahead>]`: Spawn gadgets.

Named parameters:

- `x=<count>` or `count=<count>`: How many to spawn.
- `lv=<level>` or `level=<level>`: The monsters' level.
- `ah=<ahead>` or `ahead=<ahead>`: Metres ahead of the player.

Targets an online player.

Permissions: `command.spawn`, `command.spawn.monster`, `command.spawn.gadget`, `command.spawn.others`.

## suite

Add a suite to a group loaded in the player's scene.

- `suite <group_id> <suite_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.suite`, `command.suite.others`.

## talent

Unlock an owned avatar's constellations up to a count, free.

- `talent unlock <avatar_id> <count>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.talent`, `command.talent.others`.

## talk

Finish a talk as the client's talk request does: its execs, then its quests.

- `talk finish <talk_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.talk`, `command.talk.others`.

## target

Remember a target for the commands that follow, or forget it.

- `target <player>`
- `target off`

Aliases: `t`.

Any caller may run this command.

## team

Replace the player's field team, the first avatar leading.

- `team set <avatar_id...>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.team`, `command.team.others`.

## time

Move the region's game clock, or put it back to real time.

- `time set <time>`: Set the clock to an RFC 3339 time.
- `time shift <duration>`: Move the clock by days, hours, minutes and seconds.
- `time reset`: Put the clock back to real time.

Permissions: `command.time`, `command.time.set`, `command.time.shift`, `command.time.reset`.

## tp

Teleport a player to a position, in their scene or another.

- `tp <player> <x> <y> <z> [scene]`

Aliases: `teleport`.

Targets an online player.

Permissions: `command.tp`, `command.tp.others`.

## train

Call the player's Snezhnaya train where they stand.

- `train call`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.train`, `command.train.others`.

## unlockmap

Unlock every waypoint, area and map fog for a player.

- `unlockmap <player>`

Targets an online player.

Permissions: `command.unlockmap`, `command.unlockmap.others`.

## vintage

Decorate a Vintage market booth or start a hunting stage, as the requests would.

- `vintage booth <entity_id> [<parent_index>:<config_id>:<slot>...]`
- `vintage hunt <stage_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.vintage`, `command.vintage.others`.

## weather

Force the climate of the player's weather area, or clear it.

- `weather sunny|cloudy|rain|thunderstorm|snow|mist|desert [forecasts]`
- `weather clear`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.weather`, `command.weather.others`.

## widget

Clear a player's gadget cooldowns, or catch an animal with a net.

- `widget clearcd <player>`: Clear every gadget cooldown, as after a rewound clock.
- `widget catch <player> <monster>`: Settle Linnea's net from the current avatar at the nearest such monster.
- `widget net <player> <monster>`: Send the slotted gadget net's catch at the nearest such monster.

Targets an online player.

Permissions: `command.widget`, `command.widget.clearcd`, `command.widget.catch`, `command.widget.net`, `command.widget.others`.

## wintercamp

Edit a winter camp snowman, as the request would.

- `wintercamp snowman <entity_id> [<parent_index>:<config_id>:<slot>...]`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.wintercamp`, `command.wintercamp.others`.

## worktop

Select a worktop option as the player's client would, triggers included.

- `worktop <config_id|entity_id> <option_id>`

This command is not yet on the command tree. The usage above is that of its previous parser.

Targets an online player.

Permissions: `command.worktop`, `command.worktop.others`.
