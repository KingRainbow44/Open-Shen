//! Loads one version's `.proto` files at runtime, correlated onto the base descriptor set.

use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use open_shen_protobuf::Mask;
use open_shen_protobuf::reflect::{
    DescriptorSet, EnumDescriptor, FieldDescriptor, FieldKind, FieldRule, LoadedSchema,
    MessageDescriptor,
};
use protox::prost_reflect::{self, DescriptorPool, Kind};

use crate::CompileError;
use crate::correlate::{self, BaseView, Leaf, Pairing, Shape, ViewField, ViewMessage, ViewPayload};
use crate::diag::{Diagnostic, DiagnosticKind, Diagnostics, Scope, Severity};
use crate::ir::{MessageId, Scalar, dotted_name};
use crate::load::{self, SourceFile};
use crate::names::{enum_constant, strip_marker};

pub struct LoadOutcome {
    /// For the version crate's `install_schema`.
    pub schema: LoadedSchema,
    pub report: LoadReport,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// What a build's report file would list for these files.
    pub warnings: Vec<Diagnostic>,
    /// Version fields with no base counterpart, which land in `unknown_fields`.
    pub unpaired_fields: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Read(#[from] CompileError),
    #[error("refused: {}", list(errors))]
    Refused { errors: Vec<Diagnostic> },
}

fn list(errors: &[Diagnostic]) -> String {
    let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
    lines.join("; ")
}

/// The version crate a load replaces: what it left out stays as it was compiled.
pub struct CompiledVersion<'a> {
    pub name: &'a str,
    /// The version crate's `DESCRIPTORS`, parallel to base.
    pub set: &'a DescriptorSet,
    /// The version crate's `FIRST_PACKETS` as (base `command` number, compiled cmd id).
    pub first_packets: &'a [(u16, u16)],
}

/// Pairs `version_dir` with `base` by the build's rules.
///
/// `shared_files` is base's `SHARED_FILES`.
pub fn load_version_schema(
    base: &DescriptorSet,
    shared_files: &[(&str, &str)],
    compiled: &CompiledVersion<'_>,
    version_dir: &Path,
) -> Result<LoadOutcome, LoadError> {
    let version = compiled.name;
    let (version_files, _) = load::read_proto_dir(version_dir)?;
    let shared: Vec<SourceFile> = shared_files
        .iter()
        .map(|(name, text)| SourceFile { name: (*name).to_owned(), text: (*text).to_owned() })
        .collect();
    let mut diags = Diagnostics::new(Scope::Version(version.to_owned()));
    let loaded = if version_files.is_empty() {
        let text = format!("{version}: no .proto files in the directory");
        diags.error(
            DiagnosticKind::Manifest,
            &version_dir.display().to_string(),
            text,
        );

        None
    } else {
        load(base, compiled, &shared, &version_files, &mut diags)
    };

    let (errors, warnings): (Vec<Diagnostic>, Vec<Diagnostic>) = diags
        .list
        .into_iter()
        .partition(|diagnostic| diagnostic.severity == Severity::Error);

    match loaded {
        Some((schema, unpaired_fields)) if errors.is_empty() => Ok(LoadOutcome {
            schema,
            report: LoadReport { warnings, unpaired_fields },
        }),
        _ => Err(LoadError::Refused { errors }),
    }
}

fn load(
    base: &DescriptorSet,
    compiled: &CompiledVersion<'_>,
    shared: &[SourceFile],
    version_files: &[SourceFile],
    diags: &mut Diagnostics,
) -> Option<(LoadedSchema, usize)> {
    let shared_pool = load::compile(shared, &[], diags)?;
    let pool = load::compile(version_files, shared, diags)?;
    let shared_names: HashSet<String> = shared_pool
        .all_messages()
        .map(|message| dotted_name(message.full_name(), message.package_name()))
        .collect();
    let view = view_of_set(base, &shared_names);
    let names: HashSet<String> = version_files.iter().map(|file| file.name.clone()).collect();
    let pairing = correlate::correlate(&view, &pool, &names, diags);
    check_first_packets(base, compiled, &pairing, diags);
    let unpaired_fields = pairing.numbering.unpaired_fields;
    let files = Files {
        version: names,
        shared: shared.iter().map(|file| file.name.clone()).collect(),
    };

    Some((
        loaded_schema(base, compiled.set, &view, &pairing, &pool, &files),
        unpaired_fields,
    ))
}

