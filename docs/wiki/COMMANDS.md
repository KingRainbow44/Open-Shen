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

Start an activity dungeon for a player, with the checks its start request runs.

- `actdungeon effigy <player> <challenge> <difficulty> [conditions...]`: Start an effigy challenge with its conditions.
- `actdungeon effigy2 <player> <level> <difficulty> [skill]`: Start an effigy challenge V2 level, normal at difficulty 0.
- `actdungeon slab <player> <stage> <difficulty> [conditions...]`: Start a channeller slab loop dungeon with its conditions.
- `actdungeon amusement <player> <stage>`: Start a char amusement stage.
- `actdungeon chess <player> <map>`: Start a chess map.
- `actdungeon irodori <player> <level> [hard] [cards...]`: Start an Irodori chess level, hard for its hard map, with cards.
- `actdungeon irodori <player> <level> [cards...]`: Start an Irodori chess level, hard for its hard map, with cards.
- `actdungeon fungus <player> <dungeon>`: Start a fungus fighter training dungeon.
- `actdungeon fungusplot <player> <dungeon> <fungus>...`: Start a fungus fighter plot dungeon with the picked fungus.

Targets an online player.

Permissions: `command.actdungeon`, `command.actdungeon.effigy`, `command.actdungeon.effigy2`, `command.actdungeon.slab`, `command.actdungeon.amusement`, `command.actdungeon.chess`, `command.actdungeon.irodori`, `command.actdungeon.fungus`, `command.actdungeon.fungusplot`, `command.actdungeon.others`.

## activity

Add score to a player's opening activity, or set its score limit.

- `activity score <player> <activity> <amount>`: Add score, up to the activity's score limit.
- `activity setscorelimit <player> <activity> <limit>`: Set the activity's score limit.

Targets an online player.

Permissions: `command.activity`, `command.activity.score`, `command.activity.setscorelimit`, `command.activity.others`.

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

Finish or clear a player's chess maps, or set their chess level.

- `chess finishmap <player> <map>`: Finish a chess map.
- `chess clearmap <player>`: Clear every finished chess map.
- `chess level <player> <level>`: Set the chess level.

Targets an online player.

Permissions: `command.chess`, `command.chess.finishmap`, `command.chess.clearmap`, `command.chess.level`, `command.chess.others`.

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

Enter a dungeon from where the player stands.

- `dungeon <player> <dungeon>`

Targets an online player.

Permissions: `command.dungeon`, `command.dungeon.others`.

## dungeonteam

Form the host's ready co-op team of every world player for a dungeon.

- `dungeonteam <player> <dungeon>`

Targets an online player.

Permissions: `command.dungeonteam`, `command.dungeonteam.others`.

## dynamicgroup

Register a group of a player's scene that loads by distance.

- `dynamicgroup reg <player> <group>`: Register the group with the player as its owner.

Targets an online player.

Permissions: `command.dynamicgroup`, `command.dynamicgroup.reg`, `command.dynamicgroup.others`.

## energy

Fill the elemental burst energy of a player's field team.

- `energy <player>`

Targets an online player.

Permissions: `command.energy`, `command.energy.others`.

## expedition

Start, recall or take the reward of a player's expedition path.

- `expedition start <player> <path> <avatars>...`: Send avatars on a path, as the 7.2 client no longer can.
- `expedition recall <player> <path>`: Recall the avatars of a path.
- `expedition reward <player> <path>`: Take the reward of a finished path.

Targets an online player.

Permissions: `command.expedition`, `command.expedition.start`, `command.expedition.recall`, `command.expedition.reward`, `command.expedition.others`.

## fishing

Make a player's fishing pool choose a fish for the next bite.

- `fishing cast <player> <bait> [fish]`: Choose the named fish entity, else the pool's first, for that bait.

Targets an online player.

Permissions: `command.fishing`, `command.fishing.cast`, `command.fishing.others`.

## fungus

Capture or cultivate a fungus of a player's fungus fighter activity.

- `fungus capture <player> <fungus>`: Capture a fungus.
- `fungus cultivate <player> <cultivation> <step>`: Run a fungus cultivation at a step.

Targets an online player.

Permissions: `command.fungus`, `command.fungus.capture`, `command.fungus.cultivate`, `command.fungus.others`.

## fungustrain

Pick, back up or clear a player's fungus training run, as its requests would.

- `fungustrain select <player> <fight> [backup]`: Pick the fungus to fight and their backups.
- `fungustrain backup <player> <fungus>`: Send in a backup fungus.
- `fungustrain clear <player> <dungeon>`: Clear the training snapshot of a dungeon.

Targets an online player.

Permissions: `command.fungustrain`, `command.fungustrain.select`, `command.fungustrain.backup`, `command.fungustrain.clear`, `command.fungustrain.others`.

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

Raise a script event on, or change, a group loaded in a player's scene.

- `group event <player> <group> <event> [param1] [param2] [param3] [source]`: Raise a script event on the group.
- `group droptag <player> <group> <config_id> <drop_tag> [level]`: Retag a standing common chest of the group.
- `group setvar <player> <group> <variable> <value>`: Set a variable the group's script declares.
- `group reload <player> <group>`: Unload the group and load it again from its save.
- `group suite <player> <group> <suite>`: Refresh the group to a suite, as its script would.

