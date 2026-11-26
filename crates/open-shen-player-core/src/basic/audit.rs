use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AuditState as AuditStateMessage, ContentAuditInfo, PlayerNicknameAuditDataNotify,
    PlayerSignatureAuditDataNotify, Retcode,
};
use open_shen_types::{Uid, UnixMillis};
use tracing::debug;

use super::profile::{self, NameLimits, Profile};
use crate::intent::SubmitAudit;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuditKind {
    Nickname,
    Signature,
}

/// The client's `AuditState`: 0, 1, 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuditState {
    #[default]
    None,
    Waiting,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentAudit {
    pub content: String,
    pub submit_time: UnixMillis,
    pub submit_count: u32,
    pub state: AuditState,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentAudits {
    pub nickname: ContentAudit,
    pub signature: ContentAudit,
    /// Calendar month (year * 12 + month) the submit counts belong to.
    pub month: u32,
}

/// From `[game.audit]`; `enabled` is true when its `url` is set.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct AuditRules {
    pub enabled: bool,
    pub nickname_monthly_limit: u32,
    pub signature_monthly_limit: u32,
    pub auto_pass: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuditOutcome {
    Applied,
    Rejected,
    NotWaiting,
    Mismatch,
}

/// The born screen's nickname check, sent by the game when an audit service is configured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BornAudit {
    pub uid: Uid,
    pub nickname: String,
}

/// The word filter's "unchecked" action; the official handler lets it through.
const ACTION_UNCHECKED: u32 = 4;

impl Default for AuditRules {
    fn default() -> Self {
        Self {
            enabled: false,
            nickname_monthly_limit: 5,
            signature_monthly_limit: 5,
            auto_pass: Duration::from_secs(72 * 3600),
        }
    }
}

impl AuditRules {
    fn monthly_limit(&self, kind: AuditKind) -> u32 {
        match kind {
            AuditKind::Nickname => self.nickname_monthly_limit,
            AuditKind::Signature => self.signature_monthly_limit,
        }
    }
}

impl ContentAudits {
    pub fn get(&self, kind: AuditKind) -> &ContentAudit {
        match kind {
            AuditKind::Nickname => &self.nickname,
            AuditKind::Signature => &self.signature,
        }
    }

    fn get_mut(&mut self, kind: AuditKind) -> &mut ContentAudit {
        match kind {
            AuditKind::Nickname => &mut self.nickname,
            AuditKind::Signature => &mut self.signature,
        }
    }
}

impl AuditState {
    pub(crate) const fn number(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Waiting => 1,
            Self::Failed => 2,
        }
    }

    pub(crate) const fn from_number(number: u32) -> Self {
        match number {
            1 => Self::Waiting,
            2 => Self::Failed,
            _ => Self::None,
        }
    }
}

/// Checks length and control characters, then sets the text, or with an audit on parks it.
pub fn submit(
    world: &mut World,
    player: Entity,
    kind: AuditKind,
    text: &str,
    now: UnixMillis,
) -> Result<(), Retcode> {
    check(world, kind, text)?;
    let text = text.trim();
    let rules = world.resource::<AuditRules>().clone();
    if !rules.enabled {
        drop_pending(world, player, kind);
        profile::set_text(world, player, kind, text);
        return Ok(());
    }
    let current = current_text(world, player, kind);
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let mut audits = world
        .get_mut::<ContentAudits>(player)
        .ok_or(Retcode::FAIL)?;
    let audit = audits.get_mut(kind);
    let unchanged = match audit.state {
        AuditState::Waiting => audit.content == text,
        AuditState::None | AuditState::Failed => current == text,
    };
    if unchanged {
        return Err(match kind {
            AuditKind::Nickname => Retcode::NICKNAME_NOT_CHANGED,
            AuditKind::Signature => Retcode::SIGNATURE_NOT_CHANGED,
        });
    }
    if audit.submit_count >= rules.monthly_limit(kind) {
        return Err(match kind {
            AuditKind::Nickname => Retcode::NICKNAME_MONTHLY_LIMIT,
            AuditKind::Signature => Retcode::SIGNATURE_MONTHLY_LIMIT,
        });
    }
    *audit = ContentAudit {
        content: text.to_owned(),
        submit_time: now,
        submit_count: audit.submit_count + 1,
        state: AuditState::Waiting,
    };
    request(
        world,
        SubmitAudit {
            uid,
            kind,
            content: text.to_owned(),
            auto_pass_at: now.saturating_add(rules.auto_pass),
        },
    );
    send_audit_data(world, player, kind);
    Ok(())
}

