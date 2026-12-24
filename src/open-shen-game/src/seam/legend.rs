//! Where the Local Legends stand, for the Valiant Chronicles' map button.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GetLocalLegendInfoReq, GetLocalLegendInfoRsp, LocalLegendMonsterInfo};
use open_shen_resources::{LocalLegendRow, Table};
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
    let rows = asked(&data.watcher().local_legends, &req.local_legend_id_list);

    GetLocalLegendInfoRsp {
        retcode: Retcode::SUCC.0,
        monster_info_list: rows
            .into_iter()
            .filter_map(|row| place(world, row))
            .collect(),
        ..GetLocalLegendInfoRsp::default()
    }
}

/// Each legend once: placing one walks every scene.
fn asked<'a>(legends: &'a Table<LocalLegendRow>, ids: &[u32]) -> Vec<&'a LocalLegendRow> {
    let ids: BTreeSet<u32> = ids.iter().copied().collect();
    ids.into_iter().filter_map(|id| legends.get(id)).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legend_asked_for_many_times_is_placed_once() {
        let legend = |id| LocalLegendRow { id, ..LocalLegendRow::default() };
        let legends = Table::from_rows("local legends", vec![legend(101), legend(102)]).unwrap();

        let rows = asked(&legends, &[102, 101, 101, 7, 101]);

        let ids: Vec<u32> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, [101, 102]);
    }
}
