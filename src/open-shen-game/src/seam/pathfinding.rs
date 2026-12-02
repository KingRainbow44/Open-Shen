//! Scene entry and path query answers for the client's two pathfinding services.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DynamicNodes, PathfindingEnterSceneReq, PathfindingEnterSceneRsp, PathfindingLeaveSceneReq,
    PathfindingLeaveSceneRsp, QueryPathReq, QueryPathRsp, Retcode, ToTheMoonAddObstacleReq,
    ToTheMoonAddObstacleRsp, ToTheMoonEnterSceneReq, ToTheMoonEnterSceneRsp,
    ToTheMoonLeaveSceneReq, ToTheMoonLeaveSceneRsp, ToTheMoonQueryPathReq, ToTheMoonQueryPathRsp,
    query_path_req, query_path_rsp, to_the_moon_query_path_req, to_the_moon_query_path_rsp,
};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(pathfinding_enter_scene);
    r.on_request(to_the_moon_enter_scene);
    r.on_request(pathfinding_leave_scene);
    r.on_request(to_the_moon_leave_scene);
    r.on_request(query_path);
    r.on_request(to_the_moon_query_path);
    r.on_request(to_the_moon_add_obstacle);
}

/// Official loads the scene's nav mesh first; with none here, only its success reply is kept.
fn pathfinding_enter_scene(
    _: &mut World,
    _: &HandlerCtx,
    _: PathfindingEnterSceneReq,
) -> PathfindingEnterSceneRsp {
    PathfindingEnterSceneRsp {
        retcode: Retcode::SUCC.0,
        ..PathfindingEnterSceneRsp::default()
    }
}

/// Official loads the scene's voxel nav data first; as above, only the success reply is kept.
fn to_the_moon_enter_scene(
    _: &mut World,
    _: &HandlerCtx,
    _: ToTheMoonEnterSceneReq,
) -> ToTheMoonEnterSceneRsp {
    ToTheMoonEnterSceneRsp {
        retcode: Retcode::SUCC.0,
        ..ToTheMoonEnterSceneRsp::default()
    }
}

/// 7.2 only, no 3.4 rule; the client resends the request every 3 s until a 0 retcode answers it.
fn pathfinding_leave_scene(
    _: &mut World,
    _: &HandlerCtx,
    _: PathfindingLeaveSceneReq,
) -> PathfindingLeaveSceneRsp {
    PathfindingLeaveSceneRsp {
        retcode: Retcode::SUCC.0,
        ..PathfindingLeaveSceneRsp::default()
    }
}

/// As above for the flyer service; its next path query enters the scene again first.
fn to_the_moon_leave_scene(
    _: &mut World,
    _: &HandlerCtx,
    _: ToTheMoonLeaveSceneReq,
) -> ToTheMoonLeaveSceneRsp {
    ToTheMoonLeaveSceneRsp {
        retcode: Retcode::SUCC.0,
        ..ToTheMoonLeaveSceneRsp::default()
    }
}

fn query_path(_: &mut World, _: &HandlerCtx, req: QueryPathReq) -> QueryPathRsp {
    straight_query_path(req)
}

fn to_the_moon_query_path(
    _: &mut World,
    _: &HandlerCtx,
    req: ToTheMoonQueryPathReq,
) -> ToTheMoonQueryPathRsp {
    straight_to_the_moon_query_path(req)
}

fn to_the_moon_add_obstacle(
    _: &mut World,
    _: &HandlerCtx,
    req: ToTheMoonAddObstacleReq,
) -> ToTheMoonAddObstacleRsp {
    add_obstacle_without_nav_data(req)
}

/// A straight line to the first destination; official walks the scene nav mesh, which we lack.
fn straight_query_path(req: QueryPathReq) -> QueryPathRsp {
    let mut rsp = QueryPathRsp {
        query_id: req.query_id,
        ..QueryPathRsp::default()
    };

    let destinations_accepted = match req.query_type {
        query_path_req::OptionType::NORMAL => req.destination_pos.len() == 1,
        query_path_req::OptionType::FIRST_CAN_GO => !req.destination_pos.is_empty(),
        _ => {
            rsp.retcode = Retcode::FAIL.0;
            return rsp;
        }
    };

    let first_destination = req.destination_pos.into_iter().next();
    let (true, Some(destination)) = (destinations_accepted, first_destination) else {
        rsp.retcode = Retcode::PATHFINDING_DESTINATION_NOT_EXIST.0;
        return rsp;
    };

    rsp.corners = vec![req.source_pos.unwrap_or_default(), destination];
    rsp.query_status = query_path_rsp::PathStatusType::SUCC;
    rsp
}

