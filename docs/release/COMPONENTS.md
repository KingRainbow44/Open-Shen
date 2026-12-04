# Release components

Every feature of `docs/CATALOGUE.md`, grouped into the components the first public playtest
release is audited by. A MAJOR component must work for a playtester: it passes the static
readiness audit (`READINESS.md`) and its smoke path (`SMOKE.md`) before the release, or ships with
its failures listed in `KNOWN_ISSUES.md`. A SMALL component may be skipped.

Snapshot of the catalogue at `dfaf41239`. The feature names are the catalogue lines cut short; the
catalogue holds the full text, tags and checks.

## Assumptions

- Server platform (KCP, gate, node, dbgate, storage, broker, engine core, Lua VM, resource pack,
  the protocol codec) is MAJOR: every other component runs on it. It has no smoke path of its own
  beyond the restart in `SMOKE.md`; every other path exercises it.
- Operations and tooling (admin API and CLI, protocol toolchain, containers and CI) is SMALL: no
  playtester sees it, and standing up the release candidate exercises it.
- Console and GM commands are SMALL: playtesters are assumed to get no command permissions. The
  smoke paths use them as setup, so a broken one shows there.
- World groups and scripts and the world play engine (galleries, seal battles, multistage plays)
  are MAJOR: quests, domains and world content run on them. The gallery and multistage play
  kinds of single events, and the scene play battles, which official opens from activities, are
  SMALL under Activities and events.
- Quest trial characters and mirror characters go with Avatars and team; the Character Trial
  event (FEA-362) is an activity.
- Expeditions, gadgets (widgets, the portable waypoint and the Kamera included), fishing and
  top-up are permanent but not on the release's MAJOR list, so SMALL. The realm teapot widget goes
  with the Serenitea Pot.
- City reputation, requests, bounties, tribal reputation, offerings, world routines and Aranara
  collections are permanent world progression, so MAJOR under Exploration. Death zones go with
  the world.
- Ley line blossom and boss chests, reward statues, challenges, domain records and the weekly boss
  discount go with Domains, ley lines and bosses.
- Encounter points live on the commission page, so they go with Daily commissions. Hangouts and
  story quests are MAJOR under Quests.
- Domain co-op matching goes with Co-op, card game matching with the card game; every other match,
  mp play and draft serves an event, so SMALL.
- Multi's region services split by what they serve: mail with Shop, battle pass and mail, social
  with Friends and chat, the calendar with Activities and events, offline grants with the account.
- Roadmap entries (16.x) are SMALL: milestone summaries, and modes not built (Imaginarium Theater,
  Stygian Onslaught, Stellar Reunion).
- Pointer bullets (no box) take their sub-area's component, like any other feature.

## Components

Built counts the features ticked `[x]` in the catalogue, open those still `[ ]`, pointers the
bullets with no box that name another feature.

| Component | Class | Features | Built | Open | Pointers |
|---|---|---|---|---|---|
| [Account, login and onboarding](#account-login-and-onboarding) | MAJOR | 101 | 99 | 1 | 1 |
| [Server platform](#server-platform) | MAJOR | 291 | 283 | 8 | 0 |
| [World: scenes, movement, teleports and map](#world-scenes-movement-teleports-and-map) | MAJOR | 193 | 192 | 1 | 0 |
| [World: groups and scripts](#world-groups-and-scripts) | MAJOR | 112 | 112 | 0 | 0 |
| [World: gadgets, monsters and NPCs](#world-gadgets-monsters-and-npcs) | MAJOR | 120 | 119 | 1 | 0 |
| [World play: galleries and seal battles](#world-play-galleries-and-seal-battles) | MAJOR | 23 | 23 | 0 | 0 |
| [Avatars and team](#avatars-and-team) | MAJOR | 68 | 67 | 0 | 1 |
| [Combat, reactions, death and revive](#combat-reactions-death-and-revive) | MAJOR | 192 | 190 | 2 | 0 |
| [Inventory and character upgrades](#inventory-and-character-upgrades) | MAJOR | 75 | 75 | 0 | 0 |
| [Quests](#quests) | MAJOR | 206 | 205 | 0 | 1 |
| [Daily commissions](#daily-commissions) | MAJOR | 21 | 21 | 0 | 0 |
| [Domains, ley lines and bosses](#domains-ley-lines-and-bosses) | MAJOR | 131 | 130 | 0 | 1 |
| [Spiral Abyss](#spiral-abyss) | MAJOR | 35 | 35 | 0 | 0 |
| [Card game (TCG)](#card-game-tcg) | MAJOR | 130 | 129 | 1 | 0 |
| [Wishes](#wishes) | MAJOR | 37 | 36 | 1 | 0 |
| [Shop, battle pass and mail](#shop-battle-pass-and-mail) | MAJOR | 64 | 64 | 0 | 0 |
| [Exploration](#exploration) | MAJOR | 78 | 78 | 0 | 0 |
| [Achievements, watchers and the Archive](#achievements-watchers-and-the-archive) | MAJOR | 101 | 100 | 1 | 0 |
| [Co-op](#co-op) | MAJOR | 78 | 75 | 1 | 2 |
| [Friends and chat](#friends-and-chat) | MAJOR | 39 | 37 | 1 | 1 |
| [Resin, cooking, forging and crafting](#resin-cooking-forging-and-crafting) | MAJOR | 44 | 43 | 1 | 0 |
| [Activities and events](#activities-and-events) | SMALL | 190 | 185 | 4 | 1 |
| [Serenitea Pot](#serenitea-pot) | SMALL | 147 | 147 | 0 | 0 |
| [Gadgets (widgets)](#gadgets-widgets) | SMALL | 40 | 40 | 0 | 0 |
| [Fishing](#fishing) | SMALL | 11 | 11 | 0 | 0 |
| [User-generated content](#user-generated-content) | SMALL | 4 | 3 | 1 | 0 |
| [Expeditions](#expeditions) | SMALL | 11 | 11 | 0 | 0 |
| [Top-up and recharge](#top-up-and-recharge) | SMALL | 12 | 12 | 0 | 0 |
| [Console and GM commands](#console-and-gm-commands) | SMALL | 66 | 65 | 0 | 1 |
| [Operations and tooling](#operations-and-tooling) | SMALL | 62 | 61 | 1 | 0 |
| [Roadmap and shelved designs](#roadmap-and-shelved-designs) | SMALL | 25 | 9 | 16 | 0 |

MAJOR: 2139 features. SMALL: 568. All: 2707.

## Sub-area map

A feature takes its catalogue sub-area's component unless the exceptions below name it. A
feature added to the catalogue after this snapshot does the same.

| Sub-area | Title | Component |
|---|---|---|
| 1.1 | Logging in and the login burst | Account, login and onboarding |
| 1.2 | The born screen | Account, login and onboarding |
| 1.3 | Leaving, saving and offline grants | Account, login and onboarding |
| 1.4 | World tasks, sessions and the region clock | Server platform |
| 1.5 | Game server startup and configuration | Server platform |
| 1.6 | Profile: nickname, signature, birthday, name cards and pictures | Account, login and onboarding |
| 1.7 | Nickname and signature audit | Account, login and onboarding |
| 1.8 | Player props, stamina and open states | Account, login and onboarding |
| 1.9 | Adventure rank and world level | Account, login and onboarding |
| 1.10 | Resin | Resin, cooking, forging and crafting |
| 1.11 | Player time, pause and the daily reset | Account, login and onboarding |
| 1.12 | The bag: granting items | Inventory and character upgrades |
| 1.13 | Bag limits and overflow | Inventory and character upgrades |
| 1.14 | Bag notifies and payments | Inventory and character upgrades |
| 1.15 | Currency debt | Inventory and character upgrades |
| 1.16 | Item use and cooldowns | Inventory and character upgrades |
| 1.17 | Weapons | Inventory and character upgrades |
| 1.18 | Artifacts | Inventory and character upgrades |
| 1.19 | Destroying, converting and expiring items | Inventory and character upgrades |
| 1.20 | Obtaining characters | Avatars and team |
| 1.21 | Character level, ascension and levels 95 to 100 | Inventory and character upgrades |
| 1.22 | Talents and constellations | Inventory and character upgrades |
| 1.23 | Equipping weapons and artifacts | Inventory and character upgrades |
| 1.24 | Character stats and the character screen | Avatars and team |
| 1.25 | Traveler elements | Avatars and team |
| 1.26 | Outfits, gliders, weapon skins and trace effects | Avatars and team |
| 1.27 | Friendship | Avatars and team |
| 1.28 | Expeditions | Expeditions |
| 1.29 | Trial and mirror characters | Avatars and team |
| 1.30 | Renames and recommendations | Avatars and team |
| 1.31 | Party setup | Avatars and team |
| 1.32 | The co-op team | Avatars and team |
| 1.33 | Quest team locks and scene teams | Avatars and team |
| 1.34 | Elemental resonance and team counters | Avatars and team |
| 1.35 | Waypoints, areas, world scenes and forces | World: scenes, movement, teleports and map |
| 1.36 | Map pins and map areas | World: scenes, movement, teleports and map |
| 1.37 | Gadget chain levels and wood | World: gadgets, monsters and NPCs |
| 1.38 | Domain records and the weekly boss discount | Domains, ley lines and bosses |
| 1.39 | Consoles, targets and permissions | Console and GM commands |
| 1.40 | Item, prop and character commands | Console and GM commands |
| 1.41 | World and combat commands | Console and GM commands |
| 1.42 | Quest commands | Console and GM commands |
| 1.43 | Session, server and clock commands | Console and GM commands |
| 1.44 | Feature commands | Console and GM commands |
| 1.45 | The seam: routes, facts and intents | Server platform |
| 2.1 | Scene entry and login placement | World: scenes, movement, teleports and map |
| 2.2 | Teleports, waypoints and revive points | World: scenes, movement, teleports and map |
| 2.3 | World and scene membership | World: scenes, movement, teleports and map |
| 2.4 | Scene team and field avatars | World: scenes, movement, teleports and map |
| 2.5 | Entity ids and the scene entity | World: scenes, movement, teleports and map |
| 2.6 | Movement, position and the speed check | World: scenes, movement, teleports and map |
| 2.7 | Sight: appear and disappear | World: scenes, movement, teleports and map |
| 2.8 | Sight: rooms, eye points and group vision types | World: scenes, movement, teleports and map |
| 2.9 | Entity authority and combat invocation forwarding | World: scenes, movement, teleports and map |
| 2.10 | Areas, scene unlocks and forces | World: scenes, movement, teleports and map |
| 2.11 | Weather and climate | World: scenes, movement, teleports and map |
| 2.12 | Game time | World: scenes, movement, teleports and map |
| 2.13 | Scene tags, level tags and terrain reloads | World: scenes, movement, teleports and map |
| 2.14 | Cutscenes and avatar routes | World: scenes, movement, teleports and map |
| 2.15 | Pathfinding | World: scenes, movement, teleports and map |
| 3.1 | Group loading and unloading | World: groups and scripts |
| 3.2 | Suites and flow groups | World: groups and scripts |
| 3.3 | Triggers, events, variables and timers | World: groups and scripts |
| 3.4 | Regions | World: groups and scripts |
| 3.5 | Group members, tides and pool tides | World: groups and scripts |
| 3.6 | Group persistence and dead groups | World: groups and scripts |
| 3.7 | Pattern groups | World: groups and scripts |
| 3.8 | Client-driven group events | World: groups and scripts |
| 3.9 | ScriptLib core | World: groups and scripts |
| 3.10 | ScriptLib: groups, variables and suites | World: groups and scripts |
| 3.11 | ScriptLib: regions, entities and authority | World: groups and scripts |
| 3.12 | ScriptLib: client notifies | World: groups and scripts |
| 3.13 | ScriptLib: scene, weather, time and cutscenes | World: groups and scripts |
| 3.14 | ScriptLib: players, chains and challenges | World: groups and scripts |
| 3.15 | ScriptLib: gadgets and gadget controllers | World: groups and scripts |
| 3.16 | ScriptLib: monsters and tides | World: groups and scripts |
| 4.1 | Gadget spawn, state and interaction | World: gadgets, monsters and NPCs |
| 4.2 | Chests and search points | Exploration |
| 4.3 | Ley line blossoms, boss chests and general rewards | Domains, ley lines and bosses |
| 4.4 | Gathering, trees and ore | World: gadgets, monsters and NPCs |
| 4.5 | Ground drops and energy particles | World: gadgets, monsters and NPCs |
| 4.6 | Client gadgets, ability gadgets and weapons | World: gadgets, monsters and NPCs |
| 4.7 | Platforms, routes and seelies | World: gadgets, monsters and NPCs |
| 4.8 | Worktops | World: gadgets, monsters and NPCs |
| 4.9 | Gadget persistence | World: gadgets, monsters and NPCs |
| 4.10 | Env animals | World: gadgets, monsters and NPCs |
| 4.11 | Fish pools | Fishing |
| 4.12 | Vehicles | World: gadgets, monsters and NPCs |
| 4.13 | Viewpoints | Exploration |
| 4.14 | Reward statues and dungeon gadget records | Domains, ley lines and bosses |
| 5.1 | Monster spawn, names and levels | World: gadgets, monsters and NPCs |
| 5.2 | Alert and engaged players | World: gadgets, monsters and NPCs |
| 5.3 | Monster death and drops | World: gadgets, monsters and NPCs |
| 5.4 | Monster routes | World: gadgets, monsters and NPCs |
| 5.5 | NPCs | World: gadgets, monsters and NPCs |
| 5.6 | World spawns overlay | World: gadgets, monsters and NPCs |
| 6.1 | Galleries (timed minigames) | World play: galleries and seal battles |
| 6.2 | Gallery kinds | Activities and events |
| 6.3 | Multistage plays | Activities and events |
| 6.4 | Seal battles | World play: galleries and seal battles |
| 6.5 | Scene play battles | Activities and events |
| 7.1 | Fight properties and the attributes page | Combat, reactions, death and revive |
| 7.2 | HP changes, healing, guards and godmode | Combat, reactions, death and revive |
| 7.3 | Hits and damage intake | Combat, reactions, death and revive |
| 7.4 | Server damage recompute | Combat, reactions, death and revive |
| 7.5 | Kills, deaths and life state | Combat, reactions, death and revive |
| 7.6 | Team death, revive and drowning | Combat, reactions, death and revive |
| 7.7 | Fall damage | Combat, reactions, death and revive |
| 7.8 | Elemental energy and special gauges | Combat, reactions, death and revive |
| 7.9 | Stamina | Combat, reactions, death and revive |
| 7.10 | Server buffs and satiation | Combat, reactions, death and revive |
| 7.11 | HP debts (Bond of Life) | Combat, reactions, death and revive |
| 7.12 | Elemental auras and reactions | Combat, reactions, death and revive |
| 7.13 | Combat notify forwarding and co-op sync | Combat, reactions, death and revive |
| 7.14 | Chairs | Combat, reactions, death and revive |
| 7.15 | Skill cooldowns and share cooldowns | Combat, reactions, death and revive |
| 7.16 | Fight statistics | Combat, reactions, death and revive |
| 7.17 | Ability runtime: instances, grants and embryos | Combat, reactions, death and revive |
| 7.18 | Ability actions and values | Combat, reactions, death and revive |
| 7.19 | Climate meters, weather and Snezhnaya frigid | Combat, reactions, death and revive |
| 7.20 | Ability ScriptLib bindings | Combat, reactions, death and revive |
| 8.1 | Group challenges: start, banners, timers and view | Domains, ley lines and bosses |
| 8.2 | Group challenge conditions | Domains, ley lines and bosses |
| 8.3 | Father and child challenges | Domains, ley lines and bosses |
| 8.4 | Challenge records | Domains, ley lines and bosses |
| 8.5 | Domain entrances and the entry panel | Domains, ley lines and bosses |
| 8.6 | The handbook's Domains tab | Domains, ley lines and bosses |
| 8.7 | Entering, quitting and restarting a dungeon | Domains, ley lines and bosses |
| 8.8 | Dungeon instances, levels and pass rules | Domains, ley lines and bosses |
| 8.9 | Death, revive and way points in dungeons | Domains, ley lines and bosses |
| 8.10 | Settle and the result screen | Domains, ley lines and bosses |
| 8.11 | Reward tree (statue) claims | Domains, ley lines and bosses |
| 8.12 | Co-op domains: candidate teams | Domains, ley lines and bosses |
| 8.13 | Persistent dungeons | Domains, ley lines and bosses |
| 8.14 | Spiral Abyss: schedule, menu and records | Spiral Abyss |
| 8.15 | Spiral Abyss: teams, entry and blessings | Spiral Abyss |
| 8.16 | Spiral Abyss: chamber runtime | Spiral Abyss |
| 8.17 | Spiral Abyss: settle, stars and rewards | Spiral Abyss |
| 9.1 | The quest lifecycle: accept, start, finish, fail, rollback | Quests |
| 9.2 | The quest log, variables and quest notifies | Quests |
| 9.3 | Accept conditions | Quests |
| 9.4 | Quest objectives (contents) | Quests |
| 9.5 | Quest effects (execs) | Quests |
| 9.6 | Quest entities, quest teleports and world routes | Quests |
| 9.7 | The startability gate and quest accept data | Quests |
| 9.8 | NPC talks | Quests |
| 9.9 | Bargains | Quests |
| 9.10 | Item giving | Quests |
| 9.11 | Sumeru deduction pages | Quests |
| 9.12 | Quest renames | Quests |
| 9.13 | Daily commissions | Daily commissions |
| 9.14 | Encounter points | Daily commissions |
| 9.15 | Random tasks | Quests |
| 9.16 | Story co-op (hangouts) | Quests |
| 9.17 | Story quests and story keys | Quests |
| 9.18 | The watcher engine | Achievements, watchers and the Archive |
| 9.19 | Client-reported watchers | Achievements, watchers and the Archive |
| 9.20 | Global watchers and tips | Achievements, watchers and the Archive |
| 9.21 | Watcher triggers: characters and equipment | Achievements, watchers and the Archive |
| 9.22 | Watcher triggers: items, logins, world level and quests | Achievements, watchers and the Archive |
| 9.23 | Watcher triggers: the world, domains and challenges | Achievements, watchers and the Archive |
| 9.24 | Watcher triggers: movement, combat stats and records | Achievements, watchers and the Archive |
| 9.25 | Watcher kinds reported by other features | Achievements, watchers and the Archive |
| 9.26 | Achievements | Achievements, watchers and the Archive |
| 9.27 | The Archive (codex) | Achievements, watchers and the Archive |
| 10.1 | Wishes | Wishes |
| 10.2 | Shops | Shop, battle pass and mail |
| 10.3 | Battle pass | Shop, battle pass and mail |
| 10.4 | Top-up and recharge | Top-up and recharge |
| 10.5 | Mail | Shop, battle pass and mail |
| 10.6 | Friends, profiles and private chat | Friends and chat |
| 10.7 | Cooking, processing, forging and crafting | Resin, cooking, forging and crafting |
| 10.8 | Statues of the Seven | Exploration |
| 10.9 | Ley line blossoms | Domains, ley lines and bosses |
| 10.10 | Offerings and world routines | Exploration |
| 10.11 | Exploration progress and the Adventurer's Handbook | Exploration |
| 10.12 | City reputation, requests and bounties | Exploration |
| 10.13 | Tribal reputation (Natlan) | Exploration |
| 10.14 | Aranara, group link bundles, region search and death zones | Activities and events |
| 10.15 | Fishing | Fishing |
| 10.16 | Gadgets (widgets) | Gadgets (widgets) |
| 10.17 | Matching and drafts | Activities and events |
| 10.18 | User-generated content | User-generated content |
| 10.19 | The activity calendar and the events menu | Activities and events |
| 10.20 | Sign-in, bonus and operation activities | Activities and events |
| 10.21 | Activity domains: effigy, slab loop, char amusement and mist trial | Activities and events |
| 10.22 | Open-world activities | Activities and events |
| 10.23 | Exhibitions | Activities and events |
| 11.1 | Unlocking the pot and choosing the first realm | Serenitea Pot |
| 11.2 | Entering, leaving and hosting the realm | Serenitea Pot |
| 11.3 | Realm layouts, rooms and scenes | Serenitea Pot |
| 11.4 | Edit mode and furnishing | Serenitea Pot |
| 11.5 | Trust rank, realm currency and companionship exp | Serenitea Pot |
| 11.6 | Furniture crafting | Serenitea Pot |
| 11.7 | Companions, animals and the teapot spirit | Serenitea Pot |
| 11.8 | Gardening | Serenitea Pot |
| 11.9 | Fish ponds | Serenitea Pot |
| 11.10 | Picture frames and custom furniture | Serenitea Pot |
| 11.11 | The weekend merchant | Serenitea Pot |
| 11.12 | Visitors | Serenitea Pot |
| 11.13 | Blueprints | Serenitea Pot |
| 11.14 | Wood exchange | Serenitea Pot |
| 11.15 | Home galleries and group records | Serenitea Pot |
| 11.16 | Home achievements and handbook targets | Serenitea Pot |
| 12.1 | Unlocking the card game and Invokation level | Card game (TCG) |
| 12.2 | Card collection | Card game (TCG) |
| 12.3 | The deck builder | Card game (TCG) |
| 12.4 | Starting a duel | Card game (TCG) |
| 12.5 | The duel table link | Card game (TCG) |
| 12.6 | Duel hosting in multi | Card game (TCG) |
| 12.7 | Challenges, proficiency and the settle | Card game (TCG) |
| 12.8 | The Cat's Tail tavern | Card game (TCG) |
| 12.9 | Player versus player | Card game (TCG) |
| 12.10 | Duel rules engine | Card game (TCG) |
| 12.11 | Elemental reactions | Card game (TCG) |
| 12.12 | NPC opponents and the AI | Card game (TCG) |
| 12.13 | Card behaviour (authored scripts) | Card game (TCG) |
| 12.14 | Card game achievements and quests | Card game (TCG) |
| 13.1 | Co-op availability and the co-op screen | Co-op |
| 13.2 | Applying, accepting and joining a world | Co-op |
| 13.3 | Playing together in one world | Co-op |
| 13.4 | Leaving, kicking and the dissolve | Co-op |
| 13.5 | Co-op world chat | Co-op |
| 13.6 | Co-op matching | Co-op |
| 13.7 | Region services in multi | Co-op |
| 13.8 | Milestone exit runs | Co-op |
| 14.1 | The client patch | Server platform |
| 14.2 | Keys and crypto | Server platform |
| 14.3 | Accounts and the account login | Server platform |
| 14.4 | SDK web endpoints | Server platform |
| 14.5 | Region list and dispatch | Server platform |
| 14.6 | KCP | Server platform |
| 14.7 | Gate sessions: frames, keys, version and limits | Server platform |
| 14.8 | Gate login, routing and kicks | Server platform |
| 14.9 | Node: the region registry and login arbitration | Server platform |
| 14.10 | Dbgate: the region's database door | Server platform |
| 14.11 | Storage backends and the save blob | Server platform |
| 14.12 | The broker: in-process, hub and NATS | Server platform |
| 14.13 | The gate to game tunnel | Server platform |
| 14.14 | Game engine core: ECS, signals, timers and persistence | Server platform |
| 14.15 | The Lua VM | Server platform |
| 14.16 | The resource pack | Server platform |
| 14.17 | The protocol toolchain and client versions | Operations and tooling |
| 14.18 | Shared types | Server platform |
| 14.19 | Operator tools: admin API and CLI | Operations and tooling |
| 14.20 | Server bootstrap: config, logging, metrics and shutdown | Server platform |
| 14.21 | The all-in-one binary and the plugin facade | Server platform |
| 14.22 | Containers, deployment and CI | Operations and tooling |
| 15.1 | Codec crate and generator | Server platform |
| 15.2 | Session and login | Account, login and onboarding |
| 15.3 | Scene entry and transfer | World: scenes, movement, teleports and map |
| 15.4 | Entities, AI and movement | World: scenes, movement, teleports and map |
| 15.5 | Game time, camera and reminders | World: scenes, movement, teleports and map |
| 15.6 | Combat and abilities | Combat, reactions, death and revive |
| 15.7 | Party and avatars | Avatars and team |
| 15.8 | Items, weapons, artifacts and resin | Inventory and character upgrades |
| 15.9 | Player profile, progression and open states | Account, login and onboarding |
| 15.10 | Friends, chat and profiles | Friends and chat |
| 15.11 | Co-op | Co-op |
| 15.12 | Quests, talks, watchers and the codex | Quests |
| 15.13 | Map, exploration, reputation and commissions | Exploration |
| 15.14 | Gadget wheel and portable waypoints | Gadgets (widgets) |
| 15.15 | Dungeons, tower and matching | Domains, ley lines and bosses |
| 15.16 | Crafting and fishing | Resin, cooking, forging and crafting |
| 15.17 | Shops, wishes, battle pass and top-up | Shop, battle pass and mail |
| 15.18 | Mail | Shop, battle pass and mail |
| 15.19 | Activities, galleries and UGC | Activities and events |
| 15.20 | Serenitea Pot | Serenitea Pot |
| 15.21 | Genius Invokation TCG | Card game (TCG) |
| 15.22 | The message catalogue | Server platform |
| 16.1 | Roadmap milestones | Roadmap and shelved designs |
| 16.2 | After the roadmap | Roadmap and shelved designs |
| 16.3 | Shelved designs | Roadmap and shelved designs |

Exceptions:

- Account, login and onboarding: MP-51.
- Server platform: MP-43.
- World: scenes, movement, teleports and map: FEA-174, FEA-175, FEA-176, FEA-317, FEA-398, PRO-188.
- World play: galleries and seal battles: WLD-345, WLD-419.
- Combat, reactions, death and revive: PRO-204, PRO-206.
- Quests: PRO-83.
- Domains, ley lines and bosses: PRO-99, PRO-258.
- Card game (TCG): FEA-212.
- Shop, battle pass and mail: MP-45, MP-46, MP-47, MP-48, MP-49, MP-50, MP-68.
- Exploration: FEA-170.
- Co-op: FEA-207, FEA-208, FEA-209, FEA-210, FEA-211, FEA-327, FEA-328, FEA-329, FEA-332, PRO-296.
- Friends and chat: MP-52, MP-53, MP-54, MP-55, MP-56, MP-57, MP-69, MP-70.
- Activities and events: MP-44.
- Serenitea Pot: FEA-188, FEA-323, FEA-324, FEA-325, FEA-326.
- Gadgets (widgets): PRO-251.
- Protocol (PRO) features: the component of the feature their `Behaviour:` line cites, else
  their sub-area's, else by subject inside the mixed protocol sub-areas (15.11 to 15.13, 15.15
  to 15.17): Spiral Abyss, matching, drafts, watchers and the Archive, commissions, fishing,
  wishes, top-up, blossoms, seal battles, the map. The table below holds the result.

## Features

### Account, login and onboarding

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-1 | A login (`PlayerLoginReq`) commits the uid at node, loads the player (from the save-wait ... | MAJOR | Account, login and onboarding |
| ACC-245 | The login batch is the ranked burst, then the scene entry, then `PlayerLoginRsp` as its ... | MAJOR | Account, login and onboarding |
| ACC-2 | The login burst runs every plugin's part in the official player component order ... | MAJOR | Account, login and onboarding |
| ACC-3 | The burst carries the configured `[game] region_id` and the taken adventure rank rewards. | MAJOR | Account, login and onboarding |
| ACC-4 | `client_token` and the login reply fields: see PRO-17. | MAJOR | Account, login and onboarding |
| ACC-5 | A session that never sends `PlayerLoginReq` within ... | MAJOR | Account, login and onboarding |
| ACC-246 | A login whose session closes before the node commit is aborted at node. | MAJOR | Account, login and onboarding |
| ACC-247 | A node commit that times out is asked again; one never answered aborts and keeps the ... | MAJOR | Account, login and onboarding |
| ACC-6 | A save written by a newer server (a newer envelope format or part version) refuses the ... | MAJOR | Account, login and onboarding |
| ACC-7 | A banned account cannot log in: sdk's `account.get` refuses it with `BLACK_UID` before ... | MAJOR | Account, login and onboarding |
| ACC-248 | A deleted account cannot log in: the login is refused with `ACCOUNT_VEIRFY_ERROR` before ... | MAJOR | Account, login and onboarding |
| ACC-249 | When sdk does not answer the account check, the login goes on unchecked. | MAJOR | Account, login and onboarding |
| ACC-8 | A ban or delete published by sdk (`AccountChangedNotify`) kicks every online uid of the ... | MAJOR | Account, login and onboarding |
| ACC-9 | A login reads the account's permission set from sdk, and a permissions change reaches ... | MAJOR | Account, login and onboarding |
| ACC-10 | The login reply carries the client version and resource fields of the session's ... | MAJOR | Account, login and onboarding |
| ACC-11 | Logging in on an online account from a second client sends the first the relogin prompt ... | MAJOR | Account, login and onboarding |
| ACC-12 | A client that drops is held for the reconnect hold: logging in again within it rebinds to ... | MAJOR | Account, login and onboarding |
| ACC-13 | A logout followed by a quick login loads from the save-wait cache once the old world has ... | MAJOR | Account, login and onboarding |
| ACC-14 | `PingReq` is answered with its sequence and client time; any client packet in a world ... | MAJOR | Account, login and onboarding |
| ACC-15 | The highest client total tick time seen on any ping is kept with the saved pivot and sent ... | MAJOR | Account, login and onboarding |
| ACC-16 | With `[game.login_save] ping_checks` on, each ping runs the total tick time check and the ... | MAJOR | Account, login and onboarding |
| ACC-17 | The security channel report on `PingReq` is checked as official ... | MAJOR | Account, login and onboarding |
| ACC-18 | `PlayerSetLanguageReq` sets the player's client language (zero or unknown refused); the ... | MAJOR | Account, login and onboarding |
| ACC-19 | An admin kick (`player.kick`) closes the session with the kick prompt after saving, so ... | MAJOR | Account, login and onboarding |
| ACC-20 | Presence with node: player status publishes, and a node restart is answered with a ... | MAJOR | Account, login and onboarding |
| ACC-21 | Gate login frames are held until the world takes them (64, the gate's parked burst), and ... | MAJOR | Account, login and onboarding |
| ACC-250 | A transfer login (a co-op join or a home visit on another game server) enters the world ... | MAJOR | Account, login and onboarding |
| ACC-251 | A pending transfer whose save is not acknowledged within ... | MAJOR | Account, login and onboarding |
| ACC-22 | A new account gets the born screen (`DoSetPlayerBornDataNotify`); `SetPlayerBornDataReq` ... | MAJOR | Account, login and onboarding |
| ACC-23 | A born nickname is checked like any nickname (length, digits, control and four-byte ... | MAJOR | Account, login and onboarding |
| ACC-24 | A client closed on the born screen gets the born screen again at the next login. | MAJOR | Account, login and onboarding |
| ACC-25 | Offline grants and pushes that arrive while the player is on the born screen wait and ... | MAJOR | Account, login and onboarding |
| ACC-26 | A born that cannot enter its scene is answered, then kicked, instead of hanging the ... | MAJOR | Account, login and onboarding |
| ACC-27 | With `[game.debug] auto_born`, a new account skips the born screen and enters as Aether ... | MAJOR | Account, login and onboarding |
| ACC-28 | With an audit service set, the born nickname goes to it first and the response waits for ... | MAJOR | Account, login and onboarding |
| ACC-29 | Exit to Login Interface (`PlayerLogoutReq`, or `PlayerForceExitReq` from the 7.2 client ... | MAJOR | Account, login and onboarding |
| ACC-30 | `PlayerForceExitReq` is answered, the player leaves its domain candidate team as a ... | MAJOR | Account, login and onboarding |
| ACC-31 | Saves follow the official cadence: a dirty player is saved once the interval passed (its ... | MAJOR | Account, login and onboarding |
| ACC-32 | The save pipeline keeps one save in flight and one queued per aggregate (player, each ... | MAJOR | Account, login and onboarding |
| ACC-33 | World state the player changed (opened chests, picked plants, searched points) is saved ... | MAJOR | Account, login and onboarding |
| ACC-34 | A shutdown (Ctrl-C) leaves every present player through the save, cuts save backoffs ... | MAJOR | Account, login and onboarding |
| ACC-35 | A leave whose snapshot fails is aborted while the client is connected: nothing is saved ... | MAJOR | Account, login and onboarding |
| ACC-252 | A held player (no client) whose leave aborts is held again once, then dropped unsaved and ... | MAJOR | Account, login and onboarding |
| ACC-253 | A kick whose leave aborts still closes the session with its reason, unsaved. | MAJOR | Account, login and onboarding |
| ACC-254 | A stopping world retries an aborted leave once and reports any player it leaves unsaved ... | MAJOR | Account, login and onboarding |
| ACC-36 | The save envelope is Open Shen's own versioned format: parts in tag order, unknown parts ... | MAJOR | Account, login and onboarding |
| ACC-37 | Offline grants (`GrantItems` ops) queued in dbgate while the player is away apply exactly ... | MAJOR | Account, login and onboarding |
| ACC-38 | An offline op that cannot apply (an item the pack lacks, a wrong payload, a kind without ... | MAJOR | Account, login and onboarding |
| ACC-39 | A `ChargeBack` op queued while the player is offline applies at the next login (the debt ... | MAJOR | Account, login and onboarding |
| ACC-40 | A `SendMail` op is relayed to multi after the flush, and the offline op queue is trimmed ... | MAJOR | Account, login and onboarding |
| ACC-53 | Changing the nickname (`SetPlayerNameReq`) follows the official checks: 14 characters at ... | MAJOR | Account, login and onboarding |
| ACC-54 | Changing the signature (`SetPlayerSignatureReq`) trims it and checks its length; a ... | MAJOR | Account, login and onboarding |
| ACC-256 | Setting the birthday (`SetPlayerBirthdayReq`) accepts a real date (29 February included) ... | MAJOR | Account, login and onboarding |
| ACC-55 | Name cards: the 7.2 default name card is unlocked and worn at login ... | MAJOR | Account, login and onboarding |
| ACC-56 | A name card item is used on gain: it unlocks the card with `UnlockNameCardNotify` and ... | MAJOR | Account, login and onboarding |
| ACC-57 | Profile pictures unlock by the 7.2 unlock type (default, owned avatars, owned costumes ... | MAJOR | Account, login and onboarding |
| ACC-257 | Wearing a profile picture (`SetPlayerHeadImageReq`): an unlocked `profile_picture_id` ... | MAJOR | Account, login and onboarding |
| ACC-58 | The special picture list (`GetProfilePictureDataReq`) lists only unlocked special ... | MAJOR | Account, login and onboarding |
| ACC-59 | A head image's costume follows its avatar's outfit, and leaves another avatar's alone ... | MAJOR | Account, login and onboarding |
| ACC-60 | With `[game.audit]` set, a nickname or signature change is posted to the audit service ... | MAJOR | Account, login and onboarding |
| ACC-61 | A verdict (`AuditResult` offline op or the admin `player audit-result`) sets the text on ... | MAJOR | Account, login and onboarding |
| ACC-62 | The monthly submit counts reset in a new local month, and turning the audit off drops a ... | MAJOR | Account, login and onboarding |
| ACC-63 | Audit calls run off the world task, never follow redirects, are counted on failure ... | MAJOR | Account, login and onboarding |
| ACC-64 | A verdict is matched to its pending submission by content only, as official (human ... | MAJOR | Account, login and onboarding |
| ACC-65 | Player props use the client's prop type numbers, are clamped to their bounds, and changes ... | MAJOR | Account, login and onboarding |
| ACC-66 | Stamina follows the 7.2 constants: a first login starts full and able to dive, a save ... | MAJOR | Account, login and onboarding |
| ACC-67 | Raising the stamina limit at a Statue of The Seven shows the change in the client's units ... | MAJOR | Account, login and onboarding |
| ACC-68 | The client may set only its co-op permission and the spring props (`SetPlayerPropReq`) ... | MAJOR | Account, login and onboarding |
| ACC-69 | A fresh account's co-op setting is "Join after approval" (`ENTER_AFTER_APPLY`), and an ... | MAJOR | Account, login and onboarding |
| ACC-70 | Open states: the default states open on first login, a state with level and quest ... | MAJOR | Account, login and onboarding |
| ACC-258 | The client opens a state itself (`SetOpenStateReq`) only for a row that allows it, with ... | MAJOR | Account, login and onboarding |
| ACC-71 | Shared player conditions (`CondTable`): each kind has one evaluator, an unregistered kind ... | MAJOR | Account, login and onboarding |
| ACC-72 | Object and stack guids carry the uid in the high word, only increase, and a stale saved ... | MAJOR | Account, login and onboarding |
| ACC-73 | Adventure exp walks the 7.2 level table with its quest-locked caps: exp at a locked cap ... | MAJOR | Account, login and onboarding |
| ACC-74 | The world level rises with adventure rank as official `calcWorldLevelLimit` (world level ... | MAJOR | Account, login and onboarding |
| ACC-75 | The 7.2 world level 9 opens at adventure rank 58 with its ascension quest done, as its ... | MAJOR | Account, login and onboarding |
| ACC-76 | Adventure exp at rank 60 spills as Mora through the overflow transform (10 Mora per exp) ... | MAJOR | Account, login and onboarding |
| ACC-77 | Adventure rank rewards (`TakePlayerLevelRewardReq`): a reached level's reward is granted ... | MAJOR | Account, login and onboarding |
| ACC-78 | Lowering and restoring the world level from the Paimon menu (`AdjustWorldLevelReq`): only ... | MAJOR | Account, login and onboarding |
| ACC-83 | Registration time is set on first login; each login keeps the one before as the last ... | MAJOR | Account, login and onboarding |
| ACC-84 | A first login starts with the game time and weather locked (the prologue clock holds at ... | MAJOR | Account, login and onboarding |
| ACC-85 | Opening the Paimon menu alone (`PlayerSetPauseReq`) stops the player clock and the world ... | MAJOR | Account, login and onboarding |
| ACC-286 | While the player clock runs, the player time is resent every 10 s (`PlayerTimeNotify` ... | MAJOR | Account, login and onboarding |
| ACC-86 | The daily reset runs at 4 am in `[game.daily] timezone` (the host's zone when unset ... | MAJOR | Account, login and onboarding |
| MP-51 | Offline grants (`offline_op.add`) queue in dbgate and apply at the next login exactly ... | MAJOR | Account, login and onboarding |
| PRO-16 | `GetPlayerTokenReq` (24604) carries the dispatch ticket at 965, `account_type` at 15 and ... | MAJOR | Account, login and onboarding |
| PRO-17 | `PlayerLoginReq` (23172) and `PlayerLoginRsp` (20835) carry every field the server reads ... | MAJOR | Account, login and onboarding |
| PRO-18 | `QueryCurrRegionHttpRsp` uses the 7.2 `RegionInfo` numbering. | MAJOR | Account, login and onboarding |
| PRO-19 | `PingReq` and `PingRsp` keep the session alive. | MAJOR | Account, login and onboarding |
| PRO-20 | The login burst decodes on 7.2: `PlayerDataNotify`, `OpenStateUpdateNotify` ... | MAJOR | Account, login and onboarding |
| PRO-21 | The empty requests the client sends after login and from the Paimon menu, map and gadget ... | MAJOR | Account, login and onboarding |
| PRO-22 | `PlayerForceExitReq` (22134, empty) and `PlayerForceExitRsp` (6417) carry Exit to Login ... | MAJOR | Account, login and onboarding |
| PRO-23 | `CombatInvocationsNotify` carries the client's sequence id at 4 and each `EntityMove` ... | MAJOR | Account, login and onboarding |
| PRO-67 | Profile picture messages decode: `SetPlayerHeadImageReq` (22526, picture 3) and `Rsp` ... | MAJOR | Account, login and onboarding |
| PRO-68 | `GetAllUnlockNameCardReq` (812, empty) and `Rsp` (3306) list the namecards. | MAJOR | Account, login and onboarding |
| PRO-69 | `SetOpenStateReq` (20353, key 11, value 14) and `Rsp` (23367) carry a dismissed tutorial ... | MAJOR | Account, login and onboarding |
| PRO-70 | `TakePlayerLevelRewardReq` (8154) carries the Adventure Rank level at 9. | MAJOR | Account, login and onboarding |
| PRO-71 | `AdjustWorldLevelReq` has a 7.2 command, so the world level button reaches its handler. ... | MAJOR | Account, login and onboarding |
| PRO-217 | Player props, pause and language decode on their 7.2 ids: `PlayerPropNotify` (22660) ... | MAJOR | Account, login and onboarding |
| PRO-218 | Naming and the opening decode on their 7.2 ids: `SetPlayerNameReq` (9429) ... | MAJOR | Account, login and onboarding |
| PRO-219 | Namecards, signature and birthday decode on their 7.2 ids: `SetNameCardReq` (3230) ... | MAJOR | Account, login and onboarding |

### Server platform

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-41 | Each world runs on its own task: 10 ticks a second while players are present and timers ... | MAJOR | Server platform |
| ACC-255 | An empty world is unloaded after its delay (a home world after 600 s); a player held for ... | MAJOR | Server platform |
| ACC-42 | A world stays responsive under co-op load and after admin clock moves: requests are ... | MAJOR | Server platform |
| ACC-43 | A request's response is flushed after every notify it caused, carries the request's ... | MAJOR | Server platform |
| ACC-44 | Packets for a scene reach every attached player in it once, one batch per gate tunnel ... | MAJOR | Server platform |
| ACC-45 | A panicking handler does not stop its world: a panic in a scene entry request kicks only ... | MAJOR | Server platform |
| ACC-46 | Sessions route frames to their world in order; a full world inbox closes the session with ... | MAJOR | Server platform |
| ACC-47 | The game's `/metrics` export the world, login, save, ping check and AOI counters. | MAJOR | Server platform |
| ACC-48 | The region clock follows the admin offset (`clock/<region>`): every world, wall timer ... | MAJOR | Server platform |
| ACC-49 | The game server starts in order (pack, vision table, scene layouts and group scripts ... | MAJOR | Server platform |
| ACC-50 | `[game.*]` config is checked at start: unknown keys, zero limits, a bad audit url, a bad ... | MAJOR | Server platform |
| ACC-51 | A server can be composed from the stock plugins: `GameBuilder` adds, removes or replaces ... | MAJOR | Server platform |
| ACC-52 | The game binary's offline `quest-report` and `watcher-report` subcommands report the ... | MAJOR | Server platform |
| ACC-280 | Player events routed to the world act on it: a speed or world-full kick closes the ... | MAJOR | Server platform |
| ACC-281 | The world's facts (single player or co-op, in a dungeon, the match host), its field ... | MAJOR | Server platform |
| ACC-282 | Every seam intent has exactly one executor; an intent for an unknown guid is dropped. | MAJOR | Server platform |
| ACC-283 | A `DelServerBuff` intent removes the server buff from its avatar through world-combat's ... | MAJOR | Server platform |
| MP-43 | One multi binary serves the services its config names (mail, social, offline, calendar ... | MAJOR | Server platform |
| PLT-1 | The patch DLL loads in place of the 7.2 client's `Astrolabe.dll` and forwards every ... | MAJOR | Server platform |
| PLT-238 | On native Windows the client loads the patch and finds the original `AstrolabeOrig.dll` ... | MAJOR | Server platform |
| PLT-2 | Every patch site is located by byte signature in the client executable and must match ... | MAJOR | Server platform |
| PLT-3 | A failed patch never lets the client reach an official server: every other thread is ... | MAJOR | Server platform |
| PLT-4 | The patch reads `config.toml` beside the game executable (address, port, https, console ... | MAJOR | Server platform |
| PLT-5 | The patch asks the server for its public keys (`GET /starlight/patchConfig`) within one 3 ... | MAJOR | Server platform |
| PLT-6 | With `require_fetched_keys = true` a failed key fetch is the failure path (message box ... | MAJOR | Server platform |
| PLT-7 | The client trusts this deployment: the server key is swapped into the client's RSA ... | MAJOR | Server platform |
| PLT-8 | HTTP requests the game makes (`MakeInitialUrl`, `BrowserLoadUrl` for in-game web pages) ... | MAJOR | Server platform |
| PLT-9 | The SDK's own WinHTTP connections to redirected domains connect to the origin, with the ... | MAJOR | Server platform |
| PLT-10 | The two global official dispatch hosts resolve to `0.0.0.0`, so the client cannot fall ... | MAJOR | Server platform |
| PLT-11 | A hooked `NtProtectVirtualMemory` stub is rebuilt from its neighbour before hooking ... | MAJOR | Server platform |
| PLT-12 | The patch logs to `open-shen-patch.log` beside the executable (and a console with ... | MAJOR | Server platform |
| PLT-312 | `CheckSegmentCRCReq` (8753): the client's code segment checksums, compared as official ... | MAJOR | Server platform |
| PLT-13 | The committed community key set (`resources/keys/`: `server.der`, `password.der` ... | MAJOR | Server platform |
| PLT-14 | Each region's Ec2b blob is derived from the region name, and its little-endian region pad ... | MAJOR | Server platform |
| PLT-15 | The token exchange decrypts the client's random key with the server key (official rules ... | MAJOR | Server platform |
| PLT-16 | `[gate] strict_seed_exchange` (off by default) refuses a seed under 8 bytes or a ... | MAJOR | Server platform |
| PLT-17 | Every frame is XORed with a 4096-byte pad restarting at offset 0 for each message. | MAJOR | Server platform |
| PLT-18 | Account passwords are stored as Argon2id PHC strings; the client's RSA-encrypted password ... | MAJOR | Server platform |
| PLT-19 | The region answer is sealed for the client's key id and signed with the server key; the ... | MAJOR | Server platform |
| PLT-20 | Password login (`appLoginByPassword`, both fields RSA-encrypted) answers a session token ... | MAJOR | Server platform |
| PLT-21 | `sdk.password_transport` chooses RSA-only or RSA-or-plain passwords. | MAJOR | Server platform |
| PLT-239 | The password policy takes 8 to 128 characters. | MAJOR | Server platform |
| PLT-240 | Usernames are lowercased and unique; an email address is a valid username and cannot name ... | MAJOR | Server platform |
| PLT-22 | With `sdk.auto_create = true` a login with an unknown name creates the account once ... | MAJOR | Server platform |
| PLT-23 | A restarted client logs in with its cached session token (`verifySToken` answers both ... | MAJOR | Server platform |
| PLT-24 | The combo granter (`/combo/granter/login/v2/login`) trades a session for a combo token ... | MAJOR | Server platform |
| PLT-25 | The older shield logins (`/mdk/shield/api/login` and `verify`) answer with both `id` and ... | MAJOR | Server platform |
| PLT-26 | Failed logins are throttled per account (five in 15 minutes) and per address (IPv6 per ... | MAJOR | Server platform |
| PLT-27 | The registration page (`/account/register`, `sdk.registration = "open"`) creates an ... | MAJOR | Server platform |
| PLT-28 | A ban is enforced at the gate, not at the account login: a banned account still logs in ... | MAJOR | Server platform |
| PLT-241 | A banned account's combo token carries the ban's end and reason to the gate (a guessed ... | MAJOR | Server platform |
| PLT-242 | Setting a ban whose end is already past is refused and leaves any standing ban unchanged. | MAJOR | Server platform |
| PLT-29 | Banning an online account publishes `AccountChangedNotify`, and every session of that ... | MAJOR | Server platform |
| PLT-30 | Deleting an account refuses its logins and starts a grace period; reactivating inside the ... | MAJOR | Server platform |
| PLT-243 | After the grace the hourly sweep purges a deleted account, and a reactivate answers an ... | MAJOR | Server platform |
| PLT-31 | Account permissions (`command.*` nodes) are stored per account and a change is published ... | MAJOR | Server platform |
| PLT-32 | Authkeys (`<region>.<uid>.<32 alphanumerics>`) for the web pages verify to their account ... | MAJOR | Server platform |
| PLT-33 | Tokens are 32 alphanumerics from the OS RNG, stored only as SHA-256; the hourly sweep ... | MAJOR | Server platform |
| PLT-34 | Every `G.sdk.*` rpc (token verify, account lookup, create, permissions, bans, delete ... | MAJOR | Server platform |
| PLT-244 | sdk answers at most `[sdk] max_requests_in_flight` (32 by default, 0 refused) `G.sdk.*` ... | MAJOR | Server platform |
| PLT-245 | A game may write only its own region's `clock/<region>` setting, which multi lists. | MAJOR | Server platform |
| PLT-35 | With several sdk instances, account and setting notifies reach receivers in version order ... | MAJOR | Server platform |
| PLT-36 | Runtime settings (`setting` table, JSON values up to 16 KiB, slash-separated keys) are ... | MAJOR | Server platform |
| PLT-37 | Admin audit rows are appended through sdk, listed newest first (limit up to 1000) and ... | MAJOR | Server platform |
| PLT-38 | The account's country comes from `[sdk.geoip]` (an ip-api lookup cached per address ... | MAJOR | Server platform |
| PLT-39 | sdk registers with the node of each region in `sdk.regions` and stops when a newer sdk ... | MAJOR | Server platform |
| PLT-40 | Every client route answers under `/hk4e_global` and bare; an unknown path or an ... | MAJOR | Server platform |
| PLT-41 | The canned SDK answers the 7.2 client needs to pass the title screen (combo config ... | MAJOR | Server platform |
| PLT-246 | The user agreement dialog passes: `getAgreementInfos` and `operateAgreement` answer ... | MAJOR | Server platform |
| PLT-247 | The risk check (`POST /account/risky/api/check`) answers no risk, so the login shows no ... | MAJOR | Server platform |
| PLT-248 | The login alert announcement and picture (`getAlertAnn`, `getAlertPic`) answer empty, so ... | MAJOR | Server platform |
| PLT-249 | The client's telemetry sinks (`/sdk/dataUpload`, `/crash/dataUpload`, `/apm/dataUpload` ... | MAJOR | Server platform |
| PLT-42 | `GET /starlight/patchConfig` answers the server's public keys (`sdkKey`, `checkSignKey` ... | MAJOR | Server platform |
| PLT-43 | The announcement board (`getAnnList`, `getAnnContent`) lists the `[sdk.announcements]` ... | MAJOR | Server platform |
| PLT-44 | `listPriceTier` answers every crystal, card and battle pass product's tier from the ... | MAJOR | Server platform |
| PLT-45 | Free top-up: with `[game.shop] free_recharge` on, `createOrder` answers an order ... | MAJOR | Server platform |
| PLT-46 | The wish history page (`GET /gacha/record`) verifies the authkey (a refused one shows the ... | MAJOR | Server platform |
| PLT-47 | The wish details page (`GET /gacha/details?banner=`) lists the banner's base rates ... | MAJOR | Server platform |
| PLT-48 | The wish history and details pages can be replaced by a page file in `sdk.static_dir`. | MAJOR | Server platform |
| PLT-49 | `GET /dispatch/dispatch/getGateAddress` answers the configured `[sdk] gate_address` as ... | MAJOR | Server platform |
| PLT-50 | sdk and dispatch take the client address from `CF-Connecting-IP` (when switched on) or ... | MAJOR | Server platform |
| PLT-51 | sdk answers `GET /healthz` under `run`. | MAJOR | Server platform |
| PLT-52 | `GET /query_region_list` offers every configured region accepting the client's version ... | MAJOR | Server platform |
| PLT-53 | `GET /query_cur_region/{region}` answers the chosen gate's address (an IP or a host ... | MAJOR | Server platform |
| PLT-54 | The region's custom config is RSA-sealed (`region_custom_config_encrypted`) and the ... | MAJOR | Server platform |
| PLT-55 | The gate ticket (`os1:<client_version>:<region>:<sig>`) is signed with the server key and ... | MAJOR | Server platform |
| PLT-56 | Resource hotfix fields come only from a `[[dispatch.hotfix]]` entry for the client's ... | MAJOR | Server platform |
| PLT-57 | A client version outside `accept_versions` gets the update-required answer with the ... | MAJOR | Server platform |
| PLT-58 | Maintenance from config: a `stop_server` window answers the maintenance dialog with its ... | MAJOR | Server platform |
| PLT-250 | Runtime maintenance: a `maintenance/<region>` sdk setting (listed at start, every 60 s ... | MAJOR | Server platform |
| PLT-59 | Gates come from node's server list, polled per region every 5 s: the least-loaded live ... | MAJOR | Server platform |
| PLT-60 | `/query_cur_region` is limited per client address (`cur_region_limit_per_minute`, 30 by ... | MAJOR | Server platform |
| PLT-61 | dispatch registers with each configured region's node and stops when superseded; it ... | MAJOR | Server platform |
| PLT-62 | The UDP handshake (connect, establish, disconnect) gives each client a conv and token; a ... | MAJOR | Server platform |
| PLT-63 | The ARQ state machine (message mode, nodelay, no congestion window, MTU 1200) fragments ... | MAJOR | Server platform |
| PLT-64 | Push check words are enforced as the 7.2 client does (low word of xxh3); a wrong one ... | MAJOR | Server platform |
| PLT-65 | `cap_push_length` (off by default) skips and counts a push longer than the mss while ... | MAJOR | Server platform |
| PLT-66 | A client whose address changes (NAT rebinding) keeps its session from the new address ... | MAJOR | Server platform |
| PLT-67 | A client close (`Peer { code }`) closes the session with the client's code; a disconnect ... | MAJOR | Server platform |
| PLT-251 | A session idle for 30 s closes as `Idle` and is sent a disconnect. | MAJOR | Server platform |
| PLT-252 | A dead link (a segment retransmitted 20 times) closes after a 1 s grace unless the late ... | MAJOR | Server platform |
| PLT-253 | A wait-send queue over its limit closes the session with `WaitSndMax`. | MAJOR | Server platform |
| PLT-254 | A server close sends the disconnect code the client shows, after flushing every queued ... | MAJOR | Server platform |
| PLT-68 | Connect limits protect the gate: a full session table and a per-IP connect budget drop ... | MAJOR | Server platform |
| PLT-69 | The client frame codec (`0x4567`, cmd id, head and body lengths, `0x89AB`) parses and ... | MAJOR | Server platform |
| PLT-70 | Frames use the region pad until `GetPlayerTokenRsp`; outbound then moves to the session ... | MAJOR | Server platform |
| PLT-71 | The session's protocol version is detected from its first frame (`GetPlayerTokenReq`) ... | MAJOR | Server platform |
| PLT-72 | A session that sends no `GetPlayerTokenReq` before the token deadline is closed; a first ... | MAJOR | Server platform |
| PLT-73 | Inbound client packets are decoded per version and forwarded to the game with their ... | MAJOR | Server platform |
| PLT-74 | Every `PingReq` after the login is forwarded to the game, which answers `PingRsp`; the ... | MAJOR | Server platform |
| PLT-75 | With `log_packets` on, every decoded message is logged both ways with its direction ... | MAJOR | Server platform |
| PLT-76 | Per-session receive rate: official's 500 frames per 5000 ms window, judged by the first ... | MAJOR | Server platform |
| PLT-77 | Per-command frequency limits (log, discard and disconnect thresholds per client command). | MAJOR | Server platform |
| PLT-78 | Compressed and chunked client frames are dropped and counted; the 7.2 client never sends ... | MAJOR | Server platform |
| PLT-79 | Outbound packets are encoded in the receiver's version, framed under the current key and ... | MAJOR | Server platform |
| PLT-80 | An oversized inbound message is dropped and the session kept; an outbound frame over the ... | MAJOR | Server platform |
| PLT-313 | An outbound message whose frame would pass the KCP message limit is sent chunked, as the ... | MAJOR | Server platform |
| PLT-81 | Many sessions on one gate run as one task each, in order, with ids from 1 skipping live ... | MAJOR | Server platform |
| PLT-82 | Gate config is checked at load (official KCP defaults, unknown keys, port 0 refused for ... | MAJOR | Server platform |
| PLT-83 | The gate exports `open_shen_gate_*` metrics: drops by reason, peaks per window, the ... | MAJOR | Server platform |
| PLT-84 | Live protocol fixes without a rebuild: `proto remap` moves one field of one version to ... | MAJOR | Server platform |
| PLT-85 | `GetPlayerTokenReq` is answered after sdk verifies the combo token and dbgate gives the ... | MAJOR | Server platform |
| PLT-86 | The token check and the login run on one trace id across gate, dbgate and node log lines. | MAJOR | Server platform |
| PLT-87 | A bad or expired combo token is refused with `ACCOUNT_VEIRFY_ERROR`; only a ban refusal ... | MAJOR | Server platform |
| PLT-255 | An account ban is refused with `BLACK_UID`, its end and its reason. | MAJOR | Server platform |
| PLT-256 | A permanent ban's `BLACK_UID` end is 50 years out, in whole seconds. | MAJOR | Server platform |
| PLT-257 | A deleted account or player is refused with `ACCOUNT_VEIRFY_ERROR`. | MAJOR | Server platform |
| PLT-258 | A region uid ban is refused with `BLACK_UID`, the banned uid, its end and its reason. | MAJOR | Server platform |
| PLT-88 | An unreachable sdk is asked again every second until a retry window ends before KCP's ... | MAJOR | Server platform |
| PLT-89 | `PlayerLoginReq` asks node for the game (`login.begin`), opens the session on that game's ... | MAJOR | Server platform |
| PLT-90 | A login while node is recovering or unreachable, or with no game to take it, answers ... | MAJOR | Server platform |
| PLT-259 | A login for a held uid answers `WAIT_OTHER_LOGIN`. | MAJOR | Server platform |
| PLT-260 | A second login request in flight answers `REPEAT_LOGIN`, and a login with another token ... | MAJOR | Server platform |
| PLT-261 | A failed tunnel or a client leaving while its session opens aborts the grant at node; a ... | MAJOR | Server platform |
| PLT-91 | The client's transfer fields on a fresh login pass through unless ... | MAJOR | Server platform |
| PLT-92 | The 7.2 `PlayerLoginReq` and `GetPlayerTokenRsp` carry every official field ... | MAJOR | Server platform |
| PLT-93 | Session transfer for co-op and homes: node's `login.begin` for the host or home owner is ... | MAJOR | Server platform |
| PLT-94 | One router task carries every tunnel's events: frames reach only sessions routed to that ... | MAJOR | Server platform |
| PLT-95 | A lost game tunnel closes only that game's sessions and reports the game unreachable to ... | MAJOR | Server platform |
| PLT-96 | A game's kick sends `ServerDisconnectClientNotify` and closes after flush within 5 s, so ... | MAJOR | Server platform |
| PLT-97 | Gate shutdown (Ctrl-C or `SIGTERM`) closes every session with `ServerShutdown` at once ... | MAJOR | Server platform |
| PLT-262 | A draining gate reports `Draining` so dispatch stops handing it out, sends `GoAway` on ... | MAJOR | Server platform |
| PLT-98 | The gate reports its session count and capacity to node and shuts down when superseded. | MAJOR | Server platform |
| PLT-99 | Every server checks its own broker heartbeat against the region node's server TTL when it ... | MAJOR | Server platform |
| PLT-100 | Every regional server registers with its region's node and heartbeats; one silent past ... | MAJOR | Server platform |
| PLT-101 | Servers from different protocol revisions register side by side; global servers (sdk ... | MAJOR | Server platform |
| PLT-102 | A fresh login goes to the least-loaded live game under its max (ties to the lowest id, a ... | MAJOR | Server platform |
| PLT-103 | A relogin on another client disconnects the first as a relogin; two racing logins go to ... | MAJOR | Server platform |
| PLT-104 | Login epochs increase strictly from the wall clock, stay above every observed epoch, and ... | MAJOR | Server platform |
| PLT-105 | A uid can be held (up to 60 s) so logins wait (`WAIT_OTHER_LOGIN`) while an import or ... | MAJOR | Server platform |
| PLT-106 | Co-op and home transfers are arbitrated: to an offline host refused, while still online ... | MAJOR | Server platform |
| PLT-107 | A kick is published to the game holding the player (an offline player answers not online). | MAJOR | Server platform |
| PLT-108 | A restarted node announces itself, every server re-registers and re-announces its players ... | MAJOR | Server platform |
| PLT-109 | Only one node runs per region; node keeps the merged command table of every game (names ... | MAJOR | Server platform |
| PLT-110 | node exports `open_shen_node_*` metrics (servers by kind and state, players by state per ... | MAJOR | Server platform |
| PLT-111 | A new account gets a uid on its first login and keeps it; the uid exists from its ... | MAJOR | Server platform |
| PLT-112 | Player, block and home saves are versioned: a save below the stored version is stale and ... | MAJOR | Server platform |
| PLT-113 | A login loads its blocks in pages of up to 30 under the broker's 10 MiB cap. | MAJOR | Server platform |
| PLT-114 | Requests run on per-key lanes (player, home, account, multi blob) in submit order, an ... | MAJOR | Server platform |
| PLT-115 | Offline ops are appended per uid with a dedup request id (a retried append returns the ... | MAJOR | Server platform |
| PLT-116 | An offline op its handler rejects is parked in the dead-letter list with its reason ... | MAJOR | Server platform |
| PLT-117 | Region uid bans answer `BLACK_UID` with their uid, end and reason until they expire; a ... | MAJOR | Server platform |
| PLT-118 | A deleted player is refused (`ACCOUNT_NOT_EXIST`) until reactivated inside the grace; an ... | MAJOR | Server platform |
| PLT-119 | Export and whole-player import: an import with the expected version replaces the stored ... | MAJOR | Server platform |
| PLT-120 | Player lookup by nickname or account (never returning blobs) and `player.exists` for ... | MAJOR | Server platform |
| PLT-121 | Wish history rows are kept per uid and wish type and listed newest first in pages from a ... | MAJOR | Server platform |
| PLT-122 | multi's records (mailboxes, social, calendar, blueprints, duel rooms) are stored as ... | MAJOR | Server platform |
| PLT-123 | Every request is validated and caller-checked (a bad body answers `BadRequest`); dbgate ... | MAJOR | Server platform |
| PLT-124 | SQLite (WAL, busy timeout, one file per server; an in-memory URL forces one connection) ... | MAJOR | Server platform |
| PLT-125 | MySQL (update-then-insert saves, deadlock retries, a named migration lock) and MongoDB (a ... | MAJOR | Server platform |
| PLT-126 | Saved blobs use the `OSSV` frame (zstd with checksum, a size limit per kind, the kind ... | MAJOR | Server platform |
| PLT-127 | Storage metrics: `db_operation_seconds`, `db_errors_total` and `db_saves_total` (stale ... | MAJOR | Server platform |
| PLT-128 | Accounts, tokens, settings and audit rows live in the accounts database (sdk); player ... | MAJOR | Server platform |
| PLT-129 | Servers talk over one broker API (publish, request, subscribe, queue-group serve) with ... | MAJOR | Server platform |
| PLT-130 | The in-process broker joins every server of the all-in-one binary. | MAJOR | Server platform |
| PLT-131 | The socket hub (node with `broker.hub.serve`, on a Unix socket or TCP) carries the broker ... | MAJOR | Server platform |
| PLT-132 | A TCP hub requires a shared secret (32 bytes or more, from `secret_file`): each side ... | MAJOR | Server platform |
| PLT-133 | The NATS backend (`broker.kind = "nats"`, token or credentials file, on by default as a ... | MAJOR | Server platform |
| PLT-134 | Every broker payload is an envelope (sender, trace id, uid, reply status, error) ahead of ... | MAJOR | Server platform |
| PLT-135 | Subjects follow one grammar (global or region scope, any, instance or multi partition ... | MAJOR | Server platform |
| PLT-136 | Internal messages are pinned by lock files (transport, common), so a field is never ... | MAJOR | Server platform |
| PLT-137 | Every server answers `server.ping` with its uptime (`--health` probes it, exit 0 within 2 ... | MAJOR | Server platform |
| PLT-138 | The region clock: an admin offset stored as sdk's `clock/<region>` setting moves every ... | MAJOR | Server platform |
| PLT-139 | multi's uid partitions: a uid maps to its partition by modulo, partition 0 holds region ... | MAJOR | Server platform |
| PLT-140 | One tunnel per gate and game carries every session between them: frames in write order ... | MAJOR | Server platform |
| PLT-141 | Tunnel endpoints: `mem:` in the all-in-one, `unix:`, and `tcp:` over TLS 1.3 pinned to ... | MAJOR | Server platform |
| PLT-142 | The game's listener serves `tunnel.open` (protocol version 3) with single-use 10 s ... | MAJOR | Server platform |
| PLT-143 | The gate's connector shares one negotiation per game, backs off and doubles on failure ... | MAJOR | Server platform |
| PLT-144 | Tunnel frames: a 16-byte header, `SENT_MS` carrying the client head's send time ahead of ... | MAJOR | Server platform |
| PLT-145 | Plugins register handlers, intents, schedules, player hooks and save tags through one ... | MAJOR | Server platform |
| PLT-146 | Responses carry their request's client sequence and the outbox keeps push order across ... | MAJOR | Server platform |
| PLT-147 | Signals settle in push order, events reach every subscriber in registration order, an ... | MAJOR | Server platform |
| PLT-148 | Timers on wall or pausable game clocks fire in deadline order, wait while their clock is ... | MAJOR | Server platform |
| PLT-149 | Each world has a seeded random source (`below`, `range`, `chance`, `pick_weighted`). | MAJOR | Server platform |
| PLT-150 | Players and their objects are ECS entities indexed by uid and guid; a second player with ... | MAJOR | Server platform |
| PLT-151 | Saves are incremental: only changed save tags are snapshotted (a component change ... | MAJOR | Server platform |
| PLT-152 | Restores are atomic and fix up references: guids are remapped whichever tag loads first ... | MAJOR | Server platform |
| PLT-153 | A guest moved into a host's world keeps its own state: world-owner tags stay undecoded ... | MAJOR | Server platform |
| PLT-154 | Leaving hooks run before the extract snapshot; a failed snapshot keeps the player in the ... | MAJOR | Server platform |
| PLT-155 | Only the allowed `bevy_ecs` subset is used (messages, observers and reflection banned by ... | MAJOR | Server platform |
| PLT-263 | Gliding counts the 7.2 client's split glide states (`FLY_IDLE`, `FLY_SLOW`, `FLY_FAST`) ... | MAJOR | Server platform |
| PLT-156 | A wedged world cannot hold the game's shutdown forever (the world wait and the save flush ... | MAJOR | Server platform |
| PLT-157 | Group, block and scene scripts are compiled once from the pack (BOM stripped, `require` ... | MAJOR | Server platform |
| PLT-158 | Scripts run sandboxed: no `io`, `os.execute`, `load`, `string.dump` or `collectgarbage` ... | MAJOR | Server platform |
| PLT-159 | An instruction budget and a memory limit stop runaway scripts (pcall cannot catch a spent ... | MAJOR | Server platform |
| PLT-160 | Condition and action calls run with `context` and `evt` tables and a scoped host; a ... | MAJOR | Server platform |
| PLT-161 | Group scripts are read into typed configs (monsters, NPCs, gadgets, regions, points ... | MAJOR | Server platform |
| PLT-162 | A broken group script fails only that group: the rest of the area loads and the server ... | MAJOR | Server platform |
| PLT-163 | Idle compiled groups are evicted from the cache and re-extracted on next use. | MAJOR | Server platform |
| PLT-164 | The pack carries every 7.2 group, block and scene script and every `Common/` module body. | MAJOR | Server platform |
| PLT-165 | The game reads the pack named by `[resources] path`, a directory or a `.zip` (the root or ... | MAJOR | Server platform |
| PLT-166 | A zip pack is read safely: entry and total size caps, names leaving the pack root ... | MAJOR | Server platform |
| PLT-167 | A broken pack fails the load with every error of the area collected, paths relative to ... | MAJOR | Server platform |
| PLT-168 | `Index/PathHash.json` maps the client's path hashes to pack paths, read only for areas ... | MAJOR | Server platform |
| PLT-169 | The name index (`Index/Names/<LANG>.json`) finds avatars, weapons, items, monsters ... | MAJOR | Server platform |
| PLT-170 | Base stats come from the pack's curves and promote rows: avatar and weapon base props at ... | MAJOR | Server platform |
| PLT-171 | The 7.2 binout ability tables load under the names the pack's 7.2 rename tables give ... | MAJOR | Server platform |
| PLT-172 | `LevelEntity`'s three ability lists read under their 7.2 keys by alias, and the dungeon ... | MAJOR | Server platform |
| PLT-173 | Server-only overlay tables load from the pack's `Server/` folder when present and empty ... | MAJOR | Server platform |
| PLT-264 | Drop overlays: `DropTable`, `DropSubTable`, `DropMaterial` (auto-pick), `ChestDrop` ... | MAJOR | Server platform |
| PLT-265 | Gacha overlays: `GachaPool`, `GachaProbRuleConfig`, `GachaRuleConfig` ... | MAJOR | Server platform |
| PLT-266 | `Server/QuestVideoKey.json` gives a parent quest its video key and AES key text (QST). | MAJOR | Server platform |
| PLT-267 | `Server/BattlePassRewardPlan.json` lands a reward plan on its battle pass schedule (FEA ... | MAJOR | Server platform |
| PLT-268 | Home overlays: `Server/HomeworldGroup/<jsonName>.json` furniture group configs (radius ... | MAJOR | Server platform |
| PLT-269 | `Server/DailyAttendanceConfig.json` overrides the encounter point amounts it names; the ... | MAJOR | Server platform |
| PLT-270 | Daily commission overlays: `Server/DailyTaskPool.json` (the 3.4 pool columns) and ... | MAJOR | Server platform |
| PLT-271 | Activity overlays: `Server/NewActivityCondGroupExcelConfigData.json` ... | MAJOR | Server platform |
| PLT-272 | `Server/ConfigDeathZone.json` death zones (level groups, polygons) (WLD); the live pack ... | MAJOR | Server platform |
| PLT-311 | `Server/ConfigRegionalPlay.json` regional plays (play type, bound scene, ability groups ... | MAJOR | Server platform |
| PLT-273 | Artifact stat weights: `Server/ReliquaryMainStatWeight.json` ... | MAJOR | Server platform |
| PLT-274 | `Server/TowerScheduleOverride.json` pins one Spiral Abyss schedule to a UTC window (DUN). | MAJOR | Server platform |
| PLT-275 | `Server/ViewpointOneoff.json` marks viewpoints one-off by group and config id (WLD). | MAJOR | Server platform |
| PLT-276 | `Server/GadgetController.json` names each gadget's controller script (WLD). | MAJOR | Server platform |
| PLT-277 | `Server/WorldSpawns.json` (fan-made) world spawns by scene and group (WLD). | MAJOR | Server platform |
| PLT-278 | `Server/VisionLevel.json` vision levels (grid widths and ranges) by level name (WLD). | MAJOR | Server platform |
| PLT-279 | Card game overlays: `Server/Gcg/CardLimit.json` copy limits keyed by card id, with ... | MAJOR | Server platform |
| PLT-280 | A home area's load is capped at the 7.2 high limit, not the field named high (HOM). | MAJOR | Server platform |
| PLT-174 | The quest accept overlay (`Server/QuestAccept.json`, rows marked `Curated`, `Inferred` ... | MAJOR | Server platform |
| PLT-175 | The group link default overlay (`Server/GroupLinksBundleDefault.json`) marks a bundle ... | MAJOR | Server platform |
| PLT-176 | The pack build tool turns the extracted 7.2 data into a pack: excel merge, rename and ... | MAJOR | Server platform |
| PLT-177 | The pack build merges overlays from `overlay/` with their provenance and seeds the drop ... | MAJOR | Server platform |
| PLT-178 | The pack tool's `validate` runs as a CI job against the pinned Open Shen revision. | MAJOR | Server platform |
| PLT-281 | A `packs/7.2.0` pack is built and released, passing `the_real_pack_loads_without_errors`. | MAJOR | Server platform |
| PLT-282 | `names/excel/` is seeded for the M1 and M2 tables from evidence: every M1 and M2 key a ... | MAJOR | Server platform |
| PLT-283 | The obfuscated `RandomQuestEntranceExcelConfigData.filterList` keys are named ... | MAJOR | Server platform |
| PLT-284 | `TeamCounterAvatars` needs no overlay: 057 builds the moon phase and Hexenzirkel lists ... | MAJOR | Server platform |
| PLT-285 | `Server/MaterialDelete.json` ships the official 3.4 server's 98 rows (`Extracted`, pack ... | MAJOR | Server platform |
| PLT-309 | The pack tool seeds `DungeonChallengeConfigData`'s ... | MAJOR | Server platform |
| PLT-286 | `Server/ViewpointOneoff.json` is generated in the build. | MAJOR | Server platform |
| PLT-287 | `names/SOURCES.md` exists and carries the name entries server plans asked for, each with ... | MAJOR | Server platform |
| PLT-179 | Card-game-only text strings are extracted from the 7.2 rows (`gcg-text`, the Bun script ... | MAJOR | Server platform |
| PLT-180 | The pack carries the maintainer-supplied map data set, with the overlay tables it seeds ... | MAJOR | Server platform |
| PLT-181 | The pack build's open questions are settled: the `resolvedHashes` and per-language ... | MAJOR | Server platform |
| PLT-182 | `examples/missing_quest_accept.rs` writes the wiki list of main quests whose sub quests ... | MAJOR | Server platform |
| PLT-288 | Activity schedule entries come from the pack (a `Server/ActivitySchedule` table loaded by ... | MAJOR | Server platform |
| PLT-196 | Entity ids pack their category and index (`category << 27 \| index`); the 7.2 serializer ... | MAJOR | Server platform |
| PLT-197 | Permission nodes (`command.give`, wildcards, `-` negation) match and cover as one grammar ... | MAJOR | Server platform |
| PLT-198 | Region time zones from the bundled tz database (or the host's): local days start at 4 ... | MAJOR | Server platform |
| PLT-199 | Shared codes match the protocol and excel data: retcodes, close reasons (`ENET_*`), fight ... | MAJOR | Server platform |
| PLT-217 | Every server binary shares one entry point: `--config <path>` (else `OPEN_SHEN_CONFIG` ... | MAJOR | Server platform |
| PLT-218 | `OPEN_SHEN__SECTION__KEY` environment variables override the TOML file (values parsed as ... | MAJOR | Server platform |
| PLT-219 | Config errors name the dotted path and the bad key; unknown keys are refused; `[server]` ... | MAJOR | Server platform |
| PLT-220 | Logging: `RUST_LOG` or `[logging] level`, one-line text (default), pretty or JSON to ... | MAJOR | Server platform |
| PLT-221 | Every server answers Prometheus `/metrics` (`0.0.0.0:9464` by default, labelled process ... | MAJOR | Server platform |
| PLT-222 | SIGINT or SIGTERM (Ctrl-C on Windows) starts an ordered shutdown; a second one exits at ... | MAJOR | Server platform |
| PLT-223 | sdk and dispatch share one HTTP listener helper that hands every handler the peer address ... | MAJOR | Server platform |
| PLT-224 | The all-in-one `open-shen` binary runs every server whose section is present in one ... | MAJOR | Server platform |
| PLT-225 | Stages start in order, each once the previous answers its ping within 5 s (a game still ... | MAJOR | Server platform |
| PLT-226 | The all-in-one runs multi with the example's `[multi]` services and admin (loopback ... | MAJOR | Server platform |
| PLT-227 | The published `open-shen` crate re-exports the logic crates and servers behind Cargo ... | MAJOR | Server platform |
| PRO-1 | `open-shen-proto-v72` builds from the generated `v72/proto` under base names with 7.2 ... | MAJOR | Server platform |
| PRO-2 | The generator (`scripts/v72`) pairs the 7.2 version dump with base by stripped names and ... | MAJOR | Server platform |
| PRO-3 | A 7.2 cmd id is taken only when the dump's comment and nested enum agree, and an AstaPS ... | MAJOR | Server platform |
| PRO-4 | Hand recoveries enter only through `overrides.json`, each naming its source and, for the ... | MAJOR | Server platform |
| PRO-5 | Masked fields carry the hand-checked masks, and the run fails when a carried v70 mask and ... | MAJOR | Server platform |
| PRO-6 | The shared-type check reports every shared field 7.2 numbers differently, renames of the ... | MAJOR | Server platform |
| PRO-7 | The `v72` manifest entry has entity id shift 27, 27 index bits, `GetPlayerTokenReq` as ... | MAJOR | Server platform |
| PRO-8 | `v72/client_codes.toml` holds 147 7.2-only enum codes (128 activity types, the ... | MAJOR | Server platform |
| PRO-9 | `v72/name_translation.toml` lists the 7.2 obfuscated names with their base names, keyed ... | MAJOR | Server platform |
| PRO-10 | Golden tests pin the 7.2 numbering with hand-built bytes (no recorded traffic, which ... | MAJOR | Server platform |
| PRO-11 | Open-Shen-Protocol's `README.md` credits AstaPS for the numbers taken from it. | MAJOR | Server platform |
| PRO-12 | The base additions for M1 are made by hand under the "Base gaps" rule with the lock ... | MAJOR | Server platform |
| PRO-13 | Every gap an M1 command still has after the generator runs is recovered from the 7.2 ... | MAJOR | Server platform |
| PRO-14 | Each 7.2-only message an M1 plan handles enters base by hand ("Base gaps"). | MAJOR | Server platform |
| PRO-153 | At M4 the messages and fields listed under "Base gaps" for 056, 057 and 068 (the forge ... | MAJOR | Server platform |
| PRO-15 | The protocol in-game checks are all run against the patched 7.2 client, with the unknown ... | MAJOR | Server platform |
| PRO-187 | Session control and server clocks decode on their 7.2 ids: `UnionCmdNotify` (24007) ... | MAJOR | Server platform |
| PRO-146 | Plan 081 lists every client message each component sends, handles or forwards, with its ... | MAJOR | Server platform |
| PRO-147 | The catalogue matches the protocol on main. | MAJOR | Server platform |
| PRO-148 | Every field of the messages the server sends is checked against the 7.2 client's reader ... | MAJOR | Server platform |
| PRO-149 | Shared types the dump has no counterpart for (36 messages, 48 enums, `ProtEntityType` 10 ... | MAJOR | Server platform |

### World: scenes, movement, teleports and map

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-192 | Activating a waypoint (`UnlockTransPointReq`, own world only, a normal point of its ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-193 | Areas unlock once with `SceneAreaUnlockNotify`; the waypoint and area lists ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-194 | Points can be hidden, locked and relocked (quests and `lockpoint`), each list sent as one ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-270 | A group limit unfreezes once per player with `UnfreezeGroupLimitNotify`, only for a ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-195 | The player-core rule behind `unlockmap` (`unlock_all`) opens every point and level 1 area ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-196 | World scenes are unlocked and locked per player (`unlockPlayerWorldScene`, the main world ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-197 | Custom map pins (`MarkMapReq`): add, rename and remove, at most 350, names up to 100 ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-290 | Map pins on a scene whose row sets `isDeleteMapMarkPoint` (7.2 scenes 4, 7, 9 and 74 ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-198 | Map areas (`GetMapAreaReq`): the world owner's states, `MistOpen` rows open from the ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-293 | Map layer groups: the 7.2 client sends `UnlockMapLayerGroupReq` on walking into a layer ... | MAJOR | World: scenes, movement, teleports and map |
| ACC-295 | Map mark tips (`GetMapMarkTipsReq`, sent on every map open), as official 3.4: the answer ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-1 | Login enters the saved scene through the four-step handshake (`EnterSceneReadyReq` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-2 | A fresh account's first entry lands on the scene's born position. | MAJOR | World: scenes, movement, teleports and map |
| WLD-3 | The own avatar and party bar appear before any other entity of the view, at login and on ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-4 | Scene entry done puts the current avatar back on the destination, undoing a stale client ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-5 | The scene init burst sends the scene's tables in official order: world data, scene tags ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-6 | The player's weather goes out at entry done, empty when no weather area holds the avatar. | MAJOR | World: scenes, movement, teleports and map |
| WLD-7 | A relogin within the reconnect hold resumes at the live last valid position, not the last ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-8 | A relogin while an entry is still unfinished replaces that entry and completes; a refused ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-9 | Resume after a dungeon or a home goes back to the big-world spot the player left from; a ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-10 | Entering a scene that spawns on demand (an activity dungeon) works however long the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-11 | `PlayerEnterSceneNotify` names the destination's active scene tags and, for a dungeon ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-12 | A scripted avatar route (`MoveAvatarByPointArray`) starts the player's round trip time ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-13 | Teleporting to a waypoint in the same map or another map (`SceneTransToPointReq`) shows a ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-353 | A teleport is refused while another transfer runs (`IN_TRANSFER`), from inside a dungeon ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-354 | A teleport to a waypoint the world owner has not unlocked is refused ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-355 | A teleport to point 0 lands on the destination scene's born spot. | MAJOR | World: scenes, movement, teleports and map |
| WLD-14 | A same-scene teleport keeps the avatar, weapon and team entity ids and emits no left or ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-15 | Walking up to a locked waypoint unlocks it (`UnlockTransPointReq`): own world only, a far ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-16 | A personal scene jump point (`PersonalSceneJumpReq`) moves the player to its target ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-17 | A guest's arrival in a host's world reloads the host's scene in place (`jump_in_place`) ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-18 | A scene's `may_enter` hook refuses a transfer before it starts, so a room the team may ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-19 | Entering the own home from the teapot uses enter reason `ENTER_HOME`, and leaving it ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-20 | A whole-team death revives the team at the nearest unlocked waypoint (any normal or tower ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-21 | A drowning or abyss death revives at the last valid ground position; a gallery or dungeon ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-22 | The map and its waypoint list open on request (`GetScenePointReq`, `GetSceneAreaReq` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-23 | Each player of a world holds a peer (`EnterScenePeerNotify`): the owner peer 1, guests ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-24 | World and scene player lists (`WorldPlayerInfoNotify`, `ScenePlayerInfoNotify` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-25 | A player leaving a scene or the world takes its avatars, owned entities and team entity ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-26 | A refused scene join leaves nothing behind, and a retry joins once. | MAJOR | World: scenes, movement, teleports and map |
| WLD-27 | A guest's `PostEnterSceneReq` tells the host the guest has arrived ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-28 | A dungeon instance despawns when its last player leaves, and stays while a player is on ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-29 | Each player's position reaches the others every 5 s while two or more are in the world ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-414 | A big world's main scene is the default world's `WorldExcelConfigData` row ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-426 | A play's transfer guard holds a big world scene (official 3.4 `SceneTransferGuardComp`) ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-30 | Switching the current avatar sends the replace disappear and appear under the old entity ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-31 | A party change fields the avatar the client names (kept if still in the party) with one ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-32 | Trial avatars join and leave the field: a solo trial avatar joins a full team as a fifth ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-33 | In co-op the field is cut to each player's share (two avatars each with two players) ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-34 | The scene team update carries `is_in_mp` while a guest is in the world and each avatar's ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-35 | Each field avatar holds its weapon under an entity id reserved with the avatar (the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-36 | A costume change on any owned avatar, on the field or not, sends one costume notify to ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-37 | A team change sends one scene team update with the field's elemental resonance already in ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-38 | A trace effect change on any owned avatar sends one `AvatarChangeTraceEffectNotify` to ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-39 | Every scene allocates entity ids from its own counter, carrying the entity category ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-40 | The scene itself answers to the 7.2 client's scene entity id, so abilities and heals ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-41 | Client-made entities keep the id the 7.2 client gave them; a malformed or colliding ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-42 | Spawning and despawning send one appear or disappear batch per viewer; a failed spawn ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-43 | Scenes spawn on demand with their kind from the scene row (world, room, dungeon, home); a ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-44 | The dungeon entry spawns its scene through the scene row's kind like every other entry. | MAJOR | World: scenes, movement, teleports and map |
| WLD-45 | A scene's dummy points resolve for script transfers in that scene only. | MAJOR | World: scenes, movement, teleports and map |
| WLD-46 | Scene errors answer with the protocol's retcodes. | MAJOR | World: scenes, movement, teleports and map |
| WLD-401 | Every appear carries official 3.4 `Entity::toClient`'s base: the AI open at the born pos ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-356 | 6.5 to 7.0 clients resolve the scene entity, so their abilities and heals hanging off the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-47 | Walking, sprinting, climbing and gliding are accepted and forwarded to the other viewers ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-48 | The last valid position follows only half a second of ground motion and is what relogins ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-49 | Sync transforms and forced positions move entities the sender controls; a forced position ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-50 | `EntityForceSyncReq` moves the current avatar, or a movable entity the sender controls ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-51 | An own avatar falling below the scene's `die_y` or leaving its layout kills the whole ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-52 | The official speed check measures every move by motion state and logs an over-limit move ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-357 | With `[game.world.speed_check] enforce` an over-limit move drags the avatar back ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-359 | The drag-back carries the 7.2 timing fields of `ForceDragAvatarNotify`. | MAJOR | World: scenes, movement, teleports and map |
| WLD-358 | With `[game.world.speed_check] kick` an over-limit player is disconnected, once. | MAJOR | World: scenes, movement, teleports and map |
| WLD-53 | The speed limits read the `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` slots as official 3.4 ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-54 | Leaving a quest's scene range emits once and drops the range, for the quest that watches ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-415 | With `[game.world] check_unexpected_pos` on (off by default, as official), a player ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-55 | Entities appear as the avatar comes in range of their vision level and disappear behind ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-56 | Other players' avatars stay visible across the whole scene while monsters near them come ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-57 | Hidden, owner-only and quest-scoped entities are seen only by those allowed; a quest fact ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-58 | A dense area arrives in one unchunked appear notify without stalling the loading screen. | MAJOR | World: scenes, movement, teleports and map |
| WLD-59 | An appear after a meet carries the other player's background avatars ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-60 | Sight group members (a weapon, a summon) follow their owner in and out of view. | MAJOR | World: scenes, movement, teleports and map |
| WLD-61 | A view reset misses the whole view in one disappear and runs the exit hooks; inactive ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-62 | The vision levels' grid widths and ranges come from the pack's `Server/VisionLevel.json` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-63 | A present but empty vision file, or one whose rows name an unknown level, miss a level or ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-64 | Room scenes (house interiors) use room sight: everything in the player's room is present ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-65 | Room moves the client reports (`EntityMoveRoomNotify`, 7.2 8527) move the entity between ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-66 | A script eye point moves the player's view and load anchor to a point (a camera-led ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-360 | The eye point notify carries its region fields to the 7.2 client. | MAJOR | World: scenes, movement, teleports and map |
| WLD-67 | Players hold group vision type sets: their own set (type 1 by default) united with each ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-361 | Monsters and gadgets of a group with a non-zero `vision_type` show only to players ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-68 | Forbidding region vision keeps region sets out of the player's final set until reverted ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-69 | Each shared entity (monster, gadget) is simulated by one client: owner, nearest viewer at ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-70 | An unheld entity claims its authority before its first appear, so a monster spawned in ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-71 | Scripts can force an entity's authority to a given peer, kept while that player stays in ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-403 | A monster or gadget whose config sets `isForceRefreshAuthotiryToHost` goes to the scene ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-404 | When the holder leaves an entity's view, the remaining viewer with the lowest ping takes ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-405 | A vehicle's authority stays with its driver while the driver seat is filled: no view ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-406 | A client's authority refresh (`RefreshEntityAuthNotify`, 7.2 21859, official ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-72 | Combat invocations (`CombatInvocationsNotify`) are forwarded per official's forward ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-73 | A 7.2 hit's unknown fields echo byte for byte to the other clients. | MAJOR | World: scenes, movement, teleports and map |
| WLD-74 | Entering a world area (`EnterWorldAreaReq`) records the level 1 and 2 area with the city ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-407 | A login's scene entry restores the level 1 area from the spot's polygon (an enterable ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-409 | A level 1 area's 7.2 `teamAbilityGroupList` and avatar group list are held while the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-417 | Team ability zones: while the player stands inside a zone of the optional pack file ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-75 | `[game.world] area_polygon_check` (off by default) refuses an area entry from outside its ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-76 | With the polygon check on, an honest sprint or glide over a border is never refused for ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-77 | The world scene list (`PlayerWorldSceneInfoListNotify`) shows which scenes are unlocked ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-78 | Scene forces (airflows, wind currents) unlock and lock for everyone in the scene at once ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-79 | Weather areas open and close per scene (init once at spawn, none in a room), and the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-80 | The GM `weather` command forces a climate over the player's height area's default for ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-394 | A weather area without `isUseDefault` rolls its climate from its weather template every ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-81 | An ability's weather change (`ChangeEnviroWeather`) wins over the forced and default ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-82 | Scripts enter a player into an open weather area regardless of position ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-83 | With `[game.world] climate_meter` on (on by default; off stops the meter), standing in a ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-362 | Outside every climate area the meter waits out the damping second, then drains and the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-363 | The meter rides in the player props (10035 to 10038) and resumes from its saved value ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-84 | Climate resistance (world-ability's resist sum) scales the meter's rise and fade, and ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-85 | A full trans climate meter (`TransClimate`, `TsurumiMist`) moves the player to the area's ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-86 | Scripts close a climate area or change its type (`CloseClimateArea` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-87 | A quest whose accept condition is the current climate (`QUEST_COND_CUR_CLIMATE`) is ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-88 | The quest exec `MODIFY_CLIMATE_AREA` (scene, climate area, climate type) changes a ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-398 | A weather area whose default climate is 7.2's `CLIMATE_VOLCANO_OUTSIDE` carries the 7.2 ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-423 | The area play panel follows the climate (official `PlayerSceneComp`'s area play type) ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-89 | The world clock runs one game minute per real second, syncs to the clients every 10 s ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-90 | A new world starts at `CONST_VALUE_INIT_GAME_TIME` (07:18 in 7.2) with game time and ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-91 | The clock menu sets the time (`ChangeGameTimeReq`): only the scene owner, at most two ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-92 | The 7.2 wait-until clock (`ClientSetGameTimeReq`) moves the clock to its absolute minute ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-93 | The owner pausing (Paimon menu) stops the world clock alone in the own world; a guest's ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-94 | Scripts skip time forward (`SkipTeyvatTime`), refusing zero, a day or more and a guest ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-402 | A talk that locks game time (`ClientLockGameTimeNotify`, its row's `lockGameTime`) stops ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-95 | A fresh account shows every map layer a fresh official account shows (default scene tags ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-96 | Adding or removing a scene tag notifies the scene and the world (`SceneDataNotify`); a ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-97 | A dungeon's scene tags hold only while the owner is inside a transient dungeon (never ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-98 | Changing a level tag (day and night series) gives way only in its series subgroup ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-99 | A level tag in no series is applied and kept, removing no other level tag. | MAJOR | World: scenes, movement, teleports and map |
| WLD-100 | A script cutscene plays for the scene (`CutSceneBeginNotify`); one with a wait keeps the ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-101 | A waited player jumping in the scene mid-cutscene counts as finished, and the last one ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-102 | A script moves the avatar along a point array (`MoveAvatarByPointArray`): a lead point ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-103 | The avatar faces its route the way official does: each lead and array point carries ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-104 | Both scene-entry pathfinding requests (`PathfindingEnterSceneReq` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-105 | Path queries (`QueryPathReq` for walkers, `ToTheMoonQueryPathReq` for flyers and ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-393 | Both pathfinding services' leave requests (`PathfindingLeaveSceneReq` ... | MAJOR | World: scenes, movement, teleports and map |
| WLD-412 | `ToTheMoonAddObstacleReq` (6159) is answered on `ToTheMoonAddObstacleRsp` (6133) with its ... | MAJOR | World: scenes, movement, teleports and map |
| FEA-174 | Death zones on the world owner: seeded at login from `Server/ConfigDeathZone.json` ... | MAJOR | World: scenes, movement, teleports and map |
| FEA-175 | Walking into a death zone: a 1 s timer walks the scene's common polygons and sends ... | MAJOR | World: scenes, movement, teleports and map |
| FEA-176 | Death zone and regional play scripts: `GetDeathZoneStatus` and `ChangeDeathZone` (a ... | MAJOR | World: scenes, movement, teleports and map |
| FEA-398 | Death zone erosion by level (official `getDeathZoneErosionConfig` ... | MAJOR | World: scenes, movement, teleports and map |
| FEA-317 | Aranara collections, group link bundles and death zones are saved in the ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-24 | The enter-scene sequence (`EnterSceneReadyReq`/`Rsp`, `SceneInitFinishReq`/`Rsp` ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-25 | `PlayerEnterSceneNotify` writes every masked field as the 7.2 client unmasks it ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-26 | The older clients' masked `PlayerEnterSceneNotify` fields (v65 and v66 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-27 | `PlayerEnterSceneInfoNotify` (21761) carries each avatar's ability info at 8 and its ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-28 | `EnterTransPointRegionNotify` (25959) and `ExitTransPointRegionNotify` (3410) carry the ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-29 | `QuestTransmitReq` (8227) carries the quest teleport's point at 11 and quest at 12. | MAJOR | World: scenes, movement, teleports and map |
| PRO-30 | `WorldPlayerReviveReq` (21369, empty) and `WorldPlayerReviveRsp` (22826) carry the ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-31 | The scene-entry pathfinding requests (`PathfindingEnterSceneReq` 2375 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-32 | The path queries decode: `ToTheMoonQueryPathReq` (6111) with the query id at 1, the scene ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-299 | The pathfinding services' leave pairs decode: `PathfindingLeaveSceneReq` (2343) and ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-33 | The scene's own points: `ScenePointUnlockNotify` (9454) carries unhidden points at 7 and ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-34 | `PlayerEyePointStateNotify` (28986) carries the eye point's region and flags. | MAJOR | World: scenes, movement, teleports and map |
| PRO-162 | `ForceDragAvatarNotify` (27804) carries its timing fields: `delta_time_ms` at 8 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-305 | The client's drag-back request `ForceDragBackTransferNotify` decodes on 29057. Behaviour ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-309 | `ForceDragBackTransferNotify` (29057) decodes the twelve members the 7.2 client's writer ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-163 | `EntityMoveRoomNotify` has a 7.2 command (8527: `entity_id` 3, `dest_room_id` 5), so ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-188 | Scene entry replies and the scene and world state notifies decode on their 7.2 ids ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-35 | `SceneEntityAppearNotify` carries the moved `SceneEntityInfo` family numbered for 7.2 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-36 | `SceneEntityAiInfo` carries `is_ai_open` at 11 and `monster_route` at 9, so monsters ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-37 | `MonsterAlertChangeNotify` (1568) carries the monster list, `is_alert` and the avatar's ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-38 | `EvtCreateGadgetNotify` (3100) carries a client-fired gadget's entity id at 7, its owners ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-39 | `SceneEntityDrownReq` (1724) carries the drowning entity at 4, and `SceneEntityDrownRsp` ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-40 | `EntityForceSyncReq` (25153) carries the client-moved entity at 3 and its motion at 10. | MAJOR | World: scenes, movement, teleports and map |
| PRO-41 | `AvatarEnterElementViewNotify` (948) carries Elemental Sight's flag at 8 and the avatar ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-192 | Entity movement, authority and life state decode on their 7.2 ids ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-193 | The pathfinding replies decode on their 7.2 ids: `PathfindingEnterSceneRsp` (2340) ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-42 | The game clock messages decode: `ClientSetGameTimeReq` (792) and `Rsp` (3517) as the 7.2 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-43 | `BeginCameraSceneLookNotify` (7050) maps every field the dump left out (look and follow ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-44 | `ShowTemplateReminderNotify` (23631) carries `is_revoke` at 15 and `is_need_cache` at 12. | MAJOR | World: scenes, movement, teleports and map |
| PRO-45 | `StopReminderNotify` stops a script reminder on the 7.2 client. 4838 (reminder at 14) is ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-198 | The game clock requests, replies and notifies decode on their 7.2 ids ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-199 | Cutscenes and scene locks decode on their 7.2 ids: `CutSceneBeginNotify` (21974) ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-311 | The Paimon menu clock's `GetGameTimeLockedQuestListReq` (23169) is answered by ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-201 | Server announcements and messages decode on their 7.2 ids: `ServerAnnounceNotify` (2228) ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-93 | The map messages decode: `GetMapAreaReq` (29480, empty) with `Rsp` (25820) ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-94 | Investigation and reputation map requests decode: `GetInvestigationMonsterReq` (29386 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-189 | Waypoints and map teleports decode on their 7.2 ids: `UnlockTransPointReq` (20494) ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-190 | Map marks and area unlocks decode on their 7.2 ids: `GetSceneAreaReq` (8758) ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-191 | World areas, weather and player locations decode on their 7.2 ids: `EnterWorldAreaReq` ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-207 | Death zones decode on their 7.2 ids: `DeathZoneInfoNotify` (6911). Behaviour: FEA-174 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-325 | `RegionalPlayInfoNotify` (7103) carries `is_enabled` at 1 and `is_in_region` at 14, and ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-312 | The 7.2 map layer group unlock decodes and answers on its ids: `UnlockMapLayerGroupReq` ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-313 | The 7.2 map layer enter request decodes and answers on its ids: `EnterMapLayerReq` (7526 ... | MAJOR | World: scenes, movement, teleports and map |
| PRO-318 | `MapMarkPoint` carries the 7.2 client's `map_layer_id` at 8 (uint32, the instance's ... | MAJOR | World: scenes, movement, teleports and map |

### World: groups and scripts

| ID | Name | Class | Component |
|---|---|---|---|
| WLD-106 | Groups load around each player's load anchor on the official static load mesh as the ... | MAJOR | World: groups and scripts |
| WLD-107 | A monster's script `vision_level` sizes its load range over its row's level. | MAJOR | World: groups and scripts |
| WLD-108 | `VISION_LEVEL_HALF_REMOTE` gadgets load at their official range: 040's ... | MAJOR | World: groups and scripts |
| WLD-109 | A group refreshes by its `refresh_id` policy (minutes, daily at 04:00 in the configured ... | MAJOR | World: groups and scripts |
| WLD-110 | Load conditions are checked as official: `GROUP_LOAD_SINGLE` groups load only out of ... | MAJOR | World: groups and scripts |
| WLD-111 | A group with a `weathers` list loads only where the climate at its position is listed. | MAJOR | World: groups and scripts |
| WLD-112 | A group loaded only by vision type loads only while a scene player holds that type, and a ... | MAJOR | World: groups and scripts |
| WLD-113 | A region marked `is_trigger_reload_group` reloads the groups around the player on the ... | MAJOR | World: groups and scripts |
| WLD-114 | Dynamic groups load only while registered (by quests, commissions and activities), at the ... | MAJOR | World: groups and scripts |
| WLD-115 | A home world registers no big-world group and keeps the owner's big-world dynamic saves. | MAJOR | World: groups and scripts |
| WLD-116 | Replaceable groups: a group whose replacement loads unloads (once the script made it ... | MAJOR | World: groups and scripts |
| WLD-117 | NPC groups: the scene entry sends one `GroupSuiteNotify` naming every NPC group, a ... | MAJOR | World: groups and scripts |
| WLD-118 | `[game.groups] unlisted_npc_born` (on by default, human answer 2026-11-26) also names, at ... | MAJOR | World: groups and scripts |
| WLD-119 | A despawned scene's groups are saved while their members exist and drop at once. | MAJOR | World: groups and scripts |
| WLD-120 | Script lookups (`find_or_load_group`) load a registered group once, run `GROUP_LOAD` ... | MAJOR | World: groups and scripts |
| WLD-121 | Group scripts load on a startup Lua VM and its forks, with the configured memory and ... | MAJOR | World: groups and scripts |
| WLD-122 | Groups that require a stubbed common Lua module load with every trigger the client ... | MAJOR | World: groups and scripts |
| WLD-123 | `EVENT_GROUP_LOAD` triggers and the official sandbox constant tables (`EventType` ... | MAJOR | World: groups and scripts |
| WLD-124 | A group enters its init suite, and refreshing picks the target, end or random suite as ... | MAJOR | World: groups and scripts |
| WLD-125 | A suite change keeps gadgets shared with the new suite, resets variables except ... | MAJOR | World: groups and scripts |
| WLD-126 | Extra suites add and remove members (members another suite holds stay), kill extra suites ... | MAJOR | World: groups and scripts |
| WLD-127 | `GoBackGroupSuite` returns to the init suite, refusing random or endless groups. | MAJOR | World: groups and scripts |
| WLD-128 | Flow groups load into their init suite disk, swap monsters, gadgets and triggers between ... | MAJOR | World: groups and scripts |
| WLD-129 | A world quest flow refresh enters the asked suite of its group and raises the refresh. | MAJOR | World: groups and scripts |
| WLD-130 | Triggers fire on their event in name order, every condition before the first action, up ... | MAJOR | World: groups and scripts |
| WLD-131 | A `forbid_guest` trigger ignores a co-op guest, and fires for the host. | MAJOR | World: groups and scripts |
| WLD-132 | Default triggers join the table once, only from the script, and leave with the suite that ... | MAJOR | World: groups and scripts |
| WLD-133 | Group events queue and run after the raising action, targeted at a group or the scene in ... | MAJOR | World: groups and scripts |
| WLD-134 | Group variables raise `VARIABLE_CHANGE` with new and old values on every write, an equal ... | MAJOR | World: groups and scripts |
| WLD-135 | Group timers raise `TIMER_EVENT` by name (a second one replaces the first), and ... | MAJOR | World: groups and scripts |
| WLD-136 | Sphere, cubic, cylinder and polygon regions raise one `ENTER_REGION` and one ... | MAJOR | World: groups and scripts |
| WLD-137 | A region's trigger source picks which entities count (avatars by default, any with 0, one ... | MAJOR | World: groups and scripts |
| WLD-138 | Player-controlled entities count in regions on their own category; releasing one inside ... | MAJOR | World: groups and scripts |
| WLD-139 | A region's `vision_type_list` grants its group vision types only while inside, filtered ... | MAJOR | World: groups and scripts |
| WLD-140 | The avatar leaving an eye point's big region clears the eye point at once, even after the ... | MAJOR | World: groups and scripts |
| WLD-141 | Group members spawn in their script room, dropping their dead record; server global ... | MAJOR | World: groups and scripts |
| WLD-142 | Monster tides keep a minimum alive up to a maximum until their total spawned (0 refills ... | MAJOR | World: groups and scripts |
| WLD-143 | Pool monster tides fill scene 3 groups' tagged points from the monster pools, on death or ... | MAJOR | World: groups and scripts |
| WLD-144 | Sub-entities (bullets, fields) a `force_clean_sub_entity` group member creates inherit it ... | MAJOR | World: groups and scripts |
| WLD-145 | `refresh_all_monsters` restores a group's monsters as official: full HP, the first dead ... | MAJOR | World: groups and scripts |
| WLD-146 | A group's state (suite, variables, dead members, one-off records) is saved per block and ... | MAJOR | World: groups and scripts |
| WLD-147 | Only a current-suite monster or gadget stays dead; one-offs keep their record wherever ... | MAJOR | World: groups and scripts |
| WLD-148 | A monster a script creates outside its suites (persistent `CreateMonster`) is saved and ... | MAJOR | World: groups and scripts |
| WLD-149 | Dead groups (`SetGroupDead`) stay dead on the owner's save until recovered; a dungeon ... | MAJOR | World: groups and scripts |
| WLD-150 | Encounter and random task pattern groups spawn from their pattern script near the player ... | MAJOR | World: groups and scripts |
| WLD-151 | `ExecuteGroupTriggerReq` raises `CLIENT_EXECUTE` on a member's group, at most once per 5 ... | MAJOR | World: groups and scripts |
| WLD-152 | `ClientScriptEventNotify` raises `AVATAR_NEAR_PLATFORM` and a routed monster's ... | MAJOR | World: groups and scripts |
| WLD-153 | An ability's `ServerLuaTriggerEvent` raises `EVENT_LUA_NOTIFY` with its source name on ... | MAJOR | World: groups and scripts |
| WLD-154 | An ability's `AbilityLuaCall` runs the captured gadget's controller or the source group's ... | MAJOR | World: groups and scripts |
| WLD-155 | All 465 `ScriptLib` names of the catalogue's four origins (official, a reference, or a ... | MAJOR | World: groups and scripts |
| WLD-156 | An unbound name answers its catalogue fallback and logs once per name; a bad context or ... | MAJOR | World: groups and scripts |
| WLD-157 | Bindings act on the calling trigger's group through the call frame, not the context table. | MAJOR | World: groups and scripts |
| WLD-158 | `ExecuteGroupLua` and `ExecuteActiveGroupLua` run another group's function in the same ... | MAJOR | World: groups and scripts |
| WLD-159 | The post-3.4 name `EnterCurve` is bound to a neutral fallback: -1 for a uid not in the ... | MAJOR | World: groups and scripts |
| WLD-364 | The post-3.4 name `TrySetPlayerEyePoint` acts as its Lua twin in the pack's ... | MAJOR | World: groups and scripts |
| WLD-160 | `StopReminder` is bound and answers official's 0, sending nothing: the 7.2 client's 4838 ... | MAJOR | World: groups and scripts |
| WLD-365 | `SetLimitOptimization` is bound and answers official's -1 for a uid not in the scene ... | MAJOR | World: groups and scripts |
| WLD-161 | The reference-only name `CreateVariable` is bound as Grasscutter and AstaPS do: | MAJOR | World: groups and scripts |
| WLD-366 | The reference-only name `GetVariableValue` is bound as Grasscutter and AstaPS do: | MAJOR | World: groups and scripts |
| WLD-367 | The reference-only name `SetVariableValue` is bound as Grasscutter and AstaPS do: | MAJOR | World: groups and scripts |
| WLD-368 | The reference-only name `GetMonsterID` is bound as Grasscutter and AstaPS do: it answers ... | MAJOR | World: groups and scripts |
| WLD-162 | Group variable calls (own, by group, temp, created, logic state) read and write ... | MAJOR | World: groups and scripts |
| WLD-163 | Suite calls (`AddExtraGroupSuite`, `RemoveExtraGroupSuite`, `GoToGroupSuite` ... | MAJOR | World: groups and scripts |
| WLD-164 | Group timers and time axes (`CreateGroupTimerEvent`, `CancelGroupTimerEvent` ... | MAJOR | World: groups and scripts |
| WLD-165 | Dead groups, registration and trigger queries (`SetGroupDead`, `RecoverDeadGroup` ... | MAJOR | World: groups and scripts |
| WLD-166 | Region calls count the entities of one type in a region (`GetRegionEntityCount`), read a ... | MAJOR | World: groups and scripts |
| WLD-167 | Entity calls kill or remove a member by config id (`KillEntityByConfigId` ... | MAJOR | World: groups and scripts |
| WLD-168 | `ForceRefreshAuthorityByConfigId` and `TryReallocateEntityAuthority` hand a group monster ... | MAJOR | World: groups and scripts |
| WLD-169 | Reminders show to the scene, a radius or listed uids (`ShowReminder` ... | MAJOR | World: groups and scripts |
| WLD-170 | Template reminders show to the scene or listed uids and can be revoked early ... | MAJOR | World: groups and scripts |
| WLD-171 | Common tips (`ShowCommonTipsNotify`, `CloseCommonTipsNotify`), player tips ... | MAJOR | World: groups and scripts |
| WLD-172 | Camera looks at a position or a gadget, delayed or by template (`BeginCameraSceneLook` ... | MAJOR | World: groups and scripts |
| WLD-173 | Scene sounds (`ScenePlaySound`, `ScenePlayerSoundNotify`), environment effects ... | MAJOR | World: groups and scripts |
| WLD-174 | `SendServerMessageByLuaKey` shows its server message. | MAJOR | World: groups and scripts |
| WLD-175 | Scene queries: scene uid list (`GetSceneUidList`), owner uid (`GetSceneOwnerUid`), game ... | MAJOR | World: groups and scripts |
| WLD-176 | Weather calls open and close weather areas (`SetWeatherAreaState`), enter one ... | MAJOR | World: groups and scripts |
| WLD-177 | `SkipTeyvatTime` moves the clock forward for the scene (the clock rules: WLD-94). | MAJOR | World: groups and scripts |
| WLD-178 | Scene tag calls add, remove and check scene tags in the owner's world (`AddSceneTag` ... | MAJOR | World: groups and scripts |
| WLD-179 | Level tag calls change to a target level tag with official's per-series cooldown and ... | MAJOR | World: groups and scripts |
| WLD-180 | Cutscene calls (`PlayCutScene`, `PlayCutSceneWithParam`) play a cutscene for the scene ... | MAJOR | World: groups and scripts |
| WLD-181 | `LockForce` and `UnlockForce` move the owner's forces in a player scene and the instance ... | MAJOR | World: groups and scripts |
| WLD-182 | Scene point calls hide, unhide, unlock and lock (portals only) the owner's scene points ... | MAJOR | World: groups and scripts |
| WLD-183 | Avatar route calls move the avatar along a point array, with or without a template ... | MAJOR | World: groups and scripts |
| WLD-184 | Eye point and group vision calls (`SetPlayerEyePoint`, `SetPlayerEyePointStream` ... | MAJOR | World: groups and scripts |
| WLD-185 | Player transfer calls (`TransPlayerToPos`, `MovePlayerToPos`) spread the players around a ... | MAJOR | World: groups and scripts |
| WLD-186 | Player queries and marks: item count (`GetPlayerItemNum`), transmittable ... | MAJOR | World: groups and scripts |
| WLD-187 | Co-op getters: uid and entity ids both ways (`GetUidByAvatarEntityId` ... | MAJOR | World: groups and scripts |
| WLD-188 | Gadget chain levels (`GetChainLevel`, `SetChainLevel`) read and raise a player's chain ... | MAJOR | World: groups and scripts |
| WLD-369 | The chain level change event reaches only the groups whose condition names the chain, as ... | MAJOR | World: groups and scripts |
| WLD-189 | The 16 challenge calls drive group challenges: `ActiveChallenge`, `StartChallenge` ... | MAJOR | World: groups and scripts |
| WLD-190 | Gadget state calls set and read a gadget's state in the own or a named group ... | MAJOR | World: groups and scripts |
| WLD-191 | Gadget create calls (`CreateGadget`, `CreateGadgetByConfigIdByPos` ... | MAJOR | World: groups and scripts |
| WLD-192 | Worktop and interact calls set and remove worktop options by group or on the event source ... | MAJOR | World: groups and scripts |
| WLD-193 | `SetGadgetTalkByConfigId` changes a gadget's talk in a named group. | MAJOR | World: groups and scripts |
| WLD-194 | Gadget getters: config ids (`GetGadgetConfigId`), NPC config ids (`GetNpcConfigId`) ... | MAJOR | World: groups and scripts |
| WLD-195 | Gadget controllers run on a fresh chunk of their `Gadget/<controller>.lua` ... | MAJOR | World: groups and scripts |
| WLD-196 | Elemental monuments light only on their own element (their `OnBeHurt` controller), and a ... | MAJOR | World: groups and scripts |
| WLD-197 | Context gadget calls in a controller: config and entity id (`GetContextGadgetConfigId` ... | MAJOR | World: groups and scripts |
| WLD-198 | HP calls set and read a gadget's or monster's HP (`SetGadgetHp`, `SetMonsterHp` ... | MAJOR | World: groups and scripts |
| WLD-199 | Platform calls start, stop and re-route the own group's platform (`StartPlatform` ... | MAJOR | World: groups and scripts |
| WLD-200 | `SwitchSceneEnvAnimal` turns the scene's env animal spawner on, off, or off and clears ... | MAJOR | World: groups and scripts |
| WLD-201 | `CreateVehicle` gives a player in the scene a vehicle. | MAJOR | World: groups and scripts |
| WLD-202 | Gadget plays run a crucible-style play on a gadget (`StartGadgetPlay`, `StopGadgetPlay` ... | MAJOR | World: groups and scripts |
| WLD-203 | `GetGatherConfigIdList` lists a group's gather points (trees, ginseng, element flora). | MAJOR | World: groups and scripts |
| WLD-204 | `CreateMonster` and its by-position, born-type and global-value forms ... | MAJOR | World: groups and scripts |
| WLD-205 | `CreateMonsterFaceAvatar` places each monster 5 to 10 m in front of the entity, turned to ... | MAJOR | World: groups and scripts |
| WLD-206 | Monster counts and getters (`GetGroupMonsterCount`, `GetGroupMonsterCountByGroupId` ... | MAJOR | World: groups and scripts |
| WLD-207 | `SetMonsterBattleByGroup` turns a group's listed monsters to fight at once ... | MAJOR | World: groups and scripts |
| WLD-208 | Monster tide calls start, pause, continue, end and kill a group's tide ... | MAJOR | World: groups and scripts |
| PRO-197 | Group suites, unloads and client script events decode on their 7.2 ids ... | MAJOR | World: groups and scripts |
| PRO-200 | Script-driven client tips, guides, sounds and effects decode on their 7.2 ids ... | MAJOR | World: groups and scripts |
| PRO-101 | The client group trigger decodes: `ExecuteGroupTriggerReq` (28215) answered by ... | MAJOR | World: groups and scripts |

### World: gadgets, monsters and NPCs

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-199 | Gadget chain levels are seeded at login from the chain table, clamped to their max, sent ... | MAJOR | World: gadgets, monsters and NPCs |
| ACC-200 | Chain items (`ADD_GADGET_CHAIN_LEVEL`) raise a gadget chain level and the interact buff ... | MAJOR | World: gadgets, monsters and NPCs |
| ACC-271 | A guest entering the world gets the owner's chain levels ... | MAJOR | World: gadgets, monsters and NPCs |
| ACC-201 | Hitting a tree remembers it, drops wood by its chance after the cooldown (least recently ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-209 | Group gadgets appear in their script state with their gadget info as the player ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-210 | A script gadget whose prop row has no curve at its level (world level 0) is refused, as ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-211 | A group script killing a gadget removes it at once; a gadget without HP dies without a ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-212 | Gadget state changes go to the viewers (`GadgetStateNotify`) and raise ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-213 | An ability's `ChangeGadgetState` switches a gadget's state for every player. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-214 | A gadget's talk state picks the talk it offers, saved and changed by script ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-215 | Gear gadgets keep start and stop values clamped to their maxima (`EntityPropNotify` on a ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-216 | A bramble-wrapped chest offers no interact prompt; other gadgets with an empty ability ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-370 | Burning the brambles off a bramble-wrapped chest makes it openable: its `GrassMaterial` ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-217 | Interactions (`GadgetInteractReq`) check visibility and distance ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-218 | The distance check reads the default distance and the log interval from the ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-219 | A quest gadget dies when used and drives its quest's `INTERACT_GADGET`. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-220 | Post-3.4 gadget types carry the 7.2 client's entity type codes (`UgcSpecialGadget` 73 to ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-221 | Gadget spawns carry their config's initial entity tags (`entityTags.initTags`). | MAJOR | World: gadgets, monsters and NPCs |
| WLD-410 | Projector gadgets (`ProjectorOptionReq` 1140, answered on 6901 with the op and entity ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-427 | A `UIInteractGadget`'s menu option (`GadgetInteractReq.ui_interact_id`) raises ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-244 | Gather points spawn as their gather row's gadget (berries on bushes, apples on trees) ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-416 | Picking a gather point also gives one of each of its gather row's extra items ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-245 | A gather row's interact flags (init disabled) and a forbid-guest point refuse as official. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-246 | Picked plants respawn after `respawn_after`, also at group load when due; picked ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-247 | Gather points respawn by their save type (interval or day begin) as official: `OWN` 48 h ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-248 | Picking an Anemoculus or Geoculus plays its pickup, gives its item and stays gone after a ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-249 | Breaking a wooden crate or an ore vein kills it through its HP: it disappears and its ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-250 | Ore veins and other subfield sources drop their subfield items (iron chunks, crystals) up ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-251 | Hitting a tree (`HitTreeNotify`) drops one wood log of its type into the bag, at most ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-252 | World drops (chest and monster loot) land as owner-only trifles inside the official ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-253 | Walking over a trifle picks it into the bag with no distance check; drops left lying ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-254 | The `autoEnterBag` flag comes from official data; `MAX_SPLIT_COUNT` is the 7.2 behaviour ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-255 | Elemental skills that make particles drop `ceil(baseEnergy * ratio / per_ball)` balls per ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-256 | Picking an energy particle fills the on-field avatar's burst more than the off-field ones ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-257 | Natlan phlogiston balls drop from drilled rock piles and Hookwalker fireballs. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-258 | Client-announced gadgets (arrows, bullets, fields from `EvtCreateGadgetNotify`) spawn ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-371 | A client gadget a monster fires in a room scene lands in its room and lives by its owner ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-259 | Client gadget ids must carry the sender version's client mark. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-260 | Hits from a client gadget count for its owner: a hilichurl arrow takes the avatar's HP ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-261 | Client gadgets with HP get fight props at their `levelOption` level, so monster-made ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-262 | A by-owner gadget's owner leaving the scene tells the scene once ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-263 | The rest of official client gadget handling: a `sight_group_with_owner` gadget joins its ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-264 | Ability gadgets (`CreateGadget` by server, `CreateMovingPlatform`, `KillServerGadget` ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-265 | The rest of the ability gadget actions: `Summon`, `FieldEntityCountChangeMixin` ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-266 | `KillSelf` kills a creature through its HP, at once or after its duration, then removes ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-422 | A `KillSelf` with `banDrop` kills without any die drop: the monster rolls neither its ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-267 | Monster equip parts: a shield or weapon dropped or thrown leaves the monster's info, and ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-268 | Each field avatar holds a hidden weapon entity (its id reserved with the avatar, WLD-35) ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-269 | A weapon change spawns a new weapon entity id, and weapons get their props and full HP at ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-395 | A field weapon holds its gadget config's abilities, and each scene entry's enter info and ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-270 | Monster weapons follow their monster's authority. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-271 | Moving platforms follow their scene route as official `PlatformComp` (velocity per leg ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-272 | Reaching route points raises `PLATFORM_REACH_POINT` and `PLATFORM_ARRIVAL` to the group ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-273 | A one-way platform stays started at its last point without a `reachStop`, as official. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-274 | Platforms start on first sight or wait for a script start; start, stop and route changes ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-275 | Point array platforms follow their array points (timed by pace or turn), turning as they ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-276 | Route rotation: `ROT_ANGLE` and `ROT_ROUND` routes turn the gadget as official, and a ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-277 | A restored `ROT_ROUND` platform spawns turned to its saved point. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-278 | Persistent platforms save their route index and run state: a seelie that stopped waits at ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-279 | Ability platforms (`CreateMovingPlatform`, Albedo's Solar Isotoma) report their offset ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-280 | Worktops offer the script's `init_options` and script-set options; picking one ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-281 | A guest may operate a worktop only when its script allows it. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-282 | Worktop options are saved only for a persistent gadget whose config is persistent. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-283 | Persistent gadgets, chests and platforms are saved per group and applied once to their ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-284 | Catching a butterfly or firefly (gadget env animal) gives its gather items and it leaves ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-285 | Catching a monster env animal (lizard, crab) gives its items, records it dead without a ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-286 | The scene env animal spawner places weighted animals (butterflies, crabs) 5 to 40 m from ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-287 | Scripts switch the spawner on, off, or off with the animals cleared (checked in-game ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-288 | Env animals escape on a weather change, fireworms blink, and the zone counts are saved. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-291 | Summoning a Waverider at an unlocked Waverider waypoint (`CreateVehicleReq`) spawns it ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-292 | Boarding and leaving a vehicle (`VehicleInteractReq`) seats the driver for the whole ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-293 | A rider logging out or leaving gets off first (avatar guid intact), a guest's vehicles go ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-424 | Getting off a vehicle puts back the last valid place the rider had on boarding (official ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-400 | A rider moves with its vehicle: each applied vehicle move carries every seated rider's ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-421 | A vehicle move in `MOTION_DESTROY_VEHICLE` kills the vehicle through its HP ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-294 | Vehicle create and enter distance and cooldown checks, and the exit on a far teleport. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-295 | Vehicle team buffs, stamina use on vehicles, the killed event and the vehicle locations ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-399 | The world owner's vehicles leave with the owner's save and come back where they were ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-298 | Group monsters appear in their script pose with their weapons as the player approaches ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-372 | Group monsters spawn with their AI open, so they notice the avatar and attack. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-373 | Group monsters carry their script and row affixes (an elite's shield and affix effects). | MAJOR | World: gadgets, monsters and NPCs |
| WLD-374 | Spawning a group monster raises `ANY_MONSTER_LIVE` (`param2` 1 for script and tide ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-299 | Named monsters take their type title and a name of their special name lab (a nonzero ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-300 | A script-raised elite (the Eye of the Storm near the ruins) shows its named top bar. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-301 | Big-world group monsters spawn at the world-level-adjusted level (world level 0 keeps the ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-375 | A group's revise level (a commission's adventure rank band) is added to the script level ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-376 | Dungeon group monsters keep their script level, plus a dungeon's or tower's scene revise ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-377 | A group whose block ignores the world level keeps its script level plus its revise level. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-378 | A dungeon with a created world level (a dynamic-level dungeon) spawns its group monsters ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-302 | The adjusted level caps at the highest monster curve level, and client gadgets with ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-303 | In co-op, living big-world group monsters rescale to the player count on every join and ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-304 | Summons alive by their owner leave the scene with it. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-305 | Monster spawns carry their config's initial entity tags. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-306 | Monster and equip part weapons get their props and HP at spawn (avatar weapons: WLD-269). | MAJOR | World: gadgets, monsters and NPCs |
| WLD-396 | Monster and equip part weapons hold their gadget config's abilities from spawn (official ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-307 | A monster's first alert (from its authority client's `MonsterAlertChangeNotify`, or any ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-308 | A player stays in combat while a monster is alert to any of its avatars (for stamina) ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-309 | Engaged players (credited with drops and kills) are the owners of alerted avatars and the ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-310 | Alerts are ignored for a monster whose AI config is missing or friendly ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-311 | A killed monster plays its death animation and disappears with its weapons, in official ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-312 | A script or command kill takes a monster with HP to zero through the death pipeline. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-313 | Killed camp monsters stay dead until their group's refresh (a camp's locked chest ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-314 | A challenge counts a kill before the monster leaves. | MAJOR | World: gadgets, monsters and NPCs |
| WLD-315 | Killing a monster drops its loot around where it died for each drop owner (engaged ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-316 | A boss killed by its hate list reports `BossKilledByHate` with its engaged players and ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-317 | Summons alive by their owner die with it; a group member that leaves the scene with its ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-318 | The rest of official `Monster::onDie`: a monster whose excel row names a `serverScript` ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-319 | HP thresholds drop their energy particles once per monster as its HP crosses them (saved ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-320 | Killing a monster whose ability carries `ServerFinishWatcherMixin` steps the achievement ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-408 | A group monster's or gadget's script `guest_ban_drop` keeps co-op guests out of the drops ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-411 | A poly drop monster (its type's relationship row sets `is_poly_drop`: the Sumeru fungi ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-425 | A dying monster also drops what the scene owner's opening activities add for it (official ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-321 | A script gives a monster a point array route (`SetPlatformPointArray` on a monster, the ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-322 | A group's NPCs stand where the group places them, with their names, in the room the room ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-323 | Quest groups spawn their NPCs visible to everyone, as official groups do (no ... | MAJOR | World: gadgets, monsters and NPCs |
| WLD-324 | With `[game.world] world_spawns` on (off by default), a block the pack has no script for ... | MAJOR | World: gadgets, monsters and NPCs |
| PRO-304 | `SceneEntityInfo` carries the 7.2 int motion `interpolate_move_info` at 25 (entity id 1 ... | MAJOR | World: gadgets, monsters and NPCs |
| PRO-194 | Gadget state, worktops and gadget rewards decode on their 7.2 ids: `GadgetStateNotify` ... | MAJOR | World: gadgets, monsters and NPCs |
| PRO-195 | Vehicles decode on their 7.2 ids: `CreateVehicleReq` (24169), `CreateVehicleRsp` (8641) ... | MAJOR | World: gadgets, monsters and NPCs |
| PRO-196 | Platforms, monster routes and forced alerts decode on their 7.2 ids ... | MAJOR | World: gadgets, monsters and NPCs |

### World play: galleries and seal battles

| ID | Name | Class | Component |
|---|---|---|---|
| WLD-325 | A script starts a gallery for every scene player of its scene, or for a uid set of at ... | MAJOR | World play: galleries and seal battles |
| WLD-326 | A gallery stops on its duration (time up), by script (`StopGallery` ... | MAJOR | World play: galleries and seal battles |
| WLD-379 | The stop notify tells the 7.2 client why a gallery stopped, so a time up does not read as ... | MAJOR | World play: galleries and seal battles |
| WLD-327 | The in-UI exit button interrupts a single-player gallery (`InterruptGalleryReq`), refused ... | MAJOR | World play: galleries and seal battles |
| WLD-380 | `GetAllSceneGalleryInfoReq` lists the requester's running galleries. | MAJOR | World play: galleries and seal battles |
| WLD-328 | Gallery progress scores move through their stage thresholds (no-degrade kept), reported ... | MAJOR | World play: galleries and seal battles |
| WLD-329 | A gallery's revive point (`SetGalleryRevivePoint`) overrides the team revive while it ... | MAJOR | World play: galleries and seal battles |
| WLD-330 | `BackRebornGalleryReq` (7.2 2858) sends the player back to the running gallery's revive ... | MAJOR | World play: galleries and seal battles |
| WLD-331 | A gallery's ability groups go on its players at the start and come off at the stop or on ... | MAJOR | World play: galleries and seal battles |
| WLD-332 | Every 7.2 gallery type maps to a kind; a type with no module runs on the base and warns ... | MAJOR | World play: galleries and seal battles |
| WLD-333 | Home galleries start for the given players with the given owner, refused outside a home ... | MAJOR | World play: galleries and seal battles |
| WLD-334 | A quest-started gallery shows its target marker and distance (the client draws it for a ... | MAJOR | World play: galleries and seal battles |
| WLD-418 | A co-op gallery start prepares first when its row asks (`isEnableMpPrepare`, official ... | MAJOR | World play: galleries and seal battles |
| WLD-345 | A script inits a multistage play (`InitSceneMultistagePlay`), starts and ends its stages ... | MAJOR | World play: galleries and seal battles |
| WLD-419 | A group a live multistage play is keyed under stays loaded when the player walks out of ... | MAJOR | World play: galleries and seal battles |
| WLD-350 | A seal battle (`StartSealBattle` on a seal of the group) shows its ring, count and timer ... | MAJOR | World play: galleries and seal battles |
| WLD-390 | A keep-alive seal gains only while the player stays inside its ring, and fails once it ... | MAJOR | World play: galleries and seal battles |
| WLD-391 | A seal battle is lost when its time runs out, the first second nobody stands inside a ... | MAJOR | World play: galleries and seal battles |
| WLD-392 | A team wipe of a starter alone in the scene loses the seal battle (official ... | MAJOR | World play: galleries and seal battles |
| WLD-351 | Energy charge seals (official `SealEnergyChargeBattle`): each kill of the seal's monster ... | MAJOR | World play: galleries and seal battles |
| PRO-102 | Seal battles decode: `SealBattleBeginNotify` (7320, max 2, radius 6) and ... | MAJOR | World play: galleries and seal battles |
| PRO-250 | Seal battles end and multistage plays decode on their 7.2 ids: `SealBattleEndNotify` ... | MAJOR | World play: galleries and seal battles |
| PRO-275 | The rest of the gallery messages decode on their 7.2 ids: `InterruptGalleryRsp` (22393) ... | MAJOR | World play: galleries and seal battles |

### Avatars and team

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-126 | A new character arrives at level 1 with its skill depot and its initial weapon worn ... | MAJOR | Avatars and team |
| ACC-127 | A duplicate character turns into the items of its official card change row ... | MAJOR | Avatars and team |
| ACC-128 | A character card item (`ITEM_USE_GAIN_AVATAR`) grants its character at the card's initial ... | MAJOR | Avatars and team |
| ACC-129 | The new character card shows the level and ascension the card grants. | MAJOR | Avatars and team |
| ACC-130 | The roster loads with its avatars, depots and items rebuilt; avatars the pack lacks are ... | MAJOR | Avatars and team |
| ACC-142 | Base stats from level and ascension rows, weapon base, sub stat and refinement affix ... | MAJOR | Avatars and team |
| ACC-143 | Talents, passives and each skill's proud skill feed the talent source in official ... | MAJOR | Avatars and team |
| ACC-144 | Max energy is the energy skill's cost under its element; special energy bursts (Mavuika ... | MAJOR | Avatars and team |
| ACC-145 | `AvatarInfo` carries the level props, fight props, life state, skill levels, passives ... | MAJOR | Avatars and team |
| ACC-146 | Skill cooldowns ride with the avatar: those still cooling are sent when it joins a field ... | MAJOR | Avatars and team |
| ACC-147 | Combat force (official `calcAvatarCombatForce` and the comparison factor) weighs a trial ... | MAJOR | Avatars and team |
| ACC-287 | The avatar burst ends with the 7.2-only `AvatarPriorityListNotify` (27330), both avatar ... | MAJOR | Avatars and team |
| ACC-296 | Marking a character as focused (`FocusAvatarReq` 618, answered on 7543): a formal avatar ... | MAJOR | Avatars and team |
| ACC-297 | A character's animation hash (`AvatarChangeAnimHashReq` 26420, answered on 22911): any of ... | MAJOR | Avatars and team |
| ACC-148 | A quest that changes the traveler's element moves the current avatar to the depot whose ... | MAJOR | Avatars and team |
| ACC-149 | Resonating with another element at a Statue of The Seven (`AvatarChangeElementTypeReq` ... | MAJOR | Avatars and team |
| ACC-150 | The traveler's Pyro, Hydro and Cryo depots grant their element's abilities. | MAJOR | Avatars and team |
| ACC-151 | Outfits are owned: a costume item unlocks its costume (`AvatarGainCostumeNotify` and its ... | MAJOR | Avatars and team |
| ACC-265 | Wearing an outfit (`AvatarChangeCostumeReq`): an owned one on its own avatar (0 is the ... | MAJOR | Avatars and team |
| ACC-152 | An outfit change keeps the avatar's running skill cooldowns (`AvatarSkillInfoNotify` ... | MAJOR | Avatars and team |
| ACC-153 | An outfit change on an avatar off the field reaches the client ... | MAJOR | Avatars and team |
| ACC-154 | Wind gliders: a glider item gains its glider (`AvatarGainFlycloakNotify`), the default ... | MAJOR | Avatars and team |
| ACC-285 | A platform-exclusive glider is refused (169) and taken off at login on another platform ... | MAJOR | Avatars and team |
| ACC-155 | Weapon skins are owned: a skin item unlocks its skins, with `AvatarWeaponSkinDataNotify` ... | MAJOR | Avatars and team |
| ACC-266 | Wearing a weapon skin (`AvatarChangeWeaponSkinReq`): an owned skin on avatars of its ... | MAJOR | Avatars and team |
| ACC-156 | Wearing a weapon skin refreshes the field model at once, and skin expiry, timestamp and ... | MAJOR | Avatars and team |
| ACC-157 | Trace effects: unlocking one adds it to the wardrobe (`AvatarGainTraceEffectNotify`) ... | MAJOR | Avatars and team |
| ACC-158 | Photograph poses unlock through their items and friendship condition ... | MAJOR | Avatars and team |
| ACC-159 | Friendship exp levels the active team but the travelers on the 7.2 table (one ... | MAJOR | Avatars and team |
| ACC-160 | The friendship level 10 reward (`AvatarFetterLevelRewardReq`, the 7.2 claim names no ... | MAJOR | Avatars and team |
| ACC-161 | Friendship entries refresh on quest, point and ascension changes: a finished quest or ... | MAJOR | Avatars and team |
| ACC-169 | A quest's trial character joins the team and leads it (`AvatarAddNotify`, the temp team) ... | MAJOR | Avatars and team |
| ACC-170 | The player can switch between a trial character and the team; trial gear stays out of the ... | MAJOR | Avatars and team |
| ACC-171 | A quest trial character survives a relog while its granting quest runs, rebuilt with ... | MAJOR | Avatars and team |
| ACC-172 | A trial character's weapon, artifacts, talents and skill levels are its official loadout. | MAJOR | Avatars and team |
| ACC-173 | Mirror characters copy a source's current depot, stats, extra props and gear (outside the ... | MAJOR | Avatars and team |
| ACC-174 | A quest rename of a character is stored and shown (the trimmed name ... | MAJOR | Avatars and team |
| ACC-175 | Renaming a character with an item (`ItemRenameAvatarReq`), with its audit and reset. | MAJOR | Avatars and team |
| ACC-176 | The character screen's recommendation requests (`GetAvatarRecommendationReq` ... | MAJOR | Avatars and team |
| ACC-177 | Recommendations show real skill orders, artifact stats and sets, and weapons. | MAJOR | Avatars and team |
| ACC-178 | A first login has four teams with the traveler in team one, on the field; the selected ... | MAJOR | Avatars and team |
| ACC-179 | Setting up a team (`SetUpAvatarTeamReq`) after official `checkIsInSafeStateForChangeTeam` ... | MAJOR | Avatars and team |
| ACC-180 | Choosing a team (`ChooseCurAvatarTeamReq`) fields its first living avatar and is kept ... | MAJOR | Avatars and team |
| ACC-181 | Switching the field avatar (`ChangeAvatarReq`) follows the 7.2 switch cooldown; an avatar ... | MAJOR | Avatars and team |
| ACC-182 | Backup teams (the 7.2 custom teams, `AddBackupAvatarTeamReq` and ... | MAJOR | Avatars and team |
| ACC-183 | Renaming a team (`ChangeTeamNameReq`): trimmed, refused past 16 characters in the ... | MAJOR | Avatars and team |
| ACC-184 | The team notifies (`AvatarTeamUpdateNotify`, `AvatarTeamAllDataNotify`, the team fields ... | MAJOR | Avatars and team |
| ACC-185 | Co-op team share: see MP-22. | MAJOR | Avatars and team |
| ACC-186 | A trial character granted in co-op joins the player's share and leads it; a quest lock ... | MAJOR | Avatars and team |
| ACC-187 | A quest step can lock the team (official `lockTeamAvatarByQuest`: each listed id's formal ... | MAJOR | Avatars and team |
| ACC-188 | A scene whose row lists specified avatars fields the owned ones alone (the traveler in a ... | MAJOR | Avatars and team |
| ACC-189 | A scene team set by a script or play fields exactly its avatars (trials included), with a ... | MAJOR | Avatars and team |
| ACC-190 | Elemental resonance: the official resonances of a full field team (two of one element ... | MAJOR | Avatars and team |
| ACC-298 | Team passives: a passive marked for the team (official `isTeamTalent` ... | MAJOR | Avatars and team |
| ACC-191 | The team counters for the moon phase and Hexenzirkel avatars reach the client. | MAJOR | Avatars and team |
| PRO-52 | The party messages decode: `SetUpAvatarTeamReq` with its masked team id ... | MAJOR | Avatars and team |
| PRO-53 | Avatar levelling decodes: `AvatarUpgradeReq` (25279) with the books as `item_param_list` ... | MAJOR | Avatars and team |
| PRO-54 | Talents and constellations decode: `AvatarSkillUpgradeReq` (5959, skill 9, old level 6 ... | MAJOR | Avatars and team |
| PRO-55 | `AvatarInfo.skill_map` sits at 10 with each skill's `pass_cd_time` at 1 ... | MAJOR | Avatars and team |
| PRO-56 | Cosmetics decode: `AvatarDataNotify.owned_trails_list` at 14 ... | MAJOR | Avatars and team |
| PRO-57 | `AvatarExtraLevelUpgradeReq` (3595, from level 7, guid 12) and `Rsp` (5936, levels 8 and ... | MAJOR | Avatars and team |
| PRO-58 | The character screen's recommendation requests decode: `GetAvatarRecommendationReq` ... | MAJOR | Avatars and team |
| PRO-59 | Expeditions decode: `AvatarExpeditionAllDataReq` (8434), `AvatarExpeditionCallBackReq` ... | MAJOR | Avatars and team |
| PRO-60 | `AddNoGachaAvatarCardNotify` (8119) carries the granted card's `initial_level` and ... | MAJOR | Avatars and team |
| PRO-208 | The rest of the team messages decode on their 7.2 ids: `SetUpAvatarTeamRsp` (4254) ... | MAJOR | Avatars and team |
| PRO-209 | The avatar roster decodes on their 7.2 ids: `AvatarAddNotify` (3231), `AvatarDelNotify` ... | MAJOR | Avatars and team |
| PRO-210 | Outfits, weapon skins and trails decode on their 7.2 ids: `AvatarChangeCostumeReq` ... | MAJOR | Avatars and team |
| PRO-211 | Friendship decodes on their 7.2 ids: `AvatarFetterDataNotify` (7234) ... | MAJOR | Avatars and team |

### Combat, reactions, death and revive

| ID | Name | Class | Component |
|---|---|---|---|
| CMB-1 | Each creature's fight props are the sum of its `PropSources` (base, equip, talent, extra ... | MAJOR | Combat, reactions, death and revive |
| CMB-2 | A max HP change keeps the HP fraction; a living creature never drops below 1 HP from a ... | MAJOR | Combat, reactions, death and revive |
| CMB-3 | An avatar's first sum sends `AvatarFightPropNotify` with the full appear map (the ability ... | MAJOR | Combat, reactions, death and revive |
| CMB-120 | Later fight prop changes send only the diff, as official `notifyDiffProp` ... | MAJOR | Combat, reactions, death and revive |
| CMB-4 | A new avatar starts alive at full HP; a saved one restores its HP (clamped to the new ... | MAJOR | Combat, reactions, death and revive |
| CMB-5 | Monsters get curve-scaled base props at their level, the config's `isInvincible` and ... | MAJOR | Combat, reactions, death and revive |
| CMB-6 | Monsters rescale for co-op: the `EntityMultiPlayerExcelConfigData` percent column (every ... | MAJOR | Combat, reactions, death and revive |
| CMB-7 | Gadgets get props as official `Gadget::assignProp`: the prop row's curve-scaled bases ... | MAJOR | Combat, reactions, death and revive |
| CMB-8 | Appear infos carry live fight props and life state: an avatar or monster keeps its life ... | MAJOR | Combat, reactions, death and revive |
| CMB-9 | Ability modifier properties sum into the `PropSource::Ability` layer (limited entries ... | MAJOR | Combat, reactions, death and revive |
| CMB-10 | Ability props reach world-combat: the mute and rock ratio props feed the damage recompute ... | MAJOR | Combat, reactions, death and revive |
| CMB-11 | Avatar combat state is saved per avatar (HP, energy or special gauge, life, HP debt ... | MAJOR | Combat, reactions, death and revive |
| CMB-12 | HP changes carry the client's `ChangeHpReason`: damage never below 0, heals never above ... | MAJOR | Combat, reactions, death and revive |
| CMB-174 | An ability heal (`HealHP`, debt repayment included), each `ReviveDeadAvatar` revive, a ... | MAJOR | Combat, reactions, death and revive |
| CMB-13 | Limbo holds a creature at its HP threshold ratio and never below 1 HP; kill-self, summon ... | MAJOR | Combat, reactions, death and revive |
| CMB-14 | Ability states (`Invincible`, `LockHP`, `NoHeal`, `Limbo`) are counted piles that set ... | MAJOR | Combat, reactions, death and revive |
| CMB-15 | A state's first source and start time are kept; when a timed state ends, its source's ... | MAJOR | Combat, reactions, death and revive |
| CMB-16 | On scene leave every modifier's state pops, so invincible, lock HP, `NoHeal` and `Limbo` ... | MAJOR | Combat, reactions, death and revive |
| CMB-121 | A scene leave clears every guard slot by CMB-16's official full pop, not only invincible ... | MAJOR | Combat, reactions, death and revive |
| CMB-17 | `godmode on` makes the player's avatars take no damage for any reason (monsters are not ... | MAJOR | Combat, reactions, death and revive |
| CMB-18 | `set_hp_ratio` ignores a non-finite ratio, leaves a dead creature at 0 and never leaves a ... | MAJOR | Combat, reactions, death and revive |
| CMB-19 | `EvtBeingHitNotify` hits are validated (official `processEvtBeingHitInfo` bounds): a ... | MAJOR | Combat, reactions, death and revive |
| CMB-122 | Accepted hits are queued and applied in arrival order after the handler, so a killing hit ... | MAJOR | Combat, reactions, death and revive |
| CMB-123 | A validated hit notify is forwarded whole to the other viewers; one with a missing ... | MAJOR | Combat, reactions, death and revive |
| CMB-20 | `EvtBeingHitsCombineNotify` takes only its first 50 hits (official cap) and always goes ... | MAJOR | Combat, reactions, death and revive |
| CMB-21 | In co-op, a hit the guest lands on a monster the host's client controls is applied once ... | MAJOR | Combat, reactions, death and revive |
| CMB-22 | `[game.combat] check_hit_sender` (off by default) refuses damage from a sender that ... | MAJOR | Combat, reactions, death and revive |
| CMB-23 | `[game.combat] max_hit_damage` (unset by default) drops a hit over the limit, forwarded ... | MAJOR | Combat, reactions, death and revive |
| CMB-24 | Every hit on a living defender is a hurt (official `doHurt`), zero-damage hits on lock-HP ... | MAJOR | Combat, reactions, death and revive |
| CMB-25 | With `[game.combat] recompute_damage = true` (off by default), an accepted hit takes the ... | MAJOR | Combat, reactions, death and revive |
| CMB-26 | Under recompute, Melt and Vaporize multiply a hit by the official amplify ratio with the ... | MAJOR | Combat, reactions, death and revive |
| CMB-27 | Under recompute, damage mixins run in official `foreachMixin` order, and ... | MAJOR | Combat, reactions, death and revive |
| CMB-124 | Under recompute, `ModifyBeHitDamageMixin` adds to the attack on the defender's side ... | MAJOR | Combat, reactions, death and revive |
| CMB-125 | Under recompute, `MonsterDefendMixin` zeroes a hit the client blocked. | MAJOR | Combat, reactions, death and revive |
| CMB-126 | Under recompute, `ClampDamageReceivedMixin` caps a hit at a ratio of max HP. | MAJOR | Combat, reactions, death and revive |
| CMB-127 | The hit predicates the damage mixins read: `ByAttackTags`, `ByAttackType` ... | MAJOR | Combat, reactions, death and revive |
| CMB-128 | A `ModifyDamageMixin` holding only 7.2's `elementTypeModifier` (the six `TowerDefenceV4` ... | MAJOR | Combat, reactions, death and revive |
| CMB-28 | Under recompute, shields: `ElementShieldMixin` takes a hit inside its `shieldAngle` to no ... | MAJOR | Combat, reactions, death and revive |
| CMB-29 | Under recompute, a hit on a weapon or massive defender keeps the client's number, with a ... | MAJOR | Combat, reactions, death and revive |
| CMB-129 | Under recompute, a hit whose site does not resolve, whose side has no level, or whose ... | MAJOR | Combat, reactions, death and revive |
| CMB-130 | Under recompute, an attack through a modifier keeps the client's number. | MAJOR | Combat, reactions, death and revive |
| CMB-165 | Under recompute, an attack of a level element ability or of an ... | MAJOR | Combat, reactions, death and revive |
| CMB-131 | Under recompute, a listed damage mixin with an unread key or predicate, and any ... | MAJOR | Combat, reactions, death and revive |
| CMB-132 | Under recompute, a 7.2 mixin with no 3.4 hook that changes, absorbs or rejects hits ... | MAJOR | Combat, reactions, death and revive |
| CMB-133 | Under recompute, a hit whose team holds `AreaLevelOverrideMixin` keeps the client's ... | MAJOR | Combat, reactions, death and revive |
| CMB-30 | Recompute the attacks 7.2 now maps but the server does not model: anim event attacks ... | MAJOR | Combat, reactions, death and revive |
| CMB-31 | Golden recompute test (not written): recorded 7.2 hits, each with both creatures' fight ... | MAJOR | Combat, reactions, death and revive |
| CMB-32 | The S4 damage side left, under recompute: an avatar's `GlobalSubShieldMixin` hands its ... | MAJOR | Combat, reactions, death and revive |
| CMB-33 | Model the area level `AreaLevelOverrideMixin` overrides: a held override with its listing ... | MAJOR | Combat, reactions, death and revive |
| CMB-34 | A killing change sets the creature dead and emits `CreatureDied` (naming the killer's ... | MAJOR | Combat, reactions, death and revive |
| CMB-35 | Die types follow official: an avatar takes its die type from the reason (fall, drown ... | MAJOR | Combat, reactions, death and revive |
| CMB-36 | Die records keep a dead creature's hit reason and owner for a second (a dead attacker's ... | MAJOR | Combat, reactions, death and revive |
| CMB-37 | An avatar's death zeroes its energy, resets its satiation and sets its motion back to ... | MAJOR | Combat, reactions, death and revive |
| CMB-38 | Life state changes notify the viewers and every scene player (`LifeStateChangeNotify` ... | MAJOR | Combat, reactions, death and revive |
| CMB-39 | Die invincibility: for the const window after an all-dead revive entry (player time) the ... | MAJOR | Combat, reactions, death and revive |
| CMB-40 | An avatar out of the scene's bounds (official `Avatar::checkPosition`) drops the field ... | MAJOR | Combat, reactions, death and revive |
| CMB-176 | A monster moved out of the scene's bounds (official `Monster::checkPosition`: its move ... | MAJOR | Combat, reactions, death and revive |
| CMB-41 | After a death animation (`AvatarDieAnimationEndReq`), a marked avatar revives in place ... | MAJOR | Combat, reactions, death and revive |
| CMB-42 | A whole-team death shows the revive screen naming the murderer (`WorldPlayerDieNotify` ... | MAJOR | Combat, reactions, death and revive |
| CMB-43 | The entry revive (official `initEnterSceneAvatar`) fields a living avatar: a dead current ... | MAJOR | Combat, reactions, death and revive |
| CMB-134 | After a no-hurt death (drown, abyss) the team revives each avatar a tenth of its max HP ... | MAJOR | Combat, reactions, death and revive |
| CMB-135 | An entry revive with a dead current avatar tops stamina up to the hurt revive percent. | MAJOR | Combat, reactions, death and revive |
| CMB-136 | Each avatar the entry revive touched has its HP and life state told to the owner after ... | MAJOR | Combat, reactions, death and revive |
| CMB-44 | A swimming avatar whose stamina reaches zero drowns the whole field team ... | MAJOR | Combat, reactions, death and revive |
| CMB-45 | `SceneEntityDrownReq` drowns a monster (die type `DRAWN`, one without HP straight through ... | MAJOR | Combat, reactions, death and revive |
| CMB-170 | Each big world scene keeps a spring pool, the Statues of The Seven's heal pool: its max ... | MAJOR | Combat, reactions, death and revive |
| CMB-171 | `SpringUseReq` heals the named avatar from the pool at a statue (official ... | MAJOR | Combat, reactions, death and revive |
| CMB-172 | Walking onto a Statue of The Seven (`EnterTransPointRegionNotify`) revives the dead field ... | MAJOR | Combat, reactions, death and revive |
| CMB-46 | Every `LAND_SPEED` move hurts by the official `CONST_VALUE_FALL_HURT` rate of max HP ... | MAJOR | Combat, reactions, death and revive |
| CMB-47 | `Actor_FallingDamageRatio` lands on its entity and scales fall damage; a ratio of -1 or ... | MAJOR | Combat, reactions, death and revive |
| CMB-48 | Particles and orbs fill energy as official: same element 3 on field at full efficiency ... | MAJOR | Combat, reactions, death and revive |
| CMB-49 | Energy items (`ITEM_USE_ADD_ELEM_ENERGY`, `ITEM_USE_ADD_ALL_ENERGY`) use energy recharge ... | MAJOR | Combat, reactions, death and revive |
| CMB-50 | A burst start (`AvatarSkillStart`) empties the energy bar on the server too, with the ... | MAJOR | Combat, reactions, death and revive |
| CMB-51 | Special gauges (Mavuika's Fighting Spirit, Skirk's Serpent's Subtlety) take the 7.2 ... | MAJOR | Combat, reactions, death and revive |
| CMB-52 | The special gauge's source, built on the assumed answer of 045's open question: the ... | MAJOR | Combat, reactions, death and revive |
| CMB-53 | The Anemo Traveler's held-skill explosion applies `DropBall_Base_1` or `_2` (of ... | MAJOR | Combat, reactions, death and revive |
| CMB-54 | A 7.2 ball payload sent under `ABILITY_NONE` (as an `AvatarSkillStart` does) still spawns ... | MAJOR | Combat, reactions, death and revive |
| CMB-55 | Stamina drains every 200 ms by the motion's official cost: dash, alert dash, fly, swim ... | MAJOR | Combat, reactions, death and revive |
| CMB-137 | After a stamina cost stops, recovery waits the official delay, then refills. | MAJOR | Combat, reactions, death and revive |
| CMB-138 | A stamina cost takes persistent stamina first, then temporary stamina. | MAJOR | Combat, reactions, death and revive |
| CMB-139 | A dead current avatar neither drains nor recovers stamina. | MAJOR | Combat, reactions, death and revive |
| CMB-56 | Stamina is saved; leaving a scene stands the avatar and stops dashing, a disconnect stops ... | MAJOR | Combat, reactions, death and revive |
| CMB-57 | The stamina limit follows player-core (a lower limit clamps the current value) and the ... | MAJOR | Combat, reactions, death and revive |
| CMB-58 | An accepted motion change emits `AvatarMotionChanged` for the watcher stats (a repeat ... | MAJOR | Combat, reactions, death and revive |
| CMB-59 | Ability stamina costs: `DeductStamina` and `ReviveStamina` move stamina in points ... | MAJOR | Combat, reactions, death and revive |
| CMB-60 | `AvatarSteerByCameraMixin` holds stamina recovery for a second while steering (unless it ... | MAJOR | Combat, reactions, death and revive |
| CMB-61 | `SceneAvatarStaminaStepReq` answers with the rotation and charges the step cost. | MAJOR | Combat, reactions, death and revive |
| CMB-62 | Server buffs (official `BuffComp`): an avatar buff notifies its avatar with a server ... | MAJOR | Combat, reactions, death and revive |
| CMB-140 | An extended buff keeps its uid and runs longer; a stacked buff is held twice. | MAJOR | Combat, reactions, death and revive |
| CMB-141 | A team buff goes to every field avatar of its player and follows team changes. | MAJOR | Combat, reactions, death and revive |
| CMB-142 | Buffs expire on the player's game clock; a buff without a time never does. | MAJOR | Combat, reactions, death and revive |
| CMB-63 | Team buffs pause on leaving a scene (leave-scene ones dropped) and resume on entry ... | MAJOR | Combat, reactions, death and revive |
| CMB-64 | A buff's stat bonus is counted once: the client's modifier change marks the buff added ... | MAJOR | Combat, reactions, death and revive |
| CMB-65 | `AddServerBuff` and `RemoveServerBuff` abilities put buffs on and off an avatar target (a ... | MAJOR | Combat, reactions, death and revive |
| CMB-164 | `add_server_buff` (official `PlayerAvatarComp::addServerBuff`) puts a buff on the avatar ... | MAJOR | Combat, reactions, death and revive |
| CMB-175 | Creature buffs (official `CreatureBuffComp`), behind `[game.combat] creature_buffs`, off ... | MAJOR | Combat, reactions, death and revive |
| CMB-66 | Satiation (official `refresh`, `is_full`, `add`): healing dishes add satiation by max HP ... | MAJOR | Combat, reactions, death and revive |
| CMB-143 | Satiation decays at the official rate after the penalty, is saved refreshed to the save ... | MAJOR | Combat, reactions, death and revive |
| CMB-67 | HP debt (Starlight rules): `AddHPDebts` and `ReduceHPDebts` move it, capped at twice max ... | MAJOR | Combat, reactions, death and revive |
| CMB-68 | HP debt is saved with the avatar's combat state and restored at login. | MAJOR | Combat, reactions, death and revive |
| CMB-69 | `SwitchHealToHPDebtsMixin` turns a heal into debt (sparing heals its tag check lists ... | MAJOR | Combat, reactions, death and revive |
| CMB-70 | `LimitHpDebtsByTagMixin` reads its 7.2 `maxHpDebtRatio` and `hpDebtTags`, so the cap ... | MAJOR | Combat, reactions, death and revive |
| CMB-71 | `SwitchHealToHPDebtsMixin` converts through the server's `HealHP` alone, built on the ... | MAJOR | Combat, reactions, death and revive |
| CMB-72 | `EntityFightPropChangeReasonNotify` carries `change_hp_debts` on 7.2, at 11, the reason ... | MAJOR | Combat, reactions, death and revive |
| CMB-73 | Element auras are stored per applied element modifier and cleared when it detaches; a ... | MAJOR | Combat, reactions, death and revive |
| CMB-74 | Server-side reactions (official `tryTriggerElementReactionByHurt` and `ByAttackTag`): a ... | MAJOR | Combat, reactions, death and revive |
| CMB-75 | Reaction sources (official `recordElementReactionModifierSource`): an Electro shock ... | MAJOR | Combat, reactions, death and revive |
| CMB-76 | The combat notifies official only forwards go to the entity's viewers by their forward ... | MAJOR | Combat, reactions, death and revive |
| CMB-144 | Face-to-dir, animator and die-end notifies reach the other players, and a skill success ... | MAJOR | Combat, reactions, death and revive |
| CMB-163 | The 7.2 client's batched animator parameters (`EvtAnimatorParameterListNotify` 26877, no ... | MAJOR | Combat, reactions, death and revive |
| CMB-145 | Renderer changes (a stealth or dive skill hiding the model) reach the other players. | MAJOR | Combat, reactions, death and revive |
| CMB-146 | A bullet hit meant for a peer goes to that peer alone. | MAJOR | Combat, reactions, death and revive |
| CMB-77 | `EntityAiSyncNotify` hands its alert list to world-gadget and goes to the rest of the ... | MAJOR | Combat, reactions, death and revive |
| CMB-78 | `MassiveEntityElementOpBatchNotify` (grass burning, element ops on terrain) reaches the ... | MAJOR | Combat, reactions, death and revive |
| CMB-79 | `SET_ATTACK_TARGET` caches the attack target on a monster (not on an avatar) and the ... | MAJOR | Combat, reactions, death and revive |
| CMB-80 | Sitting on a chair (`EvtAvatarLockChairReq`, sit-down, stand-up): solo the lock is echoed ... | MAJOR | Combat, reactions, death and revive |
| CMB-81 | A skill start queues the skill row's cooldown from the player clock (one more charge ... | MAJOR | Combat, reactions, death and revive |
| CMB-82 | Talents and abilities change cooldowns: `ModifySkillCD` talents scale and shorten their ... | MAJOR | Combat, reactions, death and revive |
| CMB-83 | Share cooldowns (official `PlayerShareCDComp` with 7.2's `maxChargeNum`): a use is ... | MAJOR | Combat, reactions, death and revive |
| CMB-84 | The `EquipAffixStart` executor notifies the owner with the passive's cooldown and ... | MAJOR | Combat, reactions, death and revive |
| CMB-153 | Weapon passives and artifact set bonuses grant their abilities and talents to the wielder ... | MAJOR | Combat, reactions, death and revive |
| CMB-154 | The seam keeps its non-official `PostEnterScene` repeat of `AvatarSkillInfoNotify`, which ... | MAJOR | Combat, reactions, death and revive |
| CMB-85 | A mist trial dungeon keeps per-player stats from its level's statistics rows (hurts ... | MAJOR | Combat, reactions, death and revive |
| CMB-86 | A dungeon fight statistic (official `DungeonFightStatistic`) counts avatar and monster ... | MAJOR | Combat, reactions, death and revive |
| CMB-87 | Avatars get their abilities in the documented order (config abilities, the scene's level ... | MAJOR | Combat, reactions, death and revive |
| CMB-177 | An ability group attached by a gallery (its row's control group) or a challenge (its ... | MAJOR | Combat, reactions, death and revive |
| CMB-88 | Talents: `ModifyAbility` specials land in the server override map (those under 7.2's ... | MAJOR | Combat, reactions, death and revive |
| CMB-169 | `AbilityOverrideExcelConfigData`: each row's `paramValueList` values are added to the ... | MAJOR | Combat, reactions, death and revive |
| CMB-89 | Monsters and gadgets get their common abilities in official `getAllCommonAbility` order ... | MAJOR | Combat, reactions, death and revive |
| CMB-90 | Server-owned entities (scene, team, mp level) get their default lists on spawn, the scene ... | MAJOR | Combat, reactions, death and revive |
| CMB-91 | The ability invoke stream: `AbilityInvocationsNotify` entries are forwarded by their ... | MAJOR | Combat, reactions, death and revive |
| CMB-92 | `AbilityInvocationFixedNotify` is read on 7.2, its six invoke fields handled in field ... | MAJOR | Combat, reactions, death and revive |
| CMB-93 | The modifier change meta row: properties, thresholds and `duration` evaluated on the ... | MAJOR | Combat, reactions, death and revive |
| CMB-147 | Override param meta rows: a special float argument, an override param set or cleared, and ... | MAJOR | Combat, reactions, death and revive |
| CMB-148 | Global float meta rows set and clear an entity's global values. | MAJOR | Combat, reactions, death and revive |
| CMB-149 | Add and remove ability meta rows: a client add takes its id and overrides, the client's ... | MAJOR | Combat, reactions, death and revive |
| CMB-150 | Modifier apply entity and durability meta rows; an empty 7.2 durability change keeps the ... | MAJOR | Combat, reactions, death and revive |
| CMB-151 | A pose parameter meta row is stored for late joiners (CMB-96 replays it). | MAJOR | Combat, reactions, death and revive |
| CMB-152 | Elemental resonance counts on the server: the `TeamResonance_*` embryo player-core grants ... | MAJOR | Combat, reactions, death and revive |
| CMB-94 | Modifiers (official bounds): id 0 and ids above 2000 refused  ... | MAJOR | Combat, reactions, death and revive |
| CMB-95 | Client ability init (`ClientAbilityInitFinishNotify`, the combine notify ... | MAJOR | Combat, reactions, death and revive |
| CMB-96 | Late joiners and new authorities read the ability sync: the embryo control block, applied ... | MAJOR | Combat, reactions, death and revive |
| CMB-97 | Ability groups: `attach_ability_groups` and `detach_ability_groups` change the player's ... | MAJOR | Combat, reactions, death and revive |
| CMB-98 | Gallery and activity ability groups the pack does not define resolve to their abilities. | MAJOR | Combat, reactions, death and revive |
| CMB-167 | Avatar filter ability groups: `attach_avatar_ability_groups` and ... | MAJOR | Combat, reactions, death and revive |
| CMB-99 | The Pyro, Hydro and Cryo traveler depots grant their skill depot ability groups. | MAJOR | Combat, reactions, death and revive |
| CMB-100 | `SkillLock`: `set_allow_use_skill` sends `CanUseSkillNotify` only on a change; a new ... | MAJOR | Combat, reactions, death and revive |
| CMB-101 | Resource checks for the ability runtime: the embryo hash golden test against a traced ... | MAJOR | Combat, reactions, death and revive |
| CMB-166 | A mixin or action list key outside the 3.4 field table takes its config id in every ... | MAJOR | Combat, reactions, death and revive |
| CMB-102 | Executor tables: one function per action, mixin and predicate kind, registered once by ... | MAJOR | Combat, reactions, death and revive |
| CMB-103 | The predicate runtime: a list stops at its first false (an empty one passes), an ... | MAJOR | Combat, reactions, death and revive |
| CMB-155 | Value predicates compare as official: a target's global value by its compare type, its HP ... | MAJOR | Combat, reactions, death and revive |
| CMB-156 | State predicates read ability states, element modifiers (not those flagged durability ... | MAJOR | Combat, reactions, death and revive |
| CMB-157 | `ByTargetLayoutArea` reads a monster's layout area in the normal climate, and the heal ... | MAJOR | Combat, reactions, death and revive |
| CMB-104 | `HealHP` heals by its ratios plus the heal bonus (an avatar through the debt hook) ... | MAJOR | Combat, reactions, death and revive |
| CMB-105 | `AttackByEnergy` spends energy before HP and skips an invincible target. | MAJOR | Combat, reactions, death and revive |
| CMB-106 | `ReviveAvatar` leaves a pending revive on a dead target; `ReviveDeadAvatar` revives every ... | MAJOR | Combat, reactions, death and revive |
| CMB-107 | Global values: client writes to `SGV_` keys are ignored, server global values (`SGV_` ... | MAJOR | Combat, reactions, death and revive |
| CMB-108 | Server override map setters: `SetOverrideMapValue` (a limited value clamped into the ... | MAJOR | Combat, reactions, death and revive |
| CMB-158 | Reads into the server map: `SetGlobalValueByTargetDistance` ... | MAJOR | Combat, reactions, death and revive |
| CMB-159 | `SetCrashDamage` writes the crash damage and its hit position. | MAJOR | Combat, reactions, death and revive |
| CMB-160 | `SetGlobalValueV2` sets the value and sends `ServerUpdateGlobalValueNotify` to the scene ... | MAJOR | Combat, reactions, death and revive |
| CMB-161 | `CopyGlobalValue` copies the applier's reaction damage into the server map, only under ... | MAJOR | Combat, reactions, death and revive |
| CMB-109 | The stage 1 value actions left: `SetSystemValueToOverrideMap` ... | MAJOR | Combat, reactions, death and revive |
| CMB-168 | `AttachAbilityStateResistance` shields its target from the action's ... | MAJOR | Combat, reactions, death and revive |
| CMB-110 | `ChangeTag` adds and removes entity tags with an `EntityTagChangeNotify` to the whole ... | MAJOR | Combat, reactions, death and revive |
| CMB-111 | `UseItem` requests the item from an avatar using it on itself (`UseItemFromAbility` ... | MAJOR | Combat, reactions, death and revive |
| CMB-173 | `CallPlayerSnezhnayaTrain` (7.2, run by the button of the train call trigger gadget ... | MAJOR | Combat, reactions, death and revive |
| CMB-112 | `ServerLuaCall` is the ability half of official `handleAbilityLuaCall`: an ... | MAJOR | Combat, reactions, death and revive |
| CMB-113 | `AvatarCombatMixin` flips the avatar's in-combat flag (dropped when the ability goes) ... | MAJOR | Combat, reactions, death and revive |
| CMB-114 | `AddClimateMeter` and `ResetClimateMeter` move or drain the target player's climate meter ... | MAJOR | Combat, reactions, death and revive |
| CMB-115 | `ChangeEnviroWeather` changes a scene weather area's climate with a transition (an area ... | MAJOR | Combat, reactions, death and revive |
| CMB-116 | Snezhnaya frigid (WLD-409 holds the area groups): `ChangeSnezhnayaFrigidVarMixin` ticks ... | MAJOR | Combat, reactions, death and revive |
| CMB-117 | `SetIsAllowUseSkill` locks or unlocks skills for every player of the calling scene (0 as ... | MAJOR | Combat, reactions, death and revive |
| CMB-118 | `AddEntityGlobalFloatValueByConfigId` and `ByEntityId` (to each creature's authority ... | MAJOR | Combat, reactions, death and revive |
| CMB-119 | `SetEntityServerGlobalValueByConfigId` and `ByEntityId`, `SetTeamServerGlobalValue` and ... | MAJOR | Combat, reactions, death and revive |
| CMB-162 | The getters `GetGadgetAbilityFloatValue`, `GetGadgetAbilityUIntValue` ... | MAJOR | Combat, reactions, death and revive |
| PRO-46 | `AbilityInvocationsNotify` entries with arguments 6, 13 and 15 decode as typed payloads ... | MAJOR | Combat, reactions, death and revive |
| PRO-47 | The global shield and element shield mixin invokes (106, 105) carry their shield and max ... | MAJOR | Combat, reactions, death and revive |
| PRO-151 | `AbilityMetaModifierChange` carries `is_durability_zero` at 3 and `is_mute_remote` at 13. | MAJOR | Combat, reactions, death and revive |
| PRO-314 | `AbilityMetaModifierDurabilityChange` (argument 16) carries `reduce_durability` at 5 and ... | MAJOR | Combat, reactions, death and revive |
| PRO-48 | `EvtBeingHitNotify`'s `AttackResult` carries the amplify and add-hurt reactions (1612 ... | MAJOR | Combat, reactions, death and revive |
| PRO-49 | The co-op forwarded combat events decode with their 7.2 numbers: `EvtBulletHitNotify` ... | MAJOR | Combat, reactions, death and revive |
| PRO-50 | `AbilityInvocationFixedNotify` (6391) carries its six invoke fields (`invoke1st` to ... | MAJOR | Combat, reactions, death and revive |
| PRO-51 | `EntityFightPropChangeReasonNotify` (2257) carries `change_hp_debts`. | MAJOR | Combat, reactions, death and revive |
| PRO-202 | The forwarded combat events decode on their 7.2 ids: `EvtDoSkillSuccNotify` (21893) ... | MAJOR | Combat, reactions, death and revive |
| PRO-301 | The 7.2-only client packets decode: `EvtAnimatorParameterListNotify` (26877, pairs at 3 ... | MAJOR | Combat, reactions, death and revive |
| PRO-203 | Sitting on chairs decodes on their 7.2 ids: `EvtAvatarLockChairReq` (5375, `direction` at ... | MAJOR | Combat, reactions, death and revive |
| PRO-204 | Fight props and life state decode on their 7.2 ids: `AvatarFightPropNotify` (1629) ... | MAJOR | Combat, reactions, death and revive |
| PRO-205 | Stamina and food satiation decode on their 7.2 ids: `SceneAvatarStaminaStepReq` (24614) ... | MAJOR | Combat, reactions, death and revive |
| PRO-206 | Ability sync decodes on their 7.2 ids: `AbilityChangeNotify` (3232) ... | MAJOR | Combat, reactions, death and revive |
| PRO-307 | `AbilityMetaTriggerElementReaction` carries its reaction (11), source (15) and reactor ... | MAJOR | Combat, reactions, death and revive |

### Inventory and character upgrades

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-87 | Granting currencies, materials, weapons, artifacts and furniture: equal ids merge into ... | MAJOR | Inventory and character upgrades |
| ACC-88 | The bag survives a relog: stacks, weapons (with their lock), artifacts (with their ... | MAJOR | Inventory and character upgrades |
| ACC-89 | A new player's starting sword (Dull Blade) is in the weapon bag at level 1, worn by the ... | MAJOR | Inventory and character upgrades |
| ACC-90 | Experience items apply on grant: adventure exp to the player level, avatar exp (101) to ... | MAJOR | Inventory and character upgrades |
| ACC-91 | Use-on-gain items are used at once and never stored: name cards (ACC-56), profile ... | MAJOR | Inventory and character upgrades |
| ACC-92 | Genesis Crystals and home exp cannot be granted as items (official `addVirtualItem`) ... | MAJOR | Inventory and character upgrades |
| ACC-93 | Currency caps: each currency past its cap answers its official retcode, resin is capped ... | MAJOR | Inventory and character upgrades |
| ACC-94 | Bag limits: soft and hard limits for weapons, artifacts, furniture and material kinds ... | MAJOR | Inventory and character upgrades |
| ACC-95 | A reward that would pass a soft limit is refused whole (`check_grant`), with ... | MAJOR | Inventory and character upgrades |
| ACC-96 | The bag-full notice names the items that did not fit. | MAJOR | Inventory and character upgrades |
| ACC-97 | A reward granted with mail as fallback (`grant_or_mail`) mails the whole reward when the ... | MAJOR | Inventory and character upgrades |
| ACC-98 | A bag overflow mail uses the official mail template of the action that overflowed. | MAJOR | Inventory and character upgrades |
| ACC-99 | `grant_with_stack_limit` (chests' bag lines) cuts each material and furniture line to its ... | MAJOR | Inventory and character upgrades |
| ACC-100 | The Legendary Key count is capped by the bag checks at ... | MAJOR | Inventory and character upgrades |
| ACC-101 | Daily and total item output caps (`ItemLimit`) reduce what chests, gathering, monsters ... | MAJOR | Inventory and character upgrades |
| ACC-102 | The login store burst: `StoreWeightLimitNotify`, `PlayerStoreNotify` (weapons, artifacts ... | MAJOR | Inventory and character upgrades |
| ACC-103 | In-session bag changes: one `StoreItemChangeNotify` per react pass with every changed ... | MAJOR | Inventory and character upgrades |
| ACC-104 | An item pickup's popup list (`GadgetAutoPickDropInfoNotify`) names equipment and stacks ... | MAJOR | Inventory and character upgrades |
| ACC-105 | Paying costs: equal ids summed before comparing, a short currency answers its own retcode ... | MAJOR | Inventory and character upgrades |
| ACC-106 | A charge back past what the player holds becomes debt on the currency (not on resin or ... | MAJOR | Inventory and character upgrades |
| ACC-107 | Item use (`UseItemReq`) follows official `checkUseItem`: count, use limit, use level ... | MAJOR | Inventory and character upgrades |
| ACC-108 | Healing items heal their target (or the team) by their params, up to max HP, and fill ... | MAJOR | Inventory and character upgrades |
| ACC-109 | Revive dishes relive a fallen avatar and then buff it; they need a dead target that is ... | MAJOR | Inventory and character upgrades |
| ACC-310 | A revive dish used with `UseItemReq.is_enter_mp_dungeon_team` puts the revived avatar in ... | MAJOR | Inventory and character upgrades |
| ACC-110 | Stamina dishes restore stamina once and start their cooldown; energy dishes give their ... | MAJOR | Inventory and character upgrades |
| ACC-111 | Team buff dishes add their server buff to the team with their own duration. | MAJOR | Inventory and character upgrades |
| ACC-112 | Fragile Resin adds its resin per use unless resin is full; chest materials roll their ... | MAJOR | Inventory and character upgrades |
| ACC-113 | Item cooldowns run in the player's game time: `ItemCdGroupTimeNotify` on use, and the ... | MAJOR | Inventory and character upgrades |
| ACC-114 | An ability that uses an item from the bag (`UseItemFromAbility`) takes its count, never ... | MAJOR | Inventory and character upgrades |
| ACC-115 | A feature that owns an item op claims it (`UseOpClaims`): the item is used up and the ... | MAJOR | Inventory and character upgrades |
| ACC-299 | An extra prop item (`ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY`, target `PLAYER_AVATAR`) adds ... | MAJOR | Inventory and character upgrades |
| ACC-303 | A `useOnGain` chest material (`ITEM_USE_OPEN_RANDOM_CHEST`, such as 7.2's 101689 and the ... | MAJOR | Inventory and character upgrades |
| ACC-304 | A `useOnGain` phlogiston material (`ITEM_USE_ADD_PHLOGISTON`, 7.2's 2030 to 2032 and the ... | MAJOR | Inventory and character upgrades |
| ACC-305 | The phlogiston bar: the 7.2 bar reads the team entity's server global value named by ... | MAJOR | Inventory and character upgrades |
| ACC-306 | A saurian of the 7.2 human-dragon collaboration picks a phlogiston ball: its ... | MAJOR | Inventory and character upgrades |
| ACC-308 | Selector chests (official `internalUseItem`): `UseItemReq.option_idx` picks one entry of ... | MAJOR | Inventory and character upgrades |
| ACC-309 | A stamina limit item (`ITEM_USE_ADD_PERSIST_STAMINA`, 7.2's 106000) raises the stamina ... | MAJOR | Inventory and character upgrades |
| ACC-116 | Weapon upgrade (`WeaponUpgradeReq`): ore and food weapon exp, Mora at a tenth of the exp ... | MAJOR | Inventory and character upgrades |
| ACC-260 | The upgrade preview (`CalcWeaponUpgradeReturnItemsReq`) lists the ores an upgrade past ... | MAJOR | Inventory and character upgrades |
| ACC-261 | Weapon upgrade, preview, ascension and refinement and artifact upgrade answer ... | MAJOR | Inventory and character upgrades |
| ACC-117 | A weapon can be fed with another weapon (base plus four fifths of its exp), but not a ... | MAJOR | Inventory and character upgrades |
| ACC-118 | Weapon ascension (`WeaponPromoteReq`) at the level cap with the player level of the next ... | MAJOR | Inventory and character upgrades |
| ACC-119 | Weapon refinement (`WeaponAwakenReq`, 7.2 shape): one step per copy or material, each ... | MAJOR | Inventory and character upgrades |
| ACC-120 | Locking and unlocking a weapon or artifact (`SetEquipLockStateReq`); a weapon whose row ... | MAJOR | Inventory and character upgrades |
| ACC-288 | Unlocking (or locking) several weapons at once, as the 7.2 refine page's prompt to use ... | MAJOR | Inventory and character upgrades |
| ACC-262 | The settings toggle for auto-locking new specific equipment ... | MAJOR | Inventory and character upgrades |
| ACC-121 | A new artifact rolls its main stat and its starting sub stats from the pack's weights (a ... | MAJOR | Inventory and character upgrades |
| ACC-122 | Artifact upgrade (`ReliquaryUpgradeReq`): artifact food (base exp plus four fifths of its ... | MAJOR | Inventory and character upgrades |
| ACC-123 | Destroying items (`DestroyMaterialReq`): a weapon returns its ores, an artifact its Mora ... | MAJOR | Inventory and character upgrades |
| ACC-124 | Expiring materials disappear at their time and return what their delete row gives ... | MAJOR | Inventory and character upgrades |
| ACC-125 | Exchanging Genesis Crystals for Primogems (`McoinExchangeHcoinReq` 6708 ... | MAJOR | Inventory and character upgrades |
| ACC-263 | Dropping an item from the bag (`DropItemReq`) answers success and drops nothing, as ... | MAJOR | Inventory and character upgrades |
| ACC-264 | The artifact strongbox (`ReliquaryDecomposeReq`) turns artifacts into one of the chosen ... | MAJOR | Inventory and character upgrades |
| ACC-131 | Levelling a character with exp books (`AvatarUpgradeReq`, the 7.2 `item_param_list`) ... | MAJOR | Inventory and character upgrades |
| ACC-132 | The level-up screen shows the old and new HP, ATK and DEF: as official 3.4 ... | MAJOR | Inventory and character upgrades |
| ACC-133 | Ascending a character (`AvatarPromoteReq`) at its level cap with the player level and ... | MAJOR | Inventory and character upgrades |
| ACC-307 | A living character's current HP goes full on every level-up and ascension, as official ... | MAJOR | Inventory and character upgrades |
| ACC-134 | Ascension reward chests (`AvatarPromoteGetRewardReq`) are listed until taken and granted ... | MAJOR | Inventory and character upgrades |
| ACC-135 | Levels 95 and 100 (`AvatarExtraLevelUpgradeReq`): at the top ascension and level 90 ... | MAJOR | Inventory and character upgrades |
| ACC-136 | A depot opens its skills and reached passives (the born traveler only its normal attack). | MAJOR | Inventory and character upgrades |
| ACC-137 | Raising a talent (`AvatarSkillUpgradeReq`) pays its proud skill row, needs its break ... | MAJOR | Inventory and character upgrades |
| ACC-138 | Unlocking constellations in order (`UnlockAvatarTalentReq`) pays the item, rebuilds the ... | MAJOR | Inventory and character upgrades |
| ACC-139 | Equipping (`WearEquipReq`) needs the avatar on the scene and owned; a weapon or artifact ... | MAJOR | Inventory and character upgrades |
| ACC-140 | Taking off an artifact (`TakeoffEquipReq`) empties its slot and its props; a weapon ... | MAJOR | Inventory and character upgrades |
| ACC-141 | Worn weapons and artifacts stay linked to their avatar in their slots across a relog. | MAJOR | Inventory and character upgrades |
| PRO-212 | The rest of the talent and constellation messages decode on their 7.2 ids ... | MAJOR | Inventory and character upgrades |
| PRO-61 | Weapon levelling decodes: `WeaponUpgradeReq` (5955, foods 2, ores 11, target 15) ... | MAJOR | Inventory and character upgrades |
| PRO-62 | `WeaponAwakenReq` (21900) carries the 7.2 refinement shape: target guid 3 ... | MAJOR | Inventory and character upgrades |
| PRO-63 | Artifact levelling decodes: `ReliquaryUpgradeReq` (27964, target 2, foods 10, items 11) ... | MAJOR | Inventory and character upgrades |
| PRO-64 | `DestroyMaterialReq` (26446, materials at 14 with guid 12 and count 2) and ... | MAJOR | Inventory and character upgrades |
| PRO-65 | Resin purchase decodes: `BuyResinReq` (20545, empty), `BuyResinRsp` (3194, retcode 6 ... | MAJOR | Inventory and character upgrades |
| PRO-66 | `CheckAddItemExceedLimitNotify` (23995) names the items that did not fit. Behaviour ... | MAJOR | Inventory and character upgrades |
| PRO-214 | Equipping and locking decode on their 7.2 ids: `WearEquipReq` (126), `WearEquipRsp` ... | MAJOR | Inventory and character upgrades |
| PRO-215 | The rest of the weapon messages decode on their 7.2 ids: `WeaponUpgradeRsp` (26830) ... | MAJOR | Inventory and character upgrades |
| PRO-216 | Bag changes, item use and drop hints decode on their 7.2 ids: `StoreItemChangeNotify` ... | MAJOR | Inventory and character upgrades |

### Quests

| ID | Name | Class | Component |
|---|---|---|---|
| QST-1 | A fresh account keeps the opening quest (35104) from its first login through the born ... | MAJOR | Quests |
| QST-2 | Prologue Act I plays step by step: each finished step accepts the next on its own ... | MAJOR | Quests |
| QST-226 | M5 exit run: see FUT-6. | MAJOR | Quests |
| QST-3 | Accepting a step follows official `canAcceptQuest`: its accept conds must hold, and a GM ... | MAJOR | Quests |
| QST-201 | A step already accepted is not accepted twice. | MAJOR | Quests |
| QST-202 | A single-mode step is refused while other players are in the world. | MAJOR | Quests |
| QST-203 | A finished non-repeatable parent refuses a new accept. | MAJOR | Quests |
| QST-204 | A new parent is told to the client before its first step, so the quest log never shows a ... | MAJOR | Quests |
| QST-4 | A step accepted below its chapter's adventure rank waits unstarted in the quest log and ... | MAJOR | Quests |
| QST-5 | Finishing a step grants its gain items as `QUEST_ITEM` (clipped at their stack limit) ... | MAJOR | Quests |
| QST-6 | Finishing a main's last step ends the parent: its child states are recorded ... | MAJOR | Quests |
| QST-7 | The main's reward (`rewardIdList[reward_index]`) is granted once as `QUEST_REWARD`, after ... | MAJOR | Quests |
| QST-8 | A step that fails its parent removes the parent at once (its post steps run first), so ... | MAJOR | Quests |
| QST-9 | Cancelling a parent tells the client and removes it (a finished one with ... | MAJOR | Quests |
| QST-205 | Accepting a step of a finished repeatable parent keeps the parent finished, as official ... | MAJOR | Quests |
| QST-206 | Clearing a main (official GM `QUEST CLEAR FATHER`, console `quest clear`, see ACC-234) ... | MAJOR | Quests |
| QST-10 | Rolling back to a rewind step removes the later steps and accepts the target again (begin ... | MAJOR | Quests |
| QST-207 | A rollback whose target's accept conds now refuse it removes the target, which stays out ... | MAJOR | Quests |
| QST-208 | A single-mode rollback is refused in multiplayer. | MAJOR | Quests |
| QST-11 | The login refresh (official `checkAndUpdateState`) refreshes every live step's contents ... | MAJOR | Quests |
| QST-274 | The login refresh skips a step marked `isRefreshSingleModeOnly` of a single-mode main ... | MAJOR | Quests |
| QST-12 | The Statues of the Seven: all 63 statue resonance steps are accepted at login past 35205 ... | MAJOR | Quests |
| QST-13 | A domain step is never left stuck: a run still unsettled at logout is saved as failed, so ... | MAJOR | Quests |
| QST-14 | Quest state changes run through one operation queue in the official `QuestOperator` ... | MAJOR | Quests |
| QST-15 | The quest book is saved (`player-quest/quests`) with each parent's time vars and the last ... | MAJOR | Quests |
| QST-16 | Random parent quests (`random.rs`), as official 3.4 (human answer 2026-11-26): only the ... | MAJOR | Quests |
| QST-297 | Exclusive NPCs and places of quests: a random or fixed step whose exclusive or shared ... | MAJOR | Quests |
| QST-17 | A login registers a quest's dynamic groups again and restarts the time-var check timer ... | MAJOR | Quests |
| QST-18 | Quest share config types (`scripts.rs`): avatar points, NPCs, monsters, gadgets, items ... | MAJOR | Quests |
| QST-19 | The quest login burst (rank 700) sends `FinishedParentQuestNotify`, `QuestListNotify` ... | MAJOR | Quests |
| QST-20 | Live quest changes reach the client: `QuestListUpdateNotify`, `QuestDelNotify` ... | MAJOR | Quests |
| QST-209 | A step's fail counters show on the client ... | MAJOR | Quests |
| QST-21 | Finished parent quests (with their child states) reach the client at login, for a ... | MAJOR | Quests |
| QST-22 | Quest vars: each parent holds the 7.2 client's 40 vars; a server write bumps the sequence ... | MAJOR | Quests |
| QST-23 | Quest global vars read their row default until set; a write sends `QuestGlobalVarNotify` ... | MAJOR | Quests |
| QST-24 | Quest time vars (`INIT_TIME_VAR` keys 0 to 9, `CLEAR_TIME_VAR`, the `TIME_VAR_GT_EQ` ... | MAJOR | Quests |
| QST-25 | Quest chapters: a chapter's state moves with its quests (`ChapterStateNotify`, sent once ... | MAJOR | Quests |
| QST-295 | Quest resource collections: the collections whose mains have each finished once (official ... | MAJOR | Quests |
| QST-296 | Chapter pre-open: while a chapter's activity is open, or once a quest was accepted into ... | MAJOR | Quests |
| QST-26 | Tribal Chronicles: `TribalChapterDataNotify` in the quest burst and ... | MAJOR | Quests |
| QST-27 | NPCs offer quests that only their talk holds back (official ... | MAJOR | Quests |
| QST-28 | Encrypted cutscenes get their video key: `GetParentQuestVideoKeyReq` answers a running ... | MAJOR | Quests |
| QST-29 | The client may report plot progress itself (`AddQuestContentProgressReq`), for plot ... | MAJOR | Quests |
| QST-30 | Accept conds run from the official 3.4 table (`eval_conds`, by the accept comb): an ... | MAJOR | Quests |
| QST-31 | Quest state conds: `STATE_EQUAL` and `STATE_NOT_EQUAL` (a quest never accepted reads as ... | MAJOR | Quests |
| QST-32 | Item conds: `PACK_HAVE_ITEM` (the full count), `ITEM_NUM_LESS_THAN` and ... | MAJOR | Quests |
| QST-33 | Player conds: `PLAYER_LEVEL_EQUAL_GREATER`, `OPEN_STATE_EQUAL` (a state the pack lacks ... | MAJOR | Quests |
| QST-34 | Var conds: `QUEST_VAR_*` on the accepting quest's parent and `QUEST_GLOBAL_VAR_*` ... | MAJOR | Quests |
| QST-35 | Activity conds (with feature-activity): `ACTIVITY_COND`, `ACTIVITY_END` (an activity ... | MAJOR | Quests |
| QST-36 | Exploration conds (with feature-exploration): `CITY_LEVEL_EQUAL_GREATER` (a city level-up ... | MAJOR | Quests |
| QST-37 | The card game cond `GCG_EXP_OVERFLOW` (with feature-gcg): an exp overflow at its level ... | MAJOR | Quests |
| QST-247 | The region cond `PLAYER_ENTER_REGION`: holds while the current avatar stands in the named ... | MAJOR | Quests |
| QST-38 | The 3.4 element conds `AVATAR_CAN_CHANGE_ELEMENT`, `AVATAR_ELEMENT_EQUAL` and ... | MAJOR | Quests |
| QST-39 | The post-3.4 conds the 7.2 data uses (54 types in the 7.2.0 pack, all in talk begin conds ... | MAJOR | Quests |
| QST-261 | The accept cond `IS_DAYTIME` (3 steps of main 20742) holds at any hour: the 3.4 data ... | MAJOR | Quests |
| QST-40 | Finish and fail lists mixing `PRESENT_AT_SPECIFIC_SCENE` or `ITEM_NUM_*` with other ... | MAJOR | Quests |
| QST-41 | Objective progress follows official `internalUpdateQuestContentProgress`: a matched ... | MAJOR | Quests |
| QST-210 | Plot objectives: `FINISH_PLOT` and `NOT_FINISH_PLOT` step on the client's plot report for ... | MAJOR | Quests |
| QST-42 | Group script objectives: `LUA_NOTIFY` (its key), `TRIGGER_FIRE` (the trigger excel id the ... | MAJOR | Quests |
| QST-43 | Kill objectives: `KILL_MONSTER` (one per kill, to the killer) and `MONSTER_DIE` (its ... | MAJOR | Quests |
| QST-44 | Gadget objectives: `DESTROY_GADGET`, `GADGET_STATE_CHANGE` (its state in `param_str`) ... | MAJOR | Quests |
| QST-45 | Item objectives: `OBTAIN_ITEM` (the held count), `ITEM_LESS_THAN`, `OBTAIN_VARIOUS_ITEM` ... | MAJOR | Quests |
| QST-211 | The recovered count objectives `ITEM_NUM_EQUAL`, `ITEM_NUM_GREATER` and `ITEM_NUM_LESS` ... | MAJOR | Quests |
| QST-46 | Capture and fishing objectives: `CAPTURE_SUCC`, `CAPTURE_USE_MATERIAL_LIST` ... | MAJOR | Quests |
| QST-47 | Player objectives: `PLAYER_LEVEL_UP`, `NICK_NAME`, `SKILL` (each cast of its skill, not ... | MAJOR | Quests |
| QST-48 | The statue objective `CITY_LEVEL_UP` (with feature-exploration): 1 once the level is ... | MAJOR | Quests |
| QST-49 | Quest objectives: `QUEST_STATE_EQUAL`, `QUEST_STATE_NOT_EQUAL`, `QUEST_VAR_*` ... | MAJOR | Quests |
| QST-50 | Region objectives: a step's scene range registers with world-scene on start and again on ... | MAJOR | Quests |
| QST-51 | Scene objectives: `LEAVE_SCENE`, `ENTER_MY_WORLD`, `ENTER_MY_WORLD_SCENE`, `ENTER_ROOM` ... | MAJOR | Quests |
| QST-212 | The teleport objective `ANY_MANUAL_TRANSPORT` counts each teleport the player starts. | MAJOR | Quests |
| QST-213 | The realm objective `ENTER_MY_HOME_WORLD`: any listed home scene, in the player's own ... | MAJOR | Quests |
| QST-214 | The recovered objective `PRESENT_AT_SPECIFIC_SCENE`: entering the scene, or standing in ... | MAJOR | Quests |
| QST-52 | Clock objective `GAME_TIME_TICK` (official `isGameTimeTickParamMatch`): a window of game ... | MAJOR | Quests |
| QST-53 | Vehicle objective `ENTER_VEHICLE`: boarding the gadget `params[0]` names (any when 0), or ... | MAJOR | Quests |
| QST-54 | Domain objectives: `ENTER_DUNGEON` (on the loading screen's end, for an entry of enter ... | MAJOR | Quests |
| QST-55 | Activity objective `ACTIVITY_TRIGGER_UPDATE` (with feature-activity): exactly the ... | MAJOR | Quests |
| QST-215 | `ACTIVITY_TRIGGER_FAILED` steps on a failed activity delivery: the delivery kind (5006 ... | MAJOR | Quests |
| QST-56 | Recipe objectives (with feature-craft): `UNLOCKED_RECIPE` (1 once every listed recipe is ... | MAJOR | Quests |
| QST-57 | Card game objective `GCG_LEVEL_WIN` (with feature-gcg): exactly its level, 1 for a win or ... | MAJOR | Quests |
| QST-248 | The room range objective `LEAVE_SCENE_RANGE_AND_ROOM` (`param_str` ... | MAJOR | Quests |
| QST-249 | The material type objective `OBTAIN_MATERIAL_WITH_SUBTYPE` (`params[0]` the official 3.4 ... | MAJOR | Quests |
| QST-216 | The 3.4 objectives no 7.2 quest row uses, as official 3.4 drives them ... | MAJOR | Quests |
| QST-289 | The 3.4 domain objectives no 7.2 quest row uses, as official 3.4 drives them ... | MAJOR | Quests |
| QST-58 | The three `IRODORI_*` objectives (with feature-activity): each sets 1 on its own Irodori ... | MAJOR | Quests |
| QST-260 | The roguelike objective `ENTER_ROGUE_DUNGEON` (11 steps of mains 40020 to 40022) ... | MAJOR | Quests |
| QST-59 | The post-3.4 objectives the 7.2 data uses beyond `ITEM_NUM_*` and ... | MAJOR | Quests |
| QST-60 | Execs run in data order on a step's begin, finish and fail; a failing or unsupported exec ... | MAJOR | Quests |
| QST-61 | Item execs take quest items (`DEL_PACK_ITEM`, `DEL_PACK_ITEM_BATCH` ... | MAJOR | Quests |
| QST-62 | Map execs: `UNLOCK_POINT`, `LOCK_POINT` (one notify), `UNLOCK_AREA` ... | MAJOR | Quests |
| QST-63 | The clock lock exec `SET_IS_GAME_TIME_LOCKED` sets the prop and the world's lock. | MAJOR | Quests |
| QST-217 | `SET_OPEN_STATE` opens or closes an open state; the recovered `SET_OPEN_STATE_V2` sets ... | MAJOR | Quests |
| QST-290 | The recovered `SET_MAP_LAYER_UNLOCK_STATE` unlocks (1) or relocks (0) a map layer or a ... | MAJOR | Quests |
| QST-218 | `SET_IS_FLYABLE` lets the player glide. | MAJOR | Quests |
| QST-219 | `SET_IS_WEATHER_LOCKED` locks or unlocks the weather. | MAJOR | Quests |
| QST-220 | `SET_IS_TRANSFERABLE`, `LOCK_FORCE` and `UNLOCK_FORCE`, `LOCK_PLAYER_WORLD_SCENE` and ... | MAJOR | Quests |
| QST-64 | Element execs: `CHANGE_AVATAR_ELEMET` (the traveler's element, see ACC-148) and ... | MAJOR | Quests |
| QST-65 | Feature execs: `MODIFY_ARANARA_COLLECTION_STATE` (with feature-exploration) and ... | MAJOR | Quests |
| QST-66 | Quest execs: `ADD_QUEST_PROGRESS` (only quests live when its update runs, as official) ... | MAJOR | Quests |
| QST-67 | Var execs: quest var and global var set, add and subtract, `RANDOM_QUEST_VAR` (max ... | MAJOR | Quests |
| QST-68 | Trial avatar execs (the avatar side is ACC-169, ACC-170 and ACC-186) ... | MAJOR | Quests |
| QST-69 | Trial avatars leave when no quest keeps them (official ... | MAJOR | Quests |
| QST-70 | Group suite execs reach the player's own world (or the dungeon the player is in), loading ... | MAJOR | Quests |
| QST-71 | Dynamic group execs (loading is WLD-114, the revise level WLD-375) ... | MAJOR | Quests |
| QST-72 | Scene tag execs: `ADD_SCENE_TAG`, `DEL_SCENE_TAG` and `CHANGE_SCENE_LEVEL_TAG`, in the ... | MAJOR | Quests |
| QST-73 | Weather execs: `SET_WEATHER_GADGET` and `MODIFY_WEATHER_AREA` (any non-zero state opens) ... | MAJOR | Quests |
| QST-74 | `SET_GAME_TIME` (shared with the talk exec) moves the clock forward only; a bad hour ... | MAJOR | Quests |
| QST-75 | Party execs: `ADD_CUR_AVATAR_ENERGY` fills the current avatar's energy and ... | MAJOR | Quests |
| QST-76 | Mirror avatar team execs (`LOCK_MIRROR_AVATAR_TEAM`, `UNLOCK_MIRROR_AVATAR_TEAM` ... | MAJOR | Quests |
| QST-221 | The post-3.4 `ENTER_VEHICLE` exec seats the player in a vehicle, built on an assumed ... | MAJOR | Quests |
| QST-222 | The 3.4 execs once without a target on main: `CREATE_PATTERN_GROUP` (the pattern at a ... | MAJOR | Quests |
| QST-223 | Step 39808 of 398 seats the player on the bench by `Q39808SitTarget` and finishes in ... | MAJOR | Quests |
| QST-77 | The other post-3.4 execs the 7.2 data uses (50 types over 2,513 rows of the 7.2.0 pack ... | MAJOR | Quests |
| QST-78 | A quest NPC the client asks for (`QuestCreateEntityReq`, official ... | MAJOR | Quests |
| QST-79 | Quest monsters, gadgets and items the client creates must be listed under the quest in ... | MAJOR | Quests |
| QST-80 | Every quest entity a player created leaves when its creator disconnects or leaves the ... | MAJOR | Quests |
| QST-81 | `QuestDestroyNpcReq` removes only a quest NPC of that id and parent, else answers `FAIL` ... | MAJOR | Quests |
| QST-82 | Quest teleports (`QuestTransmitReq`, official `onQuestTransmitReq`): the quest's parent ... | MAJOR | Quests |
| QST-83 | World events reach the quests as triggers: scene entries (a dungeon also as an entry, the ... | MAJOR | Quests |
| QST-84 | Group scripts read and move quests (script-player-quest): `GetQuestState` (the avatar's ... | MAJOR | Quests |
| QST-85 | The startability gate holds a main quest with no live parent while any type it uses has ... | MAJOR | Quests |
| QST-86 | `quest-report` (offline, `--live` with the failed exec counts, JSON, or one main's ... | MAJOR | Quests |
| QST-87 | A main quest with accept data on every step (the overlay reader is PLT-174) starts its ... | MAJOR | Quests |
| QST-88 | Quest accept audit B1 (P0), main 1014: rule R2 withdrawn, since official 3.4 accepts ... | MAJOR | Quests |
| QST-224 | Quest accept audit B1 (P0), main 1015: rule R2 withdrawn, since official 3.4 accepts ... | MAJOR | Quests |
| QST-225 | Quest accept audit B1 (P0), main 2009: rule R2 withdrawn, since official 3.4 accepts ... | MAJOR | Quests |
| QST-89 | The quest accept shape check: `TalkRow` begin conds, `shape.rs` (080's detectors D1 to D5 ... | MAJOR | Quests |
| QST-279 | The static quest chain check: `chain.rs` walks each main from its first step through the ... | MAJOR | Quests |
| QST-300 | The static quest chain check stalls a step finished on an item giving that no begin ... | MAJOR | Quests |
| QST-282 | Accept conds read a blank param as 0: the loader sizes every accept cond to five params ... | MAJOR | Quests |
| QST-283 | An accept row's finish execs: a `Server/QuestAccept.json` row may carry `finishExec` ... | MAJOR | Quests |
| QST-286 | The client touchpoint pass over QST-279's touchpoint kinds: each kind is traced from the ... | MAJOR | Quests |
| QST-287 | An accept cond with no handler (a type this build does not know, or one with no official ... | MAJOR | Quests |
| QST-288 | Group var writers: `Server/GroupQuestVarWriter.json`, an optional server resource holding ... | MAJOR | Quests |
| QST-90 | Quest accept audit B2 (P0): mains 371, 398, 1029 and 11014 take official 3.4's accept ... | MAJOR | Quests |
| QST-91 | Quest accept audit B3 (P1): the post-3.4 AQ mains official 3.4 does not hold, reshaped by ... | MAJOR | Quests |
| QST-92 | Quest accept audit B4 (P1): the post-3.4 LQ mains official 3.4 does not hold, reshaped by ... | MAJOR | Quests |
| QST-93 | Quest accept audit B5 (P2): the post-3.4 IQ and EQ mains official 3.4 does not hold ... | MAJOR | Quests |
| QST-94 | Quest accept audit B6 (P3): the post-3.4 WQ mains official 3.4 does not hold, reshaped by ... | MAJOR | Quests |
| QST-276 | Quest accept audit B7: a step whose finish or fail talks branch, each beginning only on ... | MAJOR | Quests |
| QST-278 | Quest accept audit B9 and B10: a step whose anchors the rows chain one after another is ... | MAJOR | Quests |
| QST-280 | Quest accept audit B11: a post-3.4 Archon or story main whose first step had no accept ... | MAJOR | Quests |
| QST-95 | The open list: every main left open by B1 to B6 and the 881 hint-only mains, written into ... | MAJOR | Quests |
| QST-96 | Rows from 079's quest accept entry replace derived rows, and a sample of derived mains ... | MAJOR | Quests |
| QST-258 | No accept cycle outside the known list: `formula::accept_cycle` finds the step accepts ... | MAJOR | Quests |
| QST-281 | Quest accept audit B12: a post-3.4 step finished on an item giving that nothing opens ... | MAJOR | Quests |
| QST-299 | Quest accept audit B15: R9 again over the accept rows written after B12, so a post-3.4 ... | MAJOR | Quests |
| QST-284 | Quest accept audit B13: the steps of one `subIdSet` that the rules split are co-accepted ... | MAJOR | Quests |
| QST-285 | Quest accept audit B14: 13 non-blocking post-3.4 mains whose anchors B11 gave rows take ... | MAJOR | Quests |
| QST-97 | Talking to an NPC (`NpcTalkReq`, official `PlayerTalkComp::onTalk`) runs the talk's ... | MAJOR | Quests |
| QST-98 | Talk execs set, add or subtract quest vars, global vars and commission vars, and ... | MAJOR | Quests |
| QST-99 | Talk execs `NOTIFY_GROUP_LUA` (each group's scene found, the talk failing at the first ... | MAJOR | Quests |
| QST-100 | The talk exec `TRANS_SCENE_DUMMY_POINT` moves the player to a named dummy point or a 7.2 ... | MAJOR | Quests |
| QST-101 | Met NPCs and finished talks are saved and sent in the burst (`MetNpcIdListNotify`, then ... | MAJOR | Quests |
| QST-294 | Meeting an NPC (`MeetNpcReq`, official `onMeetNpcReq`) records the NPC row's `firstMetId` ... | MAJOR | Quests |
| QST-227 | The 3.4 talk execs `SET_GADGET_STATE` (347 7.2 talks) and `TRANSFER` (no 7.2 use) run as ... | MAJOR | Quests |
| QST-257 | The post-3.4 talk exec `CHANGE_OPENSTATE` (2 7.2 talks, open state 6328 to 0 or 1) sets ... | MAJOR | Quests |
| QST-102 | The post-3.4 talk execs `NOTIFY_GROUP_LUA_TALK_FINISH` (a group event 3.4 lacks) ... | MAJOR | Quests |
| QST-301 | Anecdotes: `AnecdoteGetDataReq` is answered with every `AnecdoteExcelConfigData` anecdote ... | MAJOR | Quests |
| QST-103 | A bargain step starts a haggle (`START_BARGAIN`, `BargainStartNotify` with the expected ... | MAJOR | Quests |
| QST-104 | An offer (`BargainOfferPriceReq`, official `offerPrice`): an offer below the limit costs ... | MAJOR | Quests |
| QST-105 | `GetBargainDataReq` and `GetAllActivatedBargainDataReq` answer the running bargains' ... | MAJOR | Quests |
| QST-259 | The bargain objective `ITEM_LESS_THAN_BARGAIN` (official ... | MAJOR | Quests |
| QST-106 | Handing items to an NPC (`ItemGivingReq`, official order): exact, group and vague group ... | MAJOR | Quests |
| QST-107 | Givings start and stop with their quests (`ACTIVE_ITEM_GIVING`, `DEACTIVE_ITEM_GIVING` ... | MAJOR | Quests |
| QST-108 | Gadget givings: a group script activates a giving on a gadget (`ActiveGadgetItemGiving` ... | MAJOR | Quests |
| QST-109 | Taking a gadget giving back (`TakeBackGivingItemReq`) returns its materials and raises ... | MAJOR | Quests |
| QST-110 | A parent's deduction pages open their default words on its first accept; interpreting a ... | MAJOR | Quests |
| QST-111 | A clue with two partners keeps the partner the player linked (7.2's associate list, sent ... | MAJOR | Quests |
| QST-112 | Naming a character in a quest (`QuestRenameAvatarReq`, official `onQuestRenameAvatarReq` ... | MAJOR | Quests |
| QST-127 | The random task reward counter (official `getRewardNum` and `updateRewardNum`) is kept ... | MAJOR | Quests |
| QST-128 | Random tasks spawn while roaming (`AddRandTaskInfoNotify` with their groups), pay under ... | MAJOR | Quests |
| QST-129 | The co-op story page lists opening chapters by begin time with their 1-based lock reasons ... | MAJOR | Quests |
| QST-130 | Starting a point (`StartCoopPointReq`): the start point runs its coop from the coop ... | MAJOR | Quests |
| QST-298 | Hangout pictures (`CoopCGExcelConfigData`): an unlocked chapter lists its pictures with ... | MAJOR | Quests |
| QST-131 | Saving at a save point (`SaveMainCoopReq`) replaces the running coop, moves its watchers ... | MAJOR | Quests |
| QST-132 | Confirming an ending (`FinishMainCoopReq`) needs an end save point reached from the ... | MAJOR | Quests |
| QST-232 | A confirmed ending finishes its end point and is counted on the chapter's endings list. | MAJOR | Quests |
| QST-133 | Cancelling a hangout's progress (`CancelCoopTaskReq`) sends the coop `INVALID` and ... | MAJOR | Quests |
| QST-134 | Points finish by their end quests and the current point follows a quest start ... | MAJOR | Quests |
| QST-135 | Hangout dialogue saves (`SaveCoopDialogReq`) are answered with both ids and retcode 0 and ... | MAJOR | Quests |
| QST-136 | The Story Quests page (`PersonalLineAllDataReq`) sorts lines into unlockable, ongoing and ... | MAJOR | Quests |
| QST-137 | Unlocking a line (`UnlockPersonalLineReq`, checks in official order: 8006, 8005, 8007) ... | MAJOR | Quests |
| QST-138 | Rewarded commissions count toward a story key (prop 10041) while lines are open. | MAJOR | Quests |
| QST-233 | Eight counted commissions redeem one story key (`RedeemLegendaryKeyReq`, 7.2 21489), up ... | MAJOR | Quests |
| PRO-83 | Quest item givings and bargains decode: `ItemGivingReq` (3192, giving 2, guid map 7 ... | MAJOR | Quests |
| PRO-84 | Story quest lines decode: `PersonalLineAllDataRsp` (unlockable lines 10, ongoing 13) and ... | MAJOR | Quests |
| PRO-85 | Sealed cutscene keys decode: `GetParentQuestVideoKeyReq` (2974, quest 2) and `Rsp` (9768) ... | MAJOR | Quests |
| PRO-86 | `TribalChapterDataNotify` (27792, row id 2, state 14) and `TribalChapterUpdateNotify` ... | MAJOR | Quests |
| PRO-87 | The Sumeru deduction pages decode: `InterpretInferenceWordReq` (22523) ... | MAJOR | Quests |
| PRO-88 | Hangout requests decode: `UnlockCoopChapterReq` (687, chapter 2) ... | MAJOR | Quests |
| PRO-89 | `SaveCoopDialogReq` and its `Rsp` have 7.2 commands, so a hangout dialog choice is saved. ... | MAJOR | Quests |
| PRO-90 | `AddAranaraCollectionNotify` (870) carries the old state at 8 and the new at 12. | MAJOR | Quests |
| PRO-92 | `QuestProgressUpdateNotify` carries `fail_progress_list`, so the quest failure counter ... | MAJOR | Quests |
| PRO-164 | `ChapterStateNotify` (21105) carries `need_player_level` and `need_begin_time`, so a ... | MAJOR | Quests |
| PRO-165 | A quest time var change reaches the 7.2 client, which lacks ... | MAJOR | Quests |
| PRO-166 | `RedeemLegendaryKeyReq` has a 7.2 command (21489, empty; its `Rsp` is 25939), so a Story ... | MAJOR | Quests |
| PRO-228 | The quest list and quest vars decode on their 7.2 ids: `QuestListNotify` (7876) ... | MAJOR | Quests |
| PRO-229 | Quest-made entities and the quest teleport reply decode on their 7.2 ids ... | MAJOR | Quests |
| PRO-230 | NPC talks decode on their 7.2 ids: `NpcTalkReq` (28616), `NpcTalkRsp` (20221) ... | MAJOR | Quests |
| PRO-323 | Meeting an NPC decodes on its 7.2 id: `MeetNpcReq` (25332, npc 8), answered by ... | MAJOR | Quests |
| PRO-231 | The rest of the bargain messages decode on their 7.2 ids: `BargainStartNotify` (22198) ... | MAJOR | Quests |
| PRO-232 | The deduction replies decode on their 7.2 ids: `AssociateInferenceWordRsp` (29444) ... | MAJOR | Quests |
| PRO-233 | Story quest line and tribal chapter updates decode on their 7.2 ids ... | MAJOR | Quests |
| PRO-234 | The rest of the hangout messages decode on their 7.2 ids: `CancelCoopTaskRsp` (3565) ... | MAJOR | Quests |
| PRO-235 | Item giving records decode on their 7.2 ids: `GivingRecordNotify` (27680) ... | MAJOR | Quests |
| PRO-324 | The anecdote messages decode on their 7.2 ids: `AnecdoteGetDataReq` (29625) answered on ... | MAJOR | Quests |

### Daily commissions

| ID | Name | Class | Component |
|---|---|---|---|
| QST-113 | Commissions refresh once per day (official `PlayerDailyTaskComp`): at the daily reset, at ... | MAJOR | Daily commissions |
| QST-114 | Later refreshes draw from the common pool of `Server/DailyTaskPool.json` in official ... | MAJOR | Daily commissions |
| QST-115 | A commission starts: its scene groups register as dynamic groups (WLD-114) with the ... | MAJOR | Daily commissions |
| QST-116 | Commission progress counts only in the owner's own world and the task's groups, by its ... | MAJOR | Daily commissions |
| QST-117 | A finished commission's groups unregister 1800 s later, or at once when the player leaves. | MAJOR | Daily commissions |
| QST-118 | The daily bonus: with four of the day's commissions done, Katheryne's reward talk (or ... | MAJOR | Daily commissions |
| QST-119 | The commission screen's city filter (`DailyTaskFilterCityReq`) must name an open city and ... | MAJOR | Daily commissions |
| QST-120 | Commission vars and execs: the var execs and talk execs write task vars ... | MAJOR | Daily commissions |
| QST-121 | The commission burst sends the unlocked cities, the daily data, the task vars and the ... | MAJOR | Daily commissions |
| QST-228 | A finished commission runs its row's finish actions (`Server/DailyTaskFinishExec.json`) ... | MAJOR | Daily commissions |
| QST-229 | The next refresh issues the sure pool after the custom pool (what does not fit stays for ... | MAJOR | Daily commissions |
| QST-230 | A quest task that reached its row's `cycleCount` is not drawn again; a pool left with no ... | MAJOR | Daily commissions |
| QST-275 | The console's `dailytask set <daily_task_id...>` (official GM `DAILYTASK CLEAR`, then ... | MAJOR | Daily commissions |
| QST-122 | The handbook's commission page shows the encounter point bar ... | MAJOR | Daily commissions |
| QST-123 | Points are earned in the player's own world on their own day: opened chests by the `_Lv` ... | MAJOR | Daily commissions |
| QST-124 | A full stage is claimed on the page (`DailyAttendanceTakeRewardReq`, or the flagged score ... | MAJOR | Daily commissions |
| QST-125 | Spending resin releases the long-term store onto the bar, one stage per 30 resin, no more ... | MAJOR | Daily commissions |
| QST-126 | The daily reset empties the bar and its claims and keeps the long-term store. | MAJOR | Daily commissions |
| QST-231 | The encounter point max, stage count, resin release and source amounts come from the ... | MAJOR | Daily commissions |
| PRO-100 | Commissions decode: `DailyTaskFilterCityReq` (4468, city 14) with `Rsp` (27919) ... | MAJOR | Daily commissions |
| PRO-239 | The rest of the commission messages decode on their 7.2 ids: `DailyTaskProgressNotify` ... | MAJOR | Daily commissions |

### Domains, ley lines and bosses

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-202 | A domain can be entered only at its `limitLevel`; co-op entry follows the row's ... | MAJOR | Domains, ley lines and bosses |
| ACC-203 | A domain success counts for the day (cleared at the daily reset) and the domain list ... | MAJOR | Domains, ley lines and bosses |
| ACC-204 | A first solo clear grants the domain's first pass reward once (through mail when the bag ... | MAJOR | Domains, ley lines and bosses |
| ACC-205 | Weekly bosses cost half resin (rounded up) for the week's first three claims; the entry ... | MAJOR | Domains, ley lines and bosses |
| ACC-206 | Open-world boss chest takes are counted per chest per week (restarting in a new week) and ... | MAJOR | Domains, ley lines and bosses |
| ACC-207 | Domain rosters and daily domains rotate by time in the daily zone (a roster's pool for ... | MAJOR | Domains, ley lines and bosses |
| WLD-233 | A ley line blossom's chest appears with its blossom info (the row's chest gadget), and ... | MAJOR | Domains, ley lines and bosses |
| WLD-234 | Condensed, Fragile or Transient Resin, or the day's resin price in Primogems, claims a ... | MAJOR | Domains, ley lines and bosses |
| WLD-235 | The 7.2 double claim spends 40 Original Resin for two rolls; more than two claims, or a ... | MAJOR | Domains, ley lines and bosses |
| WLD-236 | A free blossom chest costs nothing and refuses condensed resin. | MAJOR | Domains, ley lines and bosses |
| WLD-237 | In co-op each qualified player claims a blossom once and the chest stays 10 s after the ... | MAJOR | Domains, ley lines and bosses |
| WLD-238 | A blossom chest comes back with its claims and life timer after its group reloads, also ... | MAJOR | Domains, ley lines and bosses |
| WLD-397 | Ley line blossom chest claims under a Reunion privilege or an op activity bonus ... | MAJOR | Domains, ley lines and bosses |
| WLD-239 | A world boss's chest outside dungeons activates on the boss's death (or waits up to 300 ... | MAJOR | Domains, ley lines and bosses |
| WLD-240 | Weekly bosses show the weekly discount (half resin) in the chest dialog for the first ... | MAJOR | Domains, ley lines and bosses |
| WLD-241 | Boss chests outside dungeons take Original Resin only: the 7.2 client's boss chest dialog ... | MAJOR | Domains, ley lines and bosses |
| WLD-242 | General reward gadgets (a camp's reward, an event's reward point) show their qualified ... | MAJOR | Domains, ley lines and bosses |
| WLD-243 | Reward points hold a co-op reward for its remaining players until the reserved time, so a ... | MAJOR | Domains, ley lines and bosses |
| WLD-297 | A domain's reward statue shows as already claimed after leaving its view or relogging ... | MAJOR | Domains, ley lines and bosses |
| DUN-1 | A group script starts a challenge (`DungeonChallengeBeginNotify` with its composed ... | MAJOR | Domains, ley lines and bosses |
| DUN-73 | A challenge start is refused for an index already running in the group, an unknown id, a ... | MAJOR | Domains, ley lines and bosses |
| DUN-2 | A challenge's time limit runs on a 200 ms scene-clock timer: it fails once when the time ... | MAJOR | Domains, ley lines and bosses |
| DUN-3 | A script stop raises its event without a record, a pause finishes with a pause banner and ... | MAJOR | Domains, ley lines and bosses |
| DUN-4 | View rules: the last viewer leaving fails the challenge, a guest leaving view keeps it ... | MAJOR | Domains, ley lines and bosses |
| DUN-5 | `DungeonInterruptChallengeReq` interrupts a running challenge from the client (official ... | MAJOR | Domains, ley lines and bosses |
| DUN-74 | A running challenge grants its row's `teamAbilityGroupList` groups to the team (32 ... | MAJOR | Domains, ley lines and bosses |
| DUN-75 | `ActiveChallenge` and `StartChallenge` first fail every challenge of the groups the ... | MAJOR | Domains, ley lines and bosses |
| DUN-76 | `SetChallengeEventMark` and the marked challenge raise `ChallengeMarked` (official ... | MAJOR | Domains, ley lines and bosses |
| DUN-6 | Kill conditions: kill count (its group, or every monster with group 0), kill a given ... | MAJOR | Domains, ley lines and bosses |
| DUN-7 | Team conditions: `SURVIVE` fails only once the whole team is dead (any life state but ... | MAJOR | Domains, ley lines and bosses |
| DUN-8 | `CHALLENGE_DIE_LESS_IN_TIME` at a difficulty selector: picking a difficulty adds its ... | MAJOR | Domains, ley lines and bosses |
| DUN-113 | The 7.2 arena level start (official 3.4 `startArenaChallengeLevel` over two 7.2-only ... | MAJOR | Domains, ley lines and bosses |
| DUN-9 | `CHALLENGE_GUARD_HP` fails when the guarded gadget falls below its percent or dies, and ... | MAJOR | Domains, ley lines and bosses |
| DUN-10 | `CHALLENGE_MONSTER_DAMAGE_COUNT` adds whole damage the active avatar deals to the group's ... | MAJOR | Domains, ley lines and bosses |
| DUN-11 | Trigger and Lua conditions: a trigger condition counts only its tag (untagged counts ... | MAJOR | Domains, ley lines and bosses |
| DUN-12 | Server-only challenge counting (what each group's exploding-barrel or controller-fed ... | MAJOR | Domains, ley lines and bosses |
| DUN-77 | The reaction count types count reactions on a monster of the challenge's own group ... | MAJOR | Domains, ley lines and bosses |
| DUN-78 | `FREEZE_ENEMY_IN_TIME` (official `ChallengeCondFreezeEnemyInTime`) succeeds once enough ... | MAJOR | Domains, ley lines and bosses |
| DUN-79 | `SHEILD_ABSORB_DAMAGE_COUNT` (official `ChallengeCondSheildAbsorbDamageCount`, condition ... | MAJOR | Domains, ley lines and bosses |
| DUN-80 | The `DownLess`, `BeatenLess` and `FlightGetBadge` conditions (roadmap M3 names the first ... | MAJOR | Domains, ley lines and bosses |
| DUN-13 | A father challenge starts its children, adds child successes to its points up to the ... | MAJOR | Domains, ley lines and bosses |
| DUN-14 | A wipe fails a `fail_on_wipe` father before its survive child; a child flagged ... | MAJOR | Domains, ley lines and bosses |
| DUN-111 | A child challenge whose row sets `isSettleWhenAllRelatedPlayerExitSightAsChild` fails ... | MAJOR | Domains, ley lines and bosses |
| DUN-15 | The 7.2 row byte of `isSuccessWhenNotSettled` is 0x59 (`MOBCJOBPEDF`) and each of the ... | MAJOR | Domains, ley lines and bosses |
| DUN-16 | A finish with a record type keeps the best value per group challenge ... | MAJOR | Domains, ley lines and bosses |
| DUN-17 | `DungeonEntryInfoReq` lists an entrance's dungeons (its `dungeonIds` with a row, then the ... | MAJOR | Domains, ley lines and bosses |
| DUN-81 | A third `DungeonEntryInfoReq` within a second answers `FREQUENT`; a second after the ... | MAJOR | Domains, ley lines and bosses |
| DUN-18 | A live quest's dungeon is listed first and selected at its entrance point (by start time ... | MAJOR | Domains, ley lines and bosses |
| DUN-19 | Weekly trial entrances list and admit only the dungeons of the roster's open pool for the ... | MAJOR | Domains, ley lines and bosses |
| DUN-20 | `PlayerEnterDungeonReq` checks official `checkDungeonExists` (a live quest's dungeon at ... | MAJOR | Domains, ley lines and bosses |
| DUN-21 | An entrance hides a difficulty until its previous dungeon is passed (official ... | MAJOR | Domains, ley lines and bosses |
| DUN-109 | The main world's explore entrances (3.4 entry types 1 to 6) follow official 3.4's explore ... | MAJOR | Domains, ley lines and bosses |
| DUN-110 | The rest of official 3.4's explore state reaches the client: `GetScenePointRsp`'s ... | MAJOR | Domains, ley lines and bosses |
| DUN-22 | `GetDailyDungeonEntryInfoReq` lists the unlocked handbook entrances by config id from any ... | MAJOR | Domains, ley lines and bosses |
| DUN-23 | Entering a dungeon creates its instance in the host's world (one per dungeon scene per ... | MAJOR | Domains, ley lines and bosses |
| DUN-112 | A dungeon without an arrival lands at its scene script's first `born_point_list` point ... | MAJOR | Domains, ley lines and bosses |
| DUN-24 | A plot dungeon is refused to the host in co-op (official `enterDungeon`), and a guest ... | MAJOR | Domains, ley lines and bosses |
| DUN-82 | A guest cannot enter a dungeon from the host's world alone (`MP_IN_MP_MODE` while the ... | MAJOR | Domains, ley lines and bosses |
| DUN-83 | A single-player dungeon takes no second player, and a run only one player joined counts ... | MAJOR | Domains, ley lines and bosses |
| DUN-84 | `[game.dungeon] single_only_in_co_op` (off by default) refuses single-player dungeons and ... | MAJOR | Domains, ley lines and bosses |
| DUN-25 | Quitting a dungeon from the pause menu returns the player to the entrance (the return ... | MAJOR | Domains, ley lines and bosses |
| DUN-85 | Without `is_quit_immediately` a lone player's running run settles and the row's quit ... | MAJOR | Domains, ley lines and bosses |
| DUN-86 | A logout inside a running single-player run cancels it, and the next login starts at the ... | MAJOR | Domains, ley lines and bosses |
| DUN-26 | A quit from a dungeon scene with no run (a GM teleport into it) still leaves for the ... | MAJOR | Domains, ley lines and bosses |
| DUN-27 | A won single-player run whose row has `passJumpDungeon` moves straight on to that dungeon ... | MAJOR | Domains, ley lines and bosses |
| DUN-28 | Restart in place (`DungeonRestartReq`, 7.2 cmd 7857): the instance resets (groups started ... | MAJOR | Domains, ley lines and bosses |
| DUN-87 | A restart is refused for a daily run before its success, while a member is in transfer ... | MAJOR | Domains, ley lines and bosses |
| DUN-88 | The die prompt's replay is refused while a co-op run still has revives left. | MAJOR | Domains, ley lines and bosses |
| DUN-29 | A co-op restart asks every player (official `startRestartInviteFlow`, the owner agreed) ... | MAJOR | Domains, ley lines and bosses |
| DUN-30 | Dungeon monsters spawn at their script level plus the row's level revise (a dynamic level ... | MAJOR | Domains, ley lines and bosses |
| DUN-31 | Pass rules (`DungeonPassExcelConfigData`, official `checkDungeonResult`) ... | MAJOR | Domains, ley lines and bosses |
| DUN-32 | Script settles: `CauseDungeonSuccess` and `CauseDungeonFail` settle a created or running ... | MAJOR | Domains, ley lines and bosses |
| DUN-33 | Dungeon definitions resolve the dungeon row with its pass row (unknown types `Other`, an ... | MAJOR | Domains, ley lines and bosses |
| DUN-89 | `DungeonDataNotify` (end time, monster count, level config ids) is sent before ... | MAJOR | Domains, ley lines and bosses |
| DUN-90 | `DungeonReviseLevelNotify` tells each arrival the dungeon and its level revise (official ... | MAJOR | Domains, ley lines and bosses |
| DUN-91 | An `ITEM_USE_ADD_DUNGEON_COND_TIME` item (7.2's maze time items 2026 and 2027, used on ... | MAJOR | Domains, ley lines and bosses |
| DUN-92 | Dungeons whose group scripts require a stubbed common Lua module pass by script (the ... | MAJOR | Domains, ley lines and bosses |
| DUN-114 | Dungeon level entity configs (official `tryAddLevelConfigBeforeNotify` over ... | MAJOR | Domains, ley lines and bosses |
| DUN-34 | A whole-party death in a dungeon shows the die prompt (`DungeonPlayerDieNotify` with the ... | MAJOR | Domains, ley lines and bosses |
| DUN-93 | A dungeon revive is refused inside the interval, when none are left, or once the team ... | MAJOR | Domains, ley lines and bosses |
| DUN-94 | A row with `isBanDieOptionReviveAfterSettle` refuses the die prompt's revive after the ... | MAJOR | Domains, ley lines and bosses |
| DUN-35 | The die prompt's give up fails the dungeon and quits (at once with `is_quit_immediately` ... | MAJOR | Domains, ley lines and bosses |
| DUN-36 | A void-out with HP left (official `reviveBySlip`, the client's `DungeonPlayerDieReq` with ... | MAJOR | Domains, ley lines and bosses |
| DUN-37 | Way points and slip revive points activate by client request or the script's ... | MAJOR | Domains, ley lines and bosses |
| DUN-118 | A revive at a dungeon way or slip point first refreshes each group the point lists ... | MAJOR | Domains, ley lines and bosses |
| DUN-119 | A whole party with no HP left after the run has settled gets no die prompt: the player ... | MAJOR | Domains, ley lines and bosses |
| DUN-38 | `DungeonPlayerDieNotify` names the murderer on 7.2: its entity id (7.2 field 4) and its ... | MAJOR | Domains, ley lines and bosses |
| DUN-39 | A settle (success, fail, cancel) happens once: the fallen revive on a success ... | MAJOR | Domains, ley lines and bosses |
| DUN-40 | A timed dungeon challenge that runs out shows the challenge-failed banner without ... | MAJOR | Domains, ley lines and bosses |
| DUN-41 | A failed domain or Abyss chamber shows the strengthen advice screen ... | MAJOR | Domains, ley lines and bosses |
| DUN-42 | A cleared domain's reward tree (`RewardStatue`, active state 401) is claimed once per ... | MAJOR | Domains, ley lines and bosses |
| DUN-43 | Stand-in resins claim three rolls where the row costs exactly 20 Original Resin: one ... | MAJOR | Domains, ley lines and bosses |
| DUN-95 | The reward tree's Replenish uses Fragile Resin (+60 Original Resin) when the player holds ... | MAJOR | Domains, ley lines and bosses |
| DUN-44 | Boss chests inside dungeon scenes (weekly bosses) open for their resin with the boss's ... | MAJOR | Domains, ley lines and bosses |
| DUN-96 | Reward tree claims under a Reunion privilege or an op activity bonus ... | MAJOR | Domains, ley lines and bosses |
| DUN-45 | The co-op domain lobby (official `DungeonCandidateTeam`): only the host in co-op creates ... | MAJOR | Domains, ley lines and bosses |
| DUN-97 | Lobby slots follow the player count: two each for two players, the leader two of three ... | MAJOR | Domains, ley lines and bosses |
| DUN-98 | The leader can kick a member; the team info goes out before the leave notify. | MAJOR | Domains, ley lines and bosses |
| DUN-99 | Entering the lobby's dungeon needs every member ready, no avatar chosen twice and every ... | MAJOR | Domains, ley lines and bosses |
| DUN-46 | An accept away from the entrance (another scene, or beyond the invite distance) moves the ... | MAJOR | Domains, ley lines and bosses |
| DUN-47 | The lobby dissolves cleanly: the leader leaving, disconnecting or entering another ... | MAJOR | Domains, ley lines and bosses |
| DUN-48 | Inside a co-op domain each member fields exactly the avatars picked on the lobby panel ... | MAJOR | Domains, ley lines and bosses |
| DUN-49 | The candidate team's activity and gallery checks (an activity dungeon's lobby): the ... | MAJOR | Domains, ley lines and bosses |
| DUN-50 | `DungeonCandidateTeamInviteNotify` carries its deadline on 7.2 (field 14, recovered ... | MAJOR | Domains, ley lines and bosses |
| DUN-116 | `dungeonteam <dungeon_id>` (a GM stand-in, not official): the host in co-op forms a ready ... | MAJOR | Domains, ley lines and bosses |
| DUN-51 | A persistent dungeon (scene subtype `SCENE_SUB_TYPE_PERSISTENT_DUNGEON`) keeps its ... | MAJOR | Domains, ley lines and bosses |
| FEA-128 | Each city's due blossom refreshes are placed on a camp at login ... | MAJOR | Domains, ley lines and bosses |
| FEA-129 | Blossom refresh conds: 7.2's `UNLOCK_ANY_AREA_IN_CITY` holds once any level 1 area of the ... | MAJOR | Domains, ley lines and bosses |
| FEA-130 | A guest entering the owner's world gets the owner's blossoms ... | MAJOR | Domains, ley lines and bosses |
| FEA-131 | At the camp, the group loads into its camp suite and the outcrop (Wealth or Revelation) ... | MAJOR | Domains, ley lines and bosses |
| FEA-132 | The finished camp's chest (`CreateBlossomChestByGroupId`) appears for every player in the ... | MAJOR | Domains, ley lines and bosses |
| FEA-133 | Blossom chest double claim: see WLD-235. | MAJOR | Domains, ley lines and bosses |
| FEA-134 | A claimed camp moves once its claims reach the count, otherwise it starts its next round ... | MAJOR | Domains, ley lines and bosses |
| FEA-135 | Island blossoms finish into the bag (`TO_BAG`): one roll to each player whose avatar ... | MAJOR | Domains, ley lines and bosses |
| FEA-136 | Opening the camp guide (`OpenBlossomCircleCampGuideNotify`) marks only the named camps. | MAJOR | Domains, ley lines and bosses |
| FEA-137 | Blossom watchers: `TRIGGER_OPEN_BLOSSOM_CHEST`, `FINISH_BLOSSOM_PROGRESS` ... | MAJOR | Domains, ley lines and bosses |
| FEA-138 | The `TRIGGER_FINISH_BLOSSOM_GROUP_VARIABLE_GT` watcher (four 7.2 activity watcher rows ... | MAJOR | Domains, ley lines and bosses |
| FEA-139 | Blossom camps and records are saved on the world owner (`feature-exploration/blossom`). | MAJOR | Domains, ley lines and bosses |
| PRO-98 | Offerings and blossoms decode: `OfferingInteractReq` (8367, offering 2) ... | MAJOR | Domains, ley lines and bosses |
| PRO-99 | `GadgetInteractReq` (1891) carries `claim_times` at 1, `resin_cost_type` at 6 with the ... | MAJOR | Domains, ley lines and bosses |
| PRO-244 | The rest of the ley line blossom messages decode on their 7.2 ids ... | MAJOR | Domains, ley lines and bosses |
| PRO-249 | The domain entry list reply decodes on their 7.2 ids: `GetDailyDungeonEntryInfoRsp` ... | MAJOR | Domains, ley lines and bosses |
| PRO-106 | `DungeonEntryInfoReq` (23010) carries the entrance point at 9 and the scene at 10. | MAJOR | Domains, ley lines and bosses |
| PRO-107 | Continue Challenge decodes: the empty `DungeonRestartReq` (7857) with `Rsp` (9666) ... | MAJOR | Domains, ley lines and bosses |
| PRO-108 | `ChallengeRecordNotify` (28097) carries `challenge_record_type` at 7 and `best_value` at ... | MAJOR | Domains, ley lines and bosses |
| PRO-109 | The co-op candidate team decodes: `DungeonCandidateTeamInviteReq` (28226, uids packed ... | MAJOR | Domains, ley lines and bosses |
| PRO-310 | `DungeonReviseLevelNotify` (7864) carries `revise_level` at 3 and `scene_level` at 12 ... | MAJOR | Domains, ley lines and bosses |
| PRO-256 | Entering and leaving domains decode on their 7.2 ids: `PlayerEnterDungeonReq` (28317) ... | MAJOR | Domains, ley lines and bosses |
| PRO-257 | Domain checkpoints and death options decode on their 7.2 ids ... | MAJOR | Domains, ley lines and bosses |
| PRO-258 | The rest of the co-op candidate team messages decode on their 7.2 ids ... | MAJOR | Domains, ley lines and bosses |
| PRO-259 | Challenges decode on their 7.2 ids: `ChallengeDataNotify` (3386) ... | MAJOR | Domains, ley lines and bosses |

### Spiral Abyss

| ID | Name | Class | Component |
|---|---|---|---|
| DUN-52 | The current Abyss schedule is the open excel window (an operator override window first ... | MAJOR | Spiral Abyss |
| DUN-100 | `TowerBriefDataNotify` in the login burst counts the stars of the schedule floors only. | MAJOR | Spiral Abyss |
| DUN-101 | The Spiral Abyss is always open: 7.2 has no open state row for it. | MAJOR | Spiral Abyss |
| DUN-53 | A floor opens once every level of the previous floor is passed with its unlock star count ... | MAJOR | Spiral Abyss |
| DUN-54 | The period rollover clears the schedule floors (9 to 12), keeps the entrance floors, and ... | MAJOR | Spiral Abyss |
| DUN-102 | At the rollover a run on a schedule floor resets once it is out of its level, while a run ... | MAJOR | Spiral Abyss |
| DUN-55 | The Abyss record handbook (`TowerRecordHandbookReq`) lists finished periods with their ... | MAJOR | Spiral Abyss |
| DUN-56 | The tower state (records, summaries, the run, the daily offers, the kept overworld ... | MAJOR | Spiral Abyss |
| DUN-115 | A period's first Abyss menu open reads the last period past the corridor once (official ... | MAJOR | Spiral Abyss |
| DUN-57 | `TowerTeamSelectReq` checks the teams (the floor's team count, no empty or oversized ... | MAJOR | Spiral Abyss |
| DUN-103 | A second team select within 3 s is `FREQUENT`, and a select inside a level is refused and ... | MAJOR | Spiral Abyss |
| DUN-58 | `TowerEnterLevelReq` enters the level (070's checks, then 050's entry with the level ... | MAJOR | Spiral Abyss |
| DUN-104 | A double press on a chamber's enter loads it once. | MAJOR | Spiral Abyss |
| DUN-105 | A refused Abyss entry goes back to the level still live, else to the chosen teams, and ... | MAJOR | Spiral Abyss |
| DUN-106 | A guest's world refuses Abyss entry. | MAJOR | Spiral Abyss |
| DUN-59 | Blessings: each offer list gives one weighted pick, cached per level for the day (a new ... | MAJOR | Spiral Abyss |
| DUN-60 | `TowerSurrenderReq` inside a chamber cancels the level and resets the run (outside a ... | MAJOR | Spiral Abyss |
| DUN-61 | A chamber scene takes the level's monster level and star conditions: on each arrival the ... | MAJOR | Spiral Abyss |
| DUN-62 | Moving on: the next chamber or a retry keeps the spire return point and cancels the old ... | MAJOR | Spiral Abyss |
| DUN-63 | A lasting blessing pick is kept for every arrival; an immediate one (a heal) is put on ... | MAJOR | Spiral Abyss |
| DUN-64 | Half change on two-team floors (official `forceSetUpTowerTeam`, the script's ... | MAJOR | Spiral Abyss |
| DUN-117 | The run's record names its half (official `cur_tower_team_id`): every entry the dungeon ... | MAJOR | Spiral Abyss |
| DUN-65 | Combat ends (`ServerCombatEndNotify`): the half change (`COMBAT_END_TOWER_HALF_LEVEL_END` ... | MAJOR | Spiral Abyss |
| DUN-66 | Mirror avatars as state: entering keeps the overworld HP and energy and starts every team ... | MAJOR | Spiral Abyss |
| DUN-67 | The run tracks hurt marks (a damaging hit on the run's avatar, every hurt gadget; a retry ... | MAJOR | Spiral Abyss |
| DUN-68 | A chamber settle joins its stars (the best bits per level kept), grants the first-pass ... | MAJOR | Spiral Abyss |
| DUN-107 | The last chamber of a floor opens the next floor and names it when the stars allow ... | MAJOR | Spiral Abyss |
| DUN-108 | A stale settle attempt changes nothing. | MAJOR | Spiral Abyss |
| DUN-69 | A failed chamber keeps the records and the level, so it can be entered again with the ... | MAJOR | Spiral Abyss |
| DUN-70 | A pass past the entrance floors counts every team avatar's reveal once and merges the ... | MAJOR | Spiral Abyss |
| DUN-71 | Floor star chests (`TowerGetFloorStarRewardReq`) claim every reached tier at once (reward ... | MAJOR | Spiral Abyss |
| DUN-72 | A chamber pass reports to the watchers (`TOWER_STARS_NUM` with the stars it added ... | MAJOR | Spiral Abyss |
| PRO-112 | The Spiral Abyss requests decode: `TowerAllDataReq` (22477, `is_interact` 7) ... | MAJOR | Spiral Abyss |
| PRO-113 | The Spiral Abyss state decodes: `TowerCurLevelRecord` (floor 8, level 3) ... | MAJOR | Spiral Abyss |
| PRO-260 | The rest of the Spiral Abyss messages decode on their 7.2 ids ... | MAJOR | Spiral Abyss |

### Card game (TCG)

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-212 | Card game matching: a one-player unit checked through the game's `CardGameCheck` (a ... | MAJOR | Card game (TCG) |
| GCG-1 | Opening the deck system (state 3304) grants the initial deck once and opens the starting ... | MAJOR | Card game (TCG) |
| GCG-2 | Invokation exp (item 146 and challenge rewards) levels up through the level table with ... | MAJOR | Card game (TCG) |
| GCG-3 | A `GCGLevelLock` row holds its level until its main quest is finished, raising ... | MAJOR | Card game (TCG) |
| GCG-4 | Invokation level rewards (`GCGGrowthLevelTakeRewardReq` 5850, reply 25925): the level ... | MAJOR | Card game (TCG) |
| GCG-5 | The login burst (rank 6800, after the open checks, slot and tavern character unlocks) ... | MAJOR | Card game (TCG) |
| GCG-6 | A character or action card item (from `give`, a shop buy or a reward) adds the card at ... | MAJOR | Card game (TCG) |
| GCG-7 | A card face item (gold face type 1, platinum 2) unlocks and wears the face ... | MAJOR | Card game (TCG) |
| GCG-8 | Card back and field items unlock them (`GCGDSCardBackUnlockNotify` 8953 ... | MAJOR | Card game (TCG) |
| GCG-9 | A card grant at the card's copy limit is refused (official 12206) and one past it is cut ... | MAJOR | Card game (TCG) |
| GCG-10 | Deck slots unlock by their rule: four at once, the other sixteen by Invokation level ... | MAJOR | Card game (TCG) |
| GCG-11 | Saving a deck (`GCGDSDeckSaveReq`) keeps it with its name; a deck breaking the limits is ... | MAJOR | Card game (TCG) |
| GCG-12 | Renaming a deck (`GCGDSChangeDeckNameReq` 2004) with its cooldown. | MAJOR | Card game (TCG) |
| GCG-13 | Deleting a deck (never the last) and choosing the current deck. | MAJOR | Card game (TCG) |
| GCG-14 | Choosing a deck's card back and field (`GCGDSChangeCardBackReq`, `GCGDSChangeFieldReq` ... | MAJOR | Card game (TCG) |
| GCG-15 | Switching an owned card face on and off (`GCGDSChangeCardFaceReq`). | MAJOR | Card game (TCG) |
| GCG-94 | A deck's sharing code (`GCGDSDeckCodeReq`, built by the client) is answered with success ... | MAJOR | Card game (TCG) |
| GCG-16 | World NPC duels: with 3307 open, a world challenge unlocks on no condition or a finished ... | MAJOR | Card game (TCG) |
| GCG-17 | Boss challenges: with 3306 open, a boss unlocks at its level with the levels that can ... | MAJOR | Card game (TCG) |
| GCG-18 | A quest step that starts a quest duel plays its quest's level while the quest runs. | MAJOR | Card game (TCG) |
| GCG-19 | The reward-checked start (`GCGStartChallengeByCheckRewardReq` 834): refused at once when ... | MAJOR | Card game (TCG) |
| GCG-20 | Every duel kind loads the one card game dungeon (2162) at point 0 with the right table ... | MAJOR | Card game (TCG) |
| GCG-21 | A start whose checks pass gives up an active duel first (official `startSingleGame`), the ... | MAJOR | Card game (TCG) |
| GCG-22 | A deck or rule the engine cannot run is refused at the start with its retcode (12111 for ... | MAJOR | Card game (TCG) |
| GCG-23 | A duel start naming an activity level type (`JOURNEY` 10, `PVE` 11) answers ... | MAJOR | Card game (TCG) |
| GCG-102 | Arena duels (business type `ARENA`): the arena deck (`GCGSetArenaDeckReq`), the start and ... | MAJOR | Card game (TCG) |
| GCG-103 | Card game PvE activity duels (business type `PVE_ACTIVITY`, activity kinds `GCG_PVE` ... | MAJOR | Card game (TCG) |
| GCG-104 | Pick duels: activity journey stages (business type `ACTIVITY_JOURNEY`, level type ... | MAJOR | Card game (TCG) |
| GCG-106 | Heated Battle Mode (activity `GCG_FESTIVAL` 3404): the activity's ... | MAJOR | Card game (TCG) |
| GCG-107 | Heated Battle Mode: Omnipotent Guide (mode `PAIMON`, game 21): both sides start with the ... | MAJOR | Card game (TCG) |
| GCG-108 | Heated Battle Mode: The Profound Purpose of Practice (mode `COST_REDUCTION`, game 22) ... | MAJOR | Card game (TCG) |
| GCG-109 | Heated Battle Mode: Reinforcements (mode `FAST`, game 23): switching is a Fast Action ... | MAJOR | Card game (TCG) |
| GCG-110 | Heated Battle Mode: Sprinting Stratagems (mode `RUSH_PICK`, game 25): the pick, 4 Omni ... | MAJOR | Card game (TCG) |
| GCG-111 | Heated Battle Mode: Tactical Formation (mode `PICK`, game 24): characters picked on the ... | MAJOR | Card game (TCG) |
| GCG-24 | A created duel answers the start and sends the brief (`GCGGameBriefDataNotify` 8691) and ... | MAJOR | Card game (TCG) |
| GCG-85 | The duel brief lists only each seat's characters and their faces, so the VS screen shows ... | MAJOR | Card game (TCG) |
| GCG-25 | A player's operation (`GCGOperationReq`) is forwarded to multi; the resulting message ... | MAJOR | Card game (TCG) |
| GCG-26 | Back to duel after a relog: the client's prompt to continue (`GCGBackToDuelReq`) rejoins ... | MAJOR | Card game (TCG) |
| GCG-27 | The client's ask for the duel (`GCGAskDuelReq`) is answered by multi's board, or refused ... | MAJOR | Card game (TCG) |
| GCG-28 | The settle screen (`GCGSettleNotify` 2722) and its exit option (`GCGSettleOptionReq` ... | MAJOR | Card game (TCG) |
| GCG-29 | Engine output maps onto the base client messages: elements in dice side order (physical ... | MAJOR | Card game (TCG) |
| GCG-96 | Every shown card (new, updated, turned by a henshin, and in the asked board) lists its ... | MAJOR | Card game (TCG) |
| GCG-97 | A defeated character's `GCGMsgCharDie` names its controller with the card, as official ... | MAJOR | Card game (TCG) |
| GCG-98 | A switch an effect makes (Overloaded, a card or skill that switches characters) goes out ... | MAJOR | Card game (TCG) |
| GCG-30 | Technique (vehicle) operations, discover refresh and the change-character-index operation ... | MAJOR | Card game (TCG) |
| GCG-31 | Duel rooms run in multi, partitioned by duel id and sharded over actors: an NPC seat ... | MAJOR | Card game (TCG) |
| GCG-89 | A player disconnected mid-duel can come back within the rule's disconnect timeout; past ... | MAJOR | Card game (TCG) |
| GCG-90 | Giving up a duel ends it for the other side as a win. | MAJOR | Card game (TCG) |
| GCG-32 | Every running room is snapshotted (coalesced writes, retried with backoff) and restored ... | MAJOR | Card game (TCG) |
| GCG-33 | A finished duel's settle reaches each player once, as an offline op appended through ... | MAJOR | Card game (TCG) |
| GCG-112 | A duel's first turn follows its game's `initHand`, as official `GCGPhaseStart`: `SELF` ... | MAJOR | Card game (TCG) |
| GCG-34 | A win finishes each of the level's challenges whose counter the settle meets, once, and ... | MAJOR | Card game (TCG) |
| GCG-35 | Challenges forbidden at the start (their reward refused by the bag) are carried through ... | MAJOR | Card game (TCG) |
| GCG-36 | Character card proficiency: a level kind gains it only on its first win, a tavern win ... | MAJOR | Card game (TCG) |
| GCG-37 | The tavern seating (official `GCGTavernSceneBuilder`): with 3309 open a lone entry ... | MAJOR | Card game (TCG) |
| GCG-38 | The tavern reseats only after the official game-time interval since the last reseat. | MAJOR | Card game (TCG) |
| GCG-39 | Challenging a seated regular plays its level as a `CONST` start (`config_id` the regular ... | MAJOR | Card game (TCG) |
| GCG-40 | Tavern characters (official `GCGTavernChallenge`): free characters join at login with the ... | MAJOR | Card game (TCG) |
| GCG-41 | Tavern characters waiting on their pre-quest, busy during their cond quests, their sit ... | MAJOR | Card game (TCG) |
| GCG-42 | Weekly guests (official `GCGWeekChallenge`, state 3308): a weekly roll of four guests ... | MAJOR | Card game (TCG) |
| GCG-43 | Weekly guests gated by their open condition (`openQuestId`). | MAJOR | Card game (TCG) |
| GCG-44 | Inviting a co-op guest to a duel (`GCGInviteGuestBattleReq` 8032): the checks in official ... | MAJOR | Card game (TCG) |
| GCG-45 | Random card game matching: `check_can_match` (3302, ban, row, punishment, no duel, a ... | MAJOR | Card game (TCG) |
| GCG-46 | Refusing a card game match punishes by `game.gcg.match_punish_secs` (by refuse count ... | MAJOR | Card game (TCG) |
| GCG-47 | A duel is deterministic: the same setup, seed and operations give identical message ... | MAJOR | Card game (TCG) |
| GCG-48 | Phases run as official: the opening five cards each, redraw, choosing the opening ... | MAJOR | Card game (TCG) |
| GCG-86 | Each side done with a shared wait (redraw, opening character, reroll, defeat replacement) ... | MAJOR | Card game (TCG) |
| GCG-91 | Each turn opens with a change from `Main` to `Main` and a combat action ends the turn ... | MAJOR | Card game (TCG) |
| GCG-92 | Each side's waiting `Main` turn gets its `CostRevise`: the usable skills, the hand card ... | MAJOR | Card game (TCG) |
| GCG-93 | The table's HP badges follow each hit: the HP token change goes out before each skill ... | MAJOR | Card game (TCG) |
| GCG-100 | A hit resolves in official `doDamage` order: element change, reaction, one flat sum (the ... | MAJOR | Card game (TCG) |
| GCG-101 | A hit's `GCGMsgSkillResult.detail_list` names the skills that changed it in official ... | MAJOR | Card game (TCG) |
| GCG-49 | Dice and costs: element, matching and unaligned costs paid by exact selection (Omni ... | MAJOR | Card game (TCG) |
| GCG-50 | Operations: attack, play card, switch (one die, passing the turn), pass, surrender; a ... | MAJOR | Card game (TCG) |
| GCG-51 | Draws stop at the rule's hand limit: each card past 10 is shown to its owner, then ... | MAJOR | Card game (TCG) |
| GCG-52 | A duel reaching the round limit ends with no winner after round 14's End phase. | MAJOR | Card game (TCG) |
| GCG-105 | A duel ends as soon as one side has no living character, as official `onCardDie` ends it ... | MAJOR | Card game (TCG) |
| GCG-53 | Operation timers (`[multi.gcg.operation_timers]`, official turn time and bonus pools): a ... | MAJOR | Card game (TCG) |
| GCG-54 | The rule row's own timer keys (`turnTime` and the three bonus pools) read into the rule ... | MAJOR | Card game (TCG) |
| GCG-55 | Statuses, combat statuses and summons with usages and round durations show their counts ... | MAJOR | Card game (TCG) |
| GCG-56 | A prepared skill spends its side's next turn by itself; a reroll granted in Main opens ... | MAJOR | Card game (TCG) |
| GCG-57 | Each viewer sees a redacted board: the opponent's hand as card backs, dice as a count, no ... | MAJOR | Card game (TCG) |
| GCG-58 | Triggers, modifiers, shields and the End Phase's round counts run in official ... | MAJOR | Card game (TCG) |
| GCG-95 | An effect's draws go out in the pack of the action running it, as official ... | MAJOR | Card game (TCG) |
| GCG-99 | The End Phase draws each go out in a `DRAW` pack of their own, and the round turns ... | MAJOR | Card game (TCG) |
| GCG-59 | Rule 2's reaction skills (101 to 117) and the cards they create run as engine built-ins ... | MAJOR | Card game (TCG) |
| GCG-60 | Melt and Vaporize add 2 to the hit. | MAJOR | Card game (TCG) |
| GCG-61 | Frozen stops the target attacking until the round ends and breaks on Physical or Pyro for ... | MAJOR | Card game (TCG) |
| GCG-62 | Bloom, Quicken and Burning create Dendro Core, Catalyzing Field and Burning Flame with ... | MAJOR | Card game (TCG) |
| GCG-63 | Overloaded switches the target's side to its next character; Crystallize shields the ... | MAJOR | Card game (TCG) |
| GCG-87 | Superconduct and Electro-Charged add 1 to the hit and deal 1 Piercing to the rest of the ... | MAJOR | Card game (TCG) |
| GCG-88 | Swirl spreads 1 of the swirled element to the rest of the target's side. | MAJOR | Card game (TCG) |
| GCG-64 | An element attached without damage reacts: `NoDamageSkillResult` first, then the ... | MAJOR | Card game (TCG) |
| GCG-65 | Rule 3's reaction skills (121 to 137), in Automatic Artistry duels (game 26, `PVE_ABC`). | MAJOR | Card game (TCG) |
| GCG-66 | NPC seats play a behaviour tree over the official node set (redraw, reroll, onstage ... | MAJOR | Card game (TCG) |
| GCG-67 | Per-deck AI trees and the official think times. | MAJOR | Card game (TCG) |
| GCG-68 | Skill preview, reconnect history and PvE intentions (engine stage 5 extras). | MAJOR | Card game (TCG) |
| GCG-69 | The card catalog loads every card, skill and declared value of the pack and reads ... | MAJOR | Card game (TCG) |
| GCG-70 | The starter deck and the tavern NPC decks are scripted: their duels load and play through ... | MAJOR | Card game (TCG) |
| GCG-71 | Card effects that move cards: stealing the opponent's costliest card, Select offers that ... | MAJOR | Card game (TCG) |
| GCG-72 | Card effects on HP: maximum HP raises, heals, revives with Satiated, and random buffs. | MAJOR | Card game (TCG) |
| GCG-73 | Statuses that follow switches or defeats and stack: Workout, Bite Target, Riptide; cards ... | MAJOR | Card game (TCG) |
| GCG-74 | Modifiers: Bond of Life against healing, cost revisions (Klee's Explosive Spark, Wagner ... | MAJOR | Card game (TCG) |
| GCG-75 | Cards that change what can be played: Tideseal Stone's taxed untunable card, Nasha Town's ... | MAJOR | Card game (TCG) |
| GCG-76 | Triggered cards: counters on equipment and supports, summons with extra usages, End phase ... | MAJOR | Card game (TCG) |
| GCG-77 | Weekly guest decks play their signature cards (waves 3 to 15). | MAJOR | Card game (TCG) |
| GCG-78 | NPC guest decks play their monsters' mechanics (wards, shields, revives, absorbed ... | MAJOR | Card game (TCG) |
| GCG-79 | Character and action cards of the player's pool behave as their text: talents, prepared ... | MAJOR | Card game (TCG) |
| GCG-80 | The remaining weekly guests, the last of them 280, 282, 285, 288 and 297. | MAJOR | Card game (TCG) |
| GCG-81 | Every other card, authored from its description, so any deck a player builds can duel. | MAJOR | Card game (TCG) |
| GCG-82 | The card game's leaf watchers count owned character cards, golden faces, proficient ... | MAJOR | Card game (TCG) |
| GCG-83 | A settle reports to `GCG_CHALLENGE_PROGRESS` watchers from its per-controller stats ... | MAJOR | Card game (TCG) |
| GCG-84 | A quest step waiting on `QUEST_CONTENT_GCG_LEVEL_WIN` finishes on a win of its level and ... | MAJOR | Card game (TCG) |
| PRO-140 | The deck system decodes: `GCGDSDataNotify` (card list with card 11, count 4, face 6 ... | MAJOR | Card game (TCG) |
| PRO-141 | Deck edits decode: `GCGDSChangeCardBackReq` (25566, back 9, deck 13) with `Rsp` (22760) ... | MAJOR | Card game (TCG) |
| PRO-142 | Starting a duel decodes: `GCGStartChallengeByCheckRewardReq` (834, level 9) with its ... | MAJOR | Card game (TCG) |
| PRO-143 | Playing a duel decodes: `GCGOperationReq` (21496, op seq 15) with `GCGOperationRsp` ... | MAJOR | Card game (TCG) |
| PRO-150 | Duel board updates carry the controller update, card moves and card faces ... | MAJOR | Card game (TCG) |
| PRO-144 | Settling and growth decode: `GCGSettleNotify` (2722, winner 6, business type 8, reason 9 ... | MAJOR | Card game (TCG) |
| PRO-145 | The tavern and guest duels decode: `GCGTavernNpcInfoNotify` (week guests 5, regulars 9) ... | MAJOR | Card game (TCG) |
| PRO-285 | The rest of the deck messages decode on their 7.2 ids: `GCGDSChangeCurDeckRsp` (9624) ... | MAJOR | Card game (TCG) |
| PRO-303 | `GCGDSDeckCodeReq` decodes on 27768 with the code at 1 (base 1837), answered by ... | MAJOR | Card game (TCG) |
| PRO-286 | The rest of the duel start messages decode on their 7.2 ids: `GCGAskDuelReq` (21866) ... | MAJOR | Card game (TCG) |
| PRO-287 | Card game progression decodes on their 7.2 ids: `GCGBasicDataNotify` (26708) ... | MAJOR | Card game (TCG) |
| PRO-288 | Card game invites decode on their 7.2 ids: `GCGInviteBattleNotify` (9200) ... | MAJOR | Card game (TCG) |
| PRO-292 | `GCGWorldChallengeUnlockNotify` decodes on 5231 with the unlocked world challenge ids at ... | MAJOR | Card game (TCG) |
| PRO-294 | `GCGLevelChallengeDeleteNotify` decodes on 4888 with the dropped level ids at 6 (base ... | MAJOR | Card game (TCG) |
| PRO-319 | The card game's 7.2 additions decode: `GCGGameBusinessType` 16 to 18, `GCGLevelType` 12 ... | MAJOR | Card game (TCG) |
| PRO-320 | The card game PvE activity details decode in `ActivityInfo`: `gcg_pve_infinite_info` at ... | MAJOR | Card game (TCG) |
| PRO-298 | `GCGSkillPreviewNotify` (20893) carries the per-target skill previews at 11, each a ... | MAJOR | Card game (TCG) |

### Wishes

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-1 | The wish menu follows open state `OPEN_STATE_GACHA` (31): while it is locked ... | MAJOR | Wishes |
| FEA-2 | Opening the wish menu (`GetGachaInfoReq`) lists every open banner in sort order with its ... | MAJOR | Wishes |
| FEA-3 | With no banner open (a pack without the `Server/Gacha*` rows), the wish menu answers the ... | MAJOR | Wishes |
| FEA-4 | Banner rows load once per world and are validated so a loaded banner always finishes a ... | MAJOR | Wishes |
| FEA-5 | Event banner rows exist in the pack for every prefab an older source names plus the ... | MAJOR | Wishes |
| FEA-6 | A weapon panel's four-star slot names one weapon per slot from `display_up4_item_list` ... | MAJOR | Wishes |
| FEA-7 | Rows for Mitya and the six five-star weapons without one: each prefab from ... | MAJOR | Wishes |
| FEA-8 | The four-star up lists of banners `304` and `305` name the three four-stars their art ... | MAJOR | Wishes |
| FEA-9 | Permanent banners (`permanentScheduleId` rows) are open with no calendar entry; an ... | MAJOR | Wishes |
| FEA-10 | Operator `GachaBanner` calendar entries open, close and move banners at runtime: the ... | MAJOR | Wishes |
| FEA-11 | A banner entry's per-player conditions (the 3.4 player level and quest condition codes) ... | MAJOR | Wishes |
| FEA-12 | An entry's `BannerOverridesBin` payload overrides the up lists and sort id; an `up4` ... | MAJOR | Wishes |
| FEA-13 | Banner rows (art, title, type, pool, rule) changeable without a restart, by a reload of ... | MAJOR | Wishes |
| FEA-14 | A wish costs the banner's fate: one or ten Acquaint or Intertwined Fate (Beginners' Wish ... | MAJOR | Wishes |
| FEA-15 | Beginners' Wish gives Noelle in its first ten-pull and leaves the wish menu after 20 ... | MAJOR | Wishes |
| FEA-16 | Every wish screen moves the gacha random on and a wish must echo it: a stale random ... | MAJOR | Wishes |
| FEA-17 | The roll ported from official 3.4: pity from the client's gacha constants per banner type ... | MAJOR | Wishes |
| FEA-290 | The 50/50: an up pull picks only from the up items, a lost one never does, and a lost ... | MAJOR | Wishes |
| FEA-291 | Item-type counters and the guarantee rules (specified count, loop count, n count, with ... | MAJOR | Wishes |
| FEA-292 | A pool row with a flash chance marks a low draw as a flash card (official ... | MAJOR | Wishes |
| FEA-18 | Capturing Radiance: a lost 50/50 can turn into a win by the streak table, sent as ... | MAJOR | Wishes |
| FEA-19 | Pulls are granted with duplicate conversion: a repeat character gives its card change ... | MAJOR | Wishes |
| FEA-20 | Character pool items load as `MATERIAL_AVATAR` cards or bare avatar ids; the result card ... | MAJOR | Wishes |
| FEA-21 | A wish whose grants do not fit the bag is refused with `ITEM_EXCEED_LIMIT` before paying. | MAJOR | Wishes |
| FEA-22 | Character Event Wish-2 keeps its own record and counters while sharing the pity record ... | MAJOR | Wishes |
| FEA-23 | Epitomized Path on weapon event banners: `GachaWishReq` sets or clears (item 0) the wish ... | MAJOR | Wishes |
| FEA-24 | A new schedule of a type with a path marks the path new until the client opens it ... | MAJOR | Wishes |
| FEA-293 | A schedule change resets the guarantee rules marked for it, drops rules the new banner ... | MAJOR | Wishes |
| FEA-25 | With `[game.gacha] general_restrict` on, a wish past its type's daily limit answers 1410 ... | MAJOR | Wishes |
| FEA-26 | Wish state (pity, guarantees, path, records' counters) is saved in the ... | MAJOR | Wishes |
| FEA-27 | Wish history: each wish appends its pulls in order to dbgate's `gacha_record` table under ... | MAJOR | Wishes |
| FEA-28 | `GetAuthkeyReq` issues the account's authkey through the sdk so the history page opens ... | MAJOR | Wishes |
| FEA-29 | Every pull moves the player's `TRIGGER_GACHA_NUM` watchers (achievements and battle pass ... | MAJOR | Wishes |
| FEA-30 | Chronicled Wish banners (`GachaType::ActivityCity`, 500) load on their own pity key and ... | MAJOR | Wishes |
| FEA-31 | Chronicled Wish rows, pool, pity and Chronicled Path rules in the pack. | MAJOR | Wishes |
| PRO-121 | Wishes decode: `GetGachaInfoReq` (1481, empty) with `Rsp` (1508, retcode 12) ... | MAJOR | Wishes |
| PRO-268 | The rest of the wish messages and the wish history key decode on their 7.2 ids ... | MAJOR | Wishes |

### Shop, battle pass and mail

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-32 | `GetShopReq` lists a shop's goods the player may see: goods outside their window, below ... | MAJOR | Shop, battle pass and mail |
| FEA-33 | `GetShopmallDataReq` lists only the open mall tabs. | MAJOR | Shop, battle pass and mail |
| FEA-34 | Buy limits count per cycle (day, three days, week, month) from the reset hour in the ... | MAJOR | Shop, battle pass and mail |
| FEA-35 | Rotating goods (Paimon's Bargains' monthly characters and weapons) sell the official ... | MAJOR | Shop, battle pass and mail |
| FEA-36 | `BuyGoodsReq` checks in official `checkBuyGoods` order (shop, level, the sold item, time ... | MAJOR | Shop, battle pass and mail |
| FEA-37 | The Recommended tab lists the goods and mall products of every `ShopmallRecommendRow` ... | MAJOR | Shop, battle pass and mail |
| FEA-38 | `BatchBuyGoodsReq` buys several card shop goods at once, stopping at the first refusal ... | MAJOR | Shop, battle pass and mail |
| FEA-39 | A purchase moves the shop watchers (`TRIGGER_BUY_SHOP_GOODS`, `_COUNT`, `_ITEM_ID` ... | MAJOR | Shop, battle pass and mail |
| FEA-40 | Shop watcher rows naming material types count purchases of those types, by the 3.4 codes ... | MAJOR | Shop, battle pass and mail |
| FEA-41 | Activity shop sheets (`GetActivityShopSheetInfoReq`) list each activity shop's sheets. | MAJOR | Shop, battle pass and mail |
| FEA-354 | An activity shop is open only while one of its activity schedules is open (`GetShopReq` ... | MAJOR | Shop, battle pass and mail |
| FEA-42 | Shop records (bought counts and their cycles) are saved in the `feature-shop/shop` save ... | MAJOR | Shop, battle pass and mail |
| FEA-355 | The shop types newer than the shop type table (NPC shops such as Macuahuitl's, Kofitse's ... | MAJOR | Shop, battle pass and mail |
| FEA-375 | Realm depot goods (shop type 1048) gated by `SHOP_PRECONDITION_HOME_LEVEL` are listed ... | MAJOR | Shop, battle pass and mail |
| FEA-376 | A realm depot goods' buy limit rises to its limit strategy's `limitNum` once the trust ... | MAJOR | Shop, battle pass and mail |
| FEA-379 | Goods with a `ShopSpecialKeysDataExcelConfigData` row carry its `singleLimit`, capped by ... | MAJOR | Shop, battle pass and mail |
| FEA-378 | A city shop with `cityDiscountLevel` and `scoinDiscountRate` (Mondstadt's, Liyue's ... | MAJOR | Shop, battle pass and mail |
| FEA-377 | Pick-one goods (`chooseOneGroupId`): once a goods of the group is bought this cycle, or ... | MAJOR | Shop, battle pass and mail |
| FEA-43 | A battle pass season runs from an operator `battle-pass` calendar entry (admin ... | MAJOR | Shop, battle pass and mail |
| FEA-44 | The login burst carries the pass (`BattlePassAllDataNotify`, rank 3000) and its missions ... | MAJOR | Shop, battle pass and mail |
| FEA-45 | The battle pass opens only once open state 1300 does; opening it mid-session starts the ... | MAJOR | Shop, battle pass and mail |
| FEA-46 | Missions are watchers: daily missions come back each day, weekly (cycle) missions and ... | MAJOR | Shop, battle pass and mail |
| FEA-399 | The two Original Resin missions, 72004 (150) and the cross-schedule 73006 (1200), count ... | MAJOR | Shop, battle pass and mail |
| FEA-47 | Monster-death and weekly boss missions count for every player who fought the monster ... | MAJOR | Shop, battle pass and mail |
| FEA-48 | `TakeBattlePassMissionPointReq` takes a finished mission's points once, daily points ... | MAJOR | Shop, battle pass and mail |
| FEA-49 | The level page: the track shows each level's rewards with a grade label, the mission tab ... | MAJOR | Shop, battle pass and mail |
| FEA-50 | `TakeBattlePassRewardReq` claims a reached level's free reward, and its paid reward once ... | MAJOR | Shop, battle pass and mail |
| FEA-51 | Reward plans (7.2): every tier offers a plan (the schedule row's `levelRewardIndexId`, or ... | MAJOR | Shop, battle pass and mail |
| FEA-52 | Switching plans never pays a level twice: a level's track pays from one plan's list at ... | MAJOR | Shop, battle pass and mail |
| FEA-53 | `BattlePassSetRewardPlanRsp`'s bool at 15 (and the unread bool at 12) set when official ... | MAJOR | Shop, battle pass and mail |
| FEA-54 | "Purchase Level" (`BuyBattlePassLevelReq`) costs the schedule's primogems per level, with ... | MAJOR | Shop, battle pass and mail |
| FEA-55 | "Unlock Gnostic Hymn" (`GetBattlePassProductReq`) answers the play type's product id and ... | MAJOR | Shop, battle pass and mail |
| FEA-56 | Buying the Gnostic Hymn, the Chorus or the upgrade (free recharge or admin): the Hymn ... | MAJOR | Shop, battle pass and mail |
| FEA-57 | The season reminder mail goes out once per season, `mailDayCount` days after the season ... | MAJOR | Shop, battle pass and mail |
| FEA-58 | The pass (level, points, tracks, claims, plans, missions) is saved in the ... | MAJOR | Shop, battle pass and mail |
| FEA-67 | Opening the mailbox (`GetAllMailNotify` on 7.2, `GetAllMailReq` on base) lists the inbox ... | MAJOR | Shop, battle pass and mail |
| FEA-68 | The mailbox icon's badge (`ClientNewMailNotify`): on 7.2 the badge is the red dot flag ... | MAJOR | Shop, battle pass and mail |
| FEA-69 | Reading a mail (`ReadMailNotify`) marks it read in multi and moves the badge; ids the ... | MAJOR | Shop, battle pass and mail |
| FEA-70 | Starring a mail (`ChangeMailStarNotify`) keeps it starred across a relog and moves it to ... | MAJOR | Shop, battle pass and mail |
| FEA-71 | Deleting mails (`DelMailReq`, batch delete included) answers only the ids multi deleted ... | MAJOR | Shop, battle pass and mail |
| FEA-72 | Claiming attachments (`GetMailItemReq`): an expired mail answers `MAIL_EXPIRED`, a mail ... | MAJOR | Shop, battle pass and mail |
| FEA-73 | Mailed weapons and artifacts show the levels the claim creates them at (a weapon Lv. 1) ... | MAJOR | Shop, battle pass and mail |
| FEA-74 | A global mail refetches every mailbox in the world, and the refetch sends the mails it ... | MAJOR | Shop, battle pass and mail |
| FEA-75 | First-login mails: each mail configured in `MailSettings` is sent once on an account's ... | MAJOR | Shop, battle pass and mail |
| FEA-76 | A grant that overflows the bag arrives as mail: one mail per 50 attachments, equal ids ... | MAJOR | Shop, battle pass and mail |
| FEA-350 | A template mail sent without items carries its `MailExcelConfigData` row's reward, as ... | MAJOR | Shop, battle pass and mail |
| FEA-77 | Mails sent by reason with the official templates and attachments (level-up rewards ... | MAJOR | Shop, battle pass and mail |
| MP-45 | Mail sent through admin reaches an online player at once (`NewMailNotify`, the mail ... | MAJOR | Shop, battle pass and mail |
| MP-46 | A claimed mail turns read unless starred. | MAJOR | Shop, battle pass and mail |
| MP-47 | Global mail reaches online players at once and every existing account at its next login ... | MAJOR | Shop, battle pass and mail |
| MP-48 | A mail to an account not yet saved is accepted (dbgate's `player.exists`), not refused as ... | MAJOR | Shop, battle pass and mail |
| MP-49 | An admin or global mail carries at most 20 items, as official muip; a game mail 50. | MAJOR | Shop, battle pass and mail |
| MP-50 | A claim stuck mid-grant is resent under its stored request id by the retry task, so the ... | MAJOR | Shop, battle pass and mail |
| MP-68 | A mailbox at its cap: a new mail is refused as full while every mail holds unclaimed ... | MAJOR | Shop, battle pass and mail |
| PRO-120 | The shops decode: `GetShopmallDataReq` (27698) with `Rsp` (23106), `GetShopReq` (8825 ... | MAJOR | Shop, battle pass and mail |
| PRO-297 | `BatchBuyGoodsReq` decodes on 1447 with the goods list at 11 and the shop type at 13, as ... | MAJOR | Shop, battle pass and mail |
| PRO-302 | `GetActivityShopSheetInfoReq` decodes on 26076 with the shop type at 1, as the 7.2 ... | MAJOR | Shop, battle pass and mail |
| PRO-122 | The battle pass decodes: `BattlePassAllDataNotify` (plan 12) ... | MAJOR | Shop, battle pass and mail |
| PRO-269 | The rest of the battle pass messages decode on their 7.2 ids ... | MAJOR | Shop, battle pass and mail |
| PRO-271 | The shop purchase replies decode on their 7.2 ids: `BuyGoodsRsp` (3954) ... | MAJOR | Shop, battle pass and mail |
| PRO-124 | The mailbox opens through `GetAllMailNotify` (8992, `is_collected` 1) answered by ... | MAJOR | Shop, battle pass and mail |
| PRO-125 | Mail actions decode: `ReadMailNotify` (6678, id 6), `GetMailItemReq` (29775, id 15) with ... | MAJOR | Shop, battle pass and mail |
| PRO-126 | `ClientNewMailNotify` (1412) carries the red dot flag at 7. | MAJOR | Shop, battle pass and mail |
| PRO-272 | The rest of the mail messages decode on their 7.2 ids: `ChangeMailStarNotify` (4479) ... | MAJOR | Shop, battle pass and mail |

### Exploration

| ID | Name | Class | Component |
|---|---|---|---|
| WLD-222 | Opening a common chest plays its open animation, fades in official order (die event ... | MAJOR | Exploration |
| WLD-223 | Search points and spincrystals open like chests: a search point's loot falls beside it ... | MAJOR | Exploration |
| WLD-224 | A chest with neither `chest_drop_id` nor `drop_tag` (or a tag below its lowest level) ... | MAJOR | Exploration |
| WLD-225 | An opened chest stays opened across unloads and relogs, and through kept refreshes; a ... | MAJOR | Exploration |
| WLD-226 | A chest locked by its puzzle answers `CHEST_IS_LOCKED`; a guest cannot open the host's ... | MAJOR | Exploration |
| WLD-227 | A chest guarded by a camp unlocks once the camp's monsters die. | MAJOR | Exploration |
| WLD-228 | An auto-pick chest (`autopick = true`) puts its whole roll in the bag with nothing on the ... | MAJOR | Exploration |
| WLD-229 | A full weapon or material bag refuses a chest that would overflow it with the full-bag ... | MAJOR | Exploration |
| WLD-230 | A world boss chest claims through its boss chest, in a dungeon scene too (DUN-44), never ... | MAJOR | Exploration |
| WLD-231 | A client-made chest outside any group opens into the drop it was given. | MAJOR | Exploration |
| WLD-232 | A chest killed through its HP names no drop. | MAJOR | Exploration |
| WLD-296 | Viewing a viewpoint pans the camera, reports the scenery to the Archive, and the marker ... | MAJOR | Exploration |
| FEA-121 | Every city starts at statue level 1; `LevelupCityReq` pays oculi, fills levels and ... | MAJOR | Exploration |
| FEA-122 | A statue level-up runs its stamina and force actions, grants the level reward as a city ... | MAJOR | Exploration |
| FEA-123 | A level-up asks the world to swap the city's `AmberWind` gadgets for the new level's id ... | MAJOR | Exploration |
| FEA-124 | A group gadget of excel type `AmberWind` in a group with an area spawns as the id its ... | MAJOR | Exploration |
| FEA-125 | Statue level watchers (`TRIGGER_CITY_LEVEL_UP`) count levels reached, also before the ... | MAJOR | Exploration |
| FEA-126 | Scripts read the host's statue level (`GetHostCityLevel`); no 7.2 group script calls it ... | MAJOR | Exploration |
| FEA-127 | Statue levels are saved in the `feature-exploration/city` save part. | MAJOR | Exploration |
| FEA-140 | Offering trees (Frostbearing Tree, Sacred Sakura, ...): every offering starts at its ... | MAJOR | Exploration |
| FEA-141 | Offering level rewards (`TakeOfferingLevelRewardReq`) pay once at the level, auto-reward ... | MAJOR | Exploration |
| FEA-142 | An offering level-up tells its group the new level (`NotifyOfferingGroup`) and sets its ... | MAJOR | Exploration |
| FEA-143 | Post-3.4 offering actions (`GRANT_UNIQUE_ITEM`, `SET_QUEST_GLOBAL_VAR` ... | MAJOR | Exploration |
| FEA-144 | Offering level watchers (`TRIGGER_OFFERING_LEVEL`) count levels reached, also before the ... | MAJOR | Exploration |
| FEA-145 | World routines (the snow mountain kind) open from the offering's `OPEN_ROUTINE`: a ... | MAJOR | Exploration |
| FEA-146 | A routine finishes from its group's kills, gathers or challenge, pays its reward until ... | MAJOR | Exploration |
| FEA-147 | Offerings and routines are saved (`feature-exploration/offering`, `/routine`; relog ... | MAJOR | Exploration |
| FEA-148 | Area explore points rise from chests, gathers, a temple interact and items obtained in an ... | MAJOR | Exploration |
| FEA-370 | Unlocking a waypoint grants its `TransPointRewardConfigData` reward, or a domain entrance ... | MAJOR | Exploration |
| FEA-149 | A city's exploration percent is sectional or pooled by the first area's ratio, read from ... | MAJOR | Exploration |
| FEA-150 | Handbook Experience chapters (`PlayerInvestigationAllInfoNotify`, rank 2200) open by ... | MAJOR | Exploration |
| FEA-304 | A met target's reward and a finished chapter's reward pay once; the chapter reward needs ... | MAJOR | Exploration |
| FEA-151 | The daily investigation quest notify and its ack flag: `InvestigationQuestDailyNotify` ... | MAJOR | Exploration |
| FEA-152 | The handbook Enemies tab (`GetInvestigationMonsterReq`): each enemy's places by create ... | MAJOR | Exploration |
| FEA-153 | The Enemies tab's boss chest counts: the chest's `take_num` and the week's takes of it ... | MAJOR | Exploration |
| FEA-154 | Tracking an enemy marks it on the map; `InvestigationMonsterUpdateNotify` moves the mark ... | MAJOR | Exploration |
| FEA-305 | Explore points and handbook chapters are saved in the `feature-exploration/explore` and ... | MAJOR | Exploration |
| FEA-155 | City reputation: every city with levels starts at level 1 (`CityReputationDataNotify` ... | MAJOR | Exploration |
| FEA-156 | A city's reputation exp item (virtual items 314 to 318, `give 315`) adds that city's exp ... | MAJOR | Exploration |
| FEA-157 | Reputation level, explore and parent quest rewards pay once when met (level reached ... | MAJOR | Exploration |
| FEA-158 | Reputation level watchers (`TRIGGER_CITY_REPUTATION_LEVEL`) count each level reached ... | MAJOR | Exploration |
| FEA-159 | The request board's weekly draw: one request per NPC, flagged new, past history left out ... | MAJOR | Exploration |
| FEA-306 | Accepting and cancelling requests within the accept limit (every accepted request counts ... | MAJOR | Exploration |
| FEA-307 | Finishing a request quest pays the request's reward once and reports it once ... | MAJOR | Exploration |
| FEA-160 | Bounty offers: each city offers one bounty per difficulty a week ... | MAJOR | Exploration |
| FEA-308 | Taking a bounty (`TakeHuntingOfferReq`) waits for its region; entering it loads the first ... | MAJOR | Exploration |
| FEA-309 | The weekly bounty cap (`CONST_VALUE_CITY_REPUTATION_PARAM` slot 1) refuses another take. | MAJOR | Exploration |
| FEA-310 | Giving up a taken bounty (`HuntingGiveUpReq`, 28339) ends a started chase as failed ... | MAJOR | Exploration |
| FEA-161 | The clue chase: clue monsters (one carrying the clue affix), a clue gather visible only ... | MAJOR | Exploration |
| FEA-162 | The final group puts the bounty monster on one point at its revised level (walking its ... | MAJOR | Exploration |
| FEA-163 | A bounty succeeds on its finish type (the bounty's death or the final group's clear) and ... | MAJOR | Exploration |
| FEA-311 | A bounty fails at its time limit and the board offers it again; setting the clock back ... | MAJOR | Exploration |
| FEA-312 | A bounty's refresh conds hold the chase in the region until their game hours or weather ... | MAJOR | Exploration |
| FEA-313 | A replaced clue or final group gives way to a safe group, and a bounty on a safe ... | MAJOR | Exploration |
| FEA-164 | A taken bounty survives a relog (`HuntingOngoingNotify`, rank 3700); leaving a scene ... | MAJOR | Exploration |
| FEA-165 | A bounty's ability group follows the owner from take to claim, and co-op guests hold it ... | MAJOR | Exploration |
| FEA-166 | Bounty watchers (`TRIGGER_HUNTING_FINISH_NUM`, `TRIGGER_HUNTING_FAIL_NUM`) move only on ... | MAJOR | Exploration |
| FEA-314 | City reputation, requests and bounties are saved in the `feature-exploration/reputation` ... | MAJOR | Exploration |
| FEA-167 | Natlan bounty board (`GetHuntingV2OfferReq`): one offer per region of the city with its ... | MAJOR | Exploration |
| FEA-352 | Natlan bounty fights and rewards: the difficulty pick at the region's board, the bounty ... | MAJOR | Exploration |
| FEA-353 | Natlan reputation donations: the tribe donation page's rows, a donation paying its cost ... | MAJOR | Exploration |
| FEA-168 | Tribe records: every tribe starts at level 0, tribe exp items add exp, levels follow ... | MAJOR | Exploration |
| FEA-169 | Tribal reputation reaches the client: info (`GetTribalReputationInfoReq`), the login data ... | MAJOR | Exploration |
| FEA-315 | The Natlan city total reward: the `ReputationCityTotalReward` rows' claim, with the ... | MAJOR | Exploration |
| FEA-316 | Tribe records are saved in the `feature-exploration/tribal` save part. | MAJOR | Exploration |
| FEA-170 | Aranara collections: a quest's `MODIFY_ARANARA_COLLECTION_STATE` sets an entry ... | MAJOR | Exploration |
| PRO-95 | The handbook's Experience and the city pages decode: `TakeInvestigationTargetRewardReq` ... | MAJOR | Exploration |
| PRO-96 | Bounties and requests decode: `TakeHuntingOfferReq` (22553, city 1, pair 4) ... | MAJOR | Exploration |
| PRO-97 | `GetCityReputationMapInfoRsp` (27248) carries the map's reputation marks: 7.2 replaced ... | MAJOR | Exploration |
| PRO-167 | `GetCityReputationInfoRsp` (21262) carries `CityReputationInfo`'s taken and finished ... | MAJOR | Exploration |
| PRO-168 | `WorldAllRoutineTypeNotify` (8889) carries each `WorldRoutineTypeInfo`'s progress, finish ... | MAJOR | Exploration |
| PRO-240 | The rest of the reputation messages decode on their 7.2 ids ... | MAJOR | Exploration |
| PRO-241 | The rest of the bounty messages decode on their 7.2 ids: `GetCityHuntingOfferRsp` ... | MAJOR | Exploration |
| PRO-242 | The rest of the handbook messages decode on their 7.2 ids ... | MAJOR | Exploration |
| PRO-243 | The rest of the offering messages decode on their 7.2 ids: `OfferingInteractRsp` (8177) ... | MAJOR | Exploration |
| PRO-245 | Daily routines decode on their 7.2 ids: `PlayerRoutineDataNotify` (2582) ... | MAJOR | Exploration |
| PRO-247 | City levelling and exploration progress decode on their 7.2 ids: `LevelupCityReq` (9518) ... | MAJOR | Exploration |
| PRO-248 | The Aranara collection snapshot decodes on their 7.2 ids: `AranaraCollectionDataNotify` ... | MAJOR | Exploration |

### Achievements, watchers and the Archive

| ID | Name | Class | Component |
|---|---|---|---|
| QST-139 | Every "do X, N times" goal (achievements, battle pass missions, activity, handbook ... | MAJOR | Achievements, watchers and the Archive |
| QST-140 | Watcher progress is saved (`player-watcher/watchers`) with its vars, the upgrade ... | MAJOR | Achievements, watchers and the Archive |
| QST-141 | Events become watcher input (official `onBaseEvent`): item gains, costs and uses (forge ... | MAJOR | Achievements, watchers and the Archive |
| QST-142 | The trigger table: every 3.4 type the data uses that has an event is an official entry ... | MAJOR | Achievements, watchers and the Archive |
| QST-143 | The client sees its watchers: `WatcherAllDataNotify` in the burst (rank 2400) lists every ... | MAJOR | Achievements, watchers and the Archive |
| QST-144 | `watcher-report` lists the global watcher rows per trigger type, whether a handler moves ... | MAJOR | Achievements, watchers and the Archive |
| QST-145 | The server-mode trigger types added after 3.4 (329 types over 3,410 rows ... | MAJOR | Achievements, watchers and the Archive |
| QST-146 | The seam routes into the watchers for the rest of the catalog's quest, commission and ... | MAJOR | Achievements, watchers and the Archive |
| QST-234 | The 3.4 avatar and equipment kinds that had no entry on main move their watchers ... | MAJOR | Achievements, watchers and the Archive |
| QST-250 | The 3.4 artifact kinds move their watchers as official, through player-core's ... | MAJOR | Achievements, watchers and the Archive |
| QST-253 | The 3.4 avatar kinds move their watchers as official: `START_AVATAR_EXPEDITION` (each ... | MAJOR | Achievements, watchers and the Archive |
| QST-254 | `OBTAIN_AVATAR` moves its watcher as official `ObtainAvatarWatcher`: each new formal ... | MAJOR | Achievements, watchers and the Archive |
| QST-255 | Three post-3.4 server kinds move their watchers on readings assumed pending the ... | MAJOR | Achievements, watchers and the Archive |
| QST-235 | The 3.4 world and map kinds that had no entry on main move their watchers as official (1 ... | MAJOR | Achievements, watchers and the Archive |
| QST-252 | `TELEPORT_WITH_CERTAIN_PORTAL` moves its watcher as official `jumpToScene`: a transfer to ... | MAJOR | Achievements, watchers and the Archive |
| QST-246 | The 3.4 world and map kinds move their watchers as official: `WORLD_GATHER` (a gather in ... | MAJOR | Achievements, watchers and the Archive |
| QST-236 | The 3.4 gadget kinds that had no entry on main move their watchers as official (1 row ... | MAJOR | Achievements, watchers and the Archive |
| QST-270 | The 3.4 item, group and reward kinds that had no entry on main move their watchers as ... | MAJOR | Achievements, watchers and the Archive |
| QST-263 | `KILL_MONSTERS_WITHOUT_VEHICLE` moves its watcher as official `Monster::onDie`: each ... | MAJOR | Achievements, watchers and the Archive |
| QST-245 | The 3.4 gadget kinds move their watchers as official: `PLATFORM_START_MOVE` (a ... | MAJOR | Achievements, watchers and the Archive |
| QST-237 | The 3.4 domain and challenge kinds that had no entry on main move their watchers ... | MAJOR | Achievements, watchers and the Archive |
| QST-251 | `DONE_DUNGEON_WITH_SAME_ELEMENT_AVATARS` moves its watcher as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-262 | `DUNGEON_ENTRY_TO_BE_EXPLORED` moves its watcher as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-277 | `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` moves its watcher as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-147 | Client watchers step on the client's reports: `WatcherEventNotify` (any kind, by bare id ... | MAJOR | Achievements, watchers and the Archive |
| QST-148 | The 17 post-3.4 client types report by their 7.2 codes: the role combat shop and build ... | MAJOR | Achievements, watchers and the Archive |
| QST-149 | A live `COMBAT_CONFIG_COMMON` watcher grants its ability group (official ... | MAJOR | Achievements, watchers and the Archive |
| QST-150 | Multi-stage combat watchers (`COMBAT_MULTICOND_CONFIG_COMMON` ... | MAJOR | Achievements, watchers and the Archive |
| QST-151 | Global watchers (tutorial tips, guide catalogs, world rows) are enabled at login when ... | MAJOR | Achievements, watchers and the Archive |
| QST-238 | Global watchers gated on a current avatar predicate (avatar id, weapon type or element of ... | MAJOR | Achievements, watchers and the Archive |
| QST-152 | Finishing a global watcher starts its push tips; a catalog's watchers are told as they ... | MAJOR | Achievements, watchers and the Archive |
| QST-153 | Tips list (`PushTipsAllDataNotify` in the burst, `PushTipsChangeNotify` on a change) ... | MAJOR | Achievements, watchers and the Archive |
| QST-154 | A tip's reward (`GetPushTipsRewardReq`, official `takePushTipsReward`) is granted once ... | MAJOR | Achievements, watchers and the Archive |
| QST-291 | World watchers (`WorldWatcherConfigData`: offering quests, local legends, the holiday ... | MAJOR | Achievements, watchers and the Archive |
| QST-292 | A finished world watcher's reward is taken (`TakeWorldWatcherRewardReq` and ... | MAJOR | Achievements, watchers and the Archive |
| QST-155 | Character kinds: `PLAYER_LEVEL`, `AVATAR_UPGRADE`, `AVATAR_PROMOTE` ... | MAJOR | Achievements, watchers and the Archive |
| QST-156 | `ELEMENT_TYPE_CHANGE` counts the traveler's resonance with a new element. | MAJOR | Achievements, watchers and the Archive |
| QST-157 | `AVATAR_EXPEDITION` counts a finished expedition (an empty p0 or one listing its city). | MAJOR | Achievements, watchers and the Archive |
| QST-158 | `UPGRADE_TALENT` counts each talent level-up, and its refresh counts every skill and core ... | MAJOR | Achievements, watchers and the Archive |
| QST-159 | Weapon and artifact level kinds: `WEAPON_UPGRADE`, `WEAPON_PROMOTE`, `RELIQUARY_UPGRADE` ... | MAJOR | Achievements, watchers and the Archive |
| QST-160 | `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE` and `ANY_RELIQUARY_UPGRADE_NUM` count ... | MAJOR | Achievements, watchers and the Archive |
| QST-256 | `FETTER_LEVEL_AVATAR_NUM` counts the formal characters at friendship p0 or above, on add ... | MAJOR | Achievements, watchers and the Archive |
| QST-161 | Item kinds: `OBTAIN_MATERIAL_NUM` (only the named materials), `OBTAIN_ITEM_NUM` ... | MAJOR | Achievements, watchers and the Archive |
| QST-162 | `LOGIN` and `ACCUMULATE_DAILY_LOGIN` count a login (the login event is ACC-83) on a later ... | MAJOR | Achievements, watchers and the Archive |
| QST-163 | Quest kinds: `FINISH_QUEST_AND` (each listed quest once; done at once when added after ... | MAJOR | Achievements, watchers and the Archive |
| QST-164 | Quest and commission var kinds (the seam's): `QUEST_GLOBAL_VAR_EQUAL` and ... | MAJOR | Achievements, watchers and the Archive |
| QST-165 | Hangout save point kinds (the seam's, from the coop graph): `MAIN_COOP_SAVE_POINT_AND` ... | MAJOR | Achievements, watchers and the Archive |
| QST-239 | `MAIN_COOP_VAR_EQUAL` moves on a hangout's coop var (7.2: `SaveMainCoopReq` temp vars at ... | MAJOR | Achievements, watchers and the Archive |
| QST-166 | Kill kinds: `KILL_GROUP_MONSTER`, `KILL_GROUP_SPECIFIC_MONSTER` ... | MAJOR | Achievements, watchers and the Archive |
| QST-167 | Monster death kinds: `MONSTER_DIE` and `MONSTER_CATEGORY_DIE` (the handbook category ... | MAJOR | Achievements, watchers and the Archive |
| QST-168 | Co-op credit: a monster death credits every player on its hate list (`MonsterDied` with ... | MAJOR | Achievements, watchers and the Archive |
| QST-169 | Map kinds: `UNLOCK_SPECIFIC_TRANS_POINT`, `UNLOCK_TRANS_POINT` (city, plain waypoint and ... | MAJOR | Achievements, watchers and the Archive |
| QST-170 | Chest and group kinds: `OPEN_WORLD_CHEST` (world scenes only, the area's city and listed ... | MAJOR | Achievements, watchers and the Archive |
| QST-171 | Vehicle kinds (boarding is WLD-292 and WLD-293): `ENTER_VEHICLE` (the vehicle type, on ... | MAJOR | Achievements, watchers and the Archive |
| QST-172 | Domain kinds: `FINISH_DUNGEON` (any run or the listed dungeons) ... | MAJOR | Achievements, watchers and the Archive |
| QST-173 | Challenge kinds (fed by the seam): `FINISH_CHALLENGE` (dungeon or scene, group, challenge ... | MAJOR | Achievements, watchers and the Archive |
| QST-174 | Gallery kinds (the seam's, from world-play): `BOUNCE_CONJURING_FINISH_COUNT` (a gallery ... | MAJOR | Achievements, watchers and the Archive |
| QST-175 | Movement and hurt kinds on a 1 s tick (the motion events are CMB-58): `FLY`, `DASH` ... | MAJOR | Achievements, watchers and the Archive |
| QST-176 | Records (saved, only rising): `MAX_DASH_TIME` (raised when a dash stops and every 2 s ... | MAJOR | Achievements, watchers and the Archive |
| QST-177 | `USE_ENERGY_SKILL_NUM_TIMELIMIT` counts bursts in a 15 s window, stepping once per 15 s ... | MAJOR | Achievements, watchers and the Archive |
| QST-178 | Reaction kinds (`ELEMENT_REACTION_TIMELIMIT_NUM`, `_KILL_NUM`, `_DAMAGE_NUM`): a 2 s ... | MAJOR | Achievements, watchers and the Archive |
| QST-179 | `ABILITY_STATE_PASS_TIME` (the held time comes from CMB-15): a non-animal monster holding ... | MAJOR | Achievements, watchers and the Archive |
| QST-180 | Leaf kinds their owners report move their watchers: wishes (FEA-29), shop buys (FEA-39) ... | MAJOR | Achievements, watchers and the Archive |
| QST-181 | Kinds still waiting on their owners: the custom dungeon and music game kinds (073's UGC ... | MAJOR | Achievements, watchers and the Archive |
| QST-269 | `RAND_TASK` moves its watcher as official `SceneEncounterRandTask::finishRandTask`: each ... | MAJOR | Achievements, watchers and the Archive |
| QST-271 | Two activity kinds whose play is on main move their watchers as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-272 | `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` moves its watcher as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-273 | `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` moves its watcher as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-240 | `ELEMENT_REACTION` (29 7.2 rows, all Imaginarium Theater targets of ... | MAJOR | Achievements, watchers and the Archive |
| QST-182 | Every achievement row is a watcher added on spawn (a stage chain on one trigger sharing ... | MAJOR | Achievements, watchers and the Archive |
| QST-183 | Progress shows as it moves (`AchievementUpdateNotify` with the watcher's count), and an ... | MAJOR | Achievements, watchers and the Archive |
| QST-184 | Stage chains: the next stage counts on from the root's watcher, finishing stage by stage ... | MAJOR | Achievements, watchers and the Archive |
| QST-185 | Claiming finished achievements (`TakeAchievementRewardReq`) grants each one's reward ... | MAJOR | Achievements, watchers and the Archive |
| QST-186 | A category's reward (`TakeAchievementGoalRewardReq`) is granted once every active ... | MAJOR | Achievements, watchers and the Archive |
| QST-187 | Achievements and the Archive are saved (`feature-achievement/achievements` ... | MAJOR | Achievements, watchers and the Archive |
| QST-188 | The Archive's entries are indexed by what unlocks them (live rows only): monster kills ... | MAJOR | Achievements, watchers and the Archive |
| QST-189 | The Archive at login (`CodexDataFullNotify`, rank 3500: unviewed then viewed ids per ... | MAJOR | Achievements, watchers and the Archive |
| QST-190 | Living Beings: a monster type's entry unlocks on its first kill for every player on the ... | MAJOR | Achievements, watchers and the Archive |
| QST-241 | Living Beings shows the captured or caught count on capture and fish entries ... | MAJOR | Achievements, watchers and the Archive |
| QST-191 | A new animal entry reports `UNLOCK_SPECIFIC_ANIMAL_CODEX` with its count type, so fish ... | MAJOR | Achievements, watchers and the Archive |
| QST-244 | A caught fish unlocks its Living Beings entry through the fish row's `monsterId` ... | MAJOR | Achievements, watchers and the Archive |
| QST-268 | Catching a monster env animal by hand (a lizard, a crab) unlocks its Living Beings entry ... | MAJOR | Achievements, watchers and the Archive |
| QST-192 | Viewing entries (`ViewCodexReq`) clears their new-entry dot for unlocked, unviewed ids ... | MAJOR | Achievements, watchers and the Archive |
| QST-193 | Tutorials: a tutorial unlocks in the Archive when its tip starts, and reading every page ... | MAJOR | Achievements, watchers and the Archive |
| QST-242 | The tutorials page opens on unviewed tutorials first, then the recent list: one entry per ... | MAJOR | Achievements, watchers and the Archive |
| QST-243 | The last read tutorial is kept (`SetCodexPushtipsReadReq`) and selected when the page ... | MAJOR | Achievements, watchers and the Archive |
| QST-194 | Official data fix 208001 runs once per codex on spawn: a tutorial viewed before viewing ... | MAJOR | Achievements, watchers and the Archive |
| QST-195 | Materials and story entries: a material held for the first time and a finished main quest ... | MAJOR | Achievements, watchers and the Archive |
| QST-196 | Weapons: a new weapon unlocks its entry with its ascension, and each ascension raises the ... | MAJOR | Achievements, watchers and the Archive |
| QST-197 | Books: using a book item (`ITEM_USE_UNLOCK_CODEX` on gain) unlocks its books entry and ... | MAJOR | Achievements, watchers and the Archive |
| QST-198 | Artifacts: a set's entry for a rank unlocks on the piece that completes every slot that ... | MAJOR | Achievements, watchers and the Archive |
| QST-199 | Artifact sets completed before the Archive existed get no login backfill, as official ... | MAJOR | Achievements, watchers and the Archive |
| QST-200 | Scenery Spots: viewing a viewpoint unlocks its Archive entry for the viewer (WLD-296 pans ... | MAJOR | Achievements, watchers and the Archive |
| QST-293 | Seen animals (`SeeMonsterReq`), as official 3.4 `addSeenMonster`: a monster with a row is ... | MAJOR | Achievements, watchers and the Archive |
| PRO-82 | The watcher messages decode: `WatcherChangeNotify` (682, new list 4, removed 12), the ... | MAJOR | Achievements, watchers and the Archive |
| PRO-91 | The Archive messages decode: `SetCodexPushtipsReadReq` (594, codex id 5, category 14) ... | MAJOR | Achievements, watchers and the Archive |
| PRO-154 | Push tips decode: `PushTipsAllDataNotify` (26129), `PushTipsChangeNotify` (22373) ... | MAJOR | Achievements, watchers and the Archive |
| PRO-236 | The watcher snapshot decodes on their 7.2 ids: `WatcherAllDataNotify` (329). Behaviour ... | MAJOR | Achievements, watchers and the Archive |
| PRO-322 | The world watcher messages decode on their 7.2 ids: `WorldWatcherAllDataNotify` (932 ... | MAJOR | Achievements, watchers and the Archive |
| PRO-237 | Achievements decode on their 7.2 ids: `AchievementAllDataNotify` (4164) ... | MAJOR | Achievements, watchers and the Archive |
| PRO-238 | The rest of the Archive messages decode on their 7.2 ids: `CodexDataFullNotify` (26852) ... | MAJOR | Achievements, watchers and the Archive |

### Co-op

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-207 | Co-op matching for a domain (`PlayerStartMatchReq`, answered before multi is called): the ... | MAJOR | Co-op |
| FEA-327 | Matching a domain without multiplayer, or one above the player's level, is refused. | MAJOR | Co-op |
| FEA-328 | A banned player's start is refused with the ban's end. | MAJOR | Co-op |
| FEA-329 | Matching is refused for a guest in another world, a player in a dungeon, a closed ... | MAJOR | Co-op |
| FEA-208 | While co-op matching the co-op setting shows "enter freely"; every match end sets "enter ... | MAJOR | Co-op |
| FEA-209 | Multi's match pushes: a guest offer opens the confirm prompt (`PlayerConfirmMatchReq` ... | MAJOR | Co-op |
| FEA-210 | A matched guest joins the host's world (`JoinHostWorld`, no pre-approval for a dungeon ... | MAJOR | Co-op |
| FEA-211 | Opening the domain team (candidate team) while hosting interrupts the match: the banner ... | MAJOR | Co-op |
| FEA-332 | Match bans and scene play records are saved in the `feature-match/match` save part. | MAJOR | Co-op |
| MP-1 | The Paimon menu's Co-Op Mode button follows the player prop `IS_MP_MODE_AVAILABLE`: sent ... | MAJOR | Co-op |
| MP-2 | Pressing Co-Op Mode while it is unavailable (`GetPlayerMpModeAvailabilityReq`) answers ... | MAJOR | Co-op |
| MP-3 | The co-op screen sets up from `GetWorldMpInfoReq`, answered with whether the player's ... | MAJOR | Co-op |
| MP-4 | Searching a UID on the co-op screen (`GetOnlinePlayerInfoReq`) answers the player card ... | MAJOR | Co-op |
| MP-5 | The co-op screen's nearby players list (`GetOnlinePlayerListReq`) shows a sample of ... | MAJOR | Co-op |
| MP-6 | Each game publishes its players to the co-op directory under official ... | MAJOR | Co-op |
| MP-62 | "No entry" holds the player's last listing until it opens its world again. | MAJOR | Co-op |
| MP-63 | A full world unlists its host, unless "no entry" already holds the listing. | MAJOR | Co-op |
| MP-64 | A host alone in a dungeon is unlisted until it leaves. | MAJOR | Co-op |
| MP-65 | A player without co-op unlocked (adventure rank or quest) is unlisted until it unlocks ... | MAJOR | Co-op |
| MP-66 | A logout takes the player off the co-op directory at once. | MAJOR | Co-op |
| MP-7 | The listing conditions with no fact on this server yet: the island party gallery transfer ... | MAJOR | Co-op |
| MP-8 | The directory drops stale updates: every listing and removal carries a per-uid version ... | MAJOR | Co-op |
| MP-9 | Request to Join (`PlayerApplyEnterMpReq`) is checked on the guest in official order ... | MAJOR | Co-op |
| MP-10 | The host's answer (`PlayerApplyEnterMpResultReq`): a decline reaches the guest, who ... | MAJOR | Co-op |
| MP-11 | An unanswered request expires: the 7.2 prompt declines itself after 10 s, the server's ... | MAJOR | Co-op |
| MP-12 | The host's co-op setting decides the request, unless a blacklist on either side refused ... | MAJOR | Co-op |
| MP-73 | A host in a match (queued, starting, hosting or at a confirm prompt) refuses a Request to ... | MAJOR | Co-op |
| MP-74 | A host whose world level is above the applicant card's refuses a Request to Join with ... | MAJOR | Co-op |
| MP-13 | An accepted guest is saved, its gate session re-pointed and its player loaded into the ... | MAJOR | Co-op |
| MP-14 | Admission rechecks the host when the guest arrives: an allowance lasts 60 s ... | MAJOR | Co-op |
| MP-15 | The join is announced as official: `PlayerPreEnterMpNotify` ("trying to join") to the ... | MAJOR | Co-op |
| MP-16 | The host's HUD co-op button shows the 1P marker once a guest has joined: the 7.2 marker ... | MAJOR | Co-op |
| MP-17 | A guest that never finishes loading into the host's world is timed out by the official ... | MAJOR | Co-op |
| MP-18 | A guest whose client dies is held for the 120 s reconnect hold, its avatar still in the ... | MAJOR | Co-op |
| MP-19 | A guest still on its way in is left out of the host's field count, so the host's party is ... | MAJOR | Co-op |
| MP-59 | Players on different client versions share one co-op world: the game is version-blind ... | MAJOR | Co-op |
| MP-20 | Co-op party bars show the other players' avatars with their level and HP ... | MAJOR | Co-op |
| MP-21 | A guest's skill cooldowns survive a party setup in co-op, and only its own skill buttons ... | MAJOR | Co-op |
| MP-22 | Each player picks its own share of the co-op field (`ChangeMpTeamAvatarReq`), and ... | MAJOR | Co-op |
| MP-23 | A multiplayer world's facts drive the client: the in-world clock keeps running while the ... | MAJOR | Co-op |
| MP-24 | A co-op player whose whole team dies sees the "Down" screen and is revived 5 s later ... | MAJOR | Co-op |
| MP-25 | A guest's map shows the host's unlocked waypoints and teleports to them (the world ... | MAJOR | Co-op |
| MP-26 | Monster drops are rolled per drop owner: in co-op each player sees and picks only their ... | MAJOR | Co-op |
| MP-58 | A world level change is refused for co-op, from the moment a co-op match succeeds until ... | MAJOR | Co-op |
| MP-72 | Every world player hears each world player's ping every second (`WorldPlayerRTTNotify` ... | MAJOR | Co-op |
| MP-27 | A guest returns to its own world (the 7.2 co-op menu's `ChangeWorldToSingleModeReq`, or ... | MAJOR | Co-op |
| MP-28 | The host kicks a guest (`SceneKickPlayerReq`) back to its own world; the host itself, a ... | MAJOR | Co-op |
| MP-29 | "Return to Single-Player" for a lone host turns the world single at once ... | MAJOR | Co-op |
| MP-30 | "Return to Single-Player" with guests kicks every guest first (host-left message) and ... | MAJOR | Co-op |
| MP-31 | A host that logs out dissolves its world: every guest is sent home with the host-left ... | MAJOR | Co-op |
| MP-32 | A host whose client dies keeps its guests for the 120 s reconnect hold, then they get the ... | MAJOR | Co-op |
| MP-33 | A co-op world stopping (game server shutdown) sends every guest home first. | MAJOR | Co-op |
| MP-71 | A host left alone in its co-op world stays multiplayer through its reconnect hold, a ... | MAJOR | Co-op |
| MP-34 | Typed lines and emoji icons on the world channel (`PlayerChatReq`) reach every player in ... | MAJOR | Co-op |
| MP-35 | Chat text is checked after trimming against the 7.2 `CONST_VALUE_MP_CHAT_PARAM` limits; a ... | MAJOR | Co-op |
| MP-36 | The chat flood check (7.2 `CONST_VALUE_MP_CHAT_PARAM`): a second line inside the 1 s ... | MAJOR | Co-op |
| MP-75 | A chat ban (console `chatban <seconds>`, standing in for official's operator block) ... | MAJOR | Co-op |
| MP-37 | Domain co-op matching: a single player is offered to the highest world level host that ... | MAJOR | Co-op |
| MP-38 | A `DUNGEON_CHESS` domain matches two players; any other domain four. | MAJOR | Co-op |
| MP-39 | The new player rule (`MatchNewRuleExcelConfigData`, official `rewriteMatchNewRuleConfig` ... | MAJOR | Co-op |
| MP-40 | Match timers follow the official values and the region's admin clock: an agreed slot ... | MAJOR | Co-op |
| MP-67 | A matched guest that does not confirm within 30 s is rematched with a fresh begin, and ... | MAJOR | Co-op |
| MP-41 | A matched guest joins the host's world without an apply: the host is pre-approved and ... | MAJOR | Co-op |
| MP-42 | The mp play and general match pools: a general team forms from its row's minimum within ... | MAJOR | Co-op |
| MP-60 | M6 exit run: see FUT-7. | MAJOR | Co-op |
| MP-61 | M7 matched domain entry run: see FUT-8. | MAJOR | Co-op |
| PRO-224 | Co-op world chat decodes on their 7.2 ids: `PlayerChatReq` (8841), `PlayerChatRsp` (996) ... | MAJOR | Co-op |
| PRO-77 | The co-op screen's requests decode: `GetWorldMpInfoReq` (3966), `GetOnlinePlayerListReq` ... | MAJOR | Co-op |
| PRO-78 | Joining a world decodes: `PlayerApplyEnterMpReq` (9526, target uid 12) ... | MAJOR | Co-op |
| PRO-79 | Leaving a world decodes: the co-op menu's `ChangeWorldToSingleModeReq` (6686, empty ... | MAJOR | Co-op |
| PRO-80 | `ScenePlayOwnerCheckReq` (21411) and `ScenePlayOwnerStartInviteReq` (22320) carry the ... | MAJOR | Co-op |
| PRO-81 | The co-op requests no handler took: `MpPlayOwnerCheckReq` and `MpPlayOwnerStartInviteReq` ... | MAJOR | Co-op |
| PRO-225 | The co-op screen replies and online info decode on their 7.2 ids: `GetWorldMpInfoRsp` ... | MAJOR | Co-op |
| PRO-226 | The join replies and notifies decode on their 7.2 ids: `PlayerApplyEnterMpRsp` (28177) ... | MAJOR | Co-op |
| PRO-227 | Leaving and kicking replies decode on their 7.2 ids: `BackMyWorldRsp` (606) ... | MAJOR | Co-op |
| PRO-296 | The 7.2 leave requests decode on their own ids: `BackMyWorldReq` on 28289 (the realm's ... | MAJOR | Co-op |
| PRO-110 | Matching decodes: `PlayerStartMatchReq` (20106, `match_type` 12, `dungeon_id` 4) and ... | MAJOR | Co-op |
| PRO-261 | The rest of the matching messages decode on their 7.2 ids: `PlayerCancelMatchReq` (2937) ... | MAJOR | Co-op |

### Friends and chat

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-78 | The friend list (`GetPlayerFriendListReq`) refetches the record, then lists the server ... | MAJOR | Friends and chat |
| FEA-79 | The 7.2 friends page's `GetBeyondPlayerInfoReq` is answered with its reason echoed and ... | MAJOR | Friends and chat |
| FEA-80 | Friend requests: `AskAddFriendReq` reaches the target through multi (asking yourself or ... | MAJOR | Friends and chat |
| FEA-361 | The request tab's ask list (`GetPlayerAskFriendListReq`, 7.2 21795) is answered with ... | MAJOR | Friends and chat |
| FEA-81 | Friends' online state: the friend list request carries each friend's state, with days ... | MAJOR | Friends and chat |
| FEA-82 | The friend list offers to join a friend's world while the friend's published co-op ... | MAJOR | Friends and chat |
| FEA-83 | `DeleteFriendReq` removes the friend on both sides without a relog; the server contact ... | MAJOR | Friends and chat |
| FEA-84 | Friend remarks (`SetFriendRemarkNameReq`): checked for self, then length ... | MAJOR | Friends and chat |
| FEA-85 | The blacklist: `AddBlacklistReq` drops the friendship on both sides and lists the player ... | MAJOR | Friends and chat |
| FEA-86 | `GetRecentMpPlayerListReq` and `PlayerReportReq` are answered empty. | MAJOR | Friends and chat |
| FEA-87 | Profile cards (`GetPlayerSocialDetailReq`): the own detail, the server contact's (level ... | MAJOR | Friends and chat |
| FEA-88 | The own profile's co-op state reads the `IsMpModeAvailable` prop. | MAJOR | Friends and chat |
| FEA-89 | Profile changes (signature, picture, showcase) republish the player's brief, so friends ... | MAJOR | Friends and chat |
| FEA-90 | The showcase: `UpdatePlayerShowAvatarListReq` (up to twelve owned characters, no repeats) ... | MAJOR | Friends and chat |
| FEA-91 | Showcased character details (`GetFriendShowAvatarInfoReq`): the own from this world ... | MAJOR | Friends and chat |
| FEA-92 | `GetFriendShowNameCardInfoReq` lists another player's shown name cards. | MAJOR | Friends and chat |
| FEA-93 | Private chat between friends (`PrivateChatReq`): checked locally (friendship, official 80 ... | MAJOR | Friends and chat |
| FEA-94 | Chat history: `PullPrivateChatReq` pulls a conversation, `PullRecentChatReq` lists the ... | MAJOR | Friends and chat |
| FEA-95 | The server contact (uid 99, the `[game.console]` nickname, head icon and name card) ... | MAJOR | Friends and chat |
| FEA-96 | Lines the server contact refuses: a blank line, a line past 80 characters, an emoji or a ... | MAJOR | Friends and chat |
| FEA-351 | Chat emoji favourites: `SetChatEmojiCollectionReq` stores the list as sent in the ... | MAJOR | Friends and chat |
| FEA-97 | World chat: see MP-34 (emoji favourites: FEA-351). | MAJOR | Friends and chat |
| MP-52 | Friend requests across game servers: the request shows at once (`SocialPushNotify`) ... | MAJOR | Friends and chat |
| MP-53 | Private chat between friends on different game servers, with history and unread counts ... | MAJOR | Friends and chat |
| MP-54 | An offline friend's profile (nickname, signature, name card, showcased characters) comes ... | MAJOR | Friends and chat |
| MP-55 | Blocking removes the friend and turns away the blocked player's next request without it ... | MAJOR | Friends and chat |
| MP-56 | Social records and chats stay consistent across multi partitions and restarts. | MAJOR | Friends and chat |
| MP-57 | The friend, ask and blacklist caps come from the 7.2 pack (`CONST_VALUE_SOCIAL_CONFIG`) ... | MAJOR | Friends and chat |
| MP-69 | A friend request to a target already holding the most asks is refused ... | MAJOR | Friends and chat |
| MP-70 | A private chat keeps only the newest history messages. | MAJOR | Friends and chat |
| PRO-72 | Friend list messages decode: `GetPlayerFriendListReq` (1684, empty) and `Rsp` (29281) ... | MAJOR | Friends and chat |
| PRO-73 | Friend and blacklist actions carry the target uid: `AskAddFriendReq` (29876, uid 4 ... | MAJOR | Friends and chat |
| PRO-74 | Chat history decodes: `PullPrivateChatRsp` (29757) with its lines at 15 and ... | MAJOR | Friends and chat |
| PRO-75 | Profile card messages decode: `UpdatePlayerShowAvatarListReq` (21087, ids 4, shown flag ... | MAJOR | Friends and chat |
| PRO-76 | `GetBeyondPlayerSocialInfoReq` (6368, uid 7, param 9) and `Rsp` (24893, param 13) carry ... | MAJOR | Friends and chat |
| PRO-220 | Friend requests, blocks and remarks decode on their 7.2 ids: `AddBlacklistRsp` (22850) ... | MAJOR | Friends and chat |
| PRO-221 | The profile card and report replies decode on their 7.2 ids: `GetPlayerSocialDetailReq` ... | MAJOR | Friends and chat |
| PRO-222 | The emoji collection decodes on their 7.2 ids: `GetChatEmojiCollectionRsp` (9375) ... | MAJOR | Friends and chat |
| PRO-223 | Private chat decodes on their 7.2 ids: `PrivateChatReq` (2018), `PrivateChatRsp` (24603) ... | MAJOR | Friends and chat |

### Resin, cooking, forging and crafting

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-79 | Original Resin regenerates one per eight minutes up to the 200 cap on a wall timer ... | MAJOR | Resin, cooking, forging and crafting |
| ACC-80 | Resin opens with its open state: no regen while it is closed, and opening grants the 200 ... | MAJOR | Resin, cooking, forging and crafting |
| ACC-81 | Buying resin with Primogems (`BuyResinReq`, 7.2 id 20545): 60 resin at the next price of ... | MAJOR | Resin, cooking, forging and crafting |
| ACC-259 | A resin purchase is refused past the six a day, past the resin hard max, or short of ... | MAJOR | Resin, cooking, forging and crafting |
| ACC-82 | Resin grants and payments (Fragile Resin, domain and boss claims) start or stop the regen ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-98 | The login burst lists learned recipes, forges and combines (`CookRecipeDataNotify` ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-99 | Learning a recipe, forge or combine from its item (`ItemUsed`): the recipe starts at zero ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-100 | The rest of official unlocks: the `UNLOCK_SPECIFIC_FORGE_OR` watcher report, the ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-101 | Cooking (`PlayerCookReq`, open state 9): pays the ingredients, then grants the dish at ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-102 | Auto-cooking at full proficiency rolls dish qualities by the weight vector with no ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-103 | Character specialties: the selected character's specialty replaces dishes at each ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-296 | A perfect multi-output cooking talent adds extra dishes on a perfect cook only. | MAJOR | Resin, cooking, forging and crafting |
| FEA-297 | A widening cooking talent sets the cook args ratio (`PlayerCookArgsReq`); without one the ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-298 | A character that cannot cook (`CookCanNotCook`, the 7.2 row 522301) is refused before ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-104 | Cook watchers: `DO_COOK` counts dishes at or above (or, flagged, below) its quality ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-105 | Escoffier's held skill cook (`AvatarEscoffierSkillCookReq`) is refused without a dish ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-106 | Escoffier's skill cooks her dish: the drop picked from the const row's three trees, its ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-107 | Processing at the cooking pot (`PlayerCompoundMaterialReq`): queued items finish one ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-108 | Collecting processed items (`TakeCompoundOutputReq`) by group, and the 7.2 claim all ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-109 | Boosting processing (`PlayerCompoundMaterialBoostReq`) shortens the waiting items, never ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-110 | A compound unlocked from outside (a caught fish's compound, official `unlockCompoundId`) ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-111 | Each processing request counts one toward `DO_COMPOUND`. | MAJOR | Resin, cooking, forging and crafting |
| FEA-112 | Forging (`ForgeStartReq`, open state 37) pays materials, Mora and forge points and opens ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-299 | The forge queue cap grows with the player level (the highest queue row reached) and each ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-300 | A forge row outside the player's world levels is refused before paying. | MAJOR | Resin, cooking, forging and crafting |
| FEA-301 | Too few forge points refuse a forge before anything is paid. | MAJOR | Resin, cooking, forging and crafting |
| FEA-302 | A reduce-time forging talent of the selected character halves the item time. | MAJOR | Resin, cooking, forging and crafting |
| FEA-113 | Forge queues finish on the wall clock with `ForgeDataNotify` per finished item, keep ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-114 | `ForgeQueueManipulateReq` collects a queue's finished items or stops it, refunding the ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-115 | The 7.2 forge claim all (`TakeAllForgeOutputReq`) collects every finished item across ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-116 | Forge points refill once per daily reset while the forge is open. | MAJOR | Resin, cooking, forging and crafting |
| FEA-117 | Forge watchers: `DO_FORGE` counts items taken, `FORGE_WEAPON` counts a take holding a ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-118 | Crafting and converting at the alchemy table (`CombineReq`, open state 30): pays ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-303 | The chosen character's `CombineMultiplyOutput` and `CombineReturnMaterial` talents ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-119 | Combine watchers: `DO_COMBINE` counts each combine, `COMBINE_ITEM` the combined items of ... | MAJOR | Resin, cooking, forging and crafting |
| FEA-120 | Cooking, compound, forge and combine state are saved in the `feature-craft/cook` ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-116 | The forge decodes: `ForgeGetQueueDataReq` (1147), `ForgeStartReq` (5943, count 1, row 5 ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-117 | The cooking pot decodes: `PlayerCookArgsReq` (3024), `GetCompoundDataReq` (29739) ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-118 | Cooking and combining carry their recovered fields, and Escoffier's skill cook decodes as ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-263 | The rest of the forge messages decode on their 7.2 ids: `ForgeDataNotify` (27588) ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-264 | Alchemy decodes on their 7.2 ids: `CombineReq` (3580), `CombineDataNotify` (24832) ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-321 | `PlayerCookReq` (7106) carries the pot it cooks at: its scene group id at 2 ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-265 | Cooking decodes on their 7.2 ids: `PlayerCookReq` (7106), `PlayerCookRsp` (8867) ... | MAJOR | Resin, cooking, forging and crafting |
| PRO-266 | The rest of the processing messages decode on their 7.2 ids: `CompoundDataNotify` ... | MAJOR | Resin, cooking, forging and crafting |

### Activities and events

| ID | Name | Class | Component |
|---|---|---|---|
| WLD-335 | Balloon shooting (Fleur Fair): the server scores each balloon by its value, a hit within ... | SMALL | Activities and events |
| WLD-336 | Falling (parachute): the server scores each caught ball 35, 200 or 400, adds 10 per ... | SMALL | Activities and events |
| WLD-337 | Catch flower: the server keeps a shared target scaled by the player count, counts each ... | SMALL | Activities and events |
| WLD-338 | Bullet and broken floor galleries: the server counts each player's hits and falls (the ... | SMALL | Activities and events |
| WLD-339 | Coin collect: the HUD counts coins toward the level's total, and the settle reports the ... | SMALL | Activities and events |
| WLD-381 | Coin collect skill choices and the kind's abilities: each gallery player with the ... | SMALL | Activities and events |
| WLD-340 | Handball: a script places the ball of a running handball gallery ... | SMALL | Activities and events |
| WLD-341 | Luminance stone challenge: kills and mud score by the row, a team wipe stops it, and a ... | SMALL | Activities and events |
| WLD-342 | Char amusement minigames (football and the other `CHAR_AMUSE` types): the HUD target and ... | SMALL | Activities and events |
| WLD-343 | Instable spray rolls its random buffs. | SMALL | Activities and events |
| WLD-344 | The Stage A score notifies (balloon, fall, flower, bullet, broken floor): the server ... | SMALL | Activities and events |
| WLD-346 | Char amusement (dungeon 5311): the wait screen names each level's minigame and lends its ... | SMALL | Activities and events |
| WLD-382 | A won char amusement minigame moves the play to the next level. | SMALL | Activities and events |
| WLD-383 | A failed char amusement minigame fails the dungeon. | SMALL | Activities and events |
| WLD-384 | The char amusement end shows the summed cost time, and the wait screen its preview stage. | SMALL | Activities and events |
| WLD-347 | Hide and seek (map 1001039): 2 to 4 players land on the born points, the stage chain runs ... | SMALL | Activities and events |
| WLD-385 | The owner's `hideandseek end` is refused while the play settles. | SMALL | Activities and events |
| WLD-386 | Hide and seek skill cards, as in the full official play. | SMALL | Activities and events |
| WLD-348 | Mechanicus plays init their building points and monster pool and feed the dungeon's end ... | SMALL | Activities and events |
| WLD-387 | The mechanicus stages, value setters and foundations (`SetMechanicusChallengeState` ... | SMALL | Activities and events |
| WLD-388 | The chess play kind (type 5) with the `CHESS` activity (`AddChessBuildingPoints` ... | SMALL | Activities and events |
| WLD-389 | The Irodori chess play kind (type 6) (`AddIrodoriChessBuildingPoints` ... | SMALL | Activities and events |
| WLD-349 | The fleur fair play kind (type 2) and its dungeon sections ... | SMALL | Activities and events |
| WLD-352 | Scene play battles run (`PrestartScenePlayBattle`, `FailScenePlayBattle` ... | SMALL | Activities and events |
| WLD-413 | Scene play battle joins: the world's players join a battle at its prepare and on entering ... | SMALL | Activities and events |
| WLD-420 | Scene play battle team entity, born moves and rewards: a battle with a team gadget gives ... | SMALL | Activities and events |
| FEA-171 | Group link bundles: an open activity registers its bundles (or the `grouplink` console ... | SMALL | Activities and events |
| FEA-172 | Bundle scripts: `ActivateGroupLinkBundle`, `DeactivateGroupLinkBundle` ... | SMALL | Activities and events |
| FEA-173 | Region search plays (`AddRegionSearchProgress`, `AddRegionRecycleProgress` ... | SMALL | Activities and events |
| FEA-213 | General (activity) matching: needs its row and a single player world; an activity's ... | SMALL | Activities and events |
| FEA-214 | Mp plays: a host starts its play once its world holds the row's `minPlayers`, again for ... | SMALL | Activities and events |
| FEA-215 | Mp play owner checks, invites and guest replies: `MpPlayOwnerCheckReq` (29037) and ... | SMALL | Activities and events |
| FEA-380 | Mp plays open and close (official `PlayerMpPlayComp::openMpPlay` and `closeMpPlay`): an ... | SMALL | Activities and events |
| FEA-386 | Mp play battle (official 3.4 `BaseMpPlay` and `PlayerMpPlayComp`): a match success or a ... | SMALL | Activities and events |
| FEA-387 | Mp play reward gadget and take (official `createRewardGadget`, `MpPlayRewardComp` ... | SMALL | Activities and events |
| FEA-330 | Scene play owner checks, invites and guest replies: `ScenePlayOwnerCheckReq` (21411) and ... | SMALL | Activities and events |
| FEA-216 | Force quit bans: each force quit of a match play lengthens the ban by the next punish row ... | SMALL | Activities and events |
| FEA-388 | Hide and seek force quit: an entered player who leaves the world (logout, back to the own ... | SMALL | Activities and events |
| FEA-389 | Bounce conjuring force quit: a player leaving the scene of a bounce conjuring gallery ... | SMALL | Activities and events |
| FEA-390 | Char amusement force quit: a player leaving the dungeon scene of a matched char amusement ... | SMALL | Activities and events |
| FEA-331 | `PlayerGetForceQuitBanInfoReq` answers the force quit ban info: the match of the world ... | SMALL | Activities and events |
| FEA-217 | Scene plays: the login burst's `ScenePlayInfoListNotify` (rank 4200) lists activated and ... | SMALL | Activities and events |
| FEA-384 | Scene plays activate, open and close from activity cond execs (official ... | SMALL | Activities and events |
| FEA-218 | Drafts alone (`DraftOwnerStartInviteReq`): official start checks (min players, a dungeon ... | SMALL | Activities and events |
| FEA-219 | Drafts in co-op: the guest gets the invite (`DraftGuestReplyInviteReq`), an all-agree ... | SMALL | Activities and events |
| FEA-220 | Executors for `StartMatchedPlay` and `RunDraftExec`'s `AutostartGallery`: a matched play ... | SMALL | Activities and events |
| FEA-382 | Hide and seek general matching (match 1001), official `checkGeneralMatch` and ... | SMALL | Activities and events |
| FEA-383 | Hide and seek started by a match, official `onGeneralMatchSucc` and ... | SMALL | Activities and events |
| FEA-393 | Bounce conjuring general matching (match 1002), official `checkGeneralMatch`'s bounce ... | SMALL | Activities and events |
| FEA-394 | Char amusement started by a match (match 1004), official `checkGeneralMatch`'s and ... | SMALL | Activities and events |
| FEA-224 | Operator `activity` calendar entries (admin `activity calendar set` and `remove`) reach ... | SMALL | Activities and events |
| FEA-225 | Records follow the calendar: an opening entry creates a record and adds its watchers ... | SMALL | Activities and events |
| FEA-333 | A removed entry reaches the client as finished, whether the player is online, logged out ... | SMALL | Activities and events |
| FEA-226 | An entry's open conds gate it per player (it appears without a relog once they hold, e.g. ... | SMALL | Activities and events |
| FEA-227 | The events menu: the login `ActivityScheduleInfoNotify` (rank 2300) after each settled ... | SMALL | Activities and events |
| FEA-228 | `GetActivityScheduleReq`, `ActivityTakeAllScoreRewardReq` and `GetOpActivityInfoReq` ... | SMALL | Activities and events |
| FEA-229 | Every official activity type has its type code (the 128 post-3.4 codes recovered from the ... | SMALL | Activities and events |
| FEA-230 | Activity cond types (`ActivityCondStateChangeNotify`): official base cond types (days ... | SMALL | Activities and events |
| FEA-334 | Cond groups (AND unless combined, OR, override) and cond states: met, expired (a met cond ... | SMALL | Activities and events |
| FEA-335 | Conds are rechecked on quest, quest var, bundle and reward changes and at the daily ... | SMALL | Activities and events |
| FEA-349 | Cond execs: a cond entering the met set runs its server `meetExec`, one expiring its ... | SMALL | Activities and events |
| FEA-391 | More base cond execs, on any activity (official `BaseActivity::execAction`) ... | SMALL | Activities and events |
| FEA-392 | Transfer point interaction (official `disable_transfer_point_interaction_set_`) ... | SMALL | Activities and events |
| FEA-395 | Music game kind (official `MusicGameActivity`, reruns 5050 and 5072) ... | SMALL | Activities and events |
| FEA-396 | Sumo kind (official `SumoActivity`, reruns 5040, 5076 and 5094): a new record lays out ... | SMALL | Activities and events |
| FEA-397 | Photo kind (official `PhotoActivity`, reruns 5068 and 5108): a new record lays out the ... | SMALL | Activities and events |
| FEA-231 | An activity's conds come from its `condGroupId` through the cond group table (a group the ... | SMALL | Activities and events |
| FEA-232 | Quest links: `ACTIVITY_END` accept triggers on a settled schedule (a schedule the ... | SMALL | Activities and events |
| FEA-233 | Progress of an open activity's watcher reaches the client ... | SMALL | Activities and events |
| FEA-336 | An auto-grant watcher claims itself when it finishes, and its one ... | SMALL | Activities and events |
| FEA-337 | `ActivityTakeWatcherRewardReq` (1504) pays a finished watcher once, refusing unfinished ... | SMALL | Activities and events |
| FEA-338 | The batch claim (`ActivityTakeWatcherRewardBatchReq`, 24101) takes every finished watcher ... | SMALL | Activities and events |
| FEA-234 | Score rewards (`ActivityTakeScoreRewardReq`, 25112): a reached row pays, one above the ... | SMALL | Activities and events |
| FEA-363 | Activity score limit: a cond's `SET_SCORE_LIMIT` exec sets the activity's limit to its ... | SMALL | Activities and events |
| FEA-235 | `ActivityBannerClearReq` clears the banner once and `ActivityPlayOpenAnimNotify` marks ... | SMALL | Activities and events |
| FEA-339 | `ActivitySelectAvatarCardReq` (4473), official `selectAvatarCard`: on an open activity ... | SMALL | Activities and events |
| FEA-236 | Push tips: `TryRecordActivityPushTips` records an opening activity's tip once and lists ... | SMALL | Activities and events |
| FEA-237 | Schedule reads for scripts: `GetActivityOpenAndCloseTimeByScheduleId` (`{0, 0}` without ... | SMALL | Activities and events |
| FEA-238 | Every `cmd_activity.proto` request with a command id and no design answers ... | SMALL | Activities and events |
| FEA-239 | A dungeon or gallery settle reaches the open activity that lists the dungeon ... | SMALL | Activities and events |
| FEA-240 | A lending kind's lent mirrors leave at settle and drop. | SMALL | Activities and events |
| FEA-241 | Activity records are saved in the `feature-activity/activities` save part; a record of an ... | SMALL | Activities and events |
| FEA-369 | Activity ability groups: an activity's `ActivityAbilityGroupExcelConfigData` rows naming ... | SMALL | Activities and events |
| FEA-242 | `SignInInfoReq` (28108) answers an empty list with no sign-in schedule open or next ... | SMALL | Activities and events |
| FEA-243 | `OpActivityStateNotify` (20380) sent in the login burst (rank 2700, official ... | SMALL | Activities and events |
| FEA-244 | Stellar Reunion: see FUT-13. | SMALL | Activities and events |
| FEA-371 | The Paimon menu's `ReunionBriefInfoReq` (4610) is answered on 20945 in every build ... | SMALL | Activities and events |
| FEA-373 | Web event red dot: `SetH5ActivityRedDotTimestampReq` (4759) stores the client's timestamp ... | SMALL | Activities and events |
| FEA-381 | Web events (official `PlayerH5ActivityComp`): schedules come from the pack's optional ... | SMALL | Activities and events |
| FEA-400 | Ops red points (official `PlayerH5ActivityComp`'s red point check): rows come from the ... | SMALL | Activities and events |
| FEA-364 | Sign-in and op activity schedules come from the pack (`Server/SignInSchedule` ... | SMALL | Activities and events |
| FEA-245 | Effigy challenge (`StartEffigyChallengeReq`, the console's `actdungeon effigy`): a ... | SMALL | Activities and events |
| FEA-367 | The effigy challenge settle (`DungeonChallengeFinishNotify`'s effigy result at 1006, a ... | SMALL | Activities and events |
| FEA-246 | Effigy challenge V2 (Hypostatic Symphony: Dissonant Verse) ... | SMALL | Activities and events |
| FEA-247 | Channeller slab loop dungeons (`ChannellerSlabEnterLoopDungeonReq` from a `DungeonEntry` ... | SMALL | Activities and events |
| FEA-368 | The slab loop dungeon settle (`DungeonChallengeFinishNotify`'s slab result at 990, a ... | SMALL | Activities and events |
| FEA-248 | Slab buffs, tokens, the assist and the loop dungeons' condition picks and first pass ... | SMALL | Activities and events |
| FEA-249 | Char amusement (activity 5099): the dungeon on its first level's gallery scene ... | SMALL | Activities and events |
| FEA-250 | Mist trial (activity 5114): the event page lists the schedule's levels open from their ... | SMALL | Activities and events |
| FEA-251 | The mist trial run: the gallery's start sets the level's `serverGlobalValueKey` on the ... | SMALL | Activities and events |
| FEA-252 | The mist trial settle: a won gallery records the first pass, the fastest clear and its ... | SMALL | Activities and events |
| FEA-253 | The mist trial settle's exhibition keys (official `settleExhibitonData`'s server-keyed ... | SMALL | Activities and events |
| FEA-254 | Fungus fighter training and plot dungeons (`actdungeon fungus`, `fungusplot`) ... | SMALL | Activities and events |
| FEA-255 | The crystal link kind: the entry (`CrystalLinkEnterDungeonReq`) with its team and buff ... | SMALL | Activities and events |
| FEA-401 | The instable spray kind: the stages and their opens, the entry ... | SMALL | Activities and events |
| FEA-256 | Channeller slab (Energy Amplifier Initiation, 2004 and 5053): each open stage's active ... | SMALL | Activities and events |
| FEA-257 | The slab event page: every stage with its rounds' camps and active camp, the loop dungeon ... | SMALL | Activities and events |
| FEA-258 | Expedition (5017) daily challenges: every challenge row listed, each reset day's ... | SMALL | Activities and events |
| FEA-259 | Expedition paths, assists and their requests. | SMALL | Activities and events |
| FEA-260 | Vintage (2016) presents: a stage opens on its rows' first open day and loads its untaken ... | SMALL | Activities and events |
| FEA-261 | Vintage camps: a stage opens on its camps' open day with its first camp's bundle ... | SMALL | Activities and events |
| FEA-262 | Vintage booth decorations: booth furniture obtained while the schedule is open counts and ... | SMALL | Activities and events |
| FEA-263 | Vintage booth decorating (`VintageDecorateBoothReq`, the `VINTAGE_DECORATION_COMPLETE` ... | SMALL | Activities and events |
| FEA-340 | Vintage hunting: its gallery and its quest content caller ... | SMALL | Activities and events |
| FEA-341 | The Vintage Market store (`VintageMarketStartStorePlayReq` ... | SMALL | Activities and events |
| FEA-356 | Vintage Market bargains (2016): a market bargain finished while the event is open records ... | SMALL | Activities and events |
| FEA-264 | Lantern Rite (2010): the runtime Lua-use value (`GetLanternRiteValue` ... | SMALL | Activities and events |
| FEA-265 | Luminance stone challenge (5079): the lowest stage on start, its bundle registered from ... | SMALL | Activities and events |
| FEA-266 | Fungus fighter (2017) camps: each open camp's bundle groups register from its unlock day ... | SMALL | Activities and events |
| FEA-267 | Fungus fighter cultivation by request, renaming, the training runtime, round settle and ... | SMALL | Activities and events |
| FEA-268 | Summer time (2005) float signal groups register while the activity is open ... | SMALL | Activities and events |
| FEA-342 | Summer time sprint boat races settle and move their ... | SMALL | Activities and events |
| FEA-269 | Treasure seelie (5091): each region's chest group registers from its open day (also at ... | SMALL | Activities and events |
| FEA-365 | Treasure seelie (5091) region chests: a chest of the earliest open region not yet done ... | SMALL | Activities and events |
| FEA-402 | Treasure hunt V4 (5174) regions, on official 3.4's treasure seelie twin: each region's ... | SMALL | Activities and events |
| FEA-270 | Treasure map (5011): at start each region's spot groups drawn with their tier's tokens ... | SMALL | Activities and events |
| FEA-271 | Winter camp (2009): once official's open execs ran, explore and battle stages start by ... | SMALL | Activities and events |
| FEA-272 | Find hilichurl (5024): `FinishFindHilichurlLevel` finishes the next day's level from its ... | SMALL | Activities and events |
| FEA-273 | The treasure map kind past its reduced state: regions and their unlock, the detector ... | SMALL | Activities and events |
| FEA-343 | Winter camp (2009) past its reduced state: official's open and close cond execs start the ... | SMALL | Activities and events |
| FEA-344 | Find hilichurl (5024) past its reduced state: the close cond exec (and the settle, if it ... | SMALL | Activities and events |
| FEA-274 | Delivery (5006): its watcher table lives from start to settle; a failing watcher fails ... | SMALL | Activities and events |
| FEA-359 | Delivery (5006) finished quests: a delivery's parent quest finished while the event is ... | SMALL | Activities and events |
| FEA-348 | Retired-page stand-in: a finished talk that opens a page the 7.2 client lacks (the ... | SMALL | Activities and events |
| FEA-275 | Hide and seek (5111): the GM `hideandseek start` checks the opening activity, the world ... | SMALL | Activities and events |
| FEA-276 | Dig: `DigSetSearchingTarget` sets a bundle's searching target once (5 for a missing ... | SMALL | Activities and events |
| FEA-277 | Aster: `CreateAsterMidGeneralRewardGadget` makes the frame group's gadget with the mid ... | SMALL | Activities and events |
| FEA-278 | Fleur fair: `GetFleurFairDungeonSectionId` reads the dungeon player's latest section ... | SMALL | Activities and events |
| FEA-279 | The `FLEUR_FAIR` kind: the dungeon unlock exec, the dungeon entry gate, the ... | SMALL | Activities and events |
| FEA-280 | Fleur fair play watchers: the balloon and fall galleries' score reach reports move their ... | SMALL | Activities and events |
| FEA-281 | Activity play watchers of activities no 7.2 activity lists (bounce conjuring gallery 7006 ... | SMALL | Activities and events |
| FEA-282 | Coin collect's level watchers count a finished level by its coins. | SMALL | Activities and events |
| FEA-283 | The roguelike dungeon and rogue diary kinds; the room, card, curse, trap and diary calls ... | SMALL | Activities and events |
| FEA-284 | Graven Innocence and its photo records; `InvaildGravenPhotoBundleMark` marks the bundle ... | SMALL | Activities and events |
| FEA-362 | Character trials (`TRIAL_AVATAR`, 5002): the detail lists each index of the schedule's ... | SMALL | Activities and events |
| FEA-285 | The stubbed activity requests, each a kind to design: Irodori chess ... | SMALL | Activities and events |
| FEA-345 | The `CHESS` kind for the 12 `DUNGEON_CHESS` dungeons (7400 to 7411), the chess ... | SMALL | Activities and events |
| FEA-366 | Chess (5037) exp and level: chess exp (item 129) obtained while the chess is open adds up ... | SMALL | Activities and events |
| FEA-286 | The gear kind's quest content caller (`GearActivityFinishPlayPictureReq`, its ... | SMALL | Activities and events |
| FEA-346 | The gacha activity kind (2703, official 3.4 `GachaActivity`) and its quest content caller ... | SMALL | Activities and events |
| FEA-347 | The fungus fighter's runtime cultivation counting its cultivate row's `taskId` (the GM ... | SMALL | Activities and events |
| FEA-357 | Irodori (2012) flower themes: the GM `irodori flowerfinish <theme_id>` (official ... | SMALL | Activities and events |
| FEA-358 | Irodori flower arranging, poetry scanning and filling, chess and master galleries by ... | SMALL | Activities and events |
| FEA-374 | Brick breaker (3.x limited event, 7.2 activities 2018 and 5261) ... | SMALL | Activities and events |
| FEA-287 | Exhibition values over official 3.4's exhibition rows (`Server/PlayerExhibition.json` ... | SMALL | Activities and events |
| FEA-288 | `AfterSuccess` writes are held per challenge or gallery run (at most 1000 uids) and land ... | SMALL | Activities and events |
| FEA-289 | Exhibition watchers: `EXHIBITION_ACCUMULABLE_VALUE` steps by what a write added (a late ... | SMALL | Activities and events |
| MP-44 | The operator calendar (`activity.calendar.set` and `remove`) changes the activities ... | SMALL | Activities and events |
| PRO-246 | Group links and region searches decode on their 7.2 ids: `GroupLinkAllNotify` (4929) ... | SMALL | Activities and events |
| PRO-111 | Gallery drafts decode: `DraftGuestReplyInviteReq` (2104, draft 1, answer 2) and ... | SMALL | Activities and events |
| PRO-114 | The mist trial entry decodes: `MistTrialSelectAvatarAndEnterDungeonReq` (9887, trial 10 ... | SMALL | Activities and events |
| PRO-115 | `SceneGalleryEffigyChallengeV2Info` carries the start time, the challenge skill's ... | SMALL | Activities and events |
| PRO-317 | The slab loop result decodes at its 7.2 fields: `DungeonChallengeFinishNotify` 990 and ... | SMALL | Activities and events |
| PRO-262 | The rest of the gallery draft messages decode on their 7.2 ids ... | SMALL | Activities and events |
| PRO-127 | The Events menu decodes: `GetActivityInfoReq` (22947, ids 5) and `Rsp` (26746, info 2) ... | SMALL | Activities and events |
| PRO-128 | Sign-in decodes: `SignInInfoReq` (28108, empty) and `Rsp` (27018, list 9, retcode 6) ... | SMALL | Activities and events |
| PRO-129 | Activity task rewards decode: `ActivityTakeWatcherRewardReq` (1504, watcher 6, activity ... | SMALL | Activities and events |
| PRO-130 | Single-player galleries decode: `InterruptGalleryReq` (29535, gallery 13) and ... | SMALL | Activities and events |
| PRO-131 | The activity page requests have 7.2 commands: `ActivityBannerClearReq` (26842, its ... | SMALL | Activities and events |
| PRO-159 | The activity dungeon entry requests `StartEffigyChallengeReq` ... | SMALL | Activities and events |
| PRO-160 | The Effigy Challenge requests `EffigyChallengeV2ChooseSkillReq` ... | SMALL | Activities and events |
| PRO-161 | The Channeller Slab loop dungeon requests `ChannellerSlabEnterLoopDungeonReq` ... | SMALL | Activities and events |
| PRO-173 | The Bartender requests `BartenderCancelOrderReq`, `BartenderCompleteOrderReq` and ... | SMALL | Activities and events |
| PRO-174 | The Sea Lamp requests `SeaLampContributeItemReq`, `SeaLampTakeContributionRewardReq` and ... | SMALL | Activities and events |
| PRO-175 | The Vintage Market requests `VintageMarketDeliverItemReq` ... | SMALL | Activities and events |
| PRO-176 | The Fungus Fighters requests `FungusCultivateReq` and `FungusRenameReq`: the server ... | SMALL | Activities and events |
| PRO-177 | The Lantern Rite fireworks reform `LanternRiteDoFireworksReformReq`: the server answers ... | SMALL | Activities and events |
| PRO-178 | The roguelike and rogue diary requests `EquipRoguelikeRuneReq` ... | SMALL | Activities and events |
| PRO-179 | The Fleur Fair requests `FleurFairMusicGameStartReq`, `FleurFairMusicGameSettleReq` and ... | SMALL | Activities and events |
| PRO-180 | The coin collect skill choice `CoinCollectChooseSkillReq`: the server answers it on the ... | SMALL | Activities and events |
| PRO-181 | The one-request activity requests `AkaFesRhythmFinishPlayReq` ... | SMALL | Activities and events |
| PRO-308 | The character trial detail and dungeon notify have 7.2 fields and a command ... | SMALL | Activities and events |
| PRO-182 | The expedition challenge activity's `ExpeditionStartReq` and ... | SMALL | Activities and events |
| PRO-183 | The mist trial floor notify `MistTrialFloorLevelNotify` has a 7.2 command; the dig mark ... | SMALL | Activities and events |
| PRO-184 | The seven gallery score notifies `GalleryBalloonShootNotify` ... | SMALL | Activities and events |
| PRO-185 | `CharAmusementInfo` carries `preview_stage_index` and `total_cost_time`. | SMALL | Activities and events |
| PRO-186 | The Irodori master gallery start decodes: `IrodoriMasterStartGalleryReq` (2142, level 14 ... | SMALL | Activities and events |
| PRO-132 | The music game's UGC messages decode: `UgcNotify` (27319, `is_ugc_feature_closed` 8) ... | SMALL | Activities and events |
| PRO-273 | Activity schedules, tasks and score rewards decode on their 7.2 ids ... | SMALL | Activities and events |
| PRO-274 | The sign-in and bonus replies decode on their 7.2 ids: `GetSignInRewardReq` (7846) ... | SMALL | Activities and events |

### Serenitea Pot

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-188 | The Serenitea Pot teapot (gadget creator): Place stands it in front of the avatar and ... | SMALL | Serenitea Pot |
| FEA-323 | Placing the teapot again retracts the old one, behind its gadget cooldown. | SMALL | Serenitea Pot |
| FEA-324 | The teapot goes on a scene change, and Place in a domain is refused. | SMALL | Serenitea Pot |
| FEA-325 | The teapot goes once its owner is more than 80 m away. | SMALL | Serenitea Pot |
| FEA-326 | The teapot goes when its owner enters combat within its `combatDestroyDistance`. | SMALL | Serenitea Pot |
| HOM-1 | The login burst carries the home: `PlayerHomeCompInfoNotify` (realms, seen realms, the ... | SMALL | Serenitea Pot |
| HOM-2 | The client asks for the home data again (`GetPlayerHomeCompInfoReq` 9546), answered with ... | SMALL | Serenitea Pot |
| HOM-3 | Before a realm is chosen, the placed pot opens the realm choice page; the client sends no ... | SMALL | Serenitea Pot |
| HOM-4 | Choosing the first realm (`HomeChooseModuleReq`) creates the home once, only for a free ... | SMALL | Serenitea Pot |
| HOM-5 | Item unlocks: a realm item adds the realm (`HomeModuleUnlockNotify`; one without a realm ... | SMALL | Serenitea Pot |
| HOM-110 | A suite unlock item (`ITEM_USE_UNLOCK_FURNITURE_SUITE`) is checked before it is used: its ... | SMALL | Serenitea Pot |
| HOM-6 | A newly unlocked realm is marked seen once viewed (`HomeModuleSeenReq`), only when ... | SMALL | Serenitea Pot |
| HOM-7 | Using the pot (`TryEnterHomeReq`) checks the entry open state, a chosen realm, the pot ... | SMALL | Serenitea Pot |
| HOM-8 | Entering the own realm from the pot loads the current realm's exterior at its born point ... | SMALL | Serenitea Pot |
| HOM-9 | Leaving the realm through Tubby (`BackMyWorldReq`) quits the home ... | SMALL | Serenitea Pot |
| HOM-10 | Teleporting from the realm's map to a Teyvat waypoint (`CrossWorldTransfer`) unloads the ... | SMALL | Serenitea Pot |
| HOM-11 | A login after the client died inside the realm lands in Teyvat where the pot was used. | SMALL | Serenitea Pot |
| HOM-12 | A home world runs in its own world task, claimed from node; an empty home lingers for the ... | SMALL | Serenitea Pot |
| HOM-13 | Home saves: a dirty home saves every `home_save_interval_ms` one version up, the owner ... | SMALL | Serenitea Pot |
| HOM-14 | A home claimed by another game on node's say (`home.drop`, or a lost re-announce) is ... | SMALL | Serenitea Pot |
| HOM-15 | The facts of an owner online on a third game (neither the visitor's nor the home's) reach ... | SMALL | Serenitea Pot |
| HOM-16 | Entering a home scene sends `HomeBasicInfoNotify` and the comfort notify first; after ... | SMALL | Serenitea Pot |
| HOM-105 | `HomeGetBasicInfoReq` (7.2 28172, which the 7.2 client sends once per home entry and ... | SMALL | Serenitea Pot |
| HOM-17 | A home world counts as multiplayer: the in-world clock keeps running while the Paimon ... | SMALL | Serenitea Pot |
| HOM-18 | Changing the realm layout (`HomeChangeModuleReq`) loads the new realm, despawns the old ... | SMALL | Serenitea Pot |
| HOM-19 | The main house door jumps into its interior room (`HomeSceneJumpReq`, entered as ... | SMALL | Serenitea Pot |
| HOM-87 | A home room is entered at its scene script born point, standing on the floor facing the ... | SMALL | Serenitea Pot |
| HOM-20 | Swapping the main house for another house piece and saving changes the realm's room to ... | SMALL | Serenitea Pot |
| HOM-21 | The map's teleport to the realm's safe point (`HomeTransferReq`) lands at the exterior's ... | SMALL | Serenitea Pot |
| HOM-102 | Teleporting to a placed teleport waypoint from the realm map (`HomeTransferReq` by guid) ... | SMALL | Serenitea Pot |
| HOM-22 | The realm map marks (`HomeMarkPointNotify`): companions, fields, suites, teleport points ... | SMALL | Serenitea Pot |
| HOM-23 | The owner's unlocked world scenes reach players in the owner's home, so a visitor's map ... | SMALL | Serenitea Pot |
| HOM-24 | Edit mode: entering sends the pre-change notify to everyone in the home and waits for ... | SMALL | Serenitea Pot |
| HOM-25 | A saved layout (`HomeUpdateArrangementInfoReq`) is checked in official ... | SMALL | Serenitea Pot |
| HOM-101 | A save with nothing changed (`HomeSaveArrangementNoChangeReq`) is answered at once, so ... | SMALL | Serenitea Pot |
| HOM-88 | A block's load is checked against the 7.2 area high load limit (16000), before the ... | SMALL | Serenitea Pot |
| HOM-26 | A 7.2 save lists only its edited blocks; the others are kept as they are and only the ... | SMALL | Serenitea Pot |
| HOM-27 | The owner is granted one furniture item per default piece of each unlocked block on the ... | SMALL | Serenitea Pot |
| HOM-28 | Group furniture (a root piece and its units) is checked against its `HomeGroupConfig` ... | SMALL | Serenitea Pot |
| HOM-29 | Adeptal energy is computed on the server (block comfort capped at the area max, doors and ... | SMALL | Serenitea Pot |
| HOM-30 | Saves and edit mode changes have the cooldowns of `CONST_VALUE_HOME_CD_LIMIT`, and a save ... | SMALL | Serenitea Pot |
| HOM-31 | The realm's placed furniture counts reach the furnishing inventory ... | SMALL | Serenitea Pot |
| HOM-32 | Outside the home the realm screens read the owner's snapshot: trust rank, current realm ... | SMALL | Serenitea Pot |
| HOM-33 | The weekend djinn spots stay on the server: a weekday arrangement carries no ... | SMALL | Serenitea Pot |
| HOM-34 | Changing the realm music (`HomeChangeBgmReq`): the owner, outside edit mode, sets the ... | SMALL | Serenitea Pot |
| HOM-35 | Trust rank level and exp live in the home (`HomeBasicComp`): exp levels up through the ... | SMALL | Serenitea Pot |
| HOM-36 | Trust rank level rewards (`GetHomeLevelUpRewardReq`). | SMALL | Serenitea Pot |
| HOM-37 | Realm currency and companionship exp accrue by wall clock at the most comfortable realm's ... | SMALL | Serenitea Pot |
| HOM-38 | Claiming the realm currency jar (`HomeResourceTakeHomeCoinReq`), only from inside a home ... | SMALL | Serenitea Pot |
| HOM-39 | Claiming companionship exp (`HomeResourceTakeFetterExpReq`) for each placed companion ... | SMALL | Serenitea Pot |
| HOM-40 | The craft page loads its slots (`FurnitureMakeReq` 28799), as many as the trust rank's ... | SMALL | Serenitea Pot |
| HOM-41 | Crafting furniture: start pays the materials into a slot, the finish timer runs by wall ... | SMALL | Serenitea Pot |
| HOM-93 | A running craft finished early pays the accelerate item. | SMALL | Serenitea Pot |
| HOM-94 | Cancelling a running craft refunds every material and frees the slot. | SMALL | Serenitea Pot |
| HOM-95 | Only the first make of a furniture item grants trust exp. | SMALL | Serenitea Pot |
| HOM-96 | A companion with the return talent gives half the materials back on matching furniture. | SMALL | Serenitea Pot |
| HOM-103 | Claiming every finished craft at once (7.2 `TakeFurnitureMakeAllReq`) runs each take from ... | SMALL | Serenitea Pot |
| HOM-104 | The 7.2 craft slot unlock effect plays once per new slot: the count the client reports ... | SMALL | Serenitea Pot |
| HOM-42 | A friend helps a running craft (`FurnitureMakeHelpReq`), applied for an offline owner at ... | SMALL | Serenitea Pot |
| HOM-43 | Placed companions, animals, pond fish, the teapot spirit and the merchant spawn in the ... | SMALL | Serenitea Pot |
| HOM-44 | Talking to a placed companion (`HomeAvatarTalkReq`) records the talk; an undeployed ... | SMALL | Serenitea Pot |
| HOM-45 | Companion reward events appear when the companion's suite holds it, pay once (head event ... | SMALL | Serenitea Pot |
| HOM-92 | A placed companion's summon event (`HOME_AVATAR_SUMMON_EVENT`, official ... | SMALL | Serenitea Pot |
| HOM-106 | A placed companion's costume change (official ... | SMALL | Serenitea Pot |
| HOM-109 | A placed server gadget furnishing (`specialFurnitureType` `ServerGadget`) spawns the ... | SMALL | Serenitea Pot |
| HOM-46 | Sowing a field (`HomePlantSeedReq`) takes the seeds as a cost; a seed for another field ... | SMALL | Serenitea Pot |
| HOM-89 | A save that places a new field sends the owner `HomePlantInfoNotify` at once, so the ... | SMALL | Serenitea Pot |
| HOM-47 | Crops grow by wall time, also while the home is unloaded: the sprout gadget appears after ... | SMALL | Serenitea Pot |
| HOM-48 | Harvesting a ripe crop as the owner gives the item and frees the slot; a tree crop shows ... | SMALL | Serenitea Pot |
| HOM-49 | Crops stay through a leave and return, and a field moved in edit mode keeps its crops; a ... | SMALL | Serenitea Pot |
| HOM-50 | Weeding a sown sub field (`HomePlantWeedReq`) clears it and its crop. | SMALL | Serenitea Pot |
| HOM-51 | The client asks for the plant data (`HomePlantInfoReq`). | SMALL | Serenitea Pot |
| HOM-52 | Stocking a furniture pond (`HomeUpdateFishFarmingInfoReq`) checks every pond's fish ... | SMALL | Serenitea Pot |
| HOM-53 | Stocked fish swim in the pond as monsters at its born points, refreshed at once on a ... | SMALL | Serenitea Pot |
| HOM-54 | A pond removed in edit mode loses its fish, and a pond placed again starts empty. | SMALL | Serenitea Pot |
| HOM-55 | The fishpond of exteriors 2005 and 2006 (`HomeUpdateScenePointFishFarmingInfoReq` 22050 ... | SMALL | Serenitea Pot |
| HOM-56 | Fish tanks (373602, 373604) with their own capacities and swimming fish. | SMALL | Serenitea Pot |
| HOM-57 | The fish farming reply and request (`HomeUpdateFishFarmingInfoRsp` ... | SMALL | Serenitea Pot |
| HOM-58 | A placed co-op picture frame keeps the picture the owner picks ... | SMALL | Serenitea Pot |
| HOM-59 | Customisable furniture (`HomeEditCustomFurnitureReq`): a part tree checked against its ... | SMALL | Serenitea Pot |
| HOM-111 | A co-op picture frame takes only a hangout picture the owner may show (official ... | SMALL | Serenitea Pot |
| HOM-60 | The realm merchant's shop opens Friday 04:00 to Monday 04:00 (visitors from Saturday ... | SMALL | Serenitea Pot |
| HOM-98 | The merchant rolls as many goods as the trust rank's pool count, without repeating ... | SMALL | Serenitea Pot |
| HOM-99 | The merchant's buy limits are shared by every buyer and each buy is told to the other ... | SMALL | Serenitea Pot |
| HOM-61 | The merchant's spot is rolled on official's owner, realm and week seed, so the Serenitea ... | SMALL | Serenitea Pot |
| HOM-62 | A realm chosen or changed while the shop is open has its merchant at once. | SMALL | Serenitea Pot |
| HOM-63 | The friend entry option (`SetFriendEnterHomeOptionReq`): "allow friends directly" ... | SMALL | Serenitea Pot |
| HOM-64 | A friend visits a realm directly from the friend list (visitor checks in official order ... | SMALL | Serenitea Pot |
| HOM-65 | "Friends need my approval": an online owner gets the visit request popup (7.2 ... | SMALL | Serenitea Pot |
| HOM-90 | With "friends need my approval" and the owner offline, a visit is refused with ... | SMALL | Serenitea Pot |
| HOM-107 | An offline owner's friend entry option is the one its last social brief published, over ... | SMALL | Serenitea Pot |
| HOM-66 | A home hosted on another game server is judged there (`home.enter` carries the requested ... | SMALL | Serenitea Pot |
| HOM-67 | The owner kicks a visitor from the realm's player list (`HomeKickPlayerReq`); the visitor ... | SMALL | Serenitea Pot |
| HOM-68 | Visitors stay when the owner logs out or leaves (edit mode ends, the owner card ... | SMALL | Serenitea Pot |
| HOM-69 | A home takes four players and keeps a slot for an absent owner; entry is refused during ... | SMALL | Serenitea Pot |
| HOM-70 | The owner is told when a visitor enters (`OtherPlayerEnterHomeNotify`) and leaves ... | SMALL | Serenitea Pot |
| HOM-71 | The blueprint page (`HomeGetBlueprintSlotInfoReq` 1177) lists the 20 slots of the slot ... | SMALL | Serenitea Pot |
| HOM-72 | Creating a blueprint publishes the current block's layout to multi's share-code index and ... | SMALL | Serenitea Pot |
| HOM-73 | Searching a share code (`HomeSearchBlueprintReq` 1311) and previewing it in edit mode ... | SMALL | Serenitea Pot |
| HOM-74 | A slot's copy option off makes its code unsearchable by others (owner-only ... | SMALL | Serenitea Pot |
| HOM-75 | Deleting a filled slot empties it and removes its code from the index (owner only). | SMALL | Serenitea Pot |
| HOM-76 | Saving a searched blueprint into an own slot (`HomeSaveBlueprintToSlotReq`, 7.2 2900) ... | SMALL | Serenitea Pot |
| HOM-77 | Blueprint cooldowns and the friend copy option. | SMALL | Serenitea Pot |
| HOM-78 | The wood exchange (`GetHomeExchangeWoodInfoReq`, `HomeExchangeWoodReq` 25790) trades ... | SMALL | Serenitea Pot |
| HOM-91 | Each wood's weekly exchange limit (50) and count are kept and shown, refused past the ... | SMALL | Serenitea Pot |
| HOM-79 | A home gallery piece's record board (`HomeGetGroupRecordReq` 26657 ... | SMALL | Serenitea Pot |
| HOM-80 | Home block groups: group furniture (racing, balloon, stake, seek pieces) loads its home ... | SMALL | Serenitea Pot |
| HOM-81 | Home galleries (racing, balloon, seek furniture, stake) run, settle and keep their ... | SMALL | Serenitea Pot |
| HOM-100 | Home racing and seek groups' following members take official `pos_follow_config_id_map`. | SMALL | Serenitea Pot |
| HOM-82 | Entering the own realm and entering any home's room report to their watchers ... | SMALL | Serenitea Pot |
| HOM-83 | A saved layout reports its placed furniture, furniture types, listed furniture, sets and ... | SMALL | Serenitea Pot |
| HOM-84 | Adeptal energy reports to the comfort watchers (`HOME_MODULE_COMFORT_VALUE` ... | SMALL | Serenitea Pot |
| HOM-85 | Harvests report to the field gather watchers by gather or field. | SMALL | Serenitea Pot |
| HOM-86 | Formula and music counts, crafts, trust rank, realm currency, and companion talks and ... | SMALL | Serenitea Pot |
| HOM-108 | A paid `HomePlantSeedReq` reports once to the `HOME_DO_PLANT` watchers, however many ... | SMALL | Serenitea Pot |
| HOM-97 | Obtained wood reports its count and type to the `OBTAIN_WOOD_COUNT` and ... | SMALL | Serenitea Pot |
| PRO-133 | Realm entry decodes: `TryEnterHomeReq` (1084, own uid 10, point 8, main house 14, safe ... | SMALL | Serenitea Pot |
| PRO-300 | `GetHomeLevelUpRewardReq` decodes on 4857 with the level at 9 and is answered on 2562 ... | SMALL | Serenitea Pot |
| PRO-169 | The empty realm requests the home module sends at entry decode ... | SMALL | Serenitea Pot |
| PRO-134 | Moving inside the realm decodes: `HomeSceneInitFinishReq` (9118, empty) answered by ... | SMALL | Serenitea Pot |
| PRO-135 | Edit mode decodes, the group pieces' `virtual_furniture_list` at 11 and `block_id` at 3 ... | SMALL | Serenitea Pot |
| PRO-289 | A save with nothing changed decodes: `HomeSaveArrangementNoChangeReq` (21325, scene 12) ... | SMALL | Serenitea Pot |
| PRO-290 | `HomeMarkPointNotify` (5234) decodes with the exterior's safe point at 9 and the teapot ... | SMALL | Serenitea Pot |
| PRO-136 | Fields decode: `HomePlantSeedReq` (20900, seeds 10, index 3, field 9) with `Rsp` (25392 ... | SMALL | Serenitea Pot |
| PRO-137 | Furniture crafting decodes: `FurnitureMakeStartReq` (23474, make 5, avatar 3) and ... | SMALL | Serenitea Pot |
| PRO-138 | Realm gallery records decode: `HomeGetGroupRecordReq` (26657) and ... | SMALL | Serenitea Pot |
| PRO-170 | The realm limited shop decodes: `HomeLimitedShopGoodsListReq` (8208, empty) answered on ... | SMALL | Serenitea Pot |
| PRO-171 | Realm blueprints decode: `HomeSearchBlueprintReq` (1311, code 15) ... | SMALL | Serenitea Pot |
| PRO-172 | A realm visit answer decodes: `PlayerApplyEnterHomeResultReq` (7623, asker 3, answer 10). | SMALL | Serenitea Pot |
| PRO-315 | The owner's agreement to a friend's blueprint copy goes to the visitor on its 7.2 id ... | SMALL | Serenitea Pot |
| PRO-316 | The 7.2 `HomeBlueprintSlotInfo` bool at field 4 decodes. It is `is_copy_need_approval` ... | SMALL | Serenitea Pot |
| PRO-139 | Realm wood exchange decodes: `GetHomeExchangeWoodInfoRsp` (25452) lists each ... | SMALL | Serenitea Pot |
| PRO-155 | Taking the realm currency has a 7.2 command: `HomeResourceTakeHomeCoinReq` (3464, empty) ... | SMALL | Serenitea Pot |
| PRO-156 | Taking the companion trust has a 7.2 command: `HomeResourceTakeFetterExpReq` (1980 ... | SMALL | Serenitea Pot |
| PRO-157 | Changing the realm music has a 7.2 command: `HomeChangeBgmReq`. Behaviour: HOM-34. | SMALL | Serenitea Pot |
| PRO-158 | Helping a friend's furniture craft has a 7.2 command: `FurnitureMakeHelpReq` (2237 ... | SMALL | Serenitea Pot |
| PRO-277 | Picking a realm layout decodes on their 7.2 ids: `HomeChooseModuleReq` (8792) ... | SMALL | Serenitea Pot |
| PRO-278 | The realm entry replies, visits and kicks decode on their 7.2 ids: `TryEnterHomeRsp` ... | SMALL | Serenitea Pot |
| PRO-279 | The rest of the edit mode messages decode on their 7.2 ids: `HomeChangeEditModeReq` ... | SMALL | Serenitea Pot |
| PRO-280 | The rest of the furniture crafting messages decode on their 7.2 ids ... | SMALL | Serenitea Pot |
| PRO-291 | Furniture take-all and the craft slot unlock decode on their 7.2 ids ... | SMALL | Serenitea Pot |
| PRO-293 | `TakeFurnitureMakeAllRsp` carries the taken make ids at 5 (Starlight-Protocol's 6.5 ... | SMALL | Serenitea Pot |
| PRO-295 | `HomeGetBasicInfoReq` decodes on 28172, an empty request. Behaviour: HOM-105. | SMALL | Serenitea Pot |
| PRO-281 | Realm companions decode on their 7.2 ids: `HomeAvatarTalkReq` (28860) ... | SMALL | Serenitea Pot |
| PRO-282 | Realm resources and unlocked music decode on their 7.2 ids: `HomeResourceNotify` (26107) ... | SMALL | Serenitea Pot |
| PRO-283 | The rest of the field messages decode on their 7.2 ids: `HomePlantFieldNotify` (6600) ... | SMALL | Serenitea Pot |
| PRO-284 | Buying from the realm limited shop decodes on their 7.2 ids: `HomeLimitedShopBuyGoodsReq` ... | SMALL | Serenitea Pot |

### Gadgets (widgets)

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-181 | Widget kinds resolve from the 25 recovered 7.2 `$type` names, then 3.4 and legacy class ... | SMALL | Gadgets (widgets) |
| FEA-182 | The 20 remaining 7.2 widget `$type` names (the background widgets among those still read ... | SMALL | Gadgets (widgets) |
| FEA-183 | Slots (`GetWidgetSlotReq`, `SetWidgetSlotReq`, the 7.2 `GetWidgetQuickSlotListReq` and ... | SMALL | Gadgets (widgets) |
| FEA-184 | Cooldown groups (official `checkWidgetGroupCoolDown`, 60 s and 5 s defaults; an ... | SMALL | Gadgets (widgets) |
| FEA-185 | A holder of the `testing.widget.ignore_cd` node may skip a widget's cooldown ... | SMALL | Gadgets (widgets) |
| FEA-186 | Quick use and bag use (`QuickUseWidgetReq`, `WidgetDoBagReq`) run official ... | SMALL | Gadgets (widgets) |
| FEA-321 | The widget use checks end in official `checkIsWidgetActive`: a widget of `businessType` ... | SMALL | Gadgets (widgets) |
| FEA-372 | The miracle ring (220021, official `PlayerMiracleRingComp`): `UseMiracleRingReq` op 1 ... | SMALL | Gadgets (widgets) |
| FEA-322 | Quick use of a client-only gadget (crystal and quick hit tree kinds) is accepted with no ... | SMALL | Gadgets (widgets) |
| FEA-360 | The quick hit tree (The Boon of the Elder Tree, 220059) gives the wood of the trees ... | SMALL | Gadgets (widgets) |
| FEA-187 | The buff toy gives its buff where the buff's type says (official `addServerBuff`): an ... | SMALL | Gadgets (widgets) |
| FEA-189 | The gadget builder and other gadget creators (`UseWidgetCreateGadgetReq`): create where ... | SMALL | Gadgets (widgets) |
| FEA-190 | Placed gadgets (the stove, the bonfire): stand where aimed, fade out (`MISS`) at their ... | SMALL | Gadgets (widgets) |
| FEA-191 | Portable waypoints: placed at the avatar in the own world (capped, behind their own ... | SMALL | Gadgets (widgets) |
| FEA-192 | Ability group generators in the attach-avatar slot (the seelie) add their group, follow ... | SMALL | Gadgets (widgets) |
| FEA-193 | Attach ability group widgets (220027's serve ability): a quick use toggles the second ... | SMALL | Gadgets (widgets) |
| FEA-194 | Capture nets: the quick use keeps the net, `WidgetUpdateExtraCDReq` starts the shared ... | SMALL | Gadgets (widgets) |
| FEA-385 | Linnea's own net (7.2 `CaptureAnimalByAvatar`, her aimed shot at an animal outside ... | SMALL | Gadgets (widgets) |
| FEA-195 | The `CAPTURE_ANIMAL` watcher (achievements 80127 to 80129, 81182, 81183), as official ... | SMALL | Gadgets (widgets) |
| FEA-196 | One-off gather point detectors: a quick use searches the nearest available one-off gather ... | SMALL | Gadgets (widgets) |
| FEA-197 | Client detectors (the Liyue and Sumeru detectors): a use without the client's own ... | SMALL | Gadgets (widgets) |
| FEA-198 | The Kamera: scripts ask `IsWidgetEquipped` for the quick-use slot; a camera scan ... | SMALL | Gadgets (widgets) |
| FEA-199 | Collectors (wind-catcher style): client collect reports add points up to the maximum ... | SMALL | Gadgets (widgets) |
| FEA-200 | The weather wizard sets its gadget chain level as the team's `levelSGVKey` when slotted ... | SMALL | Gadgets (widgets) |
| FEA-201 | Background widgets (`ChangeWidgetBackgroundActiveStateReq`) toggle on, listed with their ... | SMALL | Gadgets (widgets) |
| FEA-202 | The lunch box (`SetUpLunchBoxWidgetReq`) takes only its own food and is answered with the ... | SMALL | Gadgets (widgets) |
| FEA-203 | Fireworks: `ReformFireworksReq` keeps a reform inside the row's ranges ... | SMALL | Gadgets (widgets) |
| FEA-204 | The sky crystal detector (`FindSkyCrystal`, official `WidgetLightStone::onQuickUse`): the ... | SMALL | Gadgets (widgets) |
| FEA-205 | The treasure map detector's detection and its treasure spot answer, and the play team ... | SMALL | Gadgets (widgets) |
| FEA-206 | Widget state and fireworks are saved in the `feature-widget/widget` and `/fireworks` save ... | SMALL | Gadgets (widgets) |
| PRO-103 | The quick-use wheel decodes: `GetWidgetQuickSlotListReq` (6949) with `Rsp` (9610, list ... | SMALL | Gadgets (widgets) |
| PRO-104 | Portable waypoints decode: `AnchorPointDataNotify` (29928, anchors 2), `AnchorPointOpReq` ... | SMALL | Gadgets (widgets) |
| PRO-105 | The widget requests carry every flag the server reads. | SMALL | Gadgets (widgets) |
| PRO-306 | The quick hit tree request decodes: `WidgetQuickHitTreeReq` (7605, the trees at 12, each ... | SMALL | Gadgets (widgets) |
| PRO-152 | The one-off gather point detector reaches the map: `OneoffGatherPointDetectorDataNotify` ... | SMALL | Gadgets (widgets) |
| PRO-251 | Gadget slots and quick use decode on their 7.2 ids: `GetWidgetSlotRsp` (8352) ... | SMALL | Gadgets (widgets) |
| PRO-252 | Placed gadgets decode on their 7.2 ids: `UseWidgetCreateGadgetReq` (361) ... | SMALL | Gadgets (widgets) |
| PRO-253 | Capture nets decode on their 7.2 ids: `WidgetCaptureAnimalReq` (29287) ... | SMALL | Gadgets (widgets) |
| PRO-254 | Background gadgets and the weather wizard decode on their 7.2 ids ... | SMALL | Gadgets (widgets) |
| PRO-255 | Fireworks decode on their 7.2 ids: `FireworksLaunchDataNotify` (8277) ... | SMALL | Gadgets (widgets) |

### Fishing

| ID | Name | Class | Component |
|---|---|---|---|
| WLD-289 | Fish pools stock fish by day and night, scatter when walked into or hurt, and refresh ... | SMALL | Fishing |
| WLD-290 | Casting draws a fish to the bait by weighted distance, shocks fish in flee range, and ... | SMALL | Fishing |
| FEA-177 | Entering fishing (`EnterFishingReq`) swaps the traveler in to lead with the rod out ... | SMALL | Fishing |
| FEA-178 | Casting, the bite and the battle (`StartFishingReq`, `FishCastRodReq` with the bag's ... | SMALL | Fishing |
| FEA-318 | A won fish battle pays the fish's reward row, then its drops (its row's `dropIdList` ... | SMALL | Fishing |
| FEA-319 | A catch unlocks the fish's compound at the cooking pot (FEA-110). | SMALL | Fishing |
| FEA-320 | A catch moves the `FishingSucc` quest trigger and the fishing watchers, read with their ... | SMALL | Fishing |
| FEA-179 | The last rod cast is saved and preselected (`PlayerFishingDataNotify`, rank 5900). | SMALL | Fishing |
| FEA-180 | A catch talent for the pool's city adds its count to every reward line (the largest ... | SMALL | Fishing |
| PRO-119 | Fishing decodes: `StartFishingReq` (28310, rod 7, pool 13), `FishCastRodReq` (1654, bait ... | SMALL | Fishing |
| PRO-267 | The fishing records decode on their 7.2 ids: `PlayerFishingDataNotify` (4851). Behaviour ... | SMALL | Fishing |

### User-generated content

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-221 | The login burst's `UgcNotify` (rank 6300, 27319) closes publishing and share links, and ... | SMALL | User-generated content |
| FEA-222 | The music game and UGC dungeon write requests answer their not-open retcodes (`GetUgcReq` ... | SMALL | User-generated content |
| FEA-223 | The other UGC requests (music game brief, state and update, read requests answered ... | SMALL | User-generated content |
| PRO-276 | Saving a music game beatmap decodes on their 7.2 ids: `SaveUgcReq` (26822). Behaviour ... | SMALL | User-generated content |

### Expeditions

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-162 | Starting expeditions (`AvatarExpeditionStartReq`, the 7.2 list): several avatars in one ... | SMALL | Expeditions |
| ACC-163 | An expedition finishes on a wall timer after its hours (across a relog, and correctly ... | SMALL | Expeditions |
| ACC-164 | A passive that shortens expeditions in its city (`PROUD_EFFECT_EXPEDITION_SHORTEN_TIME`) ... | SMALL | Expeditions |
| ACC-165 | Collecting a reward (`AvatarExpeditionGetRewardReq`) rolls the hours' drop once, frees ... | SMALL | Expeditions |
| ACC-267 | Claim-all takes every finished expedition in guid order in one answer, past a refused one. | SMALL | Expeditions |
| ACC-166 | A passive that raises expedition output (`PROUD_EFFECT_EXPEDITION_EXTRA_OUTPUT`) adds its ... | SMALL | Expeditions |
| ACC-167 | Calling an avatar back (`AvatarExpeditionCallBackReq`) ends a running expedition with no ... | SMALL | Expeditions |
| ACC-268 | The expedition page (`AvatarExpeditionAllDataReq`) lists the open expeditions, the slot ... | SMALL | Expeditions |
| ACC-269 | A fallen avatar cannot be sent on an expedition (retcode 152), checked before the ... | SMALL | Expeditions |
| ACC-168 | A refused entry of a 7.2 start request is reported to the client per entry: when another ... | SMALL | Expeditions |
| PRO-213 | The rest of the expedition messages decode on their 7.2 ids: `AvatarExpeditionAllDataRsp` ... | SMALL | Expeditions |

### Top-up and recharge

| ID | Name | Class | Component |
|---|---|---|---|
| FEA-59 | The Crystal Top-Up tab lists the six crystal packs with prices, purchase counts and ... | SMALL | Top-up and recharge |
| FEA-60 | With `[game.shop] free_recharge` off, every top-up is refused with 661, which leaves the ... | SMALL | Top-up and recharge |
| FEA-61 | With `free_recharge` on (the default), a `RechargeReq` passes official `onRecharge`'s ... | SMALL | Top-up and recharge |
| FEA-62 | Once `CONST_VALUE_PRODUCT_PARAM`'s refresh time passes, crystal pack purchase counts ... | SMALL | Top-up and recharge |
| FEA-63 | Blessing of the Welkin Moon: buying or granting it pays 300 crystals and the day's 90 ... | SMALL | Top-up and recharge |
| FEA-294 | Past the Welkin's `totalLimitDays` a console or admin grant pays replacement crystals ... | SMALL | Top-up and recharge |
| FEA-64 | `OrderFinishNotify` carries the crystals paid (`add_mcoin`) and the Welkin's days left ... | SMALL | Top-up and recharge |
| FEA-65 | The console and admin grant products (`recharge mcoin`, `recharge card` ... | SMALL | Top-up and recharge |
| FEA-295 | The resin card daily claim (`TakeResinCardDailyRewardReq`, 23759) answers `FAIL` with its ... | SMALL | Top-up and recharge |
| FEA-66 | Recharge state (cards, mcoin purchase counts and their last clear) is saved in the ... | SMALL | Top-up and recharge |
| PRO-123 | `RechargeReq` (7780) carries the crystal product at 11, the Welkin Moon card at 4 and the ... | SMALL | Top-up and recharge |
| PRO-270 | The rest of the top-up messages decode on their 7.2 ids: `CardProductRewardNotify` ... | SMALL | Top-up and recharge |

### Console and GM commands

| ID | Name | Class | Component |
|---|---|---|---|
| ACC-208 | The stdin console reads lines on the game server's terminal (`@uid` targets a player ... | SMALL | Console and GM commands |
| ACC-209 | The chat console (the contact itself is FEA-95): lines sent to the Server contact run as ... | SMALL | Console and GM commands |
| ACC-210 | `[game.console] chat = false` turns the chat console off; the Server contact's profile ... | SMALL | Console and GM commands |
| ACC-211 | Commands are gated by the caller's permission nodes (`command.<name>`, `.others` for ... | SMALL | Console and GM commands |
| ACC-212 | Arguments: quoted words, ids or pack names (an exact name beats a prefix, an ambiguous ... | SMALL | Console and GM commands |
| ACC-213 | A command registered only on another game server (a composed server's custom command) is ... | SMALL | Console and GM commands |
| ACC-214 | Every command run or refused writes one audit row, also past the reply deadline; the ... | SMALL | Console and GM commands |
| ACC-215 | The command registry refuses bad specs at build time (duplicate names or aliases, bad ... | SMALL | Console and GM commands |
| ACC-216 | `give <item> [count]` grants items by id or name (a refused grant leaves the bag ... | SMALL | Console and GM commands |
| ACC-217 | `prop <name> <value>` sets any player prop within its bounds: currencies by granting or ... | SMALL | Console and GM commands |
| ACC-218 | `avatar add <id\|name>` gives a character with its add notify, refusing an owned or ... | SMALL | Console and GM commands |
| ACC-219 | `recharge card <config_id>` grants a card product as if bought (the Welkin card's first ... | SMALL | Console and GM commands |
| ACC-272 | `recharge mcoin <config_id>` grants a Genesis Crystal product as if bought, with its ... | SMALL | Console and GM commands |
| ACC-220 | `mail <title> <text> [item:count...] [--item-limit-type <type>]` sends a mail to the ... | SMALL | Console and GM commands |
| ACC-221 | `openstate <id> [value]` sets one open state (value 0 closes it), `openstate all` sends ... | SMALL | Console and GM commands |
| ACC-222 | `tp <x> <y> <z> [scene]` teleports the target; outside a scene it is refused, and so is a ... | SMALL | Console and GM commands |
| ACC-223 | `spawn monster\|gadget <id> [count] [level]` spawns at the target, within the parser's ... | SMALL | Console and GM commands |
| ACC-314 | `spawn monster\|gadget <id> ... --ahead <m>` spawns that many metres (0 to 100) in front ... | SMALL | Console and GM commands |
| ACC-321 | `spawn gadget <id>` of a vehicle gadget (type `Vehicle` with a vehicle block) creates the ... | SMALL | Console and GM commands |
| ACC-224 | `killall [group\|all] [force]` kills the monsters in the player's view (in a dungeon, or ... | SMALL | Console and GM commands |
| ACC-225 | `energy` fills every field avatar's burst, special gauges included. | SMALL | Console and GM commands |
| ACC-302 | `hp <percent>` sets each living field avatar to that percent of its max HP (at least 1) ... | SMALL | Console and GM commands |
| ACC-322 | `kill self` takes every living field avatar's HP to 0 with `PLAYER_DIE_KILL_BY_MONSTER` ... | SMALL | Console and GM commands |
| ACC-226 | `heal` revives and refills every field avatar. | SMALL | Console and GM commands |
| ACC-227 | The `godmode on\|off` console command (alias `god`) parses and toggles the player's ... | SMALL | Console and GM commands |
| ACC-228 | `godmode` across a relog and a co-op join: see CMB-17. | SMALL | Console and GM commands |
| ACC-229 | The `unlockmap` command runs ACC-195's rule on every scene (every unlockable point and ... | SMALL | Console and GM commands |
| ACC-230 | `lockpoint <scene> <point...>` relocks points `unlockmap` opened and answers how many it ... | SMALL | Console and GM commands |
| ACC-231 | `weather <climate> [forecasts]\|clear` forces or clears the climate of the weather area ... | SMALL | Console and GM commands |
| ACC-232 | `suite <group> <suite>` adds a suite to a loaded group ... | SMALL | Console and GM commands |
| ACC-291 | `dynamicgroup reg <group>` registers a `dynamic_load` group of the target's scene ... | SMALL | Console and GM commands |
| ACC-315 | `group setvar <group> <name> <value>` sets a declared variable of a group loaded in the ... | SMALL | Console and GM commands |
| ACC-316 | `group reload <group>` unloads a group of the target's scene and loads it again from its ... | SMALL | Console and GM commands |
| ACC-233 | `leveltag <id>` switches a level tag in the target's own world; `dungeon <id>` enters a ... | SMALL | Console and GM commands |
| ACC-301 | `gallery start <gallery_id>` starts a gallery in the target's scene for every player ... | SMALL | Console and GM commands |
| ACC-234 | `quest accept <id> [--force]` (alias `q`) accepts a sub quest, the gate skipped with ... | SMALL | Console and GM commands |
| ACC-273 | `quest finish <id\|title>` finishes a running sub quest; a title lists its sub quests, a ... | SMALL | Console and GM commands |
| ACC-274 | `quest clear <main>` resets a main quest and starts it again, as official GM ... | SMALL | Console and GM commands |
| ACC-284 | Finishing the opening from the console (`quest finish 35606`) sets the flyable flag, so ... | SMALL | Console and GM commands |
| ACC-235 | `quest-report --live [--json] [--main <id>]` prints the live quest gate report as text or ... | SMALL | Console and GM commands |
| ACC-236 | `kick` drops the target to the login screen. | SMALL | Console and GM commands |
| ACC-275 | `list` (alias `online`) counts the players online on each game server, through node, and ... | SMALL | Console and GM commands |
| ACC-237 | `relog` (alias `reconnect`) sends the target back to log in (`ClientReconnectNotify`) ... | SMALL | Console and GM commands |
| ACC-238 | `announce <seconds> <text>` shows a banner on every online client of the region. | SMALL | Console and GM commands |
| ACC-239 | `permission set <account> <nodes>` changes an account's permissions and ... | SMALL | Console and GM commands |
| ACC-240 | `time set <RFC 3339> \| shift <+-duration> \| reset` moves the region clock (the sdk ... | SMALL | Console and GM commands |
| ACC-294 | `daily refresh` runs the target's daily reset now (one `DailyRefresh`, the resin buy ... | SMALL | Console and GM commands |
| ACC-241 |  ... | SMALL | Console and GM commands |
| ACC-242 | `widget clearcd` clears every gadget widget cooldown of the target (the cooldown groups ... | SMALL | Console and GM commands |
| ACC-318 | `widget net <monster_id>` sends the slotted gadget net's capture request ... | SMALL | Console and GM commands |
| ACC-319 | `questblock unlock\|normal` (official GM `QUEST BLOCK UNLOCK\|NORMAL`): `unlock` lets the ... | SMALL | Console and GM commands |
| ACC-320 | `team set <avatar_id...>` replaces the target's current field team with owned avatars in ... | SMALL | Console and GM commands |
| ACC-323 | `fishing cast <bait_id> [fish_entity_id]` (official GM `FISHING CAST`, `castRodByGm`) ... | SMALL | Console and GM commands |
| ACC-243 | `home unlock_module <id>` unlocks a realm module (official GM `HOME UNLOCK_MODULE`); the ... | SMALL | Console and GM commands |
| ACC-317 | `home level <trust_rank>` sets the trust rank of the target's own home, its exp kept ... | SMALL | Console and GM commands |
| ACC-289 | `gcg week <guest_id...>` pins the target's weekly guests for this week, in order (the ... | SMALL | Console and GM commands |
| ACC-311 | `gcg deck <char_id,char_id,char_id> [action_card_id...]` writes a test deck on the ... | SMALL | Console and GM commands |
| ACC-312 | `areaexplore <area_id> <points>\|<percent>%` sets the explore points of a level 1 area of ... | SMALL | Console and GM commands |
| ACC-313 | `gcg duel const\|week\|world\|boss\|character\|quest\|guide <level_id> [config_id]` starts a ... | SMALL | Console and GM commands |
| ACC-244 | `actdungeon effigy\|effigy2\|slab ...` runs the start checks the client no longer sends ... | SMALL | Console and GM commands |
| ACC-276 | `actdungeon amusement <stage_id>` enters the char amusement dungeon on its first level's ... | SMALL | Console and GM commands |
| ACC-277 | `actdungeon fungus <dungeon>` and `actdungeon fungusplot <dungeon> <fungus...>` enter the ... | SMALL | Console and GM commands |
| ACC-278 | `fungus capture <fungus_id>` captures a fungus and ... | SMALL | Console and GM commands |
| ACC-279 | `hideandseek start <map_id> \| match <map_id> <match_id> \| endstage \| end` drives the ... | SMALL | Console and GM commands |
| ACC-292 | `rolecombat win` settles the Imaginarium Theater act the player stands in as won, a test ... | SMALL | Console and GM commands |
| ACC-300 | `activity score <activity_id> <amount>` adds score to an opening activity up to its limit ... | SMALL | Console and GM commands |

### Operations and tooling

| ID | Name | Class | Component |
|---|---|---|---|
| PLT-183 | The protobuf runtime decodes and encodes every client message safely: varint limits ... | SMALL | Operations and tooling |
| PLT-184 | Fields a version numbers but the server does not model are carried as unknown fields with ... | SMALL | Operations and tooling |
| PLT-185 | Each client version gets its own codec crate generated from its `.proto` files ... | SMALL | Operations and tooling |
| PLT-186 | Masked fields (the client's obfuscated arithmetic on some integers) are encoded and ... | SMALL | Operations and tooling |
| PLT-187 | Entity ids are neutral (category at bit 27) inside the server and shifted per receiver's ... | SMALL | Operations and tooling |
| PLT-188 | The base schema and every internal schema are pinned by lock files: renumbering a field ... | SMALL | Operations and tooling |
| PLT-189 | The protocol repository holds the base schema and the 6.5, 6.6, 7.0 and 7.2 numberings ... | SMALL | Operations and tooling |
| PLT-190 | Version detection picks the one version whose first-packet reading is confirmed by the ... | SMALL | Operations and tooling |
| PLT-191 | The 7.0 client: `PlayerEnterSceneNotify`'s `template_loading_id` ... | SMALL | Operations and tooling |
| PLT-192 | A reflective path serves remapped or runtime-loaded messages (the gate's live remap and ... | SMALL | Operations and tooling |
| PLT-193 | A JSON inspector writes any message (64-bit integers as strings, enums by name, unknown ... | SMALL | Operations and tooling |
| PLT-194 | The comparer tool writes each version's `name_translation.toml` from an obfuscated dump ... | SMALL | Operations and tooling |
| PLT-195 | The protocol repository is published as its own public repository (README with credits ... | SMALL | Operations and tooling |
| PLT-310 | A fresh run of the 7.2 generator reproduces the committed `v72/proto` byte for byte, and ... | SMALL | Operations and tooling |
| PLT-200 | The admin server serves the region's operator gRPC API: bearer tokens (32 bytes or more ... | SMALL | Operations and tooling |
| PLT-201 | Every admin call checks the token's permission node (`admin.*` nodes, `command.<op>` with ... | SMALL | Operations and tooling |
| PLT-202 | The CLI talks to one region's admin over TLS (system roots plus `--ca`; plain `http://` ... | SMALL | Operations and tooling |
| PLT-203 | `account create` (password from stdin), `account get`, and `account permissions` / ... | SMALL | Operations and tooling |
| PLT-204 | `player give` reaches the game holding an online player (the CLI prints the game's line) ... | SMALL | Operations and tooling |
| PLT-205 | `player tp <uid> <x> <y> <z> [--scene <id>]` moves an online player (scene 0 is the ... | SMALL | Operations and tooling |
| PLT-289 | `player spawn <uid> monster\|gadget <id> [count] [--level]` spawns beside an online ... | SMALL | Operations and tooling |
| PLT-290 | `player setprop <uid> <prop> <value>` sets a player prop (a currency by granting or ... | SMALL | Operations and tooling |
| PLT-291 | `player quest <uid> accept\|finish <id> [--force]` accepts or finishes a quest as the ... | SMALL | Operations and tooling |
| PLT-292 | `player heal <uid>` heals and revives the team (run by PLT-291's check). | SMALL | Operations and tooling |
| PLT-293 | `player godmode <uid> on\|off` keeps the team from taking damage. | SMALL | Operations and tooling |
| PLT-294 | `player unlockmap <uid>` unlocks every waypoint and area for an online player. | SMALL | Operations and tooling |
| PLT-295 | `player recharge <uid> mcoin\|card <config_id>` and `recharge <uid> battle-pass` grant a ... | SMALL | Operations and tooling |
| PLT-296 | `player audit-result <uid> nickname\|signature <content> pass\|fail` applies a moderation ... | SMALL | Operations and tooling |
| PLT-297 | `player charge-back <uid> <currency> <amount>` takes a currency back, into debt when too ... | SMALL | Operations and tooling |
| PLT-206 | `run --uid <uid> -- <line>` runs any console command line on the game that registered it ... | SMALL | Operations and tooling |
| PLT-207 | `player kick <uid>` goes through node with the server kick reason; an offline player ... | SMALL | Operations and tooling |
| PLT-298 | `server announce <seconds> <text>` shows a banner on every client of the region. | SMALL | Operations and tooling |
| PLT-299 | `server list [--kind]` lists the region's servers by kind and state, and `server count` ... | SMALL | Operations and tooling |
| PLT-300 | `server quest-report [--json] [--main <id>]` prints the lowest live game's quest report. | SMALL | Operations and tooling |
| PLT-208 | `player mail` sends a mail with items to the uid's multi partition, its claim counted ... | SMALL | Operations and tooling |
| PLT-209 | `player find` and `player status` look players up by nickname or account and report where ... | SMALL | Operations and tooling |
| PLT-210 | `player export` writes a logged-out player's last save to a file and ... | SMALL | Operations and tooling |
| PLT-211 | `account ban <id> [--until] [--reason]` (permanent without `--until`) kicks the account's ... | SMALL | Operations and tooling |
| PLT-301 | `player ban <uid>` and `player unban <uid>` region-ban and unban one uid, kicking it if ... | SMALL | Operations and tooling |
| PLT-302 | `player delete <uid>` refuses the player's logins and `player reactivate <uid>` inside ... | SMALL | Operations and tooling |
| PLT-303 | `account delete <id>` refuses the account's logins and `account reactivate <id>` inside ... | SMALL | Operations and tooling |
| PLT-212 | `maintenance set\|clear <region>` writes or clears the region's runtime maintenance ... | SMALL | Operations and tooling |
| PLT-304 | `audit list` shows every admin operation with its token's name (run by PLT-212's check). | SMALL | Operations and tooling |
| PLT-213 | `activity calendar set activity` (with `--cond` conditions) and ... | SMALL | Operations and tooling |
| PLT-305 | `activity calendar set banner` shows a banner in the wish menu without a restart. | SMALL | Operations and tooling |
| PLT-306 | `activity calendar disable-banner` and `enable-banner [--end]` hide and bring back a ... | SMALL | Operations and tooling |
| PLT-214 | `offline-op dead list\|show\|replay\|discard` manage parked offline ops. | SMALL | Operations and tooling |
| PLT-215 | `proto remap\|clear\|load` applies a live protocol fix on every gate of the region. | SMALL | Operations and tooling |
| PLT-216 | A named region routes every call to that region's servers. | SMALL | Operations and tooling |
| PLT-314 | `open-shen-replay` replays a recorded real-client session (cut from the gate's packet ... | SMALL | Operations and tooling |
| PLT-228 | One container image holds every `open-shen*` binary with the committed keys as its ... | SMALL | Operations and tooling |
| PLT-229 | The dev stack (`resources/dev-compose.yml`): node hosting the hub on a Unix socket, sdk ... | SMALL | Operations and tooling |
| PLT-230 | Caddy is the HTTP origin: dispatch's paths to dispatch, the rest to sdk ... | SMALL | Operations and tooling |
| PLT-231 | `dev-hub-override.yml` binds the hub folder so a server run with `cargo run` on the host ... | SMALL | Operations and tooling |
| PLT-232 | The deployment: a global stack (`deploy-compose.yml`: NATS with token auth and the 10 MiB ... | SMALL | Operations and tooling |
| PLT-307 | With `PUBLIC_DOMAIN` set, Caddy serves the origin over TLS on that domain. | SMALL | Operations and tooling |
| PLT-308 | A second region is one more region project added to `REGIONS` and `DISPATCH_REGIONS`; the ... | SMALL | Operations and tooling |
| PLT-233 | Containers stop within their 100 s grace period after the game saves every player. | SMALL | Operations and tooling |
| PLT-234 | A private key set mounted through the keys overrides (dev, deploy, region) replaces the ... | SMALL | Operations and tooling |
| PLT-235 | The CLI runs inside each stack (`tools` profile) against admin over TLS with the ... | SMALL | Operations and tooling |
| PLT-236 | CI runs `cargo fmt`, `clippy` and `test` (also with the `runtime-schema` and compiler ... | SMALL | Operations and tooling |
| PLT-237 | The wiki guides (`DEV_SETUP.md`, `USER_RUNNING.md`, `CONFIGURATION.md`) describe cloning ... | SMALL | Operations and tooling |

### Roadmap and shelved designs

| ID | Name | Class | Component |
|---|---|---|---|
| FUT-1 | M0, the client can reach us: the 7.2 client starts with the patch, trusts the committed ... | SMALL | Roadmap and shelved designs |
| FUT-2 | M1, login, loading screen, walking: a fresh account logs in, creates a character, reaches ... | SMALL | Roadmap and shelved designs |
| FUT-3 | M2, a world with things in it: monsters and gadgets appear and disappear with distance, a ... | SMALL | Roadmap and shelved designs |
| FUT-4 | M3, combat: monsters take damage and die, skills and bursts work with energy, avatars die ... | SMALL | Roadmap and shelved designs |
| FUT-5 | M4, progression: levelling, ascending and equipping change the client's numbers and the ... | SMALL | Roadmap and shelved designs |
| FUT-6 | M5, quests: the opening story chain is playable as far as the pack has step data, and the ... | SMALL | Roadmap and shelved designs |
| FUT-7 | M6, other players: two clients on two game servers behind NATS join one world, see and ... | SMALL | Roadmap and shelved designs |
| FUT-8 | M7, instances: a domain can be entered alone and matched, cleared and its reward claimed ... | SMALL | Roadmap and shelved designs |
| FUT-9 | M8 and later, the leaves: gacha, shop and battle pass, achievements, exploration ... | SMALL | Roadmap and shelved designs |
| FUT-15 | M8 gacha (063): operator banner entries and the newer wish rules; closed when FEA 10.1 is. | SMALL | Roadmap and shelved designs |
| FUT-16 | M8 shop and battle pass (064): battle pass seasons from an operator calendar entry ... | SMALL | Roadmap and shelved designs |
| FUT-17 | M8 achievements (067); closed when QST's achievement and Archive features are. | SMALL | Roadmap and shelved designs |
| FUT-18 | M8 exploration (069); closed when FEA's exploration, statue and blossom features are. | SMALL | Roadmap and shelved designs |
| FUT-19 | M8 widgets (072); closed when FEA 10.16 is. | SMALL | Roadmap and shelved designs |
| FUT-20 | M8 card game (074, 076, and 037's card game matching); closed when GCG is. | SMALL | Roadmap and shelved designs |
| FUT-21 | M8 later stages of 045, 053, 059 and 061; closed when their CMB, WLD and QST features are. | SMALL | Roadmap and shelved designs |
| FUT-22 | Activities (062), after the leaves above; closed when FEA's activity features are. | SMALL | Roadmap and shelved designs |
| FUT-23 | World play (051); closed when its WLD and FEA features are. | SMALL | Roadmap and shelved designs |
| FUT-24 | The home (052, 075); closed when HOM is. | SMALL | Roadmap and shelved designs |
| FUT-25 | UGC (073, a stub plan); closed when FEA's user-generated content features are. | SMALL | Roadmap and shelved designs |
| FUT-10 | Final step, the message catalogue: every message the server sends, handles or forwards ... | SMALL | Roadmap and shelved designs |
| FUT-11 | Imaginarium Theater: the season's rules, the cast and support characters, the acts and ... | SMALL | Roadmap and shelved designs |
| FUT-12 | Stygian Onslaught: its stages, difficulties, scoring and rewards. | SMALL | Roadmap and shelved designs |
| FUT-13 | Stellar Reunion as 7.2 has it: eligibility, sign-in, missions and their watchers ... | SMALL | Roadmap and shelved designs |
| FUT-14 | `ServerKeyLoad` per-candidate site guard: each candidate carries its own offset ... | SMALL | Roadmap and shelved designs |
