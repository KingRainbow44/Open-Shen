//! `GameBuilder`: which plugins, commands and offline op handlers a game server runs with.

use std::sync::Arc;

use open_shen_bootstrap::PluginsConfig;
use open_shen_commands::CommandDef;
use open_shen_ecs::prelude::{Plugin, Registrar, Registry, RegistryError};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::{ActivityKind, ActivityKinds};
use open_shen_transport::Identity;

use crate::GameServer;
use crate::commands::line::handler::Handler;
use crate::commands::{CommandError, CommandRegistry, LiveCommands};
#[cfg(feature = "plugins")]
use crate::plugin::GamePlugins;
use crate::runtime::RuntimeClock;
use crate::save::offline::{self, OfflineOpHandler, OfflineOpKind, OfflineOpTable};

const CORE: [Plugin; 2] = [open_shen_world_scene::PLUGIN, open_shen_player_core::PLUGIN];

/// Every logic plugin compiled into this build, in dependency order, the core and game's own out.
pub fn stock_plugins() -> Vec<Plugin> {
    vec![
        open_shen_world_ability::PLUGIN,
        open_shen_world_combat::PLUGIN,
        open_shen_world_group::PLUGIN,
        open_shen_world_gadget::PLUGIN,
        open_shen_world_dungeon::PLUGIN,
        #[cfg(feature = "world-play")]
        open_shen_world_play::PLUGIN,
        #[cfg(feature = "world-home")]
        open_shen_world_home::PLUGIN,
        open_shen_script::PLUGIN,
        #[cfg(feature = "script-world-ability")]
        open_shen_script_world_ability::PLUGIN,
        #[cfg(feature = "script-world-gadget")]
        open_shen_script_world_gadget::PLUGIN,
        #[cfg(feature = "script-world-dungeon")]
        open_shen_script_world_dungeon::PLUGIN,
        #[cfg(feature = "script-world-play")]
        open_shen_script_world_play::PLUGIN,
        #[cfg(feature = "script-world-home")]
        open_shen_script_world_home::PLUGIN,
        open_shen_player_quest::PLUGIN,
        #[cfg(feature = "script-player-quest")]
        open_shen_script_player_quest::PLUGIN,
        open_shen_player_watcher::PLUGIN,
        #[cfg(feature = "feature-achievement")]
        open_shen_feature_achievement::PLUGIN,
        #[cfg(feature = "feature-activity")]
        open_shen_feature_activity::PLUGIN,
        #[cfg(feature = "script-feature-activity")]
        open_shen_script_feature_activity::PLUGIN,
        #[cfg(feature = "feature-craft")]
        open_shen_feature_craft::PLUGIN,
        #[cfg(feature = "feature-exploration")]
        open_shen_feature_exploration::PLUGIN,
        #[cfg(feature = "script-feature-exploration")]
        open_shen_script_feature_exploration::PLUGIN,
        #[cfg(feature = "feature-gacha")]
        open_shen_feature_gacha::PLUGIN,
        #[cfg(feature = "feature-gcg")]
        open_shen_feature_gcg::PLUGIN,
        #[cfg(feature = "feature-home")]
        open_shen_feature_home::PLUGIN,
        #[cfg(feature = "feature-mail")]
        open_shen_feature_mail::PLUGIN,
        #[cfg(feature = "feature-match")]
        open_shen_feature_match::PLUGIN,
        #[cfg(feature = "feature-reunion")]
        open_shen_feature_reunion::PLUGIN,
        #[cfg(feature = "feature-role-combat")]
        open_shen_feature_role_combat::PLUGIN,
        #[cfg(feature = "feature-shop")]
        open_shen_feature_shop::PLUGIN,
        #[cfg(feature = "feature-social")]
        open_shen_feature_social::PLUGIN,
        #[cfg(feature = "feature-tower")]
        open_shen_feature_tower::PLUGIN,
        #[cfg(feature = "feature-ugc")]
        open_shen_feature_ugc::PLUGIN,
        #[cfg(feature = "script-feature-ugc")]
        open_shen_script_feature_ugc::PLUGIN,
        #[cfg(feature = "feature-widget")]
        open_shen_feature_widget::PLUGIN,
        #[cfg(feature = "script-feature-widget")]
        open_shen_script_feature_widget::PLUGIN,
    ]
}

