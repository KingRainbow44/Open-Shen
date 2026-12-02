//! Accept conds on the player: level, open states, avatars, climate area, level tags, regions.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::trial_avatars;
use open_shen_player_core::avatar::{self, AvatarDepots, TrialAvatar};
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::{self, PlayerProp};
use open_shen_resources::{QuestCond, ResourcePack};
use open_shen_types::{AvatarId, ConfigId, ElementType, GroupId};

use crate::cond::CondCx;
use crate::reads::WorldReads;
use crate::tables;

/// Official `getPlayerGenderType`: the born avatar decides, and only 10000005 is male.
const MALE_TRAVELER: AvatarId = AvatarId(10000005);

pub(super) fn player_level_equal_greater(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&level) = cond.params.first() else {
        return false;
    };
    level <= i64::from(props::level(cx.world, cx.player))
}

/// Recovered: the 7.2 client reads `PLAYER_WORLD_LEVEL_LIMIT` against `params[0]`.
pub(super) fn world_level_reach(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&level) = cond.params.first() else {
        return false;
    };
    level <= props::prop(cx.world, cx.player, PlayerProp::WorldLevelLimit)
}

/// Official `checkCond` has no case for it, so its `default:` holds at any hour.
pub(super) fn is_daytime(_: &CondCx, _: &QuestCond) -> bool {
    true
}

/// Official `isStateOpen`: a state the pack has no row for reads open.
pub(super) fn open_state_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    let [id, value, ..] = cond.params[..] else {
        return false;
    };
    let Ok(id) = u32::try_from(id) else {
        return false;
    };
    (value != 0) == props::is_open(cx.world, cx.player, OpenStateId(id))
}

/// `params[0]` 1 asks for male, 0 for female; no born avatar is neither.
pub(super) fn player_choose_male(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&want) = cond.params.first() else {
        return false;
    };
    match (want, born_male(cx.world, cx.player)) {
        (1, Some(male)) => male,
        (0, Some(male)) => !male,
        _ => false,
    }
}

/// Official `getPlayerGenderType`; `None` before the born avatar is chosen.
pub(crate) fn born_male(world: &World, player: Entity) -> Option<bool> {
    let born = avatar::choose_avatar(world, player)
        .and_then(|guid| avatar::by_guid(world, player, guid))
        .and_then(|entity| world.get::<Avatar>(entity))?;
    Some(born.avatar_id == MALE_TRAVELER)
}

/// Official `checkCond`: `params[0]` is the current avatar's element; no current avatar is false.
pub(super) fn avatar_element_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    let (Some(&element), Some(current)) = (cond.params.first(), cur_element(cx.world, cx.player))
    else {
        return false;
    };
    element == i64::from(current.code())
}

/// Official `checkCond`: `params[0]` differs from the current avatar's element; none is false.
pub(super) fn avatar_element_not_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    let (Some(&element), Some(current)) = (cond.params.first(), cur_element(cx.world, cx.player))
    else {
        return false;
    };
    element != i64::from(current.code())
}

/// Official `checkCond`: `params[0]` 1 asks that the current avatar can change element, 0 not.
pub(super) fn avatar_can_change_element(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&want) = cond.params.first() else {
        return false;
    };
    let Some(team) = cx.world.get::<ActiveTeam>(cx.player) else {
        return false;
    };
    let Some(avatar) = cx.world.get::<Avatar>(team.current) else {
        return false;
    };

    let data = tables(cx.world);
    let row = data.avatar().avatars.get(avatar.avatar_id);
    let can_change = row.is_some_and(|row| !row.cand_skill_depot_ids.is_empty());

    (want != 0) == can_change
}

/// Official `getElemType`: the current depot's energy skill element, `None` with no current avatar.
fn cur_element(world: &World, player: Entity) -> Option<ElementType> {
    let current = world.get::<ActiveTeam>(player)?.current;
    let depot = world.get::<AvatarDepots>(current)?.current;
    let data = tables(world);
    let avatars = data.avatar();

    let skill = avatars
        .skill_depots
        .get(depot)
        .and_then(|depot| avatars.skills.get(depot.energy_skill));

    Some(skill.map_or(ElementType::None, |skill| skill.cost_elem_type))
}

