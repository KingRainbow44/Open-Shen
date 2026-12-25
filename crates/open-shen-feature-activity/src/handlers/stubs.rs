//! Answers for the requests of activity kinds with no module, so their menus never hang.

use std::collections::BTreeSet;
use std::sync::Mutex;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActivityClientPlayBeginReq, ActivityClientPlayBeginRsp, ActivityClientPlayEnterDungeonReq,
    ActivityClientPlayEnterDungeonRsp, ActivityClientPlayFinishReq, ActivityClientPlayFinishRsp,
    ActivityClientPlayGetFriendRecordListReq, ActivityClientPlayGetFriendRecordListRsp,
    AdventurerStatueEditStatueCombinationReq, AdventurerStatueEditStatueCombinationRsp,
    AkaFesRhythmFinishPlayReq, AkaFesRhythmFinishPlayRsp, ChannelerSlabEnterLoopDungeonReq,
    ChannelerSlabEnterLoopDungeonRsp, ChannelerSlabLoopDungeonSelectConditionReq,
    ChannelerSlabLoopDungeonSelectConditionRsp, ChannelerSlabLoopDungeonTakeFirstPassRewardReq,
    ChannelerSlabLoopDungeonTakeFirstPassRewardRsp, ChannelerSlabSaveAssistInfoReq,
    ChannelerSlabSaveAssistInfoRsp, CoinCollectChooseSkillReq, CoinCollectChooseSkillRsp,
    CrystalLinkEnterDungeonReq, CrystalLinkEnterDungeonRsp,
    ElectroherculesBattleSelectDifficultyReq, ElectroherculesBattleSelectDifficultyRsp,
    FleurFairMusicGameStartReq, FleurFairMusicGameStartRsp, FleurFairReplayMiniGameReq,
    FleurFairReplayMiniGameRsp, GetActivityPreviewAvatarInfoReq, GetActivityPreviewAvatarInfoRsp,
    GetRecommendedMusicGameBookReq, GetRecommendedMusicGameBookRsp, JourneyFinishPlayGearReq,
    JourneyFinishPlayGearRsp, LanV6CardSetFavoriteReq, LanV6CardSetFavoriteRsp,
    LeyLineChallengeChangeTeamReq, LeyLineChallengeChangeTeamRsp, LeyLineChallengeCommitRecordReq,
    LeyLineChallengeCommitRecordRsp, MonsterChessV2ArtifactSelectReq,
    MonsterChessV2ArtifactSelectRsp, MonsterChessV2FlagSelectReq, MonsterChessV2FlagSelectRsp,
    MonsterChessV2FlagUpgradeReq, MonsterChessV2FlagUpgradeRsp, MusicGameBookSettleReq,
    MusicGameBookSettleRsp, MusicGameBookStartReq, MusicGameBookStartRsp, RogueSwitchAvatarReq,
    RogueSwitchAvatarRsp, SeaLampContributeItemReq, SeaLampContributeItemRsp,
    SeaLampTakeContributionRewardReq, SeaLampTakeContributionRewardRsp, SeaLampTakePhaseRewardReq,
    SeaLampTakePhaseRewardRsp, SelectAsterMidDifficultyReq, SelectAsterMidDifficultyRsp,
    SpiceActivityProcessFoodReq, SpiceActivityProcessFoodRsp, StartArenaChallengeLevelReq,
    StartArenaChallengeLevelRsp, StartBuoyantCombatGalleryReq, StartBuoyantCombatGalleryRsp,
    SumoSwitchTeamReq, SumoSwitchTeamRsp, TowerDefenseEnterDungeonReq, TowerDefenseEnterDungeonRsp,
    TowerDefenseOperationReq, TowerDefenseOperationRsp, TriggerRoguelikeRuneReq,
    TriggerRoguelikeRuneRsp, UseTreasureKeyReq, UseTreasureKeyRsp, WeekActiveGetRewardReq,
    WeekActiveGetRewardRsp, WeekActiveSelectAvatarReq, WeekActiveSelectAvatarRsp,
    tower_defense_operation_req, tower_defense_operation_rsp,
};
use open_shen_types::Retcode;
use tracing::debug;

