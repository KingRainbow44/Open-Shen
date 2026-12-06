//! Engine packs, views and operations as the base client's GCG messages.

use std::collections::BTreeMap;

use open_shen_gcg_engine::{
    CardCatalog, CardGuid, CardPreview, CardSnapshot, CardTag, Controller, Cost, CostKind,
    CostRevise, DICE_MAX, DamageElement, DieFace, Duel, DuelTime, HpChange, HpChangeKind, Msg,
    Operation, Pack, Phase, PreviewCard, PreviewResult, ReactionPreview, Reason, SkillId,
    SkillPreview, SwitchPreview, TokenPreview, Zone,
};
use open_shen_proto::game::{
    Discover, GCGActionType, GCGAttackCostInfo, GCGCard, GCGChangeOnstageInfo,
    GCGClientPerformType, GCGControllerShowInfo, GCGCostReviseInfo, GCGDamageDetail,
    GCGDiceSideType, GCGDuel, GCGDuelChallenge, GCGEndReason, GCGGameBriefData,
    GCGGameBusinessType, GCGIntentionChangeType, GCGMessage, GCGMessagePack, GCGMessagePackNotify,
    GCGMsgAddCards, GCGMsgAddDice, GCGMsgCardHenshin, GCGMsgCardUpdate, GCGMsgChangeCharacterIndex,
    GCGMsgCharDie, GCGMsgClientPerform, GCGMsgCostDice, GCGMsgCostRevise, GCGMsgDiceReroll,
    GCGMsgDiceRoll, GCGMsgDiscoverEnd, GCGMsgDiscoverRefresh, GCGMsgDiscoverRefreshCount,
    GCGMsgDuelDataChange, GCGMsgElementMasteryChange, GCGMsgGameOver, GCGMsgModifyAdd,
    GCGMsgModifyRemove, GCGMsgMoveCard, GCGMsgNewCard, GCGMsgNoDamageSkillResult, GCGMsgOpTimer,
    GCGMsgPVEIntention, GCGMsgPVEIntentionChange, GCGMsgPVEIntentionInfo, GCGMsgPass,
    GCGMsgPhaseChange, GCGMsgReactionBegin, GCGMsgReactionEnd, GCGMsgRemoveCards,
    GCGMsgSelectOnStage, GCGMsgSelectOnStageByEffect, GCGMsgSkillResult, GCGMsgTokenChange,
    GCGMsgUpdateController, GCGMsgUseSkill, GCGMsgUseSkillEnd, GCGMsgWaitingListChange, GCGOpTimer,
    GCGOperation, GCGPVEIntention, GCGPhase, GCGPhaseDetail, GCGPhaseType, GCGPlayCardCostInfo,
    GCGPlayerBriefData, GCGPlayerField, GCGReason, GCGSelectOnStageCostInfo, GCGSkillHpChangeType,
    GCGSkillPreviewCardInfo, GCGSkillPreviewElementReactionInfo, GCGSkillPreviewHpInfo,
    GCGSkillPreviewInfo, GCGSkillPreviewNotify, GCGSkillPreviewOnstageChangeInfo,
    GCGSkillPreviewPlayCardInfo, GCGSkillPreviewReactionInfo, GCGSkillPreviewTargetInfo,
    GCGSkillPreviewTokenChangeInfo, GCGSkillPreviewTokenInfo, GCGToken, GCGWaitingCharacter,
    GCGZone, GCGZoneType, ProfilePicture, Uint32Pair, gcg_message, gcg_operation, gcg_phase_detail,
};
use open_shen_transport::proto::GcgDuelChallenge;

/// Who sits in a seat, as the brief and the duel's show info name them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SeatShow {
    pub(crate) uid: u32,
    pub(crate) nickname: String,
    pub(crate) head_avatar_id: u32,
    pub(crate) head_costume_id: u32,
    /// The player's level challenges its bag cannot take; multi only carries them.
    pub(crate) forbid_finish_challenges: Vec<u32>,
    /// Shown in the duel and updated through it; official `challenge_type_2_challenge_map_`.
    pub(crate) challenges: Vec<GcgDuelChallenge>,
}

/// What `GCGGameBriefData` and `GCGDuel` say about the room rather than the board.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RoomMeta {
    pub(crate) duel_id: u32,
    pub(crate) verify_code: u32,
    pub(crate) business: u32,
    pub(crate) game_id: u32,
    /// Indexed by `Controller::index`; an AI seat shows uid 0.
    pub(crate) seats: [SeatShow; 2],
    /// Wall clock milliseconds at `DuelTime(0)`; the client's timers read wall time.
    pub(crate) epoch_ms: u64,
}

/// The one challenge type a duel updates as it goes; the rest are judged at the settle.
const ROUND_NUM: &str = "GCG_CHALLENGE_ROUND_NUM";

/// Official `GCGChallengeRoundNum::updateProgress`: the round; other types stay at 0.
pub(crate) fn challenge_progress(challenge: &GcgDuelChallenge, round: u32) -> u32 {
    match challenge.challenge_type.as_str() {
        ROUND_NUM => round,
        _ => 0,
    }
}

