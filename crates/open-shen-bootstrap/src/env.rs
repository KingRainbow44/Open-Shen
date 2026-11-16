use toml::{Table, Value};

pub const ENV_PREFIX: &str = "OPEN_SHEN__";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EnvError {
    #[error("{var}: empty key segment")]
    EmptySegment { var: String },
    #[error("{var}: `{at}` is a value, not a table")]
    NotATable { var: String, at: String },
    #[error("{var}: `.` inside a key segment")]
    DotInSegment { var: String },
    #[error("{var} and {other} name the same key")]
    DuplicateKey { var: String, other: String },
}

/// Applies every `OPEN_SHEN__A__B` variable onto `root` and returns the dotted keys it set.
pub(crate) fn apply_env(
    root: &mut Table,
    env: impl IntoIterator<Item = (String, String)>,
) -> Result<Vec<String>, EnvError> {
    let mut overrides: Vec<_> = env
        .into_iter()
        .filter_map(|(var, raw)| Some((key_segments(&var)?, var, raw)))
        .collect();
    // By lowercased key, so `OPEN_SHEN__game` still sorts before `OPEN_SHEN__GAME__B`.
    overrides.sort();
    if let Some(pair) = overrides.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        return Err(EnvError::DuplicateKey {
            var: pair[0].1.clone(),
            other: pair[1].1.clone(),
        });
    }
    let mut keys = Vec::with_capacity(overrides.len());
    for (segments, var, raw) in overrides {
        if segments.iter().any(String::is_empty) {
            return Err(EnvError::EmptySegment { var });
        }
        if segments.iter().any(|segment| segment.contains('.')) {
            return Err(EnvError::DotInSegment { var });
        }
        if let Err(at) = set(root, &segments, parse_value(raw)) {
            return Err(EnvError::NotATable { var, at });
        }
        keys.push(segments.join("."));
    }
    Ok(keys)
}

fn key_segments(var: &str) -> Option<Vec<String>> {
    let key = var.strip_prefix(ENV_PREFIX)?;
    Some(key.split("__").map(str::to_lowercase).collect())
}

/// `Err` carries the dotted path of the non-table value in the way.
fn set(root: &mut Table, segments: &[String], value: Value) -> Result<(), String> {
    let (last, parents) = segments
        .split_last()
        .expect("split always yields a segment");
    let mut table = root;
    for (depth, segment) in parents.iter().enumerate() {
        let entry = table
            .entry(segment.as_str())
            .or_insert_with(|| Value::Table(Table::new()));
        let Value::Table(child) = entry else {
            return Err(segments[..=depth].join("."));
        };
        table = child;
    }
    table.insert(last.clone(), value);
    Ok(())
}

