use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MpSettingType;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, ItemId, UnixMillis};
use tracing::warn;

use super::ChatBlock;
use super::daily::DailyReset;
use super::guid::GuidSeq;
use super::level::LevelRewardsTaken;
use super::open_state::{OpenStateId, OpenStates};
use super::profile::audit::{AuditState, ContentAudit, ContentAudits};
use super::profile::birthday::{BirthdayBenefit, LoginOnBirthday};
use super::profile::frame::ProfileFrameId;
use super::profile::{Birthday, HeadImage, Profile, ProfilePictureId};
use super::props::{PlayerProp, PlayerProps, PropOwner, StaminaRules};
use super::red_point::SeenRedPoints;
use super::resin::ResinRecord;
use super::time::{LoginTimes, Registration, TickPivot};
use crate::proto::{BasicCompBin, ContentAuditBin, ProfileBin, ResinRecordBin};

pub const BASIC: PersistEntry = PersistEntry {
    tag: "player-core/basic",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

/// First login values besides stamina: diving on, co-op entry after apply.
const FIRST_LOGIN_PROPS: [(PlayerProp, i64); 3] = [
    (PlayerProp::PlayerLevel, 1),
    (PlayerProp::IsDiveable, 1),
    (
        PlayerProp::MpSettingType,
        MpSettingType::ENTER_AFTER_APPLY.0 as i64,
    ),
];

/// The clock is left out: it moves every tick.
fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<Profile>(cx)
        || changed_on_root::<ContentAudits>(cx)
        || changed_on_root::<PlayerProps>(cx)
        || changed_on_root::<OpenStates>(cx)
        || changed_on_root::<ResinRecord>(cx)
        || changed_on_root::<DailyReset>(cx)
        || changed_on_root::<Registration>(cx)
        || changed_on_root::<GuidSeq>(cx)
        || changed_on_root::<LevelRewardsTaken>(cx)
        || changed_on_root::<TickPivot>(cx)
        || changed_on_root::<LoginTimes>(cx)
        || changed_on_root::<BirthdayBenefit>(cx)
        || changed_on_root::<LoginOnBirthday>(cx)
        || changed_on_root::<ChatBlock>(cx)
        || changed_on_root::<SeenRedPoints>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    to_bin(cx.root()).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let first_login = bytes.is_empty();
    let bin = BasicCompBin::decode(bytes)?;
    let now = world.resource::<WallClock>().now();
    let mut props = props_from_bin(&bin.props);
    if first_login {
        let stamina = *world.resource::<StaminaRules>();
        props.insert(PlayerProp::MaxStamina, i64::from(stamina.base.0));
        props.insert(PlayerProp::MaxDiveStamina, i64::from(stamina.dive.0));
        props.insert(PlayerProp::CurPersistDiveStamina, i64::from(stamina.dive.0));
        props.extend(FIRST_LOGIN_PROPS);
    }

    // Starts at 1; older saves lack it and the client then refuses every teleport.
    props.entry(PlayerProp::IsTransferable).or_insert(1);

    // Saves from before the TPS props were numbered lack both.
    let tps = i64::from(world.resource::<StaminaRules>().tps.0);
    props.entry(PlayerProp::MaxTpsStamina).or_insert(tps);
    props.entry(PlayerProp::CurPersistTpsStamina).or_insert(tps);

    world.entity_mut(root).insert((
        profile_from_bin(bin.profile.unwrap_or_default()),
        ContentAudits {
            nickname: audit_from_bin(bin.nickname_audit.unwrap_or_default()),
            signature: audit_from_bin(bin.signature_audit.unwrap_or_default()),
            month: bin.audit_month,
        },
        PlayerProps(props),
        OpenStates(
            bin.open_states
                .iter()
                .map(|(id, value)| (OpenStateId(*id), *value))
                .collect(),
        ),
        resin_from_bin(bin.resin.unwrap_or_default()),
        DailyReset {
            last_boundary: UnixMillis(bin.last_daily_boundary_ms),
        },
        Registration { at: UnixMillis(bin.register_time_ms) },
        PausableClock::new(bin.player_time_ms, now),
        GuidSeq(bin.guid_seq),
        LevelRewardsTaken(bin.reward_taken_levels.iter().copied().collect()),
        TickPivot {
            client_secs: bin.tick_pivot_client_secs,
            unix_secs: bin.tick_pivot_unix_secs,
            total_tick_secs: bin.client_total_tick_secs,
        },
        LoginTimes {
            last: UnixMillis(bin.last_login_time_ms),
            cur: UnixMillis(bin.cur_login_time_ms),
        },
        BirthdayBenefit { last_year: bin.birthday_benefit_year },
        ChatBlock { end_secs: bin.chat_block_end_time },
        SeenRedPoints {
            words: bin.seen_red_point_words,
            version: bin.seen_red_point_version,
        },
    ));
    // Saves from before the mark: the birthday mail only goes out on a birthday login.
    if bin.login_on_birthday || bin.birthday_benefit_year > 0 {
        world.entity_mut(root).insert(LoginOnBirthday);
    }

    Ok(())
}

