//! Intent executors: one per intent a logic crate pushes across the seam.

use open_shen_ecs::prelude::{Entity, GuidIndex, PlayerIndex, Registrar, World};
use open_shen_ecs::seam::Avatar;
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::basic::profile::audit::{AuditKind, AuditState, ContentAudits};
use open_shen_player_core::intent::{
    AddAvatarEnergy, AddServerBuff, DelServerBuff, HealAmount, HealAvatar, ReviveAvatar,
    SubmitAudit, SubmitRenameAudit, TransferPlayer,
};
use open_shen_player_core::item::{self, Cost, check_cost, pay};
use open_shen_proto::game::{ActionReasonType, PropChangeReason};
use open_shen_types::{AccountId, Guid, ItemCount};
use open_shen_world_ability::UseItemFromAbility;
use open_shen_world_combat::{
    self as combat, BuffId, EnergyGain, HpReason, ReviveHp, add_energy, del_avatar_buff, heal,
    revive,
};
use open_shen_world_scene::enter::begin_transfer;
use tracing::{debug, warn};

use super::audit::rename::{self, RenameAuditRequest};
use super::audit::{self, AuditCallout, AuditRequest, Queue};
use super::avatar::item::use_gained_item;
use super::scene::{map_dest, map_reason};
use crate::runtime::defer;
use crate::save::cadence::request_save;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(submit_audit);
    r.on_intent(submit_rename_audit);
    r.on_intent(request_save);
    r.on_intent(transfer_player);
    r.on_intent(heal_avatar);
    r.on_intent(add_avatar_energy);
    r.on_intent(revive_avatar);
    r.on_intent(add_server_buff);
    r.on_intent(del_server_buff);
    r.on_intent(use_item_from_ability);
    r.on_intent(use_gained_item);
}

/// A refused transfer only logs: an intent carries no reply.
fn transfer_player(world: &mut World, intent: TransferPlayer) {
    let uid = intent.uid;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("transfer of {uid}, who left this world, dropped");
        return;
    };

    let pushed = intent.reason;
    let dest = map_dest(intent.dest);
    if let Err(retcode) = begin_transfer(world, player, dest, map_reason(pushed)) {
        warn!("transfer of {uid} for {pushed:?} refused: {retcode:?}");
    }
}

fn heal_avatar(world: &mut World, intent: HealAvatar) {
    let Some(avatar) = avatar_of(world, intent.avatar) else {
        return;
    };

    let amount = match intent.amount {
        HealAmount::Flat(hp) => combat::HealAmount::Flat(hp),
        HealAmount::MaxHpRatio(ratio) => combat::HealAmount::MaxHpRatio(ratio),
    };
    heal(world, avatar, amount, HpReason::AddItem);
}

fn add_avatar_energy(world: &mut World, intent: AddAvatarEnergy) {
    let Some(avatar) = avatar_of(world, intent.avatar) else {
        return;
    };

    let gain = EnergyGain::Flat(intent.amount);
    add_energy(world, avatar, gain, PropChangeReason::NONE, &[]);
}

fn revive_avatar(world: &mut World, intent: ReviveAvatar) {
    let Some(avatar) = avatar_of(world, intent.avatar) else {
        return;
    };

    let hp = ReviveHp::Ratio(intent.hp_ratio);
    if let Err(error) = revive(world, avatar, hp, HpReason::AddRevive) {
        debug!("{intent:?} revived nobody: {error}");
    }
}

fn add_server_buff(world: &mut World, intent: AddServerBuff) {
    let Some(avatar) = avatar_of(world, intent.avatar) else {
        return;
    };

    let buff = BuffId(intent.buff_id);
    let duration_ms = (1000.0 * intent.secs) as i32 as u32;
    if let Err(error) = combat::add_server_buff(world, avatar, buff, duration_ms) {
        debug!("{intent:?} added no buff: {error}");
    }
}

