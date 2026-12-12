use crate::commands::{
    self, ArgKind, ArgSpec, CommandCall, CommandOutput, CommandReply, CommandSpec, StyledLine,
    StyledSpan, TextStyle,
};
use crate::events::{Replacement, Verdict};
use crate::game::{AdminOp, AnnounceOp, TeleportDest, TeleportOp};
use crate::types::{CommandStatus, ItemCount, Vec3};

impl CommandSpec {
    /// A command at `path`, its literal words split on whitespace: `"motd set"`.
    pub fn new(path: &str) -> Self {
        Self {
            path: path.split_whitespace().map(str::to_string).collect(),
            summary: String::new(),
            args: Vec::new(),
            targets_player: false,
        }
    }

    pub fn summary(mut self, summary: &str) -> Self {
        self.summary = summary.to_string();
        self
    }

    pub fn arg(self, name: &str, kind: ArgKind) -> Self {
        self.push_arg(name, kind, false)
    }

    pub fn optional_arg(self, name: &str, kind: ArgKind) -> Self {
        self.push_arg(name, kind, true)
    }

    pub fn targets_player(mut self) -> Self {
        self.targets_player = true;
        self
    }

    fn push_arg(mut self, name: &str, kind: ArgKind, optional: bool) -> Self {
        self.args
            .push(ArgSpec { name: name.to_string(), kind, optional });
        self
    }
}

impl CommandOutput {
    pub fn plain(status: CommandStatus, text: &str) -> Self {
        let span = StyledSpan { text: text.to_string(), style: TextStyle::Plain };
        Self {
            status,
            lines: vec![StyledLine { spans: vec![span] }],
        }
    }
}

impl CommandReply {
    pub fn line(text: &str) -> Self {
        Self::Output(CommandOutput::plain(CommandStatus::Success, text))
    }

    pub fn error(text: &str) -> Self {
        Self::Output(CommandOutput::plain(CommandStatus::Error, text))
    }

    /// Answers `call` with `output` once it resolves, through `commands::reply`.
    pub fn later(
        call: &CommandCall,
        output: impl Future<Output = CommandOutput> + 'static,
    ) -> Self {
        let call = call.id;
        crate::spawn(async move {
            let _ = commands::reply(call, &output.await);
        });

        Self::Pending
    }
}

impl Verdict {
    pub fn deny(reason: &str) -> Self {
        Self::Deny(reason.to_string())
    }

    pub fn replace_text(text: String) -> Self {
        Self::Replace(Replacement::Text(text))
    }
}

impl AdminOp {
    pub fn grant_item(item: u32, count: u32) -> Self {
        Self::GrantItems(vec![ItemCount { item, count }])
    }

    /// A `scene_id` of 0 stays in the player's current scene.
    pub fn teleport_to(scene_id: u32, pos: Vec3) -> Self {
        Self::Teleport(TeleportOp { scene_id, dest: TeleportDest::Position(pos) })
    }

    pub fn announce(text: &str, seconds: u32) -> Self {
        Self::Announce(AnnounceOp { text: text.to_string(), seconds })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_spec_splits_its_path_into_literal_words() {
        let spec = CommandSpec::new("  motd   set ");

        assert_eq!(spec.path, ["motd", "set"]);
    }

    #[test]
    fn the_changelog_names_the_wit_package_version() {
        let world = include_str!("../wit/plugin.wit");
        let changelog = include_str!("../wit/CHANGELOG.md");
        let version = world
            .lines()
            .find_map(|line| line.strip_prefix("package open-shen:plugin@"))
            .and_then(|rest| rest.strip_suffix(';'))
            .expect("plugin.wit declares the package");

        assert!(changelog.contains(&format!("\n## {version}\n")));
    }
}
