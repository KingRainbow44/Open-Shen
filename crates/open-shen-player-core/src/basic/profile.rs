use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GetAllUnlockNameCardReq, GetAllUnlockNameCardRsp, GetProfilePictureDataReq,
    GetProfilePictureDataRsp, MpSettingType, OnlinePlayerInfo, PlayerNicknameNotify,
    PlayerSignatureNotify, ProfilePicture, Retcode, SetNameCardReq, SetNameCardRsp,
    SetPlayerBirthdayReq, SetPlayerBirthdayRsp, SetPlayerHeadImageReq, SetPlayerHeadImageRsp,
    SetPlayerNameReq, SetPlayerNameRsp, SetPlayerSignatureReq, SetPlayerSignatureRsp,
    UnlockNameCardNotify,
};
use open_shen_resources::{ConstValues, ProfilePictureUnlockType};
use open_shen_types::{AvatarId, ItemId};

use super::audit::{self, AuditKind};
use super::props::{self, PlayerProp};
use crate::event::{PlayerEventKind, ProfileField, emit_player};

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub nickname: String,
    pub signature: String,
    pub head_image: HeadImage,
    pub name_card: ItemId,
    pub birthday: Option<Birthday>,
    pub name_cards: BTreeSet<ItemId>,
    pub pictures: BTreeSet<ProfilePictureId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeadImage {
    pub avatar_id: AvatarId,
    pub costume_id: u32,
    pub picture: ProfilePictureId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Birthday {
    month: u8,
    day: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfilePictureId(pub u32);

/// `CONST_VALUE_NICKNAME_MAX_LENGTH`: characters, then digits.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameLimits {
    pub max_chars: usize,
    pub max_digits: usize,
}

/// `CONST_VALUE_DEFAULT_NAME_CARD_ID`, unlocked and worn at login as official `onLogin` does.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultNameCard(pub ItemId);

/// Grasscutter's limit; the 7.2 data has no constant for it.
const SIGNATURE_MAX_CHARS: usize = 50;
const NICKNAME_MAX_LENGTH: &str = "CONST_VALUE_NICKNAME_MAX_LENGTH";
const DEFAULT_NAME_CARD_ID: &str = "CONST_VALUE_DEFAULT_NAME_CARD_ID";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProfileError {
    #[error("nickname is empty")]
    EmptyName,
    #[error("nickname has {0} characters, over the limit")]
    NameTooLong(usize),
    #[error("nickname has {0} digits, over the limit")]
    NameTooManyDigits(usize),
    #[error("nickname has a control or 4-byte character")]
    NameBadChar,
    #[error("signature has {0} characters, over 50")]
    SignatureTooLong(usize),
    #[error("signature has a control or 4-byte character")]
    SignatureBadChar,
    #[error("birthday {month}/{day} is not a date")]
    BadBirthday { month: u32, day: u32 },
}

impl Default for NameLimits {
    fn default() -> Self {
        Self {
            max_chars: 14,
            max_digits: 6,
        }
    }
}

impl NameLimits {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        Some(Self {
            max_chars: consts.u32_at(NICKNAME_MAX_LENGTH, 0)? as usize,
            max_digits: consts.u32_at(NICKNAME_MAX_LENGTH, 1)? as usize,
        })
    }
}

impl Default for DefaultNameCard {
    fn default() -> Self {
        Self(ItemId(210_001))
    }
}

impl DefaultNameCard {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        consts.u32(DEFAULT_NAME_CARD_ID).map(|id| Self(ItemId(id)))
    }
}

impl Birthday {
    /// Rejects month 0, day 0 and days past the month, with February 29 allowed.
    pub fn new(month: u32, day: u32) -> Result<Self, ProfileError> {
        let days = match month {
            2 => 29,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        };
        if day == 0 || day > days {
            return Err(ProfileError::BadBirthday { month, day });
        }
        Ok(Self {
            month: month as u8,
            day: day as u8,
        })
    }

    pub fn month(self) -> u32 {
        u32::from(self.month)
    }

    pub fn day(self) -> u32 {
        u32::from(self.day)
    }
}

impl ProfileError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::EmptyName => Retcode::NICKNAME_IS_EMPTY,
            Self::NameTooLong(_) | Self::SignatureTooLong(_) => Retcode::NICKNAME_TOO_LONG,
            Self::NameTooManyDigits(_) => Retcode::NICKNAME_TOO_MANY_DIGITS,
            Self::NameBadChar | Self::SignatureBadChar => Retcode::NICKNAME_UTF8_ERROR,
            Self::BadBirthday { .. } => Retcode::BIRTHDAY_FORMAT_ERROR,
        }
    }
}