/// Official `getCurLevelTagIdVec` of the player's scene.
pub(super) fn scene_level_tag_eq(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(tag) = cond.params.first().and_then(|&tag| u32::try_from(tag).ok()) else {
        return false;
    };
    (WorldReads::of(cx.world).level_tags)(cx.world, cx.player).contains(&tag)
}

/// Official `checkCond`: the stood-in area's climate type, then its id unless `params[1]` is 0.
pub(super) fn cur_climate(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&climate_type) = cond.params.first() else {
        return false;
    };
    let area_type = props::prop(cx.world, cx.player, PlayerProp::CurClimateAreaClimateType);
    if climate_type != area_type {
        return false;
    }

    let area_id = cond.params.get(1).copied().unwrap_or(0);
    area_id == 0 || area_id == props::prop(cx.world, cx.player, PlayerProp::CurClimateAreaId)
}

/// Official `checkCond`: `params[0]` the group, `params[1]` its region; fewer is false.
pub(super) fn player_enter_region(cx: &CondCx, cond: &QuestCond) -> bool {
    let [group, region, ..] = cond.params[..] else {
        return false;
    };
    let (Ok(group), Ok(region)) = (u32::try_from(group), u32::try_from(region)) else {
        return false;
    };
    let in_region = WorldReads::of(cx.world).in_group_region;

    in_region(cx.world, cx.player, GroupId(group), ConfigId(region))
}

/// The 7.2 client's check: the player's scene is `params[0]`, or is not when `params[1]` is 1.
pub(super) fn present_at_specific_scene(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some((scene_id, _)) = (WorldReads::of(cx.world).location)(cx.world, cx.player) else {
        return false;
    };
    let there = cond.params.first() == Some(&i64::from(scene_id.0));
    let negated = cond.params.get(1) == Some(&1);
    there != negated
}

/// The avatar a `PLAYER_*_AVATAR` cond names: `params[0]`, else a feature tag in `params[1]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WantedAvatar {
    Id(AvatarId),
    Tag(u32),
}

/// Guessed: `params[2]` 1 lets a trial avatar count, as the 7.2 client's trial flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AvatarCond {
    wanted: WantedAvatar,
    trials: bool,
}

impl AvatarCond {
    /// None when both the avatar id and the feature tag are 0 or missing.
    fn read(cond: &QuestCond) -> Option<Self> {
        let param = |index: usize| cond.params.get(index).copied().unwrap_or(0);
        let wanted = match (param(0), param(1)) {
            (id, _) if id > 0 => WantedAvatar::Id(AvatarId(u32::try_from(id).ok()?)),
            (_, tag) if tag > 0 => WantedAvatar::Tag(u32::try_from(tag).ok()?),
            _ => return None,
        };

        Some(Self {
            wanted,
            trials: param(2) == 1,
        })
    }

    /// A tag reads the avatar row's `featureTagGroupID` group, as `ByHasFeatureTag` does.
    fn matches(&self, data: &ResourcePack, member: TeamMember) -> bool {
        if member.trial && !self.trials {
            return false;
        }

        match self.wanted {
            WantedAvatar::Id(id) => member.avatar_id == id,
            WantedAvatar::Tag(tag) => {
                let Some(row) = data.avatar().avatars.get(member.avatar_id) else {
                    return false;
                };
                data.try_ability().is_some_and(|ability| {
                    ability
                        .feature_tags
                        .tags(row.feature_tag_group_id)
                        .contains(&tag)
                })
            }
        }
    }
}

/// An avatar of the player's, and whether it is a trial one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TeamMember {
    avatar_id: AvatarId,
    trial: bool,
}

fn member(world: &World, avatar: Entity) -> Option<TeamMember> {
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let trial = world.get::<TrialAvatar>(avatar).is_some();
    Some(TeamMember { avatar_id, trial })
}