#[derive(Default)]
pub struct GameBuilder {
    plugins: Vec<Plugin>,
    /// Compared by `Plugin::name`.
    omitted: Vec<Plugin>,
    offline_ops: Vec<(OfflineOpKind, OfflineOpHandler)>,
    #[cfg(feature = "feature-activity")]
    activity_kinds: Vec<ActivityKind>,
    clock: RuntimeClock,
    #[cfg(feature = "plugins")]
    server_plugins: Option<Arc<GamePlugins>>,
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("core plugin {0} cannot be left out")]
    CoreOmitted(&'static str),
    #[error("plugin {0} was left out but another plugin depends on it")]
    OmittedButRequired(&'static str),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("offline op kind {0:?} has two handlers")]
    DuplicateOfflineOp(OfflineOpKind),
    #[cfg(feature = "feature-activity")]
    #[error("activity type {0:?} is one of 062's kinds or registered twice")]
    DuplicateActivityKind(open_shen_resources::NewActivityType),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

impl GameBuilder {
    /// The core plugins only.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stock() -> Self {
        let builder = Self::new()
            .offline_op(OfflineOpKind::GrantItems, offline::grant_items)
            .offline_op(
                OfflineOpKind::AuditResult,
                crate::seam::audit::on_audit_result,
            )
            .offline_op(OfflineOpKind::ChargeBack, offline::charge_back)
            .offline_op(
                OfflineOpKind::AvatarRenameAuditResult,
                crate::seam::audit::rename::on_rename_audit_result,
            )
            .offline_op(
                OfflineOpKind::ResetAvatarRename,
                crate::seam::audit::rename::on_reset_avatar_rename,
            );

        #[cfg(all(feature = "world-home", feature = "feature-home"))]
        let builder = builder.offline_op(
            OfflineOpKind::FurnitureMakeHelp,
            crate::seam::home::on_furniture_help,
        );

        #[cfg(feature = "feature-gcg")]
        let builder = builder.offline_op(OfflineOpKind::GcgSettle, crate::multi::gcg::apply_settle);
        #[cfg(feature = "feature-activity")]
        let builder = builder
            .offline_op(
                OfflineOpKind::ExpeditionAssist,
                crate::seam::activity::on_expedition_assist,
            )
            .offline_op(
                OfflineOpKind::VintageDividend,
                crate::seam::activity::on_vintage_dividend,
            );

        stock_plugins()
            .into_iter()
            .fold(builder, |builder, plugin| builder.add(plugin))
    }

    // Mirrors `Registrar::add`; consuming `self` is the builder shape, not an `ops::Add`.
    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, plugin: Plugin) -> Self {
        self.plugins.push(plugin);
        self
    }

    pub fn without(mut self, plugin: Plugin) -> Self {
        self.omitted.push(plugin);
        self
    }

    pub fn offline_op(mut self, kind: OfflineOpKind, handler: OfflineOpHandler) -> Self {
        self.offline_ops.push((kind, handler));
        self
    }

    #[cfg(feature = "feature-activity")]
    pub fn activity_kind(mut self, kind: ActivityKind) -> Self {
        self.activity_kinds.push(kind);
        self
    }

    /// Loads the enabled server plugins now.
    ///
    /// Their commands join the tree `build` makes.
    #[cfg(feature = "plugins")]
    pub fn plugins(mut self, config: &PluginsConfig, identity: &Identity) -> Self {
        let clock = self.clock.clone();
        let clock: open_shen_plugin_host::Clock = Arc::new(move || clock.now().0);
        self.server_plugins = GamePlugins::load(config, identity, clock);
        self
    }

    #[cfg(not(feature = "plugins"))]
    pub fn plugins(self, config: &PluginsConfig, _: &Identity) -> Self {
        if !config.enabled.is_empty() {
            tracing::warn!("[plugins] enabled lists plugins, but this build has no plugin support");
        }
        self
    }

    pub fn build(self) -> Result<GameServer, BuildError> {
        let built = self.assemble()?;
        let declared = built.registry.permissions().to_vec();
        let commands = LiveCommands::new(built.commands, built.command_base, declared);
        Ok(GameServer::new(
            Arc::new(built.registry),
            Arc::new(commands),
            Arc::new(built.offline_ops),
            #[cfg(feature = "feature-activity")]
            built.activity_kinds,
            built.clock,
            #[cfg(feature = "plugins")]
            built.plugins,
        ))
    }

    pub(crate) fn assemble(self) -> Result<Built, BuildError> {
        let omitted = |plugin: &Plugin| self.omitted.iter().any(|out| out.name == plugin.name);
        if let Some(core) = CORE.iter().find(|plugin| omitted(plugin)) {
            return Err(BuildError::CoreOmitted(core.name));
        }

        let mut registrar = Registrar::new();
        for plugin in CORE.iter().chain(&self.plugins) {
            if !omitted(plugin) {
                registrar.add(*plugin);
            }
        }

        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(crate::seam::PLUGIN);
        #[cfg(feature = "plugins")]
        if self.server_plugins.is_some() {
            registrar.add(crate::plugin::PLUGIN);
        }

        let registry = registrar.finish()?;
        if let Some(pulled) = self
            .omitted
            .iter()
            .find(|plugin| registry.plugins().contains(&plugin.name))
        {
            return Err(BuildError::OmittedButRequired(pulled.name));
        }

        let plugins = registry.commands().iter().cloned();
        let mut commands = crate::commands::stock_commands();
        commands.extend(plugins.map(|command| command.map_runs(Handler::World)));
        // A local command, so `Registrar::command` can't carry it.
        #[cfg(feature = "feature-gacha")]
        if registry
            .plugins()
            .contains(&open_shen_feature_gacha::PLUGIN.name)
        {
            commands.push(crate::commands::gacha());
        }
        let command_base = commands.clone();
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &self.server_plugins {
            let present = CommandRegistry::new(commands.clone())?;
            commands.extend(crate::plugin::command_defs(plugins, &present));
        }

        let mut commands = CommandRegistry::new(commands)?;
        commands.declare(registry.permissions())?;

        let mut offline_ops = OfflineOpTable::new();
        for (kind, handler) in self.offline_ops {
            if offline_ops.insert(kind, handler).is_some() {
                return Err(BuildError::DuplicateOfflineOp(kind));
            }
        }

        #[cfg(feature = "feature-activity")]
        let activity_kinds =
            ActivityKinds::new(self.activity_kinds).map_err(BuildError::DuplicateActivityKind)?;

        Ok(Built {
            registry,
            commands,
            command_base,
            offline_ops,
            #[cfg(feature = "feature-activity")]
            activity_kinds,
            clock: self.clock,
            #[cfg(feature = "plugins")]
            plugins: self.server_plugins,
        })
    }
}

