//! Commands that hand a player something: an item, a mail, a recharge product.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, LookupKey, TargetRule, arg, command, literal, param, player,
};
use open_shen_transport::admin::{
    AdminOp, GrantItemsOp, GrantProductOp, GrantWeaponOp, ProductKind, SendMailOp, admin_op,
};
use open_shen_types::{ItemCount, ItemId};

use crate::commands::line::handler::Handler;
use crate::commands::lookup::choices::{item_limit_type, item_limit_type_of};
use crate::commands::stock_op;

const MAX_COUNT: i64 = 1_000_000;
const MAX_ATTACHMENTS: usize = 10;

pub(in crate::commands) fn give() -> CommandDef<Handler> {
    let from = |low| ArgType::int(low, i64::from(u32::MAX));
    let level = param("lv", "level", from(1)).summary("command-give-param-level");
    let ascension = param("asc", "ascension", from(0)).summary("command-give-param-ascension");
    let refinement = param("r", "refinement", from(1)).summary("command-give-param-refinement");

    command("give", "command.give")
        .alias("g")
        .summary("Give an item to a player.")
        .target(TargetRule::Player)
        .then(
            player().then(
                arg("item", ArgType::lookup(LookupKey::Item))
                    .optional(arg("count", ArgType::int(1, MAX_COUNT)))
                    .param(level)
                    .param(ascension)
                    .param(refinement)
                    .runs(Handler::Op(give_op)),
            ),
        )
}

pub(in crate::commands) fn mail() -> CommandDef<Handler> {
    let attachments = ArgType::repeat(ArgType::word("<item_id>:<count>"), 1);
    let limit = param("limit", "limit_type", item_limit_type())
        .summary("The item limit the attachments count against.");

    command("mail", "command.mail")
        .summary("Send a player a mail with up to 10 attachments.")
        .target(TargetRule::Player)
        .then(
            player().then(
                arg("title", ArgType::word("<title>")).then(
                    arg("body", ArgType::word("<body>"))
                        .optional(arg("attachments", attachments))
                        .param(limit)
                        .runs(Handler::Op(mail_op)),
                ),
            ),
        )
}

pub(in crate::commands) fn recharge() -> CommandDef<Handler> {
    let product = |kind: &str, key, build| {
        literal(kind)
            .value()
            .then(arg("product", ArgType::lookup(key)).runs(Handler::Op(build)))
    };

    command("recharge", "command.recharge")
        .summary("Grant a recharge product as if the player had bought it.")
        .target(TargetRule::Online)
        .then(
            player()
                .then(product("mcoin", LookupKey::ProductMcoin, mcoin_op))
                .then(product("card", LookupKey::ProductCard, card_op))
                .then(
                    literal("battle-pass")
                        .value()
                        .runs(Handler::Op(battle_pass_op)),
                ),
        )
}

fn give_op(args: &Args) -> Result<AdminOp, Failure> {
    let line = ItemCount {
        item: ItemId(args.id("item")?),
        count: args.u32_or("count", 1)?,
    };

    if ["level", "ascension", "refinement"]
        .iter()
        .any(|name| args.has(name))
    {
        return weapon_op(line, args);
    }

    Ok(stock_op(admin_op::Op::GrantItems(GrantItemsOp {
        items: vec![line.into()],
        ..GrantItemsOp::default()
    })))
}

fn weapon_op(line: ItemCount, args: &Args) -> Result<AdminOp, Failure> {
    let ascension = args
        .get("ascension")
        .map(|_| args.u32("ascension"))
        .transpose()?;

    Ok(stock_op(admin_op::Op::GrantWeapon(GrantWeaponOp {
        item_id: line.item.0,
        count: line.count,
        level: args.u32_or("level", 1)?,
        ascension,
        refinement_rank: args.u32_or("refinement", 1)?,
        ..GrantWeaponOp::default()
    })))
}

/// Attachments are ids only (`202:1000`), and the sender is left blank as the CLI leaves it.
fn mail_op(args: &Args) -> Result<AdminOp, Failure> {
    let attachments = args.strs("attachments")?;
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(Failure::invalid(format!(
            "A mail holds at most {MAX_ATTACHMENTS} attachments, but the line gives {}.",
            attachments.len()
        )));
    }

    let items = attachments
        .into_iter()
        .map(|word| attachment(word).map(Into::into))
        .collect::<Result<_, _>>()?;
    let item_limit_type = match args.get("limit_type") {
        Some(_) => limit_type(args.str("limit_type")?)?,
        None => 0,
    };

    Ok(stock_op(admin_op::Op::SendMail(SendMailOp {
        title: args.str("title")?.to_owned(),
        content: args.str("body")?.to_owned(),
        items,
        item_limit_type,
        ..SendMailOp::default()
    })))
}

/// `202:1000`: an item id, then a count from 1 to `MAX_COUNT`.
fn attachment(word: &str) -> Result<ItemCount, Failure> {
    let bad = || {
        Failure::invalid(format!(
            "\"{word}\" is not an attachment. Write it as <item_id>:<count>, such as 202:1000."
        ))
    };

    let (item, count) = word.split_once(':').ok_or_else(bad)?;
    let item = item.parse().map_err(|_| bad())?;
    let count: u32 = count.parse().map_err(|_| bad())?;
    if !(1..=MAX_COUNT).contains(&i64::from(count)) {
        return Err(bad());
    }

    Ok(ItemCount { item: ItemId(item), count })
}

