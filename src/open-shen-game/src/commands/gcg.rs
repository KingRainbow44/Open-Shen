//! `gcg`: card game test hooks on a player: weekly guests, level, deck, duels and duel changes.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, Text, arg, command, literal,
    player, text,
};
use open_shen_ecs::prelude::{Entity, GameData, PlayerUid, World, WorldCommand, WorldExec};
use open_shen_feature_gcg::duel::{boss_of_level, start_by_console};
use open_shen_feature_gcg::model::GcgActiveDuel;
use open_shen_proto::game::GCGLevelType;
use open_shen_transport::proto::{
    GcgGmDice, GcgGmHand, GcgGmHp, GcgGmHpLookup, GcgGmReq, gcg_gm_req,
};
use open_shen_types::Uid;

use super::lookup::LEVEL_TYPE_ARG;
use super::lookup::choices::{gcg_die, gcg_die_of, gcg_level_type, gcg_level_type_of};

const CHARACTERS_HINT: &str = "<char_id>,<char_id>,<char_id>";

pub(crate) fn gcg() -> WorldCommand {
    let guests = ArgType::repeat(ArgType::lookup(LookupKey::GcgGuest), 1);
    let dice = ArgType::repeat(gcg_die(), 1);
    let card = ArgType::lookup(LookupKey::GcgCard);

    command("gcg", "command.gcg")
        .summary("Drive a player's card game: weekly guests, level, deck, duels and duel changes.")
        .target(TargetRule::Online)
        .then(
            literal("week")
                .summary("Pin this week's weekly guests, in order, until the Monday reset.")
                .then(player().then(arg("guests", guests).runs(week as WorldExec))),
        )
        .then(
            literal("level")
                .summary("Set the Invokation level, its experience at 0.")
                .then(player().then(arg("level", whole()).runs(level as WorldExec))),
        )
        .then(
            literal("deck")
                .summary("Write and activate a test deck, filled with legal cards.")
                .then(player().then(deck_cards())),
        )
        .then(
            literal("duel")
                .summary("Start a duel as its cat, board or guest would.")
                .then(player().then(duel_level())),
        )
        .then(
            literal("hp")
                .summary("Set the HP of a character card in the running duel.")
                .then(hp_card()),
        )
        .then(
            literal("dice")
                .summary("Replace the dice in the running duel.")
                .then(player().then(arg("dice", dice).runs(set_dice as WorldExec))),
        )
        .then(
            literal("hand")
                .summary("Add an action card to the hand in the running duel.")
                .then(player().then(arg("card", card).runs(hand as WorldExec))),
        )
}

fn whole() -> ArgType {
    ArgType::int(0, i64::from(u32::MAX))
}

/// `<char_id>,<char_id>,<char_id> [action_card_id...]`
fn deck_cards() -> NodeDef<WorldExec> {
    let cards = ArgType::repeat(ArgType::lookup(LookupKey::GcgCard), 1);

    arg("characters", ArgType::word(CHARACTERS_HINT))
        .optional(arg("cards", cards))
        .runs(deck as WorldExec)
}

/// The type comes first: the level lookup reads it to pick its table.
fn duel_level() -> NodeDef<WorldExec> {
    let level = arg("level", ArgType::lookup(LookupKey::GcgLevel))
        .optional(arg("config", whole()))
        .runs(duel as WorldExec);

    arg(LEVEL_TYPE_ARG, gcg_level_type()).then(level)
}

/// `<player> char <char_id> <hp> [opponent]` or `<player> card <guid> <hp>`.
fn hp_card() -> NodeDef<WorldExec> {
    let hp = || arg("hp", whole()).runs(set_hp as WorldExec);
    let opponent = literal("opponent").value();
    let character = arg("character", ArgType::lookup(LookupKey::GcgChar));
    let guid = arg("guid", whole());

    player()
        .then(
            literal("char")
                .value()
                .summary(
                    "Set the HP of a character by its id on the target's side, else the \
                     other side; opponent looks on the other side only.",
                )
                .then(character.then(hp().optional(opponent))),
        )
        .then(
            literal("card")
                .value()
                .summary("Set the HP of a character card by its guid in the duel.")
                .then(guid.then(hp())),
        )
}