/// The cond and the team on the field; None for a cond naming nothing or no team.
fn on_field(cx: &CondCx, cond: &QuestCond) -> Option<(AvatarCond, Vec<TeamMember>)> {
    let wanted = AvatarCond::read(cond)?;
    let team = cx.world.get::<ActiveTeam>(cx.player)?;
    let members = team
        .avatars
        .iter()
        .filter_map(|&avatar| member(cx.world, avatar))
        .collect();
    Some((wanted, members))
}

/// The cond and the current avatar; None for a cond naming nothing or no current avatar.
fn current(cx: &CondCx, cond: &QuestCond) -> Option<(AvatarCond, TeamMember)> {
    let wanted = AvatarCond::read(cond)?;
    let team = cx.world.get::<ActiveTeam>(cx.player)?;
    Some((wanted, member(cx.world, team.current)?))
}

/// Recovered kind: the formal avatars, and the trial ones when the cond admits them.
pub(super) fn player_have_avatar(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(wanted) = AvatarCond::read(cond) else {
        return false;
    };
    let data = tables(cx.world);
    let formal = avatar::ids(cx.world, cx.player)
        .into_iter()
        .map(|avatar_id| TeamMember {
            avatar_id,
            trial: false,
        });
    let lent = trial_avatars(cx.world, cx.player)
        .into_iter()
        .filter_map(|(_, avatar)| member(cx.world, avatar));

    formal.chain(lent).any(|held| wanted.matches(&data, held))
}

/// Recovered kind; no current avatar is false.
pub(super) fn player_current_avatar(cx: &CondCx, cond: &QuestCond) -> bool {
    current(cx, cond).is_some_and(|(wanted, current)| wanted.matches(&tables(cx.world), current))
}

/// Recovered kind; no current avatar is false.
pub(super) fn player_current_not_avatar(cx: &CondCx, cond: &QuestCond) -> bool {
    current(cx, cond).is_some_and(|(wanted, current)| !wanted.matches(&tables(cx.world), current))
}

/// Recovered kind: any avatar of the team on the field.
pub(super) fn player_team_contains_avatar(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some((wanted, members)) = on_field(cx, cond) else {
        return false;
    };
    let data = tables(cx.world);
    members
        .into_iter()
        .any(|member| wanted.matches(&data, member))
}