/// A verdict for `content`; ignored unless that exact text is `Waiting`.
pub fn on_result(
    world: &mut World,
    player: Entity,
    kind: AuditKind,
    content: &str,
    pass: bool,
) -> AuditOutcome {
    let Some(mut audits) = world.get_mut::<ContentAudits>(player) else {
        return AuditOutcome::NotWaiting;
    };
    let audit = audits.get_mut(kind);
    if audit.state != AuditState::Waiting {
        return AuditOutcome::NotWaiting;
    }
    if audit.content != content {
        return AuditOutcome::Mismatch;
    }
    let outcome = if pass {
        audit.content.clear();
        audit.state = AuditState::None;
        profile::set_text(world, player, kind, content);
        AuditOutcome::Applied
    } else {
        audit.state = AuditState::Failed;
        AuditOutcome::Rejected
    };
    send_audit_data(world, player, kind);
    outcome
}

/// Passes every `Waiting` audit submitted at least `auto_pass` ago; nothing with the audit off.
pub fn auto_pass(world: &mut World, player: Entity, now: UnixMillis) {
    let rules = world.resource::<AuditRules>();
    if !rules.enabled {
        return;
    }
    let wait = rules.auto_pass;
    for kind in [AuditKind::Nickname, AuditKind::Signature] {
        let Some(audits) = world.get::<ContentAudits>(player) else {
            return;
        };
        let audit = audits.get(kind);
        if audit.state == AuditState::Waiting && audit.submit_time.saturating_add(wait) <= now {
            let content = audit.content.clone();
            on_result(world, player, kind, &content, true);
        }
    }
}

/// The born nickname call the login defers; `None` when no audit service is configured.
pub fn born_audit(world: &World, player: Entity, nickname: &str) -> Option<BornAudit> {
    if !world.resource::<AuditRules>().enabled {
        return None;
    }
    Some(BornAudit {
        uid: world.get::<PlayerUid>(player)?.0,
        nickname: nickname.to_owned(),
    })
}

/// The reply's word filter action; `None` (failed or timed out) passes as unchecked.
pub fn born_verdict(action: Option<u32>) -> Result<(), Retcode> {
    match action {
        Some(0) => Ok(()),
        Some(ACTION_UNCHECKED) | None => {
            debug!("born nickname passed unchecked (word filter action {action:?})");
            Ok(())
        }
        Some(_) => Err(Retcode::NICKNAME_WORD_ILLEGAL),
    }
}
/// Zeroes both submit counts in a later calendar month; an earlier one (a rewind) changes nothing.
/// Zeroes both submit counts when `month` is a later calendar month; an earlier one keeps all.
pub(crate) fn monthly_refresh(world: &mut World, player: Entity, month: u32) {
    let Some(mut audits) = world.get_mut::<ContentAudits>(player) else {
        return;
    };
    if month <= audits.month {
        return;
    }
    audits.month = month;
    audits.nickname.submit_count = 0;
    audits.signature.submit_count = 0;
    send_audit_data(world, player, AuditKind::Nickname);
    send_audit_data(world, player, AuditKind::Signature);
}

pub(crate) fn audit_info(world: &World, player: Entity, kind: AuditKind) -> ContentAuditInfo {
    let rules = world.resource::<AuditRules>();
    let audit = world
        .get::<ContentAudits>(player)
        .map(|audits| audits.get(kind).clone())
        .unwrap_or_default();
    ContentAuditInfo {
        is_open: rules.enabled,
        content: audit.content,
        submit_count: audit.submit_count,
        audit_state: AuditStateMessage(audit.state.number() as i32),
        submit_limit: rules.monthly_limit(kind),
        ..Default::default()
    }
}