fn uid_of(world: &World, player: Entity) -> Result<Uid, Failure> {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);

    uid.ok_or_else(|| Failure::not_found("The target is not a player."))
}

/// For a check that can't wait on the roll; the pin holds until the next Monday reset.
fn week(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let ids = args.ids("guests")?;
    let unlocked = open_shen_feature_gcg::tavern::week::pin_guests(world, player, uid, &ids)
        .map_err(|error| Failure::refused(format!("The weekly guests were not pinned. {error}")))?;

    let pinned = Text::new()
        .plain("Pinned ")
        .counted(
            i64::try_from(ids.len()).unwrap_or(i64::MAX),
            "weekly guest",
            "weekly guests",
        )
        .append(text!(" for player {uid:player}.", uid));
    let unlocked = match unlocked.as_slice() {
        [] => Text::from("No guest is unlocked yet."),
        ids => text!(
            "These guests are unlocked now: {ids:value}.",
            ids = joined(ids)
        ),
    };

    Ok(Reply::success(pinned).line(unlocked))
}

/// So a weekly guest can be pinned at a lower level's duel.
fn level(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let level = args.u32("level")?;
    if !open_shen_feature_gcg::progress::gm_set_level(world, player, uid, level) {
        return Err(Failure::not_found(format!(
            "There is no Invokation level {level}."
        )));
    }

    Ok(Reply::success(text!(
        "Set the Invokation level of player {uid:player} to {level:value}.",
        uid,
        level
    )))
}

fn deck(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let characters = deck_characters(args.str("characters")?)?;
    let cards = match args.get("cards") {
        Some(_) => args.ids("cards")?,
        None => Vec::new(),
    };

    let set = open_shen_feature_gcg::deck::gm::set_deck(world, player, uid, &characters, &cards)
        .map_err(|error| Failure::refused(format!("The deck was not written. {error}")))?;

    let cards: Vec<u32> = set.cards.iter().map(|card| card.0).collect();
    let given = i64::try_from(set.given).unwrap_or(i64::MAX);
    let valid = match set.valid {
        true => "is valid",
        false => "is not valid",
    };

    Ok(Reply::success(text!(
        "Wrote deck {slot:value} of player {uid:player} and made it the active deck, which \
         {valid}.",
        slot = set.slot.0,
        uid,
        valid
    ))
    .line(
        Text::new()
            .plain("Gave ")
            .counted(given, "card", "cards")
            .plain("."),
    )
    .line(text!(
        "Its cards are {cards:value}.",
        cards = joined(&cards)
    )))
}

/// `1101,1201,1301`, as the tree hands it over in one word.
fn deck_characters(word: &str) -> Result<Vec<u32>, Failure> {
    let bad = || {
        Failure::invalid(format!(
            "\"{word}\" is not a list of character ids. Write it as {CHARACTERS_HINT}, such as \
             1101,1201,1301."
        ))
    };

    word.split(',')
        .map(|id| id.parse().map_err(|_| bad()))
        .collect()
}

/// For a level its cat or board can't reach; a boss level needs no config.
fn duel(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let choice = args.str(LEVEL_TYPE_ARG)?;
    let level_type = gcg_level_type_of(choice)
        .ok_or_else(|| Failure::internal(format!("{choice} is not a card game level type.")))?;
    let level_id = args.id("level")?;

    let config_id = match args.get("config") {
        Some(_) => args.u32("config")?,
        None if level_type == GCGLevelType::BOSS => {
            let data = world.resource::<GameData>().0.clone();
            boss_of_level(data.gcg(), level_id).ok_or_else(|| {
                Failure::not_found(format!("Card game level {level_id} is not a boss level."))
            })?
        }
        None => 0,
    };

    start_by_console(world, player, uid, level_type, level_id, config_id);

    Ok(Reply::success(text!(
        "Sent the start of card game level {level_id:value} with config {config_id:value} for \
         player {uid:player}. A refusal shows on the client.",
        level_id,
        config_id,
        uid
    )))
}

