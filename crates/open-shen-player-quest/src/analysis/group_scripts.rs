//! What the pack's group scripts hold for the chain walk: gadgets, `AddQuestProgress` sites and loading.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

/// How often a key's send sites can send it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sends {
    Times(u32),
    /// A site in a trigger with no count limit, in a function no trigger names, or building keys.
    Unlimited,
}

impl Sends {
    pub fn covers(self, raises: u32) -> bool {
        match self {
            Self::Times(times) => raises <= times,
            Self::Unlimited => true,
        }
    }

    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Times(one), Self::Times(two)) => Self::Times(one.saturating_add(two)),
            _ => Self::Unlimited,
        }
    }
}

/// Group and config of each scripted gadget, and each Lua key's send sites.
#[derive(Debug, Default)]
pub struct GroupScripts {
    groups: BTreeSet<u32>,
    gadgets: BTreeSet<(u32, u32)>,
    keys: BTreeMap<Box<str>, KeySites>,
    /// The literal text around a key built at runtime: `"GardenFinish_" .. LevelInfo.QuestId`.
    built: Vec<(Box<str>, Box<str>)>,
    /// Groups a block marks `dynamic_load`, there only once something registers them.
    on_demand: BTreeSet<u32>,
    /// Groups some script registers itself.
    registered: BTreeSet<u32>,
}

#[derive(Debug)]
struct KeySites {
    groups: BTreeSet<u32>,
    sends: Sends,
}

impl GroupScripts {
    /// Reads `Scene/<N>/scene<N>_group<id>.lua` under `scripts`, with each `Common` it requires.
    pub fn scan(scripts: &Path) -> io::Result<Self> {
        let mut commons = BTreeMap::new();
        read_commons(&scripts.join("Common"), "", &mut commons)?;

        let mut found = Self::default();
        for scene in fs::read_dir(scripts.join("Scene"))? {
            let scene = scene?.path();
            if !scene.is_dir() {
                continue;
            }

            for script in fs::read_dir(scene)? {
                let path = script?.path();
                if is_block(&path) {
                    found.add_block(&String::from_utf8_lossy(&fs::read(&path)?));
                    continue;
                }

                let Some(group) = group_of(&path) else {
                    continue;
                };

                let script = fs::read(&path)?;
                found.add_group(group, &String::from_utf8_lossy(&script), &commons);
            }
        }

        Ok(found)
    }

    /// Adds one group's script, `commons` keyed by `require` name: `"V2_0/ElectricCore"`.
    pub fn add_group(&mut self, group: u32, script: &str, commons: &BTreeMap<String, String>) {
        self.groups.insert(group);

        let script = uncommented(script);
        self.registered.extend(registered_groups(&script));

        let gadgets = table_entries(&script, "gadgets");
        let configs = gadgets
            .iter()
            .filter_map(|entry| number(entry, "config_id"));
        self.gadgets.extend(configs.map(|config| (group, config)));

        let required: Vec<String> = requires(&script)
            .filter_map(|name| commons.get(name))
            .map(|common| uncommented(common))
            .collect();
        let texts: Vec<&str> = [script.as_str()]
            .into_iter()
            .chain(required.iter().map(String::as_str))
            .collect();

        let mut names = Names::default();
        names
            .literals
            .insert("group_id".into(), vec![group.to_string()]);
        for text in &texts {
            names.read(text);
        }

        let triggers = trigger_sends(&script);
        let mut runtime_only = false;
        for text in &texts {
            for (function, key) in sites(text) {
                let sends = triggers.get(function).copied().unwrap_or(Sends::Unlimited);
                let values = names.values(key);
                if !values.is_empty() {
                    for value in values {
                        self.add_key(group, value, sends);
                    }
                    continue;
                }

                let parts = names.eval(key, 0);
                let known = literal_len(&parts);
                if (1..MIN_BUILT_TEXT).contains(&known) && parts.iter().any(Option::is_none) {
                    let (prefix, suffix) = text_around(&parts);
                    for id in texts.iter().flat_map(|text| ids_in(text)) {
                        self.add_key(group, &format!("{prefix}{id}{suffix}"), sends);
                    }
                    continue;
                }

                runtime_only |= known == 0;
                self.add_site(group, &parts, sends);
            }
        }

        if runtime_only {
            self.harvest(group, &texts, &names);
        }
    }

