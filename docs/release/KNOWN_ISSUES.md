# Known issues

What does not work yet in this playtest, and how to get past it. Written for players: say what you
will see and what to do, not why. The part below the line is the auditors' working seed; it goes
before the list is handed out.

## For playtesters

Each issue is one entry under its area: what goes wrong, then the workaround, or "none yet".

```md
- **<What goes wrong, as the player sees it.>** <What to do instead, or "None yet.">
```

Areas not part of this playtest may not work at all: limited-time events, the Serenitea Pot,
minigames, fishing, gadgets, expeditions, top-up, user-generated content, Imaginarium Theater,
Stygian Onslaught and Stellar Reunion.

### Account and login

- **After a server restart, an old "Server restarting" or "-1-4302" message can pop up again
  minutes after you are back in the world, and confirming it returns you to the login screen.**
  After a server restart, close the game and start it again rather than logging back in from the
  message; if one shows anyway, confirm it and log in again.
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

### Characters, combat and upgrades

- **The new character pop-up shows no level or ascension.** The character itself joins at the
  level the card grants; check it on the character screen.
- **The Traveler's Pyro and Hydro elements may lack some of their abilities.** Use another element.
- **The Training Guide and the recommended artifacts are empty for characters released after
  version 3.4.** None yet.
- **A team-wide buff shows no icon on the party list.** The buff still applies.
- **On a new account, the Statues of The Seven show as locked waypoints with no statue.** Play the
  Prologue: its statue step still works.
- **A Statue of The Seven's healing pool refills, and its manual heal restores, by placeholder
  amounts.** None yet.
- **Snezhnaya's cold and the Snezhnaya train calls may not behave as on the live game.** None yet.
- **The Artifact Strongbox refuses to turn artifacts into some sets; no artifact is taken.** None
  yet.
- **Artifact main and sub stats roll with close to, not exactly, the live game's odds.** None
  needed.

### Quests and commissions

- **About one main quest in five is never offered on its own**, mostly world quests, Hangout
  Events and story quests added after version 3.4. None yet.
- **A quest added after version 3.4 may stop at a step and not move on.** Note the quest and its
  step and report them.
- **A character's Story Quest added after version 3.4 takes the Story Key but does not start.** Do
  not unlock those.
- **A Hangout Event added after version 3.4 may not record the ending you reach.** None yet.
- **Every anecdote is open at once, and they do not rotate.** None yet.
- **Two quests that need the same NPC or place can run at the same time.** Finish one before
  taking the other.
- **A locked story chapter shows no level or date requirement, and Tribal Chronicles show no
  locked chapters.** None yet.
- **Commissions tied to events or achievements are never drawn.** None yet.
- **After you finish a commission and log in again at once, its objects can show up again at its
  marker.** None needed: the commission stays finished and its reward is kept.

### Domains, bosses and the Spiral Abyss

- **An arena challenge event's selector opens no page when you press F, so its levels cannot be
  started.** None yet.
- **Weekly bosses added after version 3.4, such as The Knave, give no reward: their chest won't
  open.** None yet. Dvalin, Childe, Azhdaha, La Signora, the Raiden Shogun and the Balladeer work.
- **Some world boss and ley line reward chests won't open, mostly in regions added after version
  3.4.** None yet.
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
- **Mavuika can't act when she is the character you open a duel with: every action shows
  "Character has insufficient Fighting Spirit".** Open with another character and switch to her
  once one of your characters has used a normal attack.
- **The weekly guest page's Lucky Coin progress bar stays empty.** None yet.
- **Heated Battle Mode can't be played alone: when the match against the AI is found, Accept on
  the prompt does nothing and the match is dismissed.** Queue at the same time as another player.
- **After Reptilian Rage raises a character's Max HP, its card can show 1 HP less than it has.**
  None needed: the duel uses the right HP.
- **Your Invokation level can stay at 2 with a full experience bar until the card game quest that
  raises it (quest 70666) ends, so the deck slots and rewards of later levels stay locked.** Ask
  the server operator to run `quest finish-parent 70666`.

### Wishes, shop, battle pass and mail

- **Only the standard wish and Beginners' Wish show unless the server operator has opened an
  event wish.** Ask the server operator. The Chronicled Wish, Mitya's wish and a few five-star
  weapon wishes can't be opened at all yet.
- **The two character event wishes and the weapon event wish of banners 316 to 318 never show,
  even when the server operator opens them: the game lacks their banner art.** None yet.