fn set_hp(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    change(world, player, gcg_gm_req::Change::Hp(hp_change(args)?))
}

fn hp_change(args: &Args) -> Result<GcgGmHp, Failure> {
    let (card, lookup) = match (args.has("character"), args.has("opponent")) {
        (true, true) => (args.id("character")?, GcgGmHpLookup::OPPONENT_ID),
        (true, false) => (args.id("character")?, GcgGmHpLookup::ID),
        (false, _) => (args.u32("guid")?, GcgGmHpLookup::GUID),
    };

    Ok(GcgGmHp {
        card,
        hp: args.u32("hp")?,
        lookup,
        ..GcgGmHp::default()
    })
}

fn set_dice(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let faces = args
        .strs("dice")?
        .into_iter()
        .map(die)
        .collect::<Result<_, _>>()?;
    let dice = GcgGmDice { faces, ..GcgGmDice::default() };

    change(world, player, gcg_gm_req::Change::Dice(dice))
}

fn die(choice: &str) -> Result<u32, Failure> {
    let side = gcg_die_of(choice)
        .ok_or_else(|| Failure::internal(format!("{choice} is not a die side.")))?;

    u32::try_from(side.0).map_err(|_| Failure::internal(format!("{choice} has no die number.")))
}

fn hand(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let hand = GcgGmHand { card_id: args.id("card")?, ..GcgGmHand::default() };

    change(world, player, gcg_gm_req::Change::Hand(hand))
}

/// Sends a GM change to the target's running duel; its refusal is only logged.
fn change(world: &mut World, player: Entity, change: gcg_gm_req::Change) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let active = world
        .get::<GcgActiveDuel>(player)
        .ok_or_else(|| Failure::refused(format!("Player {uid} has no card game duel running.")))?;
    let duel_id = active.duel_id;
    let request = GcgGmReq {
        duel_id,
        verify_code: active.verify_code,
        uid: uid.0,
        change: Some(change),
        ..GcgGmReq::default()
    };

    crate::multi::gcg::gm_duel(world, uid, request);

    Ok(Reply::success(text!(
        "Sent the change to duel {duel_id:value}. A refusal shows in the server log.",
        duel_id
    )))
}

