//! The message ids both command crates name against `locales/en-US/commands.ftl`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use open_shen_commands::LookupKey;
use open_shen_i18n::Locale;

const NOUN: &str = "commands-noun-";

fn en_us_ids() -> BTreeSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales/en-US/commands.ftl");

    fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once(" =").map(|(id, _)| id))
        .filter(|id| id.starts_with("commands-"))
        .map(str::to_owned)
        .collect()
}

/// Every `"commands-..."` literal in the sources of this crate and the dispatcher.
fn named_ids() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let crates = [
        root.join("src"),
        root.join("../open-shen-command-dispatch/src"),
    ];

    let mut files = Vec::new();
    for dir in crates {
        sources(&dir, &mut files);
    }

    let mut named = BTreeSet::new();
    for file in files {
        let source = fs::read_to_string(file).unwrap();
        for (at, _) in source.match_indices("\"commands-") {
            let rest = &source[at + 1..];
            let id = &rest[..rest.find('"').unwrap()];
            if !id.starts_with(NOUN) {
                named.insert(id.to_owned());
            }
        }
    }

    named
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => sources(&path, out),
            false => out.push(path),
        }
    }
}

#[test]
fn every_named_message_is_in_en_us_and_every_en_us_message_is_named() {
    let en_us = en_us_ids();
    let named = named_ids();

    let missing: Vec<&String> = named.difference(&en_us).collect();
    let unused: Vec<&String> = en_us
        .iter()
        .filter(|id| !id.starts_with(NOUN) && !named.contains(*id))
        .collect();

    assert!(missing.is_empty(), "named but not in en-US: {missing:?}");
    assert!(unused.is_empty(), "in en-US but never named: {unused:?}");
}

#[test]
fn every_lookup_key_has_a_noun_and_no_noun_is_left_over() {
    let keys = LookupKey::ALL.iter().chain([&LookupKey::Unknown]);
    let wanted: BTreeSet<String> = keys
        .map(|key| format!("{NOUN}{}", key.name().replace('_', "-")))
        .collect();
    let nouns: BTreeSet<String> = en_us_ids()
        .into_iter()
        .filter(|id| id.starts_with(NOUN))
        .collect();

    assert_eq!(nouns, wanted);
    assert_eq!(LookupKey::Fungus.noun(Locale::EnUs, 1), "fungus");
    assert_eq!(LookupKey::Fungus.noun(Locale::EnUs, 2), "fungi");
}