/// The official `checkNickName` on the trimmed name.
pub fn check_nickname(name: &str, limits: NameLimits) -> Result<(), ProfileError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ProfileError::EmptyName);
    }
    match check_chars(name, limits.max_chars) {
        Err(CharError::Bad) => return Err(ProfileError::NameBadChar),
        Err(CharError::TooMany) => return Err(ProfileError::NameTooLong(name.chars().count())),
        Ok(()) => {}
    }
    let digits = name.chars().filter(char::is_ascii_digit).count();
    if digits > limits.max_digits {
        return Err(ProfileError::NameTooManyDigits(digits));
    }
    Ok(())
}

/// The official `onSetPlayerSignatureReq` check on the trimmed text; empty clears it.
pub fn check_signature(text: &str) -> Result<(), ProfileError> {
    let text = text.trim();
    match check_chars(text, SIGNATURE_MAX_CHARS) {
        Err(CharError::Bad) => Err(ProfileError::SignatureBadChar),
        Err(CharError::TooMany) => Err(ProfileError::SignatureTooLong(text.chars().count())),
        Ok(()) => Ok(()),
    }
}

pub(crate) enum CharError {
    Bad,
    TooMany,
}

/// The official `checkStrUtf8Len`: the first char that is `<= 0x1F`, 4-byte or past `max` fails.
pub(crate) fn check_chars(text: &str, max: usize) -> Result<(), CharError> {
    for (index, character) in text.chars().enumerate() {
        if u32::from(character) <= 0x1F || character.len_utf8() == 4 {
            return Err(CharError::Bad);
        }
        if index >= max {
            return Err(CharError::TooMany);
        }
    }
    Ok(())
}

/// Called by the item map when a name card item is gained.
pub fn unlock_name_card(world: &mut World, player: Entity, card: ItemId) {
    let Some(mut profile) = world.get_mut::<Profile>(player) else {
        return;
    };
    if !profile.name_cards.insert(card) {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(
        world,
        Recipient::Player(uid),
        UnlockNameCardNotify {
            name_card_id: card.0,
            ..Default::default()
        },
    );
}

/// Silent, as official: the login burst carries the card list.
pub(crate) fn grant_default_name_card(world: &mut World, player: Entity) {
    let DefaultNameCard(card) = *world.resource::<DefaultNameCard>();
    let Some(mut profile) = world.get_mut::<Profile>(player) else {
        return;
    };
    if profile.name_cards.contains(&card) && profile.name_card != ItemId(0) {
        return;
    }
    profile.name_cards.insert(card);
    if profile.name_card == ItemId(0) {
        profile.name_card = card;
    }
    rebuild_shared(world, player);
}

/// Every row of `kind` whose `unlockParam` is `param`; silent, the 7.2 client asks for them.
pub fn unlock_pictures(
    world: &mut World,
    player: Entity,
    kind: ProfilePictureUnlockType,
    param: u32,
) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.avatar().profile_pictures.iter() {
        if row.unlock_type == kind && row.unlock_param == param {
            unlock_picture(world, player, ProfilePictureId(row.id));
        }
    }
}

/// Repairs an old save: default pictures, each owned avatar's and costume's.
pub(crate) fn backfill_pictures(world: &mut World, player: Entity) {
    unlock_pictures(world, player, ProfilePictureUnlockType::ByDefault, 0);
    let by_avatar = ProfilePictureUnlockType::ByAvatar;
    for avatar_id in crate::avatar::ids(world, player) {
        unlock_pictures(world, player, by_avatar, avatar_id.0);
    }
    let by_costume = ProfilePictureUnlockType::ByCostume;
    for costume in crate::avatar::owned_costumes(world, player) {
        unlock_pictures(world, player, by_costume, costume);
    }
    rebuild_shared(world, player);
}

/// An unlocked picture is left alone, so the save is not marked changed.
pub fn unlock_picture(world: &mut World, player: Entity, picture: ProfilePictureId) {
    let Some(profile) = world.get::<Profile>(player) else {
        return;
    };
    if profile.pictures.contains(&picture) {
        return;
    }
    let mut profile = world.get_mut::<Profile>(player).expect("read above");
    profile.pictures.insert(picture);
}

/// Official `onAvatarCostumeChange`: a head image of `avatar_id` takes its new costume.
pub(crate) fn follow_costume(world: &mut World, player: Entity, avatar_id: AvatarId, costume: u32) {
    let Some(head) = world
        .get::<Profile>(player)
        .map(|profile| profile.head_image)
    else {
        return;
    };
    if head.avatar_id != avatar_id || head.costume_id == costume {
        return;
    }

    let mut profile = world.get_mut::<Profile>(player).expect("read above");
    profile.head_image.costume_id = costume;
    rebuild_shared(world, player);
    let field = ProfileField::HeadImage;
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });
}

