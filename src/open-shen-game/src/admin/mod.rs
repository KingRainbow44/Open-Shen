//! The game's admin side: the op executor and the admin subjects.

use std::fmt::Display;

use open_shen_commands::Text;
use open_shen_i18n::{FluentValue, Locale};

pub mod exec;
mod recheck;
pub(crate) mod serve;

/// Message `id` in `locale`, each `name:style` argument styled as `text!` styles it.
///
/// Fluent only places `{name:style}` marks, so the values never reach the template parser.
pub(crate) fn styled(locale: Locale, id: &str, args: &[(&str, &dyn Display)]) -> Text {
    let marks: Vec<(&str, FluentValue)> = args
        .iter()
        .map(|(spec, _)| (arg_name(spec), format!("{{{spec}}}").into()))
        .collect();
    let values: Vec<(&str, &dyn Display)> = args
        .iter()
        .map(|(spec, value)| (arg_name(spec), *value))
        .collect();

    Text::template(&locale.format(id, &marks), &values)
}

fn arg_name(spec: &str) -> &str {
    spec.split_once(':').map_or(spec, |(name, _)| name)
}

/// `styled` as plain text, for refusals.
pub(crate) fn said(locale: Locale, id: &str, args: &[(&str, &dyn Display)]) -> String {
    styled(locale, id, args).to_plain()
}

#[cfg(test)]
mod tests {
    use open_shen_commands::text;

    use super::*;

    #[test]
    fn a_styled_message_keeps_each_arguments_style() {
        let (uid, scene) = (7, 3);

        let line = styled(
            Locale::EnUs,
            "admin-teleported-born",
            &[("uid:player", &uid), ("scene:value", &scene)],
        );

        let wanted = text!(
            "Teleported player {uid:player} to the born point of scene {scene:value}.",
            uid,
            scene
        );
        assert_eq!(line, wanted);
    }

    #[test]
    fn every_admin_message_id_in_the_code_is_in_the_en_us_file() {
        let source = include_str!("../../../../locales/en-US/admin.ftl");
        let code = [include_str!("exec.rs"), include_str!("serve.rs")].concat();

        let ids = code.split("\"admin-").skip(1).map(|rest| {
            let end = rest.find('"').unwrap_or(rest.len());
            format!("admin-{}", &rest[..end])
        });

        for id in ids {
            assert!(
                source.contains(&format!("\n{id} =")),
                "{id} is not in admin.ftl"
            );
        }
    }
}
