//! Invoke sites: every action and mixin of an ability config by the local id the client sends.

use std::collections::{BTreeMap, HashMap};
use std::slice;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::binout::ability::LocalId;
use crate::binout::ability::action::{
    ActionKind, ActionParams, ConfigAction, ConfigMixin, ConfigTypeName, MixinKind, MixinParams,
};
use crate::binout::ability::non_action::NON_ACTION_TYPES;
use crate::binout::ability::predicate::{ActionTarget, ConfigPredicate, parse_predicates};
use Member::{Batches, Dict, List, Lists, One, States};

/// The order the lists are walked in.
///
/// The index is the config id.
const ABILITY_LISTS: [&str; 13] = [
    "onAdded",
    "onRemoved",
    "onAbilityStart",
    "onKill",
    "onFieldEnter",
    "onFieldExit",
    "onAttach",
    "onDetach",
    "onAvatarIn",
    "onAvatarOut",
    "onTriggerAvatarRay",
    "onVehicleIn",
    "onVehicleOut",
];

/// The order the modifier lists are walked in, then 7.2's `onBeingHealed` last.
const MODIFIER_LISTS: [&str; 18] = [
    "onAdded",
    "onRemoved",
    "onBeingHit",
    "onAttackLanded",
    "onHittingOther",
    "onThinkInterval",
    "onKill",
    "onCrash",
    "onAvatarIn",
    "onAvatarOut",
    "onReconnect",
    "onChangeAuthority",
    "onVehicleIn",
    "onVehicleOut",
    "onZoneEnter",
    "onZoneExit",
    "onHeal",
    "onBeingHealed",
];

