use std::collections::{BTreeMap, HashMap, HashSet};

use open_shen_protobuf::MaskStep;
use protox::prost_reflect::{DescriptorPool, FieldDescriptor, Kind, MessageDescriptor};

use crate::diag::{DiagnosticKind, Diagnostics};
use crate::ir::{
    FieldType, Label, MessageId, Options, Role, Scalar, Schema, option_str, option_u32,
};
use crate::mask::parse_mask;
use crate::names::strip_marker;

/// One version's wire numbers for the base IR.
pub(crate) struct Numbering {
    /// Paired base messages only, so a message missing here is absent in the version.
    pub(crate) messages: HashMap<MessageId, MessageNumbers>,
    pub(crate) cmd_ids: BTreeMap<MessageId, u16>,
    /// Version fields with no base counterpart, which land in `unknown_fields`.
    pub(crate) unpaired_fields: usize,
}

pub(crate) struct MessageNumbers {
    /// Parallel to `MessageIr::fields`, where None is absent in this version.
    pub(crate) fields: Vec<Option<WireField>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WireField {
    pub(crate) number: u32,
    pub(crate) mask: Option<Vec<MaskStep>>,
}

impl Numbering {
    pub(crate) fn wire(&self, message: MessageId, field: usize) -> Option<&WireField> {
        self.messages.get(&message)?.fields.get(field)?.as_ref()
    }
}

/// What correlation reads of base, built from the IR or from a base descriptor set.
pub(crate) struct BaseView {
    /// Indexed like the IR's messages and the descriptor set's, parents first.
    pub(crate) messages: Vec<ViewMessage>,
}

pub(crate) struct ViewMessage {
    /// Marker-stripped, relative to the package: `SceneEntityInfo.Motion`.
    pub(crate) dotted: String,
    /// Marker-stripped simple name: `Motion`.
    pub(crate) name: String,
    pub(crate) parent: Option<usize>,
    pub(crate) shared: bool,
    pub(crate) command: bool,
    pub(crate) fields: Vec<ViewField>,
}

pub(crate) struct ViewField {
    pub(crate) name: String,
    pub(crate) alts: Vec<String>,
    pub(crate) shape: Shape,
    /// The message index a message or map value field refers to.
    pub(crate) referent: Option<usize>,
    pub(crate) payload: Option<ViewPayload>,
}

pub(crate) struct ViewPayload {
    /// Field index of the selector.
    pub(crate) selector: usize,
    /// Message index of each mapped payload.
    pub(crate) messages: Vec<usize>,
}

impl BaseView {
    pub(crate) fn of_schema(schema: &Schema) -> Self {
        let messages = schema
            .messages
            .iter()
            .map(|message| ViewMessage {
                dotted: message.dotted.clone(),
                name: message.proto_name.clone(),
                parent: message.parent.map(|parent| parent.0),
                shared: message.role == Role::Shared,
                command: message.command_id.is_some(),
                fields: message
                    .fields
                    .iter()
                    .map(|field| ViewField {
                        name: field.proto_name.clone(),
                        alts: field.alts.clone(),
                        shape: base_shape(schema, &field.ty, field.label),
                        referent: referent(&field.ty).map(|id| id.0),
                        payload: field.payload.as_ref().map(|payload| ViewPayload {
                            selector: payload.selector,
                            messages: payload.variants.iter().map(|v| v.message.0).collect(),
                        }),
                    })
                    .collect(),
            })
            .collect();
        Self { messages }
    }
}

/// A version's numbering, and the version message each base message paired with.
// The build reads only `numbering`; the rest is for the runtime loader.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) struct Pairing {
    pub(crate) numbering: Numbering,
    pub(crate) paired: HashMap<MessageId, MessageDescriptor>,
    /// Version messages with a cmd id and no base counterpart, by full name.
    pub(crate) version_only_commands: Vec<(String, u16)>,
}

