use open_shen_proto::MessageKind;

use crate::wit::commands::CommandSpec;
use crate::wit::events::{CheckKind, EventKind, Mode};
use crate::wit::packets::Direction;

/// What a plugin's service instance registered in `init`.
///
/// It holds for every instance in the process.
#[derive(Clone, Debug, Default)]
pub struct Registrations {
    events: Vec<(EventKind, Mode)>,
    checks: Vec<CheckKind>,
    commands: Vec<CommandSpec>,
    packets: Vec<PacketHook>,
    /// `http.route` prefixes, without their slashes; an empty one takes every path.
    routes: Vec<String>,
    /// `ScriptLib` names from `script.define`.
    scripts: Vec<String>,
}

/// One `packets.subscribe`: a base message kind in one direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketHook {
    pub kind: MessageKind,
    pub direction: Direction,
}

impl Registrations {
    pub fn event_mode(&self, kind: EventKind) -> Option<Mode> {
        self.events
            .iter()
            .find(|(subscribed, _)| *subscribed == kind)
            .map(|(_, mode)| *mode)
    }

    pub fn answers_check(&self, kind: CheckKind) -> bool {
        self.checks.contains(&kind)
    }

    pub fn commands(&self) -> &[CommandSpec] {
        &self.commands
    }

    pub fn packet_hooks(&self) -> &[PacketHook] {
        &self.packets
    }

    pub fn routes(&self) -> &[String] {
        &self.routes
    }

    pub fn scripts(&self) -> &[String] {
        &self.scripts
    }

    /// Whether a route covers `path`, a request's path below `/plugins/<id>`.
    pub fn serves(&self, path: &str) -> bool {
        let path = path.trim_start_matches('/');
        self.routes.iter().any(|prefix| {
            prefix.is_empty()
                || path
                    .strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    /// A second subscription to a kind replaces the first's mode.
    pub(crate) fn subscribe(&mut self, kind: EventKind, mode: Mode) {
        self.events.retain(|(subscribed, _)| *subscribed != kind);
        self.events.push((kind, mode));
    }

    pub(crate) fn subscribe_check(&mut self, kind: CheckKind) {
        if !self.checks.contains(&kind) {
            self.checks.push(kind);
        }
    }

    pub(crate) fn register_command(&mut self, spec: CommandSpec) {
        self.commands.push(spec);
    }

    pub(crate) fn subscribe_packet(&mut self, hook: PacketHook) {
        if !self.packets.contains(&hook) {
            self.packets.push(hook);
        }
    }

    pub(crate) fn add_route(&mut self, prefix: String) {
        if !self.routes.contains(&prefix) {
            self.routes.push(prefix);
        }
    }

    pub(crate) fn define_script(&mut self, name: String) {
        if !self.scripts.contains(&name) {
            self.scripts.push(name);
        }
    }
}

/// `event.<service>.<domain>.<name>`, the capability a subscription needs.
pub(crate) fn event_node(kind: EventKind) -> &'static str {
    match kind {
        EventKind::PlayerLoggedIn => "event.game.player.logged_in",
        EventKind::PlayerFirstLogin => "event.game.player.first_login",
        EventKind::PlayerLeaving => "event.game.player.leaving",
        EventKind::PlayerJoinedWorld => "event.game.player.joined_world",
        EventKind::PlayerLeftWorld => "event.game.player.left_world",
        EventKind::PlayerLevelUp => "event.game.player.level_up",
        EventKind::PlayerPropChanged => "event.game.player.prop_changed",
        EventKind::PlayerOpenStateChanged => "event.game.player.open_state_changed",
        EventKind::PlayerProfileChanged => "event.game.player.profile_changed",
        EventKind::PlayerSaved => "event.game.player.saved",
        EventKind::SceneEntered => "event.game.scene.entered",
        EventKind::SceneLeft => "event.game.scene.left",
        EventKind::SceneEnterDone => "event.game.scene.enter_done",
        EventKind::SceneTransferFinished => "event.game.scene.transfer_finished",
        EventKind::EntitySpawned => "event.game.entity.spawned",
        EventKind::EntityDespawned => "event.game.entity.despawned",
        EventKind::EntityDied => "event.game.entity.died",
        EventKind::MonsterDied => "event.game.monster.died",
        EventKind::GadgetDied => "event.game.gadget.died",
        EventKind::AvatarDied => "event.game.avatar.died",
        EventKind::EntityDamaged => "event.game.entity.damaged",
        EventKind::AvatarHpChanged => "event.game.avatar.hp_changed",
        EventKind::GadgetStateChanged => "event.game.gadget.state_changed",
        EventKind::GroupTriggerFired => "event.game.group.trigger_fired",
        EventKind::QuestStateChanged => "event.game.quest.state_changed",
        EventKind::QuestParentStateChanged => "event.game.quest.parent_state_changed",
        EventKind::ItemObtained => "event.game.item.obtained",
        EventKind::ItemLost => "event.game.item.lost",
        EventKind::ItemUsed => "event.game.item.used",
        EventKind::AvatarObtained => "event.game.avatar.obtained",
        EventKind::AvatarLevelUp => "event.game.avatar.level_up",
        EventKind::AvatarCurrentChanged => "event.game.avatar.current_changed",
        EventKind::TeamChanged => "event.game.team.changed",
        EventKind::DungeonStarted => "event.game.dungeon.started",
        EventKind::DungeonLeft => "event.game.dungeon.left",
        EventKind::DungeonSettled => "event.game.dungeon.settled",
        EventKind::GachaPulled => "event.game.gacha.pulled",
        EventKind::MailClaimed => "event.game.mail.claimed",
        EventKind::ChatSent => "event.game.chat.sent",
        EventKind::CommandExecuted => "event.game.command.executed",
        EventKind::WorldStarted => "event.game.world.started",
        EventKind::WorldStopped => "event.game.world.stopped",
        EventKind::ServerStopping => "event.game.server.stopping",
        EventKind::SessionOpened => "event.gate.session.opened",
        EventKind::SessionVersionDetected => "event.gate.session.version_detected",
        EventKind::SessionLoggedIn => "event.gate.session.logged_in",
        EventKind::SessionClosed => "event.gate.session.closed",
        EventKind::AccountRegistered => "event.sdk.account.registered",
        EventKind::NodeServerChanged => "event.node.node.server_changed",
        EventKind::NodePlayerOnline => "event.node.node.player_online",
        EventKind::NodePlayerOffline => "event.node.node.player_offline",
        EventKind::SocialFriendRequested => "event.multi.social.friend_requested",
        EventKind::MatchMatched => "event.multi.match.matched",
    }
}

/// `check.<service>.<domain>.<name>`, the capability answering a check needs.
pub(crate) fn check_node(kind: CheckKind) -> &'static str {
    match kind {
        CheckKind::SceneEnter => "check.game.scene.enter",
        CheckKind::GachaPull => "check.game.gacha.pull",
        CheckKind::ChatSend => "check.game.chat.send",
        CheckKind::CommandRun => "check.game.command.run",
        CheckKind::SessionToken => "check.gate.session.token",
        CheckKind::AccountLogin => "check.sdk.account.login",
        CheckKind::AccountRegister => "check.sdk.account.register",
        CheckKind::RegionList => "check.dispatch.region.list",
        CheckKind::RegionCurrent => "check.dispatch.region.current",
        CheckKind::MailSend => "check.multi.mail.send",
    }
}