/// A straight line, as above; official walks the scene's voxel nav data instead.
fn straight_to_the_moon_query_path(req: ToTheMoonQueryPathReq) -> ToTheMoonQueryPathRsp {
    let mut rsp = ToTheMoonQueryPathRsp {
        query_id: req.query_id,
        ..ToTheMoonQueryPathRsp::default()
    };

    let destination = match req.query_type {
        // Official reads an unset destination as the origin rather than rejecting it.
        to_the_moon_query_path_req::OptionType::NORMAL => req.destination_pos.unwrap_or_default(),
        // Official 3.4 lacks this 7.2 option; answered like `QueryPathReq`'s FIRST_CAN_GO.
        to_the_moon_query_path_req::OptionType::FIRST_CAN_GO => {
            let Some(first) = req.destination_pos_list.into_iter().next() else {
                rsp.retcode = Retcode::PATHFINDING_DESTINATION_NOT_EXIST.0;
                return rsp;
            };

            first
        }
        _ => {
            rsp.retcode = Retcode::FAIL.0;
            return rsp;
        }
    };

    rsp.corners = vec![req.source_pos.unwrap_or_default(), destination];
    rsp.retcode = Retcode::SUCC.0;
    rsp.query_status = to_the_moon_query_path_rsp::PathStatusType::SUCC;
    rsp
}