fn del_server_buff(world: &mut World, intent: DelServerBuff) {
    let Some(avatar) = avatar_of(world, intent.avatar) else {
        return;
    };
    del_avatar_buff(world, avatar, BuffId(intent.buff_id));
}

/// Takes at most what the bag holds.
///
/// A refusal only logs.
fn use_item_from_ability(world: &mut World, intent: UseItemFromAbility) {
    let UseItemFromAbility { uid, item, count } = intent;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("ability use of item {item} by {uid}, who left this world, dropped");
        return;
    };

    let taken = count.min(item::count(world, player, item));
    if taken == 0 {
        debug!("ability use of item {item} by {uid}: none held");
        return;
    }

    let cost = Cost(vec![ItemCount { item, count: taken }]);
    match check_cost(world, player, &cost, ActionReasonType::ABILITY) {
        Ok(token) => pay(world, token),
        Err(retcode) => debug!("ability use of item {item} by {uid} refused: {retcode:?}"),
    }
}

/// The avatar a guid names, or `None` for a guid gone or naming a weapon or an artifact.
fn avatar_of(world: &World, guid: Guid) -> Option<Entity> {
    let avatar = world
        .get_resource::<GuidIndex>()
        .and_then(|index| index.get(guid))
        .filter(|entity| world.get::<Avatar>(*entity).is_some());
    if avatar.is_none() {
        debug!("intent for {guid}, no avatar here, dropped");
    }

    avatar
}

/// Runs off the world task.
///
/// The verdict comes back later as the `AuditResult` offline op.
fn submit_audit(world: &mut World, intent: SubmitAudit) {
    let callout = world
        .get_resource::<AuditCallout>()
        .cloned()
        .unwrap_or_default();
    let uid = intent.uid;
    let Some(mut request) = audit_request(world, intent, &callout) else {
        debug!("audit for {uid}, who left this world, dropped");
        return;
    };

    defer(world, move |cx| {
        let env = cx.env();
        let Some(online) = env.login.locator.get(uid) else {
            debug!("audit for {uid}, who went offline, dropped");
            return;
        };

        request.account = online.account;
        request.region = env.broker.scope().as_str().to_owned();

        let http = env.http.clone();
        env.audits
            .spawn(async move { audit::submit(&http, &callout, &request).await });
    });
}

/// Runs off the world task like `submit_audit`.
///
/// The verdict is the `AvatarRenameAuditResult` op.
fn submit_rename_audit(world: &mut World, intent: SubmitRenameAudit) {
    let callout = world
        .get_resource::<AuditCallout>()
        .cloned()
        .unwrap_or_default();
    let uid = intent.uid;
    let mut request = RenameAuditRequest {
        uid,
        account: AccountId::default(),
        region: String::new(),
        rename_id: intent.rename_id,
        avatar: intent.avatar,
        name: intent.name,
        auto_fail_at: intent.auto_fail_at,
    };

    defer(world, move |cx| {
        let env = cx.env();
        let Some(online) = env.login.locator.get(uid) else {
            debug!("rename audit for {uid}, who went offline, dropped");
            return;
        };

        request.account = online.account;
        request.region = env.broker.scope().as_str().to_owned();

        let http = env.http.clone();
        env.audits
            .spawn(async move { rename::submit(&http, &callout, &request).await });
    });
}

/// Everything the request needs from the world.
///
/// The account and region come from the process.
fn audit_request(
    world: &World,
    intent: SubmitAudit,
    callout: &AuditCallout,
) -> Option<AuditRequest> {
    let player = world.resource::<PlayerIndex>().get(intent.uid)?;
    let profile = world.get::<Profile>(player).cloned().unwrap_or_default();
    let other = match intent.kind {
        AuditKind::Nickname => AuditKind::Signature,
        AuditKind::Signature => AuditKind::Nickname,
    };

    // Only a text still waiting counts, never a rejected one.
    let other_pending = world
        .get::<ContentAudits>(player)
        .map(|audits| audits.get(other))
        .filter(|audit| audit.state == AuditState::Waiting)
        .map(|audit| audit.content.clone())
        .unwrap_or_default();

    Some(AuditRequest {
        queue: Queue::of(intent.kind),
        uid: intent.uid,
        account: AccountId::default(),
        region: String::new(),
        language: callout.language.clone(),
        content: intent.content,
        auto_pass_at: Some(intent.auto_pass_at),
        nickname: profile.nickname,
        signature: profile.signature,
        other_pending,
    })
}

