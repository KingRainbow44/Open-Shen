//! The stock command specs and their parsers.

use open_shen_ecs::prelude::{Entity, GameData, World};
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_resources::NameKind;
use open_shen_transport::admin::{
    AdminOp, GodmodeOp, GrantItemsOp, HealOp, QuestAction, QuestOp, SetPropOp, SpawnKind, SpawnOp,
    TeleportOp, admin_op,
};
use open_shen_types::{ItemCount, ItemId};

use super::args::{ArgError, ArgReader, Names};
use super::{Builtin, CommandSpec, SpecKind, TargetRule};

const GIVE_COUNT: std::ops::RangeInclusive<u32> = 1..=1_000_000;
pub(super) const SPAWN_COUNT: std::ops::RangeInclusive<u32> = 1..=50;
pub(super) const MONSTER_LEVEL: std::ops::RangeInclusive<u32> = 1..=200;

/// The client's prop names carry it; `prop` takes a name with or without it.
const PROP_PREFIX: &str = "PROP_";

pub fn stock() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: "help",
            aliases: &["?"],
            usage: "help [command]",
            summary: "list the commands you may run",
            node: None,
            target: TargetRule::None,
            kind: SpecKind::Builtin(Builtin::Help),
        },
        CommandSpec {
            name: "target",
            aliases: &["t"],
            usage: "target <uid> | target off",
            summary: "aim later commands at a player",
            node: None,
            target: TargetRule::None,
            kind: SpecKind::Builtin(Builtin::Target),
        },
        CommandSpec {
            name: "give",
            aliases: &["g"],
            usage: "give <item_id> [count]",
            summary: "grant an item",
            node: Some("command.give"),
            target: TargetRule::Player,
            kind: SpecKind::Op(give),
        },
        CommandSpec {
            name: "tp",
            aliases: &["teleport"],
            usage: "tp <x> <y> <z> [scene_id]",
            summary: "teleport to a position",
            node: Some("command.tp"),
            target: TargetRule::Online,
            kind: SpecKind::Op(teleport),
        },
        CommandSpec {
            name: "spawn",
            aliases: &[],
            usage: "spawn monster <id> [count] [level] | spawn gadget <id> [count]",
            summary: "spawn monsters or gadgets at the player",
            node: Some("command.spawn"),
            target: TargetRule::Online,
            kind: SpecKind::Op(spawn),
        },
        CommandSpec {
            name: "prop",
            aliases: &["setprop"],
            usage: "prop <prop_name> <value>",
            summary: "set a player property",
            node: Some("command.setprop"),
            target: TargetRule::Online,
            kind: SpecKind::Op(prop),
        },
        CommandSpec {
            name: "godmode",
            aliases: &["god"],
            usage: "godmode on|off",
            summary: "make the player's avatars take no damage",
            node: Some("command.godmode"),
            target: TargetRule::Online,
            kind: SpecKind::Op(godmode),
        },
        CommandSpec {
            name: "quest",
            aliases: &["q"],
            usage: "quest accept|finish <quest_id> [--force]",
            summary: "accept or finish a quest; --force accepts past the quest gate",
            node: Some("command.quest"),
            target: TargetRule::Online,
            kind: SpecKind::Op(quest),
        },
        CommandSpec {
            name: "heal",
            aliases: &["h"],
            usage: "heal",
            summary: "revive the field team and refill its HP",
            node: Some("command.heal"),
            target: TargetRule::Online,
            kind: SpecKind::Op(heal),
        },
        CommandSpec {
            name: "openstate",
            aliases: &[],
            usage: "openstate <id> [value] | openstate all",
            summary: "set an open state, or open every one",
            node: Some("command.openstate"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(open_state),
        },
    ]
}

