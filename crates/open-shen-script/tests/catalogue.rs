use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use open_shen_script::catalogue::{Origin, entry};

/// The script trees the 7.1-era call counts cover.
const TREES: [&str; 4] = ["Scene", "Common", "Gadget", "Quest"];

/// The source with comments blanked; strings are kept, so a `--` inside one stays.
fn strip_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut kept = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'-' if bytes.get(at + 1) == Some(&b'-') => {
                at = match long_bracket_end(bytes, at + 2) {
                    Some(end) => end,
                    None => bytes[at..]
                        .iter()
                        .position(|byte| *byte == b'\n')
                        .map_or(bytes.len(), |line| at + line),
                };
            }
            quote @ (b'"' | b'\'') => {
                let start = at;
                at += 1;
                while at < bytes.len() && bytes[at] != quote && bytes[at] != b'\n' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at = (at + 1).min(bytes.len());
                kept.extend_from_slice(&bytes[start..at]);
            }
            b'[' => {
                let end = long_bracket_end(bytes, at).unwrap_or(at + 1);
                kept.extend_from_slice(&bytes[at..end]);
                at = end;
            }
            byte => {
                kept.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// The end of a `[[ ]]` or `[==[ ]==]` block opening at `at`, past its closing bracket.
fn long_bracket_end(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let level = bytes[at + 1..]
        .iter()
        .take_while(|byte| **byte == b'=')
        .count();
    if bytes.get(at + 1 + level) != Some(&b'[') {
        return None;
    }
    let close = format!("]{}]", "=".repeat(level));
    let body = at + 2 + level;
    let found = source_find(&bytes[body..], close.as_bytes());
    Some(found.map_or(bytes.len(), |offset| body + offset + close.len()))
}

fn source_find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// `ScriptLib.Name` calls by name; `ScriptLib . Name` counts too.
fn count_calls(source: &str, calls: &mut BTreeMap<String, usize>) {
    let mut rest = source;
    while let Some(found) = rest.find("ScriptLib") {
        let before = rest[..found].chars().next_back();
        rest = &rest[found + "ScriptLib".len()..];
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(after_dot) = rest.trim_start().strip_prefix('.') else {
            continue;
        };
        let after_dot = after_dot.trim_start();
        let name: String = after_dot
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            *calls.entry(name).or_default() += 1;
        }
    }
}

fn walk(dir: &Path, calls: &mut BTreeMap<String, usize>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(&path, calls);
        } else if path.extension().is_some_and(|extension| extension == "lua") {
            let source = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            count_calls(&strip_comments(&source), calls);
        }
    }
}

#[test]
fn comments_are_skipped_and_strings_are_kept() {
    let source = "a = '--' ScriptLib.One(x) -- ScriptLib.Two\n\
                  --[==[ ScriptLib.Three ]==] b = [[--]] ScriptLib . Four()";
    let mut calls = BTreeMap::new();
    count_calls(&strip_comments(source), &mut calls);
    assert_eq!(calls.keys().collect::<Vec<_>>(), ["Four", "One"]);
}

#[test]
#[ignore = "needs OPEN_SHEN_TEST_PACK naming a pack"]
fn every_function_the_pack_calls_is_in_the_catalogue() {
    let pack = std::env::var_os("OPEN_SHEN_TEST_PACK").expect("OPEN_SHEN_TEST_PACK names a pack");
    let scripts = Path::new(&pack).join("Scripts");
    let mut calls = BTreeMap::new();
    for tree in TREES {
        walk(&scripts.join(tree), &mut calls);
    }
    let total: usize = calls.values().sum();
    println!("{} functions, {total} calls", calls.len());
    let mut missing = Vec::new();
    for (name, count) in &calls {
        match entry(name) {
            None => missing.push(name.as_str()),
            Some(found) if found.origin == Origin::Unrecovered => {
                println!("unrecovered: {name} ({count} calls)");
            }
            Some(_) => {}
        }
    }
    assert!(missing.is_empty(), "called but not catalogued: {missing:?}");
}
