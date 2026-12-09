//! The recommendation requests, from `Server/GameplayRecommendation.json`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::get_gameplay_recommendation_req::Detail as Request;
use open_shen_proto::game::get_gameplay_recommendation_rsp::Detail as Response;
use open_shen_proto::game::{
    BatchGetGameplayRecommendationReq, BatchGetGameplayRecommendationRsp,
    GameplayRecommendationElementReliquaryResponse,
    GameplayRecommendationElementReliquarySetResponse, GameplayRecommendationElementWeaponResponse,
    GameplayRecommendationReliquaryMainPropData, GameplayRecommendationReliquaryResponse,
    GameplayRecommendationSkillResponse, GameplayRecommendationWeaponData,
    GameplayRecommendationWeaponResponse, GetAvatarRecommendationReq, GetAvatarRecommendationRsp,
    GetGameplayRecommendationReq, GetGameplayRecommendationRsp, GetReliquaryRecommendationReq,
    GetReliquaryRecommendationRsp, WeaponTier,
};
use open_shen_resources::{GameplayRecommendationRow, RecommendedMainProps, ResourcePack};
use open_shen_types::{AvatarId, Retcode};

const TRAVELERS: [AvatarId; 2] = [AvatarId(10_000_005), AvatarId(10_000_007)];

pub(crate) fn on_get_avatar_recommendation(
    _: &mut World,
    _: &HandlerCtx,
    _: GetAvatarRecommendationReq,
) -> GetAvatarRecommendationRsp {
    GetAvatarRecommendationRsp::default()
}

/// The client caches the answer under the avatar and element it echoes.
pub(crate) fn on_get_reliquary_recommendation(
    world: &mut World,
    _: &HandlerCtx,
    req: GetReliquaryRecommendationReq,
) -> GetReliquaryRecommendationRsp {
    reliquary_answer(&world.resource::<GameData>().0, &req)
}

/// Lists the row's slots, for the asked element on the two travelers and plain on the rest.
///
/// 7.2 only: the client reads the element lists for the travelers alone.
fn reliquary_answer(
    data: &ResourcePack,
    req: &GetReliquaryRecommendationReq,
) -> GetReliquaryRecommendationRsp {
    let mut rsp = GetReliquaryRecommendationRsp {
        avatar_id: req.avatar_id,
        element_type: req.element_type,
        ..Default::default()
    };

    let Some(row) = data.avatar().recommendations.get(req.avatar_id) else {
        return rsp;
    };

    if !TRAVELERS.contains(&AvatarId(req.avatar_id)) {
        for slot in &row.reliquaries {
            rsp.reliquary_response_list
                .push(GameplayRecommendationReliquaryResponse {
                    main_prop_data_list: shares(slot),
                    equip_type: slot.equip_type,
                    ..Default::default()
                });
        }
        return rsp;
    }

    let element = req.element_type;
    let slots = row
        .element_reliquaries
        .iter()
        .filter(|slot| slot.element_type == element);
    for slot in slots {
        rsp.element_reliquary_response_list
            .push(GameplayRecommendationElementReliquaryResponse {
                main_prop_data_list: shares(slot),
                equip_type: slot.equip_type,
                element_type: element,
                ..Default::default()
            });
    }

    rsp
}

pub(crate) fn on_get_gameplay_recommendation(
    world: &mut World,
    _: &HandlerCtx,
    req: GetGameplayRecommendationReq,
) -> GetGameplayRecommendationRsp {
    recommendation(&world.resource::<GameData>().0, &req)
}

/// The guide opens only on a `SUCC` list.
///
/// A refused entry falls back to the client's skill order.
pub(crate) fn on_batch_get_gameplay_recommendation(
    world: &mut World,
    _: &HandlerCtx,
    req: BatchGetGameplayRecommendationReq,
) -> BatchGetGameplayRecommendationRsp {
    batch_answer(&world.resource::<GameData>().0, &req)
}

fn batch_answer(
    data: &ResourcePack,
    req: &BatchGetGameplayRecommendationReq,
) -> BatchGetGameplayRecommendationRsp {
    BatchGetGameplayRecommendationRsp {
        rsp_list: req
            .req_list
            .iter()
            .map(|entry| recommendation(data, entry))
            .collect(),
        option_flag: req.option_flag,
        reason: req.reason,
        source_page: req.source_page,
        avatar_id: req.avatar_id,
        ..Default::default()
    }
}

