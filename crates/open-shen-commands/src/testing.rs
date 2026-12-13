//! Fixtures the module tests share: a stub pack, online players and a small registry.

use open_shen_i18n::Locale;
use open_shen_types::{PermissionSet, Uid};

use crate::arg::ArgType;
use crate::arg::lookup::{Candidate, Lookup, LookupCx, LookupKey, Resolved};
use crate::arg::player::{Caller, OnlinePlayer, Players};
use crate::parse::{Context, TargetSource};
use crate::registry::CommandRegistry;
use crate::registry::help::HelpLayout;
use crate::tree::{CommandDef, TargetRule, arg, command, literal, player};

pub(crate) const MORA: u32 = 202;
pub(crate) const ORE: u32 = 104013;
/// An item named like the `x` parameter, so a slot must try it as a name first.
pub(crate) const X5: u32 = 205;
pub(crate) const FOX: u32 = 21;
pub(crate) const CRAB: u32 = 23;
pub(crate) const ME: Uid = Uid(100_000_001);
pub(crate) const LUMINE: Uid = Uid(100_000_002);

/// Items, Travelers, monsters, tags, spaced group variables, talks needing a scene and target.
pub(crate) struct Pack;

impl Lookup for Pack {
    fn resolve(&self, key: LookupKey, word: &str, cx: &LookupCx<'_>) -> Resolved {
        let word = word.to_lowercase();
        match (key, word.as_str()) {
            (LookupKey::Item, "mora" | "202") => Resolved::One(MORA),
            (LookupKey::Item, "mystic enhancement ore" | "104013") => Resolved::One(ORE),
            (LookupKey::Item, "x5" | "205") => Resolved::One(X5),
            (LookupKey::Item, "mroa") => Resolved::None { closest: vec![candidate(MORA, "Mora")] },
            (LookupKey::Item, _) => Resolved::None { closest: Vec::new() },
            (LookupKey::DropTag, tag) => Resolved::Word(tag.into()),
            // A table whose rows are written with a space the line never typed.
            (LookupKey::GroupVar, var) => Resolved::Word(format!("{var} x").into()),
            (LookupKey::Avatar, "traveler") => Resolved::Many(travelers()),
            (LookupKey::Avatar, "traveler (male)") => Resolved::One(10000005),
            (LookupKey::MainQuest, "prologue") => Resolved::One(35104),
            // A left-out row shares the offered Fox; a caller-language row starts with Crab.
            (LookupKey::CatchableMonster, "fox") => {
                Resolved::Many(vec![candidate(FOX, "Fox"), candidate(FOX + 1, "Fox")])
            }
            (LookupKey::CatchableMonster, "crab") => Resolved::One(CRAB + 1),
            (LookupKey::MonsterAffix, "fire") => Resolved::One(1),
            (LookupKey::Scene, "teyvat" | "3") => Resolved::One(3),
            (LookupKey::Scene, _) => Resolved::None { closest: Vec::new() },
            (LookupKey::Talk, "7") => match (cx.parsed.id("scene"), cx.target) {
                (Ok(scene), Some(_)) => Resolved::One(scene * 100 + 7),
                _ => Resolved::None { closest: Vec::new() },
            },
            (_, digits) => match digits.parse() {
                Ok(id) => Resolved::One(id),
                Err(_) => Resolved::None { closest: Vec::new() },
            },
        }
    }

    fn suggest(&self, key: LookupKey, prefix: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
        let all = match key {
            LookupKey::Item => vec![
                candidate(MORA, "Mora"),
                candidate(ORE, "Mystic Enhancement Ore"),
                candidate(X5, "x5"),
            ],
            LookupKey::Avatar => travelers(),
            LookupKey::CatchableMonster => vec![candidate(FOX, "Fox"), candidate(CRAB, "Crab")],
            LookupKey::MainQuest => vec![
                candidate(35104, "Prologue"),
                candidate(35200, "Song of the Dragon"),
            ],
            LookupKey::Scene => vec![candidate(3, "Teyvat")],
            _ => Vec::new(),
        };

        all.into_iter()
            .filter(|item| item.name.to_lowercase().starts_with(&prefix.to_lowercase()))
            .collect()
    }
}