#[cfg(test)]
mod tests {
    use std::any::type_name;
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::*;
    use open_shen_player_core::basic::profile::audit::ContentAudit;
    use open_shen_player_core::item::{ActionReason, BagLimits, count, grant};
    use open_shen_resources::{ItemTables, MaterialRow, ResourcePack, Table, WeaponTables};
    use open_shen_types::{AvatarId, FightProp, ItemId, ItemType, Uid, UnixMillis};
    use open_shen_world_combat::{FightProps, Life, refresh, set_hp_ratio};

    use super::*;
    use crate::builder::BuildError;

    const UID: Uid = Uid(10001);

    fn world_with_player(other_state: AuditState) -> World {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        let player = spawn_player(&mut world, UID).unwrap();
        let profile = Profile {
            nickname: "Traveler".to_owned(),
            signature: "hi".to_owned(),
            ..Profile::default()
        };

        let audits = ContentAudits {
            signature: ContentAudit {
                content: "hello".to_owned(),
                state: other_state,
                ..ContentAudit::default()
            },
            ..ContentAudits::default()
        };

        world.entity_mut(player).insert((profile, audits));

        world
    }

    fn callout() -> AuditCallout {
        AuditCallout {
            url: Some("http://audit".into()),
            timeout: Duration::from_secs(5),
            language: "en".into(),
            rename_queue_key: "".into(),
        }
    }

    fn intent(uid: Uid) -> SubmitAudit {
        SubmitAudit {
            uid,
            kind: AuditKind::Nickname,
            content: "Lumine".to_owned(),
            auto_pass_at: UnixMillis(1_795_003_200_000),
        }
    }

    #[test]
    fn an_audit_request_carries_the_profile_and_the_other_pending_text() {
        let world = world_with_player(AuditState::Waiting);
        let request = audit_request(&world, intent(UID), &callout()).unwrap();
        let expected = AuditRequest {
            queue: Queue::Nickname,
            uid: UID,
            account: AccountId(0),
            region: String::new(),
            language: Arc::from("en"),
            content: "Lumine".to_owned(),
            auto_pass_at: Some(UnixMillis(1_795_003_200_000)),
            nickname: "Traveler".to_owned(),
            signature: "hi".to_owned(),
            other_pending: "hello".to_owned(),
        };

        assert_eq!(request, expected);
    }

    #[test]
    fn a_rejected_other_text_is_not_sent_as_pending() {
        let world = world_with_player(AuditState::Failed);
        let request = audit_request(&world, intent(UID), &callout()).unwrap();
        assert_eq!(request.other_pending, "");
    }