/// Sets an audited text, rebuilds the card and tells the client.
pub(crate) fn set_text(world: &mut World, player: Entity, kind: AuditKind, text: &str) {
    let Some(mut profile) = world.get_mut::<Profile>(player) else {
        return;
    };
    let field = match kind {
        AuditKind::Nickname => {
            profile.nickname = text.to_owned();
            ProfileField::Nickname
        }
        AuditKind::Signature => {
            profile.signature = text.to_owned();
            ProfileField::Signature
        }
    };
    rebuild_shared(world, player);
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let to = Recipient::Player(uid);
    match kind {
        AuditKind::Nickname => send(
            world,
            to,
            PlayerNicknameNotify {
                nickname: text.to_owned(),
                ..Default::default()
            },
        ),
        AuditKind::Signature => send(
            world,
            to,
            PlayerSignatureNotify {
                signature: text.to_owned(),
                ..Default::default()
            },
        ),
    }
}

/// `PlayerLevel`, `WorldLevel` and `PlayerCard` from the props and profile.
pub(crate) fn rebuild_shared(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    default_head_image(world, player);
    default_picture(world, player);
    let level = props::level(world, player);
    let world_level = props::prop(world, player, PlayerProp::WorldLevel).max(0) as u32;
    let mp_setting = props::prop(world, player, PlayerProp::MpSettingType) as i32;
    let profile = world.get::<Profile>(player).cloned().unwrap_or_default();
    let mut card = world
        .get::<PlayerCard>(player)
        .map(|card| card.0.clone())
        .unwrap_or_default();
    card = OnlinePlayerInfo {
        uid: uid.0,
        nickname: profile.nickname,
        player_level: level,
        avatar_id: profile.head_image.avatar_id.0,
        mp_setting_type: MpSettingType(mp_setting),
        world_level,
        name_card_id: profile.name_card.0,
        signature: profile.signature,
        profile_picture: Some(profile_picture(profile.head_image)),
        ..card
    };
    let mut entity = world.entity_mut(player);
    insert_if_changed(&mut entity, PlayerLevel(level));
    insert_if_changed(&mut entity, WorldLevel(world_level));
    insert_if_changed(&mut entity, PlayerCard(card));
}

/// Official `fillBasicBriefData`: an unset head image takes the born avatar, costume 0.
fn default_head_image(world: &mut World, player: Entity) {
    let unset = world
        .get::<Profile>(player)
        .is_some_and(|profile| profile.head_image.avatar_id == AvatarId(0));
    if !unset {
        return;
    }
    let Some(avatar_id) = crate::avatar::choose_avatar(world, player)
        .and_then(|guid| crate::avatar::by_guid(world, player, guid))
        .and_then(|avatar| world.get::<Avatar>(avatar))
        .map(|avatar| avatar.avatar_id)
    else {
        return;
    };
    let mut profile = world.get_mut::<Profile>(player).expect("checked above");
    profile.head_image.avatar_id = avatar_id;
    profile.head_image.costume_id = 0;
}

/// An unset picture wears the head avatar's once unlocked; 3.4 has no picture to follow.
fn default_picture(world: &mut World, player: Entity) {
    let Some(profile) = world.get::<Profile>(player) else {
        return;
    };
    let head = profile.head_image;
    if head.picture != ProfilePictureId(0) || head.avatar_id == AvatarId(0) {
        return;
    }

    let Some(picture) = avatar_picture(world, player, head.avatar_id) else {
        return;
    };
    let mut profile = world.get_mut::<Profile>(player).expect("read above");
    profile.head_image.picture = picture;
}

fn avatar_picture(world: &World, player: Entity, avatar_id: AvatarId) -> Option<ProfilePictureId> {
    let profile = world.get::<Profile>(player)?;
    let data = &world.resource::<GameData>().0;
    data.avatar()
        .profile_pictures
        .iter()
        .filter(|row| row.unlock_type == ProfilePictureUnlockType::ByAvatar)
        .filter(|row| row.unlock_param == avatar_id.0)
        .map(|row| ProfilePictureId(row.id))
        .find(|picture| profile.pictures.contains(picture))
}

/// Bridges watch these with `Changed`, so an equal value is not written back.
fn insert_if_changed<C: Component + PartialEq>(entity: &mut EntityWorldMut, value: C) {
    if entity.get::<C>() != Some(&value) {
        entity.insert(value);
    }
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.on_request(on_set_name);
    registrar.on_request(on_set_signature);
    registrar.on_request(on_set_name_card);
    registrar.on_request(on_set_birthday);
    registrar.on_request(on_get_all_name_cards);
    registrar.on_request(on_set_head_image);
    registrar.on_request(on_get_profile_picture_data);
}

