# Release smoke paths

One smoke path per MAJOR component of `COMPONENTS.md`, each 10 to 20 minutes on a release
candidate. A path passes when every step shows what it says. Record the result in the Smoke column
of `READINESS.md`. A step that fails gets a `FAIL <date> <id>` line under the catalogue check it
cites, as `.claude/rules/testing.md` says; a step that cites no check names its component's
feature instead.

The ID after a step is the catalogue check whose wording the step reuses. The catalogue holds the
full check and its tags.

## Before you start

- **Server.** The release candidate's binaries on the live pack `7.2.0-gacha-next`, every server
  up, the 7.2 client patched as `docs/wiki/USER_RUNNING.md` says. Nothing in `[game.debug]` set:
  `auto_born` must stay off so the born screen shows.
- **Accounts.** Two fresh accounts, A and B, each made through the region's admin CLI with
  command permissions (`docs/wiki/USER_RUNNING.md`, "Accounts"); the password goes on stdin:

  ```sh
  printf '%s\n' '<password>' | open-shen-cli account create <name> --permissions 'command.*'
  ```

  A fresh account has a new uid, no save and the prologue ahead of it. Never reuse one from an
  earlier run.
- **Commands.** Send each command to the Server contact in the friend list's chat; it runs on the
  sender. The same line typed on a game server's stdin needs `@<uid>` at its end. Item ids are the
  pack's; `help` lists the commands (`docs/agents/034_GAME_COMMANDS.md`).
- **Clock.** No path moves the region clock. If you run `time shift` for anything, run
  `time reset` before the next path.
- **Order.** Run path 1 on account A, then path 10, which carries on the prologue. The others run
  on A in any order after that. B runs path 18's first step right after its born screen, then
  joins paths 19 and 20. Do not run `unlockmap` before path 10 is done: it hides quest doors from
  an account before Prologue Act II (ACC-195).

## 1. Account, login and onboarding

1. Start the client fresh; the region list loads and the login screen offers the region (PLT-13).
   Log in as A with its name and password; the client passes the account screen and reaches the
   door screen without an error dialog (PLT-20).
2. Enter; the character choice screen appears. Pick a traveler and a name; the intro plays to its
   end and the avatar spawns in the world with that name, without a reconnect (ACC-22).
3. Open the Paimon menu; it shows that nickname, adventure rank 1 and world level 0 (ACC-22), and
   the chosen traveler as the head image (ACC-57).
4. Open the resin menu; it shows 200 Original Resin and no regen timer (ACC-80). Open the weapon
   tab of the bag; the Dull Blade is listed at level 1 and equipped by the traveler (ACC-89).
5. Open the co-op screen; the world permission reads "Join after approval" (ACC-69).
6. `give 102 2000`; the rank-up banner shows and the Paimon menu shows the new rank without a
   relog (ACC-73). Claim the rank 2 reward from the adventure rank page; 10000 Mora, 3 Fine
   Enhancement Ore and 5 Wanderer's Advice arrive (ACC-77).
7. Walk some distance, log out, wait for the save, log in again; the avatar stands where it
   logged out, and after another relog the rank 2 reward still shows as claimed (ACC-1, ACC-77).

## 2. Server platform

1. On A, open a chest, note the Mora, log out. Have the operator restart every server of the
   region. Log in; the chest is still opened and the Mora from it is still in the bag (ACC-33).
2. Log out from the menu and log back in within ten seconds; the avatar appears where it stood,
   with the same team and HP (ACC-13).
3. Log in on A from a second client; the first client shows the relogin prompt and the second
   spawns where the first stood (ACC-11).
4. Stay logged in and idle for five minutes; the session stays open and the ping display keeps
   updating (ACC-14).
5. Throughout every other path: no client error dialog, no disconnect, and no `ERROR` line in the
   game, gate or dbgate log that the path did not ask for.

## 3. World: scenes, movement, teleports and map

1. Open the map; it opens without hanging and only the `MistOpen` map areas are uncovered
   (WLD-22, ACC-198).
