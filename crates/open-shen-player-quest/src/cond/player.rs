//! Accept conds on the player: level, open states, born avatar, climate area, level tags, regions.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::{self, PlayerProp};
use open_shen_resources::QuestCond;
use open_shen_types::{AvatarId, ConfigId, GroupId};

use crate::cond::CondCx;
use crate::reads::WorldReads;

/// Official `getPlayerGenderType`: the born avatar decides, and only 10000005 is male.
const MALE_TRAVELER: AvatarId = AvatarId(10000005);

pub(super) fn player_level_equal_greater(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&level) = cond.params.first() else {
        return false;
    };
    level <= i64::from(props::level(cx.world, cx.player))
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
    let born = avatar::choose_avatar(cx.world, cx.player)
        .and_then(|guid| avatar::by_guid(cx.world, cx.player, guid))
        .and_then(|entity| cx.world.get::<Avatar>(entity))
        .map(|avatar| avatar.avatar_id);
    match (want, born) {
        (_, None) => false,
        (1, Some(born)) => born == MALE_TRAVELER,
        (0, Some(born)) => born != MALE_TRAVELER,
        _ => false,
    }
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

/// Recovered from content `PRESENT_AT_SPECIFIC_SCENE`: the player's scene is `params[0]`.
pub(super) fn present_at_specific_scene(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some((scene_id, _)) = (WorldReads::of(cx.world).location)(cx.world, cx.player) else {
        return false;
    };
    cond.params.first() == Some(&i64::from(scene_id.0))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestCondType, TypeName};
    use open_shen_types::{SceneId, Vec3};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        }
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
}
