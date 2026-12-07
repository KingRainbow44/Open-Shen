//! Schema lock files: what a build numbered, checked against the copy in the repository.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use crate::ir::{FieldType, Label, Role, Schema};

const BLESS_ENV: &str = "OPEN_SHEN_BLESS_LOCK";
const UNRESERVE_ENV: &str = "OPEN_SHEN_UNRESERVE_LOCK";
const ONE_CRATE: &str = "several crates can share a package, so run it with `-p <crate>`";

/// One break of the evolution rules between a checked-in lock and a build's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockViolation {
    FieldRemoved {
        message: String,
        number: u32,
    },
    ReservedReused {
        message: String,
        number: u32,
    },
    TypeChanged {
        message: String,
        number: u32,
        old: String,
        new: String,
    },
    LabelChanged {
        message: String,
        number: u32,
        old: String,
        new: String,
    },
    OneofChanged {
        message: String,
        number: u32,
    },
    EnumValueRemoved {
        enumeration: String,
        number: i32,
    },
    CommandIdReused {
        id: u16,
        old: String,
        new: String,
    },
    CommandRenumbered {
        name: String,
        old: u16,
        new: u16,
    },
}

impl fmt::Display for LockViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FieldRemoved { message, number } => {
                write!(
                    f,
                    "{message} field {number} vanished without a reserved line"
                )
            }
            Self::ReservedReused { message, number } => {
                write!(f, "{message} uses reserved number {number}")
            }
            Self::TypeChanged { message, number, old, new } => {
                write!(
                    f,
                    "{message} field {number} changed type from {old} to {new}"
                )
            }
            Self::LabelChanged { message, number, old, new } => {
                write!(
                    f,
                    "{message} field {number} changed label from {old} to {new}"
                )
            }
            Self::OneofChanged { message, number } => {
                write!(f, "{message} field {number} moved into or out of a oneof")
            }
            Self::EnumValueRemoved { enumeration, number } => {
                write!(f, "{enumeration} value {number} was removed")
            }
            Self::CommandIdReused { id, old, new } => {
                write!(f, "command id {id} of {old} is given to {new}")
            }
            Self::CommandRenumbered { name, old, new } => {
                write!(f, "command {name} moved from id {old} to {new}")
            }
        }
    }
}

/// Test helper: panics with the violations, or when the file is stale and blessing is off.
pub fn check(lock_path: &Path, generated: &str) {
    let on_disk = fs::read_to_string(lock_path).unwrap_or_default();
    let old = match std::env::var(UNRESERVE_ENV) {
        Ok(target) => unreserve(&on_disk, &target),
        Err(_) => on_disk.clone(),
    };

    let violations = compare(&old, generated);
    if !violations.is_empty() {
        let list: Vec<String> = violations.iter().map(ToString::to_string).collect();
        panic!(
            "{} cannot be blessed, the schema breaks the evolution rules:\n{}",
            lock_path.display(),
            list.join("\n")
        );
    }

    let blessed = bless(&old, generated);
    if blessed == on_disk {
        return;
    }

    if std::env::var(BLESS_ENV).is_ok_and(|value| value == "1") {
        fs::write(lock_path, blessed)
            .unwrap_or_else(|error| panic!("writing {}: {error}", lock_path.display()));
        return;
    }

    panic!(
        "{} is out of date; regenerate with {BLESS_ENV}=1 cargo test",
        lock_path.display()
    );
}

pub fn compare(old: &str, new: &str) -> Vec<LockViolation> {
    let new = Lock::parse(new);
    let old = Lock::parse(old).renamed_towards(&new);
    let mut violations = message_violations(&old, &new);
    violations.extend(enum_violations(&old, &new));
    violations.extend(command_violations(&old, &new));

    violations
}