/// A first packet with no cmd id once installed could never select the version.
fn check_first_packets(
    base: &DescriptorSet,
    compiled: &CompiledVersion<'_>,
    pairing: &Pairing,
    diags: &mut Diagnostics,
) {
    let taken = |cmd_id: u16| {
        pairing.numbering.cmd_ids.values().any(|&id| id == cmd_id)
            || pairing
                .version_only_commands
                .iter()
                .any(|&(_, id)| id == cmd_id)
    };

    for &(command, cmd_id) in compiled.first_packets {
        let index = base
            .messages
            .iter()
            .position(|message| message.command == Some(command))
            .expect("first packets are base commands");
        // Left without an id, it keeps the compiled one unless the load gave that away.
        if pairing.numbering.cmd_ids.contains_key(&MessageId(index)) || !taken(cmd_id) {
            continue;
        }

        let name = &base.messages[index].name;
        let text = format!("{}: first packet {name} has no cmd id", compiled.name);
        diags.error(DiagnosticKind::Manifest, "protocol.toml", text);
    }
}

/// File names of the version directory and of the shared base files it may import.
struct Files {
    version: HashSet<String>,
    shared: HashSet<String>,
}

fn simple_name(dotted: &str) -> &str {
    dotted.rsplit('.').next().unwrap_or(dotted)
}

/// The view `correlate` reads.
///
/// Shared messages are those the shared files define.
fn view_of_set(base: &DescriptorSet, shared_names: &HashSet<String>) -> BaseView {
    let index_of: HashMap<&str, usize> = base
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| (message.name.as_ref(), index))
        .collect();
    let messages = base
        .messages
        .iter()
        .map(|message| ViewMessage {
            dotted: message.name.to_string(),
            name: simple_name(&message.name).to_owned(),
            parent: message
                .name
                .rsplit_once('.')
                .and_then(|(parent, _)| index_of.get(parent).copied()),
            shared: shared_names.contains(message.name.as_ref()),
            command: message.command.is_some(),
            fields: message
                .fields
                .iter()
                .map(|field| view_field(base, field))
                .collect(),
        })
        .collect();

    BaseView { messages }
}

fn view_field(base: &DescriptorSet, field: &FieldDescriptor) -> ViewField {
    let value = match field.kind {
        FieldKind::Enum(index) => {
            Leaf::Enum(simple_name(&base.enums[index as usize].name).to_owned())
        }
        FieldKind::Message(index) => {
            Leaf::Message(simple_name(&base.messages[index as usize].name).to_owned())
        }
        scalar => Leaf::Scalar(scalar_of(scalar)),
    };
    let (repeated, map_key) = match field.rule {
        FieldRule::Repeated => (true, None),
        FieldRule::Map { key } => (false, Some(scalar_of(key))),
        FieldRule::Implicit | FieldRule::Optional => (false, None),
    };

    ViewField {
        name: field.name.to_string(),
        alts: field.alts.iter().map(ToString::to_string).collect(),
        shape: Shape { repeated, map_key, value },
        referent: match field.kind {
            FieldKind::Message(index) => Some(index as usize),
            _ => None,
        },
        payload: field.payload.as_ref().map(|payload| ViewPayload {
            selector: usize::from(payload.selector),
            messages: payload.messages.iter().map(|&(_, m)| m as usize).collect(),
        }),
    }
}

/// Paired messages take the version's numbers, unpaired the compiled ones, shared base's.
fn loaded_schema(
    base: &DescriptorSet,
    compiled: &DescriptorSet,
    view: &BaseView,
    pairing: &Pairing,
    pool: &DescriptorPool,
    files: &Files,
) -> LoadedSchema {
    let mut set = compiled.clone();
    renumber(&mut set, base, view, pairing);

    let appended = Appended::new(base, pairing, pool, files);
    appended.push_into(&mut set);
    let mut cmd_ids: Vec<(u32, u16)> = pairing
        .numbering
        .cmd_ids
        .iter()
        .map(|(id, &cmd_id)| (id.0 as u32, cmd_id))
        .collect();
    for (name, cmd_id) in &pairing.version_only_commands {
        if let Some(&index) = appended.message_index.get(name.as_str()) {
            cmd_ids.push((index, *cmd_id));
        }
    }

    cmd_ids.sort_unstable();

    LoadedSchema { set, cmd_ids }
}

