//! Answers for the requests of activity kinds no plan designed, so their menus never hang.

use std::collections::BTreeSet;
use std::sync::Mutex;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AkaFesRhythmFinishPlayReq, AkaFesRhythmFinishPlayRsp, BartenderCancelOrderReq,
    BartenderCancelOrderRsp, BartenderCompleteOrderReq, BartenderCompleteOrderRsp,
    BartenderGetFormulaReq, BartenderGetFormulaRsp, BlessingAcceptGivePicReq,
    BlessingAcceptGivePicRsp, ChannelerSlabEnterLoopDungeonReq, ChannelerSlabEnterLoopDungeonRsp,
    ChannelerSlabLoopDungeonSelectConditionReq, ChannelerSlabLoopDungeonSelectConditionRsp,
    ChannelerSlabLoopDungeonTakeFirstPassRewardReq, ChannelerSlabLoopDungeonTakeFirstPassRewardRsp,
    ChannelerSlabSaveAssistInfoReq, ChannelerSlabSaveAssistInfoRsp,
    ChannellerSlabLoopDungeonSelectConditionReq, ChannellerSlabLoopDungeonSelectConditionRsp,
    ChannellerSlabLoopDungeonTakeFirstPassRewardReq,
    ChannellerSlabLoopDungeonTakeFirstPassRewardRsp, ChannellerSlabSaveAssistInfoReq,
    ChannellerSlabSaveAssistInfoRsp, CoinCollectChooseSkillReq, CoinCollectChooseSkillRsp,
    CrystalLinkEnterDungeonReq, CrystalLinkEnterDungeonRsp, EchoShellTakeRewardReq,
    EchoShellTakeRewardRsp, EffigyChallengeV2ChooseSkillReq, EffigyChallengeV2ChooseSkillRsp,
    ElectroherculesBattleSelectDifficultyReq, ElectroherculesBattleSelectDifficultyRsp,
    EnterChessDungeonReq, EnterChessDungeonRsp, EnterIrodoriChessDungeonReq,
    EnterIrodoriChessDungeonRsp, EnterTrialAvatarActivityDungeonReq,
    EnterTrialAvatarActivityDungeonRsp, EquipRoguelikeRuneReq, EquipRoguelikeRuneRsp,
    ExpeditionStartReq, ExpeditionStartRsp, FleurFairMusicGameSettleReq,
    FleurFairMusicGameSettleRsp, FleurFairMusicGameStartReq, FleurFairMusicGameStartRsp,
    FleurFairReplayMiniGameReq, FleurFairReplayMiniGameRsp, FungusCultivateReq, FungusCultivateRsp,
    FungusRenameReq, FungusRenameRsp, GachaActivityTakeRewardReq, GachaActivityTakeRewardRsp,
    GearActivityFinishPlayPictureReq, GearActivityFinishPlayPictureRsp,
    GravenInnocencePhotoFinishReq, GravenInnocencePhotoFinishRsp, LanternRiteDoFireworksReformReq,
    LanternRiteDoFireworksReformRsp, ReceivedTrialAvatarActivityRewardReq,
    ReceivedTrialAvatarActivityRewardRsp, RogueSwitchAvatarReq, RogueSwitchAvatarRsp,
    SalesmanTakeRewardReq, SalesmanTakeRewardRsp, SeaLampContributeItemReq,
    SeaLampContributeItemRsp, SeaLampTakeContributionRewardReq, SeaLampTakeContributionRewardRsp,
    SeaLampTakePhaseRewardReq, SeaLampTakePhaseRewardRsp, SelectAsterMidDifficultyReq,
    SelectAsterMidDifficultyRsp, SelectEffigyChallengeConditionReq,
    SelectEffigyChallengeConditionRsp, SpiceActivityFinishMakeSpiceReq,
    SpiceActivityFinishMakeSpiceRsp, StartArenaChallengeLevelReq, StartArenaChallengeLevelRsp,
    StartBuoyantCombatGalleryReq, StartBuoyantCombatGalleryRsp, StartRogueDiaryPlayReq,
    StartRogueDiaryPlayRsp, SumoSwitchTeamReq, SumoSwitchTeamRsp, TakeEffigyFirstPassRewardReq,
    TakeEffigyFirstPassRewardRsp, TriggerRoguelikeRuneReq, TriggerRoguelikeRuneRsp,
    UpdateSalvageBundleMarkReq, UpdateSalvageBundleMarkRsp, UpgradeRoguelikeShikigamiReq,
    UpgradeRoguelikeShikigamiRsp, VintageMarketDeliverItemReq, VintageMarketDeliverItemRsp,
    VintageMarketFinishStorePlayReq, VintageMarketFinishStorePlayRsp,
    VintageMarketStartStorePlayReq, VintageMarketStartStorePlayRsp,
    VintageMarketStoreChooseStrategyReq, VintageMarketStoreChooseStrategyRsp,
    VintageMarketStoreUnlockSlotReq, VintageMarketStoreUnlockSlotRsp,
    VintageMarketStoreViewStrategyReq, VintageMarketStoreViewStrategyRsp,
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