/// A value that only parses alongside a second key (`1\nx = 2`) is kept as text.
fn parse_value(raw: String) -> Value {
    match toml::from_str::<Table>(&format!("v = {raw}")) {
        Ok(mut parsed) if parsed.len() == 1 => parsed.remove("v").expect("the only key is `v`"),
        _ => Value::String(raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    fn overlay(file: &str, pairs: &[(&str, &str)]) -> Result<(Table, Vec<String>), EnvError> {
        let mut root: Table = toml::from_str(file).unwrap();
        let keys = apply_env(&mut root, vars(pairs))?;
        Ok((root, keys))
    }

    #[test]
    fn env_key_maps_double_underscores_to_nested_lowercase_keys() {
        let (root, keys) = overlay("", &[("OPEN_SHEN__GAME__RUNTIME__TICK_HZ", "20")]).unwrap();
        assert_eq!(root["game"]["runtime"]["tick_hz"], Value::Integer(20));
        assert_eq!(keys, ["game.runtime.tick_hz"]);
    }

    #[test]
    fn env_value_parses_as_a_toml_value_or_falls_back_to_a_string() {
        let (root, _) = overlay(
            "",
            &[
                ("OPEN_SHEN__T__ARRAY", r#"["a", "b"]"#),
                ("OPEN_SHEN__T__BOOL", "true"),
                ("OPEN_SHEN__T__INLINE", "{ a = 1 }"),
                ("OPEN_SHEN__T__INT", "20"),
                ("OPEN_SHEN__T__TWO_KEYS", "1\nx = 2"),
                ("OPEN_SHEN__T__URL", "nats://nats:4222"),
                ("OPEN_SHEN__T__EMPTY", ""),
            ],
        )
        .unwrap();
        let table = &root["t"];
        assert_eq!(table["array"], Value::Array(vec!["a".into(), "b".into()]));
        assert_eq!(table["bool"], Value::Boolean(true));
        assert_eq!(table["inline"]["a"], Value::Integer(1));
        assert_eq!(table["int"], Value::Integer(20));
        assert_eq!(table["two_keys"], Value::String("1\nx = 2".into()));
        assert_eq!(table["url"], Value::String("nats://nats:4222".into()));
        assert_eq!(table["empty"], Value::String(String::new()));
    }

    #[test]
    fn a_quoted_env_value_stays_a_string_even_when_it_looks_numeric() {
        let (root, _) = overlay("", &[("OPEN_SHEN__SERVER__REGION", r#""123""#)]).unwrap();
        assert_eq!(root["server"]["region"], Value::String("123".into()));
    }

    #[test]
    fn env_override_replaces_a_value_from_the_file() {
        let file = "[server]\nregion = \"dev\"\nid = 1\n";
        let (root, _) = overlay(file, &[("OPEN_SHEN__SERVER__ID", "7")]).unwrap();
        assert_eq!(root["server"]["id"], Value::Integer(7));
        assert_eq!(root["server"]["region"], Value::String("dev".into()));
    }

    #[test]
    fn env_override_creates_missing_intermediate_tables() {
        let file = "[game]\nother = 1\n";
        let (root, _) = overlay(file, &[("OPEN_SHEN__GAME__WORLD__DROP__MAX", "3")]).unwrap();
        assert_eq!(root["game"]["world"]["drop"]["max"], Value::Integer(3));
        assert_eq!(root["game"]["other"], Value::Integer(1));
    }

    #[test]
    fn env_override_through_a_non_table_value_is_a_not_a_table_error() {
        let error =
            overlay("[server]\nid = 1\n", &[("OPEN_SHEN__SERVER__ID__X", "1")]).unwrap_err();
        assert_eq!(
            error,
            EnvError::NotATable {
                var: "OPEN_SHEN__SERVER__ID__X".into(),
                at: "server.id".into()
            }
        );
    }

    #[test]
    fn env_var_with_an_empty_segment_is_rejected() {
        for var in [
            "OPEN_SHEN__",
            "OPEN_SHEN__SERVER__",
            "OPEN_SHEN__SERVER____ID",
        ] {
            let error = overlay("", &[(var, "1")]).unwrap_err();
            assert_eq!(error, EnvError::EmptySegment { var: var.into() }, "{var}");
        }
    }

    #[test]
    fn env_var_with_a_dot_inside_a_segment_is_rejected() {
        let var = "OPEN_SHEN__DB.PORT__X";
        let error = overlay("", &[(var, "1")]).unwrap_err();
        assert_eq!(error, EnvError::DotInSegment { var: var.into() });
    }

    #[test]
    fn env_vars_differing_only_in_case_are_a_duplicate_key_error() {
        let error =
            overlay("", &[("OPEN_SHEN__db__x", "2"), ("OPEN_SHEN__DB__X", "1")]).unwrap_err();
        assert_eq!(
            error,
            EnvError::DuplicateKey {
                var: "OPEN_SHEN__DB__X".into(),
                other: "OPEN_SHEN__db__x".into()
            }
        );
    }

    #[test]
    fn open_shen_config_with_one_underscore_is_not_an_override() {
        let (root, keys) = overlay(
            "",
            &[
                ("OPEN_SHEN_CONFIG", "a.toml"),
                ("open_shen__server__id", "2"),
                ("PATH", "/bin"),
            ],
        )
        .unwrap();
        assert!(root.is_empty());
        assert!(keys.is_empty());
    }

    #[test]
    fn env_overrides_apply_in_name_order() {
        let (root, keys) = overlay(
            "",
            &[
                ("OPEN_SHEN__GAME__B", "2"),
                ("OPEN_SHEN__GAME", "{ a = 1, b = 1 }"),
            ],
        )
        .unwrap();
        assert_eq!(root["game"]["a"], Value::Integer(1));
        assert_eq!(root["game"]["b"], Value::Integer(2));
        assert_eq!(keys, ["game", "game.b"]);
    }

    #[test]
    fn env_overrides_apply_in_lowercased_key_order_whatever_the_case() {
        let (root, keys) = overlay(
            "",
            &[
                ("OPEN_SHEN__GAME__B", "2"),
                ("OPEN_SHEN__game", "{ a = 1, b = 1 }"),
            ],
        )
        .unwrap();
        assert_eq!(root["game"]["b"], Value::Integer(2));
        assert_eq!(keys, ["game", "game.b"]);
    }
}
