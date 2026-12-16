//! Avatar grants, levels, combat skills and constellations.

use open_shen_commands::text::counted;
use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, Text, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{Entity, GameData, World, WorldCommand, WorldExec, target_uid};
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{AvatarId, Uid};

use crate::avatar::skill::{SkillLevels, set_skill_levels_by_gm};
use crate::avatar::{
    AddNotify, AvatarCore, ConstellationError, GmLevelError, ObtainOutcome, by_id, count, obtain,
    set_level_by_gm, unlock_constellations,
};

/// A 7.2 skill depot lists six talents.
const MAX_CONSTELLATIONS: i64 = 6;

pub(super) fn avatar() -> WorldCommand {
    let add: WorldExec = add;
    let level: WorldExec = level;
    let skill: WorldExec = skill;
    let avatar = || arg("avatar", ArgType::lookup(LookupKey::Avatar));
    let skill_level = |name| arg(name, ArgType::int(1, i64::from(u32::MAX)));
    let burst = skill_level("burst").runs(skill);
    let elemental = skill_level("elemental").then(burst);
    let normal = skill_level("normal").then(elemental);

    command("avatar", "command.avatar")
        .summary("Give an avatar, or set an owned avatar's level or combat skills.")
        .target(TargetRule::Online)
        .then(
            literal("add")
                .summary("Give the player an avatar they do not own yet.")
                .then(player().then(avatar().runs(add))),
        )
        .then(
            literal("level")
                .summary("Set an owned avatar's level, raising its ascension as needed.")
                .then(player().then(
                    avatar().then(arg("level", ArgType::int(1, i64::from(u32::MAX))).runs(level)),
                )),
        )
        .then(
            literal("skill")
                .summary("Set base normal attack, elemental skill and burst levels for free.")
                .then(player().then(avatar().then(normal))),
        )
}

pub(super) fn talent() -> WorldCommand {
    let unlock: WorldExec = unlock;

    command("talent", "command.talent")
        .summary("Unlock an owned avatar's constellations up to a count, for free.")
        .target(TargetRule::Online)
        .then(
            literal("unlock").then(
                player().then(
                    arg("avatar", ArgType::lookup(LookupKey::Avatar))
                        .then(arg("count", ArgType::int(0, MAX_CONSTELLATIONS)).runs(unlock)),
                ),
            ),
        )
}

/// An owned id is refused, not turned into constellation items.
fn add(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = AvatarId(args.id("avatar")?);
    let uid = target_uid(world, player)?;
    // The born request refuses a player who already has an avatar.
    if count(world, player) == 0 {
        return Err(Failure::refused(format!(
            "Player {uid} has not chosen a Traveler yet. Add avatars once the opening has \
             chosen one."
        )));
    }

    let data = world.resource::<GameData>().0.clone();
    if data.avatar().avatars.get(id).is_none() {
        return Err(Failure::not_found(format!(
            "No avatar has the id {}.",
            id.0
        )));
    }

    if by_id(world, player, id).is_some() {
        return Err(Failure::refused(format!(
            "Player {uid} already owns avatar {}.",
            id.0
        )));
    }

    match obtain(world, player, id, ActionReasonType::GM, AddNotify::Send) {
        ObtainOutcome::Created { .. } => Ok(Reply::success(text!(
            "Gave avatar {id:value} to player {uid:player}.",
            id = id.0,
            uid
        ))),
        _ => Err(Failure::refused(format!(
            "Avatar {} could not join the roster of player {uid}.",
            id.0
        ))),
    }
}

fn level(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let (id, level) = (AvatarId(args.id("avatar")?), args.u32("level")?);
    let uid = target_uid(world, player)?;
    let avatar = owned(world, player, uid, id)?;

    set_level_by_gm(world, avatar, level).map_err(|error| match error {
        GmLevelError::NotFormal => Failure::refused(format!(
            "Avatar {} of player {uid} is not a regular avatar, so its level cannot be set.",
            id.0
        )),
        GmLevelError::OutOfRange(top) => Failure::invalid(format!(
            "Avatar {} reaches at most level {top}, so it cannot be set to level {level}.",
            id.0
        )),
    })?;

    let promote_level = world
        .get::<AvatarCore>(avatar)
        .map_or(0, |core| core.promote_level);

    Ok(Reply::success(text!(
        "Avatar {id:value} of player {uid:player} is now level {level:value}, at ascension \
         {promote_level:value}.",
        id = id.0,
        uid,
        level,
        promote_level
    )))
}