pub(crate) struct Built {
    pub registry: Registry,
    pub commands: CommandRegistry,
    pub command_base: Vec<CommandDef<Handler>>,
    pub offline_ops: OfflineOpTable,
    #[cfg(feature = "feature-activity")]
    pub activity_kinds: ActivityKinds,
    pub clock: RuntimeClock,
    #[cfg(feature = "plugins")]
    pub plugins: Option<Arc<GamePlugins>>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_ecs::prelude::PLUGIN_API;

    use super::*;

    const LEAF: Plugin = Plugin { name: "test-leaf", api: PLUGIN_API, build: |_| {} };

    const NEEDS_LEAF: Plugin = Plugin {
        name: "test-needs-leaf",
        api: PLUGIN_API,
        build: |r| {
            r.add(LEAF);
        },
    };

    fn registry(builder: GameBuilder) -> Registry {
        builder.assemble().unwrap().registry
    }

    #[test]
    fn the_stock_builder_registers_every_compiled_plugin() {
        let registry = registry(GameBuilder::stock());
        for plugin in CORE.into_iter().chain(stock_plugins()) {
            assert!(registry.plugins().contains(&plugin.name), "{}", plugin.name);
        }
    }

    #[test]
    fn a_left_out_plugin_is_absent_from_the_registry() {
        let builder = GameBuilder::new().add(LEAF).without(LEAF);
        assert!(!registry(builder).plugins().contains(&LEAF.name));
    }