fn on_set_name(world: &mut World, ctx: &HandlerCtx, req: SetPlayerNameReq) -> SetPlayerNameRsp {
    let now = world.resource::<WallClock>().now();
    let result = audit::submit(world, ctx.player, AuditKind::Nickname, &req.nick_name, now);
    let nick_name = match result {
        Ok(()) => current(world, ctx.player).nickname,
        Err(_) => String::new(),
    };
    SetPlayerNameRsp {
        nick_name,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn current(world: &World, player: Entity) -> Profile {
    world.get::<Profile>(player).cloned().unwrap_or_default()
}

fn on_set_signature(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetPlayerSignatureReq,
) -> SetPlayerSignatureRsp {
    let now = world.resource::<WallClock>().now();
    let result = audit::submit(world, ctx.player, AuditKind::Signature, &req.signature, now);
    // Official: a refused text answers empty, an audit refusal still the current signature.
    let signature = match result {
        Err(Retcode::NICKNAME_UTF8_ERROR | Retcode::NICKNAME_TOO_LONG) => String::new(),
        _ => current(world, ctx.player).signature,
    };
    SetPlayerSignatureRsp {
        signature,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn on_set_name_card(world: &mut World, ctx: &HandlerCtx, req: SetNameCardReq) -> SetNameCardRsp {
    let card = ItemId(req.name_card_id);
    let retcode = set_name_card(world, ctx.player, card)
        .err()
        .unwrap_or(Retcode::SUCC);
    SetNameCardRsp {
        retcode: retcode.0,
        name_card_id: req.name_card_id,
        ..Default::default()
    }
}

fn set_name_card(world: &mut World, player: Entity, card: ItemId) -> Result<(), Retcode> {
    let mut profile = world.get_mut::<Profile>(player).ok_or(Retcode::FAIL)?;
    if !profile.name_cards.contains(&card) {
        return Err(Retcode::NAME_CARD_NOT_UNLOCKED);
    }
    profile.name_card = card;
    rebuild_shared(world, player);
    let field = ProfileField::NameCard;
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });
    Ok(())
}

pub(crate) fn on_set_birthday(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetPlayerBirthdayReq,
) -> SetPlayerBirthdayRsp {
    let wanted = req.birthday.unwrap_or_default();
    let result = set_birthday(world, ctx.player, wanted.month, wanted.day);
    SetPlayerBirthdayRsp {
        birthday: result.is_ok().then_some(wanted),
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn set_birthday(world: &mut World, player: Entity, month: u32, day: u32) -> Result<(), Retcode> {
    let birthday = Birthday::new(month, day).map_err(|error| error.retcode())?;
    let mut profile = world.get_mut::<Profile>(player).ok_or(Retcode::FAIL)?;
    if profile.birthday.is_some() {
        return Err(Retcode::BIRTHDAY_CANNOT_BE_SET_TWICE);
    }
    profile.birthday = Some(birthday);
    let field = ProfileField::Birthday;
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });
    super::birthday::try_grant(world, player);
    Ok(())
}

/// The 7.2 request (22526) carries only `profile_picture_id`; 3.4 sends only `avatar_id`.
fn on_set_head_image(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetPlayerHeadImageReq,
) -> SetPlayerHeadImageRsp {
    let result = match req.profile_picture_id {
        0 => set_head_image(world, ctx.player, AvatarId(req.avatar_id)),
        picture => wear_picture(world, ctx.player, ProfilePictureId(picture)),
    };
    let retcode = result.err().unwrap_or(Retcode::SUCC);
    let head = current(world, ctx.player).head_image;
    SetPlayerHeadImageRsp {
        profile_picture: Some(profile_picture(head)),
        retcode: retcode.0,
        ..Default::default()
    }
}

/// Official: a formal avatar of the roster, in its worn costume, wearing its picture.
fn set_head_image(world: &mut World, player: Entity, avatar_id: AvatarId) -> Result<(), Retcode> {
    let avatar =
        crate::avatar::by_id(world, player, avatar_id).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let costume_id = crate::avatar::worn_costume(world, avatar);
    let picture = avatar_picture(world, player, avatar_id).unwrap_or_default();
    let mut profile = world.get_mut::<Profile>(player).ok_or(Retcode::FAIL)?;
    profile.head_image = HeadImage {
        avatar_id,
        costume_id,
        picture,
    };
    rebuild_shared(world, player);
    let field = ProfileField::HeadImage;
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });
    Ok(())
}

