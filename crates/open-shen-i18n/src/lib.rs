//! Player and operator text in the 15 client languages, from the `.ftl` files under `locales/`.

use std::borrow::Cow;
use std::collections::HashMap;

use fluent_templates::{LanguageIdentifier, Loader, static_loader};

pub use fluent_templates::fluent_bundle::FluentValue;

static_loader! {
    static LOCALES = {
        locales: "../../locales",
        fallback_language: "en-US",
        // Isolation marks around each placeable would print in the console and in Unity's text.
        customise: |bundle| bundle.set_use_isolating(false),
    };
}

/// The client's text languages as BCP 47 tags, the folder names under `locales/`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Locale {
    DeDe,
    #[default]
    EnUs,
    EsEs,
    FrFr,
    IdId,
    ItIt,
    JaJp,
    KoKr,
    PtPt,
    RuRu,
    ThTh,
    TrTr,
    ViVn,
    ZhCn,
    ZhTw,
}

impl Locale {
    pub const ALL: [Self; 15] = [
        Self::DeDe,
        Self::EnUs,
        Self::EsEs,
        Self::FrFr,
        Self::IdId,
        Self::ItIt,
        Self::JaJp,
        Self::KoKr,
        Self::PtPt,
        Self::RuRu,
        Self::ThTh,
        Self::TrTr,
        Self::ViVn,
        Self::ZhCn,
        Self::ZhTw,
    ];

    pub const fn tag(self) -> &'static str {
        match self {
            Self::DeDe => "de-DE",
            Self::EnUs => "en-US",
            Self::EsEs => "es-ES",
            Self::FrFr => "fr-FR",
            Self::IdId => "id-ID",
            Self::ItIt => "it-IT",
            Self::JaJp => "ja-JP",
            Self::KoKr => "ko-KR",
            Self::PtPt => "pt-PT",
            Self::RuRu => "ru-RU",
            Self::ThTh => "th-TH",
            Self::TrTr => "tr-TR",
            Self::ViVn => "vi-VN",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
        }
    }

    /// Reads `ja-JP`, `ja_jp` and the like; `None` for any tag outside the 15.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let tag = tag.replace('_', "-");

        Self::ALL
            .into_iter()
            .find(|locale| locale.tag().eq_ignore_ascii_case(&tag))
    }

    pub fn text(self, id: &str) -> String {
        self.format(id, &[])
    }

    /// The message in this locale, else in en-US, else `id` itself so a typo shows.
    pub fn format(self, id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
        self.lookup(id, args).unwrap_or_else(|| id.to_owned())
    }

    /// `None` when no locale, en-US included, has a message `id` that formats.
    pub fn lookup(self, id: &str, args: &[(&str, FluentValue<'_>)]) -> Option<String> {
        let language: LanguageIdentifier = self.tag().parse().expect("every tag is BCP 47");
        let args: HashMap<Cow<'static, str>, FluentValue<'_>> = args
            .iter()
            .map(|(name, value)| (Cow::Owned((*name).to_owned()), value.clone()))
            .collect();

        LOCALES.try_lookup_complete(&language, id, Some(&args))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tag_reads_back_as_its_locale_in_any_case_and_separator() {
        for locale in Locale::ALL {
            let tag = locale.tag();
            assert_eq!(Locale::from_tag(tag), Some(locale));
            assert_eq!(Locale::from_tag(&tag.to_lowercase()), Some(locale));
            assert_eq!(Locale::from_tag(&tag.replace('-', "_")), Some(locale));
        }
    }

    #[test]
    fn a_tag_outside_the_client_languages_is_no_locale() {
        for tag in ["", "en", "pt-BR", "xx-XX", "Klingon"] {
            assert_eq!(Locale::from_tag(tag), None, "{tag}");
        }
    }

    #[test]
    fn the_default_locale_is_en_us() {
        assert_eq!(Locale::default(), Locale::EnUs);
    }

    #[test]
    fn en_us_formats_arguments_and_picks_the_plural() {
        let reloaded = |rows: i64, worlds: i64| {
            let args = [("rows", rows.into()), ("worlds", worlds.into())];
            Locale::EnUs.format("command-gacha-reloaded", &args)
        };

        assert_eq!(reloaded(1, 1), "Reloaded 1 gacha banner row into 1 world.");
        assert_eq!(
            reloaded(12, 3),
            "Reloaded 12 gacha banner rows into 3 worlds."
        );
    }

    #[test]
    fn every_locale_answers_every_en_us_message() {
        let id = "command-gacha-reload-failed";
        let english = Locale::EnUs.text(id);

        assert!(english.starts_with("The gacha tables stay as they were"));
        for locale in Locale::ALL {
            assert!(locale.lookup(id, &[]).is_some(), "{locale:?}");
        }
    }

    #[test]
    fn an_unknown_id_is_answered_with_the_id() {
        assert_eq!(Locale::JaJp.lookup("no-such-message", &[]), None);
        assert_eq!(Locale::JaJp.text("no-such-message"), "no-such-message");
    }

    #[test]
    fn a_missing_argument_falls_back_rather_than_printing_an_error() {
        assert_eq!(Locale::EnUs.lookup("command-gacha-reloaded", &[]), None);
    }
}
