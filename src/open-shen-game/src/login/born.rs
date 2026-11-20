//! The born screen: `SetPlayerBornDataReq`, its nickname audit, then the delayed scene entry.

use open_shen_ecs::prelude::{
    Component, Entity, HandlerCtx, Outbox, PlayerIndex, RegistryRef, Resource, World,
};
use open_shen_player_core::avatar;
use open_shen_player_core::basic::audit::{self, BornAudit};
use open_shen_player_core::basic::born::{check_born_data, set_born_data};
use open_shen_proto::game::{Retcode, SetPlayerBornDataReq, SetPlayerBornDataRsp};
use open_shen_types::{AvatarId, Uid};
use open_shen_world_scene::enter::LoginEnterKind;
use tracing::{debug, warn};

use super::enter::{EnterCall, burst_and_enter, refuse_entry};
use crate::runtime::defer;
use crate::save::{offline, save_now};
use crate::seam::audit::{AuditCallout, born_action};

/// Runtime only: a player with no avatar, between `DoSetPlayerBornDataNotify` and its born data.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AwaitingBornData;

/// Aether, the boy traveler; obtain gives him his skill depot as the born screen's pick does.
pub const AUTO_BORN_AVATAR: AvatarId = AvatarId(10000005);

/// Passes the born nickname checks; the player can rename in game.
pub const AUTO_BORN_NICKNAME: &str = "Traveler";

/// `[game.debug] auto_born`: the avatar a login with none is born as, skipping the born screen.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoBorn(pub Option<AvatarId>);

/// What the handler checked, carried across the audit's round trip.
struct BornRequest {
    ctx: HandlerCtx,
    avatar_id: AvatarId,
    nickname: String,
}

/// A notify, not a request: the audit may answer after the handler has returned.
pub(crate) fn on_set_born_data(world: &mut World, ctx: &HandlerCtx, req: SetPlayerBornDataReq) {
    let player = ctx.player;
    if world.get::<AwaitingBornData>(player).is_none() && avatar::count(world, player) == 0 {
        return answer(world, ctx, Retcode::FAIL);
    }
    let born = BornRequest {
        ctx: *ctx,
        avatar_id: AvatarId(req.avatar_id),
        nickname: req.nick_name,
    };
    if let Err(retcode) = check_born_data(world, player, born.avatar_id, &born.nickname) {
        return answer(world, ctx, retcode);
    }
    match audit::born_audit(world, player, &born.nickname) {
        Some(audit) => audit_then_finish(world, born, audit),
        None => finish(world, born, Ok(())),
    }
}

/// The `POST` runs off the world task; its verdict comes back through `WorldHandle::run`.
fn audit_then_finish(world: &mut World, born: BornRequest, audit: BornAudit) {
    let callout = world
        .get_resource::<AuditCallout>()
        .cloned()
        .unwrap_or_default();
    defer(world, move |cx| {
        let uid = born.ctx.uid;
        let env = cx.env();
        let (Some(online), Some(here)) = (env.login.locator.get(uid), env.directory.get(cx.key()))
        else {
            debug!("born audit for {uid}, who went offline, dropped");
            return;
        };
        let region = env.broker.scope().as_str().to_owned();
        let http = env.http.clone();
        env.audits.spawn(async move {
            let action = born_action(&http, &callout, &audit, online.account, &region).await;
            let verdict = audit::born_verdict(action);
            if here
                .run(move |cx| finish(cx.world, born, verdict))
                .await
                .is_err()
            {
                debug!("born audit for {uid} answered after its world stopped");
            }
        });
    });
}

/// The player may have left while the audit ran; `set_born_data` runs the checks again.
fn finish(world: &mut World, born: BornRequest, verdict: Result<(), Retcode>) {
    let uid = born.ctx.uid;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("born data of {uid}, who left this world, dropped");
        return;
    };
    let ctx = HandlerCtx { player, ..born.ctx };
    let set = verdict.and_then(|()| born_as(world, player, uid, born.avatar_id, &born.nickname));
    if let Err(retcode) = set {
        return answer(world, &ctx, retcode);
    }
    let registry = world.resource::<RegistryRef>().0.clone();
    if let Err(retcode) = burst_and_enter(
        world,
        &registry,
        player,
        None,
        EnterCall::Login(LoginEnterKind::Fresh),
    ) {
        refuse_entry(world, uid, retcode);
        return answer(world, &ctx, Retcode(retcode.0));
    }
    answer(world, &ctx, Retcode::SUCC);
    defer(world, move |cx| offline::resume(cx, uid));
}