    #[test]
    fn leaving_out_a_plugin_another_depends_on_is_a_build_error() {
        let built = GameBuilder::new().add(NEEDS_LEAF).without(LEAF).build();
        assert!(matches!(
            built,
            Err(BuildError::OmittedButRequired("test-leaf"))
        ));
    }

    #[test]
    fn leaving_out_a_core_plugin_is_a_build_error() {
        let built = GameBuilder::stock()
            .without(open_shen_player_core::PLUGIN)
            .build();
        assert!(matches!(built, Err(BuildError::CoreOmitted("player-core"))));
    }

    #[test]
    fn game_seam_is_registered_after_every_added_plugin() {
        let registry = registry(GameBuilder::stock().add(LEAF));
        assert_eq!(registry.plugins().last(), Some(&crate::seam::PLUGIN.name));
    }

    /// The world and player plugins on core, so no feature plugin's commands go along.
    fn world_plugins() -> Vec<Plugin> {
        vec![
            open_shen_world_ability::PLUGIN,
            open_shen_world_combat::PLUGIN,
            open_shen_world_group::PLUGIN,
            open_shen_world_gadget::PLUGIN,
            open_shen_world_dungeon::PLUGIN,
            #[cfg(feature = "world-play")]
            open_shen_world_play::PLUGIN,
            open_shen_script::PLUGIN,
            open_shen_player_quest::PLUGIN,
            open_shen_player_watcher::PLUGIN,
            open_shen_feature_match::PLUGIN,
        ]
    }

    fn world() -> GameBuilder {
        world_plugins()
            .into_iter()
            .fold(GameBuilder::new(), GameBuilder::add)
    }

    fn names(builder: GameBuilder) -> BTreeSet<String> {
        let commands = builder.assemble().unwrap().commands;
        let trees = commands.trees().commands().iter();

        trees.map(|tree| tree.name().to_owned()).collect()
    }

    /// Leaving `out` and every one of `plugins` that pulls it in out of `build` drops just `goes`.
    fn assert_takes(plugins: &[Plugin], build: fn() -> GameBuilder, out: Plugin, goes: &[&str]) {
        let pulls_in = |plugin: &&Plugin| {
            let mut registrar = Registrar::new();
            registrar.add(**plugin);
            registrar.has(out.name)
        };
        let left_out = plugins
            .iter()
            .filter(pulls_in)
            .fold(build(), |builder, plugin| builder.without(*plugin));

        let with = names(build());
        let without = names(left_out);
        let gone: BTreeSet<&str> = with.difference(&without).map(String::as_str).collect();

        assert_eq!(gone, goes.iter().copied().collect(), "without {}", out.name);
        assert!(
            without.is_subset(&with),
            "without {} adds commands",
            out.name
        );
    }

    #[test]
    fn a_left_out_plugin_takes_exactly_its_commands_with_it() {
        let (play, mp): (&[&str], &[&str]) = match cfg!(feature = "world-play") {
            true => (
                &["gallery", "mpplay", "sceneplay"],
                &["mpplay", "sceneplay"],
            ),
            false => (&[], &[]),
        };
        let combat = ["energy", "hp", "serverbuff", "train"];
        let group = ["dynamicgroup", "group", "randtask", "suite"];
        let gadget = ["kill", "killall", "weather", "worktop"];
        let dungeon = [&["dungeon", "dungeonteam"][..], play].concat();
        let plugins = world_plugins();
        let takes = |out, goes: &[&str]| assert_takes(&plugins, world, out, goes);

        takes(
            open_shen_world_combat::PLUGIN,
            &[&combat[..], &group, &gadget, &dungeon].concat(),
        );
        takes(
            open_shen_world_group::PLUGIN,
            &[&group[..], &gadget, &dungeon].concat(),
        );
        takes(
            open_shen_world_gadget::PLUGIN,
            &[&gadget[..], &dungeon].concat(),
        );
        takes(open_shen_world_dungeon::PLUGIN, &dungeon);
        takes(
            open_shen_player_quest::PLUGIN,
            &["abysswar", "dailytask", "randtask", "talk"],
        );
        takes(open_shen_feature_match::PLUGIN, mp);
        #[cfg(feature = "world-play")]
        takes(open_shen_world_play::PLUGIN, play);
    }