/// Reports fields removed, retyped, relabelled or moved, and reserved numbers reused.
fn message_violations(old: &Lock, new: &Lock) -> Vec<LockViolation> {
    let mut violations = Vec::new();
    for (name, old_message) in &old.messages {
        let Some(new_message) = new.messages.get(name) else {
            continue;
        };

        for (number, old_field) in &old_message.fields {
            let number = *number;
            let message = name.clone();

            match new_message.fields.get(&number) {
                None if new_message.is_reserved(number) => {}
                None => violations.push(LockViolation::FieldRemoved { message, number }),
                Some(new_field) => {
                    if new_field.ty != old_field.ty {
                        violations.push(LockViolation::TypeChanged {
                            message,
                            number,
                            old: old_field.ty.clone(),
                            new: new_field.ty.clone(),
                        });
                    } else if new_field.label != old_field.label {
                        violations.push(LockViolation::LabelChanged {
                            message,
                            number,
                            old: old_field.label.clone(),
                            new: new_field.label.clone(),
                        });
                    } else if oneof_moved(old_message, new_message, number) {
                        violations.push(LockViolation::OneofChanged { message, number });
                    }
                }
            }
        }

        for number in new_message.fields.keys() {
            if old_message.is_reserved(*number) {
                violations
                    .push(LockViolation::ReservedReused { message: name.clone(), number: *number });
            }
        }
    }

    violations
}

/// Reports enum values removed since the old lock.
fn enum_violations(old: &Lock, new: &Lock) -> Vec<LockViolation> {
    let mut violations = Vec::new();
    for (name, old_values) in &old.enums {
        let Some(new_values) = new.enums.get(name) else {
            continue;
        };

        for number in old_values.keys() {
            if !new_values.contains_key(number) {
                violations.push(LockViolation::EnumValueRemoved {
                    enumeration: name.clone(),
                    number: *number,
                });
            }
        }
    }

    violations
}

/// Reports command ids reused for another message, and messages moved to another id.
fn command_violations(old: &Lock, new: &Lock) -> Vec<LockViolation> {
    let mut violations = Vec::new();
    for (id, new_command) in &new.commands {
        let old_command = match old.commands.get(id) {
            Some(old_command) if old_command == new_command => continue,
            Some(old_command) => old_command.clone(),
            None if old.reserved_commands.contains(id) => "retired".to_owned(),
            None => continue,
        };
        violations.push(LockViolation::CommandIdReused {
            id: *id,
            old: old_command,
            new: new_command.clone(),
        });
    }

    for (old_id, name) in &old.commands {
        let Some((new_id, _)) = new.commands.iter().find(|(_, new_name)| *new_name == name) else {
            continue;
        };
        if new_id != old_id {
            violations.push(LockViolation::CommandRenumbered {
                name: name.clone(),
                old: *old_id,
                new: *new_id,
            });
        }
    }

    violations
}

/// True when field `number` entered or left a oneof, or no longer shares one with the same fields.
fn oneof_moved(old: &MessageLock, new: &MessageLock, number: u32) -> bool {
    fn oneof(message: &MessageLock, field: u32) -> Option<&str> {
        message.fields.get(&field)?.oneof.as_deref()
    }
    let shares = |message: &MessageLock, other: u32| {
        oneof(message, number).is_some() && oneof(message, number) == oneof(message, other)
    };
    if oneof(old, number).is_some() != oneof(new, number).is_some() {
        return true;
    }

    old.fields
        .keys()
        .filter(|other| **other != number && new.fields.contains_key(other))
        .any(|other| shares(old, *other) != shares(new, *other))
}

/// Frees `<package>.<Message>.<number>` in `old`.
///
/// Never frees a number a removed field wrote.
pub(crate) fn unreserve(old: &str, target: &str) -> String {
    let parsed = target
        .rsplit_once('.')
        .and_then(|(name, number)| Some((name, number.parse::<u32>().ok()?)));
    let Some((name, number)) = parsed else {
        panic!("{UNRESERVE_ENV} `{target}` is not <package>.<Message>.<number>");
    };

    let mut lock = Lock::parse(old);
    let package = format!("{}.", lock.package);
    let Some(message_name) = name.strip_prefix(&package) else {
        return old.to_owned();
    };

    let Some(message) = lock.messages.get_mut(message_name) else {
        panic!(
            "{UNRESERVE_ENV}: the {} lock has no message {message_name}; {ONE_CRATE}",
            lock.package
        );
    };

    if !message.is_reserved(number) {
        panic!("{UNRESERVE_ENV}: {message_name} does not reserve {number}; {ONE_CRATE}");
    }

    message.reserved = message
        .reserved
        .iter()
        .flat_map(|&(start, end)| {
            if (start..=end).contains(&number) {
                let below = (start < number).then(|| (start, number - 1));
                [below, (number < end).then(|| (number + 1, end))]
            } else {
                [Some((start, end)), None]
            }
        })
        .flatten()
        .collect();

    message.reserved.sort_unstable();
    message.reserved.dedup();

    lock.render()
}