/// Each pair answers `ACTIVITY_CLOSE` unless a plugin handles the request.
macro_rules! activity_stubs {
    ($($req:ident => $rsp:ident),* $(,)?) => {
        #[cfg(test)]
        pub(crate) const STUBBED: &[&str] = &[$(stringify!($req)),*];

        pub(crate) fn register_stubs(r: &mut Registrar) {
            $(
                r.on_request_fallback(|_: &mut World, _: &HandlerCtx, _: $req| {
                    stubbed(stringify!($req));
                    $rsp {
                        retcode: Retcode::ACTIVITY_CLOSE.0,
                        ..$rsp::default()
                    }
                });
            )*
        }
    };
}

// Every leftover pair of `cmd_activity.proto`, plus four activity pairs base keeps in other files.
activity_stubs! {
    ActivityClientPlayBeginReq => ActivityClientPlayBeginRsp,
    ActivityClientPlayEnterDungeonReq => ActivityClientPlayEnterDungeonRsp,
    ActivityClientPlayFinishReq => ActivityClientPlayFinishRsp,
    ActivityClientPlayGetFriendRecordListReq => ActivityClientPlayGetFriendRecordListRsp,
    AdventurerStatueEditStatueCombinationReq => AdventurerStatueEditStatueCombinationRsp,
    AkaFesRhythmFinishPlayReq => AkaFesRhythmFinishPlayRsp,
    ChannelerSlabEnterLoopDungeonReq => ChannelerSlabEnterLoopDungeonRsp,
    ChannelerSlabLoopDungeonSelectConditionReq => ChannelerSlabLoopDungeonSelectConditionRsp,
    ChannelerSlabLoopDungeonTakeFirstPassRewardReq => ChannelerSlabLoopDungeonTakeFirstPassRewardRsp,
    ChannelerSlabSaveAssistInfoReq => ChannelerSlabSaveAssistInfoRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    CoinCollectChooseSkillReq => CoinCollectChooseSkillRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    CrystalLinkEnterDungeonReq => CrystalLinkEnterDungeonRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    ElectroherculesBattleSelectDifficultyReq => ElectroherculesBattleSelectDifficultyRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    FleurFairMusicGameStartReq => FleurFairMusicGameStartRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    FleurFairReplayMiniGameReq => FleurFairReplayMiniGameRsp,
    GetActivityPreviewAvatarInfoReq => GetActivityPreviewAvatarInfoRsp,
    GetRecommendedMusicGameBookReq => GetRecommendedMusicGameBookRsp,
    JourneyFinishPlayGearReq => JourneyFinishPlayGearRsp,
    LanV6CardSetFavoriteReq => LanV6CardSetFavoriteRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    LeyLineChallengeChangeTeamReq => LeyLineChallengeChangeTeamRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    LeyLineChallengeCommitRecordReq => LeyLineChallengeCommitRecordRsp,
    MonsterChessV2ArtifactSelectReq => MonsterChessV2ArtifactSelectRsp,
    MonsterChessV2FlagSelectReq => MonsterChessV2FlagSelectRsp,
    MonsterChessV2FlagUpgradeReq => MonsterChessV2FlagUpgradeRsp,
    MusicGameBookSettleReq => MusicGameBookSettleRsp,
    MusicGameBookStartReq => MusicGameBookStartRsp,
    // The game seam answers it only with world-dungeon; this covers the builds without.
    RogueSwitchAvatarReq => RogueSwitchAvatarRsp,
    SeaLampContributeItemReq => SeaLampContributeItemRsp,
    SeaLampTakeContributionRewardReq => SeaLampTakeContributionRewardRsp,
    SeaLampTakePhaseRewardReq => SeaLampTakePhaseRewardRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    SelectAsterMidDifficultyReq => SelectAsterMidDifficultyRsp,
    SpiceActivityProcessFoodReq => SpiceActivityProcessFoodRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    StartArenaChallengeLevelReq => StartArenaChallengeLevelRsp,
    // The game seam answers it only with world-play; this covers the builds without.
    StartBuoyantCombatGalleryReq => StartBuoyantCombatGalleryRsp,
    SumoSwitchTeamReq => SumoSwitchTeamRsp,
    // The game seam answers it only with world-dungeon; this covers the builds without.
    TriggerRoguelikeRuneReq => TriggerRoguelikeRuneRsp,
    UseTreasureKeyReq => UseTreasureKeyRsp,
    WeekActiveGetRewardReq => WeekActiveGetRewardRsp,
    WeekActiveSelectAvatarReq => WeekActiveSelectAvatarRsp,
}

