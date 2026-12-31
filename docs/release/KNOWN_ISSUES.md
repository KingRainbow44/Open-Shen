# Known issues

What does not work yet in this playtest, and how to get past it. Written for players: say what you
will see and what to do, not why.

## For playtesters

Each issue is one entry under its area: what goes wrong, then the workaround, or "none yet".

```md
- **<What goes wrong, as the player sees it.>** <What to do instead, or "None yet.">
```

Some areas are mostly untested and may not work: limited-time events, the Imaginarium Theater,
Stygian Onslaught, minigames (those of the Serenitea Pot too), Stellar Reunion and user-generated
content.

### Account and login

- **On a new account, the Paimon menu shows no Shop and no Party Setup until the story opens
  them**, as on the live game. Play on through the story. A server operator can open them at once
  with `openstate` (open states 1 and 900).
- **The client patch has only been run under Wine on Linux, not on Windows itself.** If the game
  does not reach its login screen on Windows, report it.

### The world

- **Some objects a world puzzle clears as you walk into its area come back once you leave the area
  and return.** None yet.
- **Some elite enemies a world puzzle raises, such as the Eye of the Storm by the Windwail Highland
  ruins, show a plain red HP bar instead of their named bar.** None needed: the fight is the same.
- **A few open-world monsters in areas the game loads only on demand never appear.** None yet.
- **Some chests in regions added after version 3.4 give Sumeru chest rewards instead of their
  own.** None needed: each chest still gives the right Primogems for its rarity, and crude chests
  give Mora.

### Characters, combat and upgrades

- **The new character pop-up shows no level or ascension.** The character itself joins at the
  level the card grants; check it on the character screen.
- **The Training Guide and the recommended artifacts show no usage figures, and some characters
  have no recommended weapons.** None yet.
- **A team-wide buff shows no icon on the party list.** The buff still applies.
- **On a new account, the Statues of The Seven show as locked waypoints with no statue.** Play the
  Prologue: its statue step still works.
- **A Statue of The Seven's healing pool refills, and its manual heal restores, by placeholder
  amounts.** None yet.
- **Snezhnaya's cold may not behave as on the live game.** None yet.
- **The Artifact Strongbox refuses to turn artifacts into some sets; no artifact is taken.** None
  yet.
- **Artifact main and sub stats roll with close to, not exactly, the live game's odds.** None
  needed.

### Quests and commissions

- **About one world quest in twenty is never offered on its own**, mostly ones added after version
  3.4. None yet.
- **A quest added after version 3.4 may stop at a step and not move on.** Note the quest and its
  step and report them.
- **Some Hangout Events added after version 3.4 do not record the ending you reach.** None yet.
- **The anecdotes of a day are drawn from every region**, also one you have not reached, and the
  odds are not the live game's. A wish on a companion opens one of theirs at once.
- **Two random quests that need the same NPC can run at the same time.** Finish one before taking
  the other.
- **A locked story chapter shows no level or date requirement, and Tribal Chronicles show no
  locked chapters.** None yet.

### Domains, bosses and the Spiral Abyss

- **An arena challenge event's selector opens no page when you press F, so its levels cannot be
  started.** None yet.
- **The sandworm dodging challenges in Sumeru show no prompt, so they can't be started.** A
  server operator can start one for you with `worktop <config_id> <option> @<uid>` while you
  stand beside its starter. Once started, it shows only its countdown, not its challenge panel.
- **In a character challenge domain, such as Jean's, Leave Domain on the pause menu only closes
  the menu.** Relog to leave the domain.
- **A world challenge in an area that the game never loads on its own shows no challenge banner
  when a server operator loads the area by command.** None needed: normal play never reaches
  these areas.

### Card game

- **Card game event stages (Endless Swarm and the puzzle stages) may not start, and their special
  stage rules are not in play.** None yet.
- **Automatic Artistry can't be played.** None yet.
- **Card game journey stages that draft a deck can't be opened.** None yet.
- **The weekly guest page's Lucky Coin progress bar stays empty.** None yet.
- **Heated Battle Mode can't be played alone: when the match against the AI is found, Accept on
  the prompt does nothing and the match is dismissed.** Queue at the same time as another player.

### Wishes, shop, battle pass and mail

- **Only the standard wish and Beginners' Wish show unless the server operator has opened an
  event wish.** Ask the server operator. The Chronicled Wish, Mitya's wish and a few five-star
  weapon wishes can't be opened at all yet.
- **On a 7.2 client, the two character event wishes and the weapon event wish of banners 316 to
  318 never show, even when the server operator opens them: that client lacks their banner art.**
  Use a 7.3 client.
- **Pick-one shop goods that need the treasure hunt regions finished can't be bought.** None yet.
- **A mail the server operator withdraws while you are entering or leaving someone's world in
  co-op can stay in your mailbox.** Log in again and it is gone.
- **A Music Game book theme you buy or receive still shows as locked.** None needed: the server
  keeps it, and it will show once supported.

### Exploration, achievements and the Archive

- **After an offering at the Fountain of Lucine, the open panel keeps the old level and sigil
  count.** Close the panel and open it again; the new level shows and its reward can be claimed.
- **The Adventurer's Handbook shows no claims-left line for a world boss's reward.** None needed:
  only Andrius's reward has a weekly limit.
- **An achievement added after version 3.4, or one tied to an event, may not count your
  progress.** None yet.
- **Riding a wind current doesn't add its tip to the tips list.** None needed.
- **The Miliastra Wonderland pages hold nothing, so no level can be subscribed or edited.** None
  yet.

### Events

- **In a Theater Mechanicus domain no enemy waves come, and the build countdown shows a huge
  number such as 71582788:01.** None yet.
- **In the Vintage hunting event, defeated boars add nothing to your hunt score.** None yet.
- **The Party Setup of a character trial event, such as the Misty Dungeon, lists no characters,
  so its levels can't be started.** None yet.

### Co-op, friends and chat

- **Request to Join does nothing after the host accepts while you are in the middle of some story
  quest steps**, parts of the Prologue among them. The game keeps you in your own world during
  those steps. Finish the step, then join; others can still join you.

### Server operators

- **The security channel report the client sends with each ping is not checked.** None yet.
- **A co-op join or leave can hold the host's world for a tenth of a second or more when the
  server has swapped its memory out.** Give the game server enough memory that it does not swap.
- **Setting `[game.segment_crc] dir` makes every 7.2 client crash a few seconds after login.**
  Leave it unset, the default.
- **Private chat between friends on different game servers, and social records split across
  several multi partitions, need the multi-server deployment.** The all-in-one server runs one
  game server and one multi, so it never meets either case.
- **Two `player import` runs for the same player at the same time can leave that player with a mix
  of both saves.** Run one import per player at a time.
- **A banner's `titleTextmap` changed by `gacha reload` never shows as its wish panel's title, not
  even after a relog: the game picks that title by wish type.** Change the banner's art
  (`gachaPrefabPath`, `gachaPreviewPrefabPath`) instead; that shows the next time the wish menu
  opens.
