//! An avatar's own capture net (7.2 Linnea's), spent per catch and refilled each week.

use std::fmt;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::AvatarLinneaSkillCaptureNotify;
use open_shen_resources::ConstValues;
use open_shen_types::{AvatarId, MonsterId, Retcode, UnixMillis};

use crate::state::WidgetState;

pub const CAPTURE_PARAM: &str = "CONST_VALUE_AVATAR_LINNEA_SKILL_CAPTURE_PARAM";

/// The 7.2 client's `RET_SKILL_CAPTURE_OVER_LIMIT`, which base `retcode.proto` lacks.
pub const SKILL_CAPTURE_OVER_LIMIT: Retcode = Retcode(14780);

/// Slots 0, 1 and 4 of `CAPTURE_PARAM`; what slots 2 (200003) and 3 (1004270000) mean is unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetParam {
    pub avatar: AvatarId,
    pub per_week: u32,
    /// Quest animals of 76189 to 76191; agent: they cost no net, so those quests always finish.
    pub free: Vec<MonsterId>,
}

impl NetParam {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let slots = consts.get(CAPTURE_PARAM)?;
        let avatar = AvatarId(slots.first()?.parse().ok()?);
        let per_week = slots.get(1)?.parse().ok()?;

        let listed = slots.get(4).map_or("", String::as_str);
        let free = listed
            .split(',')
            .filter(|id| !id.is_empty())
            .map(|id| id.parse().map(MonsterId))
            .collect::<Result<_, _>>()
            .ok()?;

        Some(Self {
            avatar,
            per_week,
            free,
        })
    }
}

/// What the scene says about a shot, read before any decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub avatar: AvatarId,
    pub monster: Option<MonsterId>,
    pub in_view: bool,
}

/// A shot the net may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catch {
    pub monster: MonsterId,
    pub costs_net: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetRefusal {
    OutOfView,
    NoMonster,
    NotTheAvatar(AvatarId),
    Spent,
}

impl NetRefusal {
    /// The 7.2 client reads only the retcode, and only the spent week's shows anything.
    pub fn notify(self) -> Option<AvatarLinneaSkillCaptureNotify> {
        (self == Self::Spent).then(|| AvatarLinneaSkillCaptureNotify {
            retcode: SKILL_CAPTURE_OVER_LIMIT.0,
            ..Default::default()
        })
    }
}

impl fmt::Display for NetRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfView => f.write_str("the target is not in the player's view"),
            Self::NoMonster => f.write_str("the target is no monster"),
            Self::NotTheAvatar(avatar) => write!(f, "avatar {avatar} has no net"),
            Self::Spent => f.write_str("the week's nets are spent"),
        }
    }
}

/// The week's catches and the last one's time, which dates the week they count in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvatarNets {
    pub used: u32,
    pub last_use: Option<UnixMillis>,
}

impl AvatarNets {
    /// The view, the monster, the avatar, then the week's count, before anything is rolled.
    pub fn check(
        &self,
        param: &NetParam,
        shot: Shot,
        now: UnixMillis,
        rules: DailyRules,
    ) -> Result<Catch, NetRefusal> {
        if !shot.in_view {
            return Err(NetRefusal::OutOfView);
        }
        let monster = shot.monster.ok_or(NetRefusal::NoMonster)?;
        if shot.avatar != param.avatar {
            return Err(NetRefusal::NotTheAvatar(shot.avatar));
        }

        let costs_net = !param.free.contains(&monster);
        if costs_net && self.used_at(now, rules) >= param.per_week {
            return Err(NetRefusal::Spent);
        }

        Ok(Catch { monster, costs_net })
    }

    /// Spends one of the week's nets, after a `check` that said the catch costs one.
    pub fn spend(&mut self, now: UnixMillis, rules: DailyRules) {
        self.used = self.used_at(now, rules) + 1;
        self.last_use = Some(now);
    }

    fn used_at(&self, now: UnixMillis, rules: DailyRules) -> u32 {
        let refilled = self
            .last_use
            .is_some_and(|last| next_week_start(last, rules) <= now);
        if refilled { 0 } else { self.used }
    }
}

/// `AvatarNets::spend` on the player's nets at the wall clock's now.
pub fn spend(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    if let Some(mut state) = world.get_mut::<WidgetState>(player) {
        state.avatar_nets.spend(now, rules);
    }
}

