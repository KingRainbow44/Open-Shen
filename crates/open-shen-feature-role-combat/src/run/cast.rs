use open_shen_proto::game::RoleCombatAvatarPick;
use open_shen_proto::game::role_combat_avatar_pick::Detail;
use open_shen_resources::RoleCombatAvatarConfigRow;
use open_shen_types::{AvatarId, Retcode};

use crate::TrialAvatarId;

/// How many acts a member of the Principal Cast fights, unless a cache restores it.
pub(crate) const VIGOR: u32 = 2;

/// Where a cast slot's character comes from, with every slot playing as a mirror of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastSource {
    Own(AvatarId),
    /// A guest and the character it lends.
    Trial(TrialAvatarId, AvatarId),
}

impl CastSource {
    pub fn avatar(self) -> AvatarId {
        match self {
            Self::Own(avatar) | Self::Trial(_, avatar) => avatar,
        }
    }
}

/// A cast in its two halves: only the Principal Cast fights.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cast {
    pub(crate) principal: Vec<CastSource>,
    pub(crate) alternates: Vec<CastSource>,
}

impl Cast {
    /// The season's opening characters and every guest start in the Principal Cast.
    pub(crate) fn split(cast: Vec<CastSource>, config: &RoleCombatAvatarConfigRow) -> Self {
        let (principal, alternates) = cast.into_iter().partition(|source| match source {
            CastSource::Own(avatar) => config.opening_avatar_ids.contains(&avatar.0),
            CastSource::Trial(..) => true,
        });

        Self { principal, alternates }
    }
}

/// A Principal Cast member and the acts it fought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    pub(crate) source: CastSource,
    pub(crate) used: u32,
}

impl Member {
    pub(crate) fn fresh(source: CastSource) -> Self {
        Self { source, used: 0 }
    }

    pub(crate) fn can_fight(self) -> bool {
        self.used < VIGOR
    }
}

/// Checks a cast pick against the season's guests and the roster, with no rentals.
pub(crate) fn validate_cast(
    picks: &[RoleCombatAvatarPick],
    config: &RoleCombatAvatarConfigRow,
    owned: &impl Fn(AvatarId) -> bool,
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Result<Vec<CastSource>, Retcode> {
    if picks.is_empty() {
        return Err(Retcode::FAIL);
    }

    let mut cast: Vec<CastSource> = Vec::with_capacity(picks.len());
    for pick in picks {
        let source = match pick.detail {
            Some(Detail::AvatarId(id)) if owned(AvatarId(id)) => CastSource::Own(AvatarId(id)),
            Some(Detail::AvatarId(_)) => return Err(Retcode::CAN_NOT_FIND_AVATAR),
            Some(Detail::TrialConfigId(id)) if config.trial_ids.contains(&id) => {
                let trial = TrialAvatarId(id);
                let avatar = trial_avatar(trial).ok_or(Retcode::NOT_FOUND_CONFIG)?;

                CastSource::Trial(trial, avatar)
            }
            Some(Detail::RentAvatarId(_)) => {
                return Err(Retcode::ROLE_COMBAT_RENT_AVATAR_NOT_FOUND);
            }
            Some(Detail::TrialConfigId(_)) | None => return Err(Retcode::FAIL),
        };

        if cast.iter().any(|other| other.avatar() == source.avatar()) {
            return Err(Retcode::FAIL);
        }

        cast.push(source);
    }

    Ok(cast)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FURINA: AvatarId = AvatarId(10_000_089);
    const BENNETT: AvatarId = AvatarId(10_000_032);
    const GUEST_AVATAR: AvatarId = AvatarId(10_000_096);
    const GUEST: u32 = 6062;
    const FURINA_GUEST: u32 = 6076;
    const SECOND_FURINA_GUEST: u32 = 6077;
    const ROWLESS_GUEST: u32 = 6078;

    fn pick(detail: Detail) -> RoleCombatAvatarPick {
        RoleCombatAvatarPick {
            detail: Some(detail),
            ..RoleCombatAvatarPick::default()
        }
    }

    fn config() -> RoleCombatAvatarConfigRow {
        RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: vec![GUEST, FURINA_GUEST, SECOND_FURINA_GUEST, ROWLESS_GUEST],
            opening_avatar_ids: vec![FURINA.0, GUEST_AVATAR.0],
            ..RoleCombatAvatarConfigRow::default()
        }
    }

    fn validate(picks: &[RoleCombatAvatarPick]) -> Result<Vec<CastSource>, Retcode> {
        let owned = |avatar| [FURINA, BENNETT].contains(&avatar);
        let trial_avatar = |trial: TrialAvatarId| match trial.0 {
            GUEST => Some(GUEST_AVATAR),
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
            CastSource::Trial(TrialAvatarId(GUEST), GUEST_AVATAR),
            CastSource::Own(BENNETT),
        ];
        assert_eq!(cast, expected);
    }

    #[test]
    fn opening_characters_and_guests_start_in_the_principal_cast() {
        let guest = CastSource::Trial(TrialAvatarId(GUEST), GUEST_AVATAR);
        let cast = vec![CastSource::Own(FURINA), CastSource::Own(BENNETT), guest];

        let split = Cast::split(cast, &config());

        assert_eq!(split.principal, [CastSource::Own(FURINA), guest]);
        assert_eq!(split.alternates, [CastSource::Own(BENNETT)]);
    }

    #[test]
    fn a_pick_we_cannot_field_is_refused_with_its_reason() {
        let cases = [
            (Detail::AvatarId(10_000_002), Retcode::CAN_NOT_FIND_AVATAR),
            (Detail::TrialConfigId(6001), Retcode::FAIL),
            (
                Detail::TrialConfigId(ROWLESS_GUEST),
                Retcode::NOT_FOUND_CONFIG,
            ),
            (
                Detail::RentAvatarId(FURINA.0),
                Retcode::ROLE_COMBAT_RENT_AVATAR_NOT_FOUND,
            ),
        ];

        for (detail, retcode) in cases {
            let picks = [pick(detail)];

            assert_eq!(validate(&picks), Err(retcode), "{picks:?}");
        }
    }

    #[test]
    fn one_character_twice_is_refused_whatever_its_sources() {
        let own = pick(Detail::AvatarId(FURINA.0));
        let guest = pick(Detail::TrialConfigId(FURINA_GUEST));
        let other_guest = pick(Detail::TrialConfigId(SECOND_FURINA_GUEST));
        let pairs = [
            [own.clone(), own.clone()],
            [own, guest.clone()],
            [guest, other_guest],
        ];

        for pair in pairs {
            assert_eq!(validate(&pair), Err(Retcode::FAIL), "{pair:?}");
        }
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