    #[cfg(any(
        feature = "feature-exploration",
        feature = "feature-gacha",
        feature = "feature-gcg",
        feature = "feature-home",
        feature = "feature-widget"
    ))]
    #[test]
    fn a_left_out_feature_plugin_takes_exactly_its_commands_with_it() {
        let plugins = stock_plugins();
        let takes = |out, goes: &[&str]| assert_takes(&plugins, GameBuilder::stock, out, goes);

        #[cfg(feature = "feature-exploration")]
        takes(
            open_shen_feature_exploration::PLUGIN,
            &["areaexplore", "fishing", "grouplink"],
        );
        #[cfg(feature = "feature-gacha")]
        takes(open_shen_feature_gacha::PLUGIN, &["gacha"]);
        #[cfg(feature = "feature-gcg")]
        takes(open_shen_feature_gcg::PLUGIN, &["gcg"]);
        #[cfg(feature = "feature-home")]
        takes(open_shen_feature_home::PLUGIN, &["home"]);
        #[cfg(feature = "feature-home")]
        takes(open_shen_world_home::PLUGIN, &["home"]);
        #[cfg(feature = "feature-widget")]
        takes(open_shen_feature_widget::PLUGIN, &["widget"]);
    }

    #[cfg(feature = "feature-widget")]
    const IGNORE_CD: &str = "Permission: testing.widget.ignore_cd";

    /// The last `help` page a `*` holder gets in `layout`, as plain lines.
    #[cfg(feature = "feature-widget")]
    fn last_help_page(builder: GameBuilder, layout: open_shen_commands::HelpLayout) -> Vec<String> {
        let commands = builder.assemble().unwrap().commands;
        let held = open_shen_types::PermissionSet::all();
        let english = open_shen_i18n::Locale::EnUs;

        // An unpaged list answers any page; a paged one names its last when asked past it.
        let last = match commands.trees().page(&held, layout, u32::MAX, english) {
            Err(open_shen_commands::ErrorKind::NoSuchPage { pages, .. }) => pages,
            _ => 1,
        };

        let page = commands.trees().page(&held, layout, last, english).unwrap();
        open_shen_commands::render::plain(&page)
    }

    #[cfg(feature = "feature-widget")]
    #[test]
    fn help_lists_the_widget_cooldown_node_to_a_star_holder() {
        let lines = last_help_page(
            GameBuilder::stock(),
            open_shen_commands::HelpLayout::Unpaged,
        );

        assert!(lines.contains(&IGNORE_CD.to_owned()), "{lines:?}");
    }

    #[cfg(feature = "feature-widget")]
    #[test]
    fn the_last_chat_help_page_lists_the_widget_cooldown_node() {
        let lines = last_help_page(GameBuilder::stock(), open_shen_commands::HelpLayout::Chat);

        assert!(lines.contains(&IGNORE_CD.to_owned()), "{lines:?}");
    }

    #[cfg(feature = "feature-widget")]
    #[test]
    fn leaving_the_widget_plugin_out_drops_its_declared_node() {
        let builder = GameBuilder::stock().without(open_shen_feature_widget::PLUGIN);
        #[cfg(feature = "script-feature-widget")]
        let builder = builder.without(open_shen_script_feature_widget::PLUGIN);

        let lines = last_help_page(builder, open_shen_commands::HelpLayout::Unpaged);

        assert!(!lines.contains(&IGNORE_CD.to_owned()), "{lines:?}");
    }

    #[test]
    fn a_duplicate_command_name_is_a_build_error() {
        const SECOND_GIVE: Plugin = Plugin {
            name: "test-second-give",
            api: PLUGIN_API,
            build: |r| {
                let refuse: open_shen_ecs::prelude::WorldExec =
                    |_, _, _| Err(open_shen_commands::Failure::internal("Not run."));
                let give = open_shen_commands::command("give", "command.give")
                    .target(open_shen_commands::TargetRule::Online)
                    .then(open_shen_commands::player().runs(refuse));
                r.command(give);
            },
        };

        let built = GameBuilder::new().add(SECOND_GIVE).build();

        let duplicate = open_shen_commands::RegistryError::Duplicate("give".into());
        assert!(matches!(
            built,
            Err(BuildError::Command(CommandError::Tree(error))) if error == duplicate
        ));
    }

    #[test]
    fn a_plugin_declaring_a_malformed_node_is_a_build_error_naming_it() {
        const BAD_NODE: Plugin = Plugin {
            name: "test-bad-node",
            api: PLUGIN_API,
            build: |r| r.permission("not a node"),
        };

        let built = GameBuilder::new().add(BAD_NODE).build();
        assert!(matches!(
            built,
            Err(BuildError::Command(CommandError::UnparsedDeclaredNode {
                plugin: "test-bad-node",
                node: "not a node",
                ..
            }))
        ));
    }

    #[test]
    fn a_second_handler_for_one_offline_op_kind_is_a_build_error() {
        let built = GameBuilder::stock()
            .offline_op(OfflineOpKind::GrantItems, offline::grant_items)
            .build();
        assert!(matches!(
            built,
            Err(BuildError::DuplicateOfflineOp(OfflineOpKind::GrantItems))
        ));
    }

    #[test]
    fn the_stock_builder_handles_grants_audit_verdicts_charge_backs_and_renames() {
        let table = GameBuilder::stock().assemble().unwrap().offline_ops;
        let kinds = [
            OfflineOpKind::GrantItems,
            OfflineOpKind::AuditResult,
            OfflineOpKind::ChargeBack,
            OfflineOpKind::AvatarRenameAuditResult,
            OfflineOpKind::ResetAvatarRename,
        ];
        for kind in kinds {
            assert!(table.contains_key(&kind), "{kind:?}");
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn an_activity_kind_registered_twice_is_a_build_error() {
        use open_shen_resources::NewActivityType;

        let dig = ActivityKind::base(NewActivityType::Dig);
        let built = GameBuilder::new()
            .activity_kind(dig)
            .activity_kind(dig)
            .build();
        assert!(matches!(
            built,
            Err(BuildError::DuplicateActivityKind(NewActivityType::Dig))
        ));
    }

    #[test]
    fn the_command_reference_page_matches_the_registry() {
        const BLESS_ENV: &str = "OPEN_SHEN_BLESS_COMMANDS";
        const REGENERATE: &str = "OPEN_SHEN_BLESS_COMMANDS=1 cargo test -p open-shen -p open-shen-game command_reference";
        // The game features the root crate's `full` turns on, no more: keep in sync with it.
        const FULL: bool = cfg!(all(
            feature = "player-quest",
            feature = "feature-achievement",
            feature = "feature-activity",
            feature = "feature-craft",
            feature = "feature-exploration",
            feature = "feature-gacha",
            feature = "feature-gcg",
            feature = "feature-home",
            feature = "feature-mail",
            feature = "feature-match",
            feature = "feature-role-combat",
            feature = "feature-shop",
            feature = "feature-social",
            feature = "feature-tower",
            feature = "feature-ugc",
            feature = "feature-widget",
            feature = "world-home",
            feature = "world-play",
            feature = "script-feature-activity",
            feature = "script-feature-exploration",
            feature = "script-feature-ugc",
            feature = "script-feature-widget",
            feature = "script-player-quest",
            feature = "script-world-ability",
            feature = "script-world-dungeon",
            feature = "script-world-gadget",
            feature = "script-world-home",
            feature = "script-world-play",
            feature = "plugins",
            not(feature = "feature-reunion")
        ));

        let bless = std::env::var(BLESS_ENV).is_ok_and(|value| value == "1");
        if !FULL {
            assert!(
                !bless,
                "this build lacks the page's features; bless it with {REGENERATE}"
            );
            return;
        }

        let commands = GameBuilder::stock().assemble().unwrap().commands;
        let page = commands.trees().reference(REGENERATE);
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/wiki/COMMANDS.md");

        if bless {
            std::fs::write(&path, page)
                .unwrap_or_else(|error| panic!("writing {}: {error}", path.display()));
            return;
        }

        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            on_disk == page,
            "{} is out of date; regenerate it with {REGENERATE}",
            path.display()
        );
    }
}