/// An action-holding field of a 3.4 or recovered 7.2 config class, as `getAllSubActions` reads it.
#[derive(Clone, Copy)]
enum Member {
    List(&'static str),
    /// A list of lists, a config id each.
    Lists(&'static str),
    /// One action, numbered as a list of one.
    One(&'static str),
    /// `ConfigAbilityStateToActions`: each struct's `actions`, a config id each.
    States(&'static str),
    /// `ElementBatchPredicated`: each struct's `successActions`, then its `failActions`.
    Batches(&'static str),
    /// A map of actions, one list in key order. 3.4's server skipped it, the 7.2 client does not.
    Dict(&'static str),
}

impl Member {
    const fn key(self) -> &'static str {
        match self {
            List(key) | Lists(key) | One(key) | States(key) | Batches(key) | Dict(key) => key,
        }
    }
}

/// A class's 3.4 members its 7.2 configs still spell obfuscated, each traced from an invoke.
const OBFUSCATED_MEMBERS: &[(&str, &str, &str)] =
    &[("AvatarCombatMixin", "onExitCombat", "DALABPIBIAE")];

fn obfuscated_key(class: &str, member: Member) -> Option<&'static str> {
    OBFUSCATED_MEMBERS
        .iter()
        .find(|(owner, key, _)| *owner == class && *key == member.key())
        .map(|(_, _, obfuscated)| *obfuscated)
}

/// The 3.4 `foreachMember` order of every action and mixin class holding actions, parents first.
const ACTION_NESTING: &[(&str, &[Member])] = &[
    ("CreateMovingPlatform", &[List("failActions")]),
    ("DoActionsLocal", &[List("actionList")]),
    ("DummyAction", &[List("actionList")]),
    ("Predicated", &[List("successActions"), List("failActions")]),
    ("Randomed", &[List("successActions"), List("failActions")]),
    ("Repeated", &[List("actions")]),
    ("TryTriggerPlatformStartMove", &[List("failActions")]),
    (
        "TryTriggerTrampolineJump",
        &[List("failActions"), List("successActions")],
    ),
];

const MIXIN_NESTING: &[(&str, &[Member])] = &[
    ("ActivityBreakoutBossMixin", &[List("onHit")]),
    (
        "AttachActionToModifierMixin",
        &[List("onAdded"), List("onRemoved")],
    ),
    ("AttachModifierByStackingMixin", &[List("actionQueue")]),
    ("AttachModifierToGlobalValueMixin", &[Lists("actionQueues")]),
    (
        "AttachModifierToPredicateMixin",
        &[
            States("onAbilityStateAdded"),
            States("onAbilityStateRemoved"),
        ],
    ),
    (
        "AttachModifierToSelfGlobalValueAndTalkStateMixin",
        &[Lists("actionQueues")],
    ),
    (
        "AttachModifierToSelfGlobalValueAndTalkStateNoInitMixin",
        &[Lists("actionQueues")],
    ),
    (
        "AttachModifierToSelfGlobalValueMixin",
        &[Lists("actionQueues")],
    ),
    (
        "AttachModifierToSelfGlobalValueNoInitMixin",
        &[Lists("actionQueues")],
    ),
    ("AttachToPlayStageMixin", &[List("actions")]),
    (
        "AttachToWidgetStateMixin",
        &[List("onActive"), List("onDisable"), List("onRemoved")],
    ),
    ("AttackChainMixin", &[List("actionQueue")]),
    ("AttackChainReceiverMixin", &[List("actionQueue")]),
    ("AttackHittingSceneMixin", &[List("onHittingScene")]),
    (
        "AttackReviveEnergyMixin",
        &[One("reviveAction"), Dict("fireEffectActions")],
    ),
    (
        "AvatarCombatMixin",
        &[List("onEnterCombat"), List("onExitCombat")],
    ),
    ("AvatarCountsMixin", &[List("actionList")]),
    ("AvatarStrafeFuelMixin", &[List("onEmptied")]),
    ("AvatarStrafeMixin", &[List("onExitStrafeStates")]),
    (
        "BeingHitMixin",
        &[
            List("toAttacker"),
            List("toAttackerOwner"),
            List("toAttackerOriginOwner"),
        ],
    ),
    (
        "ButtonHoldChargeMixin",
        &[
            List("onBeginUncharged"),
            List("onReleaseUncharged"),
            List("onBeginCharged"),
            List("onReleaseCharged"),
            List("onBeginSecondCharged"),
            List("onReleaseSecondCharged"),
            List("onCancelCharged"),
        ],
    ),
    (
        "CheckGrapplingHookMixin",
        &[List("onEnterHookArea"), List("onExitHookArea")],
    ),
    ("ClusterTriggerMixin", &[List("actionQueue")]),
    ("CollisionMixin", &[List("onCollision")]),
    ("CostStaminaMixin", &[List("onStaminaEmpty")]),
    ("CountCheckEventMixin", &[List("actionQueue")]),
    ("DamageStatisticsMixin", &[List("onExitActions")]),
    ("DeathZoneMixin", &[List("disactiveHaloTrigger")]),
    (
        "DigAttachModifierToTargetDistanceMixin",
        &[List("unfoundActionArray"), List("foundActionArray")],
    ),
    (
        "DoActionByAimMixin",
        &[
            List("actionQueue"),
            List("onLeaveScopeActionQueue"),
            List("onRemoveActionQueue"),
        ],
    ),
    (
        "DoActionByAnimatorStateIDMixin",
        &[List("enterActions"), List("exitActions")],
    ),
    ("DoActionByCreateGadgetMixin", &[List("actionQueue")]),
    ("DoActionByDamageReceivedMixin", &[List("actionQueue")]),
    ("DoActionByElementReactionMixin", &[List("actions")]),
    (
        "DoActionByEnergyChangeMixin",
        &[
            List("onGainEnergyByBall"),
            List("onGainEnergyByOther"),
            List("onGainEnergyByAll"),
            List("onGainEnergyMax"),
        ],
    ),
    ("DoActionByEntityKillMixin", &[List("actionQueue")]),
    (
        "DoActionByEventMixin",
        &[
            List("actions"),
            States("onAbilityStateAdded"),
            States("onAbilityStateRemoved"),
        ],
    ),
    ("DoActionByGainCrystalSeedMixin", &[List("actions")]),
    ("DoActionByKillingMixin", &[List("onKill")]),
    (
        "DoActionByPoseIDMixin",
        &[List("enterActions"), List("exitActions")],
    ),
    ("DoActionBySelfElementReactionMixin", &[List("actionQueue")]),
    (
        "DoActionBySelfModifierElementDurabilityRatioMixin",
        &[Lists("actionQueues")],
    ),
    (
        "DoActionByStateIDMixin",
        &[List("enterActions"), List("exitActions")],
    ),
    ("DoActionByTeamStatusMixin", &[List("actions")]),
    ("DoActionOnGlobalValueChangeMixin", &[List("actions")]),
    (
        "DoReviveMixin",
        &[List("onKillActions"), List("onReviveActions")],
    ),
    ("DoTileActionManagerMixin", &[List("actions")]),
    ("DummyMixin", &[Lists("actionList")]),
    (
        "ElectricCoreMoveMixin",
        &[
            List("onCoreEnter"),
            List("onInterrupted"),
            List("onStartSuccess"),
            List("onStartFailed"),
        ],
    ),
    (
        "ElementHittingOtherPredicatedMixin",
        &[
            Batches("elementBatchPredicateds"),
            List("batchSuccessActions"),
        ],
    ),
    (
        "ElementReactionShockMixin",
        &[One("attackAction"), One("conductAction")],
    ),
    (
        "ElementShieldMixin",
        &[
            List("onShieldBroken"),
            List("onShieldSuccess"),
            List("onShieldFailed"),
        ],
    ),
    ("EliteShieldMixin", &[List("onShieldBroken")]),
    ("EntityDisplacementMixin", &[List("actionList")]),
    (
        "EraseBrickActivityMixin",
        &[List("onStaminaBroken"), Lists("stateSwitchActionArray")],
    ),
    ("EraseBrickActivitySubMixin", &[List("actions")]),
    (
        "FieldEntityCountChangeMixin",
        &[List("onFieldEnter"), List("onFieldExit")],
    ),
    (
        "FireworksLauncherMixin",
        &[List("onEvtStartCountDown"), List("onAllBulletsFired")],
    ),
    ("GlobalMainShieldMixin", &[List("onShieldBroken")]),
    ("GrapplingHookMoveMixin", &[List("onArrived")]),
    ("HittingOtherMixin", &[List("onHittingOther")]),
    ("IceFloorMixin", &[One("doAction")]),
    (
        "InputActionHoldChargeMixin",
        &[
            List("onBeginUncharged"),
            List("onReleaseUncharged"),
            List("onBeginCharged"),
            List("onReleaseCharged"),
            List("onBeginSecondCharged"),
            List("onReleaseSecondCharged"),
            List("onCancelCharged"),
        ],
    ),
    ("LaserMixin", &[List("onLaserHit"), List("onLaserLeave")]),
    ("ListenFallOnGroundMixin", &[List("onGround")]),
    ("ListenWindZoneMixin", &[List("onWindZone")]),
    (
        "ModifyDamageCountMixin",
        &[List("successActions"), List("maxCountActions")],
    ),
    ("MonsterDefendMixin", &[List("onDefendSucceded")]),
    ("MonsterLandMixin", &[List("onMotionChange")]),
    ("MonsterLaunchMixin", &[List("onMotionChange")]),
    ("MonsterReadyMixin", &[List("onMonsterReady")]),
    ("MultiAvatarCountsMixin", &[List("actionList")]),
    (
        "OnAvatarUseSkillMixin",
        &[
            List("onTriggerNormalAttack"),
            List("onTriggerSkill"),
            List("onTriggerUltimateSkill"),
        ],
    ),
    ("OnLevelTagChangeMixin", &[List("actions")]),
    ("OnLocalAvatarAddedShieldMixin", &[List("actions")]),
    ("OnParentAbilityStartMixin", &[List("actionList")]),
    ("PlayerUidNotifyMixin", &[List("actions")]),
    ("ShieldBarMixin", &[List("onShieldBroken")]),
    ("ShootFromCameraMixin", &[List("actionList")]),
    ("StageReadyMixin", &[List("onStageReady")]),
    ("TDPlayMixin", &[List("onFireActions")]),
    ("TDPlayMixinV2", &[List("onFireActions")]),
    ("ThinkIntervalMixin", &[List("onThinkInterval")]),
    ("ThrowGrapplingHookMixin", &[List("onHookReached")]),
    ("TriggerWidgetMusicGameMixin", &[List("onSuccess")]),
    (
        "TumbleweedMoveMixin",
        &[
            List("onDirectionChanged"),
            List("onStartMove"),
            List("onStopMove"),
        ],
    ),
    ("UIInteractMixin", &[List("actionList")]),
    ("UrgentHotFixMixin", &[List("actionList")]),
    (
        "VelocityDetectMixin",
        &[List("onPoseedge"), List("onNegedge")],
    ),
    ("WeightDetectRegionMixin", &[List("onWeightChanged")]),
    (
        "WidgetMpSupportMixin",
        &[List("succActions"), List("failActions")],
    ),
    ("WindZoneMixin", &[List("onThinkInterval")]),
];

/// 7.2 mixins holding only list keys of the 3.4 class named, numbered in that class's order.
const MIXIN_SIBLINGS: &[(&str, &str)] = &[
    ("ALANFIMKEMJ", "DoActionByStateIDMixin"),
    ("ActivityButtonHoldChargeMixin", "ButtonHoldChargeMixin"),
    ("AvatarDieTeleportReviveMixin", "DoReviveMixin"),
    ("CKJHGFBPGCF", "DoActionByStateIDMixin"),
    ("CalamityCrystalGrowManagerMixin", "WidgetMpSupportMixin"),
    ("DoActionByAimMixinV2", "DoActionByAimMixin"),
    ("FEOKPPCNNDN", "ButtonHoldChargeMixin"),
    ("FirmamentPaintMixin", "ModifyDamageCountMixin"),
    ("ModifyBeHitDamageCountMixin", "ModifyDamageCountMixin"),
    (
        "ModifyBeHitNewElementReactionDamageCountMixin",
        "ModifyDamageCountMixin",
    ),
    ("PGGDOIHBPFA", "AttachActionToModifierMixin"),
    ("VehicleButtonHoldChargeMixin", "ButtonHoldChargeMixin"),
];

/// 7.2 classes the 3.4 tables lack or 7.2 reworked, in the client's visitor order.
///
/// Beats a 3.4 row.
const RECOVERED_NESTING: &[(&str, &[Member])] = &[
    (
        "AITargetChangeMixin",
        &[
            List("GBPKJGLBIKB"),
            List("AECPPPBEBPB"),
            List("FIIEOCFGGJI"),
        ],
    ),
    (
        "AbsorbThrowGadgetMixin",
        &[
            List("BIPENIFFNGG"),
            List("onAttach"),
            List("IPMMHFEFOBD"),
            List("PPBDOMPHHEA"),
            List("BLICOIPBNCL"),
        ],
    ),
    (
        "AbsorbThrowMixin",
        &[
            List("BIPENIFFNGG"),
            List("onAttach"),
            List("IPMMHFEFOBD"),
            List("PPBDOMPHHEA"),
            List("BLICOIPBNCL"),
        ],
    ),
    ("ActionsQueueOnMultiBorn", &[List("HDKPIGLHMLE")]),
    (
        "ActivityDigV2BombSequenceMixin",
        &[List("FNBCFJMAEEJ"), List("CCKBGKFMHNL")],
    ),
    (
        "ActivityDigV2LevelManagerMixin",
        &[
            List("LLINJFFGMKH"),
            List("LKEKCALGNAH"),
            List("CAIDEIDHHOP"),
        ],
    ),
    (
        "ActivityDigV2RegionListenMixin",
        &[List("KKJHEKNCOFJ"), List("FBHHIAHBGPI")],
    ),
    ("ApplyOverrideAnimeGroupMixin", &[List("IIGEDFPOLFA")]),
    (
        "AttachModifierToFightPropMixin",
        &[List("OKOEHJLJBID"), List("GMPNFLPOFHP")],
    ),
    (
        "AttachModifierToMultiHPStageMixin",
        &[List("EPHAKLFAHID"), List("FALECAODJEJ")],
    ),
    (
        "AttachToWidgetStateMixin",
        &[List("DHKHIFJGOCA"), List("onActive")],
    ),
    (
        "AvatarInDivableWaterMixin",
        &[List("NCECEBGOFNO"), List("OCLNGNKIBHG")],
    ),
    (
        "BlockAvatarSwimMixin",
        &[
            List("FIMBIHBOGKC"),
            List("KFEMLPILAKB"),
            List("FPOKMKDCAMN"),
            List("CHEPIOLJPMD"),
        ],
    ),
    ("BlockVehicleSwimMixin", &[List("FIMBIHBOGKC")]),
    ("CalamityCrystalHitMixin", &[List("onBeingHit")]),
    ("CarVelocityDirectionChangeMixin", &[List("EMJPLBAKKOO")]),
    ("CarpJumpSecondMoveMixin", &[List("KLJAPKGLLNK")]),
    (
        "ChairPointWatcherMixin",
        &[List("FKCJPDFGNGP"), List("COCHNJEBMIL")],
    ),
    ("ChangeNyxValueMixin", &[List("FGLPGAEBNMO")]),
    ("ChangePhlogistonMixin", &[List("HIMJMCDHNPG")]),
    (
        "CheckAvatarOnSingleMagnetMixin",
        &[
            List("GPNGODDOCGL"),
            List("ADLHOJJNNDF"),
            List("IADFOAEGAFJ"),
        ],
    ),
    (
        "CheckScanEntityMixin",
        &[List("PODMPGMKMJK"), List("MPMGDFIOGEP")],
    ),
    (
        "CheckSubTagScanEntityMixin",
        &[
            List("PODMPGMKMJK"),
            List("MPMGDFIOGEP"),
            List("BKCGNBGCNOK"),
            List("ODBALPEKHNK"),
        ],
    ),
    (
        "CollisionHelperMixin",
        &[List("EHIABEFEKHI"), List("AELEHBKGAGK")],
    ),
    ("CreateGadget", &[List("MONEIOHPMKI")]),
    (
        "CustomSkillFieldMixin",
        &[List("FGNNKIBFDEH"), List("onFieldExit")],
    ),
    ("DamageLoanPayMixin", &[List("payActions")]),
    ("DamageShareMixin", &[List("actions")]),
    ("DamageShieldBarMixin", &[List("onShieldBroken")]),
    (
        "DamageStatisticsByCustomRulesMixin",
        &[List("onExitActions")],
    ),
    (
        "DamageStatisticsWithPredicatesMixin",
        &[List("onExitActions")],
    ),
    // Only the obfuscated lists are placed; the plain keys keep their free 3.4 slots, a guess.
    (
        "DoActionByEnergyChangeMixin",
        &[
            List("onGainEnergyByBall"),
            List("onGainEnergyByOther"),
            List("FAFLEGNHBPD"),
            List("onGainEnergyMax"),
        ],
    ),
    (
        "DoActionByGlobalValue",
        &[Lists("FEHIJIOIEFC"), List("MMBGJEJPFHK")],
    ),
    ("DoActionByHourPassMixin", &[Lists("CNLMEKKIKHE")]),
    (
        "DoActionByMultiAimMixin",
        &[
            List("CJNNHEPKCBD"),
            List("ECPILCEIAAD"),
            List("JHIAKFNBMGM"),
            Lists("LNBOEIIPAOK"),
            Lists("CKOINIKAIFD"),
        ],
    ),
    (
        "DoActionByRayCastTarget",
        &[
            List("PCFEADFJDLB"),
            List("CBAOCHEJOBF"),
            List("KHNBKLMBLPM"),
        ],
    ),
    (
        "DoActionBySelectTargetsInShape",
        &[List("NKNBACPDMCN"), List("KHNBKLMBLPM")],
    ),
    (
        "DoActionBySelectTargetsInShapeV2",
        &[List("NKNBACPDMCN"), List("KHNBKLMBLPM")],
    ),
    (
        "DoActionByTargetElementType",
        &[Lists("FEHIJIOIEFC"), List("MMBGJEJPFHK")],
    ),
    (
        "DoActionByTargetsCountMixin",
        &[List("actionQueues"), List("FELBPOPGHEJ")],
    ),
    ("DoActionOnGlobalValueListChangeMixin", &[List("actions")]),
    (
        "DoActionOnTriggerStarSuperconductorFieldMixin",
        &[List("onEnter"), List("onExit"), List("OBLCBLNDFFL")],
    ),
    (
        "DoDiffActionToTargets",
        &[
            Lists("FIIJKOPNDHP"),
            Lists("NKEEILBNLJH"),
            List("FCFGBFGKAPO"),
            List("KHNBKLMBLPM"),
        ],
    ),
    (
        "DrawPlayActivityEliminateMixin",
        &[List("actions"), List("successActions")],
    ),
    ("DrawPlayBoardUpdateMixin", &[List("actions")]),
    // Only the obfuscated lists are placed; the plain keys keep their free 3.4 slots, a guess.
    (
        "ElectricCoreMoveMixin",
        &[
            List("FJOBAHLOFGI"),
            List("KLJAPKGLLNK"),
            List("onStartSuccess"),
        ],
    ),
    ("ElementCubeEmitterMixin", &[List("actions")]),
    ("EntityAreaMixin", &[List("onEnter")]),
    (
        "EntityInCombatMixin",
        &[List("EJJBKLOFNMG"), List("DFDKOCMCNCI")],
    ),
    ("EnviroLerpMixin", &[List("AGEGNMKOPIN")]),
    ("EscenarioMixin", &[One("DDKGKDBHLFE")]),
    (
        "EscoffierFoodListenMixin",
        &[List("onSuccess"), List("ENCIIBKBJIP")],
    ),
    ("FindValidPointsByPointMixin", &[List("IJNKLOJKBED")]),
    (
        "FirmamentCarMixin",
        &[List("KDMNPBOGOEG"), List("MHOGNCPLLEB")],
    ),
    (
        "FirmamentDeformMixin",
        &[
            List("DLIEOKGNAPK"),
            List("ENLOBKOJFNM"),
            List("LDAPKOFFMOE"),
            List("FFPLMJJIOFO"),
        ],
    ),
    (
        "FixedGrapnelMoveMixin",
        &[
            List("IPMMHFEFOBD"),
            List("FLGILLFKHDO"),
            List("onArrived"),
            List("KLJAPKGLLNK"),
            List("FDHELCPOOLP"),
        ],
    ),
    ("FrequencyShieldBarMixin", &[List("onShieldBroken")]),
    (
        "GrapnelMoveMixin",
        &[
            List("IPMMHFEFOBD"),
            List("FLGILLFKHDO"),
            List("onArrived"),
            List("KLJAPKGLLNK"),
        ],
    ),
    (
        "GrappleCannonMixin",
        &[
            List("IMGDLPFJHHK"),
            List("DHDLIAKONLG"),
            List("FNKIMHKCJAP"),
            List("OPLJGBJPLFP"),
            List("OFGMIKDFGJG"),
            List("DPENOFCMNGI"),
        ],
    ),
    (
        "HPDebtsMixin",
        &[
            List("GJDEPALJKHI"),
            List("IIHEAEEODAI"),
            List("LFFPKMPAFGA"),
            List("PCHKKPAMFJL"),
            List("JIJNCMIHHEB"),
        ],
    ),
    (
        "KHDEMEKNJOE",
        &[List("successActions"), List("failActions")],
    ),
    ("LevelCurveMixin", &[Lists("DJBCIKCEECN")]),
    ("LevelCurveMoveGVMixin", &[List("AIHJOLLFECF")]),
    (
        "ListenMultiPlayerMixin",
        &[List("OHELLMKLONB"), List("BAAGJOMKHBH")],
    ),
    ("ListenWindZoneMixin", &[List("HPCKEGNBAOA")]),
    ("LocalActionAttachToTriggerMixin", &[List("NCJGJOAEODK")]),
    ("LocalTeamTriggerMixin", &[List("JKMJMNAEAEI")]),
    (
        "LunarisLinkManagerMixin",
        &[List("CKCCDCLMPFP"), List("NECFDOCKHMD")],
    ),
    (
        "MagnetCarrierMixin",
        &[
            List("HAGMAPCEMGM"),
            List("MMCKJMFHLHL"),
            List("CKGANJFJLHK"),
            List("MPLODCCGKNO"),
        ],
    ),
    (
        "MixedMagnetMixin",
        &[
            List("BIPENIFFNGG"),
            List("onAttach"),
            List("IPMMHFEFOBD"),
            List("PPBDOMPHHEA"),
            List("BLICOIPBNCL"),
        ],
    ),
    ("ModifyBeHealByFriendshipMixin", &[List("PCBEKFGBCLK")]),
    (
        "ModifyDamageCountAfterAmplifyReactionMixin",
        &[
            List("MLJNNELMEFL"),
            List("KFNJNNEOFCB"),
            List("NEHFOLEBPGM"),
        ],
    ),
    (
        "ModifyNewElementReactionDamageCountMixin",
        &[
            List("successActions"),
            List("KFNJNNEOFCB"),
            List("NEHFOLEBPGM"),
        ],
    ),
    (
        "MoleMole.Config.Predicated",
        &[List("successActions"), List("failActions")],
    ),
    (
        "MonitorAITargetMixin",
        &[List("KGKKKNFHFCF"), List("PMKHJPCKDNN")],
    ),
    ("MonopoleTrackObjectMixin", &[List("OFKBOPILIBA")]),
    (
        "MoonCrystallizeWaterResonanceBulletMixin",
        &[List("NADAMNDAAHB")],
    ),
    (
        "MoonCrystallizeWaterResonanceMixin",
        &[
            List("NKNBACPDMCN"),
            List("FLIMEOAOGPF"),
            List("KMFNOPFEKEE"),
            List("FMFEJAJPIEJ"),
        ],
    ),
    ("MoonOvergrowMonitorMixin", &[List("actions")]),
    ("MultiBadmintonShootMixinV2", &[List("DABOIIDFJNL")]),
    (
        "NyxStateMonitorMixin",
        &[List("onEnter"), List("PMHPLICFPFE")],
    ),
    (
        "OIDAEPDOMEP",
        &[List("successActions"), List("failActions")],
    ),
    // Only the obfuscated lists are placed; the plain keys keep their free 3.4 slots, a guess.
    (
        "OnAvatarUseSkillMixin",
        &[
            List("onTriggerNormalAttack"),
            List("onTriggerSkill"),
            List("onTriggerUltimateSkill"),
            List("KCJFDINOJLA"),
            List("DKCLDLLGDMK"),
        ],
    ),
    ("OnToggleElementViewMixin", &[List("DDCCLLKGAFP")]),
    (
        "PartFollowMixin",
        &[
            List("NAIGFPIMCDA"),
            List("AJAMNOINMPK"),
            List("LKFBHCOBDNB"),
            List("OFHNGMCPOKJ"),
        ],
    ),
    ("PartMoveMixin", &[List("OAKJKFHBPNP"), List("AGEGNMKOPIN")]),
    (
        "PlacementDetectEffectMixin",
        &[List("IMGDLPFJHHK"), List("DHDLIAKONLG")],
    ),
    ("PlayerChildGadgetHelperMixin", &[List("JGGKMEGIMIO")]),
    (
        "PluginMoveAbsorberGadgetMixin",
        &[List("EGNHPHFKOMO"), List("DDMPPJCGAIN")],
    ),
    (
        "PredicatedBySelectTarget",
        &[
            List("successActions"),
            List("failActions"),
            List("KHNBKLMBLPM"),
        ],
    ),
    (
        "RaycastSelectTargetMixin",
        &[List("FCMECDJLLEE"), List("FEFCJCFGLOK")],
    ),
    ("RecordMovementToGlobalValueMixin", &[List("MCJBDMADPMD")]),
    ("RollerCoasterStationMixin", &[List("BHALIMINFIM")]),
    (
        "RoundTripEffectMixin",
        &[
            List("MHMHJBHCLKL"),
            List("FNJDAEKFMJH"),
            List("CIDBBLAAOHJ"),
        ],
    ),
    (
        "RoundTripSingleMagnetMixin",
        &[
            List("MHMHJBHCLKL"),
            List("FNJDAEKFMJH"),
            List("CIDBBLAAOHJ"),
        ],
    ),
    (
        "ShamanViewTargetMixin",
        &[List("HKCGJKCPHBK"), List("PKHMCOFHCFM")],
    ),
    (
        "SightObstructDetectMixin",
        &[List("actionQueue"), List("FGAFLIFKAPC")],
    ),
    (
        "SingleMagnetMixin",
        &[
            List("BNGINILBJJD"),
            List("NFBKNPPEKGB"),
            List("EGNHPHFKOMO"),
            List("DDMPPJCGAIN"),
        ],
    ),
    (
        "SpecialChangeAvatar",
        &[List("successActions"), List("failActions")],
    ),
    ("SpecialEnergyMonitorMixin", &[List("MAHJHKEILNG")]),
    ("SprayGunDriveMoverMixin", &[List("GHMEDFPMDGD")]),
    (
        "SprayGunDriveWheelMixin",
        &[List("KAEBHKDOHJL"), List("BKCEGLKLMCH")],
    ),
    ("SupportSkillMixin", &[List("actionList")]),
    (
        "SwitchTargetFollowMoveMixin",
        &[List("JFKPLNCFMEK"), List("OHCKFBDJLIJ")],
    ),
    ("TDPlayMixinV3", &[List("onFireActions")]),
    ("TPSSelectCoverPointMixin", &[List("ODEMBLMLALM")]),
    ("TPSTriggerSelectCoverPointAction", &[List("FKPDBILPMBB")]),
    ("TalkStartMixin", &[List("actionList")]),
    ("TeamAvatarEatMixin", &[List("JNPBJINDLEJ")]),
    ("TimeTrackEventReceiverMixin", &[List("actionQueue")]),
    ("TpsMonsterSniperAimMixin", &[List("FMCCHFBOKLN")]),
    ("TryEnterVehicleMixin", &[List("AKJKOOIAGNP")]),
    // Only the obfuscated lists are placed; the plain keys keep their free 3.4 slots, a guess.
    (
        "TumbleweedMoveMixin",
        &[
            List("onDirectionChanged"),
            List("OLGLINPGCAD"),
            List("onStartMove"),
        ],
    ),
    (
        "VelocityDetectMixin",
        &[List("CFFBCBJINHF"), List("onNegedge")],
    ),
    ("VoxelRockIceExcavationMixin", &[List("FHAFCIIGBLJ")]),
    (
        "WidgetUseableMixin",
        &[List("DHKHIFJGOCA"), List("onActive")],
    ),
];

/// Classes the 7.3 data respells, told apart by a key 7.2 never writes, each list in its 7.2 slot.
///
/// Matched by content: 7.3's `onActive` holds what 7.2 spelled `DHKHIFJGOCA`.
const RESPELLED_NESTING: &[(&str, &str, &[Member])] = &[
    (
        "AttachToWidgetStateMixin",
        "onDisable",
        &[List("onActive"), List("onDisable")],
    ),
    (
        "EscoffierFoodListenMixin",
        "onFail",
        &[List("onFail"), List("ENCIIBKBJIP")],
    ),
    (
        "LaserMixin",
        "FEJKOAOPKLN",
        &[List("FEJKOAOPKLN"), List("onLaserHit")],
    ),
    ("TriggerWidgetMusicGameMixin", "onFail", &[List("onFail")]),
    (
        "WidgetUseableMixin",
        "onDisable",
        &[List("onActive"), List("onDisable")],
    ),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Site {
    Action(ConfigAction),
    Mixin(ConfigMixin),
}

/// Keyed by the packed `AbilityCommonLocalID`, with each mixin's local id by its owner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sites {
    sites: HashMap<i32, Site>,
    ability_mixins: Vec<i32>,
    modifier_mixins: HashMap<u8, Vec<i32>>,
}

impl Sites {
    pub fn get(&self, local_id: i32) -> Option<&Site> {
        self.sites.get(&local_id)
    }

    pub fn len(&self) -> usize {
        self.sites.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, &Site)> {
        self.sites.iter().map(|(id, site)| (*id, site))
    }

    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
    }

    /// The `abilityMixins` local ids, in list order.
    pub fn ability_mixins(&self) -> &[i32] {
        &self.ability_mixins
    }

    /// The `modifierMixins` local ids of the modifier at `index`, in list order.
    pub fn modifier_mixins(&self, index: u32) -> &[i32] {
        u8::try_from(index)
            .ok()
            .and_then(|index| self.modifier_mixins.get(&index))
            .map_or(&[], Vec::as_slice)
    }

    fn new(sites: HashMap<i32, Site>) -> Self {
        let mut ability: Vec<(u8, i32)> = Vec::new();
        let mut modifier: Vec<(u8, u8, i32)> = Vec::new();
        for (id, site) in &sites {
            if !matches!(site, Site::Mixin(_)) {
                continue;
            }
            match LocalId::decode(*id) {
                Some(LocalId::AbilityMixin { mixin, .. }) => ability.push((mixin, *id)),
                Some(LocalId::ModifierMixin { modifier: index, mixin, .. }) => {
                    modifier.push((index, mixin, *id))
                }
                _ => {}
            }
        }

        ability.sort_unstable();
        modifier.sort_unstable();

        let mut modifier_mixins: HashMap<u8, Vec<i32>> = HashMap::new();
        for (index, _, id) in modifier {
            modifier_mixins.entry(index).or_default().push(id);
        }

        Self {
            sites,
            ability_mixins: ability.into_iter().map(|(_, id)| id).collect(),
            modifier_mixins,
        }
    }
}

impl FromIterator<(LocalId, Site)> for Sites {
    fn from_iter<I: IntoIterator<Item = (LocalId, Site)>>(sites: I) -> Self {
        Self::new(
            sites
                .into_iter()
                .map(|(id, site)| (id.encode(), site))
                .collect(),
        )
    }
}

/// One `Arc<str>` per distinct `$type` across a load.
#[derive(Default)]
pub(crate) struct TypeNames(HashMap<String, ConfigTypeName>);

impl TypeNames {
    fn get(&mut self, name: &str) -> ConfigTypeName {
        if let Some(interned) = self.0.get(name) {
            return interned.clone();
        }

        let interned = ConfigTypeName(Arc::from(name));
        self.0.insert(name.to_owned(), interned.clone());

        interned
    }
}

/// Each `$type`'s list keys outside its known members, gathered over the whole load.
#[derive(Default)]
pub(crate) struct ExtraLists(HashMap<String, BTreeMap<String, Shape>>);

/// How a 7.2 list key a config leaves out counts: one empty list, or none like a 3.4 `Lists`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    List,
    Lists,
}

impl Shape {
    fn of(value: &Value) -> Self {
        if value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_array))
        {
            Self::Lists
        } else {
            Self::List
        }
    }
}