fn joined(ids: &[u32]) -> String {
    let ids: Vec<String> = ids.iter().map(u32::to_string).collect();
    ids.join(", ")
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgValue, CommandDef};

    use super::*;
    use crate::commands::line::handler::Handler;
    use crate::commands::testing::parsed;

    fn gcg() -> CommandDef<Handler> {
        super::gcg().map_runs(Handler::World)
    }

    fn refused(line: &str) -> String {
        parsed(gcg(), line).expect_err(line)
    }

    #[test]
    fn gcg_week_takes_the_target_then_one_or_more_guests() {
        let args = parsed(gcg(), "gcg WEEK @s 268 256").unwrap();

        assert!(args.has("week"));
        assert_eq!(args.ids("guests").unwrap(), [268, 256]);
        for line in [
            "gcg week @s",
            "gcg week 268",
            "gcg week 268 @s",
            "gcg week @s x",
        ] {
            assert!(refused(line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn gcg_level_takes_the_target_then_one_level() {
        let args = parsed(gcg(), "gcg level @s 10").unwrap();

        assert_eq!(args.u32("level").unwrap(), 10);
        for line in [
            "gcg level 10",
            "gcg level @s",
            "gcg level @s -1",
            "gcg level @s 1 2",
        ] {
            assert!(refused(line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn gcg_deck_takes_the_characters_in_one_word_then_action_cards() {
        let args = parsed(gcg(), "gcg deck @s 1101,1201,1301 311101 311101").unwrap();

        assert_eq!(args.str("characters").unwrap(), "1101,1201,1301");
        assert_eq!(args.ids("cards").unwrap(), [311101, 311101]);
        assert!(
            !parsed(gcg(), "gcg deck @s 1101,1201,1301")
                .unwrap()
                .has("cards")
        );
        assert!(refused("gcg deck 1101,1201,1301").starts_with("Error: "));
    }

    #[test]
    fn a_deck_reads_its_characters_from_a_comma_list() {
        assert_eq!(
            deck_characters("1101,1201,1301"),
            Ok(vec![1101, 1201, 1301])
        );
        for word in ["1101,,1301", "1101,x", ""] {
            assert!(deck_characters(word).is_err(), "{word}");
        }
    }

    #[test]
    fn gcg_duel_takes_a_level_type_a_level_and_an_optional_config() {
        let args = parsed(gcg(), "gcg duel @s Boss 220101").unwrap();

        assert_eq!(
            gcg_level_type_of(args.str(LEVEL_TYPE_ARG).unwrap()),
            Some(GCGLevelType::BOSS)
        );
        assert_eq!(args.id("level").unwrap(), 220101);
        assert!(!args.has("config"));

        let args = parsed(gcg(), "gcg duel @s guide_group 0 7066505").unwrap();
        assert_eq!(args.u32("config").unwrap(), 7066505);
        for line in [
            "gcg duel boss 220101",
            "gcg duel @s arena 1",
            "gcg duel @s guide 0 7066505",
            "gcg duel @s boss",
            "gcg duel @s boss 1 2 3",
        ] {
            assert!(refused(line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn gcg_hp_names_a_character_card_by_id_or_a_card_by_guid() {
        let change = |line| hp_change(&parsed(gcg(), line).unwrap());
        let hp = |card, hp, lookup| Ok(GcgGmHp { card, hp, lookup, ..GcgGmHp::default() });

        assert_eq!(
            change("gcg hp @s char 1101 0"),
            hp(1101, 0, GcgGmHpLookup::ID)
        );
        assert_eq!(
            change("gcg hp @s char 1101 0 Opponent"),
            hp(1101, 0, GcgGmHpLookup::OPPONENT_ID)
        );
        assert_eq!(
            change("gcg hp @s CARD 7 12"),
            hp(7, 12, GcgGmHpLookup::GUID)
        );
        for line in [
            "gcg hp @s 1101 0",
            "gcg hp 1101 0",
            "gcg hp @s char 1101",
            "gcg hp char @s 1 1",
            "gcg hp @s card 7 12 opponent",
        ] {
            assert!(refused(line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn gcg_dice_takes_die_names_and_omni_for_paimon() {
        let args = parsed(gcg(), "gcg dice @s pyro Omni ELECTRO dendro anemo").unwrap();

        let faces: Vec<u32> = args
            .strs("dice")
            .unwrap()
            .into_iter()
            .map(|side| die(side).unwrap())
            .collect();
        assert_eq!(faces, [3, 8, 4, 6, 7]);
        for line in [
            "gcg dice @s",
            "gcg dice @s fire",
            "gcg dice @s 3",
            "gcg dice pyro",
        ] {
            assert!(refused(line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn gcg_hand_takes_the_target_then_one_card() {
        let args = parsed(gcg(), "gcg hand @s 322033").unwrap();

        assert_eq!(args.get("card"), Some(&ArgValue::Id(322033)));
        for line in [
            "gcg hand 322033",
            "gcg hand @s",
            "gcg hand @s 322033 322033",
        ] {
            assert!(refused(line).starts_with("Error: "), "{line}");
        }
    }
}
