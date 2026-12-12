use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use fluent_syntax::ast::{
    CallArguments, Entry, Expression, InlineExpression, Pattern, PatternElement, VariantKey,
};
use fluent_syntax::parser;
use open_shen_i18n::Locale;

/// Message id -> the variables its value and attributes read, and its `[key]`s.
///
/// Plural keys are left out, since each language has its own.
type Variables = BTreeMap<String, BTreeSet<String>>;

const PLURAL_KEYS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

fn locales_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales")
}

/// Every locale folder with its `.ftl` files and their text.
fn locale_files() -> Vec<(String, Vec<(PathBuf, String)>)> {
    let mut locales = Vec::new();
    for folder in fs::read_dir(locales_dir()).unwrap() {
        let folder = folder.unwrap().path();
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();

        let mut files = Vec::new();
        for file in fs::read_dir(&folder).unwrap() {
            let file = file.unwrap().path();
            let source = fs::read_to_string(&file).unwrap();
            files.push((file, source));
        }

        locales.push((name, files));
    }

    locales
}

fn variables(source: &str) -> Result<Variables, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| format!("{errors:?}"))?;

    let mut variables = Variables::new();
    for entry in resource.body {
        let (id, value, attributes) = match entry {
            Entry::Message(message) => {
                let id = message.id.name.to_owned();
                (id, message.value, message.attributes)
            }
            Entry::Term(term) => (
                format!("-{}", term.id.name),
                Some(term.value),
                term.attributes,
            ),
            Entry::Junk { content } => return Err(format!("junk: {content}")),
            _ => continue,
        };

        let mut read = BTreeSet::new();
        let patterns = value
            .iter()
            .chain(attributes.iter().map(|attribute| &attribute.value));
        for pattern in patterns {
            pattern_variables(pattern, &mut read);
        }

        if variables.insert(id.clone(), read).is_some() {
            return Err(format!("{id} is defined twice"));
        }
    }

    Ok(variables)
}

fn pattern_variables(pattern: &Pattern<&str>, read: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_variables(expression, read);
        }
    }
}

fn expression_variables(expression: &Expression<&str>, read: &mut BTreeSet<String>) {
    match expression {
        Expression::Inline(inline) => inline_variables(inline, read),
        Expression::Select { selector, variants } => {
            inline_variables(selector, read);
            for variant in variants {
                if let VariantKey::Identifier { name } = &variant.key
                    && !PLURAL_KEYS.contains(name)
                {
                    read.insert(format!("[{name}]"));
                }
                pattern_variables(&variant.value, read);
            }
        }
    }
}

fn inline_variables(inline: &InlineExpression<&str>, read: &mut BTreeSet<String>) {
    match inline {
        InlineExpression::VariableReference { id } => {
            read.insert(id.name.to_owned());
        }
        InlineExpression::FunctionReference { arguments, .. } => {
            argument_variables(arguments, read);
        }
        InlineExpression::TermReference { arguments: Some(arguments), .. } => {
            argument_variables(arguments, read);
        }
        InlineExpression::Placeable { expression } => expression_variables(expression, read),
        _ => {}
    }
}

fn argument_variables(arguments: &CallArguments<&str>, read: &mut BTreeSet<String>) {
    let named = arguments.named.iter().map(|argument| &argument.value);
    for inline in arguments.positional.iter().chain(named) {
        inline_variables(inline, read);
    }
}

/// Every id and variable set of `locale` across its files, refusing an id two files define.
fn locale_variables(files: &[(PathBuf, String)]) -> Variables {
    let mut merged = Variables::new();
    for (file, source) in files {
        let parsed = variables(source).unwrap_or_else(|error| panic!("{file:?}: {error}"));
        for (id, read) in parsed {
            assert!(
                merged.insert(id.clone(), read).is_none(),
                "{file:?}: {id} again"
            );
        }
    }

    merged
}

#[test]
fn every_locale_folder_is_a_client_language_holding_only_ftl_files() {
    for (name, files) in locale_files() {
        assert!(
            Locale::from_tag(&name).is_some_and(|locale| locale.tag() == name),
            "{name}"
        );
        for (file, _) in files {
            assert_eq!(
                file.extension().and_then(|ext| ext.to_str()),
                Some("ftl"),
                "{file:?}"
            );
        }
    }
}

#[test]
fn every_locale_file_parses_and_defines_each_id_once() {
    for (_, files) in locale_files() {
        locale_variables(&files);
    }
}

#[test]
fn every_translated_message_exists_in_en_us_with_the_same_variables_and_keys() {
    let locales = locale_files();
    let english = locales
        .iter()
        .find(|(name, _)| name == "en-US")
        .map(|(_, files)| locale_variables(files))
        .expect("en-US is the source");

    for (name, files) in &locales {
        for (id, read) in locale_variables(files) {
            let source = english.get(&id);
            assert!(source.is_some(), "{name}: {id} is not in en-US");
            assert_eq!(
                source,
                Some(&read),
                "{name}: {id} reads other variables or keys"
            );
        }
    }
}

#[test]
fn variables_are_found_in_selectors_variants_attributes_and_call_arguments() {
    let source = r#"greeting = Hi { $name }
    .title = { NUMBER($count, style: "percent") } { PAD($digits) }
-brand = Brand
picked = { $kind ->
        [one] { $first }
       *[other] { -brand($case) }
    }
removed = { $what ->
        [battle-pass] season
       *[activity] schedule
    }
"#;

    let found = variables(source).unwrap();

    let set = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(found["greeting"], set(&["count", "digits", "name"]));
    assert_eq!(found["picked"], set(&["case", "first", "kind"]));
    assert_eq!(found["-brand"], set(&[]));
    assert_eq!(
        found["removed"],
        set(&["[activity]", "[battle-pass]", "what"])
    );
}

#[test]
fn a_file_that_does_not_parse_or_repeats_an_id_is_refused() {
    assert!(variables("broken = { $open").is_err());
    assert!(variables("twice = a\ntwice = b\n").is_err());
}
