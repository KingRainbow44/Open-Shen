//! The client's text language and the player's creation time, both runtime only.

use open_shen_ecs::prelude::{Component, HandlerCtx, World};
use open_shen_proto::game::{LanguageType, PlayerSetLanguageReq, PlayerSetLanguageRsp};
use open_shen_resources::Lang;
use open_shen_types::{Retcode, UnixMillis};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientLanguage(pub LanguageType);

/// `player_uid.created_at`, which the mail glue sends with every mailbox call.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerCreatedAt(pub UnixMillis);

/// `None` for 0 and for a value the schema does not name, both refused by the handler.
pub(crate) fn language(value: u32) -> Option<LanguageType> {
    let language = LanguageType(i32::try_from(value).ok()?);
    (language != LanguageType::NONE && language.name().is_some()).then_some(language)
}

/// `NONE` and values the schema does not name have no text map.
pub(crate) fn text_map(language: LanguageType) -> Option<Lang> {
    let lang = match language {
        LanguageType::EN => Lang::En,
        LanguageType::SC => Lang::Chs,
        LanguageType::TC => Lang::Cht,
        LanguageType::FR => Lang::Fr,
        LanguageType::DE => Lang::De,
        LanguageType::ES => Lang::Es,
        LanguageType::PT => Lang::Pt,
        LanguageType::RU => Lang::Ru,
        LanguageType::JP => Lang::Jp,
        LanguageType::KR => Lang::Kr,
        LanguageType::TH => Lang::Th,
        LanguageType::VN => Lang::Vi,
        LanguageType::ID => Lang::Id,
        LanguageType::TR => Lang::Tr,
        LanguageType::IT => Lang::It,
        _ => return None,
    };
    Some(lang)
}

pub(crate) fn on_set_language(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerSetLanguageReq,
) -> PlayerSetLanguageRsp {
    let retcode = match language(req.language_type) {
        Some(language) => {
            world
                .entity_mut(ctx.player)
                .insert(ClientLanguage(language));
            Retcode::SUCC
        }
        None => Retcode::FAIL,
    };

    PlayerSetLanguageRsp {
        retcode: retcode.0,
        ..PlayerSetLanguageRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ClientSeq, Uid};

    use super::*;

    fn set(world: &mut World, ctx: &HandlerCtx, value: u32) -> i32 {
        let req = PlayerSetLanguageReq {
            language_type: value,
            ..PlayerSetLanguageReq::default()
        };
        on_set_language(world, ctx, req).retcode
    }

    fn player() -> (World, HandlerCtx) {
        let mut world = World::new();
        let player = world.spawn(ClientLanguage(LanguageType::EN)).id();
        let ctx = HandlerCtx {
            uid: Uid(10001),
            player,
            client_seq: ClientSeq(3),
            sent_ms: None,
        };

        (world, ctx)
    }

    #[test]
    fn set_language_zero_or_unknown_is_refused() {
        let (mut world, ctx) = player();
        assert_eq!(set(&mut world, &ctx, 0), Retcode::FAIL.0);
        assert_eq!(set(&mut world, &ctx, 9999), Retcode::FAIL.0);
        let language = world.get::<ClientLanguage>(ctx.player).unwrap();
        assert_eq!(language.0, LanguageType::EN);
    }

    #[test]
    fn set_language_updates_client_language() {
        let (mut world, ctx) = player();
        assert_eq!(
            set(&mut world, &ctx, LanguageType::FR.0 as u32),
            Retcode::SUCC.0
        );
        let language = world.get::<ClientLanguage>(ctx.player).unwrap();
        assert_eq!(language.0, LanguageType::FR);
    }

    #[test]
    fn every_client_language_reads_its_own_text_map() {
        let expected = [
            (LanguageType::EN, Lang::En),
            (LanguageType::SC, Lang::Chs),
            (LanguageType::TC, Lang::Cht),
            (LanguageType::FR, Lang::Fr),
            (LanguageType::DE, Lang::De),
            (LanguageType::ES, Lang::Es),
            (LanguageType::PT, Lang::Pt),
            (LanguageType::RU, Lang::Ru),
            (LanguageType::JP, Lang::Jp),
            (LanguageType::KR, Lang::Kr),
            (LanguageType::TH, Lang::Th),
            (LanguageType::VN, Lang::Vi),
            (LanguageType::ID, Lang::Id),
            (LanguageType::TR, Lang::Tr),
            (LanguageType::IT, Lang::It),
        ];
        for (language, lang) in expected {
            assert_eq!(text_map(language), Some(lang), "{language:?}");
        }

        assert_eq!(text_map(LanguageType::NONE), None);
        assert_eq!(text_map(LanguageType(99)), None);
    }
}
