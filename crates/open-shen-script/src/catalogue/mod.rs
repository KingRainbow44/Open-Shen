//! Every `ScriptLib` name a script can call, and where its signature is known from.

pub(crate) mod stub;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnClass {
    Log,
    Group,
    Gadget,
    Monster,
    Player,
    Entity,
    Scene,
    Region,
    Quest,
    Activity,
    Challenge,
    Dungeon,
    Play,
    Home,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Bound by the 3.4 ScriptLib.
    Official,
    /// Known from a reference implementation only.
    Reference,
    /// Post-3.4, read from its 7.1-era call sites.
    Recovered,
    /// Post-3.4 and ambiguous at its call sites: a stub or a neutral binding until it is settled.
    Unrecovered,
    /// Official does this too, but nothing says what its function is called.
    Own,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Milestone {
    M2,
    M3,
    M5,
    M6,
    M7,
    M8,
}

/// What an unbound name returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    Zero,
    MinusOne,
    False,
    EmptyTable,
    EmptyString,
    /// `{x = 0, y = 0, z = 0}`, for the two `Vector3` getters.
    ZeroVector,
    Nil,
}

#[derive(Clone, Copy, Debug)]
pub struct CatalogueEntry {
    pub name: &'static str,
    pub class: FnClass,
    /// The crate that binds it, named in the stub's log line.
    pub provider: &'static str,
    pub origin: Origin,
    pub milestone: Milestone,
    pub fallback: Fallback,
}

pub fn entry(name: &str) -> Option<&'static CatalogueEntry> {
    let index = CATALOGUE
        .binary_search_by(|entry| entry.name.cmp(name))
        .ok()?;
    Some(&CATALOGUE[index])
}

pub(crate) const CORE: &str = "open-shen-script";
const ABILITY: &str = "open-shen-script-world-ability";
const GADGET: &str = "open-shen-script-world-gadget";
const DUNGEON: &str = "open-shen-script-world-dungeon";
const PLAY: &str = "open-shen-script-world-play";
const HOME: &str = "open-shen-script-world-home";
const QUEST: &str = "open-shen-script-player-quest";
const EXPLORATION: &str = "open-shen-script-feature-exploration";
const ACTIVITY: &str = "open-shen-script-feature-activity";
const WIDGET: &str = "open-shen-script-feature-widget";
const UGC: &str = "open-shen-script-feature-ugc";
/// Limited-time activity functions nobody binds.
const STUB: &str = "stub only";

/// One row per name: `"Name" Class PROVIDER Origin Milestone Fallback;`.
macro_rules! catalogue {
    ($($name:literal $class:ident $provider:ident $origin:ident $milestone:ident $fallback:ident;)*) => {
        &[$(CatalogueEntry {
            name: $name,
            class: FnClass::$class,
            provider: $provider,
            origin: Origin::$origin,
            milestone: Milestone::$milestone,
            fallback: Fallback::$fallback,
        },)*]
    };
}

