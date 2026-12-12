command-gacha-summary = Read the pack's gacha tables again and swap them into every world on this game.
command-gacha-reloaded = Reloaded { $rows ->
        [one] { $rows } gacha banner row
       *[other] { $rows } gacha banner rows
    } into { $worlds ->
        [one] { $worlds } world
       *[other] { $worlds } worlds
    }.
command-gacha-reload-failed = The gacha tables stay as they were, since the pack's gacha tables did not load. The server log has the details.