/// The lock `check` wants on disk: `new`, keeping every reserved line and retired command of `old`.
pub(crate) fn bless(old: &str, new: &str) -> String {
    let mut lock = Lock::parse(new);
    let old = Lock::parse(old).renamed_towards(&lock);
    for (name, old_message) in old.messages {
        if let Some(message) = lock.messages.get_mut(&name) {
            for range in old_message.reserved {
                if !message.reserved.contains(&range) {
                    message.reserved.push(range);
                }
            }
            message.reserved.sort_unstable();
        }
    }

    lock.reserved_commands.extend(old.reserved_commands);
    for id in old.commands.keys() {
        if !lock.commands.contains_key(id) {
            lock.reserved_commands.insert(*id);
        }
    }

    lock.render()
}

pub(crate) fn render(schema: &Schema) -> String {
    let mut lock = Lock { package: schema.package.clone(), ..Lock::default() };
    for message in schema.messages.iter().filter(|m| m.role != Role::Common) {
        if let Some(id) = message.command_id {
            lock.commands.insert(id, message.dotted.clone());
        }

        let mut entry = MessageLock {
            reserved: message.reserved.clone(),
            ..MessageLock::default()
        };

        for field in &message.fields {
            let (ty, label) = match &field.ty {
                FieldType::Map { key, value } => (
                    format!("map<{},{}>", key.proto_name(), type_name(schema, value)),
                    "repeated",
                ),
                ty => (type_name(schema, ty), label_name(field.label)),
            };
            entry.fields.insert(
                field.number,
                FieldLock {
                    name: field.proto_name.clone(),
                    ty,
                    label: label.to_owned(),
                    oneof: field
                        .oneof
                        .map(|index| message.oneofs[index].proto_name.clone()),
                },
            );
        }

        lock.messages.insert(message.dotted.clone(), entry);
    }

    for enumeration in schema.enums.iter().filter(|e| e.role != Role::Common) {
        let values = lock.enums.entry(enumeration.dotted.clone()).or_default();
        for value in &enumeration.values {
            values
                .entry(value.number)
                .or_default()
                .push(value.proto_name.clone());
        }
    }

    lock.render()
}

fn type_name(schema: &Schema, ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(scalar) => scalar.proto_name().to_owned(),
        FieldType::Enum(id) => schema.enumeration(*id).dotted.clone(),
        FieldType::Message(id) => schema.message(*id).dotted.clone(),
        FieldType::Map { value, .. } => type_name(schema, value),
    }
}

