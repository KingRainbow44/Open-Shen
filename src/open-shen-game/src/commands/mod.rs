//! Admin commands: the registry, the shared line path and the stock commands.

#[cfg(feature = "feature-activity")]
mod activity;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod activity_play;
#[cfg(feature = "feature-exploration")]
mod fishing;
#[cfg(feature = "feature-gcg")]
mod gcg;
#[cfg(feature = "feature-home")]
mod home;
pub(crate) mod line;
pub mod lookup;
mod player;
mod quest;
mod quest_report;
#[cfg(feature = "feature-role-combat")]
mod role_combat;
pub mod scene;
pub(crate) mod server;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(feature = "feature-widget")]
mod widget;

use std::sync::Arc;

use open_shen_commands::CommandDef;
use open_shen_ecs::prelude::Resource;
use open_shen_transport::admin::{AdminOp, admin_op};

#[cfg(feature = "feature-activity")]
pub(crate) use activity::act_dungeon;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(crate) use activity_play::commands as activity_play_commands;
#[cfg(feature = "feature-exploration")]
pub(crate) use fishing::fishing;
#[cfg(feature = "feature-gcg")]
pub(crate) use gcg::gcg;
#[cfg(feature = "feature-home")]
pub(crate) use home::home;
pub use line::ConsoleHandle;
pub use line::registry::{CommandError, CommandRegistry, LiveCommands};
pub use open_shen_command_dispatch::{AccountCall, Executed, TargetChange};
pub(crate) use quest_report::live_report;
#[cfg(feature = "feature-role-combat")]
pub(crate) use role_combat::role_combat;
pub(crate) use scene::combat::{energy, hp, kill, killall, serverbuff};
#[cfg(feature = "world-play")]
pub(crate) use scene::play::{mpplay, sceneplay};
pub(crate) use scene::spawn::{MONSTER_LEVEL, SPAWN_AHEAD_M, SPAWN_COUNT};
pub(crate) use scene::{
    dungeon, dungeonteam, dynamicgroup, group, leveltag, randtask, suite, worktop,
};
#[cfg(feature = "feature-gacha")]
pub(crate) use server::gacha::gacha;
#[cfg(feature = "feature-widget")]
pub(crate) use widget::widget;

use line::handler::Handler;

/// The registry in every world, for the executor's world commands.
#[derive(Resource, Clone)]
pub struct Commands(pub Arc<CommandRegistry>);

/// The game's commands no plugin gates, in name order.
pub fn stock_commands() -> Vec<CommandDef<Handler>> {
    vec![
        server::announce(),
        player::give::give(),
        player::ops::godmode(),
        player::ops::heal(),
        player::ops::kick(),
        server::list(),
        player::give::mail(),
        player::coop::mpblock(),
        server::permission::permission(),
        #[cfg(feature = "plugins")]
        server::plugin::plugin(),
        player::ops::prop(),
        server::proto::proto(),
        quest::quest(),
        quest_report::quest_report(),
        player::coop::questblock(),
        player::give::recharge(),
        scene::spawn::spawn(),
        player::team::team(),
        server::time::time(),
        player::ops::tp(),
        player::ops::unlockmap(),
    ]
}