fn candidate(id: u32, name: &str) -> Candidate {
    Candidate { id, name: name.into(), detail: "".into() }
}

fn travelers() -> Vec<Candidate> {
    [10000005, 10000007, 10000117, 10000118]
        .into_iter()
        .map(|id| candidate(id, "Traveler"))
        .collect()
}

/// Lumine, and two players both called Paimon.
pub(crate) struct Online;

impl Players for Online {
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        let all = [(LUMINE, "Lumine"), (Uid(7), "Paimon"), (Uid(8), "paimon")];
        all.into_iter()
            .filter(|(_, name)| name.to_lowercase().starts_with(&prefix.to_lowercase()))
            .map(|(uid, name)| OnlinePlayer { uid, nickname: name.into() })
            .collect()
    }

    fn known(&self, uid: Uid) -> bool {
        [ME, LUMINE, Uid(7), Uid(8)].contains(&uid)
    }
}

/// Me, a player, with `permissions` and the given target source.
pub(crate) fn context(permissions: &PermissionSet, target: TargetSource) -> Context<'_> {
    Context {
        caller: Caller::Player(ME),
        permissions,
        target,
        lookup: &Pack,
        players: &Online,
        help: HelpLayout::Unpaged,
        locale: Locale::EnUs,
    }
}

pub(crate) type Handler = &'static str;

pub(crate) fn give() -> CommandDef<Handler> {
    command("give", "command.give")
        .alias("g")
        .summary("Give an item to a player.")
        .target(TargetRule::Player)
        .then(
            player().then(
                arg("item", ArgType::lookup(LookupKey::Item))
                    .optional(arg("count", ArgType::int(1, 1_000_000)))
                    .runs("give"),
            ),
        )
}

pub(crate) fn quest() -> CommandDef<Handler> {
    let quest = |verb: &str, handler| {
        literal(verb)
            .then(player().then(arg("quest", ArgType::lookup(LookupKey::Quest)).runs(handler)))
    };

    command("quest", "command.quest")
        .alias("q")
        .target(TargetRule::Online)
        .then(
            literal("accept").then(
                player().then(
                    arg("quest", ArgType::lookup(LookupKey::Quest))
                        .runs("accept")
                        .optional(literal("force").value().requires("command.quest.force")),
                ),
            ),
        )
        .then(quest("finish", "finish"))
        .then(quest("clear", "clear"))
        .then(quest("finish-parent", "finish_parent"))
}

pub(crate) fn spawn() -> CommandDef<Handler> {
    command("spawn", "command.spawn")
        .target(TargetRule::Online)
        .then(
            literal("monster").then(
                player().then(
                    arg("monster", ArgType::lookup(LookupKey::Monster))
                        .optional(arg(
                            "affixes",
                            ArgType::repeat(ArgType::lookup(LookupKey::MonsterAffix), 1),
                        ))
                        .named("x", "count", ArgType::int(1, 50))
                        .named("lv", "level", ArgType::int(1, 200))
                        .named("ah", "ahead", ArgType::int(0, 100))
                        .runs("monster"),
                ),
            ),
        )
        .then(
            literal("gadget").then(
                player().then(
                    arg("gadget", ArgType::lookup(LookupKey::Gadget))
                        .named("x", "count", ArgType::int(1, 50))
                        .runs("gadget"),
                ),
            ),
        )
}

pub(crate) fn kill() -> CommandDef<Handler> {
    command("kill", "command.kill")
        .target(TargetRule::Online)
        .then(
            player()
                .then(literal("self").value().runs("self"))
                .then(
                    literal("config")
                        .value()
                        .then(arg("config", ArgType::int(0, i64::from(u32::MAX))).runs("config")),
                )
                .then(
                    literal("gadget")
                        .value()
                        .then(arg("gadget", ArgType::int(0, i64::from(u32::MAX))).runs("gadget")),
                )
                .then(arg("entity", ArgType::int(0, i64::from(u32::MAX))).runs("entity")),
        )
}

