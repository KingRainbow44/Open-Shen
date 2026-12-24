command-artifact-summary = Give a player an artifact with chosen stats.
command-artifact-give-summary = Give one artifact with a main stat id and one sub stat id for each roll, upgrades included.
command-artifact-param-level = The level shown in the bag. Defaults to 0.
command-artifact-gave = Gave artifact { $item } at +{ $level } to player { $uid }.
command-artifact-not-artifact = Item { $item } is not an artifact.
command-artifact-bad-level = Artifact { $item } takes a level from 0 to { $top }.
command-artifact-bad-main-stat = Artifact { $item } cannot roll main stat { $main }.
command-artifact-roll-count = Artifact { $item } has { $wanted ->
        [one] { $wanted } sub stat roll
       *[other] { $wanted } sub stat rolls
    } at +{ $level }, but the line gives { $got }.
command-artifact-bad-sub-stat = Sub stat { $sub } cannot come up as roll { $roll } of artifact { $item }.