/// Official `GCGChallenge::toClient`.
pub(crate) fn duel_challenge(challenge: &GcgDuelChallenge, round: u32) -> GCGDuelChallenge {
    GCGDuelChallenge {
        challenge_id: challenge.id,
        cur_progress: challenge_progress(challenge, round),
        total_progress: challenge.progress,
        ..GCGDuelChallenge::default()
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum WireError {
    #[error("operation has no op set")]
    Empty,
    #[error("operation {0} is not supported")]
    Unsupported(&'static str),
    #[error("card guid 0")]
    ZeroGuid,
}

/// One notify for `packs`, already rendered for its viewer.
pub(crate) fn pack_notify(
    packs: &[Pack],
    catalog: &CardCatalog,
    epoch_ms: u64,
    server_seq: u32,
) -> GCGMessagePackNotify {
    GCGMessagePackNotify {
        msg_pack_list: packs
            .iter()
            .map(|pack| message_pack(pack, catalog, epoch_ms))
            .collect(),
        server_seq,
        ..GCGMessagePackNotify::default()
    }
}

pub(crate) fn message_pack(pack: &Pack, catalog: &CardCatalog, epoch_ms: u64) -> GCGMessagePack {
    GCGMessagePack {
        msg_list: pack
            .msgs
            .iter()
            .map(|msg| GCGMessage {
                message: Some(message(msg, catalog, epoch_ms)),
                ..GCGMessage::default()
            })
            .collect(),
        action_type: GCGActionType(enum_value(pack.action.wire())),
        controller_id: pack.controller.map_or(0, Controller::wire),
        ..GCGMessagePack::default()
    }
}

fn message(msg: &Msg, catalog: &CardCatalog, epoch_ms: u64) -> gcg_message::Message {
    use gcg_message::Message as Out;

    match msg {
        Msg::PhaseChange {
            before,
            after,
            allowed,
            offered,
            can_refresh,
        } => Out::PhaseChange(GCGMsgPhaseChange {
            before_phase: phase(*before),
            after_phase: phase(*after),
            allow_controller_list: allowed_list(allowed),
            allow_controller_map: allowed_map(allowed),
            detail: (!offered.is_empty()).then(|| discover(offered, *can_refresh)),
            ..GCGMsgPhaseChange::default()
        }),
        Msg::AddCards {
            controller,
            zone,
            cards,
            reason,
            pos,
        } => Out::AddCards(GCGMsgAddCards {
            card_guid_list: guids(cards),
            zone: zone_type(*zone),
            controller_id: controller.wire(),
            pos: *pos,
            reason: GCGReason(enum_value(reason.wire())),
            ..GCGMsgAddCards::default()
        }),
        Msg::RemoveCards {
            controller,
            zone,
            cards,
            reason,
        } => Out::RemoveCards(GCGMsgRemoveCards {
            card_guid_list: guids(cards),
            controller_id: controller.wire(),
            reason: GCGReason(enum_value(reason.wire())),
            zone: zone_type(*zone),
            ..GCGMsgRemoveCards::default()
        }),
        Msg::MoveCard {
            controller,
            from,
            to,
            cards,
            failed,
            reason,
        } => Out::MoveCard(GCGMsgMoveCard {
            fail_guid_list: guids(failed),
            card_guid_list: guids(cards),
            to: zone_type(*to),
            reason: GCGReason(enum_value(reason.wire())),
            controller_id: controller.wire(),
            from: zone_type(*from),
            ..GCGMsgMoveCard::default()
        }),
        Msg::NewCard { card } => Out::NewCard(GCGMsgNewCard {
            card: Some(shown_card(card, catalog)),
            ..GCGMsgNewCard::default()
        }),
        Msg::CardUpdate { card } => Out::CardUpdate(GCGMsgCardUpdate {
            card: Some(shown_card(card, catalog)),
            ..GCGMsgCardUpdate::default()
        }),
        Msg::CardHenshin { card, skills } => Out::CardHenshin(GCGMsgCardHenshin {
            card: Some(GCGCard {
                skill_id_list: skills.iter().map(|skill| skill.0).collect(),
                ..shown_card(card, catalog)
            }),
            ..GCGMsgCardHenshin::default()
        }),
        Msg::SelectOnStage {
            controller,
            card,
            reason,
        } => Out::SelectOnStage(GCGMsgSelectOnStage {
            reason: GCGReason(enum_value(reason.wire())),
            controller_id: controller.wire(),
            card_guid: card.get(),
            ..GCGMsgSelectOnStage::default()
        }),
        Msg::SelectOnStageByEffect {
            controller,
            card,
            skill,
        } => Out::SelectOnStageByEffect(GCGMsgSelectOnStageByEffect {
            controller_id: controller.wire(),
            skill_id: skill.0,
            card_guid: card.get(),
            ..GCGMsgSelectOnStageByEffect::default()
        }),
        Msg::DiceRoll {
            controller,
            faces,
            count,
        } => Out::DiceRoll(GCGMsgDiceRoll {
            dice_side_list: sides(faces),
            controller_id: controller.wire(),
            dice_num: *count,
            ..GCGMsgDiceRoll::default()
        }),
        Msg::DiceReroll {
            controller,
            selected,
            faces,
        } => Out::DiceReroll(GCGMsgDiceReroll {
            dice_side_list: slot_sides(faces),
            select_dice_index_list: selected.clone(),
            controller_id: controller.wire(),
            ..GCGMsgDiceReroll::default()
        }),
        Msg::CostDice {
            controller,
            selected,
            reason,
        } => Out::CostDice(GCGMsgCostDice {
            select_dice_index_list: selected.clone(),
            controller_id: controller.wire(),
            reason: GCGReason(enum_value(reason.wire())),
            ..GCGMsgCostDice::default()
        }),
        Msg::AddDice {
            controller,
            before,
            after,
            reason,
        } => Out::AddDice(GCGMsgAddDice {
            before_dice_map: match reason {
                Reason::Gm => side_map(before, |_, _| true),
                _ => side_map(before, |slot, _| changed(before, after, slot)),
            },
            // Only the dice owner gets an `AddDice`; the opponent's copy is a `DiceCount`.
            dice_map: match reason {
                Reason::Gm => every_slot(after),
                _ => side_map(after, |slot, face| !before.contains(&(slot, face))),
            },
            change_count: count_change(before.len(), after.len()),
            controller_id: controller.wire(),
            reason: GCGReason(enum_value(reason.wire())),
            ..GCGMsgAddDice::default()
        }),
        Msg::DiceCount {
            controller,
            before,
            after,
            reason,
        } => Out::AddDice(GCGMsgAddDice {
            change_count: count_change(*before, *after),
            controller_id: controller.wire(),
            reason: GCGReason(enum_value(reason.wire())),
            ..GCGMsgAddDice::default()
        }),
        Msg::TokenChange {
            card,
            token,
            before,
            after,
            reason,
        } => Out::TokenChange(GCGMsgTokenChange {
            before: token_value(*before),
            card_guid: card.get(),
            reason: GCGReason(enum_value(reason.wire())),
            after: token_value(*after),
            token_type: token.0,
            ..GCGMsgTokenChange::default()
        }),
        Msg::UseSkill { card, skill } => Out::UseSkill(GCGMsgUseSkill {
            skill_id: skill.0,
            card_guid: card.get(),
            ..GCGMsgUseSkill::default()
        }),
        Msg::UseSkillEnd { card, skill } => Out::UseSkillEnd(GCGMsgUseSkillEnd {
            card_guid: card.get(),
            skill_id: skill.0,
            ..GCGMsgUseSkillEnd::default()
        }),
        Msg::SkillResult {
            seq,
            from_seq,
            source,
            target,
            skill,
            element,
            damage,
            hp_before,
            hp_after,
            details,
        } => Out::SkillResult(GCGMsgSkillResult {
            detail_list: details
                .iter()
                .map(|detail| GCGDamageDetail {
                    skill_id: detail.skill.0,
                    card_guid: detail.card.map_or(0, CardGuid::get),
                    ..GCGDamageDetail::default()
                })
                .collect(),
            from_result_seq: *from_seq,
            last_hp: *hp_after,
            result_seq: *seq,
            before_hp: *hp_before,
            skill_id: skill.0,
            target_card_guid: target.get(),
            damage: *damage,
            effect_element: damage_element(*element),
            src_card_guid: source.get(),
            ..GCGMsgSkillResult::default()
        }),
        Msg::NoDamageSkillResult {
            seq,
            from_seq,
            source,
            target,
            skill,
            element,
            reaction,
        } => Out::NoDamageSkillResult(GCGMsgNoDamageSkillResult {
            detail_list: vec![GCGDamageDetail {
                skill_id: reaction.0,
                ..GCGDamageDetail::default()
            }],
            target_card_guid: target.get(),
            effect_element: damage_element(*element),
            skill_id: skill.0,
            src_card_guid: source.get(),
            result_seq: *seq,
            from_result_seq: *from_seq,
            ..GCGMsgNoDamageSkillResult::default()
        }),
        Msg::ReactionBegin { card, skill } => Out::ReactionBegin(GCGMsgReactionBegin {
            skill_id: skill.0,
            card_guid: card.get(),
            ..GCGMsgReactionBegin::default()
        }),
        Msg::ReactionEnd { skill } => Out::ReactionEnd(GCGMsgReactionEnd {
            skill_id: skill.0,
            ..GCGMsgReactionEnd::default()
        }),
        Msg::ModifyAdd {
            controller,
            owner,
            cards,
            reason,
            pos,
        } => Out::ModifyAdd(GCGMsgModifyAdd {
            card_guid_list: guids(cards),
            controller_id: controller.wire(),
            reason: GCGReason(enum_value(reason.wire())),
            owner_card_guid: owner.get(),
            pos: *pos,
            ..GCGMsgModifyAdd::default()
        }),
        Msg::ModifyRemove {
            controller,
            owner,
            cards,
            reason,
        } => Out::ModifyRemove(GCGMsgModifyRemove {
            card_guid_list: guids(cards),
            reason: GCGReason(enum_value(reason.wire())),
            controller_id: controller.wire(),
            owner_card_guid: owner.get(),
            ..GCGMsgModifyRemove::default()
        }),
        Msg::Pass { controller } => Out::Pass(GCGMsgPass {
            controller_id: controller.wire(),
            ..GCGMsgPass::default()
        }),
        Msg::UpdateController { allowed } => Out::UpdateController(GCGMsgUpdateController {
            allow_controller_list: allowed_list(allowed),
            allow_controller_map: allowed_map(allowed),
            ..GCGMsgUpdateController::default()
        }),
        Msg::DuelDataChange { round } => Out::DuelDataChange(GCGMsgDuelDataChange {
            round: *round,
            ..GCGMsgDuelDataChange::default()
        }),
        Msg::ClientPerform { kind, params } => Out::ClientPerform(GCGMsgClientPerform {
            param_list: params.clone(),
            perform_type: GCGClientPerformType(enum_value(kind.wire())),
            ..GCGMsgClientPerform::default()
        }),
        Msg::CharDie { controller, card } => Out::CharDie(GCGMsgCharDie {
            controller_id: controller.wire(),
            card_guid: card.get(),
            ..GCGMsgCharDie::default()
        }),
        Msg::WaitingListChange {
            controller,
            cur_index,
        } => Out::WaitingListChange(GCGMsgWaitingListChange {
            controller_id: controller.wire(),
            cur_index: *cur_index,
            ..GCGMsgWaitingListChange::default()
        }),
        Msg::OpTimer {
            controller,
            phase: timed,
            begin,
            deadline,
        } => Out::OpTimer(op_timer(*controller, *timed, *begin, *deadline, epoch_ms)),
        Msg::GameOver { winner, reason } => Out::GameOver(GCGMsgGameOver {
            end_reason: GCGEndReason(enum_value(reason.wire())),
            win_controller_id: winner.map_or(0, Controller::wire),
            ..GCGMsgGameOver::default()
        }),
        Msg::PveIntentionInfo { intentions } => Out::PveIntentionInfo(intention_info(intentions)),
        Msg::PveIntentionChange { removed } => Out::PveIntentionChange(intention_change(removed)),
        Msg::CostRevise { controller, revise } => Out::CostRevise(GCGMsgCostRevise {
            cost_revise: revise.as_ref().map(cost_revise),
            controller_id: controller.wire(),
            ..GCGMsgCostRevise::default()
        }),
        Msg::DiscoverRefresh {
            controller,
            offered,
            count,
        } => Out::DiscoverRefresh(GCGMsgDiscoverRefresh {
            guid_list: guids(offered),
            refresh_count: *count,
            controller_id: controller.wire(),
            ..GCGMsgDiscoverRefresh::default()
        }),
        Msg::CharacterOrder {
            controller,
            characters,
        } => Out::ChangeCharacterIndex(GCGMsgChangeCharacterIndex {
            new_character_index_list: guids(characters),
            controller_id: controller.wire(),
            ..GCGMsgChangeCharacterIndex::default()
        }),
        Msg::DiscoverRefreshCount { controller, count } => {
            Out::DiscoverRefreshCount(GCGMsgDiscoverRefreshCount {
                controller_id: controller.wire(),
                refresh_count: *count,
                ..GCGMsgDiscoverRefreshCount::default()
            })
        }
        Msg::DiscoverEnd { controller, card } => Out::DiscoverEnd(GCGMsgDiscoverEnd {
            controller_id: controller.wire(),
            card_guid: card.get(),
            ..GCGMsgDiscoverEnd::default()
        }),
        Msg::ElementMasteryChange { controller, value } => {
            Out::ElementMasteryChange(GCGMsgElementMasteryChange {
                controller_id: controller.wire(),
                value: *value,
                ..GCGMsgElementMasteryChange::default()
            })
        }
    }
}

/// Official `GCGMsgPVEIntentionInfo::toClient`: keyed by guid, each value naming it again.
fn intention_info(intentions: &[(CardGuid, Vec<SkillId>)]) -> GCGMsgPVEIntentionInfo {
    GCGMsgPVEIntentionInfo {
        intention_map: intentions
            .iter()
            .map(|(card, skills)| (card.get(), msg_intention(*card, skills)))
            .collect(),
        ..GCGMsgPVEIntentionInfo::default()
    }
}

fn intention_change(removed: &[(CardGuid, Vec<SkillId>)]) -> GCGMsgPVEIntentionChange {
    GCGMsgPVEIntentionChange {
        change_intention_list: removed
            .iter()
            .map(|(card, skills)| msg_intention(*card, skills))
            .collect(),
        change_type: GCGIntentionChangeType::RM,
        ..GCGMsgPVEIntentionChange::default()
    }
}

fn msg_intention(card: CardGuid, skills: &[SkillId]) -> GCGMsgPVEIntention {
    GCGMsgPVEIntention {
        card_guid: card.get(),
        skill_id_list: skills.iter().map(|skill| skill.0).collect(),
        ..GCGMsgPVEIntention::default()
    }
}

/// Official `GCGMonsterController::toClient`: both sides' current intentions.
fn intention_list(duel: &Duel) -> Vec<GCGPVEIntention> {
    let mut list = Vec::new();
    for controller in Controller::ALL {
        for (card, skills) in &duel.field(controller).intentions {
            list.push(GCGPVEIntention {
                card_guid: card.get(),
                skill_id_list: skills.iter().map(|skill| skill.0).collect(),
                ..GCGPVEIntention::default()
            });
        }
    }

    list
}

/// 7.2 reads only the pair lists; official 3.4 filled only the maps, which 7.2 dropped.
fn cost_revise(revise: &CostRevise) -> GCGCostReviseInfo {
    GCGCostReviseInfo {
        select_on_stage_cost_list: revise
            .switches
            .iter()
            .map(|(card, cost)| GCGSelectOnStageCostInfo {
                cost_list: vec![switch_pair(cost)],
                card_guid: card.get(),
                ..GCGSelectOnStageCostInfo::default()
            })
            .collect(),
        attack_cost_list: revise
            .skills
            .iter()
            .map(|(skill, cost)| GCGAttackCostInfo {
                cost_list: cost_pairs(cost),
                skill_id: skill.0,
                ..GCGAttackCostInfo::default()
            })
            .collect(),
        is_can_attack: revise.can_attack,
        can_use_hand_card_id_list: revise.usable_cards.iter().map(|card| card.0).collect(),
        play_card_cost_list: revise
            .cards
            .iter()
            .map(|(card, cost)| GCGPlayCardCostInfo {
                cost_list: cost_pairs(cost),
                card_guid: card.get(),
                ..GCGPlayCardCostInfo::default()
            })
            .collect(),
        can_use_skill_id_list: revise.usable_skills.iter().map(|skill| skill.0).collect(),
        reboot_dice_side_list: revise
            .tunes
            .iter()
            .map(|(card, face)| Uint32Pair {
                key: card.get(),
                value: face.wire(),
                ..Uint32Pair::default()
            })
            .collect(),
        ..GCGCostReviseInfo::default()
    }
}

/// Official `getCostRevise` keeps a switch's unaligned count even at 0.
fn switch_pair(cost: &Cost) -> Uint32Pair {
    let count = u32::try_from(cost.dice_count()).unwrap_or(u32::MAX);

    Uint32Pair {
        key: CostKind::Unaligned.wire(),
        value: count,
        ..Uint32Pair::default()
    }
}

/// Official `getCostRevise` leaves out a zero count.
fn cost_pairs(cost: &Cost) -> Vec<Uint32Pair> {
    cost.0
        .iter()
        .filter(|item| item.count > 0)
        .map(|item| Uint32Pair {
            key: item.kind.wire(),
            value: u32::from(item.count),
            ..Uint32Pair::default()
        })
        .collect()
}

/// A stop (official `tryStop`) carries only its controller and a zero deadline.
fn op_timer(
    controller: Controller,
    timed: Phase,
    begin: DuelTime,
    deadline: DuelTime,
    epoch_ms: u64,
) -> GCGMsgOpTimer {
    if deadline == DuelTime(0) {
        return GCGMsgOpTimer {
            controller_id: controller.wire(),
            ..GCGMsgOpTimer::default()
        };
    }

    GCGMsgOpTimer {
        time_stamp: epoch_ms + deadline.0,
        controller_id: controller.wire(),
        phase: phase(timed),
        begin_time: epoch_ms + begin.0,
        ..GCGMsgOpTimer::default()
    }
}

/// Official `doSpecificControllerSkillPreview`'s notify.
pub(crate) fn skill_preview_notify(preview: &SkillPreview) -> GCGSkillPreviewNotify {
    let skill_preview_list: Vec<GCGSkillPreviewInfo> = preview
        .skills
        .iter()
        .map(|(skill, result)| GCGSkillPreviewInfo {
            skill_id: skill.0,
            ..preview_info(result)
        })
        .collect();
    // 7.2 reads only this copy, keyed by skill and target; 0 is a skill with no target choice.
    let skill_target_preview_list = skill_preview_list
        .iter()
        .map(|info| GCGSkillPreviewTargetInfo {
            skill_preview_info: Some(info.clone()),
            ..GCGSkillPreviewTargetInfo::default()
        })
        .collect();

    GCGSkillPreviewNotify {
        skill_preview_list,
        skill_target_preview_list,
        change_onstage_preview_list: preview.switches.iter().map(switch_preview).collect(),
        play_card_list: preview.cards.iter().map(card_preview).collect(),
        onstage_card_guid: preview.active.get(),
        controller_id: preview.controller.wire(),
        ..GCGSkillPreviewNotify::default()
    }
}

fn card_preview(option: &CardPreview) -> GCGSkillPreviewPlayCardInfo {
    GCGSkillPreviewPlayCardInfo {
        play_card_info: Some(preview_info(&option.result)),
        hand_card_guid: option.card.get(),
        target_card_guid: option.target.get(),
        ..GCGSkillPreviewPlayCardInfo::default()
    }
}

fn switch_preview(option: &SwitchPreview) -> GCGChangeOnstageInfo {
    GCGChangeOnstageInfo {
        change_onstage_preview_info: Some(preview_info(&option.result)),
        is_quick: option.quick,
        card_guid: option.to.get(),
        ..GCGChangeOnstageInfo::default()
    }
}

/// Official `GCGSkillPreviewInfo::toClient`; `extra_info` stays empty.
fn preview_info(result: &PreviewResult) -> GCGSkillPreviewInfo {
    GCGSkillPreviewInfo {
        reaction_info_map: result
            .reactions
            .iter()
            .map(|(card, reaction)| (card.get(), reaction_info(reaction)))
            .collect(),
        card_token_change_map: result
            .tokens
            .iter()
            .map(|(card, tokens)| (card.get(), token_changes(tokens)))
            .collect(),
        hp_info_map: result
            .hp
            .iter()
            .map(|(card, change)| (card.get(), hp_info(change)))
            .collect(),
        rm_card_list: result.removed.iter().map(preview_card).collect(),
        change_onstage_character_list: result
            .switched
            .iter()
            .map(|(before, after)| GCGSkillPreviewOnstageChangeInfo {
                source_onstage_card_guid: before.get(),
                target_onstage_card_guid: after.get(),
                ..GCGSkillPreviewOnstageChangeInfo::default()
            })
            .collect(),
        add_card_list: result.added.iter().map(preview_card).collect(),
        ..GCGSkillPreviewInfo::default()
    }
}

/// Official pairs the consumed element as the source and the incoming one as the target.
fn reaction_info(reaction: &ReactionPreview) -> GCGSkillPreviewElementReactionInfo {
    GCGSkillPreviewElementReactionInfo {
        source_list: reaction.kept.iter().map(|token| token.0).collect(),
        fresh_list: reaction.fresh.iter().map(|token| token.0).collect(),
        reaction_list: reaction
            .reactions
            .iter()
            .map(|(consumed, incoming)| GCGSkillPreviewReactionInfo {
                source_element: consumed.0,
                target_element: incoming.0,
                ..GCGSkillPreviewReactionInfo::default()
            })
            .collect(),
        ..GCGSkillPreviewElementReactionInfo::default()
    }
}

fn token_changes(tokens: &[TokenPreview]) -> GCGSkillPreviewTokenChangeInfo {
    GCGSkillPreviewTokenChangeInfo {
        token_change_list: tokens
            .iter()
            .map(|change| GCGSkillPreviewTokenInfo {
                before_value: token_value(change.before),
                after_value: token_value(change.after),
                token_type: change.token.0,
                ..GCGSkillPreviewTokenInfo::default()
            })
            .collect(),
        ..GCGSkillPreviewTokenChangeInfo::default()
    }
}

fn hp_info(change: &HpChange) -> GCGSkillPreviewHpInfo {
    let change_type = match change.kind() {
        HpChangeKind::Damage => GCGSkillHpChangeType::DAMAGE,
        HpChangeKind::Heal => GCGSkillHpChangeType::HEAL,
    };

    GCGSkillPreviewHpInfo {
        hp_change_value: change.value(),
        change_type,
        ..GCGSkillPreviewHpInfo::default()
    }
}

fn preview_card(card: &PreviewCard) -> GCGSkillPreviewCardInfo {
    GCGSkillPreviewCardInfo {
        zone_type: zone_type(card.zone),
        card_guid: card.guid.get(),
        owner_card_guid: card.owner.map_or(0, CardGuid::get),
        controller_id: card.controller.wire(),
        card_id: card.id.0,
        ..GCGSkillPreviewCardInfo::default()
    }
}

/// The opponent's duel as `viewer` sees it, for `GCGAskDuelRsp`; `allowed` is the phase's.
pub(crate) fn duel_snapshot(
    duel: &Duel,
    catalog: &CardCatalog,
    viewer: Controller,
    meta: &RoomMeta,
    server_seq: u32,
    allowed: &[Controller],
) -> GCGDuel {
    let view = duel.view(viewer);
    let field_list = view
        .fields
        .iter()
        .map(|field| GCGPlayerField {
            hand_zone: Some(zone(&field.hand)),
            on_stage_zone: Some(zone(&field.combat_statuses)),
            summon_zone: Some(zone(&field.summons)),
            character_zone: Some(zone(&field.characters)),
            modify_zone_map: modify_zones(duel, &field.characters),
            dice_side_list: slot_sides(&field.dice),
            assist_zone: Some(zone(&field.supports)),
            controller_id: field.controller.wire(),
            deck_card_num: count(field.deck_count),
            field_show_id: field.field_show,
            card_back_show_id: field.card_back,
            is_passed: field.passed,
            dice_count: count(field.dice_count),
            on_stage_character_guid: field.active.map_or(0, CardGuid::get),
            waiting_list: field
                .reserve
                .iter()
                .map(|card| GCGWaitingCharacter {
                    card_id: card.id.0,
                    cond_count: card.cond_count,
                    ..GCGWaitingCharacter::default()
                })
                .collect(),
            refresh_count: field.discover_refreshes,
            ..GCGPlayerField::default()
        })
        .collect();
    let op_timer_list = view
        .timers
        .iter()
        .map(|timer| GCGOpTimer {
            begin_time: meta.epoch_ms + timer.begin.0,
            time_stamp: meta.epoch_ms + timer.deadline.0,
            controller_id: timer.controller.wire(),
            ..GCGOpTimer::default()
        })
        .collect();
    let phase_info = GCGPhase {
        allow_controller_map: allowed_map(allowed),
        phase_type: phase(view.phase),
        ..GCGPhase::default()
    };

    GCGDuel {
        card_list: view
            .cards
            .iter()
            .map(|card| shown_card(card, catalog))
            .collect(),
        show_info_list: show_infos(meta),
        phase: Some(phase_info),
        field_list,
        cost_revise: Some(cost_revise(&duel.cost_revise(catalog, viewer))),
        op_timer_list,
        round: view.round,
        game_id: meta.game_id,
        server_seq,
        cur_controller_id: view.current.wire(),
        controller_id: viewer.wire(),
        business_type: GCGGameBusinessType(enum_value(meta.business)),
        forbid_finish_challenge_list: meta.seats[viewer.index()].forbid_finish_challenges.clone(),
        challenge_list: meta.seats[viewer.index()]
            .challenges
            .iter()
            .map(|challenge| duel_challenge(challenge, view.round))
            .collect(),
        intention_list: intention_list(duel),
        ..GCGDuel::default()
    }
}

fn show_infos(meta: &RoomMeta) -> Vec<GCGControllerShowInfo> {
    Controller::ALL
        .into_iter()
        .map(|controller| {
            let seat = &meta.seats[controller.index()];
            GCGControllerShowInfo {
                profile_picture: Some(picture(seat)),
                nick_name: seat.nickname.clone(),
                controller_id: controller.wire(),
                ..GCGControllerShowInfo::default()
            }
        })
        .collect()
}

/// `GCGGameBriefData` for the create reply and a relog; each seat lists its characters only.
pub(crate) fn brief(
    meta: &RoomMeta,
    characters: [&[u32]; 2],
    faces: [&BTreeMap<u32, u32>; 2],
) -> GCGGameBriefData {
    let player_brief_list = Controller::ALL
        .into_iter()
        .map(|controller| {
            let seat = &meta.seats[controller.index()];
            GCGPlayerBriefData {
                profile_picture: Some(picture(seat)),
                card_id_list: characters[controller.index()].to_vec(),
                card_face_map: faces[controller.index()].clone(),
                nick_name: seat.nickname.clone(),
                controller_id: controller.wire(),
                uid: seat.uid,
                ..GCGPlayerBriefData::default()
            }
        })
        .collect();

    GCGGameBriefData {
        player_brief_list,
        game_uid: meta.duel_id,
        verify_code: meta.verify_code,
        business_type: GCGGameBusinessType(enum_value(meta.business)),
        game_id: meta.game_id,
        ..GCGGameBriefData::default()
    }
}

/// The client's operation as the engine's; a Technique is used through the engine's attack.
pub(crate) fn operation_from(op: &GCGOperation) -> Result<Operation, WireError> {
    use gcg_operation::Op;

    let Some(op) = &op.op else {
        return Err(WireError::Empty);
    };

    let operation = match op {
        Op::OpRedraw(redraw) => Operation::Redraw {
            cards: card_guids(&redraw.card_list)?,
        },
        Op::OpSelectOnStage(select) => Operation::SelectOnStage {
            character: card_guid(select.card_guid)?,
            dice: select.cost_dice_index_list.clone(),
        },
        Op::OpReroll(reroll) => Operation::Reroll {
            dice: reroll.dice_index_list.clone(),
        },
        Op::OpAttack(attack) => Operation::Attack {
            skill: SkillId(attack.skill_id),
            dice: attack.cost_dice_index_list.clone(),
        },
        Op::OpPass(_) => Operation::Pass,
        Op::OpPlayCard(play) => Operation::PlayCard {
            card: card_guid(play.card_guid)?,
            dice: play.cost_dice_index_list.clone(),
            targets: card_guids(&play.target_card_guid_list)?,
            replace: CardGuid::new(play.replace_card_guid),
        },
        Op::OpReboot(reboot) => tune(&reboot.cost_card_guid_list, &reboot.dice_index_list)?,
        Op::OpSurrender(_) => Operation::Surrender,
        Op::OpVehicle(vehicle) => Operation::Attack {
            skill: SkillId(vehicle.skill_id),
            dice: vehicle.cost_dice_index_list.clone(),
        },
        Op::OpDiscover(discover) => Operation::Discover {
            card: card_guid(discover.card_guid)?,
        },
        Op::OpDiscoverRefresh(_) => Operation::DiscoverRefresh,
        Op::OpChangeCharacterIndex(reorder) => Operation::ChangeCharacterIndex {
            characters: reorder
                .new_character_index_list
                .iter()
                .map(|guid| card_guid(*guid))
                .collect::<Result<_, _>>()?,
        },
    };

    Ok(operation)
}

/// `GCGOperationReboot` carries lists; tuning spends exactly one card on exactly one die.
fn tune(cards: &[u32], dice: &[u32]) -> Result<Operation, WireError> {
    match (cards, dice) {
        ([card], [die]) => Ok(Operation::Tune {
            card: card_guid(*card)?,
            die: *die,
        }),
        _ => Err(WireError::Unsupported("reboot of several cards or dice")),
    }
}

fn card_guid(raw: u32) -> Result<CardGuid, WireError> {
    CardGuid::new(raw).ok_or(WireError::ZeroGuid)
}

fn card_guids(raw: &[u32]) -> Result<Vec<CardGuid>, WireError> {
    raw.iter().map(|guid| card_guid(*guid)).collect()
}

fn bare_card(card: &CardSnapshot) -> GCGCard {
    GCGCard {
        token_list: card
            .tokens
            .iter()
            .map(|(key, value)| GCGToken {
                key: key.0,
                value: token_value(*value),
                ..GCGToken::default()
            })
            .collect(),
        id: card.id.0,
        controller_id: card.controller.wire(),
        face_type: card.face,
        guid: card.guid.get(),
        is_show: card.show,
        ..GCGCard::default()
    }
}

/// Skills (7.2 reads Techniques there) and tags, as official `GCGCardDetailInfo::toClient`.
pub(crate) fn shown_card(card: &CardSnapshot, catalog: &CardCatalog) -> GCGCard {
    let (skills, tags) = match catalog.character(card.id) {
        Some(character) => (character.skills.as_slice(), character.tags.as_slice()),
        None => catalog
            .card(card.id)
            .map(|def| (def.skills.as_slice(), def.tags.as_slice()))
            .unwrap_or_default(),
    };

    // Official keeps the tags in a `std::set`: ascending, each once.
    let mut tag_list: Vec<u32> = tags.iter().filter_map(CardTag::wire).collect();
    tag_list.sort_unstable();
    tag_list.dedup();

    GCGCard {
        skill_id_list: skills.iter().map(|skill| skill.0).collect(),
        tag_list,
        ..bare_card(card)
    }
}

fn modify_zones(duel: &Duel, characters: &[CardGuid]) -> BTreeMap<u32, GCGZone> {
    let mut zones = BTreeMap::new();
    for guid in characters {
        let attached = duel
            .card(*guid)
            .and_then(|card| card.character.as_ref())
            .map(|character| character.attachments.as_slice())
            .unwrap_or_default();
        if !attached.is_empty() {
            zones.insert(guid.get(), zone(attached));
        }
    }

    zones
}

fn zone(cards: &[CardGuid]) -> GCGZone {
    GCGZone {
        card_list: guids(cards),
        ..GCGZone::default()
    }
}

fn picture(seat: &SeatShow) -> ProfilePicture {
    ProfilePicture {
        avatar_id: seat.head_avatar_id,
        costume_id: seat.head_costume_id,
        ..ProfilePicture::default()
    }
}

fn guids(cards: &[CardGuid]) -> Vec<u32> {
    cards.iter().map(|card| card.get()).collect()
}

fn sides(faces: &[DieFace]) -> Vec<GCGDiceSideType> {
    faces
        .iter()
        .map(|face| GCGDiceSideType(enum_value(face.wire())))
        .collect()
}

/// Each die at its client slot, `INVALID` where a cost emptied one, as official `getDiceVec`.
fn slot_sides(dice: &[(u32, DieFace)]) -> Vec<GCGDiceSideType> {
    let len = dice
        .iter()
        .map(|&(slot, _)| slot as usize + 1)
        .max()
        .unwrap_or(0);
    let mut sides = vec![GCGDiceSideType::INVALID; len];
    for &(slot, face) in dice {
        sides[slot as usize] = GCGDiceSideType(enum_value(face.wire()));
    }
    sides
}

/// Official `setDice` and `addDice` name only the slots they changed.
fn side_map(
    dice: &[(u32, DieFace)],
    keep: impl Fn(u32, DieFace) -> bool,
) -> BTreeMap<u32, GCGDiceSideType> {
    dice.iter()
        .filter(|&&(slot, face)| keep(slot, face))
        .map(|&(slot, face)| (slot, GCGDiceSideType(enum_value(face.wire()))))
        .collect()
}

/// Official GM `setDice` names each slot up to the dice limit, `INVALID` past the new dice.
fn every_slot(dice: &[(u32, DieFace)]) -> BTreeMap<u32, GCGDiceSideType> {
    let mut map = side_map(dice, |_, _| true);
    for slot in 0..u32::try_from(DICE_MAX).expect("16 fits") {
        map.entry(slot).or_insert(GCGDiceSideType::INVALID);
    }

    map
}

/// Whether `slot` holds a different face in `after` than in `before`.
fn changed(before: &[(u32, DieFace)], after: &[(u32, DieFace)], slot: u32) -> bool {
    let face = |dice: &[(u32, DieFace)]| dice.iter().find(|die| die.0 == slot).map(|die| die.1);
    face(after) != face(before)
}

/// Allowed controllers map to 1; official `isAllowController` reads a missing key as 0.
/// The 7.2 client reads the allowed sides from the list, the base field the map.
fn allowed_list(allowed: &[Controller]) -> Vec<Uint32Pair> {
    allowed
        .iter()
        .map(|controller| Uint32Pair {
            key: controller.wire(),
            value: 1,
            ..Uint32Pair::default()
        })
        .collect()
}

fn discover(offered: &[CardGuid], can_refresh: bool) -> GCGPhaseDetail {
    GCGPhaseDetail {
        detail: Some(gcg_phase_detail::Detail::Discover(Discover {
            guid_list: guids(offered),
            is_can_refresh: can_refresh,
            ..Discover::default()
        })),
        ..GCGPhaseDetail::default()
    }
}

fn allowed_map(allowed: &[Controller]) -> BTreeMap<u32, u32> {
    allowed
        .iter()
        .map(|controller| (controller.wire(), 1))
        .collect()
}

fn phase(phase: Phase) -> GCGPhaseType {
    GCGPhaseType(enum_value(phase.wire()))
}

fn zone_type(zone: Zone) -> GCGZoneType {
    GCGZoneType(enum_value(zone.wire()))
}

/// `GCGElement`, whose element order matches `GCGDiceSideType`; piercing has no value of its own.
fn damage_element(element: DamageElement) -> u32 {
    match element {
        DamageElement::Physical | DamageElement::Piercing => 0,
        DamageElement::Of(element) => element.die_side(),
    }
}

fn count_change(before: usize, after: usize) -> i32 {
    let signed = |len: usize| i64::try_from(len).unwrap_or(i64::MAX);
    i32::try_from(signed(after) - signed(before)).unwrap_or(0)
}

/// A negative token value never reaches the client; official tokens are unsigned.
fn token_value(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

fn enum_value(wire: u32) -> i32 {
    i32::try_from(wire).expect("client enum values fit an i32")
}

#[cfg(test)]
mod tests {
    use open_shen_gcg_engine::{
        ActionKind, CardId, CostItem, DamageDetail, DuelMode, DuelSetup, Element, FirstHand,
        GmChange, PlannedIntention, ReserveCard, SeatKind, SkillTag, TestCatalog, TokenKey,
    };
    use open_shen_proto::game::{
        GCGOperationAttack, GCGOperationChangeCharacterIndex, GCGOperationDiscover,
        GCGOperationDiscoverRefresh, GCGOperationPlayCard, GCGOperationReboot, GCGOperationVehicle,
    };
    use open_shen_proto::{Packet, Version};
    use open_shen_protobuf::Message;
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::gcg::room::tests::seat_setup;

    fn test_catalog() -> CardCatalog {
        CardCatalog::for_tests().build()
    }

    fn guid(raw: u32) -> CardGuid {
        CardGuid::new(raw).unwrap()
    }

    fn operation(op: gcg_operation::Op) -> GCGOperation {
        GCGOperation {
            op: Some(op),
            ..GCGOperation::default()
        }
    }

    #[test]
    fn pack_notify_encoding_matches_the_golden_bytes() {
        let pack = Pack {
            action: ActionKind::Pass,
            controller: Some(Controller::B),
            msgs: vec![Msg::Pass {
                controller: Controller::B,
            }],
        };

        let notify = pack_notify(&[pack], &test_catalog(), 0, 3);

        // msg_pack_list { msg_list { pass { controller_id 2 } } action_type 10 controller_id 2 }
        let golden = [
            0x0A, 0x0A, 0x0A, 0x04, 0x42, 0x02, 0x08, 0x02, 0x18, 0x0A, 0x20, 0x02, 0x10, 0x03,
        ];
        assert_eq!(notify.encode_to_vec(), golden);
    }

    #[test]
    fn an_update_controller_reaches_the_7_2_client_as_its_allowed_list() {
        let pack = Pack {
            action: ActionKind::Pass,
            controller: None,
            msgs: vec![Msg::UpdateController {
                allowed: vec![Controller::A],
            }],
        };

        let notify = pack_notify(&[pack], &test_catalog(), 0, 0);

        let mut out = Vec::new();
        Version::V72.encode(&notify.into(), &mut out).unwrap();
        // packs 10 { messages 12 { update controller 1662 { allowed 15 { 1, 1 } } } action 2 }
        let golden = [
            0x52, 0x0D, 0x62, 0x09, 0xF2, 0x67, 0x06, 0x7A, 0x04, 0x08, 0x01, 0x10, 0x01, 0x10,
            0x0A,
        ];
        assert_eq!(out, golden);
    }

    #[test]
    fn a_cost_revise_lists_skills_switches_hand_cards_and_tuning_faces() {
        let cost = |kind, count| Cost(vec![CostItem { kind, count }]);
        let revise = CostRevise {
            can_attack: true,
            skills: vec![(SkillId(13011), cost(CostKind::Element(Element::Pyro), 1))],
            usable_skills: vec![SkillId(13011)],
            switches: vec![(guid(2), cost(CostKind::Unaligned, 1))],
            cards: vec![(guid(30), cost(CostKind::Unaligned, 2))],
            usable_cards: vec![CardId(332_011)],
            tunes: vec![(guid(30), DieFace::Of(Element::Pyro))],
        };
        let owner = Msg::CostRevise {
            controller: Controller::A,
            revise: Some(revise),
        };
        let opponent = Msg::CostRevise {
            controller: Controller::B,
            revise: None,
        };

        let pair = |key, value| Uint32Pair {
            key,
            value,
            ..Uint32Pair::default()
        };
        let info = GCGCostReviseInfo {
            select_on_stage_cost_list: vec![GCGSelectOnStageCostInfo {
                cost_list: vec![pair(10, 1)],
                card_guid: 2,
                ..GCGSelectOnStageCostInfo::default()
            }],
            attack_cost_list: vec![GCGAttackCostInfo {
                cost_list: vec![pair(13, 1)],
                skill_id: 13011,
                ..GCGAttackCostInfo::default()
            }],
            is_can_attack: true,
            can_use_hand_card_id_list: vec![332_011],
            play_card_cost_list: vec![GCGPlayCardCostInfo {
                cost_list: vec![pair(10, 2)],
                card_guid: 30,
                ..GCGPlayCardCostInfo::default()
            }],
            can_use_skill_id_list: vec![13011],
            reboot_dice_side_list: vec![pair(30, 3)],
            ..GCGCostReviseInfo::default()
        };
        let expected = |controller_id, cost_revise| {
            gcg_message::Message::CostRevise(GCGMsgCostRevise {
                cost_revise,
                controller_id,
                ..GCGMsgCostRevise::default()
            })
        };
        assert_eq!(message(&owner, &test_catalog(), 0), expected(1, Some(info)));
        assert_eq!(message(&opponent, &test_catalog(), 0), expected(2, None));
    }

    #[test]
    fn a_skill_result_lists_the_skills_that_changed_the_hit_with_a_reaction_on_no_card() {
        let hit = Msg::SkillResult {
            seq: 2,
            from_seq: 0,
            source: guid(3),
            target: guid(9),
            skill: SkillId(13011),
            element: DamageElement::Of(Element::Pyro),
            damage: 4,
            hp_before: 10,
            hp_after: 6,
            details: vec![
                DamageDetail {
                    card: Some(guid(12)),
                    skill: SkillId(3033181),
                },
                DamageDetail {
                    card: None,
                    skill: SkillId(101),
                },
            ],
        };

        let gcg_message::Message::SkillResult(result) = message(&hit, &test_catalog(), 0) else {
            panic!("a skill result");
        };

        let detail = |card_guid, skill_id| GCGDamageDetail {
            card_guid,
            skill_id,
            ..GCGDamageDetail::default()
        };
        assert_eq!(result.detail_list, [detail(12, 3033181), detail(0, 101)]);
    }

    #[test]
    fn a_no_damage_result_names_the_reaction_skill_on_no_card() {
        let reacted = Msg::NoDamageSkillResult {
            seq: 4,
            from_seq: 2,
            source: guid(3),
            target: guid(9),
            skill: SkillId(13011),
            element: DamageElement::Of(Element::Pyro),
            reaction: SkillId(101),
        };

        let gcg_message::Message::NoDamageSkillResult(result) =
            message(&reacted, &test_catalog(), 0)
        else {
            panic!("a no damage result");
        };

        let detail = GCGDamageDetail {
            skill_id: 101,
            card_guid: 0,
            ..GCGDamageDetail::default()
        };
        assert_eq!(result.detail_list, [detail]);
        assert_eq!((result.src_card_guid, result.target_card_guid), (3, 9));
        assert_eq!((result.result_seq, result.from_result_seq), (4, 2));
        assert_eq!(result.skill_id, 13011);
        assert_eq!(result.effect_element, Element::Pyro.die_side());
    }

    #[test]
    fn a_discover_phase_change_lists_the_allowed_side_and_offers_its_cards() {
        let change = Msg::PhaseChange {
            before: Phase::Main,
            after: Phase::Discover,
            allowed: vec![Controller::A],
            offered: vec![guid(21), guid(22)],
            can_refresh: true,
        };

        let gcg_message::Message::PhaseChange(out) = message(&change, &test_catalog(), 0) else {
            panic!("a phase change");
        };

        let allowed = Uint32Pair {
            key: Controller::A.wire(),
            value: 1,
            ..Uint32Pair::default()
        };
        assert_eq!(out.allow_controller_list, [allowed]);
        let Some(gcg_phase_detail::Detail::Discover(discover)) =
            out.detail.and_then(|detail| detail.detail)
        else {
            panic!("a discover offer");
        };
        assert_eq!(discover.guid_list, [21, 22]);
        assert!(discover.is_can_refresh);
    }

    #[test]
    fn a_discover_refresh_and_its_count_map_to_their_7_2_message_cases() {
        let refresh = Msg::DiscoverRefresh {
            controller: Controller::B,
            offered: vec![guid(31), guid(32)],
            count: 1,
        };
        let count = Msg::DiscoverRefreshCount {
            controller: Controller::B,
            count: 1,
        };

        let refreshed = message(&refresh, &test_catalog(), 0);
        let counted = message(&count, &test_catalog(), 0);

        let expected = GCGMsgDiscoverRefresh {
            guid_list: vec![31, 32],
            refresh_count: 1,
            controller_id: Controller::B.wire(),
            ..GCGMsgDiscoverRefresh::default()
        };
        assert_eq!(refreshed, gcg_message::Message::DiscoverRefresh(expected));
        let expected = GCGMsgDiscoverRefreshCount {
            controller_id: Controller::B.wire(),
            refresh_count: 1,
            ..GCGMsgDiscoverRefreshCount::default()
        };
        assert_eq!(
            counted,
            gcg_message::Message::DiscoverRefreshCount(expected)
        );
    }

    #[test]
    fn a_discover_end_names_the_picker_and_the_picked_card() {
        let end = Msg::DiscoverEnd {
            controller: Controller::B,
            card: guid(32),
        };

        let ended = message(&end, &test_catalog(), 0);

        let expected = GCGMsgDiscoverEnd {
            controller_id: Controller::B.wire(),
            card_guid: 32,
            ..GCGMsgDiscoverEnd::default()
        };
        assert_eq!(ended, gcg_message::Message::DiscoverEnd(expected));
    }

    #[test]
    fn a_character_order_maps_to_the_change_character_index_message() {
        let order = Msg::CharacterOrder {
            controller: Controller::B,
            characters: vec![guid(13), guid(12), guid(11)],
        };

        let reordered = message(&order, &test_catalog(), 0);

        let expected = GCGMsgChangeCharacterIndex {
            new_character_index_list: vec![13, 12, 11],
            controller_id: Controller::B.wire(),
            ..GCGMsgChangeCharacterIndex::default()
        };
        assert_eq!(
            reordered,
            gcg_message::Message::ChangeCharacterIndex(expected)
        );
    }

    #[test]
    fn a_sides_element_mastery_maps_to_its_7_2_message_case() {
        let change = Msg::ElementMasteryChange {
            controller: Controller::B,
            value: 16,
        };

        let sent = message(&change, &test_catalog(), 0);

        let expected = GCGMsgElementMasteryChange {
            controller_id: Controller::B.wire(),
            value: 16,
            ..GCGMsgElementMasteryChange::default()
        };
        assert_eq!(sent, gcg_message::Message::ElementMasteryChange(expected));
    }

    #[test]
    fn a_stopped_timer_maps_to_a_zero_time_stamp_without_phase_or_begin() {
        let stop = Msg::OpTimer {
            controller: Controller::A,
            phase: Phase::Main,
            begin: DuelTime(0),
            deadline: DuelTime(0),
        };
        let running = Msg::OpTimer {
            controller: Controller::B,
            phase: Phase::Main,
            begin: DuelTime(1_000),
            deadline: DuelTime(26_000),
        };

        let gcg_message::Message::OpTimer(stopped) =
            message(&stop, &test_catalog(), 1_700_000_000_000)
        else {
            panic!("an op timer");
        };
        let gcg_message::Message::OpTimer(armed) =
            message(&running, &test_catalog(), 1_700_000_000_000)
        else {
            panic!("an op timer");
        };

        assert_eq!(stopped.encode_to_vec(), [0x10, 0x01]);
        assert_eq!(
            (armed.begin_time, armed.time_stamp),
            (1_700_000_001_000, 1_700_000_026_000)
        );
        assert_eq!((armed.controller_id, armed.phase), (2, GCGPhaseType::MAIN));
    }

    #[test]
    fn a_hidden_card_keeps_its_guid_and_shows_id_zero() {
        let hidden = CardSnapshot {
            guid: guid(9),
            id: CardId(0),
            controller: Controller::B,
            zone: Zone::Hand,
            face: 0,
            tokens: Vec::new(),
            show: false,
            revealed: false,
        };
        let shown = CardSnapshot {
            id: CardId(311101),
            tokens: vec![(TokenKey::HP, 10)],
            show: true,
            ..hidden.clone()
        };

        let gcg_message::Message::NewCard(hidden) =
            message(&Msg::NewCard { card: hidden }, &test_catalog(), 0)
        else {
            panic!("a new card");
        };
        let gcg_message::Message::CardUpdate(shown) =
            message(&Msg::CardUpdate { card: shown }, &test_catalog(), 0)
        else {
            panic!("a card update");
        };

        let hidden = hidden.card.unwrap();
        assert_eq!((hidden.guid, hidden.id, hidden.is_show), (9, 0, false));
        let shown = shown.card.unwrap();
        assert_eq!(
            (shown.id, shown.is_show, shown.controller_id),
            (311101, true, 2)
        );
        assert_eq!(
            (shown.token_list[0].key, shown.token_list[0].value),
            (1, 10)
        );
    }

    #[test]
    fn a_new_or_updated_card_lists_its_skills_as_the_snapshot_does() {
        let catalog = CardCatalog::for_tests().build();
        let card = CardSnapshot {
            guid: guid(4),
            id: TestCatalog::EVENT,
            controller: Controller::A,
            zone: Zone::Hand,
            face: 0,
            tokens: Vec::new(),
            show: true,
            revealed: false,
        };
        let new = Msg::NewCard { card: card.clone() };
        let update = Msg::CardUpdate { card };

        let gcg_message::Message::NewCard(new) = message(&new, &catalog, 0) else {
            panic!("a new card");
        };
        let gcg_message::Message::CardUpdate(update) = message(&update, &catalog, 0) else {
            panic!("a card update");
        };

        let skills = [TestCatalog::EVENT_SKILL];
        assert_eq!(new.card.unwrap().skill_id_list, skills);
        assert_eq!(update.card.unwrap().skill_id_list, skills);
    }

    #[test]
    fn a_switch_by_effect_carries_its_skill_its_side_and_the_card() {
        let switch = Msg::SelectOnStageByEffect {
            controller: Controller::B,
            card: guid(6),
            skill: SkillId(115),
        };

        let gcg_message::Message::SelectOnStageByEffect(switch) =
            message(&switch, &test_catalog(), 0)
        else {
            panic!("a select on stage by effect");
        };

        assert_eq!(
            (switch.controller_id, switch.card_guid, switch.skill_id),
            (2, 6, 115)
        );
    }

    #[test]
    fn a_char_die_names_the_defeated_characters_controller() {
        let die = Msg::CharDie {
            controller: Controller::B,
            card: guid(5),
        };

        let gcg_message::Message::CharDie(die) = message(&die, &test_catalog(), 0) else {
            panic!("a char die");
        };

        assert_eq!((die.controller_id, die.card_guid), (2, 5));
    }

    #[test]
    fn an_intention_info_keys_each_intention_by_its_card() {
        let info = Msg::PveIntentionInfo {
            intentions: vec![
                (guid(4), vec![SkillId(33021)]),
                (guid(6), vec![SkillId(33031), SkillId(33032)]),
            ],
        };

        let gcg_message::Message::PveIntentionInfo(info) = message(&info, &test_catalog(), 0)
        else {
            panic!("an intention info");
        };

        let six = &info.intention_map[&6];
        assert_eq!(
            (six.card_guid, six.skill_id_list.clone()),
            (6, vec![33031, 33032])
        );
        assert_eq!(info.intention_map[&4].skill_id_list, [33021]);
        assert_eq!(info.intention_map.len(), 2);
    }

    #[test]
    fn an_intention_change_removes_the_listed_skills() {
        let change = Msg::PveIntentionChange {
            removed: vec![(guid(4), vec![SkillId(33021)])],
        };

        let gcg_message::Message::PveIntentionChange(change) = message(&change, &test_catalog(), 0)
        else {
            panic!("an intention change");
        };

        assert_eq!(change.change_type, GCGIntentionChangeType::RM);
        let [removed] = change.change_intention_list.as_slice() else {
            panic!("{:?}", change.change_intention_list);
        };
        assert_eq!(
            (removed.card_guid, removed.skill_id_list.clone()),
            (4, vec![33021])
        );
    }

    #[test]
    fn the_snapshot_lists_the_current_intentions_of_a_pve_side() {
        let catalog = test_catalog();
        let mut opponent = seat_setup(SeatKind::Fixed);
        opponent.intentions = vec![PlannedIntention {
            round: 1,
            slot: 1,
            skills: vec![SkillId(12011)],
        }];
        let setup = DuelSetup {
            rule: TestCatalog::RULE,
            first: FirstHand::Fixed(Controller::A),
            seats: [seat_setup(SeatKind::Built), opponent],
            timers: None,
            mode: DuelMode::default(),
            last_round: None,
        };
        let mut duel = Duel::new(&catalog, setup, 1).unwrap();
        duel.start(&catalog, DuelTime(0));
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, op, DuelTime(0)).unwrap();
        }
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage {
                character,
                dice: Vec::new(),
            };
            duel.apply(&catalog, controller, op, DuelTime(0)).unwrap();
        }

        let list = intention_list(&duel);

        let card = duel.field(Controller::B).characters[1];
        let [intention] = list.as_slice() else {
            panic!("{list:?}");
        };
        assert_eq!(
            (intention.card_guid, intention.skill_id_list.clone()),
            (card.get(), vec![12011])
        );
    }

    #[test]
    fn the_snapshot_lists_each_side_s_reserve_as_its_waiting_list() {
        let catalog = test_catalog();
        let mut opponent = seat_setup(SeatKind::Fixed);
        opponent.reserve = vec![ReserveCard {
            id: CardId(1101),
            cond_count: 2,
        }];
        let setup = DuelSetup {
            rule: TestCatalog::RULE,
            first: FirstHand::Fixed(Controller::A),
            seats: [seat_setup(SeatKind::Built), opponent],
            timers: None,
            mode: DuelMode::default(),
            last_round: None,
        };
        let duel = Duel::new(&catalog, setup, 1).unwrap();
        let meta = RoomMeta {
            duel_id: 1,
            verify_code: 0,
            business: 16,
            game_id: 1,
            seats: [SeatShow::default(), SeatShow::default()],
            epoch_ms: 0,
        };

        let snapshot = duel_snapshot(&duel, &catalog, Controller::A, &meta, 0, &[]);

        let lists: Vec<Vec<(u32, u32)>> = snapshot
            .field_list
            .iter()
            .map(|field| {
                let waiting = field.waiting_list.iter();
                waiting
                    .map(|card| (card.card_id, card.cond_count))
                    .collect()
            })
            .collect();
        assert_eq!(lists, [vec![], vec![(1101, 2)]]);
    }

    #[test]
    fn the_snapshot_carries_each_side_s_discover_refreshes_as_its_refresh_count() {
        let (event, skill, offers) = (900_010, 900_020, [900_021, 900_022, 900_023]);
        let script = r#"{"name": "Test_Discover", "on_use": [{"type": "Discover",
            "cards": [900021, 900022, 900023], "offer": 2, "place": {"type": "Hand"}}]}"#;
        let catalog = offers
            .into_iter()
            .fold(CardCatalog::for_tests(), |catalog, offer| {
                catalog.card(offer, GcgCardType::Event, &[], &[])
            })
            .card(event, GcgCardType::Event, &[], &[skill])
            .skill(skill, "Test_Discover", SkillTag::Passive, &[], 0)
            .script("Test_Discover", script)
            .build();
        let setup = DuelSetup {
            rule: TestCatalog::RULE,
            first: FirstHand::Fixed(Controller::A),
            seats: [seat_setup(SeatKind::Built), seat_setup(SeatKind::Built)],
            timers: None,
            mode: DuelMode {
                discover_refreshes: 2,
                ..DuelMode::default()
            },
            last_round: None,
        };
        let meta = RoomMeta {
            duel_id: 1,
            verify_code: 0,
            business: 18,
            game_id: 26,
            seats: [SeatShow::default(), SeatShow::default()],
            epoch_ms: 0,
        };
        let now = DuelTime(0);

        let mut duel = Duel::new(&catalog, setup, 1).unwrap();
        duel.start(&catalog, now);
        for controller in Controller::ALL {
            let redraw = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, redraw, now).unwrap();
        }
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let select = Operation::SelectOnStage {
                character,
                dice: Vec::new(),
            };
            duel.apply(&catalog, controller, select, now).unwrap();
        }
        for controller in Controller::ALL {
            let reroll = Operation::Reroll { dice: Vec::new() };
            duel.apply(&catalog, controller, reroll, now).unwrap();
        }
        let add = Operation::Gm(GmChange::AddHand {
            card: CardId(event),
        });
        duel.apply(&catalog, Controller::A, add, now).unwrap();
        let card = *duel.field(Controller::A).hand.last().unwrap();
        let play = Operation::PlayCard {
            card,
            dice: Vec::new(),
            targets: Vec::new(),
            replace: None,
        };
        duel.apply(&catalog, Controller::A, play, now).unwrap();
        duel.apply(&catalog, Controller::A, Operation::DiscoverRefresh, now)
            .unwrap();

        let counts = |viewer| -> Vec<u32> {
            let snapshot = duel_snapshot(&duel, &catalog, viewer, &meta, 0, &[]);
            let fields = snapshot.field_list.iter();
            fields.map(|field| field.refresh_count).collect()
        };

        assert_eq!(counts(Controller::A), [1, 2]);
        assert_eq!(counts(Controller::B), [1, 2]);
    }

    #[test]
    fn a_waiting_list_change_names_the_side_and_how_many_have_entered() {
        let change = Msg::WaitingListChange {
            controller: Controller::B,
            cur_index: 3,
        };

        let gcg_message::Message::WaitingListChange(change) = message(&change, &test_catalog(), 0)
        else {
            panic!("a waiting list change");
        };

        assert_eq!((change.controller_id, change.cur_index), (2, 3));
    }

    #[test]
    fn a_card_henshin_carries_the_new_id_its_skills_and_the_same_guid() {
        let card = CardSnapshot {
            guid: guid(3),
            id: CardId(1212),
            controller: Controller::A,
            zone: Zone::Character,
            face: 0,
            tokens: vec![(TokenKey::HP, 7)],
            show: true,
            revealed: false,
        };
        let skills = vec![SkillId(12121), SkillId(12122)];

        let gcg_message::Message::CardHenshin(henshin) =
            message(&Msg::CardHenshin { card, skills }, &test_catalog(), 0)
        else {
            panic!("a card henshin");
        };

        let card = henshin.card.unwrap();
        assert_eq!((card.guid, card.id, card.is_show), (3, 1212, true));
        assert_eq!(card.skill_id_list, [12121, 12122]);
        assert_eq!((card.token_list[0].key, card.token_list[0].value), (1, 7));
    }

    #[test]
    fn add_dice_names_only_the_changed_slots_and_counts_the_change() {
        let pyro = DieFace::Of(open_shen_gcg_engine::Element::Pyro);
        let electro = DieFace::Of(open_shen_gcg_engine::Element::Electro);
        let tune = Msg::AddDice {
            controller: Controller::A,
            before: vec![(0, DieFace::Omni), (7, electro), (3, pyro)],
            after: vec![(0, DieFace::Omni), (7, pyro), (3, pyro)],
            reason: Reason::Reboot,
        };
        let gain = Msg::AddDice {
            controller: Controller::A,
            before: vec![(0, DieFace::Omni)],
            after: vec![(0, DieFace::Omni), (1, pyro)],
            reason: Reason::Effect,
        };

        let gcg_message::Message::AddDice(tune) = message(&tune, &test_catalog(), 0) else {
            panic!("add dice");
        };
        let gcg_message::Message::AddDice(gain) = message(&gain, &test_catalog(), 0) else {
            panic!("add dice");
        };

        assert_eq!(tune.change_count, 0);
        assert_eq!(tune.dice_map, BTreeMap::from([(7, GCGDiceSideType::PYRO)]));
        assert_eq!(
            tune.before_dice_map,
            BTreeMap::from([(7, GCGDiceSideType::ELECTRO)])
        );
        assert_eq!(tune.reason, GCGReason::REBOOT);
        assert_eq!(gain.change_count, 1);
        assert_eq!(gain.dice_map, BTreeMap::from([(1, GCGDiceSideType::PYRO)]));
        assert!(gain.before_dice_map.is_empty());
    }

    #[test]
    fn the_opponents_copy_of_a_dice_gain_reaches_the_7_2_client_as_its_count_alone() {
        let pack = Pack {
            action: ActionKind::Trigger,
            controller: Some(Controller::B),
            msgs: vec![Msg::DiceCount {
                controller: Controller::B,
                before: 1,
                after: 3,
                reason: Reason::Effect,
            }],
        };

        let notify = pack_notify(&[pack], &test_catalog(), 0, 0);

        let mut out = Vec::new();
        Version::V72.encode(&notify.into(), &mut out).unwrap();
        // packs 10 { messages 12 { add dice 11 { change 9: 2, controller 6: 2, reason 3: 1 } }
        // action 2: 13, controller 13: 2 }
        let golden = [
            0x52, 0x0E, 0x62, 0x08, 0x5A, 0x06, 0x48, 0x02, 0x30, 0x02, 0x18, 0x01, 0x10, 0x0D,
            0x68, 0x02,
        ];
        assert_eq!(out, golden);
    }

    #[test]
    fn a_gm_dice_change_names_every_slot_with_the_emptied_ones_invalid() {
        let pyro = DieFace::Of(Element::Pyro);
        let anemo = DieFace::Of(Element::Anemo);
        let set = Msg::AddDice {
            controller: Controller::A,
            before: vec![(0, pyro), (1, pyro), (2, anemo), (3, anemo)],
            after: vec![(1, DieFace::Omni), (0, pyro)],
            reason: Reason::Gm,
        };

        let gcg_message::Message::AddDice(set) = message(&set, &test_catalog(), 0) else {
            panic!("add dice");
        };

        let before = BTreeMap::from([
            (0, GCGDiceSideType::PYRO),
            (1, GCGDiceSideType::PYRO),
            (2, GCGDiceSideType::ANEMO),
            (3, GCGDiceSideType::ANEMO),
        ]);
        assert_eq!(set.before_dice_map, before);
        assert_eq!(set.dice_map.len(), 16);
        assert_eq!(set.dice_map[&0], GCGDiceSideType::PYRO);
        assert_eq!(set.dice_map[&1], GCGDiceSideType::PAIMON);
        assert!(
            (2..16).all(|slot| set.dice_map[&slot] == GCGDiceSideType::INVALID),
            "{:?}",
            set.dice_map
        );
        assert_eq!(set.change_count, -2);
    }

    #[test]
    fn the_opponents_copy_of_a_gm_dice_change_names_no_slot() {
        let set = Msg::AddDice {
            controller: Controller::A,
            before: vec![(0, DieFace::Omni)],
            after: vec![(0, DieFace::Omni), (1, DieFace::Omni)],
            reason: Reason::Gm,
        };
        let pack = Pack {
            action: ActionKind::Trigger,
            controller: Some(Controller::A),
            msgs: vec![set],
        };
        let catalog = test_catalog();
        let setup = DuelSetup {
            rule: TestCatalog::RULE,
            first: FirstHand::Fixed(Controller::A),
            seats: [seat_setup(SeatKind::Built), seat_setup(SeatKind::Built)],
            timers: None,
            mode: DuelMode::default(),
            last_round: None,
        };
        let duel = Duel::new(&catalog, setup, 1).unwrap();
        let redacted = duel.render(&pack, Controller::B);

        let gcg_message::Message::AddDice(set) = message(&redacted.msgs[0], &catalog, 0) else {
            panic!("add dice");
        };

        assert!(set.dice_map.is_empty(), "{:?}", set.dice_map);
        assert!(set.before_dice_map.is_empty());
    }

    #[test]
    fn operations_map_onto_the_engines_and_a_technique_is_an_attack() {
        let attack = GCGOperationAttack {
            cost_dice_index_list: vec![0, 2],
            skill_id: 11011,
            ..GCGOperationAttack::default()
        };
        let play = GCGOperationPlayCard {
            cost_dice_index_list: vec![1],
            target_card_guid_list: vec![3],
            card_guid: 12,
            ..GCGOperationPlayCard::default()
        };
        let reboot = GCGOperationReboot {
            dice_index_list: vec![4],
            cost_card_guid_list: vec![12],
            ..GCGOperationReboot::default()
        };

        assert_eq!(
            operation_from(&operation(gcg_operation::Op::OpAttack(attack))),
            Ok(Operation::Attack {
                skill: SkillId(11011),
                dice: vec![0, 2],
            })
        );
        assert_eq!(
            operation_from(&operation(gcg_operation::Op::OpPlayCard(play))),
            Ok(Operation::PlayCard {
                card: guid(12),
                dice: vec![1],
                targets: vec![guid(3)],
                replace: None,
            })
        );
        assert_eq!(
            operation_from(&operation(gcg_operation::Op::OpReboot(reboot))),
            Ok(Operation::Tune {
                card: guid(12),
                die: 4,
            })
        );
        let discover = GCGOperationDiscover {
            card_guid: 7,
            ..GCGOperationDiscover::default()
        };
        assert_eq!(
            operation_from(&operation(gcg_operation::Op::OpDiscover(discover))),
            Ok(Operation::Discover { card: guid(7) })
        );
        let vehicle = GCGOperationVehicle {
            cost_dice_index_list: vec![1, 3],
            target_card_guid_list: vec![5],
            skill_id: 3130031,
            ..GCGOperationVehicle::default()
        };
        assert_eq!(
            operation_from(&operation(gcg_operation::Op::OpVehicle(vehicle))),
            Ok(Operation::Attack {
                skill: SkillId(3130031),
                dice: vec![1, 3],
            })
        );
        let refresh = gcg_operation::Op::OpDiscoverRefresh(GCGOperationDiscoverRefresh::default());
        assert_eq!(
            operation_from(&operation(refresh)),
            Ok(Operation::DiscoverRefresh)
        );
        let reorder = GCGOperationChangeCharacterIndex {
            new_character_index_list: vec![3, 1, 2],
            ..GCGOperationChangeCharacterIndex::default()
        };
        assert_eq!(
            operation_from(&operation(gcg_operation::Op::OpChangeCharacterIndex(
                reorder
            ))),
            Ok(Operation::ChangeCharacterIndex {
                characters: vec![guid(3), guid(1), guid(2)],
            })
        );
        assert_eq!(
            operation_from(&GCGOperation::default()),
            Err(WireError::Empty)
        );
    }

    #[test]
    fn the_brief_names_both_seats_with_their_decks_and_the_rooms_verify_code() {
        let meta = RoomMeta {
            duel_id: 5,
            verify_code: 77,
            business: 6,
            game_id: 1101,
            seats: [
                SeatShow {
                    uid: 10001,
                    nickname: "Traveler".to_owned(),
                    head_avatar_id: 10000007,
                    head_costume_id: 0,
                    forbid_finish_challenges: Vec::new(),
                    challenges: Vec::new(),
                },
                SeatShow::default(),
            ],
            epoch_ms: 0,
        };
        let faces = BTreeMap::from([(1101, 1)]);
        let empty = BTreeMap::new();

        let brief = brief(&meta, [&[1101, 1201], &[]], [&faces, &empty]);

        assert_eq!(
            (brief.game_uid, brief.verify_code, brief.game_id),
            (5, 77, 1101)
        );
        assert_eq!(brief.business_type, GCGGameBusinessType::WORLD_CHALLENGE);
        let first = &brief.player_brief_list[0];
        assert_eq!((first.uid, first.controller_id), (10001, 1));
        assert_eq!(first.card_id_list, [1101, 1201]);
        assert_eq!(first.card_face_map, faces);
        assert_eq!(first.profile_picture.as_ref().unwrap().avatar_id, 10000007);
        assert_eq!(brief.player_brief_list[1].controller_id, 2);
    }

    #[test]
    fn a_skill_preview_fills_each_option_as_official_to_client_does() {
        let hit = HpChange {
            sum: -2,
            damaged: true,
            healed: true,
        };
        let frozen = ReactionPreview {
            reactions: vec![(TokenKey::ATTACH_HYDRO, TokenKey::ATTACH_CRYO)],
            kept: vec![TokenKey::ATTACH_DENDRO],
            fresh: Vec::new(),
        };
        let status = PreviewCard {
            controller: Controller::A,
            zone: Zone::Modify,
            id: CardId(111),
            guid: guid(20),
            owner: Some(guid(1)),
        };
        let skill = PreviewResult {
            hp: BTreeMap::from([(guid(4), hit)]),
            reactions: BTreeMap::from([(guid(4), frozen)]),
            tokens: BTreeMap::from([(
                guid(1),
                vec![TokenPreview {
                    token: TokenKey::ENERGY,
                    before: 0,
                    after: 1,
                }],
            )]),
            added: vec![status],
            removed: Vec::new(),
            switched: vec![(guid(4), guid(5))],
        };
        let heal = HpChange {
            sum: 1,
            damaged: false,
            healed: true,
        };
        let switch = SwitchPreview {
            to: guid(2),
            quick: true,
            result: PreviewResult {
                hp: BTreeMap::from([(guid(1), heal)]),
                ..PreviewResult::default()
            },
        };
        let preview = SkillPreview {
            controller: Controller::A,
            active: guid(1),
            skills: vec![(SkillId(11012), skill)],
            switches: vec![switch],
            cards: Vec::new(),
        };

        let notify = skill_preview_notify(&preview);

        assert_eq!((notify.controller_id, notify.onstage_card_guid), (1, 1));
        assert!(notify.play_card_list.is_empty());
        let [info] = notify.skill_preview_list.as_slice() else {
            panic!("{:?}", notify.skill_preview_list);
        };
        assert_eq!(info.skill_id, 11012);
        let hp = &info.hp_info_map[&4];
        assert_eq!(
            (hp.change_type, hp.hp_change_value, hp.is_revive),
            (GCGSkillHpChangeType::DAMAGE, 2, false)
        );
        let reaction = &info.reaction_info_map[&4];
        assert_eq!(
            (reaction.source_list.as_slice(), reaction.fresh_list.len()),
            (&[14][..], 0)
        );
        let pair = &reaction.reaction_list[0];
        assert_eq!((pair.source_element, pair.target_element), (10, 9));
        let energy = &info.card_token_change_map[&1].token_change_list[0];
        assert_eq!(
            (energy.token_type, energy.before_value, energy.after_value),
            (4, 0, 1)
        );
        let added = &info.add_card_list[0];
        assert_eq!(
            (
                added.zone_type,
                added.card_guid,
                added.card_id,
                added.owner_card_guid
            ),
            (GCGZoneType::MODIFY, 20, 111, 1)
        );
        assert_eq!(added.controller_id, 1);
        let onstage = &info.change_onstage_character_list[0];
        assert_eq!(
            (
                onstage.source_onstage_card_guid,
                onstage.target_onstage_card_guid
            ),
            (4, 5)
        );
        let [changed] = notify.change_onstage_preview_list.as_slice() else {
            panic!("{:?}", notify.change_onstage_preview_list);
        };
        assert_eq!((changed.card_guid, changed.is_quick), (2, true));
        let healed = &changed
            .change_onstage_preview_info
            .as_ref()
            .unwrap()
            .hp_info_map[&1];
        assert_eq!(
            (healed.change_type, healed.hp_change_value),
            (GCGSkillHpChangeType::HEAL, 1)
        );

        let packet = Packet::from(notify);
        let mut out = Vec::new();
        let cmd_id = Version::V72.encode(&packet, &mut out).unwrap();

        assert_eq!(Version::V72.decode(cmd_id, &out).unwrap(), packet);
    }

    #[test]
    fn each_skill_preview_also_goes_out_keyed_by_no_target() {
        let hit = HpChange {
            sum: -3,
            damaged: true,
            healed: false,
        };
        let preview = SkillPreview {
            controller: Controller::B,
            active: guid(4),
            skills: vec![(
                SkillId(13011),
                PreviewResult {
                    hp: BTreeMap::from([(guid(1), hit)]),
                    ..PreviewResult::default()
                },
            )],
            switches: Vec::new(),
            cards: Vec::new(),
        };

        let notify = skill_preview_notify(&preview);

        let [targeted] = notify.skill_target_preview_list.as_slice() else {
            panic!("{:?}", notify.skill_target_preview_list);
        };
        assert_eq!(targeted.target_card_guid, 0);
        assert_eq!(
            targeted.skill_preview_info.as_ref(),
            notify.skill_preview_list.first()
        );
    }

    #[test]
    fn a_card_preview_names_its_hand_card_and_target() {
        let hit = HpChange {
            sum: -2,
            damaged: true,
            healed: false,
        };
        let preview = SkillPreview {
            controller: Controller::A,
            active: guid(1),
            skills: Vec::new(),
            switches: Vec::new(),
            cards: vec![CardPreview {
                card: guid(30),
                target: guid(1),
                result: PreviewResult {
                    hp: BTreeMap::from([(guid(4), hit)]),
                    ..PreviewResult::default()
                },
            }],
        };

        let notify = skill_preview_notify(&preview);

        let [played] = notify.play_card_list.as_slice() else {
            panic!("{:?}", notify.play_card_list);
        };
        assert_eq!((played.hand_card_guid, played.target_card_guid), (30, 1));
        let hp = &played.play_card_info.as_ref().unwrap().hp_info_map[&4];
        assert_eq!(
            (hp.change_type, hp.hp_change_value),
            (GCGSkillHpChangeType::DAMAGE, 2)
        );

        let packet = Packet::from(notify);
        let mut out = Vec::new();
        let cmd_id = Version::V72.encode(&packet, &mut out).unwrap();

        assert_eq!(Version::V72.decode(cmd_id, &out).unwrap(), packet);
    }
}