    /// Reads which groups of a block script load on demand.
    pub fn add_block(&mut self, script: &str) {
        let script = uncommented(script);
        let on_demand = script
            .lines()
            .filter(|line| line.contains("dynamic_load = true"));
        let ids = on_demand.filter_map(|line| line.split_once("id = "));
        self.on_demand
            .extend(ids.filter_map(|(_, rest)| leading_number(rest)));
    }

    /// Whether the group stays away until a quest registers it.
    pub fn waits_for_register(&self, group: u32) -> bool {
        self.on_demand.contains(&group) && !self.registered.contains(&group)
    }

    /// Every string and `..` chain of a group whose key is built where the scan can't follow.
    fn harvest(&mut self, group: u32, texts: &[&str], names: &Names) {
        for line in texts.iter().flat_map(|text| text.lines()) {
            for text in quoted_strings(line) {
                self.add_key(group, text, Sends::Unlimited);
            }

            if !line.contains("..") {
                continue;
            }

            let expr = line.rsplit_once('=').map_or(line, |(_, expr)| expr);
            let parts = names.eval(expr.trim().trim_end_matches([',', ';']), 0);
            if literal_len(&parts) >= MIN_BUILT_TEXT && parts.iter().any(Option::is_none) {
                self.add_site(group, &parts, Sends::Unlimited);
            }
        }
    }

    fn add_key(&mut self, group: u32, key: &str, sends: Sends) {
        let sites = self
            .keys
            .entry(key.into())
            .or_insert(KeySites { groups: BTreeSet::new(), sends: Sends::Times(0) });
        sites.groups.insert(group);
        sites.sends = sites.sends.and(sends);
    }

    fn add_site(&mut self, group: u32, parts: &[Option<String>], sends: Sends) {
        if let Some(key) = parts.iter().cloned().collect::<Option<String>>() {
            self.add_key(group, &key, sends);
            return;
        }

        let (prefix, suffix) = text_around(parts);

        // A key built from nothing literal is taken to start with its group's id.
        let built = if prefix.is_empty() && suffix.is_empty() {
            (group.to_string().into(), "".into())
        } else {
            (prefix.into(), suffix.into())
        };

        self.built.push(built);
    }

    pub fn groups(&self) -> &BTreeSet<u32> {
        &self.groups
    }

    /// Whether the group's script lists the config under `gadgets`, not `npcs`.
    pub fn has_gadget(&self, group: u32, config: u32) -> bool {
        self.gadgets.contains(&(group, config))
    }

    pub fn sends(&self, key: &str) -> Sends {
        let built = self.built.iter().any(|(prefix, suffix)| {
            key.len() > prefix.len() + suffix.len()
                && key.starts_with(&**prefix)
                && key.ends_with(&**suffix)
        });

        if built {
            return Sends::Unlimited;
        }

        self.keys
            .get(key)
            .map_or(Sends::Times(0), |sites| sites.sends)
    }

    /// The groups whose scripts send the key by name.
    pub fn senders(&self, key: &str) -> BTreeSet<u32> {
        self.keys
            .get(key)
            .map_or_else(BTreeSet::new, |sites| sites.groups.clone())
    }
}

/// Less literal text, like `"Q" .. id`, matches only the ids the group names itself.
const MIN_BUILT_TEXT: usize = 4;

fn literal_len(parts: &[Option<String>]) -> usize {
    parts.iter().flatten().map(String::len).sum()
}

/// The literal text before the first unknown part and after the last.
fn text_around(parts: &[Option<String>]) -> (String, String) {
    let prefix = parts.iter().map_while(Option::as_deref).collect();
    let mut suffix: Vec<&str> = parts.iter().rev().map_while(Option::as_deref).collect();
    suffix.reverse();

    (prefix, suffix.concat())
}

/// Every number of a script long enough to be a quest's id.
fn ids_in(text: &str) -> impl Iterator<Item = &str> {
    const MIN_ID_LEN: usize = 5;

    text.split(|c: char| !c.is_ascii_digit())
        .filter(|digits| digits.len() >= MIN_ID_LEN)
}

/// The names a group's script and its `Common` give literal values or simple expressions.
#[derive(Default)]
struct Names {
    /// Every value a name takes, so `smokes[i].questParam` covers each smoke's key.
    literals: BTreeMap<String, Vec<String>>,
    exprs: BTreeMap<String, String>,
}