// Every command pair of the base schema's `cmd_activity.proto` the base handlers leave over.
activity_stubs! {
    AkaFesRhythmFinishPlayReq => AkaFesRhythmFinishPlayRsp,
    BartenderCancelOrderReq => BartenderCancelOrderRsp,
    BartenderCompleteOrderReq => BartenderCompleteOrderRsp,
    BartenderGetFormulaReq => BartenderGetFormulaRsp,
    BlessingAcceptGivePicReq => BlessingAcceptGivePicRsp,
    ChannelerSlabEnterLoopDungeonReq => ChannelerSlabEnterLoopDungeonRsp,
    ChannelerSlabLoopDungeonSelectConditionReq => ChannelerSlabLoopDungeonSelectConditionRsp,
    ChannelerSlabLoopDungeonTakeFirstPassRewardReq => ChannelerSlabLoopDungeonTakeFirstPassRewardRsp,
    ChannelerSlabSaveAssistInfoReq => ChannelerSlabSaveAssistInfoRsp,
    ChannellerSlabLoopDungeonSelectConditionReq => ChannellerSlabLoopDungeonSelectConditionRsp,
    ChannellerSlabLoopDungeonTakeFirstPassRewardReq => ChannellerSlabLoopDungeonTakeFirstPassRewardRsp,
    ChannellerSlabSaveAssistInfoReq => ChannellerSlabSaveAssistInfoRsp,
    CoinCollectChooseSkillReq => CoinCollectChooseSkillRsp,
    CrystalLinkEnterDungeonReq => CrystalLinkEnterDungeonRsp,
    EchoShellTakeRewardReq => EchoShellTakeRewardRsp,
    EffigyChallengeV2ChooseSkillReq => EffigyChallengeV2ChooseSkillRsp,
    ElectroherculesBattleSelectDifficultyReq => ElectroherculesBattleSelectDifficultyRsp,
    EnterChessDungeonReq => EnterChessDungeonRsp,
    EnterIrodoriChessDungeonReq => EnterIrodoriChessDungeonRsp,
    EnterTrialAvatarActivityDungeonReq => EnterTrialAvatarActivityDungeonRsp,
    EquipRoguelikeRuneReq => EquipRoguelikeRuneRsp,
    ExpeditionStartReq => ExpeditionStartRsp,
    FleurFairMusicGameSettleReq => FleurFairMusicGameSettleRsp,
    FleurFairMusicGameStartReq => FleurFairMusicGameStartRsp,
    FleurFairReplayMiniGameReq => FleurFairReplayMiniGameRsp,
    FungusCultivateReq => FungusCultivateRsp,
    FungusRenameReq => FungusRenameRsp,
    GachaActivityTakeRewardReq => GachaActivityTakeRewardRsp,
    GearActivityFinishPlayPictureReq => GearActivityFinishPlayPictureRsp,
    GravenInnocencePhotoFinishReq => GravenInnocencePhotoFinishRsp,
    LanternRiteDoFireworksReformReq => LanternRiteDoFireworksReformRsp,
    ReceivedTrialAvatarActivityRewardReq => ReceivedTrialAvatarActivityRewardRsp,
    RogueSwitchAvatarReq => RogueSwitchAvatarRsp,
    SalesmanTakeRewardReq => SalesmanTakeRewardRsp,
    SeaLampContributeItemReq => SeaLampContributeItemRsp,
    SeaLampTakeContributionRewardReq => SeaLampTakeContributionRewardRsp,
    SeaLampTakePhaseRewardReq => SeaLampTakePhaseRewardRsp,
    SelectAsterMidDifficultyReq => SelectAsterMidDifficultyRsp,
    SelectEffigyChallengeConditionReq => SelectEffigyChallengeConditionRsp,
    SpiceActivityFinishMakeSpiceReq => SpiceActivityFinishMakeSpiceRsp,
    StartArenaChallengeLevelReq => StartArenaChallengeLevelRsp,
    StartBuoyantCombatGalleryReq => StartBuoyantCombatGalleryRsp,
    StartRogueDiaryPlayReq => StartRogueDiaryPlayRsp,
    SumoSwitchTeamReq => SumoSwitchTeamRsp,
    TakeEffigyFirstPassRewardReq => TakeEffigyFirstPassRewardRsp,
    TriggerRoguelikeRuneReq => TriggerRoguelikeRuneRsp,
    UpdateSalvageBundleMarkReq => UpdateSalvageBundleMarkRsp,
    UpgradeRoguelikeShikigamiReq => UpgradeRoguelikeShikigamiRsp,
    VintageMarketDeliverItemReq => VintageMarketDeliverItemRsp,
    VintageMarketFinishStorePlayReq => VintageMarketFinishStorePlayRsp,
    VintageMarketStartStorePlayReq => VintageMarketStartStorePlayRsp,
    VintageMarketStoreChooseStrategyReq => VintageMarketStoreChooseStrategyRsp,
    VintageMarketStoreUnlockSlotReq => VintageMarketStoreUnlockSlotRsp,
    VintageMarketStoreViewStrategyReq => VintageMarketStoreViewStrategyRsp,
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

    const SCHEMA: &str = include_str!("../../open-shen-proto/base/proto/cmd_activity.proto");
    /// The last seven are the game seam's: four starts enter a dungeon, then a play and the arena.
    const HANDLED: [&str; 13] = [
        "ActivityBannerClearReq",
        "ActivitySelectAvatarCardReq",
        "ActivityTakeScoreRewardReq",
        "ActivityTakeWatcherRewardBatchReq",
        "ActivityTakeWatcherRewardReq",
        "GetActivityInfoReq",
        "ChannellerSlabEnterLoopDungeonReq",
        "EffigyChallengeV2EnterDungeonReq",
        "MistTrialSelectAvatarAndEnterDungeonReq",
        "StartEffigyChallengeReq",
        "HideAndSeekSelectSkillReq",
        "CheckArenaChallengeLevelReq",
        "EnterArenaChallengeLevelReq",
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