- **The Battle Pass stays closed unless the server operator has started a season.** Ask the server
  operator.
- **Pick-one shop goods that need the treasure hunt regions finished can't be bought.** None yet.
- **A mail the server operator withdraws while you are entering or leaving someone's world in
  co-op can stay in your mailbox.** Log in again and it is gone.
- **A Music Game book theme, profile frame or ice creature you buy or receive still shows as
  locked.** None needed: the server keeps it, and it will show once supported.

### Exploration, achievements and the Archive

- **After an offering at the Fountain of Lucine, the open panel keeps the old level and sigil
  count.** Close the panel and open it again; the new level shows and its reward can be claimed.
- **The Adventurer's Handbook shows no claims-left line for a world boss's reward.** None yet.
- **An achievement added after version 3.4, or one tied to an event, may not count your
  progress.** None yet.
- **The achievement for defeating four enemies with Superconduct within two seconds never
  completes.** None yet.
- **The seat in the hands of Mondstadt's Statue of the Anemo Archon offers no Sit prompt, so its
  hidden achievement can't be earned.** None yet.
- **Riding a wind current doesn't add its tip to the tips list.** None needed.
- **The Miliastra Wonderland pages hold nothing, so no level can be subscribed or edited.** None
  yet.

### Events

- **In a Theater Mechanicus domain no enemy waves come, and the build countdown shows a huge
  number such as 71582788:01.** None yet.

### Co-op, friends and chat

- **Request to Join does nothing after the host accepts while you are in the middle of some story
  quest steps**, parts of the Prologue among them. The game keeps you in your own world during
  those steps. Finish the step, then join; others can still join you.
- **After a co-op domain, leaving the host's world can put you in your own world where the host's
  domain entrance stands, not where you were before joining.** A fix is merged; its in-game check
  is pending. Teleport to a waypoint.
- **On the all-in-one server, a busy machine can disconnect every player at once, most often
  during co-op.** Return to the title screen and log in again; if that fails, the server operator
  restarts the server. Run the all-in-one server on a machine with CPU and memory to spare.

### Resin and crafting

- **Escoffier's elemental skill never cooks a dish.** Cook at a cooking pot instead.

### Server operators

- **The game server logs one `ERROR` line, `Gadget/TestGravity.lua: script not found`, at a
  login.** Ignore it: no effect on play has been seen.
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

---

## Seed: open lines on MAJOR features

Every `FAIL` and `blocked:` line on a MAJOR feature of `docs/CATALOGUE.md` at
`dfaf41239`, by release component. An auditor confirms each against the release candidate, writes
the player-facing entry above for the ones players will meet, and deletes the seed line. A
`blocked:` line under a check usually blocks only that check's setup, not the feature. A MAJOR
feature not built, or failing its smoke step, gets an entry too.

### World: groups and scripts

- WLD-160, blocked: human decision (053 open question: bind with nothing sent;
  `StopReminderNotify` maps to 4838, unconfirmed as the 7.2 client's 4838 handler shows a reminder
  rather than stopping one, PRO-45, 009 11-29) Check: in scene 9, interact with conch gadget 81001
  of group 199001081 (`EchoConch.lua`) so its reminder plays, then walk out of region 81003; the ...
- WLD-365, blocked: human decision (053 open question: bind with nothing sent; the 7.2 protocol has
  no `SetLimitOptimizationNotify`, and `StopReminderNotify`'s 4838 is unconfirmed, PRO-45, 009
  11-29) Check: `tp 1882 196 -1551 3` and start arena level 1, difficulty 2 at the selector of
  control group 133001101, which loads group 133001111 ...

### World: gadgets, monsters and NPCs

- WLD-422, waiting: server data (079 "Kill-self creature flag": whether a creature that ends itself
  drops; the client never reads the flag, 12-04) Check: with `open_shen_world_gadget=debug`, make a
  Magbeast gecko (ability `ConfigAbility_Monster_Magbeast_Gecko`) end itself, as when it flees ...

### Co-op

- MP-7, blocked: prerequisite (no 7.2 client starts a coin collect play, the guard's only starter:
  its requests have no command id, 009 12-03; the guard itself is built, WLD-426, 12-04) Check: B
  and a guest start a coin collect draft and agree; while the transfer guard runs, A refreshes the
  co-op list and B is not listed; once the ...