/// Pairs the version's messages in `version_files` with base by marker-stripped name.
pub(crate) fn correlate(
    base: &BaseView,
    pool: &DescriptorPool,
    version_files: &HashSet<String>,
    diags: &mut Diagnostics,
) -> Pairing {
    let options = Options::of(pool);
    let version_messages: Vec<MessageDescriptor> = pool
        .all_messages()
        .filter(|message| !message.is_map_entry())
        .filter(|message| version_files.contains(message.parent_file().name()))
        .collect();
    for message in &version_messages {
        check_version_options(message, &options, diags);
    }

    check_enum_options(pool, version_files, &options, diags);

    let top_level = index_by_stripped_name(
        version_messages
            .iter()
            .filter(|m| m.parent_message().is_none())
            .cloned(),
        "the version's top level",
        diags,
    );
    check_shared_redefined(base, &top_level, diags);

    let paired = pair_messages(base, &top_level, diags);
    let mut numbering = Numbering {
        messages: HashMap::new(),
        cmd_ids: BTreeMap::new(),
        unpaired_fields: 0,
    };

    for index in 0..base.messages.len() {
        let id = MessageId(index);
        if let Some(version) = paired.get(&id) {
            let fields = pair_fields(
                base,
                index,
                version,
                &paired,
                &options,
                &mut numbering,
                diags,
            );
            numbering.messages.insert(id, MessageNumbers { fields });
        }
    }

    check_payloads(base, &numbering, diags);
    let version_only_commands = assign_cmd_ids(
        base,
        &version_messages,
        &paired,
        &options,
        &mut numbering,
        diags,
    );

    Pairing { numbering, paired, version_only_commands }
}

/// A version enum value must not carry a base-only `payload` option.
fn check_enum_options(
    pool: &DescriptorPool,
    version_files: &HashSet<String>,
    options: &Options,
    diags: &mut Diagnostics,
) {
    for enumeration in pool.all_enums() {
        if !version_files.contains(enumeration.parent_file().name()) {
            continue;
        }

        for value in enumeration.values() {
            if value.options().has_extension(&options.payload) {
                let text = "`payload` belongs on base enum values".to_owned();
                diags.error(DiagnosticKind::OptionOutsideRole, value.full_name(), text);
            }
        }
    }
}

/// A shared base message cannot be redefined at the version's top level.
fn check_shared_redefined(
    base: &BaseView,
    top_level: &HashMap<String, MessageDescriptor>,
    diags: &mut Diagnostics,
) {
    for message in &base.messages {
        let redefined =
            message.shared && message.parent.is_none() && top_level.contains_key(&message.name);
        if redefined {
            let text = format!(
                "{} is shared; move it to base to number it per version",
                message.dotted
            );
            diags.error(DiagnosticKind::SharedRedefined, &message.dotted, text);
        }
    }
}

fn check_version_options(message: &MessageDescriptor, options: &Options, diags: &mut Diagnostics) {
    let message_options = message.options();
    for (ext, name) in [
        (&options.command, "command"),
        (&options.standalone, "standalone"),
    ] {
        if message_options.has_extension(ext) {
            let text = format!("`{name}` belongs on base messages");
            diags.error(DiagnosticKind::OptionOutsideRole, message.full_name(), text);
        }
    }

    for field in message.fields() {
        let field_options = field.options();
        let banned = [
            (&options.alts, "alts"),
            (&options.payload_by, "payload_by"),
            (&options.entity_id, "entity_id"),
        ];

        for (ext, name) in banned {
            if field_options.has_extension(ext) {
                let text = format!("`{name}` belongs on base fields");
                diags.error(DiagnosticKind::OptionOutsideRole, field.full_name(), text);
            }
        }
    }
}

fn index_by_stripped_name(
    messages: impl Iterator<Item = MessageDescriptor>,
    scope: &str,
    diags: &mut Diagnostics,
) -> HashMap<String, MessageDescriptor> {
    let mut index = HashMap::new();
    for message in messages.filter(|message| !message.is_map_entry()) {
        let name = strip_marker(message.name()).to_owned();
        if let Some(first) = index.insert(name.clone(), message.clone()) {
            let text = format!(
                "{} and {} both strip to {name} in {scope}",
                first.name(),
                message.name()
            );
            diags.error(DiagnosticKind::NameCollision, message.full_name(), text);
        }
    }

    index
}

