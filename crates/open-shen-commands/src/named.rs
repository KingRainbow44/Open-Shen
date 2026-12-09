//! Named parameters: `lv90`, `lv=90` and `level=90`, trailing and in any order.

use crate::tree::NamedParam;

/// The parameter `word` names and its value; bare `<prefix><value>` needs a digit first.
pub(crate) fn split<'p, 'w>(
    word: &'w str,
    params: &[&'p NamedParam],
) -> Option<(&'p NamedParam, &'w str)> {
    if let Some((key, value)) = word.split_once('=') {
        let param = params.iter().find(|param| {
            param.name.eq_ignore_ascii_case(key) || param.prefix.eq_ignore_ascii_case(key)
        })?;

        return Some((param, value));
    }

    params.iter().find_map(|param| {
        let head = word.get(..param.prefix.len())?;
        let value = &word[param.prefix.len()..];
        let digit_first = value.starts_with(|c: char| c.is_ascii_digit());

        (head.eq_ignore_ascii_case(&param.prefix) && digit_first).then_some((*param, value))
    })
}

/// `x (count)`, as an unknown parameter's error lists the ones in scope.
pub(crate) fn listed(params: &[&NamedParam]) -> Vec<Box<str>> {
    params
        .iter()
        .map(|param| format!("{} ({})", param.prefix, param.name).into())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arg::ArgType;

    fn params() -> Vec<NamedParam> {
        [("x", "count"), ("lv", "level"), ("ah", "ahead")]
            .into_iter()
            .map(|(prefix, name)| NamedParam {
                prefix: prefix.into(),
                name: name.into(),
                ty: ArgType::int(0, 200),
                requires: None,
                summary: "".into(),
            })
            .collect()
    }

    fn named(word: &str) -> Option<(&'static str, String)> {
        let params = params();
        let scope: Vec<&NamedParam> = params.iter().collect();
        let (param, value) = split(word, &scope)?;
        let name = match param.name.as_ref() {
            "count" => "count",
            "level" => "level",
            _ => "ahead",
        };

        Some((name, value.to_owned()))
    }

    #[test]
    fn the_prefix_the_prefix_with_equals_and_the_full_name_all_work_in_any_case() {
        for word in ["lv90", "LV90", "lv=90", "level=90", "Level=90"] {
            assert_eq!(named(word), Some(("level", "90".to_owned())), "{word}");
        }
    }

    #[test]
    fn the_bare_prefix_needs_a_digit_first() {
        assert_eq!(named("lvabc"), None);
        assert_eq!(named("lv"), None);
        assert_eq!(named("lv=abc"), Some(("level", "abc".to_owned())));
    }

    #[test]
    fn an_unknown_key_names_nothing() {
        assert_eq!(named("hp=5"), None);
        assert_eq!(named("foo5"), None);
    }
}
