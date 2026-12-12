## Built-in commands

commands-help-summary = List the commands you may run, or describe one.
commands-target-summary = Remember a target for the commands that follow, or forget it.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } or { $last }
commands-list-and = { $rest } and { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Did you mean { $names }?
commands-type-help = Type help to list the commands.
commands-usage = Usage:
commands-expected-parameter = a named parameter
commands-and-more = { $shown }, and { $more } more
commands-none = none
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = The rest of this reply was cut at { $messages } messages.

## Parse errors

commands-error-unclosed-quote = The quote that starts here is never closed.
commands-error-unknown-command = There is no command called "{ $name }".
commands-error-expected = Expected { $expected }, but got "{ $got }".
commands-error-expected-at-end = Expected { $expected } at the end of the line.
commands-error-missing-target = This command needs a target. Type @s, a uid or a nickname, or remember one with target.
commands-error-not-a-number = Expected a whole number for { $name }, but got "{ $got }".
commands-error-not-a-float = Expected a number for { $name }, but got "{ $got }".
commands-error-not-a-duration = Expected a duration for { $name }, such as { $examples }, but got "{ $got }".
commands-error-duration-too-long = "{ $got }" is longer than the allowed { $max } seconds.
commands-error-out-of-range = The { $name } must be from { $min } to { $max }, but got { $got }.
commands-error-unknown-choice = "{ $got }" is not a valid { $name }.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }" is not a valid { $noun } id.
commands-error-no-such-id = No { $noun } has the id { $id }.
commands-error-no-such-name = No { $noun } is called "{ $name }".
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }" names { $count } { $things }: { $candidates }. Type the id.
commands-error-bad-selector = "{ $got }" is not a target. Type @s, @a, @w, @<uid>, a uid or a nickname.
commands-error-self-needs-player = Only a player can target @s. Type a uid or a nickname instead.
commands-error-unknown-uid = No known player has the uid { $uid }. Write @{ $uid } to target it anyway.
commands-error-ambiguous-target = "{ $word }" reads both as the target and as <{ $argument }> for the remembered target. Write the target as @<uid> or @s.
commands-error-target-past-unknown = This server cannot read <{ $name }>, so it cannot find the target in this line. Name the target with target, or the request's target, and leave it out of the line.
commands-error-player-past-unknown = "{ $word }" comes after <{ $name }>, which this server cannot read, so it cannot be the target. Quote it if it is not a player, or leave it out and name the target with target or the request's target.
commands-error-bad-uid = "{ $got }" is not a valid uid.
commands-error-no-such-player = No online player is called "{ $name }".
commands-error-ambiguous-player = "{ $name }" names { $count } online players: { $uids }. Type the uid instead.
commands-error-not-a-coordinate = Expected a coordinate for { $axis }, such as 120, ~ or ~-5, but got "{ $got }".
commands-error-short-position = A position is one player or three coordinates, x y z, but got { $got ->
        [one] { $got } coordinate
       *[other] { $got } coordinates
    }.
commands-error-many-as-position = "{ $got }" names more than one player, and a position names one. Type @<uid> or a nickname.
commands-error-scene-after-player = A scene may only follow three coordinates, x y z, so "{ $got }" cannot follow a player.
commands-error-too-long = The { $name } is { $chars } characters long, over the limit of { $max }.
commands-error-too-few = The { $name } needs at least { $min } values, but got { $got }.
commands-error-incomplete = The command is incomplete.
commands-error-unexpected = The command ends before "{ $got }".
commands-error-unknown-parameter = There is no parameter called "{ $got }". This command takes { $params }.
commands-error-parameter-shaped = "{ $got }" reads as a named parameter. To use it as <{ $name }>, quote it.
commands-error-not-one-word = The { $name } cannot be read from a single word.
commands-error-repeated-parameter = The parameter { $name } is given twice, as "{ $first }" and "{ $second }".
commands-error-no-such-page = There is no page { $page }. Type help { $pages } for the last page.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = A position with ~ starts from your own, and the console, the CLI and the admin API have none. Type the position as X Y Z.
commands-unresolved-unread = Your position could not be read for ~. Type the position as X Y Z.
commands-unresolved-other-scene = A position with ~ is read in your scene { $current }, so it cannot name scene { $scene }. Leave the scene out, or type the position as X Y Z.
commands-unresolved-too-far = A coordinate with ~ goes past the largest value a coordinate can hold.
commands-unresolved-other-world = Player { $uid } is not in your world, so ~ cannot place them. Use tp @{ $uid } @s to bring them to you.
commands-unresolved-offline = Player { $uid } is offline. This command needs an online player.