fn label_name(label: Label) -> &'static str {
    match label {
        Label::Implicit => "implicit",
        Label::Optional => "optional",
        Label::Repeated => "repeated",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Lock {
    package: String,
    commands: BTreeMap<u16, String>,
    reserved_commands: BTreeSet<u16>,
    messages: BTreeMap<String, MessageLock>,
    /// Number to every name it carries.
    enums: BTreeMap<String, BTreeMap<i32, Vec<String>>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct MessageLock {
    fields: BTreeMap<u32, FieldLock>,
    /// Inclusive ranges.
    reserved: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FieldLock {
    name: String,
    ty: String,
    label: String,
    oneof: Option<String>,
}

impl MessageLock {
    fn is_reserved(&self, number: u32) -> bool {
        self.reserved
            .iter()
            .any(|(start, end)| (*start..=*end).contains(&number))
    }

    fn lines(&self) -> Vec<(u32, String)> {
        let mut lines: Vec<(u32, String)> = self
            .fields
            .iter()
            .map(|(number, field)| {
                let oneof = field
                    .oneof
                    .as_ref()
                    .map(|name| format!(" oneof {name}"))
                    .unwrap_or_default();
                let line = format!(
                    "  field {number} {} {} {}{oneof}",
                    field.name, field.ty, field.label
                );

                (*number, line)
            })
            .collect();

        for (start, end) in &self.reserved {
            let line = if start == end {
                format!("  reserved {start}")
            } else {
                format!("  reserved {start}-{end}")
            };
            lines.push((*start, line));
        }

        lines.sort();

        lines
    }
}

impl Lock {
    fn parse(text: &str) -> Self {
        let mut lock = Self::default();
        let mut message: Option<String> = None;
        let mut enumeration: Option<String> = None;
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[..] {
                ["#", package, ..] => {
                    lock.package = package.trim_end_matches(';').to_owned();
                }
                ["command", id, name] => {
                    if let Ok(id) = id.parse() {
                        lock.commands.insert(id, name.to_owned());
                    }
                }
                ["reserved", "command", id] => {
                    if let Ok(id) = id.parse() {
                        lock.reserved_commands.insert(id);
                    }
                }
                ["message", name] => {
                    lock.messages.entry(name.to_owned()).or_default();
                    message = Some(name.to_owned());
                    enumeration = None;
                }
                ["enum", name] => {
                    lock.enums.entry(name.to_owned()).or_default();
                    enumeration = Some(name.to_owned());
                    message = None;
                }
                ["field", number, name, ty, label, ref rest @ ..] => {
                    let (Some(owner), Ok(number)) = (&message, number.parse()) else {
                        continue;
                    };

                    let oneof = match rest {
                        ["oneof", oneof] => Some((*oneof).to_owned()),
                        _ => None,
                    };

                    let field = FieldLock {
                        name: name.to_owned(),
                        ty: ty.to_owned(),
                        label: label.to_owned(),
                        oneof,
                    };

                    let entry = lock
                        .messages
                        .get_mut(owner)
                        .expect("opened by its message line");
                    entry.fields.insert(number, field);
                }
                ["reserved", range] => {
                    let Some(owner) = &message else {
                        continue;
                    };

                    let (start, end) = range.split_once('-').unwrap_or((range, range));
                    if let (Ok(start), Ok(end)) = (start.parse(), end.parse()) {
                        let entry = lock
                            .messages
                            .get_mut(owner)
                            .expect("opened by its message line");
                        entry.reserved.push((start, end));
                    }
                }
                ["value", number, name] => {
                    let (Some(owner), Ok(number)) = (&enumeration, number.parse()) else {
                        continue;
                    };
                    let values = lock.enums.get_mut(owner).expect("opened by its enum line");
                    values.entry(number).or_default().push(name.to_owned());
                }
                _ => {}
            }
        }

        lock
    }

    fn render(&self) -> String {
        let mut out = format!(
            "# {}; regenerate with {BLESS_ENV}=1 cargo test\n",
            self.package
        );
        let ids: BTreeSet<u16> = self
            .commands
            .keys()
            .chain(&self.reserved_commands)
            .copied()
            .collect();
        for id in ids {
            match self.commands.get(&id) {
                Some(name) => out.push_str(&format!("command {id} {name}\n")),
                None => out.push_str(&format!("reserved command {id}\n")),
            }
        }

        for (name, message) in &self.messages {
            out.push_str(&format!("message {name}\n"));
            for (_, line) in message.lines() {
                out.push_str(&line);
                out.push('\n');
            }
        }

        for (name, values) in &self.enums {
            out.push_str(&format!("enum {name}\n"));
            for (number, names) in values {
                for value in names {
                    out.push_str(&format!("  value {number} {value}\n"));
                }
            }
        }

        out
    }

    /// Renames each vanished message or enum whose lines reappear under exactly one new name.
    fn renamed_towards(mut self, new: &Lock) -> Self {
        let mut renames: BTreeMap<String, String> = BTreeMap::new();
        let body = |message: &MessageLock| -> Vec<String> {
            message.lines().into_iter().map(|(_, line)| line).collect()
        };

        for (name, message) in &self.messages {
            if new.messages.contains_key(name) {
                continue;
            }

            let candidates: Vec<&String> = new
                .messages
                .iter()
                .filter(|(other, other_message)| {
                    !self.messages.contains_key(*other) && body(other_message) == body(message)
                })
                .map(|(other, _)| other)
                .collect();

            if let [only] = candidates[..] {
                renames.insert(name.clone(), only.clone());
            }
        }

        for (name, values) in &self.enums {
            if new.enums.contains_key(name) {
                continue;
            }

            let candidates: Vec<&String> = new
                .enums
                .iter()
                .filter(|(other, other_values)| {
                    !self.enums.contains_key(*other) && *other_values == values
                })
                .map(|(other, _)| other)
                .collect();

            if let [only] = candidates[..] {
                renames.insert(name.clone(), only.clone());
            }
        }

        if renames.is_empty() {
            return self;
        }

        let rename = |name: &str| {
            renames
                .get(name)
                .cloned()
                .unwrap_or_else(|| name.to_owned())
        };

        self.messages = std::mem::take(&mut self.messages)
            .into_iter()
            .map(|(name, mut message)| {
                for field in message.fields.values_mut() {
                    field.ty = rename_type(&field.ty, &rename);
                }
                (rename(&name), message)
            })
            .collect();

        self.enums = std::mem::take(&mut self.enums)
            .into_iter()
            .map(|(name, values)| (rename(&name), values))
            .collect();
        for name in self.commands.values_mut() {
            *name = rename(name);
        }

        self
    }
}

/// `map<uint32,Point>` follows a rename of `Point` too.
fn rename_type(ty: &str, rename: &impl Fn(&str) -> String) -> String {
    match ty
        .strip_prefix("map<")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        Some(inner) => {
            let (key, value) = inner.split_once(',').unwrap_or((inner, ""));
            format!("map<{key},{}>", rename(value))
        }
        None => rename(ty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::base;

    const HEADER: &str = "# open_shen.proto; regenerate with OPEN_SHEN_BLESS_LOCK=1 cargo test\n";

    fn lock(body: &str) -> String {
        format!("{HEADER}{body}")
    }

    #[test]
    fn lock_renders_fields_sorted_by_message_and_number() {
        let (schema, _) = base(
            "message Zeta { uint32 b = 2; repeated string a = 1; reserved 5, 7 to 9; }\n\
             message Alpha { option (open_shen.command) = 3; map<uint32, Zeta> m = 4;\n\
             oneof pick { Kind k = 1; Zeta z = 2; } optional int64 o = 3; }\n\
             enum Kind { KIND_NONE = 0; KIND_TWO = 2; KIND_ONE = 1; }",
        );
        assert_eq!(
            render(&schema.unwrap()),
            lock(
                "command 3 Alpha\n\
                 message Alpha\n\
                 \x20 field 1 k Kind implicit oneof pick\n\
                 \x20 field 2 z Zeta implicit oneof pick\n\
                 \x20 field 3 o int64 optional\n\
                 \x20 field 4 m map<uint32,Zeta> repeated\n\
                 message Zeta\n\
                 \x20 field 1 a string repeated\n\
                 \x20 field 2 b uint32 implicit\n\
                 \x20 reserved 5\n\
                 \x20 reserved 7-9\n\
                 enum Kind\n\
                 \x20 value 0 KIND_NONE\n\
                 \x20 value 1 KIND_ONE\n\
                 \x20 value 2 KIND_TWO\n"
            )
        );
    }

    const OLD: &str = "command 1 PingReq\nmessage PingReq\n  field 1 seq uint32 implicit\n  field 2 at Point implicit\nmessage Point\n  field 1 x float implicit\nenum Kind\n  value 0 KIND_NONE\n  value 1 KIND_ONE\n";

    #[test]
    fn lock_compare_accepts_an_added_field_and_a_renamed_field() {
        let new = lock(&OLD.replace("seq uint32", "sequence uint32").replace(
            "  field 2 at Point implicit\n",
            "  field 2 at Point implicit\n  field 3 extra string implicit\n",
        ));
        assert_eq!(compare(&lock(OLD), &new), []);
        assert_eq!(bless(&lock(OLD), &new), new);
    }

    #[test]
    fn lock_compare_rejects_a_renumbered_field() {
        let new = lock(&OLD.replace("field 1 seq", "field 3 seq"));
        assert_eq!(
            compare(&lock(OLD), &new),
            [LockViolation::FieldRemoved { message: "PingReq".to_owned(), number: 1 }]
        );
        let reserved = lock(&OLD.replace("  field 1 seq uint32 implicit\n", "  reserved 1\n"));
        assert_eq!(compare(&lock(OLD), &reserved), []);
    }

    #[test]
    fn lock_compare_rejects_a_changed_type_or_label() {
        let typed = lock(&OLD.replace("seq uint32", "seq uint64"));
        assert!(matches!(
            compare(&lock(OLD), &typed)[..],
            [LockViolation::TypeChanged { .. }]
        ));
        let labelled = lock(&OLD.replace("seq uint32 implicit", "seq uint32 repeated"));
        assert!(matches!(
            compare(&lock(OLD), &labelled)[..],
            [LockViolation::LabelChanged { .. }]
        ));
        let oneof = lock(&OLD.replace("seq uint32 implicit", "seq uint32 implicit oneof o"));
        assert!(matches!(
            compare(&lock(OLD), &oneof)[..],
            [LockViolation::OneofChanged { .. }]
        ));
        let removed = lock(&OLD.replace("  value 1 KIND_ONE\n", ""));
        assert!(matches!(
            compare(&lock(OLD), &removed)[..],
            [LockViolation::EnumValueRemoved { .. }]
        ));
    }

    #[test]
    fn lock_compare_rejects_reuse_of_a_reserved_number() {
        let old = lock(&OLD.replace(
            "  field 1 x float implicit\n",
            "  field 1 x float implicit\n  reserved 4-6\n",
        ));
        let new = lock(&OLD.replace(
            "  field 1 x float implicit\n",
            "  field 1 x float implicit\n  field 5 z float implicit\n",
        ));
        assert_eq!(
            compare(&old, &new),
            [LockViolation::ReservedReused { message: "Point".to_owned(), number: 5 }]
        );
        let dropped_reserved = lock(OLD);
        assert_eq!(compare(&old, &dropped_reserved), []);
        assert_eq!(bless(&old, &dropped_reserved), old);
    }

    #[test]
    fn lock_compare_rejects_reuse_of_a_retired_command_id() {
        let removed = lock(&OLD.replace("command 1 PingReq\n", ""));
        assert_eq!(compare(&lock(OLD), &removed), []);
        let blessed = bless(&lock(OLD), &removed);
        assert!(blessed.contains("reserved command 1\n"), "{blessed}");
        let reused = lock(&OLD.replace("command 1 PingReq\n", "command 1 Point\n"));
        assert_eq!(
            compare(&blessed, &reused),
            [LockViolation::CommandIdReused {
                id: 1,
                old: "retired".to_owned(),
                new: "Point".to_owned()
            }]
        );
        assert!(matches!(
            compare(&lock(OLD), &reused)[..],
            [LockViolation::CommandIdReused { id: 1, .. }]
        ));
    }

    #[test]
    fn lock_compare_rejects_a_command_given_a_new_id() {
        let renumbered = lock(&OLD.replace("command 1 PingReq\n", "command 2 PingReq\n"));
        assert_eq!(
            compare(&lock(OLD), &renumbered),
            [LockViolation::CommandRenumbered { name: "PingReq".to_owned(), old: 1, new: 2 }]
        );
    }

    #[test]
    fn lock_compare_rejects_a_field_moved_between_oneofs() {
        let two = "  field 1 seq uint32 implicit oneof o\n  field 2 at Point implicit oneof o\n";
        let old = lock(&OLD.replace(
            "  field 1 seq uint32 implicit\n  field 2 at Point implicit\n",
            two,
        ));
        let renamed = lock(&OLD.replace(
            "  field 1 seq uint32 implicit\n  field 2 at Point implicit\n",
            &two.replace("oneof o", "oneof p"),
        ));
        assert_eq!(compare(&old, &renamed), []);
        let split = lock(&OLD.replace(
            "  field 1 seq uint32 implicit\n  field 2 at Point implicit\n",
            "  field 1 seq uint32 implicit oneof o\n  field 2 at Point implicit oneof p\n",
        ));
        assert!(matches!(
            compare(&old, &split)[..],
            [
                LockViolation::OneofChanged { .. },
                LockViolation::OneofChanged { .. }
            ]
        ));
    }

    fn with_point_line(line: &str) -> String {
        lock(&OLD.replace(
            "  field 1 x float implicit\n",
            &format!("  field 1 x float implicit\n{line}"),
        ))
    }

    #[test]
    fn unreserve_frees_a_reserved_number_for_a_new_field() {
        let old = with_point_line("  reserved 2\n");
        let new = with_point_line("  field 2 y float implicit\n");
        assert_eq!(
            compare(&old, &new),
            [LockViolation::ReservedReused { message: "Point".to_owned(), number: 2 }]
        );

        let freed = unreserve(&old, "open_shen.proto.Point.2");
        assert_eq!(freed, lock(OLD));
        assert_eq!(compare(&freed, &new), []);
        assert_eq!(bless(&freed, &new), new);
    }

    #[test]
    fn unreserve_splits_a_reserved_range_around_the_number() {
        let old = with_point_line("  reserved 4-6\n");
        assert_eq!(
            unreserve(&old, "open_shen.proto.Point.5"),
            with_point_line("  reserved 4\n  reserved 6\n")
        );
        assert_eq!(
            unreserve(&old, "open_shen.proto.Point.4"),
            with_point_line("  reserved 5-6\n")
        );
    }

    #[test]
    fn unreserve_splits_every_range_holding_the_number() {
        let old = with_point_line("  reserved 4-6\n  reserved 4-7\n");
        assert_eq!(
            unreserve(&old, "open_shen.proto.Point.5"),
            with_point_line("  reserved 4\n  reserved 6\n  reserved 6-7\n")
        );
    }

    #[test]
    fn unreserve_leaves_a_lock_of_another_package_alone() {
        let old = with_point_line("  reserved 2\n");
        assert_eq!(unreserve(&old, "open_shen.world_group.Point.2"), old);
        assert_eq!(unreserve("", "open_shen.proto.Point.2"), "");
    }

    #[test]
    #[should_panic(expected = "does not reserve 2")]
    fn unreserve_refuses_a_number_the_message_does_not_reserve() {
        unreserve(&lock(OLD), "open_shen.proto.Point.2");
    }

    #[test]
    #[should_panic(expected = "has no message Vector")]
    fn unreserve_refuses_a_message_the_lock_lacks() {
        unreserve(&lock(OLD), "open_shen.proto.Vector.2");
    }

    #[test]
    #[should_panic(expected = "is not <package>.<Message>.<number>")]
    fn unreserve_refuses_a_target_without_a_number() {
        unreserve(&lock(OLD), "open_shen.proto.Point");
    }

    #[test]
    fn lock_compare_treats_an_identical_renamed_message_as_a_rename() {
        let new = lock(
            &OLD.replace("message Point\n", "message Vector\n")
                .replace("at Point implicit", "at Vector implicit"),
        );
        assert_eq!(compare(&lock(OLD), &new), []);
        let changed = lock(
            &OLD.replace("at Point implicit", "at Vector implicit")
                .replace("message Point\n", "message Vector\n")
                .replace("x float", "x double"),
        );
        assert!(matches!(
            compare(&lock(OLD), &changed)[..],
            [LockViolation::TypeChanged { .. }]
        ));
    }
}