/// Registers tower defense, whose requests sit in `cmd_tower.proto`, not `cmd_activity.proto`.
pub(crate) fn register_tower_defense_stubs(r: &mut Registrar) {
    r.on_request_fallback(on_tower_defense_enter);
    r.on_request_fallback(on_tower_defense_operation);
}

fn on_tower_defense_enter(
    _: &mut World,
    _: &HandlerCtx,
    req: TowerDefenseEnterDungeonReq,
) -> TowerDefenseEnterDungeonRsp {
    stubbed("TowerDefenseEnterDungeonReq");
    TowerDefenseEnterDungeonRsp {
        retcode: Retcode::ACTIVITY_CLOSE.0,
        level_id: req.level_id,
        skill_id_list: req.skill_id_list,
        is_restart: req.is_restart,
        ..TowerDefenseEnterDungeonRsp::default()
    }
}

fn on_tower_defense_operation(
    _: &mut World,
    _: &HandlerCtx,
    req: TowerDefenseOperationReq,
) -> TowerDefenseOperationRsp {
    stubbed("TowerDefenseOperationReq");
    TowerDefenseOperationRsp {
        retcode: Retcode::ACTIVITY_CLOSE.0,
        op: req.op.map(echoed_op),
        ..TowerDefenseOperationRsp::default()
    }
}

fn echoed_op(op: tower_defense_operation_req::Op) -> tower_defense_operation_rsp::Op {
    use tower_defense_operation_req::Op as Asked;
    use tower_defense_operation_rsp::Op as Echoed;

    match op {
        Asked::BuildOp(op) => Echoed::BuildOp(op),
        Asked::DestroyOp(op) => Echoed::DestroyOp(op),
        Asked::UpgradeOp(op) => Echoed::UpgradeOp(op),
        Asked::RedrawOp(op) => Echoed::RedrawOp(op),
        Asked::SkillOp(op) => Echoed::SkillOp(op),
        Asked::ConfirmChallengeFinishOp(op) => Echoed::ConfirmChallengeFinishOp(op),
        Asked::ArtifactOp(op) => Echoed::ArtifactOp(op),
    }
}