/// `Provisional` when a config holds a 7.2 list key, so its ids move as the load learns keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Numbered {
    Final,
    Provisional,
}

/// `modifiers` are numbered in name byte order, as their local ids.
pub(crate) fn number_sites<'a>(
    ability: &Map<String, Value>,
    modifiers: impl IntoIterator<Item = &'a Map<String, Value>>,
    names: &mut TypeNames,
    extra_lists: &mut ExtraLists,
) -> (Sites, Numbered) {
    let mut numbering = Numbering {
        sites: HashMap::new(),
        names,
        extra_lists,
        numbered: Numbered::Final,
    };

    for (config, key) in (0u8..).zip(ABILITY_LISTS) {
        let mut action = 0;
        numbering.actions(list_of(ability, key), &mut action, &|action| {
            LocalId::AbilityAction { config, action }
        });
    }

    for (mixin, (value, object)) in (0u8..).zip(objects(list_of(ability, "abilityMixins"))) {
        numbering.mixin(value, object, &|config, action| LocalId::AbilityMixin {
            mixin,
            config,
            action,
        });
    }

    let mut mixin = 0u8;
    for (modifier, lists) in (0u8..).zip(modifiers) {
        for (config, key) in (0u8..).zip(MODIFIER_LISTS) {
            let mut action = 0;
            numbering.actions(list_of(lists, key), &mut action, &|action| {
                LocalId::ModifierAction { modifier, config, action }
            });
        }

        for (value, object) in objects(list_of(lists, "modifierMixins")) {
            let this = mixin;
            numbering.mixin(value, object, &|config, action| LocalId::ModifierMixin {
                modifier,
                mixin: this,
                config,
                action: action as u16,
            });
            mixin = mixin.wrapping_add(1);
        }
    }

    (Sites::new(numbering.sites), numbering.numbered)
}

