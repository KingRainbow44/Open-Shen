use open_shen_proto::game::RoleCombatAvatarPick;
use open_shen_proto::game::role_combat_avatar_pick::Detail;
use open_shen_resources::RoleCombatAvatarConfigRow;
use open_shen_types::{AvatarId, Retcode};

use crate::TrialAvatarId;

/// Where a cast slot's character comes from; every slot plays as a mirror of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastSource {
    Own(AvatarId),
    Trial(TrialAvatarId),
}

/// Checks a 5537 pick list against the season's guests and the roster.
///
/// Rentals do not exist yet.
pub(crate) fn validate_cast(
    picks: &[RoleCombatAvatarPick],
    config: &RoleCombatAvatarConfigRow,
    owned: &impl Fn(AvatarId) -> bool,
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Result<Vec<CastSource>, Retcode> {
    if picks.is_empty() {
        return Err(Retcode::FAIL);
    }

    let mut cast = Vec::with_capacity(picks.len());
    let mut characters = Vec::with_capacity(picks.len());
    for pick in picks {
        let source = match pick.detail {
            Some(Detail::AvatarId(id)) if owned(AvatarId(id)) => CastSource::Own(AvatarId(id)),
            Some(Detail::AvatarId(_)) => return Err(Retcode::CAN_NOT_FIND_AVATAR),
            Some(Detail::TrialConfigId(id)) if config.trial_ids.contains(&id) => {
                CastSource::Trial(TrialAvatarId(id))
            }
            Some(Detail::RentAvatarId(_)) => {
                return Err(Retcode::ROLE_COMBAT_RENT_AVATAR_NOT_FOUND);
            }
            Some(Detail::TrialConfigId(_)) | None => return Err(Retcode::FAIL),
        };

        let character = match source {
            CastSource::Own(avatar) => Some(avatar),
            CastSource::Trial(trial) => trial_avatar(trial),
        };

        if cast.contains(&source) || character.is_some_and(|id| characters.contains(&id)) {
            return Err(Retcode::FAIL);
        }

        cast.push(source);
        characters.extend(character);
    }

    Ok(cast)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FURINA: AvatarId = AvatarId(10_000_089);
    const BENNETT: AvatarId = AvatarId(10_000_032);
    const GUEST: u32 = 6062;
    const FURINA_GUEST: u32 = 6076;
    const SECOND_FURINA_GUEST: u32 = 6077;

    fn pick(detail: Detail) -> RoleCombatAvatarPick {
        RoleCombatAvatarPick {
            detail: Some(detail),
            ..RoleCombatAvatarPick::default()
        }
    }

    fn config() -> RoleCombatAvatarConfigRow {
        RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: vec![GUEST, FURINA_GUEST, SECOND_FURINA_GUEST],
        }
    }

    fn validate(picks: &[RoleCombatAvatarPick]) -> Result<Vec<CastSource>, Retcode> {
        let owned = |avatar| [FURINA, BENNETT].contains(&avatar);
        let trial_avatar = |trial: TrialAvatarId| match trial.0 {
            GUEST => Some(AvatarId(10_000_096)),
            FURINA_GUEST | SECOND_FURINA_GUEST => Some(FURINA),
            _ => None,
        };

        validate_cast(picks, &config(), &owned, &trial_avatar)
    }

    #[test]
    fn own_avatars_and_the_season_s_guests_make_a_cast_in_pick_order() {
        let picks = [
            pick(Detail::AvatarId(FURINA.0)),
            pick(Detail::TrialConfigId(GUEST)),
            pick(Detail::AvatarId(BENNETT.0)),
        ];

        let cast = validate(&picks).unwrap();

        let expected = [
            CastSource::Own(FURINA),
            CastSource::Trial(TrialAvatarId(GUEST)),
            CastSource::Own(BENNETT),
        ];
        assert_eq!(cast, expected);
    }

    #[test]
    fn an_avatar_the_player_does_not_own_is_refused() {
        let picks = [pick(Detail::AvatarId(10_000_002))];

        assert_eq!(validate(&picks), Err(Retcode::CAN_NOT_FIND_AVATAR));
    }

    #[test]
    fn a_trial_id_outside_the_season_s_guests_is_refused() {
        let picks = [pick(Detail::TrialConfigId(6001))];

        assert_eq!(validate(&picks), Err(Retcode::FAIL));
    }

    #[test]
    fn a_rented_avatar_is_refused_while_no_rental_exists() {
        let picks = [pick(Detail::RentAvatarId(FURINA.0))];

        assert_eq!(
            validate(&picks),
            Err(Retcode::ROLE_COMBAT_RENT_AVATAR_NOT_FOUND)
        );
    }

    #[test]
    fn the_same_pick_twice_is_refused() {
        let own = [
            pick(Detail::AvatarId(FURINA.0)),
            pick(Detail::AvatarId(FURINA.0)),
        ];
        let guest = [
            pick(Detail::TrialConfigId(GUEST)),
            pick(Detail::TrialConfigId(GUEST)),
        ];

        assert_eq!(validate(&own), Err(Retcode::FAIL));
        assert_eq!(validate(&guest), Err(Retcode::FAIL));
    }

    #[test]
    fn one_character_from_two_sources_is_refused() {
        let own_and_guest = [
            pick(Detail::AvatarId(FURINA.0)),
            pick(Detail::TrialConfigId(FURINA_GUEST)),
        ];
        let two_guests = [
            pick(Detail::TrialConfigId(FURINA_GUEST)),
            pick(Detail::TrialConfigId(SECOND_FURINA_GUEST)),
        ];

        assert_eq!(validate(&own_and_guest), Err(Retcode::FAIL));
        assert_eq!(validate(&two_guests), Err(Retcode::FAIL));
    }

    #[test]
    fn an_empty_cast_or_an_empty_pick_is_refused() {
        assert_eq!(validate(&[]), Err(Retcode::FAIL));
        assert_eq!(
            validate(&[RoleCombatAvatarPick::default()]),
            Err(Retcode::FAIL)
        );
    }
}