/// An avatar without a row is `AVATAR_ID_ERROR`.
fn recommendation(
    data: &ResourcePack,
    req: &GetGameplayRecommendationReq,
) -> GetGameplayRecommendationRsp {
    let mut rsp = GetGameplayRecommendationRsp {
        avatar_id: req.avatar_id,
        r#type: req.r#type,
        ..Default::default()
    };

    let Some(row) = data.avatar().recommendations.get(req.avatar_id) else {
        rsp.retcode = Retcode::AVATAR_ID_ERROR.0;
        return rsp;
    };

    match &req.detail {
        Some(Request::SkillRequest(skill)) => {
            rsp.detail = Some(Response::SkillResponse(skills(row, skill.skill_depot_id)));
        }
        Some(Request::ReliquaryRequest(slot)) => {
            let response = GameplayRecommendationReliquaryResponse {
                main_prop_data_list: main_props(&row.reliquaries, 0, slot.equip_type),
                equip_type: slot.equip_type,
                ..Default::default()
            };
            rsp.detail = Some(Response::ReliquaryResponse(response));
        }
        Some(Request::ElementReliquaryRequest(slot)) => {
            let (element, equip) = (slot.element_type, slot.equip_type);
            let response = GameplayRecommendationElementReliquaryResponse {
                main_prop_data_list: main_props(&row.element_reliquaries, element, equip),
                equip_type: equip,
                element_type: element,
                ..Default::default()
            };
            rsp.detail = Some(Response::ElementReliquaryResponse(response));
        }
        // 7.2 only. Its set entry maps nothing past `permillage`, so there is no set to name.
        Some(Request::ReliquarySetRequest(_)) => {
            rsp.detail = Some(Response::ReliquarySetResponse(Default::default()));
        }
        Some(Request::ElementReliquarySetRequest(sets)) => {
            let response = GameplayRecommendationElementReliquarySetResponse {
                element_type: sets.element_type,
                ..Default::default()
            };
            rsp.detail = Some(Response::ElementReliquarySetResponse(response));
        }
        Some(Request::WeaponRequest(_)) => {
            let response = GameplayRecommendationWeaponResponse {
                weapon_list: weapons(row, 0),
                ..Default::default()
            };
            rsp.detail = Some(Response::WeaponResponse(response));
        }
        Some(Request::ElementWeaponRequest(asked)) => {
            let element = asked.element_type;
            let response = GameplayRecommendationElementWeaponResponse {
                weapon_list: weapons(row, element),
                element_type: element,
                ..Default::default()
            };
            rsp.detail = Some(Response::ElementWeaponResponse(response));
        }
        None => rsp.retcode = -1,
    }

    rsp
}

fn skills(row: &GameplayRecommendationRow, depot: u32) -> GameplayRecommendationSkillResponse {
    let order = row
        .skills
        .iter()
        .find(|skills| skills.skill_depot_id == depot);
    GameplayRecommendationSkillResponse {
        skill_id_list: order
            .map(|skills| skills.skill_id_list.clone())
            .unwrap_or_default(),
        skill_depot_id: depot,
        ..Default::default()
    }
}

/// Availability stays `NONE`: what makes a weapon in-bag or forgeable for 7.2 is unread.
fn weapons(row: &GameplayRecommendationRow, element: u32) -> Vec<GameplayRecommendationWeaponData> {
    row.weapons
        .iter()
        .filter(|weapon| weapon.element_type == element)
        .map(|weapon| GameplayRecommendationWeaponData {
            weapon_tier: WeaponTier(weapon.weapon_tier as i32),
            use_weapon_id: weapon.use_weapon_id,
            ..Default::default()
        })
        .collect()
}

/// The main props in config order.
fn main_props(
    slots: &[RecommendedMainProps],
    element: u32,
    equip: u32,
) -> Vec<GameplayRecommendationReliquaryMainPropData> {
    slots
        .iter()
        .find(|slot| (slot.element_type, slot.equip_type) == (element, equip))
        .map(shares)
        .unwrap_or_default()
}

