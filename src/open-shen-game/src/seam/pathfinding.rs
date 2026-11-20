//! Scene entry and path query answers for the client's two pathfinding services.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    PathfindingEnterSceneReq, PathfindingEnterSceneRsp, QueryPathReq, QueryPathRsp, Retcode,
    ToTheMoonEnterSceneReq, ToTheMoonEnterSceneRsp, ToTheMoonQueryPathReq, ToTheMoonQueryPathRsp,
    query_path_rsp, to_the_moon_query_path_rsp,
};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(pathfinding_enter_scene);
    r.on_request(to_the_moon_enter_scene);
    r.on_request(query_path);
    r.on_request(to_the_moon_query_path);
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

/// A straight line to the first destination; official walks the scene nav mesh, which we lack.
fn straight_query_path(req: QueryPathReq) -> QueryPathRsp {
    let mut rsp = QueryPathRsp {
        query_id: req.query_id,
        ..QueryPathRsp::default()
    };

    let Some(destination) = req.destination_pos.into_iter().next() else {
        rsp.retcode = Retcode::PATHFINDING_DESTINATION_NOT_EXIST.0;
        return rsp;
    };

    rsp.corners = vec![req.source_pos.unwrap_or_default(), destination];
    rsp.query_status = query_path_rsp::PathStatusType::SUCC;
    rsp
}

/// A straight line, as above; official walks the scene's voxel nav data instead.
fn straight_to_the_moon_query_path(req: ToTheMoonQueryPathReq) -> ToTheMoonQueryPathRsp {
    ToTheMoonQueryPathRsp {
        corners: vec![
            req.source_pos.unwrap_or_default(),
            req.destination_pos.unwrap_or_default(),
        ],
        query_id: req.query_id,
        retcode: Retcode::SUCC.0,
        query_status: to_the_moon_query_path_rsp::PathStatusType::SUCC,
        ..ToTheMoonQueryPathRsp::default()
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
    fn a_path_query_runs_straight_from_the_source_to_the_first_destination() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: vec![at(4.0, 5.0, 6.0), at(7.0, 8.0, 9.0)],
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
    fn a_path_query_with_no_destination_fails_with_the_official_retcode() {
        let req = QueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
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
    fn a_to_the_moon_query_runs_straight_from_the_source_to_the_destination() {
        let req = ToTheMoonQueryPathReq {
            source_pos: Some(at(1.0, 2.0, 3.0)),
            destination_pos: Some(at(4.0, 5.0, 6.0)),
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
}