## A command reading an argument its own tree never gave it

commands-argument-missing = The command read the argument { $name }, which it never got.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = The command read the argument { $name } as { $wanted }, which it is not.
commands-argument-as-int = a whole number
commands-argument-as-u32 = a whole number from 0
commands-argument-as-float = a number
commands-argument-as-id = an id
commands-argument-as-ids = a list of ids
commands-argument-as-text = text
commands-argument-as-words = a list of words
commands-argument-as-position = a position
commands-argument-as-list = a list

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } to { $max }
commands-hint-float = a number
commands-hint-duration-open = { $min ->
        [one] { $min } second
       *[other] { $min } seconds
    } or more, for example 90 or 2h
commands-hint-duration = { $min } to { $max } seconds, for example 90 or 1m30s
commands-hint-lookup = { $noun } name or id
commands-hint-player = @s, @a, @w, a uid or a nickname

## Help

commands-help-commands-page = Commands (page { $page } of { $pages })
commands-help-permissions-page = Permissions (page { $page } of { $pages })
commands-help-next-page = Type help { $next } for the next page, or help <command> for details.
commands-help-details = Type help <command> for details.
commands-help-aliases = Aliases: { $aliases }.
commands-help-showing = Showing { $shown } of { $paths } paths.
commands-help-narrow = Type { $help } <subcommand> to narrow them down.
commands-help-permission = Permission: { $node }
commands-help-parameter = Parameter:
commands-help-targets-player = Targets a player, online or offline.
commands-help-targets-online = Targets an online player.

## Running a line

commands-denied = You do not have the permission { $node }, which this command needs.
commands-no-command = No command is called { $name }.
commands-target-set = Commands now aim at { $player }.
commands-target-cleared = Commands no longer aim at a remembered player.
commands-no-memory = Nothing here remembers a target. Add @<uid> to each line instead.
commands-no-world = An operator has no world for @w. Remember a player with target, then @w means theirs.
commands-no-world-typed = An operator has no world for @w. Add @<uid> to the line instead.
commands-self-needs-player = Only a player can target @s. Add @<uid> to the line instead.
commands-needs-target = This command needs a target. Add @<uid> to the line.
commands-needs-target-remember = This command needs a target. Add @<uid> to the line, or remember one with target.
commands-nobody-online = No player is online.
commands-ran = The command ran.
commands-failed = The command failed.

## A line run for several players

commands-fan-ran-all = The command ran for { $total } players.
commands-fan-ran-some = The command ran for { $ran } of { $total } players.
commands-fan-failed-all = The command failed for all { $total } players.
commands-fan-none-in-time = No player confirmed the command in time.
commands-fan-late = Player { $uid } did not answer in time. The command may still finish there; check before running it again.
commands-fan-unsent = The command ran out of time before it reached player { $uid }. Run it again for that player.
commands-fan-player = Player { $uid }:
commands-fan-more = ...and { $more } more.

## Permission changes