impl Names {
    /// The group's script is read before its `Common`, so an expression's first value is its own.
    fn read(&mut self, text: &str) {
        for line in text.lines() {
            for (name, value) in literal_fields(line) {
                let values = self.literals.entry(name.into()).or_default();
                if !values.iter().any(|known| known == value) {
                    values.push(value.into());
                }
            }

            let trimmed = line.trim();
            let assigned = trimmed.strip_prefix("local ").unwrap_or(trimmed);
            let Some((name, expr)) = assigned.split_once('=') else {
                continue;
            };
            let (name, expr) = (name.trim(), expr.trim().trim_end_matches([',', ';']));
            let plain =
                is_name(name) && !expr.starts_with(['=', '{']) && !expr.starts_with("function");
            if plain {
                self.exprs.entry(name.into()).or_insert_with(|| expr.into());
            }
        }
    }

    /// Every literal value of a key given as a field, `defs.finish_key`, or a local naming one.
    fn values(&self, key: &str) -> &[String] {
        // A bare name is a local first, so a table field of the same name doesn't shadow it.
        match self.exprs.get(key) {
            Some(expr) if expr.contains("..") || expr == key => &[],
            Some(expr) => self.field_values(expr),
            None => self.field_values(key),
        }
    }

    fn field_values(&self, path: &str) -> &[String] {
        let name = last_segment(path);
        let found = self.literals.get(name).filter(|_| is_name(name));

        found.map_or(&[], Vec::as_slice)
    }

    /// The literal parts of a `..` chain, `None` where a part is only known at runtime.
    fn eval(&self, expr: &str, depth: u32) -> Vec<Option<String>> {
        let mut parts = Vec::new();
        for part in expr.split("..") {
            let part = unwrapped(part.trim());
            if let Some(text) = quoted(part) {
                parts.push(Some(text.to_owned()));
            } else if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
                parts.push(Some(part.to_owned()));
            } else if let Some(value) = self.values(part).first() {
                parts.push(Some(value.clone()));
            } else if let Some(expr) = self.exprs.get(last_segment(part)).filter(|_| depth == 0) {
                parts.extend(self.eval(expr, depth + 1));
            } else {
                parts.push(None);
            }
        }

        parts
    }
}

/// `tostring(x)` and `tonumber(x)` read as `x`.
fn unwrapped(part: &str) -> &str {
    ["tostring(", "tonumber("]
        .iter()
        .find_map(|call| part.strip_prefix(call)?.strip_suffix(')'))
        .map_or(part, str::trim)
}

fn quoted(part: &str) -> Option<&str> {
    let double = part
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    double.or_else(|| part.strip_prefix('\'')?.strip_suffix('\''))
}

/// The `"..."` strings of a line.
fn quoted_strings(line: &str) -> impl Iterator<Item = &str> {
    line.split('"').skip(1).step_by(2)
}

/// `defs.finish_key` is looked up as `finish_key`.
fn last_segment(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

fn is_name(text: &str) -> bool {
    let mut bytes = text.bytes();
    let first = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_');
    first && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Each `name = "text"` or `name = 12` on the line.
fn literal_fields(line: &str) -> Vec<(&str, &str)> {
    let mut fields = Vec::new();
    for (at, _) in line.match_indices('=') {
        let (before, after) = (&line[..at], &line[at + 1..]);
        if before.ends_with(['=', '~', '<', '>']) || after.starts_with('=') {
            continue;
        }

        let before = before.trim_end();
        let rest =
            before.trim_end_matches(|char: char| char.is_ascii_alphanumeric() || char == '_');
        let name = &before[rest.len()..];
        if !is_name(name) {
            continue;
        }

        let after = after.trim_start();
        let (value, rest) = if let Some(rest) = after.strip_prefix('"') {
            let Some((text, rest)) = rest.split_once('"') else {
                continue;
            };
            (text, rest)
        } else {
            let end = after
                .find(|char: char| !char.is_ascii_digit())
                .unwrap_or(after.len());
            after.split_at(end)
        };

        // `"GardenFinish_" .. id` is an expression, not a literal.
        let ends = rest.trim_start().is_empty() || rest.trim_start().starts_with([',', '}', ';']);
        if !value.is_empty() && ends {
            fields.push((name, value));
        }
    }

    fields
}

/// The script with its `--` and `--[[ ]]` comments blanked.
fn uncommented(script: &str) -> String {
    let mut kept = String::with_capacity(script.len());
    let mut in_block = false;
    for line in script.lines() {
        let mut line = line;
        if in_block {
            let Some(end) = line.find("]]") else {
                continue;
            };
            line = &line[end + 2..];
            in_block = false;
        }

        if let Some(at) = comment_start(line) {
            in_block = line[at..].starts_with("--[[") && !line[at..].contains("]]");
            line = &line[..at];
        }

        kept.push_str(line);
        kept.push('\n');
    }

    kept
}

fn comment_start(line: &str) -> Option<usize> {
    let mut quote = None;
    let bytes = line.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'-' && bytes.get(index + 1) == Some(&b'-') => return Some(index),
            None => {}
        }
    }

    None
}