fn limit_type(choice: &str) -> Result<u32, Failure> {
    let limit = item_limit_type_of(choice)
        .ok_or_else(|| Failure::internal(format!("{choice} is not an item limit type.")))?;

    Ok(limit.0)
}

fn mcoin_op(args: &Args) -> Result<AdminOp, Failure> {
    product(ProductKind::MCOIN, args.id("product")?)
}

fn card_op(args: &Args) -> Result<AdminOp, Failure> {
    product(ProductKind::CARD, args.id("product")?)
}

/// The battle pass takes no product id, so 0 travels for it.
fn battle_pass_op(_: &Args) -> Result<AdminOp, Failure> {
    product(ProductKind::BATTLE_PASS, 0)
}

fn product(kind: ProductKind, config_id: u32) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::GrantProduct(GrantProductOp {
        kind,
        config_id,
        ..GrantProductOp::default()
    })))
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemLimitType;

    use super::*;
    use crate::commands::testing::{MORA, op, refused};

    fn grant(item: u32, count: u32) -> admin_op::Op {
        admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![ItemCount { item: ItemId(item), count }.into()],
            ..GrantItemsOp::default()
        })
    }

    fn mailed(line: &str) -> SendMailOp {
        match op(mail(), line) {
            admin_op::Op::SendMail(mail) => mail,
            other => panic!("{line} built {other:?}"),
        }
    }

    fn granted(line: &str) -> (ProductKind, u32) {
        match op(recharge(), line) {
            admin_op::Op::GrantProduct(grant) => (grant.kind, grant.config_id),
            other => panic!("{line} built {other:?}"),
        }
    }

    #[test]
    fn give_takes_the_target_then_an_item_and_an_optional_count() {
        assert_eq!(op(give(), "give @s mora"), grant(MORA, 1));
        assert_eq!(op(give(), "g @100000002 104013 5"), grant(104013, 5));
        assert_eq!(
            op(give(), "give Lumine 202 1000000"),
            grant(MORA, 1_000_000)
        );
    }

    #[test]
    fn give_refuses_the_retired_form_without_a_target_and_a_count_out_of_range() {
        assert!(refused(give(), "give 202 10").starts_with("Error: "));
        assert!(refused(give(), "give @s 202 0").starts_with("Error: "));
        assert!(refused(give(), "give @s 202 1000001").starts_with("Error: "));
    }

    fn weapon(line: &str) -> GrantWeaponOp {
        match op(give(), line) {
            admin_op::Op::GrantWeapon(weapon) => weapon,
            other => panic!("{line} built {other:?}"),
        }
    }

    #[test]
    fn give_with_a_weapon_parameter_builds_a_weapon_grant() {
        let wanted = GrantWeaponOp {
            item_id: 15507,
            count: 1,
            level: 90,
            ascension: None,
            refinement_rank: 5,
            ..GrantWeaponOp::default()
        };

        assert_eq!(weapon("give @s 15507 lv90 r5"), wanted);
        assert_eq!(weapon("give @s 15507 refinement=5 level=90"), wanted);
        assert_eq!(weapon("give @s 15507 2 lv20").count, 2);
        assert!(refused(give(), "give @s 15507 r=0").starts_with("Error: "));
    }

    #[test]
    fn an_ascension_of_zero_is_not_the_default_one() {
        assert_eq!(weapon("give @s 15507 lv20 asc=0").ascension, Some(0));
        assert_eq!(weapon("give @s 15507 lv20").ascension, None);
    }

    #[test]
    fn mail_takes_attachments_and_a_named_limit_type() {
        let sent = mailed(r#"mail @s "Hi there" Body 202:10 104013:2 limit=gm"#);

        assert_eq!(
            (sent.title.as_str(), sent.content.as_str()),
            ("Hi there", "Body")
        );
        assert_eq!(
            sent.items,
            [
                ItemCount { item: ItemId(MORA), count: 10 }.into(),
                ItemCount { item: ItemId(104013), count: 2 }.into()
            ]
        );
        assert_eq!(sent.item_limit_type, ItemLimitType::GM.0);
        assert_eq!(mailed("mail @s Hi Body").item_limit_type, 0);
    }

    #[test]
    fn mail_refuses_a_bad_attachment_too_many_and_the_retired_flag() {
        let eleven = ["202:1"; MAX_ATTACHMENTS + 1].join(" ");

        assert_eq!(
            refused(mail(), "mail @s Hi Body 202"),
            "Error: \"202\" is not an attachment. Write it as <item_id>:<count>, such as 202:1000."
        );
        assert!(refused(mail(), "mail @s Hi Body 202:0").starts_with("Error: \"202:0\""));
        assert!(refused(mail(), &format!("mail @s Hi Body {eleven}")).contains("at most 10"));
        assert!(
            refused(mail(), "mail @s Hi Body --item-limit-type 1").starts_with("Error: \"--item")
        );
    }

    #[test]
    fn recharge_takes_the_target_then_the_product() {
        assert_eq!(granted("recharge @s mcoin 7"), (ProductKind::MCOIN, 7));
        assert_eq!(granted("recharge @s CARD 9"), (ProductKind::CARD, 9));
        assert_eq!(
            granted("recharge @s battle-pass"),
            (ProductKind::BATTLE_PASS, 0)
        );
        assert!(refused(recharge(), "recharge mcoin 7").starts_with("Error: "));
    }
}
