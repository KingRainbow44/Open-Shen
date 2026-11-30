//! Official `CodexHandler` and `PlayerCodexComp::notifyAllData`.

use std::collections::HashSet;

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::push_tips;
use open_shen_proto::game::{
    CodexDataFullNotify, CodexType as ProtoCodexType, CodexTypeData,
    QueryCodexMonsterBeKilledNumReq, QueryCodexMonsterBeKilledNumRsp, Retcode,
    SetCodexPushtipsReadReq, SetCodexPushtipsReadRsp, ViewCodexReq, ViewCodexRsp,
};
use open_shen_resources::AnimalCodexCountType;

use super::index::CodexIndex;
use super::state::Codex;
use super::types::CodexType;
use crate::send_to;

/// A repeated id fails the whole query; an entry not unlocked counts 0 in both lists.
pub(crate) fn on_query_kills(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QueryCodexMonsterBeKilledNumReq,
) -> QueryCodexMonsterBeKilledNumRsp {
    let mut seen = HashSet::new();
    if !req.codex_id_list.iter().all(|id| seen.insert(*id)) {
        return QueryCodexMonsterBeKilledNumRsp {
            retcode: Retcode::FAIL.0,
            ..Default::default()
        };
    }

    let codex = world.get::<Codex>(ctx.player).cloned().unwrap_or_default();
    let index = world.resource::<CodexIndex>();
    let (killed, captured) = req
        .codex_id_list
        .iter()
        .map(|&id| entry_counts(&codex, index, id))
        .unzip();
    QueryCodexMonsterBeKilledNumRsp {
        be_killed_num_list: killed,
        be_captured_num_list: captured,
        codex_id_list: req.codex_id_list,
        ..Default::default()
    }
}

/// 3.4's killed and captured counts, the entry's own count also in the list 7.2 reads for its type.
fn entry_counts(codex: &Codex, index: &CodexIndex, codex_id: u32) -> (u32, u32) {
    if !codex.is_unlocked(CodexType::Animal, codex_id) {
        return (0, 0);
    }
    let killed = codex.killed.get(&codex_id).copied().unwrap_or(0);
    let captured = codex.captured.get(&codex_id).copied().unwrap_or(0);

    match index.count_type(codex_id) {
        AnimalCodexCountType::Capture => (captured, captured),
        AnimalCodexCountType::Fish => (killed, killed),
        _ => (killed, captured),
    }
}

/// The recent tutorial list's length, in the second slot; official's config refuses a 0.
const CODEX_GUIDE: &str = "CONST_VALUE_CODEX_GUIDE_PAPAM";

