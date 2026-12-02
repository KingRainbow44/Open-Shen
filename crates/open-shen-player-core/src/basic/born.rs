use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_types::AvatarId;

use super::audit::AuditKind;
use super::profile::{self, NameLimits, check_nickname};
use super::props::{PlayerProp, PlayerProps};
use crate::avatar::{self, AddNotify, ChooseAvatar, ObtainOutcome};
use crate::team;

/// The official order: no avatar yet, the nickname checks, then one of the hero avatar ids.
pub fn check_born_data(
    world: &World,
    player: Entity,
    avatar_id: AvatarId,
    nickname: &str,
) -> Result<(), Retcode> {
    if avatar::count(world, player) > 0 {
        return Err(Retcode::REPEAT_SET_PLAYER_BORN_DATA);
    }
    let limits = *world.resource::<NameLimits>();
    check_nickname(nickname, limits).map_err(|error| error.retcode())?;
    let data = &world.resource::<GameData>().0;
    if !data.avatar().hero_entities.contains(avatar_id) {
        return Err(Retcode::AVATAR_ID_ERROR);
    }
    Ok(())
}

/// Official spring settings of a new player, written silently as `setBornAvatar` does.
const BORN_SPRING_AUTO_USE_PERCENT: i64 = 50;
const BORN_SPRING_AUTO_USE: i64 = 1;

/// The born avatar, its first team, then the nickname without an audit, as official.
pub fn set_born_data(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    nickname: &str,
) -> Result<(), Retcode> {
    check_born_data(world, player, avatar_id, nickname)?;
    let reason = ActionReasonType::INIT_AVATAR;
    let outcome = avatar::obtain(world, player, avatar_id, reason, AddNotify::Skip);
    // Official `setPlayerBornData` answers 115 for any `setBornAvatar` failure.
    let ObtainOutcome::Created { guid } = outcome else {
        return Err(Retcode::AVATAR_ID_ERROR);
    };
    world.entity_mut(player).insert(ChooseAvatar(guid));
    team::init_first_team(world, player, guid);
    if let Some(mut props) = world.get_mut::<PlayerProps>(player) {
        let percent = BORN_SPRING_AUTO_USE_PERCENT;
        props.0.insert(PlayerProp::SpringAutoUsePercent, percent);
        props
            .0
            .insert(PlayerProp::IsSpringAutoUse, BORN_SPRING_AUTO_USE);
    }
    profile::set_text(world, player, AuditKind::Nickname, nickname.trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::basic::profile::Profile;
    use crate::basic::props;
    use crate::basic::testing::{AETHER, Harness, LUMINE, LUMINE_PICTURE, OTHER_AVATAR};
    use crate::team::{TeamId, Teams};

    #[test]
    fn born_data_accepts_only_the_two_traveler_ids() {
        let harness = Harness::spawned();
        let (world, player) = (&harness.world, harness.player);
        assert_eq!(check_born_data(world, player, AETHER, "Aether"), Ok(()));
        assert_eq!(check_born_data(world, player, LUMINE, "Lumine"), Ok(()));
        assert_eq!(
            check_born_data(world, player, OTHER_AVATAR, "Paimon"),
            Err(Retcode::AVATAR_ID_ERROR)
        );
    }

    #[test]
    fn check_born_data_refuses_a_long_nickname_and_changes_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let long = "x".repeat(15);
        assert_eq!(
            check_born_data(&harness.world, player, OTHER_AVATAR, &long),
            Err(Retcode::NICKNAME_TOO_LONG)
        );
        assert_eq!(
            set_born_data(&mut harness.world, player, AETHER, &long),
            Err(Retcode::NICKNAME_TOO_LONG)
        );
        assert_eq!(avatar::count(&harness.world, player), 0);
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert_eq!(profile.nickname, "");
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn born_data_gives_the_avatar_its_team_and_the_nickname() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert_eq!(
            set_born_data(&mut harness.world, player, LUMINE, " Lumine "),
            Ok(())
        );
        let world = &harness.world;
        let lumine = avatar::by_id(world, player, LUMINE).unwrap();
        let guid = world.get::<ObjectGuid>(lumine).unwrap().0;
        let teams = world.get::<Teams>(player).unwrap();
        assert_eq!(teams.presets[&TeamId::FIRST].avatars, [guid]);
        assert_eq!(world.get::<ActiveTeam>(player).unwrap().current, lumine);
        assert_eq!(avatar::choose_avatar(world, player), Some(guid));
        let profile = world.get::<Profile>(player).unwrap();
        assert_eq!(profile.nickname, "Lumine");
        assert_eq!(profile.head_image.avatar_id, LUMINE);
        let card = &world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(card.profile_picture.as_ref().unwrap().avatar_id, LUMINE.0);
        let spring = props::prop(world, player, PlayerProp::SpringAutoUsePercent);
        assert_eq!(spring, 50);
        let auto_use = props::prop(world, player, PlayerProp::IsSpringAutoUse);
        assert_eq!(auto_use, 1);
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        let expected = [
            MessageKind::StoreItemChangeNotify,
            MessageKind::PlayerNicknameNotify,
        ];
        assert_eq!(kinds, expected);
    }

    #[test]
    fn born_unlocks_and_wears_the_starting_avatars_picture() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, LUMINE, "Lumine").unwrap();

        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.pictures.contains(&LUMINE_PICTURE));
        assert_eq!(profile.head_image.picture, LUMINE_PICTURE);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        let worn = card.profile_picture.as_ref().unwrap();
        assert_eq!(worn.picture_id, LUMINE_PICTURE.0);
    }

    #[test]
    fn born_data_is_refused_once_an_avatar_exists() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        assert_eq!(
            set_born_data(&mut harness.world, player, LUMINE, "Lumine"),
            Err(Retcode::REPEAT_SET_PLAYER_BORN_DATA)
        );
        assert_eq!(avatar::count(&harness.world, player), 1);
    }
}