    /// A guid's entity alive at half of 1000 HP, so a heal that lands shows.
    fn wounded(world: &mut World, player: Entity, guid: Guid) -> Entity {
        let entity = spawn_object(world, player, guid).unwrap();
        world.entity_mut(entity).insert(PropSources::default());

        let mut sources = world.get_mut::<PropSources>(entity).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 1000.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);

        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(entity).unwrap());
        world.entity_mut(entity).insert((props, Life::ALIVE));
        set_hp_ratio(world, entity, 0.5);

        entity
    }

    fn cur_hp(world: &World, entity: Entity) -> f32 {
        world.get::<FightProps>(entity).unwrap().cur_hp()
    }

    #[test]
    fn an_intent_for_an_unknown_guid_is_dropped() {
        let mut world = world_with_player(AuditState::Waiting);
        world.init_resource::<GuidIndex>();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        let avatar = wounded(&mut world, player, Guid::new(UID, 1));
        world
            .entity_mut(avatar)
            .insert(Avatar { avatar_id: AvatarId(10000007) });
        let weapon = wounded(&mut world, player, Guid::new(UID, 2));
        let heal_of = |guid| HealAvatar { avatar: guid, amount: HealAmount::Flat(100.0) };

        heal_avatar(&mut world, heal_of(Guid::new(UID, 2)));
        heal_avatar(&mut world, heal_of(Guid::new(UID, 3)));
        assert_eq!(cur_hp(&world, weapon), 500.0);
        assert_eq!(cur_hp(&world, avatar), 500.0);

        heal_avatar(&mut world, heal_of(Guid::new(UID, 1)));
        assert_eq!(cur_hp(&world, avatar), 600.0);
    }

    /// `None` when the stock registry runs `I` through exactly one executor.
    fn without_one_executor<I: Intent>() -> Option<&'static str> {
        fn second<I: Intent>(r: &mut Registrar) {
            r.on_intent::<I>(|_, _| {});
        }

        let probe = Plugin {
            name: "second-executor",
            api: PLUGIN_API,
            build: second::<I>,
        };

        let name = type_name::<I>();
        let built = crate::GameBuilder::stock().add(probe).assemble();
        match built {
            Err(BuildError::Registry(RegistryError::DuplicateExecutor(seen))) if seen == name => {
                None
            }
            _ => Some(name),
        }
    }

    #[test]
    fn every_seam_intent_has_exactly_one_executor() {
        use open_shen_feature_mail::intent as mail;
        use open_shen_player_core::intent as core;
        use open_shen_player_quest::intent as quest;

        use super::super::quest::exec::ClearDynamicSaves;

        let checks: &[fn() -> Option<&'static str>] = &[
            without_one_executor::<core::TransferPlayer>,
            without_one_executor::<core::HealAvatar>,
            without_one_executor::<core::AddAvatarEnergy>,
            without_one_executor::<core::ReviveAvatar>,
            without_one_executor::<core::AddServerBuff>,
            without_one_executor::<core::DelServerBuff>,
            without_one_executor::<core::UseGainedItem>,
            without_one_executor::<core::RequestSave>,
            without_one_executor::<core::SubmitAudit>,
            without_one_executor::<core::SubmitRenameAudit>,
            without_one_executor::<core::SendMail>,
            without_one_executor::<core::SendKeyedMail>,
            without_one_executor::<core::SendOverflowMail>,
            without_one_executor::<core::EnterDungeon>,
            without_one_executor::<quest::RegisterQuestSceneRange>,
            without_one_executor::<quest::UnregisterQuestSceneRange>,
            without_one_executor::<quest::RefreshGroupSuite>,
            without_one_executor::<quest::RegisterDynamicGroup>,
            without_one_executor::<quest::UnregisterDynamicGroup>,
            without_one_executor::<quest::RefreshWorldQuestFlowSuite>,
            without_one_executor::<quest::RefreshGroupMonster>,
            without_one_executor::<quest::CreatePatternGroup>,
            without_one_executor::<quest::RemovePatternGroup>,
            without_one_executor::<quest::NotifyGroupLua>,
            without_one_executor::<quest::SetSceneTag>,
            without_one_executor::<quest::ReloadTerrain>,
            without_one_executor::<quest::ChangeLevelTag>,
            without_one_executor::<quest::SetWeatherArea>,
            without_one_executor::<quest::SetClimateArea>,
            without_one_executor::<quest::LockWeather>,
            without_one_executor::<quest::LockGameTime>,
            without_one_executor::<quest::SetGameTime>,
            without_one_executor::<quest::RegisterDailyTaskGroups>,
            without_one_executor::<quest::UnregisterDailyTaskGroups>,
            without_one_executor::<quest::FillCurAvatarEnergy>,
            without_one_executor::<quest::ChangeAvatarElement>,
            without_one_executor::<quest::ReviveTeam>,
            without_one_executor::<quest::TransferToScenePoint>,
            without_one_executor::<quest::SetGadgetTalkState>,
            without_one_executor::<ClearDynamicSaves>,
            without_one_executor::<open_shen_world_ability::UseItemFromAbility>,
            without_one_executor::<mail::FetchMailbox>,
            without_one_executor::<mail::UpdateMails>,
            without_one_executor::<mail::ClaimMails>,
            #[cfg(feature = "feature-activity")]
            without_one_executor::<quest::SetActivityCondState>,
            #[cfg(feature = "feature-exploration")]
            without_one_executor::<open_shen_feature_exploration::events::CityActionRequested>,
            #[cfg(feature = "feature-exploration")]
            without_one_executor::<open_shen_feature_exploration::events::NotifyOfferingGroup>,
            #[cfg(feature = "feature-exploration")]
            without_one_executor::<open_shen_feature_exploration::events::NotifyTransPointGroup>,
            #[cfg(feature = "feature-exploration")]
            without_one_executor::<open_shen_feature_exploration::events::groups::GroupRequest>,
            #[cfg(feature = "feature-gacha")]
            without_one_executor::<open_shen_feature_gacha::AppendGachaRecords>,
            #[cfg(feature = "feature-gacha")]
            without_one_executor::<open_shen_feature_gacha::IssueAuthkey>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::CreateDuel>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::ForwardDuelInit>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::AskDuel>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::ForwardDuelOperation>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::GiveUpDuel>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::BackToDuel>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::LeaveDungeon>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::RefreshTavernCats>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::BroadcastTavernNpcs>,
            #[cfg(feature = "feature-gcg")]
            without_one_executor::<open_shen_feature_gcg::intent::BroadcastTavernInfo>,
            #[cfg(feature = "feature-social")]
            without_one_executor::<open_shen_feature_social::chat::contact::ContactMessage>,
            #[cfg(feature = "feature-tower")]
            without_one_executor::<open_shen_feature_tower::progress::SelectTowerBuff>,
            #[cfg(feature = "feature-tower")]
            without_one_executor::<open_shen_feature_tower::progress::SurrenderTowerLevel>,
            #[cfg(feature = "feature-social")]
            without_one_executor::<open_shen_feature_social::call::SocialCall>,
        ];
        let missing: Vec<_> = checks.iter().filter_map(|check| check()).collect();
        assert!(missing.is_empty(), "not exactly one executor: {missing:?}");
    }

    const BERRY: ItemId = ItemId(100_084);

    /// `UID` holding `held` of `BERRY`, a material.
    fn world_holding(held: u32) -> (World, Entity) {
        let berry = MaterialRow {
            id: BERRY,
            item_type: ItemType::Material,
            stack_limit: 9999,
            ..MaterialRow::default()
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![berry]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_weapon(WeaponTables::default());
        let mut world = world_with_player(AuditState::Waiting);
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(BagLimits::default());
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        let berries = [ItemCount { item: BERRY, count: held }];
        grant(
            &mut world,
            player,
            &berries,
            ActionReason::new(ActionReasonType::GM),
        );

        (world, player)
    }

    fn use_berries(world: &mut World, count: u32) {
        let intent = UseItemFromAbility { uid: UID, item: BERRY, count };
        use_item_from_ability(world, intent);
    }

    #[test]
    fn an_ability_item_use_takes_its_count_but_never_more_than_the_bag_holds() {
        let (mut world, player) = world_holding(5);

        use_berries(&mut world, 2);
        assert_eq!(count(&world, player, BERRY), 3);

        use_berries(&mut world, 10);
        assert_eq!(count(&world, player, BERRY), 0);

        use_berries(&mut world, 1);
        assert_eq!(count(&world, player, BERRY), 0);
    }

    #[test]
    fn an_audit_for_a_player_outside_this_world_is_dropped() {
        let world = world_with_player(AuditState::Waiting);
        assert_eq!(audit_request(&world, intent(Uid(20)), &callout()), None);
    }
}