/// Official `getWeekTime + 604800`: the next Monday at the reset hour, local time.
fn next_week_start(now: UnixMillis, rules: DailyRules) -> UnixMillis {
    let reset = i64::from(rules.reset_hour) * 3_600_000;
    let monday = rules.timezone.monday(now, reset);
    rules.timezone.day_start(monday + 7, reset)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;

    const DAY_MS: u64 = 86_400_000;
    const LINNEA: AvatarId = AvatarId(10000130);
    const CHIC_BADGER: MonsterId = MonsterId(28021403);
    const CRAB: MonsterId = MonsterId(28030301);

    /// 2026-11-23 04:00 at UTC+8, a Monday.
    const MONDAY_RESET: UnixMillis = UnixMillis(1_795_377_600_000);

    fn rules() -> DailyRules {
        DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        }
    }

    fn at(days: u64) -> UnixMillis {
        UnixMillis(MONDAY_RESET.0 + days * DAY_MS)
    }

    fn consts(value: &[&str]) -> ConstValues {
        let row = ConstValueRow {
            name: CAPTURE_PARAM.to_owned(),
            value: value.iter().map(|slot| (*slot).to_owned()).collect(),
        };
        ConstValues::from_rows("consts", vec![row]).unwrap()
    }

    /// The 7.2 row.
    fn param() -> NetParam {
        let value = [
            "10000130",
            "5",
            "200003",
            "1004270000",
            "28022205,28021403,28010223",
            "",
        ];
        NetParam::from_consts(&consts(&value)).unwrap()
    }

    fn shot(monster: MonsterId) -> Shot {
        Shot {
            avatar: LINNEA,
            monster: Some(monster),
            in_view: true,
        }
    }

    /// Checks then spends as the seam does; true when the shot catches.
    fn shoot(nets: &mut AvatarNets, monster: MonsterId, now: UnixMillis) -> bool {
        let Ok(catch) = nets.check(&param(), shot(monster), now, rules()) else {
            return false;
        };
        if catch.costs_net {
            nets.spend(now, rules());
        }

        true
    }

    #[test]
    fn the_param_reads_the_avatar_the_week_s_count_and_the_free_animals() {
        let free = [28022205, 28021403, 28010223].map(MonsterId).to_vec();
        let expected = NetParam {
            avatar: LINNEA,
            per_week: 5,
            free,
        };

        assert_eq!(param(), expected);
        assert_eq!(
            NetParam::from_consts(&consts(&["10000130", "5"])).map(|it| it.free),
            Some(Vec::new())
        );
        assert_eq!(NetParam::from_consts(&consts(&["10000130"])), None);
        assert_eq!(NetParam::from_consts(&consts(&["x", "5"])), None);
        assert_eq!(
            NetParam::from_consts(&consts(&["10000130", "5", "", "", "1,x"])),
            None
        );
        let empty = ConstValues::from_rows("consts", Vec::new()).unwrap();
        assert_eq!(NetParam::from_consts(&empty), None);
    }

    #[test]
    fn the_week_s_count_of_nets_and_no_more() {
        let mut nets = AvatarNets::default();

        let taken: Vec<bool> = (0..6).map(|day| shoot(&mut nets, CRAB, at(day))).collect();

        assert_eq!(taken, [true, true, true, true, true, false]);
        assert_eq!(nets.used, 5);
        let spent = nets.check(&param(), shot(CRAB), at(6), rules());
        assert_eq!(spent, Err(NetRefusal::Spent));
    }

    #[test]
    fn the_nets_refill_at_the_next_monday_reset() {
        let mut nets = AvatarNets {
            used: 5,
            last_use: Some(at(2)),
        };
        let sunday_night = UnixMillis(at(7).0 - 1);

        let before = shoot(&mut nets, CRAB, sunday_night);
        let after = shoot(&mut nets, CRAB, at(7));

        assert!(!before);
        assert!(after);
        assert_eq!(nets.used, 1);
        assert_eq!(nets.last_use, Some(at(7)));
    }

    #[test]
    fn a_rewound_clock_keeps_the_later_week_s_count() {
        let mut nets = AvatarNets {
            used: 5,
            last_use: Some(at(8)),
        };

        assert!(!shoot(&mut nets, CRAB, at(3)));
    }

    #[test]
    fn a_listed_quest_animal_costs_no_net_even_with_the_week_spent() {
        let mut nets = AvatarNets {
            used: 5,
            last_use: Some(at(1)),
        };

        let caught = nets.check(&param(), shot(CHIC_BADGER), at(2), rules());

        let free = Catch {
            monster: CHIC_BADGER,
            costs_net: false,
        };
        assert_eq!(caught, Ok(free));
        assert!(shoot(&mut nets, CHIC_BADGER, at(2)));
        assert_eq!(nets.used, 5);
    }

    #[test]
    fn only_the_param_s_avatar_nets_anything() {
        let nets = AvatarNets::default();
        let other = AvatarId(10000015);
        let by_other = Shot {
            avatar: other,
            ..shot(CHIC_BADGER)
        };

        let refused = nets.check(&param(), by_other, at(0), rules());

        assert_eq!(refused, Err(NetRefusal::NotTheAvatar(other)));
    }

    #[test]
    fn the_view_then_the_monster_are_checked_before_the_avatar_and_the_count() {
        let nets = AvatarNets {
            used: 5,
            last_use: Some(at(0)),
        };
        let unseen = Shot {
            avatar: AvatarId(10000015),
            in_view: false,
            ..shot(CRAB)
        };
        let gadget = Shot {
            avatar: AvatarId(10000015),
            monster: None,
            ..shot(CRAB)
        };

        let check = |shot| nets.check(&param(), shot, at(1), rules());

        assert_eq!(check(unseen), Err(NetRefusal::OutOfView));
        assert_eq!(check(gadget), Err(NetRefusal::NoMonster));
    }

    #[test]
    fn only_the_spent_week_tells_the_client_its_over_limit_retcode() {
        let quiet = [
            NetRefusal::OutOfView,
            NetRefusal::NoMonster,
            NetRefusal::NotTheAvatar(AvatarId(10000015)),
        ];

        let spent = NetRefusal::Spent.notify().map(|notify| notify.retcode);

        assert_eq!(spent, Some(14780));
        assert!(quiet.into_iter().all(|refusal| refusal.notify().is_none()));
    }
}