/// `all` opens what the early quests would, so the rest of the game is reachable without them.
fn open_state(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let usage = || "usage: openstate <id> [value] | openstate all".to_owned();
    if let [all] = args
        && all == "all"
    {
        let data = world.resource::<GameData>().0.clone();
        let rows = &data.avatar().open_states;
        let states = rows.iter().map(|row| (OpenStateId(row.id), 1));
        open_state::set_many(world, player, states);
        return Ok(vec![format!("opened {} open states", rows.len())]);
    }

    let (id, value) = match args {
        [id] => (id.as_str(), "1"),
        [id, value] => (id.as_str(), value.as_str()),
        _ => return Err(usage()),
    };
    let id = id.parse().map_err(|_| usage())?;
    let value = value.parse().map_err(|_| usage())?;
    open_state::set(world, player, OpenStateId(id), value);
    Ok(vec![format!("set open state {id} to {value}")])
}

fn op(op: admin_op::Op) -> AdminOp {
    AdminOp {
        op: Some(op),
        ..AdminOp::default()
    }
}

fn give(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let item = args.id("item_id", NameKind::Item, names)?;
    let count = args.opt_u32("count", 1, GIVE_COUNT)?;
    let line = ItemCount {
        item: ItemId(item),
        count,
    };

    Ok(op(admin_op::Op::GrantItems(GrantItemsOp {
        items: vec![line.into()],
        ..GrantItemsOp::default()
    })))
}

/// Scene 0 travels as "the current scene".
fn teleport(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let (x, y, z) = (args.f32("x")?, args.f32("y")?, args.f32("z")?);
    let scene_id = match args.has_more() {
        true => args.id("scene_id", NameKind::Scene, names)?,
        false => 0,
    };

    Ok(op(admin_op::Op::Teleport(TeleportOp {
        scene_id,
        x,
        y,
        z,
        ..TeleportOp::default()
    })))
}

/// A gadget has no level; level 0 travels for it.
fn spawn(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let (kind, name_kind, what) = match args.word("monster or gadget")? {
        "monster" => (SpawnKind::MONSTER, NameKind::Monster, "monster_id"),
        "gadget" => (SpawnKind::GADGET, NameKind::Gadget, "gadget_id"),
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };
    let id = args.id(what, name_kind, names)?;
    let count = args.opt_u32("count", 1, SPAWN_COUNT)?;
    let level = match kind {
        SpawnKind::MONSTER => args.opt_u32("level", 1, MONSTER_LEVEL)?,
        _ => 0,
    };

    Ok(op(admin_op::Op::Spawn(SpawnOp {
        kind,
        id,
        count,
        level,
        ..SpawnOp::default()
    })))
}

fn prop(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let name = args.word("prop_name")?;
    let bare = strip_prefix_ignoring_case(name, PROP_PREFIX);
    let prop = PlayerProp::from_name(bare).ok_or_else(|| ArgError::UnknownName {
        what: "prop",
        name: name.to_owned(),
    })?;
    let value = args.i64("value")?;

    Ok(op(admin_op::Op::SetProp(SetPropOp {
        prop: prop.name().to_owned(),
        value,
        ..SetPropOp::default()
    })))
}

fn godmode(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let on = match args.word("on or off")? {
        "on" => true,
        "off" => false,
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };

    Ok(op(admin_op::Op::Godmode(GodmodeOp {
        on,
        ..GodmodeOp::default()
    })))
}

/// `--force` skips the startability gate, so it means nothing to `finish`.
fn quest(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let force = args.flag("force");
    let action = match args.word("accept or finish")? {
        "accept" => QuestAction::ACCEPT,
        "finish" if force => return Err(ArgError::TrailingArgs("--force".to_owned())),
        "finish" => QuestAction::FINISH,
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };
    let quest_id = args.quest(action, names)?;

    Ok(op(admin_op::Op::Quest(QuestOp {
        action,
        quest_id,
        force,
        ..QuestOp::default()
    })))
}

fn heal(_: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    Ok(op(admin_op::Op::Heal(HealOp::default())))
}

