command-gacha-summary = Read the pack's gacha tables again on every game server of the region.
command-gacha-reloaded = Reloaded { $rows ->
        [one] { $rows } gacha banner row
       *[other] { $rows } gacha banner rows
    } on { $games ->
        [one] { $games } game server
       *[other] { $games } game servers
    }.
command-gacha-reload-failed = { $reloaded } of { $games } game servers confirmed the gacha reload. The server log names the others and the reason.