struct Numbering<'n> {
    sites: HashMap<i32, Site>,
    names: &'n mut TypeNames,
    extra_lists: &'n mut ExtraLists,
    numbered: Numbered,
}

impl Numbering<'_> {
    /// One counter for the list and every list nested in it.
    fn actions<'v>(
        &mut self,
        list: impl IntoIterator<Item = &'v Value>,
        counter: &mut u32,
        id: &dyn Fn(u32) -> LocalId,
    ) {
        for (value, object) in objects(list) {
            *counter += 1;

            let type_name = type_of(object);
            let kind = ActionKind::from_type(type_name);
            let action = ConfigAction {
                kind,
                type_name: self.names.get(type_name),
                target: ActionTarget::of(object, ActionTarget::SelfEntity),
                predicates: self.predicates(object),
                params: ActionParams::parse(kind, value),
            };

            self.sites
                .insert(id(*counter).encode(), Site::Action(action));

            for nested in self.nested_lists(object, Owner::Action) {
                self.actions(nested, counter, id);
            }
        }
    }

    /// The mixin sits at config 0, action 0.
    ///
    /// Its lists take the next config ids.
    fn mixin(
        &mut self,
        value: &Value,
        object: &Map<String, Value>,
        id: &dyn Fn(u8, u32) -> LocalId,
    ) {
        let type_name = type_of(object);
        let kind = MixinKind::from_type(type_name);
        let mixin = ConfigMixin {
            kind,
            type_name: self.names.get(type_name),
            predicates: self.predicates(object),
            params: MixinParams::parse(kind, value),
        };

        self.sites.insert(id(0, 0).encode(), Site::Mixin(mixin));

        let mut counter = 0;
        for (config, nested) in (0u8..).zip(self.nested_lists(object, Owner::Mixin)) {
            self.actions(nested, &mut counter, &|action| id(config, action));
        }
    }

    /// The known members (recovered 7.2, else 3.4), then every other list key the type holds.
    fn nested_lists<'v>(
        &mut self,
        object: &'v Map<String, Value>,
        owner: Owner,
    ) -> Vec<Vec<&'v Value>> {
        let type_name = type_of(object);
        let known = owner.members(type_name, object);
        let is_one_action =
            |value: &Value| owner == Owner::Mixin && value.as_object().is_some_and(is_action);

        let mut lists = Vec::new();
        let mut aliases = Vec::new();
        for member in known {
            // Beside its 3.4 spelling an obfuscated key is a 7.2 list, so neither list is lost.
            let alias = obfuscated_key(type_name, *member)
                .filter(|alias| object.contains_key(*alias) && !object.contains_key(member.key()));
            let key = alias.unwrap_or(member.key());
            aliases.extend(alias);
            push_member(object.get(key), *member, &mut lists);
        }

        let present: Vec<(&String, Shape)> = object
            .iter()
            .filter(|(key, _)| {
                !known.iter().any(|member| member.key() == *key) && !aliases.contains(&key.as_str())
            })
            .filter(|(key, value)| is_action_lists(key, value) || is_one_action(value))
            .map(|(key, value)| (key, Shape::of(value)))
            .collect();
        if !present.is_empty() {
            self.numbered = Numbered::Provisional;
            let keys = self.extra_lists.0.entry(type_name.to_owned()).or_default();
            for (key, shape) in present {
                keys.entry(key.clone()).or_insert(shape);
            }
        }

        let Some(keys) = self.extra_lists.0.get(type_name) else {
            return lists;
        };

        for (key, shape) in keys {
            let value = object.get(key).filter(|_| !aliases.contains(&key.as_str()));
            match (value, shape) {
                (Some(value), _) if is_action_lists(key, value) => push_lists(value, &mut lists),
                (Some(value), _) if is_one_action(value) => lists.push(vec![value]),
                (value, Shape::Lists) => push_inner_lists(value, &mut lists),
                (_, Shape::List) => lists.push(Vec::new()),
            }
        }

        lists
    }

    fn predicates(&mut self, object: &Map<String, Value>) -> Vec<ConfigPredicate> {
        parse_predicates(list_of(object, "predicates"), &mut |name| {
            self.names.get(name)
        })
    }
}