/// The `{ ... }` entries of a top-level table: `gadgets = {` at the start of a line.
fn table_entries<'a>(script: &'a str, name: &str) -> Vec<&'a str> {
    let mut offset = 0;
    let mut start = None;
    for line in script.split_inclusive('\n') {
        let opens = line
            .strip_prefix(name)
            .and_then(|rest| rest.trim_start().strip_prefix('='))
            .is_some_and(|rest| rest.trim_start().starts_with('{'));
        if opens {
            start = line.find('{').map(|brace| offset + brace);
            break;
        }
        offset += line.len();
    }

    let Some(start) = start else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    let (mut depth, mut entry) = (0, start);
    for (index, byte) in script.bytes().enumerate().skip(start) {
        match byte {
            b'{' => {
                depth += 1;
                if depth == 2 {
                    entry = index;
                }
            }
            b'}' => {
                if depth == 2 {
                    entries.push(&script[entry..=index]);
                }
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
    }

    entries
}

fn number(entry: &str, field: &str) -> Option<u32> {
    let value = literal_fields(entry)
        .into_iter()
        .find(|&(name, _)| name == field)?
        .1;
    value.parse().ok()
}

/// How often each trigger action can run: `trigger_count = 0` is no limit, none is once.
fn trigger_sends(script: &str) -> BTreeMap<&str, Sends> {
    let mut sends: BTreeMap<&str, Sends> = BTreeMap::new();
    for entry in table_entries(script, "triggers") {
        let fields = literal_fields(entry);
        let field = |wanted| {
            fields
                .iter()
                .find(|&&(name, _)| name == wanted)
                .map(|&(_, value)| value)
        };

        let Some(action) = field("action") else {
            continue;
        };

        let count = field("trigger_count")
            .and_then(|count| count.parse().ok())
            .unwrap_or(1);
        let times = if count == 0 {
            Sends::Unlimited
        } else {
            Sends::Times(count)
        };

        let total = sends.get(action).map_or(times, |sent| sent.and(times));
        sends.insert(action, total);
    }

    sends
}

/// `require "V2_0/ElectricCore"` names `Common/V2_0/ElectricCore.lua`.
fn requires(script: &str) -> impl Iterator<Item = &str> {
    script.lines().filter_map(|line| {
        let name = line.trim().strip_prefix("require")?.trim();
        quoted(name)
    })
}

/// Each send's key expression with the function it sits in.
fn sites(text: &str) -> Vec<(&str, &str)> {
    const CALLS: [&str; 2] = ["AddQuestProgress(", "TLA_add_quest_progress("];

    let mut function = "";
    let mut found = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let declared = trimmed.strip_prefix("local ").unwrap_or(trimmed);
        if let Some(name) = declared.strip_prefix("function ") {
            function = name.split('(').next().unwrap_or_default().trim();
            continue;
        }

        for call in CALLS {
            for (at, _) in line.match_indices(call) {
                let args = &line[at + call.len()..];
                found.extend(last_arg(args).map(|key| (function, key)));
            }
        }
    }

    found
}

/// The last argument up to the call's closing paren: `context, "7329802")` gives `"7329802"`.
fn last_arg(args: &str) -> Option<&str> {
    let mut depth = 0;
    let mut last = 0;
    for (index, byte) in args.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b',' if depth == 0 => last = index + 1,
            b')' if depth == 0 => return Some(args[last..index].trim()),
            b')' => depth -= 1,
            _ => {}
        }
    }

    None
}