/// Gives paired messages the version's numbers and shared ones base's, and trims payload targets.
fn renumber(set: &mut DescriptorSet, base: &DescriptorSet, view: &BaseView, pairing: &Pairing) {
    let kept = |index: usize| {
        view.messages[index].shared || pairing.paired.contains_key(&MessageId(index))
    };

    for (index, message) in set.messages.to_mut().iter_mut().enumerate() {
        let shared = view.messages[index].shared;
        let numbers = pairing.numbering.messages.get(&MessageId(index));

        for (field_index, field) in message.fields.to_mut().iter_mut().enumerate() {
            if shared {
                field.number = base.messages[index].fields[field_index].number;
                field.mask = None;
            } else if let Some(numbers) = numbers {
                let wire = numbers.fields[field_index].as_ref();
                field.number = wire.map_or(0, |wire| wire.number);
                // Leaked: `Mask` holds a static slice, and a load is a rare operator action.
                field.mask = wire
                    .and_then(|wire| wire.mask.clone())
                    .map(|steps| Mask::new(Vec::leak(steps)));
            }

            if let Some(payload) = &mut field.payload {
                let base_payload = base.messages[index].fields[field_index].payload.as_ref();
                let targets = base_payload.expect("version sets keep base's payload fields");
                let messages = targets
                    .messages
                    .iter()
                    .filter(|entry| kept(entry.1 as usize) || payload.messages.contains(entry))
                    .copied()
                    .collect();
                payload.messages = Cow::Owned(messages);
            }
        }
    }
}

/// Version messages and enums base lacks, numbered after base's own.
struct Appended {
    messages: Vec<prost_reflect::MessageDescriptor>,
    enums: Vec<prost_reflect::EnumDescriptor>,
    /// Every version and shared message by full name: its index in the loaded set.
    message_index: HashMap<String, u32>,
    enum_index: HashMap<String, u32>,
}

impl Appended {
    fn new(base: &DescriptorSet, pairing: &Pairing, pool: &DescriptorPool, files: &Files) -> Self {
        let base_messages: HashMap<&str, u32> = base
            .messages
            .iter()
            .enumerate()
            .map(|(index, message)| (message.name.as_ref(), index as u32))
            .collect();
        let base_enums: HashMap<&str, u32> = base
            .enums
            .iter()
            .enumerate()
            .map(|(index, enumeration)| (enumeration.name.as_ref(), index as u32))
            .collect();
        let mut message_index: HashMap<String, u32> = pairing
            .paired
            .iter()
            .map(|(id, version)| (version.full_name().to_owned(), id.0 as u32))
            .collect();
        let mut enum_index = HashMap::new();
        let mut messages = Vec::new();
        for message in pool.all_messages().filter(|m| !m.is_map_entry()) {
            let full_name = message.full_name().to_owned();
            let file = message.parent_file();
            if files.version.contains(file.name()) {
                if let Entry::Vacant(slot) = message_index.entry(full_name) {
                    slot.insert((base.messages.len() + messages.len()) as u32);
                    messages.push(message);
                }
            } else if files.shared.contains(file.name())
                && let Some(&index) =
                    base_messages.get(dotted_name(&full_name, message.package_name()).as_str())
            {
                message_index.insert(full_name, index);
            }
        }

        let used = enums_used_by(&messages);
        let mut enums = Vec::new();
        for enumeration in pool.all_enums() {
            let full_name = enumeration.full_name().to_owned();
            let file = enumeration.parent_file();
            if files.version.contains(file.name()) {
                if used.contains(&full_name) {
                    let index = (base.enums.len() + enums.len()) as u32;
                    enum_index.insert(full_name, index);
                    enums.push(enumeration);
                }
            } else if files.shared.contains(file.name())
                && let Some(&index) =
                    base_enums.get(dotted_name(&full_name, enumeration.package_name()).as_str())
            {
                enum_index.insert(full_name, index);
            }
        }

        Self { messages, enums, message_index, enum_index }
    }

    fn push_into(&self, set: &mut DescriptorSet) {
        for message in &self.messages {
            set.messages.to_mut().push(self.message(message));
        }

        for enumeration in &self.enums {
            let name = strip_marker(enumeration.name());
            let values = enumeration
                .values()
                .map(|value| {
                    let constant = enum_constant(name, value.name());
                    let constant = constant.trim_start_matches("r#").to_owned();

                    (value.number(), Cow::Owned(constant))
                })
                .collect();

            set.enums.to_mut().push(EnumDescriptor {
                name: Cow::Owned(dotted_name(
                    enumeration.full_name(),
                    enumeration.package_name(),
                )),
                values: Cow::Owned(values),
            });
        }
    }