fn list_of<'v>(object: &'v Map<String, Value>, key: &str) -> &'v [Value] {
    elements(object.get(key))
}

fn elements(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn objects<'v>(
    list: impl IntoIterator<Item = &'v Value>,
) -> impl Iterator<Item = (&'v Value, &'v Map<String, Value>)> {
    list.into_iter()
        .filter_map(|value| Some((value, value.as_object()?)))
}

fn type_of(object: &Map<String, Value>) -> &str {
    object.get("$type").and_then(Value::as_str).unwrap_or("")
}

/// Whose `getAllSubActions` reads the fields.
///
/// Only a mixin's counts a single action.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Action,
    Mixin,
}

impl Owner {
    /// Respelled 7.3 or recovered 7.2 members of `type_name`, else its or its sibling's 3.4 ones.
    fn members(self, type_name: &str, object: &Map<String, Value>) -> &'static [Member] {
        if let Some((_, _, members)) = RESPELLED_NESTING
            .iter()
            .find(|(name, marker, _)| *name == type_name && object.contains_key(*marker))
        {
            return members;
        }
        if let Some((_, members)) = RECOVERED_NESTING
            .iter()
            .find(|(name, _)| *name == type_name)
        {
            return members;
        }

        let (table, class) = match self {
            Self::Action => (ACTION_NESTING, type_name),
            Self::Mixin => {
                let class = MIXIN_SIBLINGS
                    .iter()
                    .find(|(sibling, _)| *sibling == type_name)
                    .map_or(type_name, |(_, class)| *class);
                (MIXIN_NESTING, class)
            }
        };

        table
            .iter()
            .find(|(name, _)| *name == class)
            .map_or(&[], |(_, members)| members)
    }
}

/// An absent `List` or `One` still takes its config id, since every member counts.
fn push_member<'v>(value: Option<&'v Value>, member: Member, lists: &mut Vec<Vec<&'v Value>>) {
    match member {
        List(_) => lists.push(list(value)),
        Lists(_) => push_inner_lists(value, lists),
        One(_) => lists.push(value.into_iter().collect()),
        States(_) => {
            for state in elements(value) {
                lists.push(list(state.get("actions")));
            }
        }
        Batches(_) => {
            for batch in elements(value) {
                lists.push(list(batch.get("successActions")));
                lists.push(list(batch.get("failActions")));
            }
        }
        Dict(_) => {
            let dict = value.and_then(Value::as_object);
            lists.push(dict.map_or_else(Vec::new, |dict| dict.values().collect()));
        }
    }
}

fn list(value: Option<&Value>) -> Vec<&Value> {
    elements(value).iter().collect()
}

/// A config id per inner list, so an absent or empty list of lists takes none.
fn push_inner_lists<'v>(value: Option<&'v Value>, lists: &mut Vec<Vec<&'v Value>>) {
    lists.extend(elements(value).iter().map(|inner| list(Some(inner))));
}

/// A list of lists is several lists in order.
fn push_lists<'v>(value: &'v Value, lists: &mut Vec<Vec<&'v Value>>) {
    let items = elements(Some(value));
    if items.iter().all(Value::is_array) {
        lists.extend(items.iter().map(|inner| list(Some(inner))));
    } else {
        lists.push(items.iter().collect());
    }
}

/// Not under a `predicate` key, and every config in it an action, obfuscated names included.
fn is_action_lists(key: &str, value: &Value) -> bool {
    if key.to_ascii_lowercase().contains("predicate") {
        return false;
    }
    let mut configs = elements(Some(value))
        .iter()
        .flat_map(|item| match item {
            Value::Array(inner) => inner.as_slice(),
            single => slice::from_ref(single),
        })
        .filter_map(Value::as_object)
        .peekable();

    configs.peek().is_some() && configs.all(is_action)
}