/// The group id of `scene3_group133001.lua`.
/// The digits a text starts with.
fn leading_number(text: &str) -> Option<u32> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());

    text[..end].parse().ok()
}

/// The groups named on a script's `RegisterDynamicGroup` lines.
fn registered_groups(script: &str) -> impl Iterator<Item = u32> {
    script
        .lines()
        .filter(|line| line.contains("ScriptLib.RegisterDynamicGroup"))
        .flat_map(|line| line.split(|c: char| !c.is_ascii_digit()))
        .filter(|digits| digits.len() == GROUP_ID_DIGITS)
        .filter_map(|digits| digits.parse().ok())
}

const GROUP_ID_DIGITS: usize = 9;

fn is_block(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.contains("_block") && name.ends_with(".lua"))
}

fn group_of(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let (_, id) = name.strip_suffix(".lua")?.split_once("_group")?;

    id.parse().ok()
}

/// Every `Common` script by its `require` name.
fn read_commons(
    dir: &Path,
    prefix: &str,
    commons: &mut BTreeMap<String, String>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        if path.is_dir() {
            read_commons(&path, &format!("{prefix}{name}/"), commons)?;
        } else if let Some(stem) = name.strip_suffix(".lua") {
            let text = fs::read(&path)?;
            commons.insert(
                format!("{prefix}{stem}"),
                String::from_utf8_lossy(&text).into_owned(),
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: u32 = 133001001;

    const SCRIPT: &str = r#"local base_info = {
	group_id = 133001001
}

local defs = {
	finish_key = "Q90101",
}

npcs = {
	{ config_id = 1004, npc_id = 12948, pos = { x = 1.000, y = 2.000, z = 3.000 } }
}

gadgets = {
	{ config_id = 1001, gadget_id = 70360001, pos = { x = 1.000, y = 2.000, z = 3.000 }, level = 1 },
	{ config_id = 1002, gadget_id = 70360002, pos = { x = 1.000, y = 2.000, z = 3.000 }, level = 1 }
}

triggers = {
	{ config_id = 1001003, name = "ANY_GADGET_DIE_1003", event = EventType.EVENT_ANY_GADGET_DIE, source = "", condition = "", action = "action_EVENT_ANY_GADGET_DIE_1003", trigger_count = 0 },
	{ config_id = 1001005, name = "GADGET_STATE_1005", event = EventType.EVENT_GADGET_STATE_CHANGE, source = "", condition = "", action = "action_EVENT_GADGET_STATE_1005" },
	{ config_id = 1001006, name = "GADGET_STATE_1006", event = EventType.EVENT_GADGET_STATE_CHANGE, source = "", condition = "", action = "action_EVENT_GADGET_STATE_1006", trigger_count = 2 }
}

function action_EVENT_ANY_GADGET_DIE_1003(context, evt)
	if 0 ~= ScriptLib.AddQuestProgress(context, "1330010011") then
		return -1
	end
	return 0
end

function action_EVENT_GADGET_STATE_1005(context, evt)
	ScriptLib.AddQuestProgress(context, "1330010012")
	-- ScriptLib.AddQuestProgress(context, "1330010013")
	ScriptLib.AddQuestProgress(context, defs.finish_key)
	return 0
end

function action_EVENT_GADGET_STATE_1006(context, evt)
	ScriptLib.AddQuestProgress(context, "1330010012")
	return 0
end

require "V2_0/Garden"
"#;

    const GARDEN: &str = r#"local smokes = {
	[1] = { smoke = 1, questParam = "smokeObserved1_73113", },
	[2] = { smoke = 2, questParam = "smokeObserved2_73113", },
}

function action_PlayEnd(context, evt)
	local questParam = "GardenFinish_" .. LevelInfo.QuestId
	ScriptLib.AddQuestProgress(context, questParam)
	ScriptLib.AddQuestProgress(context, defs.group_id .. "_finish")
	local smokeParam = smokes[evt.param1].questParam
	ScriptLib.AddQuestProgress(context, smokeParam)
	return 0
end
"#;

    const FARM: &str = r#"local FarmPlay = {
	SeedlingMSG = "SeedingCompleted",
}

function LF_CurFarmMSG(index)
	return tostring(FarmDic[index].quest).."_"..FarmPlay.SeedlingMSG