/// Official adds it to the voxel nav data and lists the player's dynamic nodes; we hold neither.
fn add_obstacle_without_nav_data(req: ToTheMoonAddObstacleReq) -> ToTheMoonAddObstacleRsp {
    ToTheMoonAddObstacleRsp {
        query_id: req.query_id,
        retcode: Retcode::SUCC.0,
        dynamic_nodes: Some(DynamicNodes::default()),
        ..ToTheMoonAddObstacleRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::Vector;

    use super::*;

    fn at(x: f32, y: f32, z: f32) -> Vector {
        Vector {
            x,
            y,
            z,
            ..Vector::default()
        }
    }

    #[test]
    fn a_normal_path_query_runs_straight_from_the_source_to_its_destination() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: vec![at(4.0, 5.0, 6.0)],
            query_type: query_path_req::OptionType::NORMAL,
            query_id: 42,
            ..QueryPathReq::default()
        };

        let rsp = straight_query_path(req);

        assert_eq!(rsp.query_id, 42);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.query_status, query_path_rsp::PathStatusType::SUCC);
        assert_eq!(rsp.corners, vec![at(1.0, 2.0, 3.0), at(4.0, 5.0, 6.0)]);
    }

    #[test]
    fn a_normal_path_query_with_two_destinations_fails_with_the_official_retcode() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: vec![at(4.0, 5.0, 6.0), at(7.0, 8.0, 9.0)],
            query_type: query_path_req::OptionType::NORMAL,
            query_id: 7,
            ..QueryPathReq::default()
        };

        let rsp = straight_query_path(req);

        assert_eq!(rsp.query_id, 7);
        assert_eq!(rsp.retcode, Retcode::PATHFINDING_DESTINATION_NOT_EXIST.0);
        assert_eq!(rsp.query_status, query_path_rsp::PathStatusType::FAIL);
        assert!(rsp.corners.is_empty());
    }

    #[test]
    fn a_first_can_go_query_runs_straight_to_the_first_destination() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: vec![at(4.0, 5.0, 6.0), at(7.0, 8.0, 9.0)],
            query_type: query_path_req::OptionType::FIRST_CAN_GO,
            query_id: 8,
            ..QueryPathReq::default()
        };

        let rsp = straight_query_path(req);

        assert_eq!(rsp.query_id, 8);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.query_status, query_path_rsp::PathStatusType::SUCC);
        assert_eq!(rsp.corners, vec![at(1.0, 2.0, 3.0), at(4.0, 5.0, 6.0)]);
    }

    #[test]
    fn a_first_can_go_query_with_no_destination_fails_with_the_official_retcode() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            query_type: query_path_req::OptionType::FIRST_CAN_GO,
            query_id: 7,
            ..QueryPathReq::default()
        };

        let rsp = straight_query_path(req);

        assert_eq!(rsp.query_id, 7);
        assert_eq!(rsp.retcode, Retcode::PATHFINDING_DESTINATION_NOT_EXIST.0);
        assert_eq!(rsp.query_status, query_path_rsp::PathStatusType::FAIL);
        assert!(rsp.corners.is_empty());
    }

    #[test]
    fn a_path_query_of_no_known_type_fails() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: vec![at(4.0, 5.0, 6.0)],
            query_type: query_path_req::OptionType::NONE,
            query_id: 5,
            ..QueryPathReq::default()
        };

        let rsp = straight_query_path(req);

        assert_eq!(rsp.query_id, 5);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.query_status, query_path_rsp::PathStatusType::FAIL);
        assert!(rsp.corners.is_empty());
    }

    #[test]
    fn a_normal_to_the_moon_query_runs_straight_from_the_source_to_the_destination() {
        let req = ToTheMoonQueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: Some(at(4.0, 5.0, 6.0)),
            query_type: to_the_moon_query_path_req::OptionType::NORMAL,
            query_id: 9,
            ..ToTheMoonQueryPathReq::default()
        };

        let rsp = straight_to_the_moon_query_path(req);

        assert_eq!(rsp.query_id, 9);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            rsp.query_status,
            to_the_moon_query_path_rsp::PathStatusType::SUCC
        );
        assert_eq!(rsp.corners, vec![at(1.0, 2.0, 3.0), at(4.0, 5.0, 6.0)]);
    }

    #[test]
    fn a_first_can_go_to_the_moon_query_runs_straight_to_the_first_listed_destination() {
        let req = ToTheMoonQueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos_list: vec![at(4.0, 5.0, 6.0), at(7.0, 8.0, 9.0)],
            query_type: to_the_moon_query_path_req::OptionType::FIRST_CAN_GO,
            query_id: 11,
            ..ToTheMoonQueryPathReq::default()
        };

        let rsp = straight_to_the_moon_query_path(req);

        assert_eq!(rsp.query_id, 11);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            rsp.query_status,
            to_the_moon_query_path_rsp::PathStatusType::SUCC
        );
        assert_eq!(rsp.corners, vec![at(1.0, 2.0, 3.0), at(4.0, 5.0, 6.0)]);
    }

    #[test]
    fn a_first_can_go_to_the_moon_query_with_no_listed_destination_fails_like_a_path_query() {
        let req = ToTheMoonQueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: Some(at(4.0, 5.0, 6.0)),
            query_type: to_the_moon_query_path_req::OptionType::FIRST_CAN_GO,
            query_id: 12,
            ..ToTheMoonQueryPathReq::default()
        };

        let rsp = straight_to_the_moon_query_path(req);

        assert_eq!(rsp.query_id, 12);
        assert_eq!(rsp.retcode, Retcode::PATHFINDING_DESTINATION_NOT_EXIST.0);
        assert_eq!(
            rsp.query_status,
            to_the_moon_query_path_rsp::PathStatusType::FAIL
        );
        assert!(rsp.corners.is_empty());
    }

    #[test]
    fn a_to_the_moon_query_of_any_other_type_fails() {
        let req = ToTheMoonQueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: Some(at(4.0, 5.0, 6.0)),
            query_type: to_the_moon_query_path_req::OptionType::NONE,
            query_id: 3,
            ..ToTheMoonQueryPathReq::default()
        };

        let rsp = straight_to_the_moon_query_path(req);

        assert_eq!(rsp.query_id, 3);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(
            rsp.query_status,
            to_the_moon_query_path_rsp::PathStatusType::FAIL
        );
        assert!(rsp.corners.is_empty());
    }

    #[test]
    fn an_added_obstacle_echoes_its_query_with_no_dynamic_nodes() {
        let req = ToTheMoonAddObstacleReq {
            scene_id: 3,
            query_id: 14,
            use_edge: true,
            ..ToTheMoonAddObstacleReq::default()
        };

        let rsp = add_obstacle_without_nav_data(req);

        assert_eq!(rsp.query_id, 14);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.dynamic_nodes, Some(DynamicNodes::default()));
    }
}