Targets an online player.

Permissions: `command.group`, `command.group.event`, `command.group.droptag`, `command.group.setvar`, `command.group.reload`, `command.group.suite`, `command.group.others`.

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

- `hideandseek start <player> <map>`: Start a play for the players in the world.
- `hideandseek match <player> <map> <match>`: Start a play for the world's players as a match's team.
- `hideandseek endstage <player>`: End the play's stage as a success.
- `hideandseek end <player>`: End the play, unless it is settling.

Targets an online player.

Permissions: `command.hideandseek`, `command.hideandseek.start`, `command.hideandseek.match`, `command.hideandseek.endstage`, `command.hideandseek.end`, `command.hideandseek.others`.

## home

Unlock a Serenitea Pot realm, or set the home trust rank of a player.

- `home unlock_module <player> <module>`: Unlock a realm module; the first one also creates the home.
- `home level <player> <rank>`: Set the trust rank of the player's own home.

Targets an online player.

Permissions: `command.home`, `command.home.unlock_module`, `command.home.level`, `command.home.others`.

## hp

Set a player's living field team to a percent of its max HP.

- `hp <player> <percent>`

Targets an online player.

Permissions: `command.hp`, `command.hp.others`.

## irodori

Finish a flower theme of a player's Irodori activity.

- `irodori flowerfinish <player> <theme>`: Finish a flower theme.

Targets an online player.

Permissions: `command.irodori`, `command.irodori.flowerfinish`, `command.irodori.others`.

## kick

Disconnect a player.

- `kick <player>`

Targets an online player.

Permissions: `command.kick`, `command.kick.others`.

## kill

Take a player's field team down, or kill one monster or gadget.

- `kill <player> self`: Take the field team down, as if a monster killed it.
- `kill <player> <entity_id>`: Kill one monster or gadget by its entity id.
- `kill <player> config <config_id>`: Kill the one living monster or gadget of a group config.
- `kill <player> gadget <gadget_id>`: Kill the living gadget of that id with the lowest entity id.

Targets an online player.

Permissions: `command.kill`, `command.kill.others`.

## killall

Kill the monsters a player sees, or those of the scene or one group.

- `killall <player> [all] [force]`: Kill through abilities that keep a monster above 0 HP too.
- `killall <player> [group] [force]`: Kill through abilities that keep a monster above 0 HP too.
- `killall <player> [force]`: Kill through abilities that keep a monster above 0 HP too.

Aliases: `kill_all_monster`.

Targets an online player.

Permissions: `command.killall`, `command.killall.others`.

## leveltag

Change to a level tag in a player's own world.

- `leveltag <player> <level_tag>`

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

- `randtask <player> <rand_task>`

Targets an online player.

Permissions: `command.randtask`, `command.randtask.others`.

## rankedmatch

Win the ranked match level of a gallery for a player, with a score.

- `rankedmatch finish <player> <gallery> <score>`: Win the level with a score.

Targets an online player.

Permissions: `command.rankedmatch`, `command.rankedmatch.finish`, `command.rankedmatch.others`.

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

Win the Imaginarium Theater act a player stands in, or clear their run.

- `rolecombat win <player>`: Settle the act as won, as its pass would.
- `rolecombat reset <player>`: Clear the player's Theater run.

Targets an online player.

Permissions: `command.rolecombat`, `command.rolecombat.win`, `command.rolecombat.reset`, `command.rolecombat.others`.

## sceneplay

Open or close one of a player's scene plays, or drive its battle.

- `sceneplay open <player> <play>`: Create, activate and open a scene play in one go.
- `sceneplay close <player> <play>`: Close a scene play, interrupting its battle.
- `sceneplay battle <player> <play> <step>`: Start a battle (1), lose (2) or win (3) it, or add progress (4).
- `sceneplay battle <player> <play> <step> <progress>`: Start a battle (1), lose (2) or win (3) it, or add progress (4).

Targets an online player.

Permissions: `command.sceneplay`, `command.sceneplay.open`, `command.sceneplay.close`, `command.sceneplay.battle`, `command.sceneplay.others`.

## serverbuff

Add a server buff to a player's current avatar, or remove one.

- `serverbuff add <player> <buff>`: Add a server buff for the buff's own time.
- `serverbuff del <player> <buff>`: Remove a server buff.

Targets an online player.

Permissions: `command.serverbuff`, `command.serverbuff.add`, `command.serverbuff.del`, `command.serverbuff.others`.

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

Add a suite to a group loaded in a player's scene.

- `suite <player> <group> <suite>`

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

- `vintage booth <player> <entity> [nodes...]`: Decorate a booth with a tree of parts.
- `vintage hunt <player> <stage>`: Start a hunting stage.

Targets an online player.

Permissions: `command.vintage`, `command.vintage.booth`, `command.vintage.hunt`, `command.vintage.others`.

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

- `wintercamp snowman <player> <entity> [nodes...]`: Edit a snowman with a tree of parts.

Targets an online player.

Permissions: `command.wintercamp`, `command.wintercamp.snowman`, `command.wintercamp.others`.

## worktop

Select a worktop option as the player's client would, triggers included.

- `worktop <player> <worktop> <option>`

Targets an online player.

Permissions: `command.worktop`, `command.worktop.others`.