/// One `debug!` per request name per process.
fn stubbed(name: &'static str) {
    static SEEN: Mutex<BTreeSet<&str>> = Mutex::new(BTreeSet::new());
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if seen.insert(name) {
        debug!("{name} answered as a closed activity: its kind is not designed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const SCHEMA: &str = include_str!("../../../open-shen-proto/base/proto/cmd_activity.proto");
    /// The last twenty-four are the game seam's: dungeon starts, plays, the arena, rewards, picks.
    const HANDLED: [&str; 75] = [
        "ActivityBannerClearReq",
        "ActivitySelectAvatarCardReq",
        "ActivityTakeAllScoreRewardReq",
        "ActivityTakeScoreRewardReq",
        "ActivityTakeWatcherRewardBatchReq",
        "ActivityTakeWatcherRewardReq",
        "BartenderCancelOrderReq",
        "BartenderCompleteOrderReq",
        "BartenderGetFormulaReq",
        "BlessingAcceptGivePicReq",
        "ChannellerSlabLoopDungeonSelectConditionReq",
        "ChannellerSlabLoopDungeonTakeFirstPassRewardReq",
        "ChannellerSlabLoopDungeonTakeScoreRewardReq",
        "ChannellerSlabSaveAssistInfoReq",
        "ChannellerSlabTakeoffBuffReq",
        "ChannellerSlabWearBuffReq",
        "EchoShellTakeRewardReq",
        "EffigyChallengeV2ChooseSkillReq",
        "EquipRoguelikeRuneReq",
        "ExpeditionRecallReq",
        "ExpeditionStartReq",
        "ExpeditionTakeRewardReq",
        "FleurFairMusicGameSettleReq",
        "FungusCultivateReq",
        "FungusRenameReq",
        "GachaActivityTakeRewardReq",
        "GearActivityFinishPlayPictureReq",
        "GetActivityInfoReq",
        "GetActivityScheduleReq",
        "GetAuthSalesmanInfoReq",
        "GetExpeditionAssistInfoListReq",
        "LanternRiteDoFireworksReformReq",
        "LeyLineChallengeSetReliquaryReq",
        "LeyLineChallengeGetResidentInfoReq",
        "LeyLineChallengeGetPopularAvatarReq",
        "LeyLineChallengeGetFriendDataReq",
        "SalesmanDeliverItemReq",
        "SalesmanTakeRewardReq",
        "SalesmanTakeSpecialRewardReq",
        "SelectEffigyChallengeConditionReq",
        "SpiceActivityFinishMakeSpiceReq",
        "StartRogueDiaryPlayReq",
        "TakeEffigyFirstPassRewardReq",
        "UpdateSalvageBundleMarkReq",
        "UpgradeRoguelikeShikigamiReq",
        "VintageMarketDeliverItemReq",
        "VintageMarketFinishStorePlayReq",
        "VintageMarketStartStorePlayReq",
        "VintageMarketStoreChooseStrategyReq",
        "VintageMarketStoreUnlockSlotReq",
        "VintageMarketStoreViewStrategyReq",
        "ChannellerSlabEnterLoopDungeonReq",
        "EffigyChallengeV2EnterDungeonReq",
        "EnterChessDungeonReq",
        "EnterIrodoriChessDungeonReq",
        "MistTrialSelectAvatarAndEnterDungeonReq",
        "StartEffigyChallengeReq",
        "HideAndSeekSelectSkillReq",
        "CheckArenaChallengeLevelReq",
        "EnterArenaChallengeLevelReq",
        "EnterTrialAvatarActivityDungeonReq",
        "ReceivedTrialAvatarActivityRewardReq",
        "LeyLineChallengeConfirmTeamReq",
        "LeyLineChallengeTakeReliquaryRewardReq",
        "CrystalLinkEnterDungeonReq",
        "GravenInnocencePhotoFinishReq",
        "CoinCollectChooseSkillReq",
        "ElectroherculesBattleSelectDifficultyReq",
        "StartArenaChallengeLevelReq",
        "StartBuoyantCombatGalleryReq",
        "TriggerRoguelikeRuneReq",
        "SelectAsterMidDifficultyReq",
        "RogueSwitchAvatarReq",
        "FleurFairMusicGameStartReq",
        "FleurFairReplayMiniGameReq",
    ];

    /// Activity pairs the base schema keeps in `cmd_misc.proto` and `cmd_ugc.proto`.
    const OUTSIDE_CMD_ACTIVITY: [&str; 4] = [
        "AdventurerStatueEditStatueCombinationReq",
        "LanV6CardSetFavoriteReq",
        "WeekActiveGetRewardReq",
        "WeekActiveSelectAvatarReq",
    ];

    /// Names of the schema's messages that carry a command id.
    fn commands() -> BTreeSet<&'static str> {
        let mut found = BTreeSet::new();
        let mut current = None;
        for line in SCHEMA.lines() {
            if let Some(name) = line.strip_prefix("message ") {
                current = name.split_whitespace().next();
            } else if line.contains("option (open_shen.command)")
                && let Some(name) = current
            {
                found.insert(name);
            }
        }

        found
    }

    #[test]
    fn every_cmd_activity_request_has_a_handler_or_a_stub() {
        let commands = commands();
        let answerable = commands.iter().filter(|name| {
            let stem = name.strip_suffix("Req");
            stem.is_some_and(|stem| commands.contains(format!("{stem}Rsp").as_str()))
        });

        let answerable: BTreeSet<&str> = answerable.copied().collect();

        let mut covered: BTreeSet<&str> = STUBBED.iter().copied().collect();
        covered.extend(HANDLED);
        for outside in OUTSIDE_CMD_ACTIVITY {
            assert!(covered.remove(outside), "{outside} is not stubbed");
        }

        assert_eq!(covered, answerable);
    }

    #[test]
    fn a_stub_answers_activity_close() {
        let mut harness = Harness::new();
        let req = SeaLampContributeItemReq::default();
        let rsp: SeaLampContributeItemRsp = harness.request(req.into());
        assert_eq!(rsp.retcode, Retcode::ACTIVITY_CLOSE.0);
    }
}