end

function action_Crop(context, evt)
	local questID = LF_CurFarmMSG(evt.param1)
	ScriptLib.AddQuestProgress(context, questID)
	return 0
end
"#;

    fn scanned() -> GroupScripts {
        let commons = BTreeMap::from([("V2_0/Garden".to_owned(), GARDEN.to_owned())]);
        let mut scripts = GroupScripts::default();
        scripts.add_group(GROUP, SCRIPT, &commons);

        scripts
    }

    #[test]
    fn a_config_under_gadgets_is_a_gadget_and_one_under_npcs_is_not() {
        let scripts = scanned();

        assert!(scripts.has_gadget(GROUP, 1001));
        assert!(scripts.has_gadget(GROUP, 1002));
        assert!(!scripts.has_gadget(GROUP, 1004));
        assert!(!scripts.has_gadget(133001002, 1001));
    }

    #[test]
    fn a_group_its_block_marks_waits_for_a_register_unless_a_script_makes_it() {
        let block = "groups = {\n\
                     \t{ id = 133001001, pos = { x = 0 }, dynamic_load = true },\n\
                     \t{ id = 133001002, area = 1, dynamic_load = true },\n\
                     \t{ id = 133001003, area = 1 },\n}\n";
        let register = "ScriptLib.RegisterDynamicGroup(context, 133001002)\n";
        let mut scripts = scanned();

        scripts.add_block(block);
        scripts.add_group(133001003, register, &BTreeMap::new());

        assert!(scripts.waits_for_register(GROUP));
        assert!(!scripts.waits_for_register(133001002));
        assert!(!scripts.waits_for_register(133001003));
    }

    /// A trigger without `trigger_count` fires once.
    #[test]
    fn a_key_s_sites_add_up_by_their_trigger_s_count() {
        let scripts = scanned();

        assert_eq!(scripts.sends("1330010011"), Sends::Unlimited);
        assert_eq!(scripts.sends("1330010012"), Sends::Times(3));
        assert_eq!(scripts.sends("1330010013"), Sends::Times(0));
        assert_eq!(scripts.senders("1330010012"), BTreeSet::from([GROUP]));
    }

    #[test]
    fn a_key_named_through_the_group_s_defs_or_its_id_is_a_literal_site() {
        let scripts = scanned();

        assert_eq!(scripts.sends("Q90101"), Sends::Times(1));
        assert_eq!(scripts.sends("133001001_finish"), Sends::Unlimited);
    }

    #[test]
    fn a_key_built_at_runtime_matches_the_text_around_it() {
        let scripts = scanned();

        assert_eq!(scripts.sends("GardenFinish_7310602"), Sends::Unlimited);
        assert_eq!(scripts.sends("GardenStart_7310602"), Sends::Times(0));
    }

    #[test]
    fn a_key_built_around_too_little_text_matches_only_the_ids_its_group_names() {
        let script = "local quests = { 4008514 }\n\
                      function action_done(context, evt)\n\
                      \tScriptLib.AddQuestProgress(context, \"Q\" .. current .. \"1\")\n\
                      end\n";
        let mut scripts = GroupScripts::default();

        scripts.add_group(GROUP, script, &BTreeMap::new());

        assert_eq!(scripts.sends("Q40085141"), Sends::Unlimited);
        assert_eq!(scripts.sends("Q7414401"), Sends::Times(0));
    }

    #[test]
    fn a_key_read_from_a_table_covers_every_value_of_its_field() {
        let scripts = scanned();

        assert_eq!(scripts.sends("smokeObserved1_73113"), Sends::Unlimited);
        assert_eq!(scripts.sends("smokeObserved2_73113"), Sends::Unlimited);
    }

    /// The scan can't follow a function's return, so the script's own chains stand in.
    #[test]
    fn a_key_a_function_returns_matches_the_chains_of_its_script() {
        let commons = BTreeMap::from([("V3_0/SumeruFarm".to_owned(), FARM.to_owned())]);
        let mut scripts = GroupScripts::default();
        scripts.add_group(GROUP, "require \"V3_0/SumeruFarm\"\n", &commons);

        assert_eq!(scripts.sends("73145_SeedingCompleted"), Sends::Unlimited);
        assert_eq!(scripts.sends("73145_Harvested"), Sends::Times(0));
    }
}
