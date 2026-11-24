//! The blueprint glue: feature-home's `BlueprintCall` against multi's share code index.

use open_shen_ecs::prelude::{PlayerIndex, Registrar, World};
use open_shen_feature_home::blueprint::{
    self, BlueprintCall, BlueprintReply, BlueprintRequest, CopyOption, Found, Placement,
};
use open_shen_feature_home::unlock::HomeModuleId;
use open_shen_proto::game::Retcode;
use open_shen_transport::catalogue::multi;
use open_shen_transport::proto::{
    DeleteBlueprintReq, LookupBlueprintReq, PublishBlueprintReq, UpdateBlueprintReq,
};
use open_shen_types::{SceneId, Uid};
use tracing::{debug, warn};

use super::{ServerCalls, calls};

pub(crate) fn register(r: &mut Registrar) {
    r.on_intent(blueprint_call);
}

fn blueprint_call(world: &mut World, call: BlueprintCall) {
    let BlueprintCall { uid, ctx, request } = call;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("blueprint call for {uid}, who left, dropped");
    };

    let calls = calls(world);
    let sender = calls.clone();
    let sent = request.clone();
    calls.spawn_then(
        async move { send(&sender, uid, &sent).await },
        move |cx, reply| {
            if cx.world.resource::<PlayerIndex>().get(uid) != Some(player) {
                return debug!("blueprint reply for {uid}, who left, dropped");
            }
            blueprint::on_blueprint_reply(cx.world, player, ctx, request, reply);
        },
    );
}

async fn send(
    calls: &ServerCalls,
    uid: Uid,
    request: &BlueprintRequest,
) -> Result<BlueprintReply, Retcode> {
    match request {
        BlueprintRequest::Publish {
            placement,
            arrangement,
            ..
        } => {
            let request = PublishBlueprintReq {
                uid: uid.0,
                module_id: placement.module.0,
                scene_id: placement.scene.0,
                block_id: placement.block,
                arrangement: arrangement.clone(),
                ..PublishBlueprintReq::default()
            };
            let published = calls
                .request_region(uid, &multi::BLUEPRINT_PUBLISH, &request)
                .await;
            let rsp = answered(published, |rsp| rsp.retcode)?;
            Ok(BlueprintReply::Published {
                share_code: rsp.share_code,
            })
        }
        BlueprintRequest::Lookup { share_code, .. } => {
            let request = LookupBlueprintReq {
                uid: uid.0,
                share_code: share_code.clone(),
                ..LookupBlueprintReq::default()
            };
            let looked = calls
                .request_region(uid, &multi::BLUEPRINT_LOOKUP, &request)
                .await;
            let rsp = answered(looked, |rsp| rsp.retcode)?;
            let Some(record) = rsp.blueprint else {
                warn!("blueprint {share_code} found without its record");
                return Err(Retcode::FAIL);
            };
            Ok(BlueprintReply::Found(Found {
                owner: Uid(record.owner_uid),
                placement: Placement {
                    module: HomeModuleId(record.module_id),
                    scene: SceneId(record.scene_id),
                    block: record.block_id,
                },
                copy: CopyOption::from_allowed(!record.deny_copy),
                arrangement: record.arrangement,
            }))
        }
        BlueprintRequest::SetCopy {
            share_code, copy, ..
        } => {
            let request = UpdateBlueprintReq {
                uid: uid.0,
                share_code: share_code.clone(),
                deny_copy: !copy.allowed(),
                ..UpdateBlueprintReq::default()
            };
            let updated = calls
                .request_region(uid, &multi::BLUEPRINT_UPDATE, &request)
                .await;
            answered(updated, |rsp| rsp.retcode).map(|_| BlueprintReply::Done)
        }
        BlueprintRequest::Delete { share_code, .. } => {
            let request = DeleteBlueprintReq {
                uid: uid.0,
                share_code: share_code.clone(),
                ..DeleteBlueprintReq::default()
            };
            let deleted = calls
                .request_region(uid, &multi::BLUEPRINT_DELETE, &request)
                .await;
            answered(deleted, |rsp| rsp.retcode).map(|_| BlueprintReply::Done)
        }
    }
}

/// A transport failure answers `FAIL`; multi's own refusal keeps its retcode.
fn answered<R>(reply: Result<R, String>, retcode: impl FnOnce(&R) -> i32) -> Result<R, Retcode> {
    let rsp = reply.map_err(|error| {
        warn!("blueprint index unreachable: {error}");
        Retcode::FAIL
    })?;
    match Retcode(retcode(&rsp)) {
        Retcode::SUCC => Ok(rsp),
        refused => Err(refused),
    }
}