/// False leaves the born screen to the caller: `AutoBorn` unset, or the born refused.
pub(super) fn auto_born(world: &mut World, player: Entity, uid: Uid) -> bool {
    let Some(avatar_id) = world.get_resource::<AutoBorn>().and_then(|auto| auto.0) else {
        return false;
    };

    match born_as(world, player, uid, avatar_id, AUTO_BORN_NICKNAME) {
        Ok(()) => true,
        Err(retcode) => {
            warn!(
                "auto born of {uid} as {} refused ({retcode:?})",
                avatar_id.0
            );
            false
        }
    }
}

/// Everything a born does before its burst, for the handler and `auto_born` alike.
fn born_as(
    world: &mut World,
    player: Entity,
    uid: Uid,
    avatar_id: AvatarId,
    nickname: &str,
) -> Result<(), Retcode> {
    set_born_data(world, player, avatar_id, nickname)?;
    world.entity_mut(player).remove::<AwaitingBornData>();
    defer(world, move |cx| save_now(cx, uid));
    Ok(())
}

fn answer(world: &mut World, ctx: &HandlerCtx, retcode: Retcode) {
    let rsp = SetPlayerBornDataRsp {
        retcode: retcode.0,
        ..SetPlayerBornDataRsp::default()
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use open_shen_player_core::basic::profile::Profile;
    use open_shen_player_core::basic::props::PlayerProp;
    use open_shen_player_core::basic::resin::OPEN_STATE_RESIN;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
    use open_shen_transport::proto::{PlayerPresence, SavePlayerRsp, SaveResult};
    use open_shen_types::{CloseReason, Uid};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::preset::WorldPreset;
    use crate::runtime::testing::{Harness, fixture_pack, scene_three_preset, unlaid_preset};

    pub(crate) const UID: u32 = 10001;
    /// The fixture pack's one hero entity.
    pub(crate) const HERO: u32 = 10000901;
    /// The hero's `initialWeapon` in the fixture pack, its one weapon row.
    pub(crate) const HERO_WEAPON: u32 = 11901;

    pub(crate) async fn stock_harness(extra: &str) -> Harness {
        stock_harness_on(scene_three_preset(extra)).await
    }

    pub(crate) async fn stock_harness_on(preset: WorldPreset) -> Harness {
        stock_harness_with(fixture_pack(), preset).await
    }

    async fn stock_harness_with(pack: ResourcePack, preset: WorldPreset) -> Harness {
        let built = crate::GameBuilder::stock().assemble().unwrap();
        let (registry, offline_ops) = (built.registry, built.offline_ops);
        let login_save = LoginSaveConfig::default();
        Harness::start(registry, login_save, pack, preset, offline_ops).await
    }

    /// Writes every save until the player is offline; the last blob and version stored.
    pub(crate) async fn saved_offline(harness: &mut Harness) -> (Vec<u8>, u32) {
        let mut last = None;
        loop {
            tokio::select! {
                request = harness.dbgate.next_save() => {
                    let saved = (request.message.blob.clone(), request.message.data_version);
                    let reply = SavePlayerRsp {
                        retcode: Retcode::SUCC.0,
                        result: SaveResult::WRITTEN,
                        stored_data_version: saved.1,
                        ..SavePlayerRsp::default()
                    };
                    request.reply(&reply).await.unwrap();
                    last = Some(saved);
                }
                status = harness.node.next_status() => {
                    if status.presence == PlayerPresence::OFFLINE {
                        return last.expect("a player goes offline only once saved");
                    }
                }
            }
        }
    }

    /// A new player's login on session 7, up to its response.
    pub(crate) async fn to_the_born_screen(harness: &mut Harness) -> Vec<MessageKind> {
        harness.start_login(7, UID);
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        let (kinds, _, _) = harness
            .gate
            .kinds_until(7, MessageKind::PlayerLoginRsp)
            .await;
        kinds
    }

    /// Sends the born data at `seq`; what came back, up to the response's retcode and seq.
    pub(crate) async fn set_born(
        harness: &mut Harness,
        avatar_id: u32,
        seq: u32,
    ) -> (Vec<MessageKind>, i32, u32) {
        let req = SetPlayerBornDataReq {
            avatar_id,
            nick_name: "Traveler".to_owned(),
            ..SetPlayerBornDataReq::default()
        };
        harness.gate.send_packet(7, req.into(), seq);
        let last = MessageKind::SetPlayerBornDataRsp;
        let (kinds, rsp, seq) = harness.gate.kinds_until(7, last).await;
        let Packet::SetPlayerBornDataRsp(rsp) = rsp else {
            unreachable!("kinds_until stops at the response");
        };
        (kinds, rsp.retcode, seq)
    }

    pub(crate) async fn born_in(harness: &mut Harness) {
        to_the_born_screen(harness).await;
        let (_, retcode, _) = set_born(harness, HERO, 2).await;
        assert_eq!(retcode, Retcode::SUCC.0);
    }

    async fn avatars(harness: &Harness) -> usize {
        harness
            .world(UID)
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                avatar::count(cx.world, player)
            })
            .await
            .unwrap()
    }

    fn position(kinds: &[MessageKind], kind: MessageKind) -> usize {
        kinds
            .iter()
            .position(|sent| *sent == kind)
            .unwrap_or_else(|| panic!("no {kind:?} in {kinds:?}"))
    }

    #[tokio::test(start_paused = true)]
    async fn born_data_sends_the_burst_and_the_scene_entry_before_its_response() {
        let mut harness = stock_harness("").await;
        to_the_born_screen(&mut harness).await;
        let (kinds, retcode, seq) = set_born(&mut harness, HERO, 2).await;
        assert_eq!((retcode, seq), (Retcode::SUCC.0, 2));
        let order = [
            MessageKind::PlayerNicknameNotify,
            MessageKind::PlayerDataNotify,
            MessageKind::AvatarDataNotify,
            MessageKind::PlayerEnterSceneNotify,
            MessageKind::SetPlayerBornDataRsp,
        ];
        let at: Vec<usize> = order.iter().map(|kind| position(&kinds, *kind)).collect();
        assert!(at.is_sorted(), "{kinds:?}");
        assert_eq!(avatars(&harness).await, 1);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn born_data_with_a_non_traveler_avatar_is_refused() {
        let mut harness = stock_harness("").await;
        to_the_born_screen(&mut harness).await;
        let (kinds, retcode, _) = set_born(&mut harness, 10000002, 2).await;
        assert_eq!(retcode, Retcode::AVATAR_ID_ERROR.0);
        assert_eq!(kinds, [MessageKind::SetPlayerBornDataRsp]);
        assert_eq!(avatars(&harness).await, 0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn born_data_twice_is_refused_the_second_time() {
        let mut harness = stock_harness("").await;
        born_in(&mut harness).await;
        // world-combat's first recalc sends the new avatar's full props after the response.
        let last = MessageKind::AvatarFightPropNotify;
        harness.gate.kinds_until(7, last).await;
        let (kinds, retcode, seq) = set_born(&mut harness, HERO, 3).await;
        assert_eq!((retcode, seq), (Retcode::REPEAT_SET_PLAYER_BORN_DATA.0, 3));
        assert_eq!(kinds, [MessageKind::SetPlayerBornDataRsp]);
        assert_eq!(avatars(&harness).await, 1);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn born_data_that_cannot_enter_the_scene_is_answered_then_kicked() {
        let mut harness = stock_harness_on(unlaid_preset()).await;
        to_the_born_screen(&mut harness).await;
        let (kinds, retcode, _) = set_born(&mut harness, HERO, 2).await;
        assert_eq!(retcode, Retcode::NOT_FOUND_CONFIG.0);
        assert!(!kinds.contains(&MessageKind::PlayerEnterSceneNotify));
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn offline_ops_resumed_on_the_born_screen_wait_for_the_burst() {
        use crate::save::offline::OfflineOpKind;
        use crate::save::offline::tests::{answer_park, grant_of, grant_op, row, state};
        let mut harness = stock_harness("").await;
        let mut charge_back = row(1, &grant_op(1, 0));
        charge_back.kind = OfflineOpKind::ChargeBack as u32;
        let sword = row(2, &grant_of(open_shen_types::ItemId(HERO_WEAPON), 1, 0));
        harness.dbgate.queue_offline_ops(&[charge_back, sword]);
        to_the_born_screen(&mut harness).await;
        answer_park(&mut harness, open_shen_types::Retcode::SUCC).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(state(&harness).await.1.0, 1);
        let (kinds, retcode, _) = set_born(&mut harness, HERO, 2).await;
        assert_eq!(retcode, Retcode::SUCC.0);
        // The born data's own weapon only; the queued one follows the response.
        let changes = MessageKind::StoreItemChangeNotify;
        let before = kinds.iter().filter(|kind| **kind == changes).count();
        assert_eq!(before, 1, "{kinds:?}");
        harness.gate.kinds_until(7, changes).await;
        assert_eq!(state(&harness).await.1.0, 2);
        harness.shutdown().await;
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    /// The fixture pack with the resin open state added as the 7.2 row has it, open by default.
    fn pack_with_the_resin_state() -> ResourcePack {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
        );
        let root = std::env::temp_dir().join(format!("open-shen-game-born-{}", std::process::id()));
        copy_dir(Path::new(fixture), &root);

        let states_path = root.join("ExcelBinOutput/OpenStateConfigData.json");
        let mut states: serde_json::Value =
            serde_json::from_slice(&fs::read(&states_path).unwrap()).unwrap();
        let resin = serde_json::json!({ "id": OPEN_STATE_RESIN.0, "defaultState": true });
        states.as_array_mut().unwrap().push(resin);
        fs::write(&states_path, states.to_string()).unwrap();

        let config = ResourcesConfig { path: root.clone() };
        let pack = ResourcePack::load_from(&PackDir::open(&config).unwrap(), &Area::ALL).unwrap();
        fs::remove_dir_all(&root).unwrap();
        pack
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_account_s_resin_gift_rides_in_the_born_burst() {
        let mut harness =
            stock_harness_with(pack_with_the_resin_state(), scene_three_preset("")).await;
        to_the_born_screen(&mut harness).await;
        let req = SetPlayerBornDataReq {
            avatar_id: HERO,
            nick_name: "Traveler".to_owned(),
            ..SetPlayerBornDataReq::default()
        };
        harness.gate.send_packet(7, req.into(), 2);
        let last = MessageKind::SetPlayerBornDataRsp;
        let packets = harness.gate.packets_until(7, last).await;

        let kinds: Vec<MessageKind> = packets.iter().map(Packet::kind).collect();
        let data_at = position(&kinds, MessageKind::PlayerDataNotify);
        for early in [
            MessageKind::ItemAddHintNotify,
            MessageKind::PlayerPropNotify,
            MessageKind::ResinChangeNotify,
        ] {
            assert!(!kinds[..data_at].contains(&early), "{kinds:?}");
        }
        let Packet::PlayerDataNotify(data) = &packets[data_at] else {
            unreachable!("found by its kind");
        };
        let resin = &data.prop_map[&PlayerProp::Resin.id()];
        assert_eq!(resin.val, 200);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn auto_born_enters_a_new_player_without_the_born_screen() {
        let preset = scene_three_preset("").with_auto_born(AvatarId(HERO));
        let mut harness = stock_harness_on(preset).await;
        let kinds = to_the_born_screen(&mut harness).await;

        assert!(
            !kinds.contains(&MessageKind::DoSetPlayerBornDataNotify),
            "{kinds:?}"
        );
        let order = [
            MessageKind::PlayerNicknameNotify,
            MessageKind::PlayerDataNotify,
            MessageKind::AvatarDataNotify,
            MessageKind::PlayerEnterSceneNotify,
            MessageKind::PlayerLoginRsp,
        ];
        let at: Vec<usize> = order.iter().map(|kind| position(&kinds, *kind)).collect();
        assert!(at.is_sorted(), "{kinds:?}");

        assert_eq!(avatars(&harness).await, 1);
        assert_eq!(nickname(&harness).await, AUTO_BORN_NICKNAME);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_auto_born_the_pack_refuses_falls_back_to_the_born_screen() {
        let mut harness = stock_harness("[debug]\nauto_born = true\n").await;
        let kinds = to_the_born_screen(&mut harness).await;

        assert!(
            kinds.contains(&MessageKind::DoSetPlayerBornDataNotify),
            "{kinds:?}"
        );
        assert!(
            !kinds.contains(&MessageKind::PlayerEnterSceneNotify),
            "{kinds:?}"
        );
        assert_eq!(avatars(&harness).await, 0);

        let (_, retcode, _) = set_born(&mut harness, HERO, 2).await;
        assert_eq!(retcode, Retcode::SUCC.0);
        harness.shutdown().await;
    }

    async fn nickname(harness: &Harness) -> String {
        harness
            .world(UID)
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                cx.world.get::<Profile>(player).unwrap().nickname.clone()
            })
            .await
            .unwrap()
    }

    /// Answers one audit `POST` with `action` once `release` fires; `received` fires on the read.
    async fn held_audit(action: u32) -> (String, oneshot::Receiver<()>, oneshot::Sender<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/audit", listener.local_addr().unwrap());
        let (received_tx, received) = oneshot::channel();
        let (release, release_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            let _ = socket.read(&mut buffer).await;
            let _ = received_tx.send(());
            let _ = release_rx.await;
            let body = format!("{{\"action\":{action}}}");
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        (url, received, release)
    }

    fn audit_section(url: &str) -> String {
        format!("[audit]\nurl = \"{url}\"\n")
    }

    // Real time: a paused clock would run the audit timeout out while the socket waits.
    #[tokio::test]
    async fn an_audited_nickname_is_answered_after_the_audit_returns() {
        let (url, received, release) = held_audit(0).await;
        let mut harness = stock_harness(&audit_section(&url)).await;
        to_the_born_screen(&mut harness).await;
        let req = SetPlayerBornDataReq {
            avatar_id: HERO,
            nick_name: "Traveler".to_owned(),
            ..SetPlayerBornDataReq::default()
        };
        harness.gate.send_packet(7, req.into(), 2);
        received.await.unwrap();
        let last = MessageKind::SetPlayerBornDataRsp;
        let early = harness.gate.kinds_until(7, last);
        let early = tokio::time::timeout(Duration::from_millis(200), early);
        assert!(early.await.is_err(), "no response while the audit runs");
        release.send(()).unwrap();
        let (kinds, rsp, seq) = harness.gate.kinds_until(7, last).await;
        let Packet::SetPlayerBornDataRsp(rsp) = rsp else {
            unreachable!("kinds_until stops at the response");
        };
        assert_eq!((rsp.retcode, seq), (Retcode::SUCC.0, 2));
        assert!(kinds.contains(&MessageKind::PlayerEnterSceneNotify));
        assert_eq!(avatars(&harness).await, 1);
        harness.shutdown().await;
    }

    #[tokio::test]
    async fn a_refused_audit_answers_its_retcode_and_grants_no_avatar() {
        let (url, _received, release) = held_audit(2).await;
        release.send(()).unwrap();
        let mut harness = stock_harness(&audit_section(&url)).await;
        to_the_born_screen(&mut harness).await;
        let (kinds, retcode, _) = set_born(&mut harness, HERO, 2).await;
        assert_eq!(retcode, Retcode::NICKNAME_WORD_ILLEGAL.0);
        assert_eq!(kinds, [MessageKind::SetPlayerBornDataRsp]);
        assert_eq!(avatars(&harness).await, 0);
        harness.shutdown().await;
    }
}
