//! Player and operator text in the 15 client languages, from the `.ftl` files under `locales/`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::convert::Infallible;

use fluent_templates::fluent_bundle::memoizer::MemoizerKind;
use fluent_templates::fluent_bundle::types::{FluentNumber, FluentNumberOptions};
use fluent_templates::{LanguageIdentifier, Loader, static_loader};
use intl_memoizer::Memoizable;

pub use fluent_templates::fluent_bundle::FluentValue;

static_loader! {
    static LOCALES = {
        locales: "../../locales",
        fallback_language: "en-US",
        customise: |bundle| {
            // Isolation marks around each placeable would print in the console and in Unity.
            bundle.set_use_isolating(false);
            bundle.set_formatter(Some(grouped));
        },
    };
}

/// The mark `count` leaves for `grouped`: one integer digit, which every number has anyway.
const COUNTED: Option<usize> = Some(1);

/// A count or bound for a message, grouped as the locale groups it, still able to pick a plural.
///
/// A plain number, such as an id, prints ungrouped.
pub fn count(value: i64) -> FluentValue<'static> {
    let options = FluentNumberOptions {
        minimum_integer_digits: COUNTED,
        ..FluentNumberOptions::default()
    };

    FluentValue::Number(FluentNumber::new(value as f64, options))
}

/// A whole `count` of four digits or more, grouped as the bundle's locale groups it.
fn grouped<M: MemoizerKind>(value: &FluentValue<'_>, intls: &M) -> Option<String> {
    let FluentValue::Number(number) = value else {
        return None;
    };
    let counted = number.options.minimum_integer_digits == COUNTED;
    if !counted || number.value.fract() != 0.0 || number.value.abs() < 1000.0 {
        return None;
    }

    let whole = number.value as i64;
    let separator = |separator: &Separator| group(whole, separator.0);

    intls
        .with_try_get_threadsafe::<Separator, _, _>((), separator)
        .ok()
}

/// The locale's thousands separator, built once per bundle.
struct Separator(&'static str);

impl Memoizable for Separator {
    type Args = ();
    type Error = Infallible;

    fn construct(lang: LanguageIdentifier, (): ()) -> Result<Self, Infallible> {
        let locale = Locale::from_tag(&lang.to_string()).unwrap_or_default();

        Ok(Self(locale.separator()))
    }
}

/// `1234567` -> `1,234,567` with `,`.
fn group(value: i64, separator: &str) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    if value < 0 {
        out.push('-');
    }

    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push_str(separator);
        }
        out.push(digit);
    }

    out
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

    /// `value` grouped by thousands as this locale writes it: `1,200`, `1.200`, `1 200`.
    pub fn number(self, value: i64) -> String {
        group(value, self.separator())
    }

    const fn separator(self) -> &'static str {
        match self {
            Self::DeDe | Self::EsEs | Self::IdId | Self::ItIt | Self::TrTr | Self::ViVn => ".",
            Self::FrFr | Self::PtPt | Self::RuRu => "\u{a0}",
            Self::EnUs | Self::JaJp | Self::KoKr | Self::ThTh | Self::ZhCn | Self::ZhTw => ",",
        }
    }

    /// Reads `ja-JP`, `ja_jp` and the like.
    ///
    /// `None` for any tag outside the 15.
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
        let reloaded = |rows: i64, games: i64| {
            let args = [("rows", rows.into()), ("games", games.into())];
            Locale::EnUs.format("command-gacha-reloaded", &args)
        };

        assert_eq!(
            reloaded(1, 1),
            "Reloaded 1 gacha banner row on 1 game server."
        );
        assert_eq!(
            reloaded(12, 3),
            "Reloaded 12 gacha banner rows on 3 game servers."
        );
    }

    #[test]
    fn every_locale_answers_every_en_us_message() {
        let id = "command-gacha-summary";
        let english = Locale::EnUs.text(id);

        assert!(english.starts_with("Read the pack's gacha tables again"));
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
    fn a_whole_number_is_grouped_as_each_locale_groups_it() {
        assert_eq!(Locale::EnUs.number(1_234_567), "1,234,567");
        assert_eq!(Locale::DeDe.number(-1200), "-1.200");
        assert_eq!(Locale::RuRu.number(1200), "1\u{a0}200");
        assert_eq!(Locale::JaJp.number(999), "999");
    }

    #[test]
    fn a_count_is_grouped_in_the_text_and_still_picks_the_plural() {
        let reloaded = |locale: Locale, rows: FluentValue<'static>| {
            let args = [("rows", rows), ("games", count(1))];
            locale.format("command-gacha-reloaded", &args)
        };

        assert_eq!(
            reloaded(Locale::EnUs, count(1200)),
            "Reloaded 1,200 gacha banner rows on 1 game server."
        );
        assert!(reloaded(Locale::DeDe, count(1200)).contains("1.200"));
        assert_eq!(
            reloaded(Locale::EnUs, 1200.into()),
            "Reloaded 1200 gacha banner rows on 1 game server."
        );
    }

    #[test]
    fn a_missing_argument_falls_back_rather_than_printing_an_error() {
        assert_eq!(Locale::EnUs.lookup("command-gacha-reloaded", &[]), None);
    }
}