fn shares(slot: &RecommendedMainProps) -> Vec<GameplayRecommendationReliquaryMainPropData> {
    slot.main_props
        .iter()
        .map(|share| GameplayRecommendationReliquaryMainPropData {
            permillage: share.permillage,
            main_prop_id: share.main_prop_id,
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        GameplayRecommendationElementReliquaryRequest,
        GameplayRecommendationElementReliquarySetRequest,
        GameplayRecommendationElementWeaponRequest, GameplayRecommendationReliquaryRequest,
        GameplayRecommendationSkillRequest,
    };

    use super::*;
    use crate::basic::testing::{AETHER, LUMINE, OTHER_AVATAR, test_pack};

    fn skill_req(avatar_id: u32, skill_depot_id: u32) -> GetGameplayRecommendationReq {
        let skill = GameplayRecommendationSkillRequest { skill_depot_id, ..Default::default() };
        GetGameplayRecommendationReq {
            avatar_id,
            r#type: 3,
            detail: Some(Request::SkillRequest(skill)),
            ..Default::default()
        }
    }

    fn req(detail: Request) -> GetGameplayRecommendationReq {
        GetGameplayRecommendationReq {
            avatar_id: OTHER_AVATAR.0,
            r#type: 2,
            detail: Some(detail),
            ..Default::default()
        }
    }

    fn rsp(detail: Response) -> GetGameplayRecommendationRsp {
        GetGameplayRecommendationRsp {
            avatar_id: OTHER_AVATAR.0,
            r#type: 2,
            detail: Some(detail),
            ..Default::default()
        }
    }

    fn weapon(use_weapon_id: u32, weapon_tier: WeaponTier) -> GameplayRecommendationWeaponData {
        GameplayRecommendationWeaponData { weapon_tier, use_weapon_id, ..Default::default() }
    }

    fn share(main_prop_id: u32, permillage: u32) -> GameplayRecommendationReliquaryMainPropData {
        GameplayRecommendationReliquaryMainPropData {
            main_prop_id,
            permillage,
            ..Default::default()
        }
    }

    #[test]
    fn the_batch_answer_echoes_the_request_and_answers_each_avatar_in_order() {
        let req = BatchGetGameplayRecommendationReq {
            req_list: vec![skill_req(AETHER.0, 504), skill_req(OTHER_AVATAR.0, 9901)],
            option_flag: true,
            source_page: 5,
            avatar_id: AETHER.0,
            reason: 1,
            ..Default::default()
        };

        let rsp = batch_answer(&test_pack(), &req);

        let refused = GetGameplayRecommendationRsp {
            avatar_id: AETHER.0,
            retcode: Retcode::AVATAR_ID_ERROR.0,
            r#type: 3,
            ..Default::default()
        };

        let skills = GameplayRecommendationSkillResponse {
            skill_id_list: vec![3, 1, 2],
            skill_depot_id: 9901,
            ..Default::default()
        };

        let recommended = GetGameplayRecommendationRsp {
            avatar_id: OTHER_AVATAR.0,
            r#type: 3,
            detail: Some(Response::SkillResponse(skills)),
            ..Default::default()
        };

        let expected = BatchGetGameplayRecommendationRsp {
            rsp_list: vec![refused, recommended],
            option_flag: true,
            reason: 1,
            retcode: Retcode::SUCC.0,
            source_page: 5,
            avatar_id: AETHER.0,
            ..Default::default()
        };

        assert_eq!(rsp, expected);
    }

    #[test]
    fn a_depot_or_slot_without_config_answers_succ_with_nothing() {
        let rsp = recommendation(&test_pack(), &skill_req(OTHER_AVATAR.0, 9902));

        let empty =
            GameplayRecommendationSkillResponse { skill_depot_id: 9902, ..Default::default() };
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.detail, Some(Response::SkillResponse(empty)));
    }

    #[test]
    fn a_slot_answers_its_main_props_plain_or_for_its_element() {
        let data = test_pack();
        let plain = GameplayRecommendationReliquaryRequest { equip_type: 4, ..Default::default() };
        let element = GameplayRecommendationElementReliquaryRequest {
            equip_type: 4,
            element_type: 7,
            ..Default::default()
        };

        let req = |detail| GetGameplayRecommendationReq {
            avatar_id: OTHER_AVATAR.0,
            detail: Some(detail),
            ..Default::default()
        };

        let plain = recommendation(&data, &req(Request::ReliquaryRequest(plain)));
        let element = recommendation(&data, &req(Request::ElementReliquaryRequest(element)));

        let sands = GameplayRecommendationReliquaryResponse {
            main_prop_data_list: vec![share(10004, 700), share(10007, 300)],
            equip_type: 4,
            ..Default::default()
        };

        assert_eq!(plain.detail, Some(Response::ReliquaryResponse(sands)));
        let elemental = GameplayRecommendationElementReliquaryResponse {
            main_prop_data_list: vec![share(10007, 1000)],
            equip_type: 4,
            element_type: 7,
            ..Default::default()
        };

        let expected = Some(Response::ElementReliquaryResponse(elemental));
        assert_eq!(element.detail, expected);
    }

    #[test]
    fn the_character_screen_gets_the_plain_slots_for_anyone_but_a_traveler() {
        let data = test_pack();
        let plain =
            GetReliquaryRecommendationReq { avatar_id: OTHER_AVATAR.0, ..Default::default() };
        let element = GetReliquaryRecommendationReq {
            avatar_id: OTHER_AVATAR.0,
            element_type: 7,
            ..Default::default()
        };

        let plain = reliquary_answer(&data, &plain);
        let element = reliquary_answer(&data, &element);

        let sands = GameplayRecommendationReliquaryResponse {
            main_prop_data_list: vec![share(10004, 700), share(10007, 300)],
            equip_type: 4,
            ..Default::default()
        };

        let expected = GetReliquaryRecommendationRsp {
            avatar_id: OTHER_AVATAR.0,
            reliquary_response_list: vec![sands],
            ..Default::default()
        };

        assert_eq!(plain, expected);
        assert_eq!(
            element,
            GetReliquaryRecommendationRsp { element_type: 7, ..expected }
        );
    }

    #[test]
    fn the_character_screen_gets_a_travelers_slots_for_the_asked_element() {
        let req = GetReliquaryRecommendationReq {
            avatar_id: LUMINE.0,
            element_type: 7,
            ..Default::default()
        };
        let elemental = GameplayRecommendationElementReliquaryResponse {
            main_prop_data_list: vec![share(10007, 1000)],
            equip_type: 4,
            element_type: 7,
            ..Default::default()
        };
        let expected = GetReliquaryRecommendationRsp {
            avatar_id: LUMINE.0,
            element_type: 7,
            element_reliquary_response_list: vec![elemental],
            ..Default::default()
        };
        assert_eq!(reliquary_answer(&test_pack(), &req), expected);
    }

    #[test]
    fn the_character_screen_gets_an_empty_answer_for_an_avatar_without_a_row() {
        let req = GetReliquaryRecommendationReq {
            avatar_id: AETHER.0,
            element_type: 7,
            ..Default::default()
        };

        let expected = GetReliquaryRecommendationRsp {
            avatar_id: AETHER.0,
            element_type: 7,
            ..Default::default()
        };
        assert_eq!(reliquary_answer(&test_pack(), &req), expected);
    }

    #[test]
    fn the_set_variants_answer_succ_with_no_sets_and_echo_the_element() {
        let data = test_pack();
        let element = GameplayRecommendationElementReliquarySetRequest {
            element_type: 7,
            ..Default::default()
        };

        let plain = recommendation(
            &data,
            &req(Request::ReliquarySetRequest(Default::default())),
        );
        let element = recommendation(&data, &req(Request::ElementReliquarySetRequest(element)));

        let plain_sets = Response::ReliquarySetResponse(Default::default());
        assert_eq!(plain, rsp(plain_sets));
        let element_sets = GameplayRecommendationElementReliquarySetResponse {
            element_type: 7,
            ..Default::default()
        };

        let element_sets = Response::ElementReliquarySetResponse(element_sets);
        assert_eq!(element, rsp(element_sets));
    }

    #[test]
    fn the_weapon_variants_list_the_rows_weapons_plain_or_for_their_element() {
        let data = test_pack();
        let element =
            GameplayRecommendationElementWeaponRequest { element_type: 7, ..Default::default() };

        let plain = recommendation(&data, &req(Request::WeaponRequest(Default::default())));
        let element = recommendation(&data, &req(Request::ElementWeaponRequest(element)));

        let weapons = GameplayRecommendationWeaponResponse {
            weapon_list: vec![
                weapon(11509, WeaponTier::WeaponTier_HIGH),
                weapon(11301, WeaponTier::WeaponTier_LOW),
            ],
            ..Default::default()
        };

        assert_eq!(plain, rsp(Response::WeaponResponse(weapons)));
        let element_weapons = GameplayRecommendationElementWeaponResponse {
            weapon_list: vec![weapon(11401, WeaponTier::WeaponTier_MID)],
            element_type: 7,
            ..Default::default()
        };

        assert_eq!(
            element,
            rsp(Response::ElementWeaponResponse(element_weapons))
        );
    }

    #[test]
    fn a_request_without_a_detail_is_refused_with_minus_one() {
        let req = GetGameplayRecommendationReq { avatar_id: OTHER_AVATAR.0, ..Default::default() };

        assert_eq!(recommendation(&test_pack(), &req).retcode, -1);
    }
}