/// A stock op as a typed command's builder hands it to the router.
fn stock_op(op: admin_op::Op) -> AdminOp {
    AdminOp { op: Some(op), ..AdminOp::default() }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::PlayerSpec;
    use open_shen_i18n::Locale;

    use super::*;
    use crate::commands::testing::{
        LUMINE, assert_canonical_round_trips, assert_lines_need_their_ops_nodes,
        assert_split_as_listed, line_required, target_remembering_lumine,
    };

    #[test]
    fn the_stock_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(stock_commands());
        #[cfg(feature = "feature-gacha")]
        assert_split_as_listed(vec![gacha()]);
    }

    #[test]
    fn a_known_bare_uid_that_reads_both_ways_in_a_stock_command_is_refused() {
        let target = |line| target_remembering_lumine(stock_commands(), line);
        let both = |slot| {
            format!(
                "Error: \"100000002\" reads both as the target and as {slot} for the remembered \
                 target. Write the target as @<uid> or @s."
            )
        };

        assert_eq!(target("mail 100000002 Hello Body"), Err(both("<title>")));
        assert_eq!(target("tp 100000002 1 2 3"), Err(both("<location>")));
        assert_eq!(
            target("mail @100000002 Hello Body"),
            Ok(Some(PlayerSpec::Uid(LUMINE)))
        );
        assert_eq!(target("tp @s 1 2 3"), Ok(Some(PlayerSpec::Caller)));
    }

    #[test]
    fn each_stock_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            r#"announce 60 Say "hi" now"#,
            "g @s mora 10",
            "give @s 15507 2 lv20 asc=1 refinement=5",
            "god Lumine off",
            "h @100000002",
            "kick Lumine",
            "online",
            r#"mail @s "Hello there" Body 202:10 104013:2 LIMIT=gm"#,
            "mail @s Hi Body",
            "mpblock Lumine 0",
            "mpblock @s 90",
            "perm set 7 command.*,-command.give.others",
            r#"permission replace "" command.give"#,
            "setprop @s player_level -1",
            "q ACCEPT @s 35104 Force",
            "quest finish @s 35104",
            "quest finish-parent Lumine 351",
            "quest fail @s 35104",
            "quest rollback @s 351",
            "quest var @s 351 39 -2",
            "quest global @s 1001 2",
            "quest state @s 35104 finished",
            "quest content @s 35104 fail 0 1",
            "questblock @s UNLOCK",
            "questblock Lumine normal",
            "questreport LIVE json m35104",
            "quest-report live main=351",
            "recharge @s mcoin 5001",
            "recharge @s battle-pass",
            "spawn Monster @s 21010101 7 8 x5 lv=90 ahead=3",
            "spawn gadget @s 70211101 ah5 count=2",
            "team SET @s 10000025 10000901",
            "team set Lumine 10000901",
            "time set 2026-11-30T12:00:00+08:00",
            "time shift +1d",
            "time reset",
            "teleport @s -1.5 2e3 7 3",
            "tp Lumine 1 2 3",
            "tp @s scene 3",
            "unlockmap @s",
            "unlockmap Lumine REGIONS",
        ];

        assert_canonical_round_trips(stock_commands(), &lines);
        #[cfg(feature = "feature-gacha")]
        assert_canonical_round_trips(vec![gacha()], &["gacha RELOAD"]);
    }

    #[test]
    fn each_stock_op_line_needs_the_nodes_its_op_needs() {
        let lines = [
            "announce 60 Hello",
            "give @s mora",
            "give @s mora 10",
            "give @s 15507 lv90 r5",
            "godmode @s on",
            "godmode @s off",
            "heal @s",
            "kick @s",
            "list",
            "mail @s Hi Body",
            "mail @s Hi Body 202:10",
            "prop @s player_level 1",
            "quest accept @s 35104",
            "quest accept @s 35104 force",
            "quest finish @s 35104",
            "quest clear @s 351",
            "quest finish-parent @s 351",
            "quest fail @s 35104",
            "quest rollback @s 351",
            "quest var @s 351 0 1",
            "quest global @s 1 1",
            "quest state @s 35104 running",
            "quest state @s 35104 unstarted",
            "quest state @s 35104 failed",
            "quest state @s 35104 finished",
            "quest content @s 35104 finish 0 1",
            "recharge @s mcoin 5001",
            "recharge @s card 5001",
            "recharge @s battle-pass",
            "spawn monster @s 21010101",
            "spawn monster @s 21010101 7 x2",
            "spawn gadget @s 70211101",
            "time set 2026-11-30T12:00:00+08:00",
            "time shift +1d",
            "time reset",
            "tp @s 1 2 3",
            "tp @s 1 2 3 3",
            "tp @s scene 3",
            "unlockmap @s",
            "unlockmap @s waypoints",
            "unlockmap @s statues",
            "unlockmap @s domains",
            "unlockmap @s world",
        ];

        assert_lines_need_their_ops_nodes(stock_commands(), &lines);
    }

    #[test]
    fn the_live_quest_report_line_needs_the_node_of_the_admin_apis_report_op() {
        use open_shen_transport::admin::{QuestReportOp, op_node};

        let report = admin_op::Op::QuestReport(QuestReportOp::default());

        let required = line_required(quest_report::quest_report(), "quest-report live json");

        assert_eq!(required, op_node(&report).into_iter().collect::<Vec<_>>());
    }

    /// Every compiled plugin's commands, as the stock game registers them.
    fn plugin_commands() -> Vec<CommandDef<Handler>> {
        let built = crate::builder::GameBuilder::stock().assemble().unwrap();
        let commands = built.registry.commands().iter().cloned();

        commands
            .map(|command| command.map_runs(Handler::World))
            .collect()
    }

    fn plugin(name: &str) -> CommandDef<Handler> {
        let found = plugin_commands()
            .into_iter()
            .find(|command| command.name() == name);
        found.unwrap_or_else(|| panic!("no plugin registers {name}"))
    }

    #[test]
    fn every_summary_written_as_a_message_id_is_in_the_en_us_files() {
        let commands = crate::builder::GameBuilder::stock()
            .assemble()
            .unwrap()
            .commands;

        for tree in commands.trees().commands() {
            for node in tree.flatten().nodes {
                let named = node.named.into_iter().map(|param| param.summary);
                for summary in std::iter::once(node.summary).chain(named) {
                    let id = !summary.is_empty() && !summary.contains(' ');
                    let found = Locale::EnUs.lookup(&summary, &[]).is_some();
                    assert!(!id || found, "{}: {summary}", tree.name());
                }
            }
        }
    }

    #[test]
    fn the_stock_game_registers_no_raw_word_tree_of_its_own() {
        use open_shen_commands::{NodeKind, RAW_WORDS};

        let commands = crate::builder::GameBuilder::stock()
            .assemble()
            .unwrap()
            .commands;
        assert!(!commands.trees().commands().is_empty());

        for tree in commands.trees().commands() {
            let raw = tree.nodes().iter().any(|node| {
                matches!(&node.kind, NodeKind::Argument { name, .. } if name.as_ref() == RAW_WORDS)
            });
            assert!(!raw, "{} reads its line as raw words", tree.name());
        }
    }

    #[test]
    fn the_plugin_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(plugin_commands());
    }

    #[test]
    fn each_plugin_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "abysswar start @s level 10",
            "abysswar START Lumine Region 20238015",
            "avatar add @s 10000025",
            "avatar LEVEL @s 10000901 80",
            "avatar skill @s 10000025 6 8 10",
            "artifact give @s 15507 15001",
            "artifact give @s 15507 15001 501051 501021 501201 501221 lv=3",
            "chatban @s 60",
            "chatban @s 1m30s",
            "chatban Lumine OFF",
            "clock @s 6:30",
            "daily refresh @s",
            "dailytask set @s 43211 43060",
            "dailytask claim @s",
            "dailytask resetvar @s",
            "dailytask resetvar @s 42340",
            "lockpoint @s 3 1 2",
            "openstate @s all",
            "openstate @s RESET",
            "openstate @s 2 0",
            "openstate @s 2",
            "reconnect @s",
            "talent unlock @s 10000032 6",
            "talk finish @s 90401",
            "train call @s",
            "weather @s clear",
            "weather @s Rain 3",
            "weather @s climate_snow",
        ];

        assert_canonical_round_trips(plugin_commands(), &lines);
    }

    #[test]
    fn the_plugin_commands_refuse_their_retired_forms() {
        let retired = [
            ("abysswar", "abysswar start level 10"),
            ("abysswar", "abysswar @s start level 10"),
            ("avatar", "avatar add 10000025"),
            ("avatar", "avatar level 10000901 80"),
            ("avatar", "avatar skill @s 10000025 6 8"),
            ("artifact", "artifact give @s 15507"),
            ("chatban", "chatban 60"),
            ("chatban", "chatban @s 0"),
            ("clock", "clock 7"),
            ("daily", "daily refresh"),
            ("dailytask", "dailytask set 43211"),
            ("dailytask", "dailytask claim"),
            ("lockpoint", "lockpoint 3 1"),
            ("lockpoint", "lockpoint @s 3"),
            ("openstate", "openstate all"),
            ("relog", "relog"),
            ("talent", "talent unlock 10000032 6"),
            ("talent", "talent unlock @s 10000032 7"),
            ("talk", "talk finish 90401"),
            ("train", "train call"),
            ("weather", "weather rain"),
            ("weather", "weather @s none"),
            ("weather", "weather @s clear 3"),
        ];

        for (name, line) in retired {
            let reply = crate::commands::testing::refused(plugin(name), line);
            assert!(reply.starts_with("Error: "), "{line}: {reply}");
        }
    }

    #[test]
    fn the_plugin_commands_hand_their_worlds_the_parsed_values() {
        use crate::commands::testing::world_args;

        let weather = world_args(plugin("weather"), "weather @s rain 3");
        let chatban = world_args(plugin("chatban"), "chatban @s 2h");
        let clock = world_args(plugin("clock"), "clock @s 06:30");
        let set = world_args(plugin("dailytask"), "dailytask set @s 43211 43060");
        let state = world_args(plugin("openstate"), "openstate @s 2");

        assert_eq!(weather.str("climate"), Ok("CLIMATE_RAIN"));
        assert_eq!(weather.u32("forecasts"), Ok(3));
        assert_eq!(chatban.u32("seconds"), Ok(7_200));
        assert_eq!(clock.str("time"), Ok("06:30"));
        assert_eq!(set.ids("tasks"), Ok(vec![43211, 43060]));
        assert_eq!((state.id("open_state"), state.get("value")), (Ok(2), None));
    }

    #[cfg(all(
        feature = "feature-exploration",
        feature = "feature-gcg",
        feature = "feature-home",
        feature = "feature-match",
        feature = "feature-widget",
        feature = "world-play"
    ))]
    #[test]
    fn each_feature_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "areaexplore @s 70 10%",
            "fishing cast @s 111023 33554433",
            "gallery START @s 89305",
            "gallery stop Lumine 89305",
            "gcg week @s 268 256",
            "gcg level @s 4",
            "gcg deck @s 1101,1201,1301 311101",
            "gcg duel @s boss 220101",
            "gcg duel @s GUIDE_GROUP 0 7066505",
            "gcg hp @s char 1101 0",
            "gcg hp @s char 1101 0 opponent",
            "gcg hp @s card 7 3",
            "gcg dice @s pyro omni",
            "gcg hand @s 322033",
            "grouplink register @s 20160112 2016",
            "grouplink unregister @s 20160112 Force",
            "grouplink clear @s",
            "home unlock_module @s 1",
            "home level @s 9",
            "mpplay match @s 1",
            "mpplay clear @s",
            "sceneplay open @s 2",
            "sceneplay battle @s 2 3",
            "sceneplay battle @s 2 4 300",
            "widget clearcd @s",
            "widget net @s 28050101",
        ];

        let commands = stock_commands().into_iter().chain(plugin_commands());
        assert_canonical_round_trips(commands.collect(), &lines);
    }
}
