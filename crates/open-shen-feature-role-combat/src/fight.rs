use open_shen_types::{AvatarId, Retcode};

use crate::TrialAvatarId;
use crate::cast::CastSource;
use crate::run::Run;

/// The act team page's slot count.
const TEAM_SLOTS: usize = 4;

/// Checks a 24372 team against the run's cast; a guest counts as the avatar its trial lends.
pub(crate) fn check_fight_team(
    run: &Run,
    team: &[u32],
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Result<Vec<AvatarId>, Retcode> {
    if team.is_empty() || team.len() > TEAM_SLOTS {
        return Err(Retcode::FAIL);
    }

    let cast_avatar = |source: &CastSource| match *source {
        CastSource::Own(avatar) => Some(avatar),
        CastSource::Trial(trial) => trial_avatar(trial),
    };
    let mut checked = Vec::with_capacity(team.len());
    for &id in team {
        let avatar = AvatarId(id);
        let in_cast = run
            .cast
            .iter()
            .any(|source| cast_avatar(source) == Some(avatar));
        if !in_cast {
            return Err(Retcode::CAN_NOT_FIND_AVATAR);
        }
        if checked.contains(&avatar) {
            return Err(Retcode::FAIL);
        }
        checked.push(avatar);
    }

    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DifficultyId, ScheduleId};

    const FURINA: AvatarId = AvatarId(10_000_089);
    const BENNETT: AvatarId = AvatarId(10_000_032);
    const XIANGLING: AvatarId = AvatarId(10_000_023);
    const SUCROSE: AvatarId = AvatarId(10_000_043);
    const GUEST: TrialAvatarId = TrialAvatarId(6062);
    const GUEST_AVATAR: AvatarId = AvatarId(10_000_096);

    fn run() -> Run {
        let cast = vec![
            CastSource::Own(FURINA),
            CastSource::Own(BENNETT),
            CastSource::Own(XIANGLING),
            CastSource::Own(SUCROSE),
            CastSource::Trial(GUEST),
        ];
        Run::start(ScheduleId(31), DifficultyId(127), cast)
    }

    fn check(team: &[AvatarId]) -> Result<Vec<AvatarId>, Retcode> {
        let ids: Vec<u32> = team.iter().map(|avatar| avatar.0).collect();
        check_fight_team(&run(), &ids, &|trial| {
            (trial == GUEST).then_some(GUEST_AVATAR)
        })
    }

    #[test]
    fn a_team_of_cast_members_and_the_guest_s_avatar_is_kept_in_slot_order() {
        let team = [GUEST_AVATAR, FURINA, BENNETT, XIANGLING];

        assert_eq!(check(&team), Ok(team.to_vec()));
    }

    #[test]
    fn an_avatar_outside_the_cast_is_refused() {
        let team = [FURINA, AvatarId(10_000_002)];

        assert_eq!(check(&team), Err(Retcode::CAN_NOT_FIND_AVATAR));
    }

    #[test]
    fn a_guest_whose_trial_row_is_missing_fills_no_slot() {
        let ids = [GUEST_AVATAR.0, GUEST.0, 0];

        for id in ids {
            let checked = check_fight_team(&run(), &[id], &|_| None);

            assert_eq!(checked, Err(Retcode::CAN_NOT_FIND_AVATAR), "{id}");
        }
    }

    #[test]
    fn an_empty_team_a_repeated_avatar_or_a_fifth_slot_is_refused() {
        let five = [FURINA, BENNETT, XIANGLING, SUCROSE, GUEST_AVATAR];

        assert_eq!(check(&[]), Err(Retcode::FAIL));
        assert_eq!(check(&[FURINA, FURINA]), Err(Retcode::FAIL));
        assert_eq!(check(&five), Err(Retcode::FAIL));
    }
}