commands-account-set = Account { $id } now holds { $set }.
commands-account-gap = The node { $node } grants none of its subcommands. Add { $grant } to grant them and nothing more.
commands-account-replaced = Replaced the permission set on { $count ->
        [one] { $count } account
       *[other] { $count } accounts
    }.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
    [one] abyss war level
   *[other] abyss war levels
}
commands-noun-activity = { $count ->
    [one] activity
   *[other] activities
}
commands-noun-amusement-stage = { $count ->
    [one] amusement stage
   *[other] amusement stages
}
commands-noun-avatar = { $count ->
    [one] avatar
   *[other] avatars
}
commands-noun-catchable-monster = { $count ->
    [one] monster
   *[other] monsters
}
commands-noun-chess-map = { $count ->
    [one] chess map
   *[other] chess maps
}
commands-noun-daily-task = { $count ->
    [one] daily task
   *[other] daily tasks
}
commands-noun-drop-tag = { $count ->
    [one] drop tag
   *[other] drop tags
}
commands-noun-dungeon = { $count ->
    [one] dungeon
   *[other] dungeons
}
commands-noun-effigy2-level = { $count ->
    [one] effigy level
   *[other] effigy levels
}
commands-noun-effigy-challenge = { $count ->
    [one] effigy challenge
   *[other] effigy challenges
}
commands-noun-expedition-path = { $count ->
    [one] expedition path
   *[other] expedition paths
}
commands-noun-explore-area = { $count ->
    [one] exploration area
   *[other] exploration areas
}
commands-noun-fish-bait = { $count ->
    [one] fish bait
   *[other] fish baits
}
commands-noun-fungus = { $count ->
    [one] fungus
   *[other] fungi
}
commands-noun-fungus-cultivate = { $count ->
    [one] fungus cultivation
   *[other] fungus cultivations
}
commands-noun-fungus-plot-dungeon = { $count ->
    [one] fungus plot dungeon
   *[other] fungus plot dungeons
}
commands-noun-fungus-training-dungeon = { $count ->
    [one] fungus training dungeon
   *[other] fungus training dungeons
}
commands-noun-gadget = { $count ->
    [one] gadget
   *[other] gadgets
}
commands-noun-gallery = { $count ->
    [one] gallery
   *[other] galleries
}
commands-noun-gcg-card = { $count ->
    [one] card
   *[other] cards
}
commands-noun-gcg-char = { $count ->
    [one] character card
   *[other] character cards
}
commands-noun-gcg-guest = { $count ->
    [one] card game guest
   *[other] card game guests
}
commands-noun-gcg-level = { $count ->
    [one] card game level
   *[other] card game levels
}
commands-noun-group = { $count ->
    [one] group
   *[other] groups
}
commands-noun-group-config = { $count ->
    [one] group config
   *[other] group configs
}
commands-noun-group-link = { $count ->
    [one] group link
   *[other] group links
}
commands-noun-group-var = { $count ->
    [one] group variable
   *[other] group variables
}
commands-noun-hide-and-seek-map = { $count ->
    [one] hide and seek map
   *[other] hide and seek maps
}
commands-noun-home-module = { $count ->
    [one] home module
   *[other] home modules
}
commands-noun-irodori-level = { $count ->
    [one] Irodori level
   *[other] Irodori levels
}
commands-noun-irodori-theme = { $count ->
    [one] Irodori theme
   *[other] Irodori themes
}
commands-noun-item = { $count ->
    [one] item
   *[other] items
}
commands-noun-level-tag = { $count ->
    [one] level tag
   *[other] level tags
}
commands-noun-main-quest = { $count ->
    [one] main quest
   *[other] main quests
}
commands-noun-monster = { $count ->
    [one] monster
   *[other] monsters
}
commands-noun-monster-affix = { $count ->
    [one] monster affix
   *[other] monster affixes
}
commands-noun-mp-play = { $count ->
    [one] multiplayer play
   *[other] multiplayer plays
}
commands-noun-open-state = { $count ->
    [one] open state
   *[other] open states
}
commands-noun-point = { $count ->
    [one] point
   *[other] points
}
commands-noun-product-card = { $count ->
    [one] card product
   *[other] card products
}
commands-noun-product-mcoin = { $count ->
    [one] Genesis Crystal product
   *[other] Genesis Crystal products
}
commands-noun-quest = { $count ->
    [one] quest
   *[other] quests
}
commands-noun-rand-task = { $count ->
    [one] random task
   *[other] random tasks
}
commands-noun-ranked-gallery = { $count ->
    [one] ranked match gallery
   *[other] ranked match galleries
}
commands-noun-running-quest = { $count ->
    [one] quest
   *[other] quests
}
commands-noun-scene = { $count ->
    [one] scene
   *[other] scenes
}
commands-noun-server-buff = { $count ->
    [one] server buff
   *[other] server buffs
}
commands-noun-slab-dungeon = { $count ->
    [one] slab dungeon
   *[other] slab dungeons
}
commands-noun-spawnable-gadget = { $count ->
    [one] gadget
   *[other] gadgets
}
commands-noun-suite = { $count ->
    [one] suite
   *[other] suites
}
commands-noun-talk = { $count ->
    [one] talk
   *[other] talks
}
commands-noun-vintage-hunt = { $count ->
    [one] vintage hunt
   *[other] vintage hunts
}
commands-noun-unknown = { $count ->
    [one] value
   *[other] values
}