2. Walk, sprint, climb, swim and glide around Starfell Valley for two minutes; the session stays
   open (WLD-52). Glide off a high cliff; entities ahead load before landing (WLD-55).
3. Walk to a locked waypoint near Mondstadt and activate it; it unlocks, then teleport to it from
   the map; the loading screen clears on the waypoint (WLD-13).
4. Teleport to another waypoint in the same scene, then use each field avatar's skill; every skill
   plays (WLD-5).
5. Add a custom map pin, relog, then open the map; the pin is still there (ACC-197).
6. `tp 2260 222 -900 3` (Mondstadt city); the city loads with its NPCs and the client does not
   stall on the loading screen (WLD-58's check, in Mondstadt).
7. Let the whole team die near the unlocked waypoint and press revive; the team revives on that
   waypoint (WLD-20).

## 4. World: groups and scripts

1. On A in the prologue, walk up to Paimon after the opening rescue cutscene; quest 35100
   finishes, 35101 starts and Paimon flies ahead with a quest marker (WLD-123). Path 10 covers
   this; record it there if it ran.
2. Teleport to a waypoint next to a hilichurl camp; the camp's monsters are there when the loading
   screen clears (WLD-106).
3. Walk into region 350004 of group 133002350 (scene 3, near x 1900, z -316); the four suite 2
   hilichurls appear (WLD-166).
4. Walk into region 526002 of group 133008526 (scene 3, near x 972, y 297, z -948); the reminder
   text shows on screen (WLD-170).
5. Open a common chest, walk out of range until its group unloads, return; the chest stays
   opened. Log out and in; it is still opened (WLD-146).

## 5. World: gadgets, monsters and NPCs

1. Stand by a berry bush or sweet flower patch in Starfell Valley; the plants show and one can be
   picked. Pick a Windwheel Aster; one is in the bag (WLD-244).
2. Pick an Anemoculus, then log out and back in; it stays gone (WLD-248).
3. Attack a birch or pine tree near Mondstadt; one wood log drops and goes to the bag, and a second
   hit within half a second drops nothing (WLD-251).
4. Fight a hilichurl camp; the monsters notice the avatar and attack (WLD-372), a hilichurl archer's
   arrows take HP off the avatar (WLD-260), and each defeated monster drops its loot.
5. Use an elemental skill that makes particles on a hilichurl; the particles fly to the avatar and
   fill the burst bar (WLD-255).
6. `tp 1854 258 -578 3` and look at the Eye of the Storm guarding the Windwail Highland ruins; it
   shows its name (WLD-299).

## 6. World play: galleries and seal battles

1. `tp 1564 254 -1641 3` and pick "Into the Fray" on worktop 1817 of group 133001106; the progress
   ring appears around the seal (WLD-350). Walk out of the 18 m ring; the battle is lost within a
   second, the ring and timer go and the seal stays closed (WLD-391).
2. Start it again and clear the wave inside the ring; the ring fills and the seal opens
   (WLD-350).
3. `tp -4739 240 -3708 3`, `quest accept 7221001 --force`, then `quest accept 7221003 --force`;
   the gallery 9001 target marker appears and its distance counts down (WLD-334). Finish or fail
   the challenge; the gallery stops (WLD-325).

## 7. Avatars and team

1. Open the party setup screen; four teams show with the traveler in team one (ACC-178).
2. `avatar add 10000021` (Amber) and `avatar add 10000015` (Kaeya); each arrives with its weapon
   and joins the current team.
3. Switch a party member with the number keys; the avatar on the field changes (ACC-181).
4. Set up team two, then pick it on the party setup screen; its first avatar takes the field, and
   the choice survives a relog (ACC-180).
5. Open the character screen of each avatar; levels, weapons and the attributes page show without
   an error.
6. `give 105 1000` with Amber in the team, open her friendship page; the level rises (ACC-159).

## 8. Combat, reactions, death and revive

Setup: Amber and Kaeya in the team (path 7), and `avatar add 10000014` (Barbara).

1. Hit a hilichurl with normal attacks; its HP bar drops by the damage numbers shown and it dies
   when the bar is empty (CMB-19).
2. Apply Hydro (Barbara) then Pyro (Amber) to one monster; Vaporize shows on the hit (CMB-73).
3. Use Kaeya's skill on a hilichurl and pick up its Cryo particles; each fills his burst ring
   (CMB-48). Fill a burst, then use it; the energy bar empties when the burst starts (CMB-50).
4. Jump off a high cliff without gliding; the avatar loses HP on landing (CMB-46).
5. Let the whole team die to a hilichurl; the revive screen names the hilichurl (CMB-35). Press
   revive; every avatar stands with about a third of its max HP and can move and attack (CMB-42).
6. Revive a fallen avatar with a revive dish; it returns to the party with the dish's HP
   (CMB-38).

## 9. Inventory and character upgrades

Setup: `give 202 1000000`, `give 104003 40`, `give 104111 1`, `give 104112 3`, `give 113011 2`,
`give 100055 13`, `give 112011 24`, `give 104301 3`, `give 1121 3`, `give 104013 5`,
`give 11301 2`, `give 51110 2`, `give 102 120000` (ascension 2 needs adventure rank 25); Amber
owned (path 7).

1. Level Amber with Hero's Wit to 20 and ascend her; the cap rises, the materials and Mora leave
   the bag, and the attributes page shows the new base stats (ACC-131, ACC-133). Level and ascend
   her again to ascension 2.
2. Raise her normal attack talent with the Teachings of Freedom and Mora; the talents page shows
   level 2 and the materials leave the bag (ACC-137).
3. Unlock her first three constellations; each lights, and after the third the boosted talent
   shows +3 (ACC-138).
4. Level a Cool Steel with one Mystic Enhancement Ore; it levels up and the Mora is spent
   (ACC-116). Refine it with the other Cool Steel; it shows rank 2 (ACC-119).
5. Feed one Goblet of the Sojourner to the other; the fed one leaves the bag and the level bar
   rises (ACC-122).
6. Equip the Cool Steel on the traveler, relog; the bag and the character screens show the same
   levels, ranks and equipment (ACC-88).

## 10. Quests

Run right after path 1, on account A.

1. After the opening cutscene and the name pick, the quest log lists the Prologue's first quest
   with its objective shown (QST-1).
2. Advance one talk step; the objective moves to the next step (QST-41). The day clock stays at
   07:18 through the prologue (ACC-84).
3. Play Act I through the Statue of The Seven and the glider step; the glider opens on the next
   jump from a height (QST-218).
4. Play on to quest 354 and finish the talk with Amber (35402); Amber joins the team and the
   switch to Amber tutorial is playable (ACC-126). Skip this step if path 7 added Amber first.
5. Relog mid-quest; the quest log shows the same step and the objective marker comes back.
6. Open Quests, then Story Quests; the page opens and lists its lines (PRO-84).

## 11. Daily commissions

Setup: `prop player_level 12`, `quest accept 2003202 --force`, `quest finish 2003202` (the quest
that opens Mondstadt's commissions), then relog.

1. Open the handbook's commission tab; four commissions show, and each row's location pin
   centres the map on its mark (QST-113).
2. Travel to a monster commission's marker; its monsters spawn there, its counter ticks with each
   kill, the commission completes and its reward lands in the bag (QST-115, QST-116).
3. Finish the other three commissions.
4. `tp 2683 200 -1642 3` (waypoint 6), walk to Katheryne at the Adventurers' Guild and finish her
   reward talk; the daily bonus lands in the bag, and talking to her again offers no reward talk
   (QST-118).
5. Relog; the four commissions still show as done.

## 12. Domains, ley lines and bosses

Setup: `prop player_level 25`.

1. `tp 1699 257 -666 3` and press F at the domain door (domain 5008); the entry panel opens listing
   its difficulties (DUN-17's check, at this door).
2. Enter the first difficulty; the loading screen clears inside the domain, the objective shows,
   and the party is the field party (DUN-23).
3. Clear the domain, claim the reward for 20 Original Resin; the rewards reach the bag. Leave its
   view and come back; the statue shows as already claimed (WLD-297).
4. Press Continue challenge; a fresh run starts with the objective reset (DUN-28). Quit from the
   pause menu; the player returns to the entrance (DUN-25).
5. Open the Mondstadt map; a ley line blossom shows at its camp (FEA-128). Clear it and claim its
   chest with 20 resin; the resin menu shows the cost taken and the rewards arrive (ACC-82).
6. Defeat the Electro Hypostasis (scene 3, group 133001313) with 40 Original Resin left; its chest
   opens for 40 resin and the rewards reach the bag once (WLD-239). If resin ran out,
   `give 107009 2` and use the Fragile Resin first.

## 13. Spiral Abyss

Setup: `prop player_level 25`; Amber, Kaeya and Barbara owned (paths 7, 8).

1. `tp 1639 197 -2660 3` and open the Spiral Abyss menu at the teleporter; the floors and the
   period show.
2. Pick a team for floor 1 and enter chamber 1; the chamber loads with the team and the star
   conditions panel shows all three stars lit (DUN-58, DUN-61).
3. Clear the chamber with three stars (`killall all` per wave); the end screen lists the
   first-clear reward and the floor shows three stars afterwards (DUN-68).
4. Leave the Abyss; the overworld team shows the HP and energy it had before entering (DUN-66).
5. With three stars on every chamber of floor 1, open the floor reward chest; the reward arrives
   and the chest shows claimed after a relog (DUN-71).

## 14. Card game (TCG)

Setup: `prop player_level 32` (the chapter of main 70665 waits for it).

1. `quest accept 7066503 --force` (Come Try Genius Invokation TCG!) and talk to Prince at the
   Cat's Tail; plot 7066504 plays, Diona appears, and her talk starts guide duel 30101. Win it and
   pick continue on the settle screen through 30102, 30104 and 30105; the last win finishes
   7066505 (GCG-113).
2. Open the deck builder, edit a deck, save it, relog; the deck and its name are as saved
   (GCG-11).
3. Challenge a tavern NPC at the Cat's Tail in Mondstadt to a duel; the table loads, the opening
   hand and dice appear, a played skill deals its damage, and the NPC takes its turns (GCG-31).
4. Win the duel and pick exit on the settle screen; the player leaves the duel table (GCG-28), and
   back in the tavern the win is recorded (GCG-33).
5. Start a world NPC duel and give up from the duel menu; the settle screen shows the loss and the
   table closes (GCG-90).

## 15. Wishes

1. Before the wish unlock quest the Paimon menu's wish entry is locked; `openstate 31 1` and it
   opens the wish menu (FEA-1).
2. `give 224 20`; make one ten-pull on Beginners' Wish; Noelle is among the ten results (FEA-15).
   The bag gains exactly what the result screen showed (FEA-17).
3. Make the second ten-pull, then reopen the wish menu; Beginners' Wish is gone and Wanderlust
   Invocation stays (FEA-15).
4. `give 223 10`, make a ten-pull on the character event banner; it takes 10 Intertwined Fate and
   the results reach the bag (FEA-14's check, on the event banner).
5. Open the wish history; it opens in the client's browser and lists the pulls in order (FEA-27,
   FEA-28).

## 16. Shop, battle pass and mail

Setup (operator): a battle pass season on the calendar, for example
`open-shen-cli activity calendar set battle-pass <entry_id> <schedule_id> <start> <end>` on a
schedule the pack holds (FEA-51 uses 3000); then `openstate 1300 1` on A.

1. Open the shop from the Paimon menu; every tab the client shows opens with its goods (FEA-33).
2. Open Paimon's Bargains; the stardust and starglitter tabs list their goods with prices
   (FEA-32). Buy one limited item; the count left drops by one, the cost leaves the bag and the
   item arrives; relog and the count is still lower (FEA-36).
3. `mail Smoke Test 202:100`; the mailbox icon shows its red dot (FEA-68). Open and claim the mail;
   the Mora arrives and the mail shows as read (MP-45, MP-46).
4. Open the Battle Pass; it opens on the level page (FEA-49) and lists its missions (FEA-43).
5. Finish a mission and claim its points; the pass level bar moves (FEA-48). Claim level 1's free
   reward; the items arrive and the reward shows claimed after a relog (FEA-50).

## 17. Exploration

1. `give 107001 10` and offer Anemoculi at a Statue of The Seven; the statue level rises, max
   stamina rises and the level reward arrives (FEA-121).
2. Open a common chest in Mondstadt; it plays the open animation, fades and its loot falls around
   it (WLD-222).
3. `tp 2495 245 -1413 3` to the Starfell Lake viewpoint and use its prompt; the camera pans and the
   marker vanishes (WLD-296).
4. Unlock a new waypoint, then open the map's exploration progress; it rose, and relogging leaves
   it there (FEA-148).
5. `openstate 4004 1` and `give 302 30`, then offer at the Fountain of Lucine; it rises to level 1
   (FEA-143).

## 18. Achievements, watchers and the Archive

1. On B, right after its born screen, open the Achievements menu; every category lists with its
   count and nothing shows finished (QST-182).
2. `give 101301 100`; achievement 81056 pops up as finished and 81057 shows 100 towards its 600
   (QST-184). Relog; no second popup and 81057 still shows 100.
3. Kill a monster type never killed before; the Archive's living beings page shows it with a kill
   count of 1 (QST-190).
4. Open the Archive's Tutorials, click a tutorial never opened before and press Next to its last
   page, then leave the Archive; Primogems rise (QST-193).
5. Level any weapon past 10, then open the Adventurer Handbook; row 60010 shows done, also after a
   relog (QST-159).

## 19. Co-op

Setup: account B logged in on a second client, past its born screen.

1. A opens the co-op screen and searches B's UID; B's card shows with B's name, level and head
   image (MP-4).
2. A presses Request to Join on B's card; B sees the join request popup, accepts, and A loads into
   B's world next to B (MP-9).
3. Both hit one monster; both clients show the same HP bar and it dies on both screens at the same
   time (CMB-21). The host opens a chest; the guest sees none of its drops (WLD-252).
4. B, as host, opens a domain entrance and invites A to the domain team; both enter the domain
   together, clear it and each claim the reward (FEA-210's team step, DUN-29).
5. A chooses to return to its own world; A loads into its own world where it stood before
   joining, and B's world shows A gone (MP-27).

## 20. Friends and chat

Setup: A and B online.

1. Open the friend list; the Server contact is first and online (FEA-78).
2. A asks B; B gets the request badge, accepts, and both lists show each other online (FEA-80).
3. A and B chat both ways with text and a sticker; each line appears once on each side, and after
   a relog the history pulls back in order (FEA-93).
4. B logs out; A sends B two lines. B logs in; the recent chat list shows A's last line unread and
   opening it pulls both (FEA-94).
5. Open B's profile card from A; it shows B's nickname, signature and name card (FEA-87).
6. In co-op (path 19), type a line on the world channel; it reaches the other player (MP-34).

## 21. Resin, cooking, forging and crafting

1. At 200 Original Resin, spend 20 on a ley line outcrop; the resin menu shows 180 and the regen
   timer starts (ACC-82). `give 107009 1` and use the Fragile Resin to go back over 200; the timer
   stops (ACC-82).
2. `give 201 1000`; buy resin once with Primogems; the resin rises and the cost is taken (ACC-259).
3. `openstate 9 1`, `give 109303 1` and use Recipe: Mondstadt Hash Brown from the bag, then open a
   cooking pot without relogging; the recipe is listed as learned (FEA-99). Cook it; the dish
   reaches the bag (PRO-265).
4. Forge an item at the Mondstadt blacksmith, wait past the shown time and collect it; the item
   arrives and the queue empties (FEA-112).
5. Combine a material and convert one at the crafting bench; both results arrive and the costs are
   taken (FEA-118).