/// A `ByAvatar` picture also heads its avatar; any other keeps the avatar and costume.
fn wear_picture(
    world: &mut World,
    player: Entity,
    picture: ProfilePictureId,
) -> Result<(), Retcode> {
    let unlocked = world
        .get::<Profile>(player)
        .is_some_and(|profile| profile.pictures.contains(&picture));
    if !unlocked {
        return Err(Retcode::PROFILE_PICTURE_NOT_UNLOCKED);
    }

    let avatar_id = picture_avatar(world, picture);
    let mut profile = world.get_mut::<Profile>(player).expect("checked above");
    profile.head_image.picture = picture;
    if let Some(avatar_id) = avatar_id {
        profile.head_image.avatar_id = avatar_id;
        profile.head_image.costume_id = 0;
    }
    rebuild_shared(world, player);
    let field = ProfileField::HeadImage;
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });
    Ok(())
}

fn picture_avatar(world: &World, picture: ProfilePictureId) -> Option<AvatarId> {
    let data = &world.resource::<GameData>().0;
    let row = data.avatar().profile_pictures.get(picture.0)?;
    (row.unlock_type == ProfilePictureUnlockType::ByAvatar).then_some(AvatarId(row.unlock_param))
}

fn profile_picture(head: HeadImage) -> ProfilePicture {
    ProfilePicture {
        avatar_id: head.avatar_id.0,
        costume_id: head.costume_id,
        picture_id: head.picture.0,
        ..Default::default()
    }
}

fn on_get_all_name_cards(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetAllUnlockNameCardReq,
) -> GetAllUnlockNameCardRsp {
    let cards = world
        .get::<Profile>(ctx.player)
        .map(|profile| profile.name_cards.iter().map(|card| card.0).collect())
        .unwrap_or_default();
    GetAllUnlockNameCardRsp {
        name_card_list: cards,
        ..Default::default()
    }
}

fn on_get_profile_picture_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetProfilePictureDataReq,
) -> GetProfilePictureDataRsp {
    GetProfilePictureDataRsp {
        special_profile_picture_list: special_pictures(world, ctx.player),
        ..Default::default()
    }
}

/// The client works out `ByDefault` and `ByAvatar` pictures from the roster itself.
fn special_pictures(world: &World, player: Entity) -> Vec<u32> {
    let Some(profile) = world.get::<Profile>(player) else {
        return Vec::new();
    };
    let rows = &world.resource::<GameData>().0.avatar().profile_pictures;

    let mut special = Vec::new();
    for picture in &profile.pictures {
        if rows
            .get(picture.0)
            .is_some_and(|row| is_special(row.unlock_type))
        {
            special.push(picture.0);
        }
    }
    special
}

