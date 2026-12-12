//! Vetoes a logic crate asks before an action, answered by whatever the game installs.

use open_shen_types::{SceneId, Uid, Vec3};

use crate::prelude::*;

/// An action about to happen, asked at its decision point.
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    SceneEnter(SceneEnter),
    ChatSend(ChatLine),
    GachaPull(GachaPull),
}

/// A transfer inside this world, asked before it moves anything.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneEnter {
    pub uid: Uid,
    pub from: SceneId,
    pub to: SceneId,
    pub pos: Vec3,
    /// The client's `EnterReason` code.
    pub reason: u32,
}

/// A trimmed text line, asked before it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    pub uid: Uid,
    pub channel: ChatChannel,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatChannel {
    Private(Uid),
    /// The co-op world's chat.
    World,
}

/// A wish, asked before its cost is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaPull {
    pub uid: Uid,
    pub schedule_id: u32,
    pub gacha_type: u32,
    pub times: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// The reason, as the refusing side gave it.
    Deny(String),
    /// The text to send instead: only `ChatSend` takes one.
    Replace(String),
}

/// The game's answer to every check, allowing everything until the game installs its own.
#[derive(Resource, Clone, Copy)]
pub struct Checks {
    pub ask: fn(&mut World, &Check) -> Verdict,
}

impl Default for Checks {
    fn default() -> Self {
        Self { ask: allow }
    }
}

/// A world without `Checks` allows everything.
pub fn ask(world: &mut World, check: &Check) -> Verdict {
    let checks = world.get_resource::<Checks>().copied().unwrap_or_default();

    (checks.ask)(world, check)
}

fn allow(_: &mut World, _: &Check) -> Verdict {
    Verdict::Allow
}

#[cfg(test)]
mod tests {
    use super::*;

    const UID: Uid = Uid(10_001);

    fn wish() -> Check {
        Check::GachaPull(GachaPull {
            uid: UID,
            schedule_id: 1,
            gacha_type: 301,
            times: 10,
        })
    }

    fn deny_wishes(_: &mut World, check: &Check) -> Verdict {
        match check {
            Check::GachaPull(_) => Verdict::Deny("closed".into()),
            _ => Verdict::Allow,
        }
    }

    #[test]
    fn a_world_without_checks_allows_everything() {
        assert_eq!(ask(&mut World::new(), &wish()), Verdict::Allow);
    }

    #[test]
    fn the_default_checks_allow_everything() {
        let mut world = World::new();
        world.init_resource::<Checks>();

        assert_eq!(ask(&mut world, &wish()), Verdict::Allow);
    }

    #[test]
    fn the_installed_function_answers() {
        let mut world = World::new();
        world.insert_resource(Checks { ask: deny_wishes });

        assert_eq!(ask(&mut world, &wish()), Verdict::Deny("closed".into()));
    }
}