fn to_bin(root: EntityRef) -> BasicCompBin {
    let audits = root.get::<ContentAudits>().cloned().unwrap_or_default();
    let pivot = root.get::<TickPivot>().copied().unwrap_or_default();
    let logins = root.get::<LoginTimes>().copied().unwrap_or_default();
    let seen = root.get::<SeenRedPoints>().cloned().unwrap_or_default();

    BasicCompBin {
        profile: root.get::<Profile>().map(profile_to_bin),
        props: root
            .get::<PlayerProps>()
            .map(|props| {
                props
                    .iter()
                    .map(|(prop, value)| (prop.id(), value))
                    .collect()
            })
            .unwrap_or_default(),
        open_states: root
            .get::<OpenStates>()
            .map(|states| states.iter().map(|(id, value)| (id.0, value)).collect())
            .unwrap_or_default(),
        resin: root.get::<ResinRecord>().map(resin_to_bin),
        last_daily_boundary_ms: root
            .get::<DailyReset>()
            .map_or(0, |reset| reset.last_boundary.0),
        player_time_ms: root.get::<PausableClock>().map_or(0, PausableClock::now_ms),
        guid_seq: root.get::<GuidSeq>().map_or(0, |seq| seq.0),
        reward_taken_levels: root
            .get::<LevelRewardsTaken>()
            .map(|taken| taken.0.iter().copied().collect())
            .unwrap_or_default(),
        register_time_ms: root
            .get::<Registration>()
            .map_or(0, |registration| registration.at.0),
        nickname_audit: Some(audit_to_bin(&audits.nickname)),
        signature_audit: Some(audit_to_bin(&audits.signature)),
        audit_month: audits.month,
        tick_pivot_client_secs: pivot.client_secs,
        tick_pivot_unix_secs: pivot.unix_secs,
        client_total_tick_secs: pivot.total_tick_secs,
        last_login_time_ms: logins.last.0,
        cur_login_time_ms: logins.cur.0,
        birthday_benefit_year: root
            .get::<BirthdayBenefit>()
            .map_or(0, |benefit| benefit.last_year),
        login_on_birthday: root.get::<LoginOnBirthday>().is_some(),
        chat_block_end_time: root.get::<ChatBlock>().map_or(0, |block| block.end_secs),
        seen_red_point_words: seen.words,
        seen_red_point_version: seen.version,
        ..Default::default()
    }
}

fn props_from_bin(saved: &BTreeMap<u32, i64>) -> BTreeMap<PlayerProp, i64> {
    let mut props = BTreeMap::new();
    for (id, value) in saved {
        match PlayerProp::from_id(*id) {
            Some(prop) if matches!(prop.owner(), PropOwner::Basic | PropOwner::Feature) => {
                props.insert(prop, *value);
            }
            _ => warn!("dropped saved prop {id}, which player-core does not store"),
        }
    }

    props
}

fn profile_to_bin(profile: &Profile) -> ProfileBin {
    ProfileBin {
        nickname: profile.nickname.clone(),
        signature: profile.signature.clone(),
        head_avatar_id: profile.head_image.avatar_id.0,
        head_costume_id: profile.head_image.costume_id,
        head_picture_id: profile.head_image.picture.0,
        head_frame_id: profile.head_frame.0,
        name_card_id: profile.name_card.0,
        birthday_month: profile.birthday.map_or(0, Birthday::month),
        birthday_day: profile.birthday.map_or(0, Birthday::day),
        name_cards: profile.name_cards.iter().map(|card| card.0).collect(),
        pictures: profile.pictures.iter().map(|picture| picture.0).collect(),
        ..Default::default()
    }
}

fn profile_from_bin(bin: ProfileBin) -> Profile {
    Profile {
        nickname: bin.nickname,
        signature: bin.signature,
        head_image: HeadImage {
            avatar_id: AvatarId(bin.head_avatar_id),
            costume_id: bin.head_costume_id,
            picture: ProfilePictureId(bin.head_picture_id),
        },
        head_frame: ProfileFrameId(bin.head_frame_id),
        name_card: ItemId(bin.name_card_id),
        birthday: Birthday::new(bin.birthday_month, bin.birthday_day).ok(),
        name_cards: bin.name_cards.into_iter().map(ItemId).collect(),
        pictures: bin.pictures.into_iter().map(ProfilePictureId).collect(),
    }
}