pub(crate) fn mail() -> CommandDef<Handler> {
    command("mail", "command.mail")
        .target(TargetRule::Player)
        .then(
            player().then(
                arg("title", ArgType::word("<title>")).then(
                    arg("body", ArgType::word("<body>"))
                        .optional(arg(
                            "attachments",
                            ArgType::repeat(ArgType::word("<item>:<count>"), 1),
                        ))
                        .named("limit", "limit_type", ArgType::int(0, 10))
                        .runs("mail"),
                ),
            ),
        )
}

pub(crate) fn announce() -> CommandDef<Handler> {
    command("announce", "command.announce").then(
        arg("seconds", ArgType::duration(1, 3600))
            .then(arg("text", ArgType::greedy(500)).runs("announce")),
    )
}

pub(crate) fn quest_report() -> CommandDef<Handler> {
    command("quest-report", "command.questreport")
        .alias("questreport")
        .then(
            literal("live")
                .runs("live")
                .optional(literal("json").value())
                .named("m", "main", ArgType::lookup(LookupKey::MainQuest)),
        )
}

/// `point <player> <scene> <talk>`: the talk lookup reads the scene and the target.
pub(crate) fn point() -> CommandDef<Handler> {
    command("point", "command.point")
        .target(TargetRule::Online)
        .then(
            player().then(
                arg("scene", ArgType::lookup(LookupKey::Scene))
                    .then(arg("talk", ArgType::lookup(LookupKey::Talk)).runs("point")),
            ),
        )
}

/// `prop <player> <prop> <value>`: a prefixed choice and a signed int.
pub(crate) fn prop() -> CommandDef<Handler> {
    command("prop", "command.setprop")
        .target(TargetRule::Online)
        .then(
            player().then(
                arg(
                    "prop",
                    ArgType::choice_prefixed(&["PROP_EXP", "PROP_LEVEL"], "PROP_"),
                )
                .then(arg("value", ArgType::int(-100, 100)).runs("prop")),
            ),
        )
}

/// `tp <player> <location>`: another player, or `x y z` and a scene.
pub(crate) fn tp() -> CommandDef<Handler> {
    command("tp", "command.tp")
        .target(TargetRule::Online)
        .then(player().then(arg("location", ArgType::Location).runs("tp")))
}

/// `look <player> <position>`: a position with no scene.
pub(crate) fn look() -> CommandDef<Handler> {
    command("look", "command.look")
        .target(TargetRule::Online)
        .then(player().then(arg("at", ArgType::Position).runs("look")))
}

/// `drop <player> <item>` with an `x` parameter beside the item slot.
pub(crate) fn drop() -> CommandDef<Handler> {
    command("drop", "command.drop")
        .target(TargetRule::Online)
        .then(
            player().then(
                arg("item", ArgType::lookup(LookupKey::Item))
                    .named("x", "count", ArgType::int(1, 9))
                    .runs("drop"),
            ),
        )
}

pub(crate) fn heal() -> CommandDef<Handler> {
    command("heal", "command.heal")
        .alias("h")
        .target(TargetRule::Online)
        .then(player().runs("heal"))
}

/// Every branch takes a `grant`, two of them the same one, so `admin.proto` alone runs none.
pub(crate) fn proto() -> CommandDef<Handler> {
    let version = || arg("version", ArgType::word("<version>"));

    command("proto", "admin.proto")
        .then(
            literal("remap")
                .grant("admin.proto.remap")
                .then(version().runs("remap")),
        )
        .then(
            literal("clear")
                .grant("admin.proto.remap")
                .then(version().runs("clear")),
        )
        .then(
            literal("load")
                .grant("admin.proto.schema")
                .then(version().runs("load")),
        )
}

pub(crate) fn registry() -> CommandRegistry<Handler> {
    let defs = vec![
        give(),
        quest(),
        spawn(),
        kill(),
        mail(),
        announce(),
        quest_report(),
        point(),
        heal(),
    ];

    CommandRegistry::new(defs).expect("the fixture commands are valid")
}