/// Parents sort before their nested types, so each parent is paired first.
fn pair_messages(
    base: &BaseView,
    top_level: &HashMap<String, MessageDescriptor>,
    diags: &mut Diagnostics,
) -> HashMap<MessageId, MessageDescriptor> {
    let mut paired: HashMap<MessageId, MessageDescriptor> = HashMap::new();
    let mut children: HashMap<usize, HashMap<String, MessageDescriptor>> = HashMap::new();
    for (index, message) in base.messages.iter().enumerate() {
        if message.shared {
            continue;
        }

        let found = match message.parent {
            None => top_level.get(&message.name).cloned(),
            Some(parent) => {
                let Some(version_parent) = paired.get(&MessageId(parent)) else {
                    continue;
                };

                let scope = children.entry(parent).or_insert_with(|| {
                    let scope = version_parent.full_name().to_owned();
                    index_by_stripped_name(version_parent.child_messages(), &scope, diags)
                });

                scope.get(&message.name).cloned()
            }
        };

        if let Some(version) = found {
            paired.insert(MessageId(index), version);
        }
    }

    paired
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Leaf {
    Scalar(Scalar),
    Enum(String),
    Message(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub(crate) repeated: bool,
    pub(crate) map_key: Option<Scalar>,
    pub(crate) value: Leaf,
}

fn base_leaf(schema: &Schema, ty: &FieldType) -> Leaf {
    match ty {
        FieldType::Scalar(scalar) => Leaf::Scalar(*scalar),
        FieldType::Enum(id) => Leaf::Enum(schema.enumeration(*id).proto_name.clone()),
        FieldType::Message(id) => Leaf::Message(schema.message(*id).proto_name.clone()),
        FieldType::Map { value, .. } => base_leaf(schema, value),
    }
}

fn base_shape(schema: &Schema, ty: &FieldType, label: Label) -> Shape {
    let map_key = match ty {
        FieldType::Map { key, .. } => Some(*key),
        _ => None,
    };
    Shape {
        repeated: label == Label::Repeated && map_key.is_none(),
        map_key,
        value: base_leaf(schema, ty),
    }
}

fn version_leaf(kind: &Kind) -> Leaf {
    match kind {
        Kind::Message(message) => Leaf::Message(strip_marker(message.name()).to_owned()),
        Kind::Enum(enumeration) => Leaf::Enum(strip_marker(enumeration.name()).to_owned()),
        scalar => Leaf::Scalar(Scalar::of(scalar).expect("every other kind is a scalar")),
    }
}

fn version_shape(field: &FieldDescriptor) -> Shape {
    if field.is_map() {
        let Kind::Message(entry) = field.kind() else {
            unreachable!("map fields are entry messages");
        };
        return Shape {
            repeated: false,
            map_key: Scalar::of(&entry.map_entry_key_field().kind()),
            value: version_leaf(&entry.map_entry_value_field().kind()),
        };
    }

    Shape {
        repeated: field.is_list(),
        map_key: None,
        value: version_leaf(&field.kind()),
    }
}

fn referent(ty: &FieldType) -> Option<MessageId> {
    match ty {
        FieldType::Message(id) => Some(*id),
        FieldType::Map { value, .. } => referent(value),
        _ => None,
    }
}

fn pair_fields(
    base: &BaseView,
    index: usize,
    version: &MessageDescriptor,
    paired: &HashMap<MessageId, MessageDescriptor>,
    options: &Options,
    numbering: &mut Numbering,
    diags: &mut Diagnostics,
) -> Vec<Option<WireField>> {
    let message = &base.messages[index];
    let by_name = fields_by_name(version, diags);

    let mut used: HashSet<u32> = HashSet::new();
    let mut numbers: HashMap<u32, &str> = HashMap::new();
    let mut wires = Vec::with_capacity(message.fields.len());
    for field in &message.fields {
        let location = format!("{}.{}", message.dotted, field.name);
        let candidates = std::iter::once(&field.name).chain(&field.alts);
        let Some(version_field) = candidates.filter_map(|name| by_name.get(name)).next() else {
            let text = format!("{location} is absent in this version");
            diags.warn(DiagnosticKind::FieldMissing, &location, text);
            wires.push(None);
            continue;
        };

        used.insert(version_field.number());
        let expected = &field.shape;
        let found = version_shape(version_field);
        if *expected != found {
            let text = format!(
                "base is {expected:?}, {} is {found:?}",
                version_field.full_name()
            );
            diags.error(DiagnosticKind::FieldShapeMismatch, &location, text);
            wires.push(None);
            continue;
        }

        if let Some(target) = field.referent
            && !base.messages[target].shared
            && !paired.contains_key(&MessageId(target))
        {
            let text = format!("{} has no counterpart here", base.messages[target].dotted);
            diags.error(DiagnosticKind::ReferencedMessageMissing, &location, text);
        }

        let mask = field_mask(version_field, &found, options, &location, diags);

        let number = version_field.number();
        if let Some(first) = numbers.insert(number, &field.name) {
            let text = format!("{first} and {} both land on number {number}", field.name);
            diags.error(DiagnosticKind::DuplicateWireNumber, &location, text);
        }

        wires.push(Some(WireField { number, mask }));
    }

    flag_unpaired_fields(version, &used, options, numbering, diags);

    wires
}

/// The version message's fields by their marker-stripped name.
fn fields_by_name(
    version: &MessageDescriptor,
    diags: &mut Diagnostics,
) -> HashMap<String, FieldDescriptor> {
    let mut by_name: HashMap<String, FieldDescriptor> = HashMap::new();
    for field in version.fields() {
        let name = strip_marker(field.name()).to_owned();
        if by_name.insert(name.clone(), field.clone()).is_some() {
            let text = format!("two fields of {} strip to {name}", version.full_name());
            diags.error(DiagnosticKind::NameCollision, field.full_name(), text);
        }
    }

    by_name
}

/// The field's mask steps, if it carries a mask the grammar and the field's shape allow.
fn field_mask(
    version_field: &FieldDescriptor,
    found: &Shape,
    options: &Options,
    location: &str,
    diags: &mut Diagnostics,
) -> Option<Vec<MaskStep>> {
    option_str(&version_field.options(), &options.mask).and_then(|text| {
        let singular_integer = !found.repeated
            && found.map_key.is_none()
            && matches!(found.value, Leaf::Scalar(scalar) if scalar.is_integer());
        if !singular_integer {
            let text = "masks need a singular integer field".to_owned();
            diags.error(DiagnosticKind::MaskOnUnsupported, location, text);

            return None;
        }

        match parse_mask(&text) {
            Ok(steps) => Some(steps),
            Err(reason) => {
                diags.error(
                    DiagnosticKind::MaskGrammar,
                    location,
                    format!("`{text}`: {reason}"),
                );
                None
            }
        }
    })
}

/// Counts the version fields with no base counterpart, refusing a mask on one.
fn flag_unpaired_fields(
    version: &MessageDescriptor,
    used: &HashSet<u32>,
    options: &Options,
    numbering: &mut Numbering,
    diags: &mut Diagnostics,
) {
    for field in version
        .fields()
        .filter(|field| !used.contains(&field.number()))
    {
        numbering.unpaired_fields += 1;
        if field.options().has_extension(&options.mask) {
            let text = "masks need a field paired with base".to_owned();
            diags.error(DiagnosticKind::MaskOnUnsupported, field.full_name(), text);
        }
    }
}

/// A kept payload needs its selector.
///
/// A mapped message the version lacks decodes as `Raw`.
fn check_payloads(base: &BaseView, numbering: &Numbering, diags: &mut Diagnostics) {
    for (message_index, message) in base.messages.iter().enumerate() {
        let id = MessageId(message_index);
        for (index, field) in message.fields.iter().enumerate() {
            let Some(payload) = &field.payload else {
                continue;
            };

            if numbering.wire(id, index).is_none() {
                continue;
            }

            let location = format!("{}.{}", message.dotted, field.name);
            if numbering.wire(id, payload.selector).is_none() {
                let text = format!(
                    "the version keeps {location} without its selector {}",
                    message.fields[payload.selector].name
                );
                diags.error(DiagnosticKind::PayloadInvalid, &location, text);
            }

            for &target in &payload.messages {
                let absent = !base.messages[target].shared
                    && !numbering.messages.contains_key(&MessageId(target));
                if absent {
                    let text = format!(
                        "{} is absent, so it decodes as `Raw`",
                        base.messages[target].dotted
                    );
                    diags.warn(DiagnosticKind::PayloadTypeMissing, &location, text);
                }
            }
        }
    }
}

/// Fills `numbering.cmd_ids` and returns the version-only commands, which only warn.
fn assign_cmd_ids(
    base: &BaseView,
    version_messages: &[MessageDescriptor],
    paired: &HashMap<MessageId, MessageDescriptor>,
    options: &Options,
    numbering: &mut Numbering,
    diags: &mut Diagnostics,
) -> Vec<(String, u16)> {
    let base_of: HashMap<&str, MessageId> = paired
        .iter()
        .map(|(id, version)| (version.full_name(), *id))
        .collect();
    let mut seen: HashMap<u32, String> = HashMap::new();
    let mut version_only = Vec::new();
    for version in version_messages {
        let Some(cmd_id) = option_u32(&version.options(), &options.cmd_id) else {
            continue;
        };

        let location = version.full_name();
        if let Some(first) = seen.insert(cmd_id, location.to_owned()) {
            let text = format!("cmd id {cmd_id} is also given to {first}");
            diags.error(DiagnosticKind::DuplicateCmdId, location, text);
            continue;
        }

        let Some(&id) = base_of.get(location) else {
            let text = format!("{location} has cmd id {cmd_id} but no base counterpart");
            diags.warn(DiagnosticKind::VersionOnlyCommand, location, text);
            if let Ok(cmd_id) = u16::try_from(cmd_id) {
                version_only.push((location.to_owned(), cmd_id));
            }

            continue;
        };

        if !base.messages[id.0].command {
            let text = format!("{} is not a base command", base.messages[id.0].dotted);
            diags.error(DiagnosticKind::CmdIdOnNonCommand, location, text);
            continue;
        }

        let Ok(cmd_id) = u16::try_from(cmd_id) else {
            let text = format!("cmd id {cmd_id} is above 65535");
            diags.error(DiagnosticKind::CommandIdRange, location, text);
            continue;
        };

        numbering.cmd_ids.insert(id, cmd_id);
    }

    warn_missing_commands(base, numbering, diags);

    version_only
}

fn warn_missing_commands(base: &BaseView, numbering: &Numbering, diags: &mut Diagnostics) {
    for (index, message) in base.messages.iter().enumerate() {
        if message.command && !numbering.cmd_ids.contains_key(&MessageId(index)) {
            let text = format!("command {} has no cmd id in this version", message.dotted);
            diags.warn(DiagnosticKind::CommandMissing, &message.dotted, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::DiagnosticKind::*;
    use crate::test_support::version;

    const SHARED: &str = "message Vector { float x = 1; float y = 2; }";

    fn numbers(schema: &Schema, numbering: &Numbering, message: &str) -> Vec<Option<u32>> {
        let id = schema.by_name[&format!("open_shen.proto.{message}")];
        numbering.messages[&id]
            .fields
            .iter()
            .map(|field| field.as_ref().map(|wire| wire.number))
            .collect()
    }

    #[test]
    fn leading_underscore_marker_is_stripped_for_correlation() {
        let (result, kinds, _) = version(
            "message AkaFesDetailInfo { uint32 _score = 1; message Inner { uint32 a = 1; } }",
            SHARED,
            "message _AkaFesDetailInfo { uint32 score = 7; message _Inner { uint32 _a = 3; } }",
        );
        assert_eq!(kinds, []);
        let (schema, numbering) = result.unwrap();
        assert_eq!(numbers(&schema, &numbering, "AkaFesDetailInfo"), [Some(7)]);
        assert_eq!(
            numbers(&schema, &numbering, "AkaFesDetailInfo.Inner"),
            [Some(3)]
        );
    }

    #[test]
    fn two_version_types_stripping_to_one_name_are_an_error() {
        let (_, kinds, messages) = version("message A {}", SHARED, "message A {} message _A {}");
        assert_eq!(kinds, [NameCollision], "{messages:?}");
        // protox already refuses `b` beside `_b` in proto3.
        let (result, kinds, _) = version(
            "message A { uint32 b = 1; }",
            SHARED,
            "message A { uint32 b = 1; uint32 _b = 2; }",
        );
        assert!(result.is_none());
        assert_eq!(kinds, [Parse]);
    }

    #[test]
    fn version_field_matches_a_base_field_through_alts() {
        let (result, kinds, _) = version(
            "message A { uint32 level = 1 [(open_shen.alts) = \"lv\", (open_shen.alts) = \"_lvl\"]; }",
            SHARED,
            "message A { uint32 lvl = 9; }",
        );
        assert_eq!(kinds, []);
        let (schema, numbering) = result.unwrap();
        assert_eq!(numbers(&schema, &numbering, "A"), [Some(9)]);
        assert_eq!(numbering.unpaired_fields, 0);
    }

    #[test]
    fn field_with_a_different_scalar_type_in_the_version_is_an_error() {
        let (_, kinds, _) = version(
            "message A { uint32 a = 1; }",
            SHARED,
            "message A { int32 a = 1; }",
        );
        assert_eq!(kinds, [FieldShapeMismatch]);
    }

    #[test]
    fn field_with_a_different_label_in_the_version_is_an_error() {
        let (_, kinds, _) = version(
            "message A { uint32 a = 1; }",
            SHARED,
            "message A { repeated uint32 a = 1; }",
        );
        assert_eq!(kinds, [FieldShapeMismatch]);
        let (_, kinds, _) = version(
            "message A { map<uint32, uint32> a = 1; }",
            SHARED,
            "message A { map<string, uint32> a = 1; }",
        );
        assert_eq!(kinds, [FieldShapeMismatch]);
        let (_, kinds, _) = version(
            "message A { optional uint32 a = 1; }",
            SHARED,
            "message A { uint32 a = 1; }",
        );
        assert_eq!(kinds, []);
    }

    #[test]
    fn message_field_with_a_different_referent_name_is_an_error() {
        let (_, kinds, _) = version(
            "message B {} message C {} message A { B b = 1; }",
            SHARED,
            "message B {} message C {} message A { C b = 1; }",
        );
        assert_eq!(kinds, [FieldShapeMismatch]);
        let (_, kinds, _) = version(
            "message A { Vector v = 1; }",
            SHARED,
            "message A { Vector v = 4; }",
        );
        assert_eq!(kinds, []);
    }

    #[test]
    fn paired_field_whose_referent_has_no_counterpart_is_an_error() {
        let (_, kinds, _) = version(
            "message B {} message A { B b = 1; }",
            SHARED,
            "message A { open_shen.proto.v99.A.B b = 1; message B {} }",
        );
        assert_eq!(kinds, [ReferencedMessageMissing]);
    }

    #[test]
    fn base_field_missing_in_a_version_is_a_warning() {
        let (result, kinds, _) = version(
            "message A { uint32 a = 1; uint32 b = 2; }",
            SHARED,
            "message A { uint32 a = 5; uint32 extra = 6; }",
        );
        assert_eq!(kinds, [FieldMissing]);
        let (schema, numbering) = result.unwrap();
        assert_eq!(numbers(&schema, &numbering, "A"), [Some(5), None]);
        assert_eq!(numbering.unpaired_fields, 1);
    }

    #[test]
    fn cmd_id_on_a_non_command_base_message_is_an_error() {
        let (_, kinds, _) = version(
            "message A {}",
            SHARED,
            "message A { option (open_shen.cmd_id) = 4; }",
        );
        assert_eq!(kinds, [CmdIdOnNonCommand]);
    }

    #[test]
    fn commands_get_cmd_ids_and_missing_ones_warn() {
        let (result, kinds, _) = version(
            "message PingReq { option (open_shen.command) = 1; }\n\
             message PingRsp { option (open_shen.command) = 2; }",
            SHARED,
            "message PingReq { option (open_shen.cmd_id) = 101; }\n\
             message Extra { option (open_shen.cmd_id) = 102; }",
        );
        assert_eq!(kinds, [VersionOnlyCommand, CommandMissing]);
        let (schema, numbering) = result.unwrap();
        let ping = schema.by_name["open_shen.proto.PingReq"];
        assert_eq!(numbering.cmd_ids.get(&ping), Some(&101));
        assert_eq!(numbering.cmd_ids.len(), 1);
    }

    #[test]
    fn duplicate_cmd_id_within_a_version_is_an_error() {
        let (_, kinds, _) = version(
            "message PingReq { option (open_shen.command) = 1; }\n\
             message PingRsp { option (open_shen.command) = 2; }",
            SHARED,
            "message PingReq { option (open_shen.cmd_id) = 101; }\n\
             message PingRsp { option (open_shen.cmd_id) = 101; }",
        );
        assert!(kinds.contains(&DuplicateCmdId));
    }

    #[test]
    fn two_base_fields_on_one_version_number_are_an_error() {
        let (_, kinds, _) = version(
            "message A { uint32 a = 1; uint32 b = 2 [(open_shen.alts) = \"a\"]; }",
            SHARED,
            "message A { uint32 a = 3; }",
        );
        assert_eq!(kinds, [DuplicateWireNumber]);
    }

    #[test]
    fn mask_on_a_repeated_or_non_integer_field_is_an_error() {
        let mask = "[(open_shen.mask) = \"value ^ 3\"]";
        let (_, kinds, _) = version(
            "message A { repeated uint32 a = 1; string b = 2; uint32 c = 3; }",
            SHARED,
            &format!(
                "message A {{ repeated uint32 a = 1 {mask}; string b = 2 {mask}; uint32 c = 3 {mask};\n\
                 uint32 d = 4 {mask}; }}"
            ),
        );
        assert_eq!(
            kinds,
            [MaskOnUnsupported, MaskOnUnsupported, MaskOnUnsupported]
        );
        let (_, kinds, _) = version(
            "message A { uint32 c = 3; }",
            SHARED,
            "message A { uint32 c = 3 [(open_shen.mask) = \"value * 3\"]; }",
        );
        assert_eq!(kinds, [MaskGrammar]);
    }

    #[test]
    fn masked_field_carries_its_steps() {
        let (result, kinds, _) = version(
            "message A { int32 c = 3; }",
            SHARED,
            "message A { int32 c = 8 [(open_shen.mask) = \"(value - 7) ^ 555\"]; }",
        );
        assert_eq!(kinds, []);
        let (schema, numbering) = result.unwrap();
        let id = schema.by_name["open_shen.proto.A"];
        let wire = numbering.wire(id, 0).unwrap();
        assert_eq!(wire.mask, Some(vec![MaskStep::Sub(7), MaskStep::Xor(555)]));
    }

    #[test]
    fn entity_id_in_a_version_file_is_an_error() {
        let (_, kinds, _) = version(
            "message A { uint32 a = 1; }",
            SHARED,
            "message A { uint32 a = 1 [(open_shen.entity_id) = true]; }",
        );
        assert_eq!(kinds, [OptionOutsideRole]);
    }

    #[test]
    fn shared_message_redefined_in_a_version_is_an_error() {
        let (_, kinds, _) = version(
            "message A {}",
            SHARED,
            "message A {} message Vector { float x = 2; }",
        );
        assert_eq!(kinds, [SharedRedefined]);
    }

    const PAYLOAD_BASE: &str = "enum Arg { ARG_NONE = 0; ARG_HIT = 1 [(open_shen.payload) = \"Hit\"]; }\n\
        message Hit { uint32 a = 1; }\n\
        message Entry { bytes data = 1 [(open_shen.payload_by) = \"arg\"]; Arg arg = 2; }";

    #[test]
    fn version_keeping_a_payload_without_its_selector_is_an_error() {
        let (_, kinds, _) = version(
            PAYLOAD_BASE,
            SHARED,
            "message Hit { uint32 a = 3; } message Entry { bytes data = 4; }",
        );
        assert_eq!(kinds, [FieldMissing, PayloadInvalid]);
        let (result, kinds, _) = version(
            PAYLOAD_BASE,
            SHARED,
            "enum Arg { ARG_NONE = 0; } message Hit { uint32 a = 3; } message Entry { Arg arg = 4; }",
        );
        assert_eq!(
            kinds,
            [FieldMissing],
            "a selector without its payload is fine"
        );
        assert!(result.is_some());
    }

    #[test]
    fn payload_message_absent_in_a_version_is_a_warning() {
        let (result, kinds, _) = version(
            PAYLOAD_BASE,
            SHARED,
            "enum Arg { ARG_NONE = 0; } message Entry { bytes data = 4; Arg arg = 5; }",
        );
        assert_eq!(kinds, [PayloadTypeMissing]);
        assert!(result.is_some());
    }
}