pub(crate) fn send_audit_data(world: &mut World, player: Entity, kind: AuditKind) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let info = Some(audit_info(world, player, kind));
    let to = Recipient::Player(uid);
    match kind {
        AuditKind::Nickname => send(
            world,
            to,
            PlayerNicknameAuditDataNotify {
                info,
                ..Default::default()
            },
        ),
        AuditKind::Signature => send(
            world,
            to,
            PlayerSignatureAuditDataNotify {
                info,
                ..Default::default()
            },
        ),
    }
}

fn check(world: &World, kind: AuditKind, text: &str) -> Result<(), Retcode> {
    let checked = match kind {
        AuditKind::Nickname => profile::check_nickname(text, *world.resource::<NameLimits>()),
        AuditKind::Signature => profile::check_signature(text),
    };
    checked.map_err(|error| error.retcode())
}

/// A verdict arriving after a direct set would overwrite the newer text.
fn drop_pending(world: &mut World, player: Entity, kind: AuditKind) {
    let Some(mut audits) = world.get_mut::<ContentAudits>(player) else {
        return;
    };
    let audit = audits.get_mut(kind);
    if audit.state != AuditState::None {
        audit.content.clear();
        audit.state = AuditState::None;
    }
}

fn current_text(world: &World, player: Entity, kind: AuditKind) -> String {
    let profile = world.get::<Profile>(player).cloned().unwrap_or_default();
    match kind {
        AuditKind::Nickname => profile.nickname,
        AuditKind::Signature => profile.signature,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::{MessageKind, Packet};

    use super::*;
    use crate::basic::testing::{Harness, NOW, UID};

    const HOUR: Duration = Duration::from_secs(3600);

    fn audited() -> Harness {
        let mut harness = Harness::spawned();
        harness.world.resource_mut::<AuditRules>().enabled = true;
        set_name(&mut harness, "Aether");
        harness
    }

    fn set_name(harness: &mut Harness, name: &str) {
        let player = harness.player;
        harness.world.get_mut::<Profile>(player).unwrap().nickname = name.to_owned();
    }

    fn nickname(harness: &Harness) -> String {
        harness
            .world
            .get::<Profile>(harness.player)
            .unwrap()
            .nickname
            .clone()
    }

    fn audit(harness: &Harness) -> ContentAudit {
        let audits = harness.world.get::<ContentAudits>(harness.player).unwrap();
        audits.nickname.clone()
    }

    fn kinds(packets: &[Packet]) -> Vec<MessageKind> {
        packets.iter().map(Packet::kind).collect()
    }

    fn submitted(harness: &mut Harness) -> Vec<SubmitAudit> {
        harness.submitted()
    }

    #[test]
    fn with_no_audit_service_a_nickname_is_set_at_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let result = submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            " Lumine\t",
            NOW,
        );
        assert_eq!(result, Ok(()));
        assert_eq!(nickname(&harness), "Lumine");
        assert_eq!(audit(&harness), ContentAudit::default());
        assert_eq!(
            harness.world.get::<PlayerCard>(player).unwrap().0.nickname,
            "Lumine"
        );
        assert!(submitted(&mut harness).is_empty());
        assert_eq!(kinds(&harness.sent()), [MessageKind::PlayerNicknameNotify]);

        submit(
            &mut harness.world,
            player,
            AuditKind::Signature,
            "  Hi  ",
            NOW,
        )
        .unwrap();
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert_eq!(profile.signature, "Hi");
    }

    #[test]
    fn with_an_audit_service_a_nickname_waits_and_pushes_submit_audit() {
        let mut harness = audited();
        let player = harness.player;
        let result = submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            " Lumine ",
            NOW,
        );
        assert_eq!(result, Ok(()));
        assert_eq!(nickname(&harness), "Aether");
        assert_eq!(
            audit(&harness),
            ContentAudit {
                content: "Lumine".to_owned(),
                submit_time: NOW,
                submit_count: 1,
                state: AuditState::Waiting,
            }
        );
        assert_eq!(
            submitted(&mut harness),
            [SubmitAudit {
                uid: UID,
                kind: AuditKind::Nickname,
                content: "Lumine".to_owned(),
                auto_pass_at: NOW.saturating_add(72 * HOUR),
            }]
        );
        assert_eq!(
            kinds(&harness.sent()),
            [MessageKind::PlayerNicknameAuditDataNotify]
        );
    }

    #[test]
    fn an_unchanged_nickname_is_refused_with_nickname_not_changed() {
        let mut harness = audited();
        let player = harness.player;
        let unchanged = submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Aether",
            NOW,
        );
        assert_eq!(unchanged, Err(Retcode::NICKNAME_NOT_CHANGED));

        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        let pending = submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        );
        assert_eq!(pending, Err(Retcode::NICKNAME_NOT_CHANGED));
        assert_eq!(audit(&harness).submit_count, 1);
    }

    #[test]
    fn the_monthly_limit_refuses_with_nickname_monthly_limit() {
        let mut harness = audited();
        let player = harness.player;
        for name in ["A1", "A2", "A3", "A4", "A5"] {
            submit(&mut harness.world, player, AuditKind::Nickname, name, NOW).unwrap();
        }
        let sixth = submit(&mut harness.world, player, AuditKind::Nickname, "A6", NOW);
        assert_eq!(sixth, Err(Retcode::NICKNAME_MONTHLY_LIMIT));
        assert_eq!(audit(&harness).content, "A5");
    }

    #[test]
    fn a_passing_verdict_sets_the_nickname_and_clears_the_audit() {
        let mut harness = audited();
        let player = harness.player;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        harness.sent();

        let outcome = on_result(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            true,
        );
        assert_eq!(outcome, AuditOutcome::Applied);
        assert_eq!(nickname(&harness), "Lumine");
        assert_eq!(audit(&harness).state, AuditState::None);
        assert_eq!(audit(&harness).submit_count, 1);
        assert_eq!(
            kinds(&harness.sent()),
            [
                MessageKind::PlayerNicknameNotify,
                MessageKind::PlayerNicknameAuditDataNotify
            ]
        );
    }

    #[test]
    fn a_failing_verdict_keeps_the_old_text_and_marks_failed() {
        let mut harness = audited();
        let player = harness.player;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        harness.sent();

        let outcome = on_result(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            false,
        );
        assert_eq!(outcome, AuditOutcome::Rejected);
        assert_eq!(nickname(&harness), "Aether");
        assert_eq!(audit(&harness).state, AuditState::Failed);
        assert_eq!(
            kinds(&harness.sent()),
            [MessageKind::PlayerNicknameAuditDataNotify]
        );
    }

    #[test]
    fn a_verdict_for_other_text_is_ignored() {
        let mut harness = audited();
        let player = harness.player;
        let idle = on_result(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            true,
        );
        assert_eq!(idle, AuditOutcome::NotWaiting);

        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        let other = on_result(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Paimon",
            true,
        );
        assert_eq!(other, AuditOutcome::Mismatch);
        assert_eq!(nickname(&harness), "Aether");
        assert_eq!(audit(&harness).state, AuditState::Waiting);
    }

    #[test]
    fn a_waiting_audit_auto_passes_after_the_configured_hours() {
        let mut harness = audited();
        let player = harness.player;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();

        auto_pass(&mut harness.world, player, NOW.saturating_add(71 * HOUR));
        assert_eq!(nickname(&harness), "Aether");
        auto_pass(&mut harness.world, player, NOW.saturating_add(72 * HOUR));
        assert_eq!(nickname(&harness), "Lumine");
        assert_eq!(audit(&harness).state, AuditState::None);
    }

    #[test]
    fn a_text_set_with_the_audit_off_drops_a_pending_audit() {
        let mut harness = audited();
        let player = harness.player;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        harness.world.resource_mut::<AuditRules>().enabled = false;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Paimon",
            NOW,
        )
        .unwrap();
        assert_eq!(audit(&harness).state, AuditState::None);
        assert_eq!(audit(&harness).content, "");

        let late = on_result(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            true,
        );
        assert_eq!(late, AuditOutcome::NotWaiting);
        assert_eq!(nickname(&harness), "Paimon");
    }

    #[test]
    fn nothing_auto_passes_with_the_audit_off() {
        let mut harness = audited();
        let player = harness.player;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        harness.world.resource_mut::<AuditRules>().enabled = false;
        auto_pass(&mut harness.world, player, NOW.saturating_add(72 * HOUR));
        assert_eq!(nickname(&harness), "Aether");
        assert_eq!(audit(&harness).state, AuditState::Waiting);
    }

    #[test]
    fn submit_counts_reset_in_a_new_month() {
        let mut harness = audited();
        let player = harness.player;
        submit(
            &mut harness.world,
            player,
            AuditKind::Nickname,
            "Lumine",
            NOW,
        )
        .unwrap();
        submit(&mut harness.world, player, AuditKind::Signature, "Hi", NOW).unwrap();
        let month = harness.world.get::<ContentAudits>(player).unwrap().month;
        assert_eq!(month, 2026 * 12 + 11);

        monthly_refresh(&mut harness.world, player, month);
        assert_eq!(audit(&harness).submit_count, 1);
        monthly_refresh(&mut harness.world, player, month - 1);
        assert_eq!(audit(&harness).submit_count, 1);
        monthly_refresh(&mut harness.world, player, month + 1);
        let audits = harness.world.get::<ContentAudits>(player).unwrap();
        assert_eq!(audits.nickname.submit_count, 0);
        assert_eq!(audits.signature.submit_count, 0);
        assert_eq!(audits.nickname.state, AuditState::Waiting);
        assert_eq!(audits.month, month + 1);
    }

    #[test]
    fn a_rewind_to_an_earlier_month_keeps_the_later_month_and_its_counts() {
        let mut harness = audited();
        let player = harness.player;
        submit(&mut harness.world, player, AuditKind::Signature, "Hi", NOW).unwrap();
        let month = harness.world.get::<ContentAudits>(player).unwrap().month;
        monthly_refresh(&mut harness.world, player, month + 1);
        submit(&mut harness.world, player, AuditKind::Signature, "Yo", NOW).unwrap();

        monthly_refresh(&mut harness.world, player, month);
        monthly_refresh(&mut harness.world, player, month + 1);

        let audits = harness.world.get::<ContentAudits>(player).unwrap();
        assert_eq!(audits.month, month + 1);
        assert_eq!(audits.signature.submit_count, 1);
    }

    #[test]
    fn a_long_nickname_is_refused_before_any_audit() {
        let mut harness = audited();
        let player = harness.player;
        let long = "x".repeat(15);
        let result = submit(&mut harness.world, player, AuditKind::Nickname, &long, NOW);
        assert_eq!(result, Err(Retcode::NICKNAME_TOO_LONG));
        assert_eq!(audit(&harness), ContentAudit::default());
        assert!(submitted(&mut harness).is_empty());

        harness.world.resource_mut::<AuditRules>().enabled = false;
        let result = submit(&mut harness.world, player, AuditKind::Nickname, &long, NOW);
        assert_eq!(result, Err(Retcode::NICKNAME_TOO_LONG));
        assert_eq!(nickname(&harness), "Aether");
    }

    #[test]
    fn born_audit_is_none_without_an_audit_service() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert_eq!(born_audit(&harness.world, player, "Lumine"), None);
        harness.world.resource_mut::<AuditRules>().enabled = true;
        assert_eq!(
            born_audit(&harness.world, player, "Lumine"),
            Some(BornAudit {
                uid: UID,
                nickname: "Lumine".to_owned(),
            })
        );
    }

    #[test]
    fn born_verdict_passes_actions_zero_and_four_and_refuses_the_rest_as_word_illegal() {
        assert_eq!(born_verdict(Some(0)), Ok(()));
        assert_eq!(born_verdict(Some(4)), Ok(()));
        for action in [1, 2, 3, 5] {
            assert_eq!(
                born_verdict(Some(action)),
                Err(Retcode::NICKNAME_WORD_ILLEGAL)
            );
        }
    }

    #[test]
    fn a_failed_born_audit_call_passes_as_unchecked() {
        assert_eq!(born_verdict(None), Ok(()));
    }
}