/// Echoes each id it newly marks viewed, then reads and pays the tutorials among them.
pub(crate) fn on_view(world: &mut World, ctx: &HandlerCtx, req: ViewCodexReq) -> ViewCodexRsp {
    let mut rsp = mark_viewed(world, ctx.player, req);
    let tutorials: Vec<u32> = rsp
        .type_data_list
        .iter()
        .filter(|data| data.r#type == ProtoCodexType::PUSHTIPS)
        .flat_map(|data| data.codex_id_list.iter().copied())
        .collect();
    remember_recent(world, ctx.player, &tutorials);
    read_and_reward(world, ctx.player, &tutorials, &mut rsp);

    let codex = world.get::<Codex>(ctx.player);
    rsp.recent_viewed_pushtips_list = codex.map(Codex::recent_newest_first).unwrap_or_default();
    rsp
}

fn remember_recent(world: &mut World, player: Entity, codex_ids: &[u32]) {
    let data = world.resource::<GameData>().0.clone();
    let limit = data.item().const_values.u32_at(CODEX_GUIDE, 1).unwrap_or(0) as usize;
    let groups: Vec<_> = {
        let index = world.resource::<CodexIndex>();
        codex_ids
            .iter()
            .map(|&id| (id, index.push_tip_group(id)))
            .collect()
    };

    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    for (codex_id, group) in groups {
        codex.view_push_tip(codex_id, &group, limit);
    }
}

/// Official `tryReadPushTipsAndTakeReward`: one tip already finished refuses every reward.
fn read_and_reward(world: &mut World, player: Entity, codex_ids: &[u32], rsp: &mut ViewCodexRsp) {
    if codex_ids.is_empty() {
        return;
    }

    let index = world.resource::<CodexIndex>();
    let tips: Vec<u32> = codex_ids
        .iter()
        .filter_map(|&codex_id| index.push_tip(codex_id))
        .collect();

    for &tip in &tips {
        if push_tips::read_finish(world, player, tip).is_ok() {
            rsp.push_tips_read_list.push(tip);
        }
    }

    if push_tips::take_reward(world, player, &tips).is_ok() {
        rsp.push_tips_reward_list = tips;
    }
}

fn mark_viewed(world: &mut World, player: Entity, req: ViewCodexReq) -> ViewCodexRsp {
    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let mut type_data_list = Vec::new();
    for requested in req.type_data_list {
        let Some(kind) = CodexType::from_code(requested.r#type.0 as u32) else {
            continue;
        };
        let data = codex.types.entry(kind).or_default();
        let viewed: Vec<u32> = requested
            .codex_id_list
            .into_iter()
            .filter(|id| data.unlocked.contains(id) && data.viewed.insert(*id))
            .collect();
        type_data_list.push(CodexTypeData {
            r#type: requested.r#type,
            have_viewed_list: vec![true; viewed.len()],
            codex_id_list: viewed,
            ..Default::default()
        });
    }
    ViewCodexRsp {
        type_data_list,
        ..Default::default()
    }
}

pub(crate) fn on_set_read(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetCodexPushtipsReadReq,
) -> SetCodexPushtipsReadRsp {
    let known = world
        .resource::<CodexIndex>()
        .knows(CodexType::Pushtips, req.codex_id);
    let mut entity = world.entity_mut(ctx.player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let retcode = match known && codex.is_unlocked(CodexType::Pushtips, req.codex_id) {
        true => {
            codex.last_read_push_tip = Some((req.codex_id, req.type_id));
            Retcode::SUCC
        }
        false => Retcode::FAIL,
    };
    SetCodexPushtipsReadRsp {
        retcode: retcode.0,
        type_id: req.type_id,
        codex_id: req.codex_id,
        ..Default::default()
    }
}

/// Rank 3500: per type the unviewed ids, then the viewed ones, as official.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let codex = world.get::<Codex>(player).cloned().unwrap_or_default();
    let index = world.resource::<CodexIndex>();
    let type_data_list = CodexType::ALL
        .into_iter()
        .map(|kind| {
            let data = codex.types.get(&kind).cloned().unwrap_or_default();
            let (viewed, unviewed): (Vec<u32>, Vec<u32>) = data
                .unlocked
                .iter()
                .filter(|id| index.knows(kind, **id))
                .partition(|id| data.viewed.contains(id));
            CodexTypeData {
                r#type: ProtoCodexType(kind.code() as i32),
                have_viewed_list: [vec![false; unviewed.len()], vec![true; viewed.len()]].concat(),
                codex_id_list: [unviewed, viewed].concat(),
                weapon_max_promote_level_map: data.weapon_max_promote.into_iter().collect(),
                ..Default::default()
            }
        })
        .collect();
    let (last_read_codex, last_read_type) = codex.last_read_push_tip.unwrap_or_default();

    let notify = CodexDataFullNotify {
        type_data_list,
        recent_viewed_pushtips_list: codex.recent_newest_first(),
        last_read_pushtips_codex_id: last_read_codex,
        last_read_pushtips_type_id: last_read_type,
        ..Default::default()
    };
    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_shen_player_watcher::push_tips::{PushTips, PushTipsState};

    use crate::codex::index::tests::{
        BARE_TIP, BARE_TIP_CODEX, BIRD, BIRD_CODEX, FISH, FISH_CODEX, SLIME, SLIME_CODEX, SWORD,
        SWORD_CODEX, TIP, TIP_CODEX,
    };
    use crate::codex::record::record;
    use crate::codex::types::CodexInput;
    use crate::testing::{GEM, Harness};

    fn query(harness: &mut Harness, ids: &[u32]) -> QueryCodexMonsterBeKilledNumRsp {
        let req = QueryCodexMonsterBeKilledNumReq {
            codex_id_list: ids.to_vec(),
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_query_kills(world, &ctx, req))
    }

    fn type_data(kind: ProtoCodexType, ids: &[u32]) -> CodexTypeData {
        CodexTypeData {
            r#type: kind,
            codex_id_list: ids.to_vec(),
            ..Default::default()
        }
    }

    fn view(harness: &mut Harness, data: Vec<CodexTypeData>) -> ViewCodexRsp {
        let req = ViewCodexReq {
            type_data_list: data,
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_view(world, &ctx, req))
    }

    fn record_in(harness: &mut Harness, input: CodexInput) {
        harness.run(|world, player| record(world, player, input));
    }

    #[test]
    fn kill_counts_answer_0_until_the_entry_is_unlocked() {
        let mut harness = Harness::new();
        record_in(
            &mut harness,
            CodexInput::MonsterKilled { monster_id: SLIME },
        );
        record_in(
            &mut harness,
            CodexInput::MonsterKilled { monster_id: SLIME },
        );
        harness
            .world
            .get_mut::<Codex>(harness.player)
            .unwrap()
            .killed
            .insert(FISH_CODEX, 7);

        let rsp = query(&mut harness, &[FISH_CODEX, SLIME_CODEX, 1]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.codex_id_list, [FISH_CODEX, SLIME_CODEX, 1]);
        assert_eq!(rsp.be_killed_num_list, [0, 2, 0]);
        assert_eq!(rsp.be_captured_num_list, [0, 0, 0]);
    }

    #[test]
    fn an_entry_answers_its_count_type_s_own_count_in_the_list_the_page_reads() {
        let mut harness = Harness::new();
        let inputs = [
            CodexInput::MonsterKilled { monster_id: SLIME },
            CodexInput::MonsterKilled { monster_id: BIRD },
            CodexInput::AnimalNetted { monster_id: BIRD },
            CodexInput::AnimalNetted { monster_id: BIRD },
            CodexInput::AnimalCaptured { monster_id: BIRD },
            CodexInput::FishCaught { monster_id: FISH },
        ];
        for input in inputs {
            record_in(&mut harness, input);
        }

        let rsp = query(&mut harness, &[SLIME_CODEX, BIRD_CODEX, FISH_CODEX]);

        assert_eq!(rsp.be_killed_num_list, [1, 2, 1]);
        assert_eq!(rsp.be_captured_num_list, [0, 2, 1]);
    }

    #[test]
    fn a_repeated_codex_id_fails_the_query() {
        let mut harness = Harness::new();

        let rsp = query(&mut harness, &[SLIME_CODEX, SLIME_CODEX]);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(rsp.codex_id_list.is_empty());
    }

    #[test]
    fn viewing_marks_only_unlocked_unviewed_ids() {
        let mut harness = Harness::new();
        record_in(&mut harness, CodexInput::AnimalSeen { monster_id: BIRD });
        record_in(
            &mut harness,
            CodexInput::MonsterKilled { monster_id: SLIME },
        );

        let first = view(
            &mut harness,
            vec![type_data(ProtoCodexType::ANIMAL, &[BIRD_CODEX, FISH_CODEX])],
        );
        let again = view(
            &mut harness,
            vec![type_data(
                ProtoCodexType::ANIMAL,
                &[BIRD_CODEX, SLIME_CODEX],
            )],
        );

        assert_eq!(first.retcode, Retcode::SUCC.0);
        assert_eq!(first.type_data_list[0].codex_id_list, [BIRD_CODEX]);
        assert_eq!(first.type_data_list[0].have_viewed_list, [true]);
        assert_eq!(again.type_data_list[0].codex_id_list, [SLIME_CODEX]);
        let codex = harness.world.get::<Codex>(harness.player).unwrap();
        let animal = &codex.types[&CodexType::Animal];
        assert_eq!(animal.viewed.len(), 2);
    }

    fn tip_state(harness: &Harness) -> PushTipsState {
        let tips = harness.world.get::<PushTips>(harness.player);
        tips.map_or(PushTipsState::None, |tips| tips.state(TIP))
    }

    #[test]
    fn viewing_an_unread_tutorial_reads_it_and_pays_its_reward() {
        let mut harness = Harness::new();
        harness.run(|world, player| push_tips::start(world, player, &[TIP]));

        let first = view(
            &mut harness,
            vec![type_data(ProtoCodexType::PUSHTIPS, &[TIP_CODEX])],
        );
        let again = view(
            &mut harness,
            vec![type_data(ProtoCodexType::PUSHTIPS, &[TIP_CODEX])],
        );

        assert_eq!(first.type_data_list[0].codex_id_list, [TIP_CODEX]);
        assert_eq!(first.push_tips_read_list, [TIP]);
        assert_eq!(first.push_tips_reward_list, [TIP]);
        assert_eq!(tip_state(&harness), PushTipsState::Finish);
        assert_eq!(harness.count(GEM), 1);
        assert!(again.type_data_list[0].codex_id_list.is_empty());
        assert!(again.push_tips_reward_list.is_empty());
        assert_eq!(harness.count(GEM), 1);
    }

    #[test]
    fn viewed_tutorials_list_newest_first_in_the_reply_and_the_full_notify() {
        let mut harness = Harness::new();
        harness.run(|world, player| push_tips::start(world, player, &[TIP, BARE_TIP]));

        let first = view(
            &mut harness,
            vec![type_data(ProtoCodexType::PUSHTIPS, &[TIP_CODEX])],
        );
        let second = view(
            &mut harness,
            vec![type_data(ProtoCodexType::PUSHTIPS, &[BARE_TIP_CODEX])],
        );
        harness.sent();
        harness.run(notify_all);

        assert_eq!(first.recent_viewed_pushtips_list, [TIP_CODEX]);
        assert_eq!(
            second.recent_viewed_pushtips_list,
            [BARE_TIP_CODEX, TIP_CODEX]
        );
        let full: Vec<CodexDataFullNotify> = harness.sent_of();
        assert_eq!(
            full[0].recent_viewed_pushtips_list,
            [BARE_TIP_CODEX, TIP_CODEX]
        );
    }

    #[test]
    fn one_finished_tutorial_in_a_view_refuses_every_reward_but_still_reads() {
        let mut harness = Harness::new();
        harness.run(|world, player| push_tips::start(world, player, &[TIP, BARE_TIP]));
        harness
            .run(|world, player| push_tips::take_reward(world, player, &[BARE_TIP]))
            .unwrap();

        let rsp = view(
            &mut harness,
            vec![type_data(
                ProtoCodexType::PUSHTIPS,
                &[TIP_CODEX, BARE_TIP_CODEX],
            )],
        );

        assert_eq!(
            rsp.type_data_list[0].codex_id_list,
            [TIP_CODEX, BARE_TIP_CODEX]
        );
        assert_eq!(rsp.type_data_list[0].have_viewed_list, [true, true]);
        assert_eq!(rsp.push_tips_read_list, [TIP]);
        assert!(rsp.push_tips_reward_list.is_empty());
        assert_eq!(tip_state(&harness), PushTipsState::Read);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn the_full_notify_lists_unviewed_then_viewed_ids() {
        let mut harness = Harness::new();
        record_in(
            &mut harness,
            CodexInput::MonsterKilled { monster_id: SLIME },
        );
        record_in(&mut harness, CodexInput::AnimalSeen { monster_id: BIRD });
        record_in(
            &mut harness,
            CodexInput::WeaponPromoted {
                item: SWORD,
                promote_level: 2,
            },
        );
        view(
            &mut harness,
            vec![type_data(ProtoCodexType::ANIMAL, &[SLIME_CODEX])],
        );
        let mut codex = harness.world.get_mut::<Codex>(harness.player).unwrap();
        codex
            .types
            .get_mut(&CodexType::Animal)
            .unwrap()
            .unlocked
            .insert(1);
        codex.last_read_push_tip = Some((TIP_CODEX, 6));
        harness.sent();

        harness.run(notify_all);

        let full: Vec<CodexDataFullNotify> = harness.sent_of();
        assert_eq!(full.len(), 1);
        let animal = full[0]
            .type_data_list
            .iter()
            .find(|data| data.r#type == ProtoCodexType::ANIMAL)
            .unwrap();
        assert_eq!(animal.codex_id_list, [BIRD_CODEX, SLIME_CODEX]);
        assert_eq!(animal.have_viewed_list, [false, true]);
        let weapon = full[0]
            .type_data_list
            .iter()
            .find(|data| data.r#type == ProtoCodexType::WEAPON)
            .unwrap();
        assert!(weapon.codex_id_list.is_empty());
        assert_eq!(weapon.weapon_max_promote_level_map[&SWORD_CODEX], 2);
        assert_eq!(full[0].last_read_pushtips_codex_id, TIP_CODEX);
        assert_eq!(full[0].last_read_pushtips_type_id, 6);
    }

    #[test]
    fn set_read_needs_an_unlocked_push_tip_entry() {
        let mut harness = Harness::new();
        let set = |harness: &mut Harness, codex_id| {
            let req = SetCodexPushtipsReadReq {
                type_id: 6,
                codex_id,
                ..Default::default()
            };
            let ctx = harness.ctx();
            harness.run(|world, _| on_set_read(world, &ctx, req))
        };

        let locked = set(&mut harness, TIP_CODEX);
        record_in(&mut harness, CodexInput::PushTipsAdded { push_tip_id: TIP });
        let unknown = set(&mut harness, 1);
        let read = set(&mut harness, TIP_CODEX);

        assert_eq!(locked.retcode, Retcode::FAIL.0);
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
        assert_eq!(read.retcode, Retcode::SUCC.0);
        assert_eq!((read.codex_id, read.type_id), (TIP_CODEX, 6));
        let codex = harness.world.get::<Codex>(harness.player).unwrap();
        assert_eq!(codex.last_read_push_tip, Some((TIP_CODEX, 6)));
    }
}
