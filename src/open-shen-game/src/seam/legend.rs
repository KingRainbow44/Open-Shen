//! Where the Local Legends stand, for the Valiant Chronicles' map button.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GetLocalLegendInfoReq, GetLocalLegendInfoRsp, LocalLegendMonsterInfo};
use open_shen_resources::LocalLegendRow;
use open_shen_types::{MonsterId, Retcode};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::scripts::sought::Standing;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_get_info);
}

fn on_get_info(
    world: &mut World,
    _: &HandlerCtx,
    req: GetLocalLegendInfoReq,
) -> GetLocalLegendInfoRsp {
    let data = world.resource::<GameData>().0.clone();
    let asked = req.local_legend_id_list.iter();
    let rows = asked.filter_map(|id| data.watcher().local_legends.get(*id));

    GetLocalLegendInfoRsp {
        retcode: Retcode::SUCC.0,
        monster_info_list: rows.filter_map(|row| place(world, row)).collect(),
        ..GetLocalLegendInfoRsp::default()
    }
}

/// A standing one before a beaten one; `None` for a legend no loaded pack group holds.
fn place(world: &World, legend: &LocalLegendRow) -> Option<LocalLegendMonsterInfo> {
    let scripts = world.get_resource::<SceneScripts>()?;
    let mut beaten = None;
    for (&scene, groups) in scripts.0.iter() {
        let monsters = groups.sought.iter().filter(|member| {
            member.kind == MemberKind::Monster
                && legend.monster_id_list.contains(&MonsterId(member.id))
        });

        for monster in monsters {
            let standing = monster.standing(world, scene);
            let info = LocalLegendMonsterInfo {
                local_legend_id: legend.id,
                scene_id: scene.0,
                pos: Some(to_vector(monster.pos)),
                is_alive: matches!(standing, Standing::Up(_)),
                ..LocalLegendMonsterInfo::default()
            };
            if info.is_alive {
                return Some(info);
            }
            beaten.get_or_insert(info);
        }
    }

    beaten
}