fn is_special(kind: ProfilePictureUnlockType) -> bool {
    matches!(
        kind,
        ProfilePictureUnlockType::ByItem
            | ProfilePictureUnlockType::ByCostume
            | ProfilePictureUnlockType::ByParentQuest
    )
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{ActionReasonType, Birthday as BirthdayMessage};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::avatar::{self, AddNotify};
    use crate::basic::audit::AuditRules;
    use crate::basic::born::set_born_data;
    use crate::basic::testing::{
        AETHER, AETHER_PICTURE, COSTUME_PICTURE, DEFAULT_PICTURE, Harness, ITEM_PICTURE,
        OTHER_AVATAR, OTHER_COSTUME, OTHER_PICTURE,
    };

    fn birthday_message(month: u32, day: u32) -> BirthdayMessage {
        BirthdayMessage {
            month,
            day,
            ..Default::default()
        }
    }

    #[test]
    fn a_nickname_of_fourteen_characters_is_accepted_and_fifteen_is_rejected() {
        let limits = NameLimits::default();
        assert_eq!(
            check_nickname("旅行者旅行者旅行者旅行者旅行", limits),
            Ok(())
        );
        assert_eq!(
            check_nickname("旅行者旅行者旅行者旅行者旅行者", limits),
            Err(ProfileError::NameTooLong(15))
        );
        assert_eq!(check_nickname("  Traveler  ", limits), Ok(()));
    }

    #[test]
    fn an_empty_nickname_is_rejected_with_nickname_is_empty() {
        let error = check_nickname(" \t ", NameLimits::default()).unwrap_err();
        assert_eq!(error, ProfileError::EmptyName);
        assert_eq!(error.retcode(), Retcode::NICKNAME_IS_EMPTY);
    }

    #[test]
    fn a_nickname_with_more_than_six_digits_is_rejected() {
        let limits = NameLimits::default();
        assert_eq!(check_nickname("Lumine123456", limits), Ok(()));
        let error = check_nickname("Lumine1234567", limits).unwrap_err();
        assert_eq!(error, ProfileError::NameTooManyDigits(7));
        assert_eq!(error.retcode(), Retcode::NICKNAME_TOO_MANY_DIGITS);
    }

    #[test]
    fn control_and_four_byte_characters_are_refused_with_nickname_utf8_error() {
        let limits = NameLimits::default();
        let error = check_nickname("Ae\u{0}ther", limits).unwrap_err();
        assert_eq!(error, ProfileError::NameBadChar);
        assert_eq!(error.retcode(), Retcode::NICKNAME_UTF8_ERROR);
        assert_eq!(
            check_nickname("Aether\u{1F600}", limits),
            Err(ProfileError::NameBadChar)
        );
        assert_eq!(check_nickname("Ae\u{7F}ther\u{FFFF}", limits), Ok(()));

        let error = check_signature("hello\u{7}").unwrap_err();
        assert_eq!(error, ProfileError::SignatureBadChar);
        assert_eq!(error.retcode(), Retcode::NICKNAME_UTF8_ERROR);
        assert_eq!(
            check_signature("hi \u{1F600}"),
            Err(ProfileError::SignatureBadChar)
        );
    }

    #[test]
    fn the_first_failing_character_decides_between_too_long_and_utf8_error() {
        let limits = NameLimits::default();
        let fourteen = "x".repeat(14);
        assert_eq!(
            check_nickname(&format!("{fourteen}\u{1}"), limits),
            Err(ProfileError::NameBadChar)
        );
        assert_eq!(
            check_nickname(&format!("{fourteen}x\u{1}"), limits),
            Err(ProfileError::NameTooLong(16))
        );
    }

    #[test]
    fn a_signature_is_checked_trimmed_and_too_long_is_nickname_too_long() {
        assert_eq!(check_signature(&format!("\t{}\n", "x".repeat(50))), Ok(()));
        let error = check_signature(&"x".repeat(51)).unwrap_err();
        assert_eq!(error, ProfileError::SignatureTooLong(51));
        assert_eq!(error.retcode(), Retcode::NICKNAME_TOO_LONG);
        assert_eq!(check_signature("   "), Ok(()));
    }

    #[test]
    fn february_twenty_ninth_is_a_valid_birthday_and_april_thirty_first_is_not() {
        assert_eq!(
            Birthday::new(2, 29).map(|day| (day.month(), day.day())),
            Ok((2, 29))
        );
        assert_eq!(
            Birthday::new(4, 31),
            Err(ProfileError::BadBirthday { month: 4, day: 31 })
        );
        assert!(Birthday::new(0, 1).is_err());
        assert!(Birthday::new(1, 0).is_err());
        assert!(Birthday::new(13, 1).is_err());
        assert!(Birthday::new(12, 31).is_ok());
    }

    #[test]
    fn a_birthday_cannot_be_set_twice() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        let first = on_set_birthday(
            &mut harness.world,
            &ctx,
            SetPlayerBirthdayReq {
                birthday: Some(birthday_message(9, 28)),
                ..Default::default()
            },
        );
        assert_eq!(first.retcode, Retcode::SUCC.0);
        assert_eq!(first.birthday, Some(birthday_message(9, 28)));

        let second = on_set_birthday(
            &mut harness.world,
            &ctx,
            SetPlayerBirthdayReq {
                birthday: Some(birthday_message(1, 1)),
                ..Default::default()
            },
        );
        assert_eq!(second.retcode, Retcode::BIRTHDAY_CANNOT_BE_SET_TWICE.0);
        let profile = harness.world.get::<Profile>(harness.player).unwrap();
        assert_eq!(profile.birthday, Birthday::new(9, 28).ok());
    }

    fn set_name(harness: &mut Harness, name: &str) -> SetPlayerNameRsp {
        let ctx = harness.ctx();
        let req = SetPlayerNameReq {
            nick_name: name.to_owned(),
            ..Default::default()
        };
        on_set_name(&mut harness.world, &ctx, req)
    }

    fn set_signature(harness: &mut Harness, signature: &str) -> SetPlayerSignatureRsp {
        let ctx = harness.ctx();
        let req = SetPlayerSignatureReq {
            signature: signature.to_owned(),
            ..Default::default()
        };
        on_set_signature(&mut harness.world, &ctx, req)
    }

    #[test]
    fn the_name_reply_carries_the_current_nickname_only_on_success() {
        let mut harness = Harness::spawned();
        let refused = set_name(&mut harness, " \t");
        assert_eq!(refused.retcode, Retcode::NICKNAME_IS_EMPTY.0);
        assert_eq!(refused.nick_name, "");

        let set = set_name(&mut harness, " Lumine ");
        assert_eq!(set.retcode, Retcode::SUCC.0);
        assert_eq!(set.nick_name, "Lumine");

        harness.world.resource_mut::<AuditRules>().enabled = true;
        let waiting = set_name(&mut harness, "Paimon");
        assert_eq!(waiting.retcode, Retcode::SUCC.0);
        assert_eq!(waiting.nick_name, "Lumine");
    }

    #[test]
    fn the_signature_reply_carries_the_current_signature_unless_the_text_is_refused() {
        let mut harness = Harness::spawned();
        let set = set_signature(&mut harness, " Hi ");
        assert_eq!(set.signature, "Hi");

        let refused = set_signature(&mut harness, "Hi\u{1}");
        assert_eq!(refused.retcode, Retcode::NICKNAME_UTF8_ERROR.0);
        assert_eq!(refused.signature, "");

        harness.world.resource_mut::<AuditRules>().enabled = true;
        let unchanged = set_signature(&mut harness, "Hi");
        assert_eq!(unchanged.retcode, Retcode::SIGNATURE_NOT_CHANGED.0);
        assert_eq!(unchanged.signature, "Hi");
    }

    /// The avatar `Login` hook announces each new default unlock costume; profile sends nothing.
    fn only_default_costume_gains(sent: Vec<Packet>) -> bool {
        let gain = MessageKind::AvatarGainCostumeNotify;
        sent.iter().all(|packet| packet.kind() == gain)
    }

    #[test]
    fn login_unlocks_and_wears_the_default_name_card() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.login();
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.name_cards.contains(&ItemId(210_001)));
        assert_eq!(profile.name_card, ItemId(210_001));
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(card.name_card_id, 210_001);
        assert!(only_default_costume_gains(harness.sent()));
    }

    #[test]
    fn login_keeps_a_worn_name_card() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.name_card = ItemId(210_002);
        profile.name_cards.insert(ItemId(210_002));
        harness.login();
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert_eq!(profile.name_card, ItemId(210_002));
        assert!(profile.name_cards.contains(&ItemId(210_001)));
    }

    // Not needless: 017 rows gain fields on another branch.
    #[allow(clippy::needless_update)]
    #[test]
    fn the_default_name_card_is_read_from_the_7_2_const_values() {
        let row = ConstValueRow {
            name: DEFAULT_NAME_CARD_ID.to_owned(),
            value: vec!["210001".to_owned()],
            ..Default::default()
        };
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap();
        assert_eq!(
            DefaultNameCard::from_consts(&consts),
            Some(DefaultNameCard::default())
        );
    }

    #[test]
    fn a_name_card_must_be_unlocked_before_it_is_worn() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let card = ItemId(210_001);
        assert_eq!(
            set_name_card(&mut harness.world, player, card),
            Err(Retcode::NAME_CARD_NOT_UNLOCKED)
        );
        unlock_name_card(&mut harness.world, player, card);
        assert_eq!(set_name_card(&mut harness.world, player, card), Ok(()));
        let card_info = &harness.world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(card_info.name_card_id, 210_001);
    }

    fn set_head_image(harness: &mut Harness, avatar_id: AvatarId) -> SetPlayerHeadImageRsp {
        let ctx = harness.ctx();
        let req = SetPlayerHeadImageReq {
            avatar_id: avatar_id.0,
            ..Default::default()
        };
        on_set_head_image(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_head_image_needs_an_owned_avatar() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let refused = set_head_image(&mut harness, AETHER);
        assert_eq!(refused.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!(refused.profile_picture.unwrap().avatar_id, 0);

        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        let set = set_head_image(&mut harness, AETHER);
        assert_eq!(set.retcode, Retcode::SUCC.0);
        assert_eq!(set.profile_picture.unwrap().avatar_id, AETHER.0);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(card.profile_picture.as_ref().unwrap().avatar_id, AETHER.0);
        harness.settle();
        let changed = PlayerEventKind::ProfileChanged {
            field: ProfileField::HeadImage,
        };
        assert!(harness.events().contains(&changed));
    }

    fn obtain_other(harness: &mut Harness) {
        let player = harness.player;
        let (reason, notify) = (ActionReasonType::ADD_AVATAR, AddNotify::Skip);
        avatar::obtain(&mut harness.world, player, OTHER_AVATAR, reason, notify);
    }

    #[test]
    fn a_head_image_takes_the_avatar_s_worn_costume() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        obtain_other(&mut harness);
        avatar::unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let guid = avatar::by_id(&harness.world, player, OTHER_AVATAR)
            .and_then(|avatar| harness.world.get::<ObjectGuid>(avatar))
            .unwrap()
            .0;
        let plan = avatar::check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME));
        avatar::change_costume(&mut harness.world, plan.unwrap());

        let rsp = set_head_image(&mut harness, OTHER_AVATAR);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.profile_picture.unwrap().costume_id, OTHER_COSTUME.0);
    }

    #[test]
    fn login_backfills_an_owned_costume_s_picture() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        avatar::unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.pictures.clear();

        harness.login();

        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.pictures.contains(&COSTUME_PICTURE));
    }

    #[test]
    fn obtaining_an_avatar_unlocks_its_picture() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness);

        let profile = harness.world.get::<Profile>(harness.player).unwrap();
        assert_eq!(profile.pictures, BTreeSet::from([OTHER_PICTURE]));
    }

    #[test]
    fn login_backfills_the_default_pictures_and_each_owned_avatars() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        obtain_other(&mut harness);
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.pictures.clear();
        profile.head_image.picture = ProfilePictureId(0);
        harness.sent();

        harness.login();
        let profile = harness.world.get::<Profile>(player).unwrap();
        let backfilled = BTreeSet::from([AETHER_PICTURE, DEFAULT_PICTURE, OTHER_PICTURE]);
        assert_eq!(profile.pictures, backfilled);
        assert_eq!(profile.head_image.picture, AETHER_PICTURE);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        let worn = card.profile_picture.as_ref().unwrap();
        assert_eq!(worn.picture_id, AETHER_PICTURE.0);
        assert!(only_default_costume_gains(harness.sent()));
    }

    #[test]
    fn a_head_image_wears_the_chosen_avatars_picture() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        obtain_other(&mut harness);

        let set = set_head_image(&mut harness, OTHER_AVATAR);
        assert_eq!(set.retcode, Retcode::SUCC.0);
        assert_eq!(set.profile_picture.unwrap().picture_id, OTHER_PICTURE.0);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        let worn = card.profile_picture.as_ref().unwrap();
        assert_eq!(worn.picture_id, OTHER_PICTURE.0);
    }

    fn wear(harness: &mut Harness, picture: ProfilePictureId) -> SetPlayerHeadImageRsp {
        let ctx = harness.ctx();
        let req = SetPlayerHeadImageReq {
            profile_picture_id: picture.0,
            ..Default::default()
        };
        on_set_head_image(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_picture_is_worn_by_id_only_once_unlocked() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();

        let refused = wear(&mut harness, ITEM_PICTURE);
        assert_eq!(refused.retcode, Retcode::PROFILE_PICTURE_NOT_UNLOCKED.0);
        assert_eq!(
            refused.profile_picture.unwrap().picture_id,
            AETHER_PICTURE.0
        );

        unlock_picture(&mut harness.world, player, ITEM_PICTURE);
        let set = wear(&mut harness, ITEM_PICTURE);
        assert_eq!(set.retcode, Retcode::SUCC.0);
        let worn = set.profile_picture.unwrap();
        assert_eq!(
            (worn.avatar_id, worn.picture_id),
            (AETHER.0, ITEM_PICTURE.0)
        );
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(
            card.profile_picture.as_ref().unwrap().picture_id,
            ITEM_PICTURE.0
        );
        harness.settle();
        let changed = PlayerEventKind::ProfileChanged {
            field: ProfileField::HeadImage,
        };
        assert!(harness.events().contains(&changed));
    }

    #[test]
    fn a_worn_avatar_picture_makes_its_avatar_the_head_image() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        obtain_other(&mut harness);

        let set = wear(&mut harness, OTHER_PICTURE);
        assert_eq!(set.retcode, Retcode::SUCC.0);
        let head = harness.world.get::<Profile>(player).unwrap().head_image;
        let expected = HeadImage {
            avatar_id: OTHER_AVATAR,
            costume_id: 0,
            picture: OTHER_PICTURE,
        };
        assert_eq!(head, expected);
    }

    #[test]
    fn the_picture_data_lists_only_the_unlocked_special_pictures() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.login();
        let ctx = harness.ctx();
        let empty = on_get_profile_picture_data(&mut harness.world, &ctx, Default::default());
        assert!(empty.special_profile_picture_list.is_empty());

        unlock_picture(&mut harness.world, player, ITEM_PICTURE);
        let listed = on_get_profile_picture_data(&mut harness.world, &ctx, Default::default());
        assert_eq!(listed.retcode, Retcode::SUCC.0);
        assert_eq!(listed.special_profile_picture_list, vec![ITEM_PICTURE.0]);
    }
}