fn skill(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = AvatarId(args.id("avatar")?);
    let uid = target_uid(world, player)?;
    let avatar = owned(world, player, uid, id)?;
    let levels = SkillLevels {
        normal: args.u32("normal")?,
        elemental: args.u32("elemental")?,
        burst: args.u32("burst")?,
    };

    set_skill_levels_by_gm(world, avatar, levels).map_err(|error| {
        Failure::refused(format!(
            "Cannot set skills for avatar {} of player {uid}: {error}.",
            id.0
        ))
    })?;

    Ok(Reply::success(text!(
        "Avatar {id:value} of player {uid:player} now has base skill levels \
         {normal:value}/{elemental:value}/{burst:value}.",
        id = id.0,
        uid,
        normal = levels.normal,
        elemental = levels.elemental,
        burst = levels.burst
    )))
}

/// Unlocks the first `count` talents of the avatar's current skill depot.
fn unlock(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = AvatarId(args.id("avatar")?);
    let count = args.u32("count")?;
    let uid = target_uid(world, player)?;
    let avatar = owned(world, player, uid, id)?;

    let constellations = |n: usize| counted(n as i64, "constellation", "constellations");
    let unlocked = unlock_constellations(world, avatar, count as usize).map_err(|error| {
        Failure::refused(match error {
            ConstellationError::NoDepot => format!(
                "Avatar {} of player {uid} has no constellations to unlock.",
                id.0
            ),
            ConstellationError::PastDepot(listed) => format!(
                "Avatar {} has only {}, so {count} cannot be unlocked.",
                id.0,
                constellations(listed)
            ),
            ConstellationError::BelowUnlocked(unlocked) => format!(
                "Avatar {} of player {uid} has {} unlocked already, and this command takes none \
                 back.",
                id.0,
                constellations(unlocked)
            ),
        })
    })?;

    let line = Text::new()
        .plain("Unlocked ")
        .counted(unlocked.len() as i64, "constellation", "constellations")
        .append(text!(
            " of avatar {id:value} for player {uid:player}, {count:value} in all.",
            id = id.0,
            uid,
            count
        ));

    Ok(Reply::success(line))
}