fn is_action(object: &Map<String, Value>) -> bool {
    let Some(name) = object.get("$type").and_then(Value::as_str) else {
        return false;
    };
    !name.starts_with("By") && NON_ACTION_TYPES.binary_search(&name).is_err()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::binout::ability::action::SwitchHealParams;
    use crate::binout::ability::dynamic::DynamicFloat;
    use crate::binout::ability::key_hash;
    use crate::binout::ability::predicate::{PredicateKind, PredicateParams};

    fn sites(json: &str) -> Sites {
        let ability: Map<String, Value> = serde_json::from_str(json).unwrap();
        let modifiers: BTreeMap<String, Map<String, Value>> = ability
            .get("modifiers")
            .map(|modifiers| serde_json::from_value(modifiers.clone()).unwrap())
            .unwrap_or_default();
        let mut names = TypeNames::default();

        number_sites(
            &ability,
            modifiers.values(),
            &mut names,
            &mut ExtraLists::default(),
        )
        .0
    }

    fn type_at(sites: &Sites, id: LocalId) -> &str {
        match sites.get(id.encode()) {
            Some(Site::Action(action)) => &action.type_name.0,
            Some(Site::Mixin(mixin)) => &mixin.type_name.0,
            None => panic!("no site at {id:?}"),
        }
    }

    fn action(config: u8, action: u32) -> LocalId {
        LocalId::AbilityAction { config, action }
    }

    #[test]
    fn ability_actions_number_per_list_then_depth_first() {
        let sites = sites(
            r#"{ "onAdded": [
                    { "$type": "A" },
                    { "$type": "Predicated", "predicates": [{ "$type": "ByAny" }],
                      "failActions": [{ "$type": "C" }], "successActions": [{ "$type": "B" }] },
                    { "$type": "D" }
                ],
                "onRemoved": [{ "$type": "E" }],
                "onKill": [{ "$type": "HealHP", "amount": 3 }] }"#,
        );

        let names: Vec<&str> = (1..=5).map(|id| type_at(&sites, action(0, id))).collect();
        assert_eq!(names, ["A", "Predicated", "B", "C", "D"]);
        assert_eq!(type_at(&sites, action(1, 1)), "E");

        let Some(Site::Action(heal)) = sites.get(action(3, 1).encode()) else {
            panic!("no HealHP site");
        };

        assert_eq!(heal.kind, ActionKind::HealHp);
        assert!(matches!(heal.params, ActionParams::HealHp(_)));

        assert_eq!(sites.len(), 7);
    }

    #[test]
    fn a_mixin_is_a_site_and_numbers_its_lists_with_one_counter() {
        let sites = sites(
            r#"{ "abilityMixins": [
                    { "$type": "ElementShieldMixin",
                      "onShieldSuccess": [{ "$type": "B" }], "onShieldBroken": [{ "$type": "A" }] },
                    { "$type": "CostStaminaMixin", "costStaminaDelta": 2 }
                ] }"#,
        );

        let mixin = |mixin, config, action| LocalId::AbilityMixin { mixin, config, action };
        assert_eq!(type_at(&sites, mixin(0, 0, 0)), "ElementShieldMixin");
        assert_eq!(type_at(&sites, mixin(0, 0, 1)), "A");
        assert_eq!(type_at(&sites, mixin(0, 1, 2)), "B");

        let Some(Site::Mixin(cost)) = sites.get(mixin(1, 0, 0).encode()) else {
            panic!("no CostStaminaMixin site");
        };

        assert_eq!(cost.kind, MixinKind::CostStamina);
    }

    fn mixin(config: u8, action: u32) -> LocalId {
        LocalId::AbilityMixin { mixin: 0, config, action }
    }

    #[test]
    fn a_3_4_mixin_list_takes_its_config_id_even_when_an_earlier_one_is_absent() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "ButtonHoldChargeMixin",
                    "onBeginUncharged": [],
                    "onBeginCharged": [{ "$type": "A" }], "onReleaseCharged": [{ "$type": "B" }] }] }"#,
        );
        assert_eq!(type_at(&sites, mixin(2, 1)), "A");
        assert_eq!(type_at(&sites, mixin(3, 2)), "B");
    }

    #[test]
    fn a_single_action_member_of_a_mixin_is_a_list_of_one() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "AttackReviveEnergyMixin",
                    "reviveAction": { "$type": "ReviveElemEnergy", "value": 1 } }] }"#,
        );
        let Some(Site::Action(revive)) = sites.get(mixin(0, 1).encode()) else {
            panic!("no ReviveElemEnergy site");
        };
        assert_eq!(revive.kind, ActionKind::ReviveElemEnergy);
    }

    #[test]
    fn a_revive_energy_fire_effect_dict_is_one_list_after_the_revive_action() {
        let handler = r#"{ "modifierMixins": [{ "$type": "AttackReviveEnergyMixin",
            "reviveAction": { "$type": "ReviveElemEnergy", "value": 1 },
            "fireEffectActions": { "Ice": { "$type": "I" }, "Electric": { "$type": "E" },
                                   "Fire": { "$type": "F" } } }] }"#;
        let sites = sites(&format!(
            r#"{{ "modifiers": {{ "Bow": {handler}, "Catalyst": {handler},
                  "Claymore": {handler}, "Pole": {handler}, "Sword": {handler} }} }}"#
        ));

        let sword =
            |config, action| LocalId::ModifierMixin { modifier: 4, mixin: 4, config, action };
        assert_eq!(type_at(&sites, sword(0, 1)), "ReviveElemEnergy");

        let effects: Vec<&str> = (2..=4).map(|id| type_at(&sites, sword(1, id))).collect();
        assert_eq!(effects, ["E", "F", "I"]);
        // A sword avatar's co-op invoke the 7.2 client sent; it failed before the dict counted.
        assert_eq!(LocalId::decode(6_326_308), Some(sword(1, 3)));
        assert!(sites.get(6_326_308).is_some());
    }

    #[test]
    fn nested_lists_and_structs_of_a_mixin_take_one_config_each() {
        let sites = sites(
            r#"{ "abilityMixins": [
                    { "$type": "DoActionByEventMixin", "actions": [{ "$type": "A" }],
                      "onAbilityStateAdded": [{ "state": "X", "actions": [{ "$type": "B" }] },
                                              { "actions": [{ "$type": "C" }] }] },
                    { "$type": "AttachModifierToGlobalValueMixin",
                      "actionQueues": [[{ "$type": "D" }], [], [{ "$type": "E" }]] },
                    { "$type": "ElementHittingOtherPredicatedMixin",
                      "batchSuccessActions": [{ "$type": "H" }],
                      "elementBatchPredicateds": [{ "successActions": [{ "$type": "F" }],
                                                    "failActions": [{ "$type": "G" }] }] }
                ] }"#,
        );
        let at = |mixin, config, action| LocalId::AbilityMixin { mixin, config, action };
        assert_eq!(type_at(&sites, at(0, 0, 1)), "A");
        assert_eq!(type_at(&sites, at(0, 1, 2)), "B");
        assert_eq!(type_at(&sites, at(0, 2, 3)), "C");
        assert_eq!(type_at(&sites, at(1, 0, 1)), "D");
        assert_eq!(type_at(&sites, at(1, 2, 2)), "E");
        assert_eq!(type_at(&sites, at(2, 0, 1)), "F");
        assert_eq!(type_at(&sites, at(2, 1, 2)), "G");
        assert_eq!(type_at(&sites, at(2, 2, 3)), "H");
    }

    #[test]
    fn an_obfuscated_predicate_or_config_list_is_not_numbered() {
        let sites = sites(
            r#"{ "onAdded": [{ "$type": "PredicatedBySelectTarget",
                    "EHPLPPELMLJ": [{ "$type": "OLEJKJFOBPF", "configIdArray": [1] }],
                    "successActions": [{ "$type": "ChangeGadgetState", "state": 201 }] }],
                 "abilityMixins": [{ "$type": "NewMixin",
                    "AAAAAAAAAAA": [{ "$type": "EAAKGBCMGIP" }],
                    "born": { "$type": "ConfigBornBySelf" },
                    "zeta": [{ "$type": "Z" }] }] }"#,
        );
        assert_eq!(type_at(&sites, action(0, 2)), "ChangeGadgetState");
        assert_eq!(type_at(&sites, mixin(0, 1)), "Z");
        assert_eq!(sites.len(), 4);
    }

    #[test]
    fn a_7_2_list_absent_from_a_config_keeps_the_id_another_config_gives_it() {
        let mut names = TypeNames::default();
        let mut extra_lists = ExtraLists::default();
        let mut number = |json: &str| {
            let ability: Map<String, Value> = serde_json::from_str(json).unwrap();
            number_sites(&ability, [], &mut names, &mut extra_lists)
        };

        let (_, numbered) = number(
            r#"{ "abilityMixins": [{ "$type": "NewMixin",
                    "IIHEAEEODAI": [{ "$type": "A" }], "JIJNCMIHHEB": [{ "$type": "B" }],
                    "LFFPKMPAFGA": [{ "$type": "C" }], "PCHKKPAMFJL": [{ "$type": "D" }] }] }"#,
        );
        let (later, _) = number(
            r#"{ "abilityMixins": [{ "$type": "NewMixin", "DIPKEEMKEGJ": true,
                    "PCHKKPAMFJL": [{ "$type": "SetOverrideMapValue" },
                                    { "$type": "SetGlobalValue" }] }] }"#,
        );

        assert_eq!(numbered, Numbered::Provisional);
        assert_eq!(type_at(&later, mixin(3, 1)), "SetOverrideMapValue");
        assert_eq!(type_at(&later, mixin(3, 2)), "SetGlobalValue");
    }

    #[test]
    fn a_recovered_7_2_mixin_counts_the_members_no_config_holds() {
        let arlecchino = sites(
            r#"{ "abilityMixins": [{ "$type": "HPDebtsMixin", "DIPKEEMKEGJ": true,
                    "PCHKKPAMFJL": [{ "$type": "SetOverrideMapValue" }, { "$type": "ApplyModifier" },
                                    { "$type": "RemoveModifier" }, { "$type": "SetGlobalValue" },
                                    { "$type": "SetGlobalValueToOverrideMap" }] }] }"#,
        );
        let multi_aim = sites(
            r#"{ "abilityMixins": [{ "$type": "DoActionByMultiAimMixin",
                    "CKOINIKAIFD": [[{ "$type": "A" }], [{ "$type": "B" }]] }] }"#,
        );

        // Local ids the 7.2 client sent for Arlecchino's Bond of Life burst.
        assert_eq!(LocalId::decode(34_306), Some(mixin(3, 1)));
        assert_eq!(LocalId::decode(165_378), Some(mixin(3, 5)));
        assert_eq!(type_at(&arlecchino, mixin(3, 1)), "SetOverrideMapValue");
        assert_eq!(
            type_at(&arlecchino, mixin(3, 5)),
            "SetGlobalValueToOverrideMap"
        );
        assert_eq!(type_at(&multi_aim, mixin(3, 1)), "A");
        assert_eq!(type_at(&multi_aim, mixin(4, 2)), "B");
    }

    #[test]
    fn a_recovered_7_2_action_numbers_its_lists_in_the_client_order() {
        let sites = sites(
            r#"{ "onAdded": [{ "$type": "PredicatedBySelectTarget",
                    "KHNBKLMBLPM": [{ "$type": "X" }], "failActions": [{ "$type": "F" }],
                    "successActions": [{ "$type": "S" }] }] }"#,
        );

        let names: Vec<&str> = (2..=4).map(|id| type_at(&sites, action(0, id))).collect();
        assert_eq!(names, ["S", "F", "X"]);
    }

    #[test]
    fn a_recovered_order_replaces_a_3_4_class_the_7_2_client_reworked() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "VelocityDetectMixin",
                    "onNegedge": [{ "$type": "B" }], "CFFBCBJINHF": [{ "$type": "A" }] }] }"#,
        );

        assert_eq!(type_at(&sites, mixin(0, 1)), "A");
        assert_eq!(type_at(&sites, mixin(1, 2)), "B");
        assert_eq!(sites.len(), 3);
    }

    #[test]
    fn a_new_element_reaction_damage_count_numbers_success_actions_first() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "ModifyNewElementReactionDamageCountMixin",
                    "NEHFOLEBPGM": [{ "$type": "N" }], "successActions": [{ "$type": "S" }] }] }"#,
        );

        assert_eq!(type_at(&sites, mixin(0, 1)), "S");
        assert_eq!(type_at(&sites, mixin(2, 2)), "N");
    }

    #[test]
    fn a_shape_select_action_numbers_its_target_list_before_the_other() {
        for shape in [
            "DoActionBySelectTargetsInShape",
            "DoActionBySelectTargetsInShapeV2",
        ] {
            let sites = sites(&format!(
                r#"{{ "onAdded": [{{ "$type": "{shape}",
                    "KHNBKLMBLPM": [{{ "$type": "K" }}], "NKNBACPDMCN": [{{ "$type": "N" }}] }}] }}"#
            ));

            let names: Vec<&str> = (2..=3).map(|id| type_at(&sites, action(0, id))).collect();
            assert_eq!(names, ["N", "K"], "{shape}");
        }
    }

    #[test]
    fn a_7_2_predicated_action_numbers_success_before_fail() {
        for predicated in ["KHDEMEKNJOE", "MoleMole.Config.Predicated", "OIDAEPDOMEP"] {
            let sites = sites(&format!(
                r#"{{ "onAdded": [{{ "$type": "{predicated}",
                    "failActions": [{{ "$type": "F" }}], "successActions": [{{ "$type": "S" }}] }}] }}"#
            ));

            let names: Vec<&str> = (2..=3).map(|id| type_at(&sites, action(0, id))).collect();
            assert_eq!(names, ["S", "F"], "{predicated}");
        }
    }

    #[test]
    fn a_list_typed_as_one_action_class_counts_its_untyped_actions() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "MoonCrystallizeWaterResonanceMixin",
                    "NKNBACPDMCN": [{ "$type": "A" }], "FLIMEOAOGPF": [{ "$type": "B" }],
                    "FMFEJAJPIEJ": [{ "bulletID": 1 }, { "bulletID": 2 }] }] }"#,
        );

        assert_eq!(type_at(&sites, mixin(1, 2)), "B");
        assert_eq!(type_at(&sites, mixin(3, 3)), "");
        assert_eq!(type_at(&sites, mixin(3, 4)), "");
        assert_eq!(sites.len(), 5);
    }

    #[test]
    fn a_reworked_3_4_mixin_puts_its_obfuscated_lists_at_the_visitor_positions() {
        let skill = sites(
            r#"{ "abilityMixins": [{ "$type": "OnAvatarUseSkillMixin",
                    "DKCLDLLGDMK": [{ "$type": "D" }], "KCJFDINOJLA": [{ "$type": "K" }] }] }"#,
        );
        let core = sites(
            r#"{ "abilityMixins": [{ "$type": "ElectricCoreMoveMixin",
                    "FJOBAHLOFGI": [{ "$type": "F" }], "KLJAPKGLLNK": [{ "$type": "K" }],
                    "onStartSuccess": [{ "$type": "S" }] }] }"#,
        );
        let tumbleweed = sites(
            r#"{ "abilityMixins": [{ "$type": "TumbleweedMoveMixin",
                    "OLGLINPGCAD": [{ "$type": "O" }], "onStartMove": [{ "$type": "S" }] }] }"#,
        );
        let energy = sites(
            r#"{ "abilityMixins": [{ "$type": "DoActionByEnergyChangeMixin",
                    "FAFLEGNHBPD": [{ "$type": "F" }], "onGainEnergyMax": [{ "$type": "M" }] }] }"#,
        );

        assert_eq!(type_at(&skill, mixin(3, 1)), "K");
        assert_eq!(type_at(&skill, mixin(4, 2)), "D");
        assert_eq!(type_at(&core, mixin(0, 1)), "F");
        assert_eq!(type_at(&core, mixin(1, 2)), "K");
        assert_eq!(type_at(&core, mixin(2, 3)), "S");
        assert_eq!(type_at(&tumbleweed, mixin(1, 1)), "O");
        assert_eq!(type_at(&tumbleweed, mixin(2, 2)), "S");
        assert_eq!(type_at(&energy, mixin(2, 1)), "F");
        assert_eq!(type_at(&energy, mixin(3, 2)), "M");
    }

    #[test]
    fn a_7_2_mixin_holding_a_3_4_class_list_keys_takes_that_class_member_order() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "VehicleButtonHoldChargeMixin",
                    "onBeginCharged": [{ "$type": "B" }], "onBeginUncharged": [{ "$type": "U" }] }] }"#,
        );
        assert_eq!(type_at(&sites, mixin(0, 1)), "U");
        assert_eq!(type_at(&sites, mixin(2, 2)), "B");
    }

    #[test]
    fn a_7_2_list_of_lists_absent_or_empty_takes_no_config_id() {
        let mut names = TypeNames::default();
        let mut extra_lists = ExtraLists::default();
        let mut number = |lists: &str| {
            let json = format!(r#"{{ "abilityMixins": [{{ "$type": "NewMixin", {lists} }}] }}"#);
            let ability: Map<String, Value> = serde_json::from_str(&json).unwrap();

            number_sites(&ability, [], &mut names, &mut extra_lists).0
        };

        number(r#""AAA": [[{ "$type": "A" }], [{ "$type": "B" }]], "ZZZ": [{ "$type": "Z" }]"#);

        let absent = number(r#""ZZZ": [{ "$type": "Z" }]"#);
        let empty = number(r#""AAA": [], "ZZZ": [{ "$type": "Z" }]"#);
        let two_empty = number(r#""AAA": [[], []], "ZZZ": [{ "$type": "Z" }]"#);

        assert_eq!(type_at(&absent, mixin(0, 1)), "Z");
        assert_eq!(type_at(&empty, mixin(0, 1)), "Z");
        assert_eq!(type_at(&two_empty, mixin(2, 1)), "Z");
    }

    #[test]
    fn a_7_2_mixin_member_holding_one_action_is_a_list_of_one() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "NewMixin",
                    "born": { "$type": "ConfigBornBySelf" },
                    "trigger": { "$type": "ServerLuaTriggerEvent" },
                    "zeta": [{ "$type": "Z" }] }] }"#,
        );
        assert_eq!(type_at(&sites, mixin(0, 1)), "ServerLuaTriggerEvent");
        assert_eq!(type_at(&sites, mixin(1, 2)), "Z");
        assert_eq!(sites.len(), 3);
    }

    #[test]
    fn a_3_4_member_under_its_7_2_obfuscated_key_takes_the_member_config_id() {
        let mut names = TypeNames::default();
        let mut extra_lists = ExtraLists::default();
        let mut number = |exit_key: &str| {
            let json = format!(
                r#"{{ "abilityMixins": [{{ "$type": "AvatarCombatMixin",
                    "{exit_key}": [{{ "$type": "X" }}], "onEnterCombat": [{{ "$type": "E" }}] }}] }}"#
            );
            let ability: Map<String, Value> = serde_json::from_str(&json).unwrap();

            number_sites(&ability, [], &mut names, &mut extra_lists)
        };

        let (obfuscated, numbered) = number("DALABPIBIAE");
        let (renamed, _) = number("onExitCombat");

        assert_eq!(numbered, Numbered::Final);
        assert_eq!(obfuscated, renamed);
        assert_eq!(type_at(&obfuscated, mixin(1, 2)), "X");
        assert_eq!(obfuscated.len(), 3);
    }

    #[test]
    fn an_obfuscated_member_key_belongs_to_its_own_class_only() {
        let exit = List("onExitCombat");

        assert_eq!(
            obfuscated_key("AvatarCombatMixin", exit),
            Some("DALABPIBIAE")
        );
        assert_eq!(obfuscated_key("NewMixin", exit), None);
        assert_eq!(
            obfuscated_key("AvatarCombatMixin", List("onEnterCombat")),
            None
        );
    }

    #[test]
    fn a_7_3_respelled_mixin_numbers_each_list_in_its_7_2_slot() {
        let number = |class: &str, lists: &str| {
            let json = format!(r#"{{ "abilityMixins": [{{ "$type": "{class}", {lists} }}] }}"#);
            let ability: Map<String, Value> = serde_json::from_str(&json).unwrap();

            number_sites(
                &ability,
                [],
                &mut TypeNames::default(),
                &mut ExtraLists::default(),
            )
        };
        let cases = [
            (
                "AttachToWidgetStateMixin",
                r#""DHKHIFJGOCA": [{ "$type": "A" }], "onActive": [{ "$type": "R" }]"#,
                r#""onActive": [{ "$type": "A" }], "onDisable": [{ "$type": "R" }]"#,
            ),
            (
                "WidgetUseableMixin",
                r#""DHKHIFJGOCA": [{ "$type": "A" }], "onActive": [{ "$type": "R" }]"#,
                r#""onActive": [{ "$type": "A" }], "onDisable": [{ "$type": "R" }]"#,
            ),
            (
                "EscoffierFoodListenMixin",
                r#""onSuccess": [{ "$type": "A" }], "ENCIIBKBJIP": [{ "$type": "R" }]"#,
                r#""onFail": [{ "$type": "A" }], "ENCIIBKBJIP": [{ "$type": "R" }]"#,
            ),
            (
                "LaserMixin",
                r#""onLaserHit": [{ "$type": "A" }], "onLaserLeave": [{ "$type": "R" }]"#,
                r#""FEJKOAOPKLN": [{ "$type": "A" }], "onLaserHit": [{ "$type": "R" }]"#,
            ),
        ];

        for (class, old, new) in cases {
            let (old, _) = number(class, old);
            let (new, numbered) = number(class, new);

            assert_eq!(numbered, Numbered::Final, "{class}");
            assert_eq!(new, old, "{class}");
            assert_eq!(type_at(&new, mixin(0, 1)), "A", "{class}");
            assert_eq!(type_at(&new, mixin(1, 2)), "R", "{class}");
        }

        let (old, _) = number(
            "TriggerWidgetMusicGameMixin",
            r#""onSuccess": [{ "$type": "A" }]"#,
        );
        let (new, numbered) = number(
            "TriggerWidgetMusicGameMixin",
            r#""onFail": [{ "$type": "A" }]"#,
        );

        assert_eq!(numbered, Numbered::Final);
        assert_eq!(new, old);
        assert_eq!(type_at(&new, mixin(0, 1)), "A");
    }

    #[test]
    fn a_7_3_config_object_in_a_mixin_is_no_action() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "EntityTriggerMixin",
                    "trigger": { "$type": "NPLEMIAJEKC" } }] }"#,
        );

        assert_eq!(sites.len(), 1);
    }

    #[test]
    fn a_config_holding_both_spellings_numbers_the_obfuscated_list_after_the_members() {
        let mut names = TypeNames::default();
        let mut extra_lists = ExtraLists::default();
        let mut number = |lists: &str| {
            let json =
                format!(r#"{{ "abilityMixins": [{{ "$type": "AvatarCombatMixin", {lists} }}] }}"#);
            let ability: Map<String, Value> = serde_json::from_str(&json).unwrap();

            number_sites(&ability, [], &mut names, &mut extra_lists)
        };

        let (both, numbered) = number(
            r#""DALABPIBIAE": [{ "$type": "D" }], "onEnterCombat": [{ "$type": "E" }],
               "onExitCombat": [{ "$type": "X" }]"#,
        );
        let (obfuscated, _) = number(r#""DALABPIBIAE": [{ "$type": "D" }]"#);

        assert_eq!(numbered, Numbered::Provisional);
        assert_eq!(type_at(&both, mixin(1, 2)), "X");
        assert_eq!(type_at(&both, mixin(2, 3)), "D");
        assert_eq!(both.len(), 4);
        assert_eq!(type_at(&obfuscated, mixin(1, 1)), "D");
        assert_eq!(obfuscated.len(), 2);
    }

    #[test]
    fn non_action_types_are_sorted_for_binary_search() {
        assert!(NON_ACTION_TYPES.is_sorted());
    }

    #[test]
    fn modifier_mixins_count_on_across_modifiers() {
        let sites = sites(
            r#"{ "modifiers": {
                    "B": { "modifierMixins": [{ "$type": "Y" }], "onThinkInterval": [{ "$type": "Z" }],
                           "onBeingHealed": [{ "$type": "H" }] },
                    "A": { "modifierMixins": [{ "$type": "X" }] }
                } }"#,
        );

        let modifier_mixin =
            |modifier, mixin| LocalId::ModifierMixin { modifier, mixin, config: 0, action: 0 };
        assert_eq!(type_at(&sites, modifier_mixin(0, 0)), "X");
        assert_eq!(type_at(&sites, modifier_mixin(1, 1)), "Y");

        let modifier_action =
            |config, action| LocalId::ModifierAction { modifier: 1, config, action };
        assert_eq!(type_at(&sites, modifier_action(5, 1)), "Z");
        assert_eq!(type_at(&sites, modifier_action(17, 1)), "H");
    }

    #[test]
    fn a_3_4_type_takes_its_field_order() {
        let sites = sites(
            r#"{ "onAdded": [{ "$type": "TryTriggerTrampolineJump",
                    "successActions": [{ "$type": "S" }], "failActions": [{ "$type": "F" }] }] }"#,
        );
        assert_eq!(type_at(&sites, action(0, 2)), "F");
        assert_eq!(type_at(&sites, action(0, 3)), "S");
    }

    #[test]
    fn an_unknown_type_numbers_its_action_lists_in_key_order_without_predicates() {
        let sites = sites(
            r#"{ "onAdded": [{ "$type": "NewAction",
                    "zeta": [{ "$type": "Z" }],
                    "targetPredicates": [{ "$type": "X" }],
                    "OBFUSCATEDX": [{ "$type": "ByTargetIsSelf" }],
                    "alpha": [[{ "$type": "A1" }], [{ "$type": "A2" }]] }] }"#,
        );
        let names: Vec<&str> = (1..=4).map(|id| type_at(&sites, action(0, id))).collect();
        assert_eq!(names, ["NewAction", "A1", "A2", "Z"]);
        assert_eq!(sites.len(), 4);
    }

    #[test]
    fn a_non_object_entry_is_skipped_without_a_number() {
        let sites = sites(r#"{ "onAdded": [null, { "$type": "A" }] }"#);
        assert_eq!(type_at(&sites, action(0, 1)), "A");
        assert_eq!(sites.len(), 1);
    }

    #[test]
    fn an_action_reads_its_target_and_predicates() {
        let sites = sites(
            r#"{ "onAdded": [
                { "$type": "HealHP", "target": "Caster",
                  "predicates": [{ "$type": "ByTargetHPRatio", "hpRatio": 0.5 }] },
                { "$type": "HealHP", "target": "TempTarget" },
                { "$type": "HealHP" } ] }"#,
        );
        let action_at = |index| match sites.get(action(0, index).encode()) {
            Some(Site::Action(action)) => action.clone(),
            other => panic!("{other:?}"),
        };

        let first = action_at(1);
        assert_eq!(first.target, ActionTarget::Caster);
        assert_eq!(first.predicates.len(), 1);
        assert_eq!(first.predicates[0].type_name.0.as_ref(), "ByTargetHPRatio");
        assert_eq!(action_at(2).target, ActionTarget::Unknown);
        assert_eq!(action_at(3).target, ActionTarget::SelfEntity);
        assert!(action_at(3).predicates.is_empty());
    }

    #[test]
    fn sites_list_each_ability_and_modifier_mixin() {
        let sites = sites(
            r#"{ "abilityMixins": [{ "$type": "DebugMixin" }, { "$type": "AvatarCombatMixin" }],
                 "modifiers": {
                   "A": { "modifierMixins": [{ "$type": "ShieldBarMixin" }] },
                   "B": { "modifierMixins": [{ "$type": "EliteShieldMixin",
                          "predicates": [{ "$type": "ByNot", "predicates": [] }] },
                          { "$type": "GlobalSubShieldMixin" }] } } }"#,
        );
        let mixin_type = |id: i32| match sites.get(id) {
            Some(Site::Mixin(mixin)) => mixin.type_name.0.to_string(),
            other => panic!("{other:?}"),
        };

        let ability: Vec<String> = sites
            .ability_mixins()
            .iter()
            .map(|id| mixin_type(*id))
            .collect();
        assert_eq!(ability, ["DebugMixin", "AvatarCombatMixin"]);

        let second: Vec<String> = sites
            .modifier_mixins(1)
            .iter()
            .map(|id| mixin_type(*id))
            .collect();
        assert_eq!(second, ["EliteShieldMixin", "GlobalSubShieldMixin"]);
        assert_eq!(sites.modifier_mixins(0).len(), 1);
        assert!(sites.modifier_mixins(7).is_empty());

        let Some(Site::Mixin(elite)) = sites.get(sites.modifier_mixins(1)[0]) else {
            panic!("no elite shield");
        };

        assert_eq!(elite.predicates.len(), 1);
    }

    #[test]
    fn clorindes_7_2_heal_switch_reads_its_ratio_and_its_heal_tag_check() {
        let sites = sites(
            r#"{ "modifiers": { "UNIQUE_Clorinde_ElementalArt_LifeTimeHandler": {
                   "modifierMixins": [{ "$type": "SwitchHealToHPDebtsMixin", "CNJHPKGJDFF": 2.0,
                     "predicates": [{ "$type": "ByNot", "predicates": [{ "$type": "EKFEGIIACOL",
                       "IGECLMHPMKP": ["Clorinde_ElementalArt_Heal"] }] }],
                     "ratio": "SwitchHealToHPDebtsRatio_Final" }] } } }"#,
        );

        let Some(Site::Mixin(switch)) = sites.get(sites.modifier_mixins(0)[0]) else {
            panic!("no heal switch");
        };

        let expected = SwitchHealParams {
            ratio: DynamicFloat::Key(key_hash("SwitchHealToHPDebtsRatio_Final")),
        };

        assert_eq!(switch.params, MixinParams::SwitchHeal(expected));

        let [not] = switch.predicates.as_slice() else {
            panic!("{:?}", switch.predicates);
        };

        assert_eq!(not.kind, PredicateKind::Not);

        let PredicateParams::Nested(children) = &not.params else {
            panic!("{:?}", not.params);
        };

        assert_eq!(children[0].kind, PredicateKind::HealTag);

        let own = vec!["Clorinde_ElementalArt_Heal".to_owned()];
        assert_eq!(children[0].params, PredicateParams::Names(own));
    }
}