/// Recovered kind: no avatar of the team on the field; no team is false.
pub(super) fn player_team_not_contains_avatar(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some((wanted, members)) = on_field(cx, cond) else {
        return false;
    };
    let data = tables(cx.world);
    !members
        .into_iter()
        .any(|member| wanted.matches(&data, member))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::avatar::AddNotify;
    use open_shen_player_core::avatar::trial::{self, GrantMode, TrialGrant};
    use open_shen_player_core::basic::props::set_prop;
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::{
        AbilityTables, AvatarRow, AvatarTables, FeatureTagGroupRow, FeatureTagGroups,
        QuestCondType, Table, TypeName,
    };
    use open_shen_types::{SceneId, SkillDepotId, Vec3};

    use super::*;
    use crate::testing::{
        COMMON_DEPOT, Harness, MAIN, OTHER_TRIAL, QUEST, TRAVELER, TRIAL, WIND_DEPOT,
    };

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    fn field(harness: &mut Harness, avatar_id: AvatarId, depot: SkillDepotId) {
        let depots = AvatarDepots {
            current: depot,
            depots: BTreeMap::new(),
        };
        let avatar = harness.world.spawn((Avatar { avatar_id }, depots)).id();
        let team = ActiveTeam {
            avatars: vec![avatar],
            current: avatar,
        };
        harness.world.entity_mut(harness.player).insert(team);
    }

    fn holds(harness: &Harness, eval: fn(&CondCx, &QuestCond) -> bool, cond: &QuestCond) -> bool {
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };
        eval(&cx, cond)
    }

    #[test]
    fn is_daytime_holds_whatever_its_param() {
        let harness = Harness::new();

        for params in [&[1][..], &[0], &[]] {
            let daytime = cond(QuestCondType::IsDaytime, params);
            assert!(holds(&harness, is_daytime, &daytime), "{params:?}");
        }
    }

    #[test]
    fn the_element_conds_read_the_current_depot_s_energy_skill() {
        let mut harness = Harness::new();
        let equal = |params: &[i64]| cond(QuestCondType::AvatarElementEqual, params);
        let not_equal = |params: &[i64]| cond(QuestCondType::AvatarElementNotEqual, params);
        let wind = i64::from(ElementType::Wind.code());
        let rock = i64::from(ElementType::Rock.code());
        assert!(!holds(&harness, avatar_element_equal, &equal(&[wind])));
        assert!(!holds(
            &harness,
            avatar_element_not_equal,
            &not_equal(&[rock])
        ));

        field(&mut harness, TRAVELER, WIND_DEPOT);
        assert!(holds(&harness, avatar_element_equal, &equal(&[wind])));
        assert!(!holds(&harness, avatar_element_equal, &equal(&[rock])));
        assert!(holds(
            &harness,
            avatar_element_not_equal,
            &not_equal(&[rock])
        ));
        assert!(!holds(
            &harness,
            avatar_element_not_equal,
            &not_equal(&[wind])
        ));
        assert!(!holds(&harness, avatar_element_equal, &equal(&[])));
        assert!(!holds(&harness, avatar_element_not_equal, &not_equal(&[])));

        field(&mut harness, TRAVELER, COMMON_DEPOT);
        assert!(holds(&harness, avatar_element_equal, &equal(&[0])));
        assert!(holds(
            &harness,
            avatar_element_not_equal,
            &not_equal(&[wind])
        ));
    }

    #[test]
    fn can_change_element_asks_whether_the_current_avatar_has_candidate_depots() {
        let mut harness = Harness::new();
        let can_change = |params: &[i64]| cond(QuestCondType::AvatarCanChangeElement, params);
        assert!(!holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[1])
        ));
        assert!(!holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[0])
        ));

        field(&mut harness, TRAVELER, WIND_DEPOT);
        assert!(holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[1])
        ));
        assert!(!holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[0])
        ));
        assert!(!holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[])
        ));

        field(&mut harness, AvatarId(10000021), SkillDepotId(90101));
        assert!(holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[0])
        ));
        assert!(!holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[1])
        ));

        field(&mut harness, AvatarId(404), SkillDepotId(90101));
        assert!(holds(
            &harness,
            avatar_can_change_element,
            &can_change(&[0])
        ));
    }

    #[test]
    fn world_level_reach_reads_the_world_level_limit() {
        let mut harness = Harness::new();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::WorldLevelLimit, 3);
        set_prop(&mut harness.world, player, PlayerProp::WorldLevel, 1);
        let cx = CondCx {
            world: &harness.world,
            player,
            quest: QUEST,
            main: MAIN,
        };
        let reach = |at| world_level_reach(&cx, &cond(QuestCondType::WorldLevelReach, &[at]));

        assert!(reach(3) && reach(2));
        assert!(!reach(4));
        assert!(!world_level_reach(
            &cx,
            &cond(QuestCondType::WorldLevelReach, &[])
        ));
    }

    #[test]
    fn player_level_equal_greater_holds_from_its_level_up() {
        let mut harness = Harness::new();
        harness.set_level(20);
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };
        let level = |at| cond(QuestCondType::PlayerLevelEqualGreater, &[at]);

        assert!(player_level_equal_greater(&cx, &level(20)));
        assert!(!player_level_equal_greater(&cx, &level(21)));
        assert!(!player_level_equal_greater(
            &cx,
            &cond(QuestCondType::PlayerLevelEqualGreater, &[])
        ));
    }

    #[test]
    fn an_open_state_the_pack_lacks_reads_open() {
        let harness = Harness::new();
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };

        assert!(open_state_equal(
            &cx,
            &cond(QuestCondType::OpenStateEqual, &[1, 1])
        ));
        assert!(!open_state_equal(
            &cx,
            &cond(QuestCondType::OpenStateEqual, &[1, 0])
        ));
    }

    #[test]
    fn present_at_specific_scene_holds_only_in_its_scene() {
        let mut harness = Harness::new();
        let present = cond(QuestCondType::PresentAtSpecificScene, &[20299, 0]);
        let holds = |harness: &Harness| {
            let cx = CondCx {
                world: &harness.world,
                player: harness.player,
                quest: QUEST,
                main: MAIN,
            };
            present_at_specific_scene(&cx, &present)
        };
        assert!(!holds(&harness));

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(20299), Vec3::default())),
            ..WorldReads::default()
        });
        assert!(holds(&harness));

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            ..WorldReads::default()
        });
        assert!(!holds(&harness));
    }

    #[test]
    fn present_at_specific_scene_with_a_second_param_of_one_holds_outside_its_scene() {
        let mut harness = Harness::new();
        let absent = cond(QuestCondType::PresentAtSpecificScene, &[20299, 1]);
        let holds = |harness: &Harness| {
            let cx = CondCx {
                world: &harness.world,
                player: harness.player,
                quest: QUEST,
                main: MAIN,
            };
            present_at_specific_scene(&cx, &absent)
        };

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            ..WorldReads::default()
        });
        assert!(holds(&harness));
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(20299), Vec3::default())),
            ..WorldReads::default()
        });
        assert!(!holds(&harness));
    }

    #[test]
    fn cur_climate_matches_the_area_type_then_its_id_when_one_is_asked() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        props::set_prop(world, player, PlayerProp::CurClimateAreaClimateType, 1);
        props::set_prop(world, player, PlayerProp::CurClimateAreaId, 7);
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };
        let climate = |params: &[i64]| cond(QuestCondType::CurClimate, params);

        assert!(cur_climate(&cx, &climate(&[1])));
        assert!(cur_climate(&cx, &climate(&[1, 0])));
        assert!(cur_climate(&cx, &climate(&[1, 7])));
        assert!(!cur_climate(&cx, &climate(&[1, 8])));
        assert!(!cur_climate(&cx, &climate(&[2, 7])));
        assert!(!cur_climate(&cx, &climate(&[])));
    }

    #[test]
    fn player_enter_region_asks_for_its_group_and_region_and_needs_both() {
        let mut harness = Harness::new();
        let region = |params: &[i64]| cond(QuestCondType::PlayerEnterRegion, params);
        let holds = |harness: &Harness, params: &[i64]| {
            let cx = CondCx {
                world: &harness.world,
                player: harness.player,
                quest: QUEST,
                main: MAIN,
            };
            player_enter_region(&cx, &region(params))
        };
        assert!(!holds(&harness, &[133303023, 23007, 0, 0, 0]));

        harness.world.insert_resource(WorldReads {
            in_group_region: |_, _, group, region| {
                (group, region) == (GroupId(133303023), ConfigId(23007))
            },
            ..WorldReads::default()
        });

        assert!(holds(&harness, &[133303023, 23007, 0, 0, 0]));
        assert!(!holds(&harness, &[133303023, 23006, 0, 0, 0]));
        assert!(!holds(&harness, &[133303023]));
        assert!(!holds(&harness, &[-1, 23007]));
    }

    #[test]
    fn no_born_avatar_is_neither_male_nor_female() {
        let harness = Harness::new();
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };

        assert!(!player_choose_male(
            &cx,
            &cond(QuestCondType::PlayerChooseMale, &[1])
        ));
        assert!(!player_choose_male(
            &cx,
            &cond(QuestCondType::PlayerChooseMale, &[0])
        ));
    }

    const LYNEY: AvatarId = AvatarId(10000119);
    const AMBER: AvatarId = AvatarId(10000021);

    fn tagged_pack() -> ResourcePack {
        let avatar = |id: AvatarId, group| AvatarRow {
            id,
            feature_tag_group_id: group,
            ..AvatarRow::default()
        };
        let group = |group_id, tag_ids| FeatureTagGroupRow { group_id, tag_ids };
        let groups = vec![group(LYNEY.0, vec![0, 2201]), group(AMBER.0, vec![1011])];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables {
            avatars: Table::from_rows("avatars", vec![avatar(LYNEY, LYNEY.0), avatar(AMBER, 0)])
                .unwrap(),
            ..AvatarTables::default()
        });
        pack.set_ability(AbilityTables {
            feature_tags: FeatureTagGroups::from_rows("groups", groups).unwrap(),
            ..AbilityTables::default()
        });
        pack
    }

    fn avatar_cond(params: &[i64]) -> AvatarCond {
        AvatarCond::read(&cond(QuestCondType::PlayerCurrentAvatar, params)).unwrap()
    }

    fn formal(avatar_id: AvatarId) -> TeamMember {
        TeamMember {
            avatar_id,
            trial: false,
        }
    }

    fn spawn_team(harness: &mut Harness, members: &[TeamMember]) {
        let mut avatars = Vec::new();
        for member in members {
            let mut avatar = harness.world.spawn(Avatar {
                avatar_id: member.avatar_id,
            });
            if member.trial {
                avatar.insert(TrialAvatar {
                    trial_id: TRIAL,
                    grant: TrialGrant::Activity,
                });
            }
            avatars.push(avatar.id());
        }
        let team = ActiveTeam {
            current: avatars[0],
            avatars,
        };
        harness.world.entity_mut(harness.player).insert(team);
    }

    #[test]
    fn an_avatar_cond_names_an_avatar_id_else_a_feature_tag_and_a_trial_flag() {
        let read =
            |params: &[i64]| AvatarCond::read(&cond(QuestCondType::PlayerHaveAvatar, params));

        let by_id = AvatarCond {
            wanted: WantedAvatar::Id(LYNEY),
            trials: false,
        };
        assert_eq!(read(&[10000119, 0, 0, 0]), Some(by_id));
        assert_eq!(read(&[10000119, 2201]), Some(by_id));
        let by_tag = AvatarCond {
            wanted: WantedAvatar::Tag(2201),
            trials: true,
        };
        assert_eq!(read(&[0, 2201, 1]), Some(by_tag));
        assert_eq!(read(&[0, 0, 1]), None);
        assert_eq!(read(&[]), None);
    }

    #[test]
    fn a_feature_tag_matches_the_avatars_whose_tag_group_holds_it() {
        let pack = tagged_pack();

        assert!(avatar_cond(&[0, 2201]).matches(&pack, formal(LYNEY)));
        assert!(!avatar_cond(&[0, 2201]).matches(&pack, formal(AMBER)));
        assert!(!avatar_cond(&[0, 1011]).matches(&pack, formal(AMBER)));
        assert!(!avatar_cond(&[0, 2201]).matches(&pack, formal(AvatarId(10000125))));
        assert!(avatar_cond(&[10000021]).matches(&pack, formal(AMBER)));
        assert!(!avatar_cond(&[10000021]).matches(&pack, formal(LYNEY)));
    }

    #[test]
    fn a_trial_avatar_counts_only_when_the_third_param_is_one() {
        let pack = tagged_pack();
        let trial = TeamMember {
            avatar_id: LYNEY,
            trial: true,
        };

        assert!(!avatar_cond(&[10000119, 0, 0]).matches(&pack, trial));
        assert!(!avatar_cond(&[0, 2201]).matches(&pack, trial));
        assert!(avatar_cond(&[10000119, 0, 1]).matches(&pack, trial));
        assert!(avatar_cond(&[0, 2201, 1]).matches(&pack, trial));
    }

    #[test]
    fn the_current_avatar_conds_read_the_current_avatar_and_hold_nothing_without_one() {
        let mut harness = Harness::new();
        let current = |params: &[i64]| cond(QuestCondType::PlayerCurrentAvatar, params);
        let not_current = |params: &[i64]| cond(QuestCondType::PlayerCurrentNotAvatar, params);
        let traveler = i64::from(TRAVELER.0);
        assert!(!holds(
            &harness,
            player_current_avatar,
            &current(&[traveler])
        ));
        assert!(!holds(
            &harness,
            player_current_not_avatar,
            &not_current(&[10000021])
        ));

        spawn_team(&mut harness, &[formal(TRAVELER), formal(AMBER)]);
        assert!(holds(
            &harness,
            player_current_avatar,
            &current(&[traveler])
        ));
        assert!(!holds(
            &harness,
            player_current_avatar,
            &current(&[10000021])
        ));
        assert!(holds(
            &harness,
            player_current_not_avatar,
            &not_current(&[10000021])
        ));
        assert!(!holds(
            &harness,
            player_current_not_avatar,
            &not_current(&[traveler])
        ));
        assert!(!holds(&harness, player_current_avatar, &current(&[0, 0])));
    }

    #[test]
    fn a_trial_current_avatar_is_the_named_one_only_when_trials_count() {
        let mut harness = Harness::new();
        let lent = TeamMember {
            avatar_id: AMBER,
            trial: true,
        };
        spawn_team(&mut harness, &[lent]);
        let current = |params: &[i64]| cond(QuestCondType::PlayerCurrentAvatar, params);
        let not_current = |params: &[i64]| cond(QuestCondType::PlayerCurrentNotAvatar, params);

        assert!(!holds(
            &harness,
            player_current_avatar,
            &current(&[10000021, 0, 0])
        ));
        assert!(holds(
            &harness,
            player_current_avatar,
            &current(&[10000021, 0, 1])
        ));
        assert!(holds(
            &harness,
            player_current_not_avatar,
            &not_current(&[10000021, 0, 0])
        ));
        assert!(!holds(
            &harness,
            player_current_not_avatar,
            &not_current(&[10000021, 0, 1])
        ));
    }

    #[test]
    fn the_team_conds_read_every_avatar_on_the_field() {
        let mut harness = Harness::new();
        let contains = |params: &[i64]| cond(QuestCondType::PlayerTeamContainsAvatar, params);
        let lacks = |params: &[i64]| cond(QuestCondType::PlayerTeamNotContainsAvatar, params);
        assert!(!holds(
            &harness,
            player_team_contains_avatar,
            &contains(&[10000021])
        ));
        assert!(!holds(
            &harness,
            player_team_not_contains_avatar,
            &lacks(&[10000021])
        ));

        spawn_team(&mut harness, &[formal(TRAVELER), formal(AMBER)]);
        assert!(holds(
            &harness,
            player_team_contains_avatar,
            &contains(&[10000021])
        ));
        assert!(!holds(
            &harness,
            player_team_contains_avatar,
            &contains(&[10000015])
        ));
        assert!(holds(
            &harness,
            player_team_not_contains_avatar,
            &lacks(&[10000015])
        ));
        assert!(!holds(
            &harness,
            player_team_not_contains_avatar,
            &lacks(&[10000021])
        ));
        assert!(!holds(
            &harness,
            player_team_not_contains_avatar,
            &lacks(&[])
        ));
    }

    #[test]
    fn have_avatar_reads_the_formal_avatars_and_a_granted_trial_only_when_trials_count() {
        let mut harness = Harness::new();
        let have = |params: &[i64]| cond(QuestCondType::PlayerHaveAvatar, params);
        assert!(!holds(&harness, player_have_avatar, &have(&[10000021])));

        let (world, player) = (&mut harness.world, harness.player);
        let reason = ActionReasonType::NONE;
        avatar::obtain(world, player, AMBER, reason, AddNotify::Skip);
        let lent = trial::grant(
            world,
            player,
            OTHER_TRIAL,
            TrialGrant::Activity,
            GrantMode::Force,
        );
        assert!(lent.unwrap().is_some());
        harness.settle();

        assert!(holds(&harness, player_have_avatar, &have(&[10000021])));
        assert!(!holds(
            &harness,
            player_have_avatar,
            &have(&[10000015, 0, 0])
        ));
        assert!(holds(
            &harness,
            player_have_avatar,
            &have(&[10000015, 0, 1])
        ));
        assert!(!holds(
            &harness,
            player_have_avatar,
            &have(&[10000005, 0, 1])
        ));
    }
}