fn owned(world: &World, player: Entity, uid: Uid, id: AvatarId) -> Result<Entity, Failure> {
    by_id(world, player, id)
        .ok_or_else(|| Failure::not_found(format!("Player {uid} does not own avatar {}.", id.0)))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgValue, render};
    use open_shen_ecs::prelude::Outbox;
    use open_shen_proto::Packet;

    use super::*;
    use crate::basic::testing::{AETHER, Harness, OTHER_AVATAR};

    fn args(avatar: AvatarId, number: Option<(&str, i64)>) -> Args {
        let avatar = ("avatar", ArgValue::Id(avatar.0));
        let number = number.map(|(name, value)| (name, ArgValue::Int(value)));

        std::iter::once(avatar).chain(number).collect()
    }

    fn born() -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        harness.sent();

        harness
    }

    fn ran(harness: &mut Harness, exec: WorldExec, args: &Args) -> Result<String, String> {
        let player = harness.player;
        match exec(&mut harness.world, player, args) {
            Ok(reply) => Ok(render::plain(&reply).join("\n")),
            Err(failure) => Err(failure.text.to_plain()),
        }
    }

    fn added_notify(harness: &mut Harness) -> Option<u32> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        sent.into_iter().find_map(|sent| match sent.packet {
            Packet::AvatarAddNotify(notify) => notify.avatar.map(|avatar| avatar.avatar_id),
            _ => None,
        })
    }

    #[test]
    fn avatar_add_gives_a_new_avatar_with_its_notify() {
        let mut harness = born();

        let added = ran(&mut harness, add, &args(OTHER_AVATAR, None));

        assert!(added.unwrap().starts_with("Gave avatar 10000901 to player"));
        assert_eq!(added_notify(&mut harness), Some(OTHER_AVATAR.0));
    }

    #[test]
    fn avatar_add_refuses_an_owned_or_unknown_avatar() {
        let mut harness = born();

        let owned = ran(&mut harness, add, &args(AETHER, None)).unwrap_err();
        let unknown = ran(&mut harness, add, &args(AvatarId(10_000_002), None));

        assert!(owned.ends_with("already owns avatar 10000005."), "{owned}");
        assert_eq!(unknown, Err("No avatar has the id 10000002.".to_owned()));
        assert_eq!(count(&harness.world, harness.player), 1);
    }

    #[test]
    fn avatar_add_refuses_a_player_still_on_the_born_screen() {
        let mut harness = Harness::spawned();

        let refused = ran(&mut harness, add, &args(OTHER_AVATAR, None)).unwrap_err();

        assert!(
            refused.contains("has not chosen a Traveler yet."),
            "{refused}"
        );
        assert_eq!(count(&harness.world, harness.player), 0);
    }

    #[test]
    fn avatar_level_refuses_an_unowned_avatar_and_a_level_past_its_cap() {
        let mut harness = born();

        let unowned = ran(
            &mut harness,
            level,
            &args(OTHER_AVATAR, Some(("level", 20))),
        );
        let past = ran(&mut harness, level, &args(AETHER, Some(("level", 1000))));

        assert!(
            unowned
                .unwrap_err()
                .ends_with("does not own avatar 10000901.")
        );
        assert!(
            past.unwrap_err()
                .starts_with("Avatar 10000005 reaches at most level")
        );
    }

    /// `born` plus `OTHER_AVATAR`, whose depot lists three constellations.
    fn with_other() -> Harness {
        let mut harness = born();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        harness.sent();

        harness
    }

    #[test]
    fn avatar_level_raises_an_owned_avatar_and_the_ascension_it_needs() {
        let mut harness = with_other();

        let set = ran(
            &mut harness,
            level,
            &args(OTHER_AVATAR, Some(("level", 30))),
        );

        let avatar = by_id(&harness.world, harness.player, OTHER_AVATAR).unwrap();
        let core = harness.world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!((core.level, core.promote_level), (30, 1));
        let reply = "Avatar 10000901 of player 10001 is now level 30, at ascension 1.";
        assert_eq!(set, Ok(reply.to_owned()));
    }

    #[test]
    fn avatar_skill_only_edits_an_owned_avatar_with_a_complete_skill_depot() {
        let mut harness = born();
        let levels = |id: AvatarId| {
            [
                ("avatar", ArgValue::Id(id.0)),
                ("normal", ArgValue::Int(2)),
                ("elemental", ArgValue::Int(1)),
                ("burst", ArgValue::Int(1)),
            ]
            .into_iter()
            .collect::<Args>()
        };
        let result = ran(&mut harness, skill, &levels(OTHER_AVATAR));
        assert!(result.unwrap_err().contains("does not own avatar"));
        assert!(ran(&mut harness, skill, &levels(AETHER)).is_err());

        let mut harness = with_other();
        let reply = ran(&mut harness, skill, &levels(OTHER_AVATAR)).unwrap();
        assert!(reply.contains("2/1/1"), "{reply}");
    }

    #[test]
    fn talent_unlock_unlocks_up_to_the_count_and_words_each_refusal() {
        let mut harness = with_other();
        let up_to = |harness: &mut Harness, count| {
            ran(harness, unlock, &args(OTHER_AVATAR, Some(("count", count))))
        };

        let first = up_to(&mut harness, 1);
        let fewer = up_to(&mut harness, 0);
        let past = up_to(&mut harness, 4);

        let unlocked = "Unlocked 1 constellation of avatar 10000901 for player 10001, 1 in all.";
        assert_eq!(first, Ok(unlocked.to_owned()));
        let fewer_reply = "Avatar 10000901 of player 10001 has 1 constellation unlocked already, \
                           and this command takes none back.";
        assert_eq!(fewer, Err(fewer_reply.to_owned()));
        let past_reply = "Avatar 10000901 has only 3 constellations, so 4 cannot be unlocked.";
        assert_eq!(past, Err(past_reply.to_owned()));
    }

    #[test]
    fn talent_unlock_refuses_an_unowned_avatar() {
        let mut harness = born();

        let unowned = ran(
            &mut harness,
            unlock,
            &args(OTHER_AVATAR, Some(("count", 1))),
        );

        assert!(
            unowned
                .unwrap_err()
                .ends_with("does not own avatar 10000901.")
        );
    }
}
