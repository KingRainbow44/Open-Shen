//! `artifact give`: one artifact with chosen stats.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, arg, command, literal, param, player,
};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec, target_uid};
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{ItemId, ItemLimitType, Retcode};

use crate::item::{ActionReason, ArtifactGrant, ArtifactGrantError, grant_artifact};

const GM_REASON: ActionReason = ActionReason::limited(ActionReasonType::GM, ItemLimitType::GM);

pub(super) fn artifact() -> WorldCommand {
    let give: WorldExec = give;
    let stat = || ArgType::int(1, i64::from(u32::MAX));
    let level = param("lv", "level", ArgType::int(0, i64::from(u32::MAX)))
        .summary("command-artifact-param-level");

    command("artifact", "command.artifact")
        .summary("command-artifact-summary")
        .target(TargetRule::Online)
        .then(
            literal("give")
                .summary("command-artifact-give-summary")
                .then(
                    player().then(
                        arg("artifact", ArgType::lookup(LookupKey::Item)).then(
                            arg("main_stat", stat())
                                .optional(arg("sub_stats", ArgType::repeat(stat(), 1)))
                                .param(level)
                                .runs(give),
                        ),
                    ),
                ),
        )
}

fn give(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let item = ItemId(args.id("artifact")?);
    let level = args.u32_or("level", 0)?;
    let main_stat = args.u32("main_stat")?;
    let sub_stats = args.u32s("sub_stats")?;
    let uid = target_uid(world, player)?;

    let grant = ArtifactGrant { item, level, main_stat, sub_stats };
    grant_artifact(world, player, grant, GM_REASON)
        .map_err(|error| refused(&error, item, level, args))?;

    let reply = [
        ("item", item.0.into()),
        ("level", level.into()),
        ("uid", uid.0.into()),
    ];

    Ok(Reply::success(
        args.locale().format("command-artifact-gave", &reply),
    ))
}

fn refused(error: &ArtifactGrantError, item: ItemId, level: u32, args: &Args) -> Failure {
    let locale = args.locale();
    let item = ("item", item.0.into());

    match error {
        ArtifactGrantError::NotArtifact(_) => {
            Failure::invalid(locale.format("command-artifact-not-artifact", &[item]))
        }
        ArtifactGrantError::Level(top) => {
            let args = [item, ("top", (*top).into())];
            Failure::invalid(locale.format("command-artifact-bad-level", &args))
        }
        ArtifactGrantError::MainStat(main) => {
            let args = [item, ("main", (*main).into())];
            Failure::invalid(locale.format("command-artifact-bad-main-stat", &args))
        }
        ArtifactGrantError::RollCount { wanted, got } => {
            let args = [
                item,
                ("level", level.into()),
                ("wanted", (*wanted).into()),
                ("got", (*got).into()),
            ];
            Failure::invalid(locale.format("command-artifact-roll-count", &args))
        }
        ArtifactGrantError::SubStat { sub_stat, roll } => {
            let args = [item, ("sub", (*sub_stat).into()), ("roll", (*roll).into())];
            Failure::invalid(locale.format("command-artifact-bad-sub-stat", &args))
        }
        ArtifactGrantError::Refused(retcode) => {
            let retcode = Retcode(retcode.0).to_string();
            let args = [("retcode", retcode.into())];
            Failure::refused(locale.format("transport-admin-rejected", &args))
        }
        ArtifactGrantError::Item(error) => Failure::internal(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgValue, render};

    use super::*;
    use crate::basic::testing::{Harness, ORE, RELIC};
    use crate::item::{BagLimits, Limit};

    const MAIN: i64 = 90001;
    const SUBS: [i64; 2] = [901051, 901021];

    fn line(item: ItemId, main: i64, subs: &[i64], level: i64) -> Args {
        let subs = subs.iter().copied().map(ArgValue::Int).collect();

        [
            ("artifact", ArgValue::Id(item.0)),
            ("main_stat", ArgValue::Int(main)),
            ("sub_stats", ArgValue::List(subs)),
            ("level", ArgValue::Int(level)),
        ]
        .into_iter()
        .collect()
    }

    fn ran(harness: &mut Harness, args: &Args) -> String {
        let player = harness.player;
        match give(&mut harness.world, player, args) {
            Ok(reply) => render::plain(&reply).join("\n"),
            Err(failure) => failure.text.to_plain(),
        }
    }

    #[test]
    fn artifact_give_words_the_grant_and_each_refusal() {
        let mut harness = Harness::spawned();
        harness.world.insert_resource(BagLimits {
            relics: Limit { soft: 1, hard: 1 },
            ..BagLimits::default()
        });
        let cases = [
            (line(ORE, MAIN, &SUBS, 0), "is not an artifact."),
            (line(RELIC, MAIN, &SUBS, 21), "takes a level from 0 to 20."),
            (line(RELIC, 1, &SUBS, 0), "cannot roll main stat 1."),
            (
                line(RELIC, MAIN, &SUBS[..1], 0),
                "has 2 sub stat rolls at +0, but the line gives 1.",
            ),
            (
                line(RELIC, MAIN, &[SUBS[0], SUBS[0]], 0),
                "Sub stat 901051 cannot come up as roll 2 of",
            ),
            (line(RELIC, MAIN, &SUBS, 3), "at +3 to player 10001."),
            (
                line(RELIC, MAIN, &SUBS, 3),
                "The game refused it (retcode 617",
            ),
        ];

        for (args, wanted) in cases {
            let said = ran(&mut harness, &args);
            assert!(said.contains(wanted), "{said:?} lacks {wanted:?}");
        }
    }
}
