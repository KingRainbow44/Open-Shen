use heck::{ToShoutySnakeCase, ToSnakeCase, ToUpperCamelCase};

/// `_AkaFesDetailInfo` is `AkaFesDetailInfo`.
///
/// Only one leading `_` is a marker.
pub(crate) fn strip_marker(name: &str) -> &str {
    name.strip_prefix('_').unwrap_or(name)
}

const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield",
];

/// Snake case field or module name, made a valid identifier.
pub(crate) fn snake_ident(name: &str) -> String {
    identifier(strip_marker(name).to_snake_case())
}

/// Type names keep the proto spelling.
pub(crate) fn type_ident(name: &str) -> String {
    identifier(strip_marker(name).to_owned())
}

/// Oneof enums and their variants: `entity_info` is `EntityInfo`.
pub(crate) fn camel_ident(name: &str) -> String {
    identifier(strip_marker(name).to_upper_camel_case())
}

fn identifier(name: String) -> String {
    match name.as_str() {
        // Not valid as raw identifiers.
        "self" | "super" | "crate" | "Self" => name + "_",
        _ if KEYWORDS.contains(&name.as_str()) => format!("r#{name}"),
        _ => name,
    }
}

/// `ENTER_TYPE_ENTER_SELF` in `EnterType` is `ENTER_SELF`.
pub(crate) fn enum_constant(enum_name: &str, value_name: &str) -> String {
    let value_name = strip_marker(value_name);
    let prefix = format!("{}_", strip_marker(enum_name).to_shouty_snake_case());
    let stripped = match value_name.strip_prefix(&prefix) {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') => rest,
        _ => value_name,
    };

    identifier(stripped.to_owned())
}

// Keep in sync with `shared_prefix` in open-shen-types.
/// `PROP_` for `PROP_NONE` and `PROP_LEVEL`; empty for one name or if stripping empties one.
pub(crate) fn shared_prefix<'a>(names: &[&'a str]) -> &'a str {
    let [first, rest @ ..] = names else {
        return "";
    };
    if rest.is_empty() {
        return "";
    }

    let common = rest.iter().fold(first.len(), |len, name| {
        let pairs = first.bytes().zip(name.bytes()).take(len);
        pairs.take_while(|(a, b)| a == b).count()
    });
    let end = first.as_bytes()[..common]
        .iter()
        .rposition(|&byte| byte == b'_')
        .map_or(0, |at| at + 1);
    if names.iter().any(|name| name.len() == end) {
        return "";
    }

    &first[..end]
}

/// `["scene_entity_info", "Motion"]` to `scene_entity_info__motion`.
pub(crate) fn codec_suffix(rust_path: &[String]) -> String {
    rust_path
        .iter()
        .map(|segment| segment.trim_start_matches("r#").to_snake_case())
        .collect::<Vec<_>>()
        .join("__")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_keywords_become_raw_identifiers() {
        assert_eq!(snake_ident("type"), "r#type");
        assert_eq!(snake_ident("Loop"), "r#loop");
        assert_eq!(snake_ident("gen"), "r#gen");
        assert_eq!(snake_ident("self"), "self_");
        assert_eq!(snake_ident("super"), "super_");
        assert_eq!(snake_ident("crate"), "crate_");
        assert_eq!(type_ident("Self"), "Self_");
        assert_eq!(type_ident("type"), "r#type");
        assert_eq!(snake_ident("performID"), "perform_id");
        assert_eq!(snake_ident("_avatarGuid"), "avatar_guid");
        assert_eq!(type_ident("GCGDuelChallenge"), "GCGDuelChallenge");
        assert_eq!(camel_ident("monster_id"), "MonsterId");
        assert_eq!(camel_ident("self"), "Self_");
    }

    #[test]
    fn enum_prefix_is_stripped_unless_it_leaves_a_leading_digit() {
        assert_eq!(
            enum_constant("EnterType", "ENTER_TYPE_ENTER_SELF"),
            "ENTER_SELF"
        );
        assert_eq!(enum_constant("Retcode", "RET_SUCC"), "RET_SUCC");
        assert_eq!(enum_constant("Retcode", "RETCODE_SUCC"), "SUCC");
        assert_eq!(enum_constant("PropType", "PROP_TYPE_2D"), "PROP_TYPE_2D");
        assert_eq!(enum_constant("PropType", "PROP_TYPE_"), "PROP_TYPE_");
        assert_eq!(enum_constant("PropType", "PROP_TYPE"), "PROP_TYPE");
        assert_eq!(enum_constant("_EnterType", "_ENTER_TYPE_NONE"), "NONE");
    }

    #[test]
    fn shared_prefix_ends_at_an_underscore_and_never_empties_a_name() {
        assert_eq!(shared_prefix(&["PROP_NONE", "PROP_LEVEL"]), "PROP_");
        assert_eq!(shared_prefix(&["PROP_A", "PROP_AB"]), "PROP_");
        assert_eq!(shared_prefix(&["A_B_C", "A_B_D", "A_E"]), "A_");
        assert_eq!(shared_prefix(&["FOO_BAR"]), "");
        assert_eq!(shared_prefix(&["FOO_", "FOO_BAR"]), "");
        assert_eq!(shared_prefix(&["None", "Fire"]), "");
        assert_eq!(shared_prefix(&[]), "");
    }

    #[test]
    fn codec_suffix_joins_snake_case_segments() {
        let path = ["scene_entity_info".to_owned(), "Motion".to_owned()];
        assert_eq!(codec_suffix(&path), "scene_entity_info__motion");
        assert_eq!(codec_suffix(&["r#type".to_owned()]), "type");
    }
}