fn strip_prefix_ignoring_case<'a>(word: &'a str, prefix: &str) -> &'a str {
    match word.get(..prefix.len()) {
        Some(head) if head.eq_ignore_ascii_case(prefix) => &word[prefix.len()..],
        _ => word,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::{Lang, NameIndex, NameRow, QuestTables};

    use super::*;

    fn index() -> NameIndex {
        let row = |kind, id, name: &str| NameRow {
            kind,
            id,
            name: name.to_owned(),
        };
        let english = vec![
            row(NameKind::Item, 104013, "Mystic Enhancement Ore"),
            row(NameKind::Monster, 21010101, "Hilichurl"),
            row(NameKind::Gadget, 70211101, "Chest"),
            row(NameKind::Scene, 3, "BigWorld"),
        ];
        NameIndex::from_rows(BTreeMap::from([(Lang::En, english)]))
    }

    fn parse(parser: super::super::OpParser, line: &str) -> Result<admin_op::Op, ArgError> {
        let (index, quests) = (index(), QuestTables::default());
        let names = Names {
            index: &index,
            lang: Lang::En,
            quests: &quests,
        };
        let words = super::super::args::tokenize(line).unwrap();
        let mut args = ArgReader::new(&words);
        let parsed = parser(&mut args, &names)?;
        args.finish()?;
        Ok(parsed.op.unwrap())
    }

    fn grant(item: u32, count: u32) -> admin_op::Op {
        admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![
                ItemCount {
                    item: ItemId(item),
                    count,
                }
                .into(),
            ],
            ..GrantItemsOp::default()
        })
    }

    #[test]
    fn give_parses_into_a_grant_of_one_item() {
        assert_eq!(parse(give, "202 1000"), Ok(grant(202, 1000)));
        assert_eq!(parse(give, "202"), Ok(grant(202, 1)));
        assert_eq!(
            parse(give, r#""mystic enhancement ore" 10"#),
            Ok(grant(104013, 10))
        );
        let over = parse(give, "202 1000001");
        assert!(matches!(over, Err(ArgError::OutOfRange { .. })), "{over:?}");
        assert_eq!(parse(give, ""), Err(ArgError::Missing("item_id")));
    }

    #[test]
    fn tp_parses_a_position_and_an_optional_scene() {
        let teleport_to = |scene_id, x, y, z| {
            admin_op::Op::Teleport(TeleportOp {
                scene_id,
                x,
                y,
                z,
                ..TeleportOp::default()
            })
        };
        assert_eq!(
            parse(teleport, "2000 250 -1000"),
            Ok(teleport_to(0, 2000.0, 250.0, -1000.0))
        );
        assert_eq!(
            parse(teleport, "1.5 2 3 bigworld"),
            Ok(teleport_to(3, 1.5, 2.0, 3.0))
        );
        let infinite = parse(teleport, "inf 0 0");
        assert!(matches!(infinite, Err(ArgError::NotANumber { .. })));
    }

    #[test]
    fn spawn_parses_monsters_with_a_level_and_gadgets_without() {
        let spawn_of = |kind, id, count, level| {
            admin_op::Op::Spawn(SpawnOp {
                kind,
                id,
                count,
                level,
                ..SpawnOp::default()
            })
        };
        assert_eq!(
            parse(spawn, "monster hilichurl 3 20"),
            Ok(spawn_of(SpawnKind::MONSTER, 21010101, 3, 20))
        );
        assert_eq!(
            parse(spawn, "monster 21010101"),
            Ok(spawn_of(SpawnKind::MONSTER, 21010101, 1, 1))
        );
        assert_eq!(
            parse(spawn, "gadget chest 2"),
            Ok(spawn_of(SpawnKind::GADGET, 70211101, 2, 0))
        );
        assert_eq!(
            parse(spawn, "gadget 70211101 2 5"),
            Err(ArgError::TrailingArgs("5".to_owned()))
        );
        assert_eq!(
            parse(spawn, "npc 1"),
            Err(ArgError::UnknownChoice("npc".to_owned()))
        );
        let crowd = parse(spawn, "monster 21010101 51");
        assert!(matches!(crowd, Err(ArgError::OutOfRange { .. })));
    }

    #[test]
    fn prop_takes_the_name_with_or_without_its_prefix() {
        let level = |value| {
            admin_op::Op::SetProp(SetPropOp {
                prop: "PLAYER_LEVEL".to_owned(),
                value,
                ..SetPropOp::default()
            })
        };
        assert_eq!(parse(prop, "player_level 60"), Ok(level(60)));
        assert_eq!(parse(prop, "PROP_PLAYER_LEVEL 60"), Ok(level(60)));
        assert_eq!(parse(prop, "prop_player_level -5"), Ok(level(-5)));
        assert_eq!(
            parse(prop, "player_height 60"),
            Err(ArgError::UnknownName {
                what: "prop",
                name: "player_height".to_owned()
            })
        );
    }

    #[test]
    fn prop_parses_currency_and_stamina_props_too() {
        let set = |prop: &str, value| {
            admin_op::Op::SetProp(SetPropOp {
                prop: prop.to_owned(),
                value,
                ..SetPropOp::default()
            })
        };
        assert_eq!(
            parse(prop, "player_scoin 1000000"),
            Ok(set("PLAYER_SCOIN", 1_000_000))
        );
        assert_eq!(
            parse(prop, "cur_persist_stamina 100"),
            Ok(set("CUR_PERSIST_STAMINA", 100))
        );
    }

    #[test]
    fn godmode_parses_on_and_off_only() {
        let toggle = |on| {
            admin_op::Op::Godmode(GodmodeOp {
                on,
                ..GodmodeOp::default()
            })
        };
        assert_eq!(parse(godmode, "on"), Ok(toggle(true)));
        assert_eq!(parse(godmode, "off"), Ok(toggle(false)));
        assert_eq!(parse(godmode, ""), Err(ArgError::Missing("on or off")));
        assert_eq!(
            parse(godmode, "maybe"),
            Err(ArgError::UnknownChoice("maybe".to_owned()))
        );
        assert_eq!(
            parse(godmode, "on off"),
            Err(ArgError::TrailingArgs("off".to_owned()))
        );
    }

    #[test]
    fn quest_parses_accept_and_finish_with_force_for_accept_only() {
        let quest_op = |action, quest_id, force| {
            admin_op::Op::Quest(QuestOp {
                action,
                quest_id,
                force,
                ..QuestOp::default()
            })
        };
        let accept = |force| quest_op(QuestAction::ACCEPT, 35501, force);
        assert_eq!(parse(quest, "accept 35501"), Ok(accept(false)));
        assert_eq!(parse(quest, "accept 35501 --force"), Ok(accept(true)));
        assert_eq!(parse(quest, "--force accept 35501"), Ok(accept(true)));
        assert_eq!(
            parse(quest, "finish 35104"),
            Ok(quest_op(QuestAction::FINISH, 35104, false))
        );
        assert_eq!(
            parse(quest, "finish 35104 --force"),
            Err(ArgError::TrailingArgs("--force".to_owned()))
        );
        assert_eq!(
            parse(quest, "abandon 35104"),
            Err(ArgError::UnknownChoice("abandon".to_owned()))
        );
        assert_eq!(parse(quest, ""), Err(ArgError::Missing("accept or finish")));
        assert_eq!(parse(quest, "accept"), Err(ArgError::Missing("quest_id")));
    }

    #[test]
    fn heal_takes_no_arguments() {
        assert_eq!(parse(heal, ""), Ok(admin_op::Op::Heal(HealOp::default())));
        assert_eq!(
            parse(heal, "all"),
            Err(ArgError::TrailingArgs("all".to_owned()))
        );
    }

    #[test]
    fn prop_and_setprop_are_one_command() {
        let specs = stock();
        let prop = specs.iter().find(|spec| spec.name == "prop").unwrap();
        assert_eq!(prop.aliases, ["setprop"]);
        assert_eq!(prop.node, Some("command.setprop"));
    }
}