/// Sorted by name in byte order, so `entry` can binary search it.
pub const CATALOGUE: &[CatalogueEntry] = catalogue! {
    "ActivateDungeonCheckPoint" Dungeon DUNGEON Official M7 Zero;
    "ActivateGroupLinkBundle" Activity EXPLORATION Official M8 MinusOne;
    "ActivateGroupLinkBundleByBundleId" Activity EXPLORATION Official M8 MinusOne;
    "ActiveChallenge" Challenge CORE Official M2 Zero;
    "ActiveGadgetItemGiving" Activity QUEST Official M5 MinusOne;
    "AddBlossomScheduleProgressByGroupId" Activity EXPLORATION Official M8 Zero;
    "AddChallengeDuration" Challenge CORE Official M2 Zero;
    "AddChallengeProgress" Challenge CORE Official M2 Zero;
    "AddChessBuildingPoints" Play PLAY Official M8 MinusOne;
    "AddEntityGlobalFloatValueByConfigId" Entity ABILITY Official M3 Zero;
    "AddEntityGlobalFloatValueByEntityId" Entity ABILITY Official M3 Zero;
    "AddExhibitionAccumulableData" Activity ACTIVITY Official M8 MinusOne;
    "AddExhibitionAccumulableDataAfterSuccess" Activity ACTIVITY Official M8 MinusOne;
    "AddExhibitionAccumulableDataById" Activity ACTIVITY Official M8 MinusOne;
    "AddExhibitionReplaceableData" Activity ACTIVITY Official M8 MinusOne;
    "AddExhibitionReplaceableDataAfterSuccess" Activity ACTIVITY Official M8 MinusOne;
    "AddExhibitionReplaceableDataById" Activity ACTIVITY Official M8 MinusOne;
    "AddExtraFlowSuite" Group CORE Official M2 Zero;
    "AddExtraGroupSuite" Group CORE Official M2 Zero;
    "AddFleurFairMultistagePlayBuffEnergy" Play PLAY Official M8 MinusOne;
    "AddGadgetPlayProgress" Play GADGET Official M8 MinusOne;
    "AddGalleryProgressScore" Play PLAY Official M8 Zero;
    "AddIrodoriChessBuildingPoints" Play PLAY Official M8 MinusOne;
    "AddIrodoriChessTowerServerGlobalValue" Play PLAY Official M8 MinusOne;
    "AddMechanicusBuildingPoints" Play PLAY Official M8 MinusOne;
    "AddPlayerGroupVisionType" Player CORE Official M6 Zero;
    "AddQuestProgress" Quest QUEST Official M5 Zero;
    "AddRegionRecycleProgress" Activity EXPLORATION Official M8 MinusOne;
    "AddRegionSearchProgress" Activity EXPLORATION Official M8 MinusOne;
    "AddRegionalPlayVarValue" Activity EXPLORATION Official M8 MinusOne;
    "AddSceneMultiStagePlayUidValue" Play PLAY Official M8 MinusOne;
    "AddScenePlayBattleProgress" Play PLAY Official M8 MinusOne;
    "AddSceneTag" Scene CORE Official M5 Zero;
    "AddTeamEntityGlobalFloatValue" Player ABILITY Official M3 Zero;
    "AddTeamServerGlobalValue" Player ABILITY Official M3 Zero;
    "AssignPlayerShowTemplateReminder" Scene CORE Official M2 Zero;
    "AssignPlayerUidOpNotify" Player CORE Official M6 Zero;
    "AttachChildChallenge" Challenge CORE Official M2 Zero;
    "AttachGalleryAbilityGroup" Play PLAY Official M8 MinusOne;
    "AttachGalleryTeamAbilityGroup" Play PLAY Official M8 MinusOne;
    "AutoMonsterTide" Monster GADGET Official M3 Zero;
    "AutoPoolMonsterTide" Monster GADGET Official M3 Zero;
    "BeginCameraSceneLook" Scene CORE Official M2 Zero;
    "BeginCameraSceneLookWithTemplate" Scene CORE Official M2 Zero;
    "CancelGroupTimerEvent" Group CORE Official M2 Zero;
    "CarryGadget" Gadget GADGET Recovered M2 Zero;
    "CauseDungeonFail" Dungeon DUNGEON Official M7 Zero;
    "CauseDungeonSuccess" Dungeon DUNGEON Official M7 Zero;
    "ChangeDeathZone" Activity EXPLORATION Official M8 MinusOne;
    "ChangeGroupGadget" Gadget GADGET Official M2 Zero;
    "ChangeGroupTempValue" Group CORE Official M2 Zero;
    "ChangeGroupVariableValue" Group CORE Official M2 Zero;
    "ChangeGroupVariableValueByGroup" Group CORE Official M2 Zero;
    "ChangeToTargetLevelTag" Scene CORE Official M5 Zero;
    "ChangeToTargetLevelTagWithParamTable" Scene CORE Official M5 Zero;
    "CharAmusementMultistagePlaySwitchTeam" Play PLAY Official M8 MinusOne;
    "CharAmusementUpdateScore" Play PLAY Official M8 Nil;
    "CheckIsInGroup" Group CORE Official M2 False;
    "CheckIsInMpMode" Player CORE Official M6 False;
    "CheckRemainGadgetCountByGroupId" Gadget GADGET Official M2 MinusOne;
    "CheckSceneTag" Scene CORE Official M5 False;
    "ClearExhibitionReplaceableData" Activity ACTIVITY Official M8 MinusOne;
    "ClearExhibitionReplaceableDataById" Activity ACTIVITY Official M8 MinusOne;
    "ClearPermanentSeriesExhibitionData" Activity ACTIVITY Official M8 MinusOne;
    "ClearPlayerEyePoint" Player CORE Official M6 Zero;
    "ClearPoolMonsterTide" Monster GADGET Official M3 Zero;
    "CloseClimateArea" Scene CORE Official M5 Zero;
    "ContinueAutoMonster" Monster GADGET Official M3 Zero;
    "ContinueTimeAxis" Group CORE Official M2 Zero;
    "CreateAsterMidGeneralRewardGadget" Activity ACTIVITY Official M8 MinusOne;
    "CreateBlossomChestByGroupId" Activity EXPLORATION Official M8 Zero;
    "CreateChannellerSlabCampRewardGadget" Activity ACTIVITY Official M8 MinusOne;
    "CreateEffigyChallengeMonster" Activity ACTIVITY Official M8 MinusOne;
    "CreateFatherChallenge" Challenge CORE Official M2 Zero;
    "CreateFoundation" Gadget PLAY Official M8 MinusOne;
    "CreateFoundations" Gadget PLAY Official M8 MinusOne;
    "CreateGadget" Gadget GADGET Official M2 Zero;
    "CreateGadgetByConfigIdByPos" Gadget GADGET Official M2 Zero;
    "CreateGadgetByParamTable" Gadget GADGET Official M3 Zero;
    "CreateGadgetWave" Gadget GADGET Official M3 Zero;
    "CreateGadgetWithGlobalValue" Gadget GADGET Official M3 Zero;
    "CreateGather" Gadget GADGET Official M2 Zero;
    "CreateGroupTimerEvent" Group CORE Official M2 Zero;
    "CreateGroupTrigger" Group CORE Official M2 Zero;
    "CreateGroupVariable" Group CORE Recovered M2 Zero;
    "CreateMonster" Monster GADGET Official M2 Zero;
    "CreateMonsterByConfigIdByPos" Monster GADGET Official M2 Zero;
    "CreateMonsterByConfigIdByPosByBornType" Monster GADGET Official M2 Zero;
    "CreateMonsterFaceAvatar" Monster GADGET Official M2 Zero;
    "CreateMonsterWithGlobalValue" Monster GADGET Official M3 Zero;
    "CreateMonstersFromMonsterPool" Activity ACTIVITY Official M8 MinusOne;
    "CreateScenePlayGeneralRewardGadget" Play PLAY Official M8 MinusOne;
    "CreateTreasureMapSpotRewardGadget" Activity ACTIVITY Official M8 MinusOne;
    "CreateVariable" Group CORE Reference M8 Zero;
    "CreateVehicle" Gadget GADGET Official M8 Zero;
    "CrystalLinkDungeonTeamSetUp" Activity ACTIVITY Official M8 MinusOne;
    "DeactivateGroupLinkBundle" Activity EXPLORATION Official M8 MinusOne;
    "DeactivateGroupLinkBundleByBundleId" Activity EXPLORATION Official M8 MinusOne;
    "DelAllSubEntityByOriginOwnerConfigId" Entity CORE Official M3 Zero;
    "DelGalleryAbilityGroup" Play PLAY Official M8 MinusOne;
    "DelGalleryTeamAbilityGroup" Play PLAY Official M8 MinusOne;
    "DelPlayerGroupVisionType" Player CORE Official M6 Zero;
    "DelSceneTag" Scene CORE Official M5 Zero;
    "DelWorktopOption" Gadget GADGET Official M2 Zero;
    "DelWorktopOptionByGroupId" Gadget GADGET Official M2 Zero;
    "DestroyIrodoriChessTower" Play PLAY Official M8 MinusOne;
    "DigRetractAllWidget" Activity ACTIVITY Official M8 MinusOne;
    "DigSetSearchingTarget" Activity ACTIVITY Official M8 MinusOne;
    "DisableRoguelikeTrapBySgv" Activity ACTIVITY Official M8 MinusOne;
    "DoRoguelikeCardGachaByLua" Activity ACTIVITY Official M8 MinusOne;
    "DropSubfield" Gadget GADGET Official M3 Zero;
    "EndAllTimeAxis" Group CORE Official M2 Zero;
    "EndFatherChallenge" Challenge CORE Official M2 Zero;
    "EndMonsterTide" Monster GADGET Official M3 Zero;
    "EndPoolMonsterTide" Monster GADGET Official M3 Zero;
    "EndSceneMultiStagePlay" Play PLAY Official M8 MinusOne;
    "EndSceneMultiStagePlayStage" Play PLAY Official M8 MinusOne;
    "EndTimeAxis" Group CORE Official M2 Zero;
    "EnterCurve" Player CORE Recovered M2 Zero;
    "EnterCustomDungeonOfficialEdit" Activity UGC Official M8 MinusOne;
    "EnterPersistentDungeon" Dungeon DUNGEON Official M7 Zero;
    "EnterRogueCell" Activity ACTIVITY Official M8 MinusOne;
    "EnterRogueDungeonNextLevel" Activity ACTIVITY Official M8 MinusOne;
    "EnterWeatherArea" Scene CORE Official M5 Zero;
    "ExecuteActiveGroupLua" Group CORE Official M2 Zero;
    "ExecuteGadgetLua" Gadget GADGET Official M2 Zero;
    "ExecuteGroupLua" Group CORE Official M2 Zero;
    "ExpeditionChallengeEnterRegion" Activity ACTIVITY Official M8 MinusOne;
    "FailMistTrialDungeonChallenge" Activity ACTIVITY Official M8 MinusOne;
    "FailScenePlayBattle" Play PLAY Official M8 MinusOne;
    "FinishExpeditionChallenge" Activity ACTIVITY Official M8 MinusOne;
    "FinishFindHilichurlLevel" Activity ACTIVITY Official M8 MinusOne;
    "FinishFleurFairGalleryStageByUid" Play PLAY Official M8 MinusOne;
    "FinishGroupLinkBundle" Activity EXPLORATION Official M8 MinusOne;
    "FinishGroupLinkBundleByBundleId" Activity EXPLORATION Official M8 MinusOne;
    "FinishRandTask" Quest QUEST Official M5 Zero;
    "FinishRogueDiaryDungeonSingleRoom" Activity ACTIVITY Official M8 MinusOne;
    "ForbidPlayerRegionVision" Player CORE Official M6 Zero;
    "ForceRefreshAuthorityByConfigId" Entity CORE Official M3 Zero;
    "ForceSetIrodoriFoundationTowers" Activity PLAY Official M8 MinusOne;
    "GadgetLuaNotifyGroup" Group CORE Official M2 Zero;
    "GadgetPlayUidOp" Gadget GADGET Official M8 MinusOne;
    "GetActivityDayIndexByScheduleId" Activity ACTIVITY Official M8 Zero;
    "GetActivityOpenAndCloseTimeByScheduleId" Activity ACTIVITY Official M8 EmptyTable;
    "GetAranaraCollectableCountByTypeAndState" Activity EXPLORATION Official M8 MinusOne;
    "GetAvatarEntityIdByUid" Player CORE Official M6 MinusOne;
    "GetBlossomRefreshTypeByGroupId" Activity EXPLORATION Official M8 Zero;
    "GetBlossomScheduleStateByGroupId" Activity EXPLORATION Official M8 Zero;
    "GetBonusTreasureMapSolution" Activity ACTIVITY Official M8 EmptyTable;
    "GetBuiltGadgetId" Gadget GADGET Recovered M8 Zero;
    "GetChainLevel" Activity CORE Official M8 Zero;
    "GetChallengeTransaction" Challenge CORE Official M2 EmptyString;
    "GetChannellerSlabLoopDungeonLimitTime" Activity ACTIVITY Official M8 MinusOne;
    "GetCharAmusementGalleryTarget" Play PLAY Official M8 Zero;
    "GetCharAmusementMultistagePlayGalleryIdVec" Play PLAY Official M8 EmptyTable;
    "GetChessBuildingPoints" Play PLAY Official M8 Zero;
    "GetChessMonsterPoolIdVecByRound" Play PLAY Official M8 EmptyTable;
    "GetCoinCollectGalleryPlayerSkillInfo" Play PLAY Official M8 EmptyTable;
    "GetConfigIdByEntityId" Entity CORE Recovered M2 MinusOne;
    "GetContextGadgetConfigId" Gadget GADGET Official M2 MinusOne;
    "GetContextGadgetEntityId" Gadget GADGET Official M2 MinusOne;
    "GetContextGroupId" Group CORE Official M2 MinusOne;
    "GetCurFungusFighterPlotConfigIdList" Activity ACTIVITY Official M8 EmptyTable;
    "GetCurFungusFighterTrainingParams" Activity ACTIVITY Official M8 EmptyTable;
    "GetCurFungusFighterTrainingValidBackupFungusIdList" Activity ACTIVITY Official M8 EmptyTable;
    "GetCurTriggerCount" Group CORE Official M2 MinusOne;
    "GetCurrentCustomDungeonForbidSkill" Activity UGC Official M8 False;
    "GetCurrentCustomDungeonParamVec" Activity UGC Official M8 EmptyTable;
    "GetCurrentGroupWeather" Scene CORE Official M5 MinusOne;
    "GetCurrentLevelTagVec" Scene CORE Official M5 EmptyTable;
    "GetCustomDungeonCoinNum" Activity UGC Official M8 Zero;
    "GetCustomDungeonOpenRoomVec" Activity UGC Official M8 EmptyTable;
    "GetDeathZoneStatus" Activity EXPLORATION Official M8 MinusOne;
    "GetDungeonId" Dungeon DUNGEON Reference M7 MinusOne;
    "GetDungeonTeamPlayerNum" Dungeon DUNGEON Official M7 MinusOne;
    "GetDungeonTransaction" Dungeon DUNGEON Official M7 EmptyString;
    "GetEffigyChallengeLimitTime" Activity ACTIVITY Official M8 MinusOne;
    "GetEffigyChallengeMonsterLevel" Activity ACTIVITY Official M8 MinusOne;
    "GetEffigyChallengeV2DungeonDifficulty" Activity ACTIVITY Official M8 MinusOne;
    "GetEntityIdByConfigId" Entity CORE Official M2 MinusOne;
    "GetEntityType" Entity CORE Official M2 MinusOne;
    "GetExhibitionAccumulableData" Activity ACTIVITY Official M8 Zero;
    "GetExhibitionReplaceableData" Activity ACTIVITY Official M8 Zero;
    "GetFleurFairDungeonSectionId" Activity ACTIVITY Official M8 Zero;
    "GetFleurFairMultistagePlayBuffEnergy" Play PLAY Official M8 Zero;
    "GetFleurFairMultistagePlayGalleryIdVec" Play PLAY Official M8 EmptyTable;
    "GetFleurFairMultistagePlayGalleryTempValue" Play PLAY Official M8 Zero;
    "GetGadgetAbilityFloatValue" Entity ABILITY Official M3 Zero;
    "GetGadgetAbilityUIntValue" Entity ABILITY Official M3 Zero;
    "GetGadgetArguments" Gadget GADGET Official M2 EmptyTable;
    "GetGadgetConfigId" Gadget GADGET Official M2 MinusOne;
    "GetGadgetHpPercent" Entity GADGET Official M3 MinusOne;
    "GetGadgetIdByEntityId" Entity GADGET Official M2 MinusOne;
    "GetGadgetPlayProgress" Play GADGET Official M8 MinusOne;
    "GetGadgetPlayStage" Play GADGET Official M8 MinusOne;
    "GetGadgetPlayStageBeginProgress" Play GADGET Official M8 MinusOne;
    "GetGadgetPlayUidValue" Gadget GADGET Official M8 Zero;
    "GetGadgetState" Gadget GADGET Official M2 MinusOne;
    "GetGadgetStateBeginTime" Gadget GADGET Official M2 MinusOne;
    "GetGadgetStateByConfigId" Gadget GADGET Official M2 MinusOne;
    "GetGalleryProgressScore" Play PLAY Official M8 Zero;
    "GetGalleryTransaction" Play PLAY Official M8 EmptyString;
    "GetGalleryUidList" Play PLAY Official M8 EmptyTable;
    "GetGameHour" Scene CORE Official M2 MinusOne;
    "GetGameTimePassed" Scene CORE Official M2 EmptyTable;
    "GetGatherConfigIdList" Gadget GADGET Official M2 EmptyTable;
    "GetGearStartValue" Gadget GADGET Official M2 MinusOne;
    "GetGearStopValue" Gadget GADGET Official M2 MinusOne;
    "GetGivingItemList" Activity QUEST Official M8 EmptyTable;
    "GetGmtOffset" Scene CORE Official M2 MinusOne;
    "GetGroupAliveMonsterList" Monster GADGET Official M2 EmptyTable;
    "GetGroupIdByEntityId" Entity CORE Official M2 MinusOne;
    "GetGroupLogicStateValue" Group CORE Official M2 MinusOne;
    "GetGroupLogicStateValueByGroup" Group CORE Official M2 MinusOne;
    "GetGroupMonsterCount" Monster GADGET Official M2 MinusOne;
    "GetGroupMonsterCountByGroupId" Monster GADGET Official M2 MinusOne;
    "GetGroupSuite" Group CORE Official M2 MinusOne;
    "GetGroupTempValue" Group CORE Official M2 MinusOne;
    "GetGroupVariableValue" Group CORE Official M2 MinusOne;
    "GetGroupVariableValueByGroup" Group CORE Official M2 MinusOne;
    "GetHideAndSeekHunter" Play PLAY Official M8 Zero;
    "GetHideAndSeekMap" Play PLAY Official M8 Zero;
    "GetHideAndSeekPlayGalleryId" Play PLAY Official M8 Zero;
    "GetHideAndSeekPlayIndex" Activity ACTIVITY Official M8 Zero;
    "GetHideAndSeekPlayerSkillList" Activity ACTIVITY Official M8 EmptyTable;
    "GetHideAndSeekPreyUidList" Play PLAY Official M8 EmptyTable;
    "GetHostCityLevel" Activity EXPLORATION Official M8 MinusOne;
    "GetHostQuestState" Quest QUEST Official M5 MinusOne;
    "GetHuntingMonsterExtraSuiteIndexVec" Activity EXPLORATION Official M8 EmptyTable;
    "GetIrodoriChessBuildingPoints" Play PLAY Official M8 Zero;
    "GetIrodoriChessSelectedCards" Play PLAY Official M8 EmptyTable;
    "GetLanternRiteValue" Activity ACTIVITY Official M8 Zero;
    "GetLevelTagNameById" Scene CORE Official M5 EmptyString;
    "GetLunaRiteSacrificeNum" Activity ACTIVITY Official M8 Zero;
    "GetMechanicusBuildingPoints" Play PLAY Official M8 Zero;
    "GetMechanicusMonsterPoolVec" Play PLAY Official M8 EmptyTable;
    "GetMonsterAbilityFloatValue" Entity ABILITY Official M3 Zero;
    "GetMonsterAffixListByConfigId" Monster GADGET Official M2 EmptyTable;
    "GetMonsterConfigId" Monster GADGET Official M2 MinusOne;
    "GetMonsterHp" Entity GADGET Official M3 MinusOne;
    "GetMonsterHpPercent" Entity GADGET Official M3 MinusOne;
    "GetMonsterID" Monster GADGET Reference M8 MinusOne;
    "GetMonsterIdByEntityId" Entity GADGET Official M2 MinusOne;
    "GetNpcConfigId" Gadget GADGET Official M2 MinusOne;
    "GetOfferingLevel" Activity EXPLORATION Official M8 Zero;
    "GetOpeningDungeonListByRosterId" Dungeon DUNGEON Official M7 EmptyTable;
    "GetPlatformArrayInfoByPointId" Gadget GADGET Official M2 Nil;
    "GetPlatformPointArray" Gadget GADGET Official M2 EmptyTable;
    "GetPlayerGroupVisionType" Player CORE Official M6 EmptyTable;
    "GetPlayerItemNum" Player CORE Official M2 MinusOne;
    "GetPlayerVehicleType" Player GADGET Official M2 MinusOne;
    "GetPosByEntityId" Entity CORE Official M2 ZeroVector;
    "GetPotionDungeonAffixParams" Activity ACTIVITY Official M8 EmptyTable;
    "GetQuestState" Quest QUEST Official M5 MinusOne;
    "GetQuestStateByUid" Quest QUEST Official M5 MinusOne;
    "GetRegionConfigId" Region CORE Official M2 MinusOne;
    "GetRegionEntityCount" Region CORE Official M2 MinusOne;
    "GetRegionalPlayVarValue" Activity EXPLORATION Official M8 Zero;
    "GetRogueCellState" Activity ACTIVITY Official M8 Zero;
    "GetRogueDiaryDungeonStage" Activity ACTIVITY Official M8 Zero;
    "GetRogueDiaryRoundAndRoom" Activity ACTIVITY Official M8 EmptyTable;
    "GetRotationByEntityId" Entity CORE Official M2 ZeroVector;
    "GetSceneMultiStagePlayUidValue" Play PLAY Official M8 Zero;
    "GetSceneOwnerUid" Scene CORE Official M2 MinusOne;
    "GetScenePlayBattleHostUid" Play PLAY Official M8 Zero;
    "GetScenePlayBattleProgress" Play PLAY Official M8 MinusOne;
    "GetScenePlayBattleStage" Play PLAY Official M8 MinusOne;
    "GetScenePlayBattleStageBeginProgress" Play PLAY Official M8 MinusOne;
    "GetScenePlayBattleType" Play PLAY Official M8 Zero;
    "GetScenePlayBattleUidValue" Play PLAY Official M8 MinusOne;
    "GetSceneTimeSeconds" Scene CORE Official M2 MinusOne;
    "GetSceneUidList" Scene CORE Official M2 EmptyTable;
    "GetSeaLampActivityPhase" Activity STUB Reference M8 MinusOne;
    "GetServerTime" Scene CORE Official M2 MinusOne;
    "GetServerTimeByDate" Scene CORE Official M2 MinusOne;
    "GetServerTimeByWeek" Scene CORE Official M2 MinusOne;
    "GetSurroundUidList" Player CORE Official M6 EmptyTable;
    "GetTeamAbilityFloatValue" Player ABILITY Official M3 Zero;
    "GetTeamAbilityUIntValue" Player ABILITY Official M3 Zero;
    "GetTeamEntityIdByUid" Player CORE Official M6 MinusOne;
    "GetTeamServerGlobalValue" Player ABILITY Official M3 Zero;
    "GetTeamUidByEntityId" Player CORE Recovered M6 MinusOne;
    "GetTimeOffsetSec" Scene CORE Official M2 MinusOne;
    "GetTreasureSeelieDayByGroupId" Activity ACTIVITY Official M8 MinusOne;
    "GetUidByAvatarEntityId" Player CORE Official M6 MinusOne;
    "GetUidByTeamEntityId" Player CORE Official M6 MinusOne;
    "GetVariableValue" Group CORE Reference M8 MinusOne;
    "GoBackGroupSuite" Group CORE Official M2 Zero;
    "GoToFlowSuite" Group CORE Official M2 Zero;
    "GoToGroupSuite" Group CORE Official M2 Zero;
    "HideScenePoint" Scene CORE Official M5 Zero;
    "InitGalleryProgressScore" Play PLAY Official M8 Zero;
    "InitGalleryProgressWithScore" Play PLAY Official M8 Zero;
    "InitSceneMultistagePlay" Play PLAY Official M8 MinusOne;
    "InitTimeAxis" Group CORE Official M2 Zero;
    "InstableSprayGetSGVByBuffId" Activity PLAY Official M8 EmptyString;
    "InstableSprayRandomBuffs" Activity PLAY Official M8 EmptyTable;
    "InvaildGravenPhotoBundleMark" Activity ACTIVITY Official M8 Nil;
    "IsChallengeStartedByChallengeId" Challenge CORE Official M2 False;
    "IsChallengeStartedByChallengeIndex" Challenge CORE Official M2 False;
    "IsChannellerSlabLoopDungeonConditionSelected" Activity ACTIVITY Official M8 False;
    "IsEffigyChallengeConditionSelected" Activity ACTIVITY Official M8 False;
    "IsFungusCaptured" Activity ACTIVITY Official M8 MinusOne;
    "IsGalleryStart" Play PLAY Official M8 False;
    "IsGroupDead" Group CORE Official M2 False;
    "IsGroupRegisteredInCurScene" Group CORE Official M2 False;
    "IsInRegion" Region CORE Official M2 False;
    "IsInWidgetCaptureMonsterMatchTags" Activity WIDGET Official M8 False;
    "IsLevelTagChangeInCD" Scene CORE Official M5 False;
    "IsPlayerAllAvatarDie" Player CORE Official M2 False;
    "IsPlayerTransmittable" Player CORE Official M2 False;
    "IsRogueBossCellPrevCellFinish" Activity ACTIVITY Official M8 False;
    "IsWidgetEquipped" Activity WIDGET Official M8 False;
    "KillEntityByConfigId" Entity CORE Official M2 Zero;
    "KillExtraFlowSuite" Group CORE Official M2 Zero;
    "KillExtraGroupSuite" Group CORE Official M2 Zero;
    "KillGroupEntity" Entity CORE Official M2 Zero;
    "KillMonsterTide" Monster GADGET Official M3 Zero;
    "LendAvatarAbility" Player ABILITY Own M5 MinusOne;
    "LockCurScenePoint" Scene CORE Official M5 Zero;
    "LockForce" Player CORE Official M2 Zero;
    "LockMonsterHp" Entity GADGET Official M3 Zero;
    "MarkGroupLuaAction" Player CORE Official M2 Zero;
    "MarkPlayerAction" Player CORE Official M2 Zero;
    "ModifyClimatePolygonParamTable" Scene CORE Official M5 Zero;
    "ModifyFatherChallengeProperty" Challenge CORE Official M2 Zero;
    "MoveAvatarByPointArray" Player CORE Official M5 Zero;
    "MoveAvatarByPointArrayWithTemplate" Player CORE Official M5 Zero;
    "MoveGadgetOnCurve" Gadget GADGET Recovered M2 Zero;
    "MovePlayerToPos" Player CORE Official M5 Zero;
    "NotifyAllPlayerPerformOperation" Player CORE Official M2 Zero;
    "NotifyQuestWorktopSelection" Quest GADGET Official M5 Zero;
    "PauseAutoMonsterTide" Monster GADGET Official M3 Zero;
    "PauseAutoPoolMonsterTide" Monster GADGET Official M3 Zero;
    "PauseChallenge" Challenge CORE Official M2 Zero;
    "PauseTimeAxis" Group CORE Official M2 Zero;
    "PlacePlayerTrain" Gadget GADGET Own M5 MinusOne;
    "PlayCutScene" Scene CORE Official M5 Zero;
    "PlayCutSceneWithParam" Scene CORE Official M5 Zero;
    "PrestartScenePlayBattle" Play PLAY Official M8 MinusOne;
    "PrintContextLog" Log CORE Official M2 Zero;
    "PrintGroupWarning" Log CORE Official M2 Zero;
    "PrintLog" Log CORE Official M2 Zero;
    "PutBackGadget" Gadget GADGET Recovered M2 Zero;
    "RecieveAllAranaraCollectionByType" Activity EXPLORATION Official M8 Zero;
    "RecoverDeadGroup" Group CORE Official M2 Zero;
    "RefreshBlossomDropRewardByGroupId" Activity EXPLORATION Official M8 Zero;
    "RefreshBlossomGroup" Activity EXPLORATION Official M8 Zero;
    "RefreshGroup" Group CORE Official M2 Zero;
    "RefreshHuntingClueGroup" Activity EXPLORATION Official M8 Zero;
    "RemoveEntityByConfigId" Entity CORE Official M2 Zero;
    "RemoveExtraFlowSuite" Group CORE Official M2 Zero;
    "RemoveExtraGroupSuite" Group CORE Official M2 Zero;
    "ResetGadgetState" Gadget GADGET Official M2 Zero;
    "ResetGadgetStateByConfigId" Gadget GADGET Official M2 Zero;
    "ResumeAutoPoolMonsterTide" Monster GADGET Official M3 Zero;
    "RevertPlayerRegionVision" Player CORE Official M6 Zero;
    "RevokePlayerShowTemplateReminder" Scene CORE Official M2 Zero;
    "ScenePlayBattleUidOp" Play PLAY Official M8 MinusOne;
    "ScenePlaySound" Scene CORE Official M2 Zero;
    "SendServerMessageByLuaKey" Player CORE Official M2 Zero;
    "SetBlossomScheduleStateByGroupId" Activity EXPLORATION Official M8 Zero;
    "SetChainLevel" Activity CORE Official M8 MinusOne;
    "SetChallengeDuration" Challenge CORE Official M2 Zero;
    "SetChallengeEventMark" Challenge CORE Official M2 Zero;
    "SetChessMystery" Play PLAY Official M8 MinusOne;
    "SetCurFungusFighterTrainingParams" Activity ACTIVITY Official M8 MinusOne;
    "SetDarkPressureLevel" Activity EXPLORATION Official M8 MinusOne;
    "SetEntityServerGlobalValueByConfigId" Entity ABILITY Official M3 Zero;
    "SetEntityServerGlobalValueByEntityId" Entity ABILITY Official M3 Zero;
    "SetEnvironmentEffectState" Scene CORE Official M2 Zero;
    "SetFleurFairMultistagePlayBuffEnergy" Play PLAY Official M8 MinusOne;
    "SetFlowSuite" Group CORE Official M2 Zero;
    "SetGadgetEnableInteract" Gadget GADGET Official M2 Zero;
    "SetGadgetHp" Entity GADGET Official M3 Zero;
    "SetGadgetPlayUidValue" Gadget GADGET Official M8 MinusOne;
    "SetGadgetState" Gadget GADGET Official M2 Zero;
    "SetGadgetStateByConfigId" Gadget GADGET Official M2 Zero;
    "SetGadgetTalkByConfigId" Gadget GADGET Official M2 Zero;
    "SetGalleryProgressScore" Play PLAY Official M8 Zero;
    "SetGalleryRevivePoint" Play PLAY Official M8 Zero;
    "SetGearStartValue" Gadget GADGET Official M2 Zero;
    "SetGearStopValue" Gadget GADGET Official M2 Zero;
    "SetGroupDead" Group CORE Official M2 Zero;
    "SetGroupGadgetStateByConfigId" Gadget GADGET Official M2 Zero;
    "SetGroupLogicStateValue" Group CORE Official M2 Zero;
    "SetGroupLogicStateValueByGroup" Group CORE Official M2 Zero;
    "SetGroupReplaceable" Group CORE Official M2 False;
    "SetGroupTempValue" Group CORE Official M2 Zero;
    "SetGroupVariableValue" Group CORE Official M2 Zero;
    "SetGroupVariableValueByGroup" Group CORE Official M2 Zero;
    "SetHandballGalleryBallPosAndRot" Play PLAY Official M8 MinusOne;
    "SetIsAllowUseSkill" Player ABILITY Official M3 Zero;
    "SetLanternRiteValue" Activity ACTIVITY Official M8 MinusOne;
    "SetLimitOptimization" Scene CORE Official M2 MinusOne;
    "SetMechanicusChallengeState" Play PLAY Official M8 MinusOne;
    "SetMechanicusMonsterPoolVec" Play PLAY Official M8 MinusOne;
    "SetMistTrialServerGlobalValue" Activity ACTIVITY Official M8 MinusOne;
    "SetMonsterBattleByGroup" Monster GADGET Official M2 Zero;
    "SetMonsterHp" Entity GADGET Official M3 Zero;
    "SetPlatformPointArray" Gadget GADGET Official M2 Zero;
    "SetPlatformRouteId" Gadget GADGET Official M2 Zero;
    "SetPlatformRouteIndexToNext" Gadget GADGET Official M2 Zero;
    "SetPlayerEyePoint" Player CORE Official M6 Zero;
    "SetPlayerEyePointLOD" Player CORE Official M6 Zero;
    "SetPlayerEyePointStream" Player CORE Official M6 Zero;
    "SetPlayerGroupVisionType" Player CORE Official M6 Zero;
    "SetPlayerInteractOption" Player CORE Official M2 Zero;
    "SetPlayerStartGallery" Play PLAY Official M8 MinusOne;
    "SetPlayerTrainState" Gadget GADGET Own M5 MinusOne;
    "SetRegionalPlayVarValue" Activity EXPLORATION Official M8 MinusOne;
    "SetRogueCellState" Activity ACTIVITY Official M8 MinusOne;
    "SetSceneMultiStagePlayUidValue" Play PLAY Official M8 MinusOne;
    "SetSceneMultiStagePlayValue" Play PLAY Official M8 MinusOne;
    "SetSceneMultiStagePlayValues" Play PLAY Official M8 MinusOne;
    "SetScenePlayBattlePlayTeamEntityGadgetId" Play PLAY Official M8 MinusOne;
    "SetScenePlayBattleUidValue" Play PLAY Official M8 MinusOne;
    "SetTeamEntityGlobalFloatValue" Player ABILITY Official M3 Zero;
    "SetTeamServerGlobalValue" Player ABILITY Official M3 Zero;
    "SetVariableValue" Group CORE Reference M8 Zero;
    "SetWeatherAreaState" Scene CORE Official M5 Zero;
    "SetWidgetClientDetectorCoolDown" Activity WIDGET Official M8 MinusOne;
    "SetWorktopOptions" Gadget GADGET Official M2 Zero;
    "SetWorktopOptionsByGroupId" Gadget GADGET Official M2 Zero;
    "ShowClientGuide" Player CORE Official M2 Zero;
    "ShowClientTutorial" Player CORE Official M2 Zero;
    "ShowCommonPlayerTips" Player CORE Official M2 Zero;
    "ShowReminder" Scene CORE Official M2 Zero;
    "ShowReminderByUid" Scene CORE Official M6 Zero;
    "ShowReminderRadius" Scene CORE Official M2 Zero;
    "ShowTemplateReminder" Scene CORE Official M2 Zero;
    "SkipTeyvatTime" Activity CORE Official M8 MinusOne;
    "StartChallenge" Challenge CORE Official M2 Zero;
    "StartFatherChallenge" Challenge CORE Official M2 Zero;
    "StartGadgetPlay" Play GADGET Official M8 MinusOne;
    "StartGallery" Play PLAY Official M8 Zero;
    "StartHomeGallery" Home HOME Official M8 Zero;
    "StartPlatform" Gadget GADGET Official M2 Zero;
    "StartSceneMultiStagePlayStage" Play PLAY Official M8 MinusOne;
    "StartSealBattle" Play PLAY Official M5 Zero;
    "StopChallenge" Challenge CORE Official M2 Zero;
    "StopFishing" Activity EXPLORATION Official M8 MinusOne;
    "StopGadgetPlay" Play GADGET Official M8 MinusOne;
    "StopGallery" Play PLAY Official M8 Zero;
    "StopGalleryByReason" Play PLAY Official M8 Zero;
    "StopPlatform" Gadget GADGET Official M2 Zero;
    "StopReminder" Scene CORE Official M2 MinusOne;
    "SwitchSceneEnvAnimal" Scene GADGET Official M8 Zero;
    "TakeBackAvatarAbility" Player ABILITY Own M5 MinusOne;
    "TowerCountTimeStatus" Dungeon DUNGEON Official M7 Zero;
    "TowerMirrorTeamSetUp" Dungeon DUNGEON Official M7 Zero;
    "TransPlayerToPos" Player CORE Official M5 Zero;
    "TreasureSeelieCollectOrbsNotify" Activity ACTIVITY Official M8 Nil;
    "TriggerRoguelikeCurseByLua" Activity ACTIVITY Official M8 MinusOne;
    "TryFinishLuminanceStoneChallengeStage" Activity ACTIVITY Official M8 MinusOne;
    "TryReallocateEntityAuthority" Entity CORE Official M3 Zero;
    "TryRecordActivityPushTips" Activity ACTIVITY Official M8 MinusOne;
    "TrySetPlayerEyePoint" Player CORE Recovered M6 Zero;
    "UnfreezeGroupLimit" Group CORE Official M5 Zero;
    "UnhideScenePoint" Scene CORE Official M5 Zero;
    "UnlockFloatSignal" Activity ACTIVITY Official M8 MinusOne;
    "UnlockForce" Player CORE Official M2 Zero;
    "UnlockMonsterHp" Entity GADGET Official M3 Zero;
    "UnlockScenePoint" Scene CORE Official M5 Zero;
    "UpdatePlayerGalleryScore" Play PLAY Official M8 Zero;
    "UpdatePlayerValidPos" Player CORE Official M2 Zero;
    "UpdateStakeHomePlayRecord" Home HOME Official M8 MinusOne;
    "VintageFinishGroupByPresentId" Activity ACTIVITY Official M8 MinusOne;
    "WinterCampGetBattleGroupBundleId" Activity ACTIVITY Official M8 MinusOne;
    "WinterCampGetExploreGroupBundleId" Activity ACTIVITY Official M8 MinusOne;
    "WinterCampSnowDriftInteract" Activity ACTIVITY Official M8 MinusOne;
    "sendCloseCommonTipsToClient" Scene CORE Official M2 Zero;
    "sendShowCommonTipsToClient" Scene CORE Official M2 Zero;
    "updateBundleMarkShowStateByGroupId" Activity EXPLORATION Official M8 MinusOne;
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::FnClass::{Log, Scene};
    use crate::catalogue::Origin::{Official, Own, Recovered, Reference, Unrecovered};

    use open_shen_lua::mlua::Value;

    #[test]
    fn the_catalogue_is_sorted_and_has_no_duplicates() {
        for pair in CATALOGUE.windows(2) {
            assert!(
                pair[0].name < pair[1].name,
                "{} {}",
                pair[0].name,
                pair[1].name
            );
        }
    }

    #[test]
    fn the_catalogue_holds_the_474_names_of_its_five_origins() {
        let count = |origin| {
            CATALOGUE
                .iter()
                .filter(|entry| entry.origin == origin)
                .count()
        };
        assert_eq!(CATALOGUE.len(), 474);
        assert_eq!(
            [
                count(Official),
                count(Reference),
                count(Recovered),
                count(Unrecovered),
                count(Own)
            ],
            [455, 6, 9, 0, 4]
        );
    }

    #[test]
    fn every_binding_name_is_in_the_catalogue() {
        let vm = crate::testing::bare_vm();
        let lib = crate::script_lib(vm.lua()).unwrap();
        let mut bound = 0;
        for pair in lib.pairs::<String, Value>() {
            let (name, _) = pair.unwrap();
            assert_eq!(
                entry(&name).map(|entry| entry.provider),
                Some(CORE),
                "{name}"
            );
            bound += 1;
        }

        assert!(bound > 0);
    }

    #[test]
    fn entry_finds_names_in_byte_order() {
        assert_eq!(entry("PrintContextLog").unwrap().class, Log);
        assert_eq!(entry("sendShowCommonTipsToClient").unwrap().class, Scene);
        assert!(entry("printContextLog").is_none());
    }
}