    /// Decodes for the inspector only: no masks, entity ids or payloads.
    fn message(&self, message: &prost_reflect::MessageDescriptor) -> MessageDescriptor {
        let oneofs: Vec<String> = message
            .oneofs()
            .filter(|oneof| !oneof.is_synthetic())
            .map(|oneof| oneof.full_name().to_owned())
            .collect();
        let mut fields = Vec::new();
        for field in message.fields() {
            let (value_kind, rule) = if field.is_map() {
                let Kind::Message(entry) = field.kind() else {
                    unreachable!("map fields are entry messages");
                };

                let key = self.kind(&entry.map_entry_key_field().kind());
                let value = self.kind(&entry.map_entry_value_field().kind());
                let Some(key) = key else { continue };

                (value, FieldRule::Map { key })
            } else if field.is_list() {
                (self.kind(&field.kind()), FieldRule::Repeated)
            } else if field.field_descriptor_proto().proto3_optional() {
                (self.kind(&field.kind()), FieldRule::Optional)
            } else {
                (self.kind(&field.kind()), FieldRule::Implicit)
            };

            // A referent outside the version and shared files (a google type) stays unknown.
            let Some(kind) = value_kind else { continue };
            let oneof = field.containing_oneof().and_then(|oneof| {
                let position = oneofs.iter().position(|name| name == oneof.full_name())?;
                u16::try_from(position).ok()
            });

            fields.push(FieldDescriptor {
                name: Cow::Owned(strip_marker(field.name()).to_owned()),
                alts: Cow::Borrowed(&[]),
                number: field.number(),
                kind,
                rule,
                oneof,
                mask: None,
                entity_id: false,
                payload: None,
            });
        }

        MessageDescriptor {
            name: Cow::Owned(dotted_name(message.full_name(), message.package_name())),
            command: None,
            shared: false,
            fields: Cow::Owned(fields),
        }
    }

    fn kind(&self, kind: &Kind) -> Option<FieldKind> {
        match kind {
            Kind::Message(message) => self
                .message_index
                .get(message.full_name())
                .map(|&index| FieldKind::Message(index)),
            Kind::Enum(enumeration) => self
                .enum_index
                .get(enumeration.full_name())
                .map(|&index| FieldKind::Enum(index)),
            scalar => Scalar::of(scalar).map(kind_of),
        }
    }
}

/// Full names of the enums `messages` hold, map values included.
fn enums_used_by(messages: &[prost_reflect::MessageDescriptor]) -> HashSet<String> {
    let mut used = HashSet::new();
    for field in messages.iter().flat_map(|message| message.fields()) {
        let kind = match field.kind() {
            Kind::Message(entry) if field.is_map() => entry.map_entry_value_field().kind(),
            kind => kind,
        };
        if let Kind::Enum(enumeration) = kind {
            used.insert(enumeration.full_name().to_owned());
        }
    }

    used
}

fn scalar_of(kind: FieldKind) -> Scalar {
    match kind {
        FieldKind::Double => Scalar::Double,
        FieldKind::Float => Scalar::Float,
        FieldKind::Int32 => Scalar::Int32,
        FieldKind::Int64 => Scalar::Int64,
        FieldKind::UInt32 => Scalar::UInt32,
        FieldKind::UInt64 => Scalar::UInt64,
        FieldKind::SInt32 => Scalar::SInt32,
        FieldKind::SInt64 => Scalar::SInt64,
        FieldKind::Fixed32 => Scalar::Fixed32,
        FieldKind::Fixed64 => Scalar::Fixed64,
        FieldKind::SFixed32 => Scalar::SFixed32,
        FieldKind::SFixed64 => Scalar::SFixed64,
        FieldKind::Bool => Scalar::Bool,
        FieldKind::String => Scalar::String,
        FieldKind::Bytes => Scalar::Bytes,
        FieldKind::Enum(_) | FieldKind::Message(_) => unreachable!("callers match these first"),
    }
}

fn kind_of(scalar: Scalar) -> FieldKind {
    match scalar {
        Scalar::Double => FieldKind::Double,
        Scalar::Float => FieldKind::Float,
        Scalar::Int32 => FieldKind::Int32,
        Scalar::Int64 => FieldKind::Int64,
        Scalar::UInt32 => FieldKind::UInt32,
        Scalar::UInt64 => FieldKind::UInt64,
        Scalar::SInt32 => FieldKind::SInt32,
        Scalar::SInt64 => FieldKind::SInt64,
        Scalar::Fixed32 => FieldKind::Fixed32,
        Scalar::Fixed64 => FieldKind::Fixed64,
        Scalar::SFixed32 => FieldKind::SFixed32,
        Scalar::SFixed64 => FieldKind::SFixed64,
        Scalar::Bool => FieldKind::Bool,
        Scalar::String => FieldKind::String,
        Scalar::Bytes => FieldKind::Bytes,
    }
}