fn audit_to_bin(audit: &ContentAudit) -> ContentAuditBin {
    ContentAuditBin {
        content: audit.content.clone(),
        submit_time_ms: audit.submit_time.0,
        submit_count: audit.submit_count,
        state: audit.state.number(),
        ..Default::default()
    }
}

fn audit_from_bin(bin: ContentAuditBin) -> ContentAudit {
    ContentAudit {
        content: bin.content,
        submit_time: UnixMillis(bin.submit_time_ms),
        submit_count: bin.submit_count,
        state: AuditState::from_number(bin.state),
    }
}

fn resin_to_bin(record: &ResinRecord) -> ResinRecordBin {
    ResinRecordBin {
        next_add_ms: record.next_add_at.map_or(0, |at| at.0),
        bought_today: record.bought_today,
        ..Default::default()
    }
}

fn resin_from_bin(bin: ResinRecordBin) -> ResinRecord {
    ResinRecord {
        next_add_at: (bin.next_add_ms != 0).then_some(UnixMillis(bin.next_add_ms)),
        bought_today: bin.bought_today,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use super::*;
    use crate::basic::props::set_prop;
    use crate::basic::resin::OPEN_STATE_RESIN;
    use crate::basic::testing::{Harness, NOW};

    #[test]
    fn basic_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = [
            b"\x0a\x08\x0a\x06Aether".as_slice(),
            b"\x12\x05\x08\x9d\x4e\x10\x05",
            b"\x29\x00\x00\x00\x00\x00\x00\x00\x01",
            b"\x40\x07",
            b"\x4a\x02\x05\x0a",
            b"\x70\x83\xbe\x01",
            b"\x79\x00\x00\x00\x00\x00\x00\xf8\x3f",
            b"\x89\x01\x00\x00\x00\x00\x00\x00\x14\x40",
        ]
        .concat();
        let bin = BasicCompBin::decode(&bytes).unwrap();
        let expected = BasicCompBin {
            profile: Some(ProfileBin {
                nickname: "Aether".to_owned(),
                ..Default::default()
            }),
            props: BTreeMap::from([(10013, 5)]),
            last_daily_boundary_ms: 1 << 56,
            guid_seq: 7,
            reward_taken_levels: vec![5, 10],
            audit_month: 2026 * 12 + 11,
            tick_pivot_client_secs: 1.5,
            client_total_tick_secs: 5.0,
            ..Default::default()
        };

        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn an_empty_blob_loads_first_login_defaults() {
        let harness = Harness::restored(&SaveEnvelope::default(), NOW, false);
        let world = &harness.world;
        let player = harness.player;
        assert_eq!(world.get::<Profile>(player), Some(&Profile::default()));
        let props = world.get::<PlayerProps>(player).unwrap();
        assert_eq!(props.get(PlayerProp::PlayerLevel), 1);
        assert_eq!(props.get(PlayerProp::MaxStamina), 10_000);
        let after_apply = i64::from(MpSettingType::ENTER_AFTER_APPLY.0);
        assert_eq!(props.get(PlayerProp::MpSettingType), after_apply);
        assert_eq!(props.get(PlayerProp::IsTransferable), 1);
        assert_eq!(world.get::<GuidSeq>(player), Some(&GuidSeq(0)));
        assert_eq!(world.get::<PausableClock>(player).unwrap().now_ms(), 0);
        assert_eq!(world.get::<PlayerLevel>(player), Some(&PlayerLevel(1)));
        assert_eq!(world.get::<TickPivot>(player), Some(&TickPivot::default()));
    }

    #[test]
    fn a_basic_save_round_trips_every_field() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let profile = Profile {
            nickname: "Aether".to_owned(),
            signature: "Looking for my sister".to_owned(),
            head_image: HeadImage {
                avatar_id: AvatarId(10000005),
                costume_id: 3,
                picture: ProfilePictureId(4),
            },
            head_frame: ProfileFrameId(100_011),
            name_card: ItemId(210_001),
            birthday: Birthday::new(2, 29).ok(),
            name_cards: BTreeSet::from([ItemId(210_001), ItemId(210_002)]),
            pictures: BTreeSet::from([ProfilePictureId(4)]),
        };

        let pivot = TickPivot {
            client_secs: 1_234.5,
            unix_secs: 1_795_046_370.25,
            total_tick_secs: 1_250.0,
        };

        let audits = ContentAudits {
            nickname: ContentAudit {
                content: "Lumine".to_owned(),
                submit_time: NOW,
                submit_count: 2,
                state: AuditState::Waiting,
            },
            signature: ContentAudit {
                content: "Hi".to_owned(),
                submit_time: NOW,
                submit_count: 1,
                state: AuditState::Failed,
            },
            month: 2026 * 12 + 11,
        };

        let resin = ResinRecord {
            next_add_at: Some(NOW.saturating_add(Duration::from_secs(60))),
            bought_today: 3,
        };

        let logins = LoginTimes {
            last: NOW,
            cur: NOW.saturating_add(Duration::from_secs(90_000)),
        };

        let mut entity = harness.world.entity_mut(player);
        entity.insert((
            profile.clone(),
            audits.clone(),
            OpenStates(BTreeMap::from([
                (OpenStateId(1), 1),
                (OPEN_STATE_RESIN, 1),
                (OpenStateId(48), 2),
            ])),
            resin,
            GuidSeq(41),
            PausableClock::new(12_345, NOW),
            LevelRewardsTaken(BTreeSet::from([5, 10])),
            pivot,
            logins,
            BirthdayBenefit { last_year: 2025 },
            LoginOnBirthday,
            ChatBlock { end_secs: 1_800_000_000 },
        ));
        entity
            .get_mut::<PlayerProps>()
            .unwrap()
            .0
            .insert(PlayerProp::WorldLevel, 3);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let player = restored.player;
        assert_eq!(world.get::<Profile>(player), Some(&profile));
        assert_eq!(world.get::<ContentAudits>(player), Some(&audits));
        assert_eq!(
            world.get::<OpenStates>(player),
            harness.world.get::<OpenStates>(harness.player)
        );
        assert_eq!(world.get::<ResinRecord>(player), Some(&resin));
        assert_eq!(world.get::<GuidSeq>(player), Some(&GuidSeq(41)));
        let taken = LevelRewardsTaken(BTreeSet::from([5, 10]));
        assert_eq!(world.get::<LevelRewardsTaken>(player), Some(&taken));
        assert_eq!(world.get::<PausableClock>(player).unwrap().now_ms(), 12_345);
        assert_eq!(
            world.get::<PlayerProps>(player),
            harness.world.get::<PlayerProps>(harness.player)
        );
        assert_eq!(
            world.get::<Registration>(player),
            harness.world.get::<Registration>(harness.player)
        );
        assert_eq!(
            world.get::<DailyReset>(player),
            harness.world.get::<DailyReset>(harness.player)
        );
        assert_eq!(world.get::<WorldLevel>(player), Some(&WorldLevel(3)));
        assert_eq!(world.get::<TickPivot>(player), Some(&pivot));
        assert_eq!(world.get::<LoginTimes>(player), Some(&logins));
        let benefit = BirthdayBenefit { last_year: 2025 };
        assert_eq!(world.get::<BirthdayBenefit>(player), Some(&benefit));
        assert!(world.get::<LoginOnBirthday>(player).is_some());
        let block = ChatBlock { end_secs: 1_800_000_000 };
        assert_eq!(world.get::<ChatBlock>(player), Some(&block));
    }

    #[test]
    fn a_save_from_before_the_mark_with_a_birthday_mail_loads_marked() {
        let mut harness = Harness::spawned();
        let envelope = harness.snapshot();
        let unmarked = Harness::restored(&envelope, NOW, false);
        assert!(
            unmarked
                .world
                .get::<LoginOnBirthday>(unmarked.player)
                .is_none()
        );

        let player = harness.player;
        let benefit = BirthdayBenefit { last_year: 2025 };
        harness.world.entity_mut(player).insert(benefit);
        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let marked = restored.world.get::<LoginOnBirthday>(restored.player);
        assert!(marked.is_some());
    }

    #[test]
    fn a_save_without_the_transferable_prop_loads_it_open() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut entity = harness.world.entity_mut(player);
        let mut props = entity.get_mut::<PlayerProps>().unwrap();
        props.0.remove(&PlayerProp::IsTransferable);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let props = restored.world.get::<PlayerProps>(restored.player).unwrap();
        assert_eq!(props.get(PlayerProp::IsTransferable), 1);
    }

    #[test]
    fn a_saved_closed_transferable_prop_stays_closed() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::IsTransferable, 0);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let props = restored.world.get::<PlayerProps>(restored.player).unwrap();
        assert_eq!(props.get(PlayerProp::IsTransferable), 0);
    }

    #[test]
    fn a_tick_pivot_moved_alone_reaches_the_next_save() {
        let mut harness = Harness::spawned();
        harness.snapshot();
        let pivot = TickPivot {
            client_secs: 40.0,
            unix_secs: 1_795_046_370.0,
            total_tick_secs: 70.0,
        };

        let player = harness.player;
        harness.world.entity_mut(player).insert(pivot);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(
            restored.world.get::<TickPivot>(restored.player),
            Some(&pivot)
        );
    }
}
