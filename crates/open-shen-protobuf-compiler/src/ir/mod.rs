pub(super) mod boxing;
pub(super) mod payload;

use std::collections::{HashMap, HashSet};

use protox::prost_reflect::{
    DescriptorPool, DynamicMessage, EnumDescriptor, ExtensionDescriptor, FieldDescriptor, Kind,
    MessageDescriptor,
};

use crate::diag::{DiagnosticKind, Diagnostics};
use crate::names::{
    camel_ident, codec_suffix, enum_constant, shared_prefix, snake_ident, strip_marker, type_ident,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// Structs, base codec, `MessageKind` for `command` messages.
    Base,
    /// Structs and one codec used by base and every version.
    ///
    /// Unknown fields are re-emitted.
    Shared,
    /// Structs and one codec, with unknown fields re-emitted.
    Internal,
    /// `open_shen.common`, which the common crate emits and an internal build imports.
    Common,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct MessageId(pub(crate) usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct EnumId(pub(crate) usize);

pub(crate) struct Schema {
    /// Sorted by full proto name, so a parent precedes its nested types.
    pub(crate) messages: Vec<MessageIr>,
    pub(crate) enums: Vec<EnumIr>,
    pub(crate) by_name: HashMap<String, MessageId>,
    pub(crate) package: String,
}

pub(crate) struct MessageIr {
    /// Marker-stripped, relative to the package: `SceneEntityInfo.Motion`.
    pub(crate) dotted: String,
    /// Marker-stripped simple name: `Motion`.
    pub(crate) proto_name: String,
    pub(crate) role: Role,
    /// `["scene_entity_info", "Motion"]` for nested types.
    pub(crate) rust_path: Vec<String>,
    pub(crate) parent: Option<MessageId>,
    pub(crate) fields: Vec<FieldIr>,
    pub(crate) oneofs: Vec<OneofIr>,
    pub(crate) command_id: Option<u16>,
    pub(crate) standalone: bool,
    /// True when nested types or oneofs live in a module named after it.
    pub(crate) has_module: bool,
    /// Inclusive ranges from `reserved` statements.
    pub(crate) reserved: Vec<(u32, u32)>,
}

pub(crate) struct OneofIr {
    pub(crate) proto_name: String,
    pub(crate) rust_name: String,
}

pub(crate) struct FieldIr {
    pub(crate) proto_name: String,
    pub(crate) rust_name: String,
    pub(crate) number: u32,
    pub(crate) ty: FieldType,
    pub(crate) label: Label,
    pub(crate) oneof: Option<usize>,
    pub(crate) alts: Vec<String>,
    pub(crate) payload_by: Option<String>,
    /// Resolved from `payload_by` once the whole schema is built.
    pub(crate) payload: Option<PayloadIr>,
    pub(crate) entity_id: bool,
    pub(crate) boxed: bool,
}

/// A `bytes` field holding the message its enum sibling picks.
pub(crate) struct PayloadIr {
    /// Field index of the selector, which leaves the struct.
    pub(crate) selector: usize,
    pub(crate) argument: EnumId,
    /// The variant enum in the message module, `CombatData`.
    pub(crate) rust_name: String,
    pub(crate) variants: Vec<PayloadVariant>,
}

pub(crate) struct PayloadVariant {
    pub(crate) number: i32,
    /// `EvtBeingHit` for `EVT_BEING_HIT`.
    pub(crate) rust_name: String,
    pub(crate) message: MessageId,
    pub(crate) boxed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FieldType {
    Scalar(Scalar),
    Enum(EnumId),
    Message(MessageId),
    Map { key: Scalar, value: Box<FieldType> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Label {
    Implicit,
    Optional,
    Repeated,
}

pub(crate) struct EnumIr {
    pub(crate) dotted: String,
    pub(crate) proto_name: String,
    pub(crate) role: Role,
    pub(crate) rust_path: Vec<String>,
    pub(crate) parent: Option<MessageId>,
    pub(crate) values: Vec<EnumValueIr>,
}

pub(crate) struct EnumValueIr {
    pub(crate) proto_name: String,
    pub(crate) rust_name: String,
    pub(crate) number: i32,
    /// Message named by `(open_shen.payload)`, as written.
    pub(crate) payload: Option<String>,
    /// Upper case names `from_name` takes for this value.
    pub(crate) lookup_names: Vec<String>,
    /// The proto name less the shared prefix, or the whole name if that finds another number.
    pub(crate) short_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Scalar {
    Double,
    Float,
    Int32,
    Int64,
    UInt32,
    UInt64,
    SInt32,
    SInt64,
    Fixed32,
    Fixed64,
    SFixed32,
    SFixed64,
    Bool,
    String,
    Bytes,
}

impl Scalar {
    pub(crate) fn of(kind: &Kind) -> Option<Self> {
        Some(match kind {
            Kind::Double => Self::Double,
            Kind::Float => Self::Float,
            Kind::Int32 => Self::Int32,
            Kind::Int64 => Self::Int64,
            Kind::Uint32 => Self::UInt32,
            Kind::Uint64 => Self::UInt64,
            Kind::Sint32 => Self::SInt32,
            Kind::Sint64 => Self::SInt64,
            Kind::Fixed32 => Self::Fixed32,
            Kind::Fixed64 => Self::Fixed64,
            Kind::Sfixed32 => Self::SFixed32,
            Kind::Sfixed64 => Self::SFixed64,
            Kind::Bool => Self::Bool,
            Kind::String => Self::String,
            Kind::Bytes => Self::Bytes,
            Kind::Message(_) | Kind::Enum(_) => return None,
        })
    }

    pub(crate) const fn proto_name(self) -> &'static str {
        match self {
            Self::Double => "double",
            Self::Float => "float",
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::UInt32 => "uint32",
            Self::UInt64 => "uint64",
            Self::SInt32 => "sint32",
            Self::SInt64 => "sint64",
            Self::Fixed32 => "fixed32",
            Self::Fixed64 => "fixed64",
            Self::SFixed32 => "sfixed32",
            Self::SFixed64 => "sfixed64",
            Self::Bool => "bool",
            Self::String => "string",
            Self::Bytes => "bytes",
        }
    }

    pub(crate) const fn is_integer(self) -> bool {
        !matches!(
            self,
            Self::Double | Self::Float | Self::Bool | Self::String | Self::Bytes
        )
    }
}

impl MessageIr {
    /// The payload field whose selector is field `index`.
    pub(crate) fn payload_of_selector(&self, index: usize) -> Option<usize> {
        self.fields.iter().position(|field| {
            field
                .payload
                .as_ref()
                .is_some_and(|payload| payload.selector == index)
        })
    }

    pub(crate) fn payload_fields(&self) -> impl Iterator<Item = (usize, &PayloadIr)> {
        self.fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| Some((index, field.payload.as_ref()?)))
    }
}

impl Schema {
    pub(crate) fn message(&self, id: MessageId) -> &MessageIr {
        &self.messages[id.0]
    }

    pub(crate) fn enumeration(&self, id: EnumId) -> &EnumIr {
        &self.enums[id.0]
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = MessageId> {
        (0..self.messages.len()).map(MessageId)
    }
}

/// The bundled options, looked up once per pool.
pub(crate) struct Options {
    pub(crate) command: ExtensionDescriptor,
    pub(crate) cmd_id: ExtensionDescriptor,
    pub(crate) standalone: ExtensionDescriptor,
    pub(crate) mask: ExtensionDescriptor,
    pub(crate) alts: ExtensionDescriptor,
    pub(crate) payload_by: ExtensionDescriptor,
    pub(crate) entity_id: ExtensionDescriptor,
    pub(crate) payload: ExtensionDescriptor,
}

impl Options {
    pub(crate) fn of(pool: &DescriptorPool) -> Self {
        let get = |name: &str| {
            pool.get_extension_by_name(&format!("open_shen.{name}"))
                .expect("load::compile always opens the bundled options")
        };
        Self {
            command: get("command"),
            cmd_id: get("cmd_id"),
            standalone: get("standalone"),
            mask: get("mask"),
            alts: get("alts"),
            payload_by: get("payload_by"),
            entity_id: get("entity_id"),
            payload: get("payload"),
        }
    }
}

pub(crate) fn option_u32(options: &DynamicMessage, ext: &ExtensionDescriptor) -> Option<u32> {
    options
        .has_extension(ext)
        .then(|| options.get_extension(ext).as_u32())
        .flatten()
}

pub(crate) fn option_str(options: &DynamicMessage, ext: &ExtensionDescriptor) -> Option<String> {
    options
        .has_extension(ext)
        .then(|| options.get_extension(ext).as_str().map(str::to_owned))
        .flatten()
}

pub(crate) fn option_bool(options: &DynamicMessage, ext: &ExtensionDescriptor) -> bool {
    options.has_extension(ext) && options.get_extension(ext).as_bool() == Some(true)
}

pub(crate) fn option_strings(options: &DynamicMessage, ext: &ExtensionDescriptor) -> Vec<String> {
    if !options.has_extension(ext) {
        return Vec::new();
    }

    let value = options.get_extension(ext);
    let Some(list) = value.as_list() else {
        return Vec::new();
    };

    list.iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// The command id of a base message, or none (with a diagnostic) when it does not fit a `u16`.
fn checked_command_id(id: u32, role: Role, dotted: &str, diags: &mut Diagnostics) -> Option<u16> {
    if role != Role::Base {
        return None;
    }

    match u16::try_from(id) {
        Ok(id) if id != 0 => Some(id),
        _ => {
            let text = format!("command id {id} is outside 1..=65535");
            diags.error(DiagnosticKind::CommandIdRange, dotted, text);

            None
        }
    }
}

/// `Starlight-Protocol` names for fields whose type was never recovered, never emitted.
fn is_placeholder(name: &str) -> bool {
    matches!(strip_marker(name), "UnknownMessage" | "UnknownType")
}

/// Marker-stripped name relative to the package, `SceneEntityInfo.Motion`.
pub(crate) fn dotted_name(full_name: &str, package: &str) -> String {
    let relative = full_name
        .strip_prefix(package)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(full_name);
    relative
        .split('.')
        .map(strip_marker)
        .collect::<Vec<_>>()
        .join(".")
}

/// Builds the IR of every message and enum whose file has a role in `roles`.
pub(crate) fn build_schema(
    pool: &DescriptorPool,
    roles: &HashMap<String, Role>,
    common_package: Option<&str>,
    diags: &mut Diagnostics,
) -> Schema {
    let role_of = |file: &str, package: &str| {
        roles.get(file).copied().or_else(|| {
            common_package
                .filter(|common| *common == package)
                .map(|_| Role::Common)
        })
    };

    let messages = roled_messages(pool, &role_of);
    let enums = roled_enums(pool, &role_of);
    let package = primary_package(&messages, &enums);

    let by_name: HashMap<String, MessageId> = messages
        .iter()
        .enumerate()
        .map(|(index, (message, _))| (message.full_name().to_owned(), MessageId(index)))
        .collect();
    let enum_by_name: HashMap<String, EnumId> = enums
        .iter()
        .enumerate()
        .map(|(index, (enumeration, _))| (enumeration.full_name().to_owned(), EnumId(index)))
        .collect();

    let options = Options::of(pool);
    let builder = Builder {
        options: &options,
        by_name: &by_name,
        enum_by_name: &enum_by_name,
    };

    let mut schema = Schema {
        messages: Vec::with_capacity(messages.len()),
        enums: Vec::with_capacity(enums.len()),
        by_name: by_name.clone(),
        package,
    };

    for (enumeration, role) in &enums {
        let ir = builder.enumeration(enumeration, *role, &schema.package, diags);
        schema.enums.push(ir);
    }

    for (message, role) in &messages {
        let ir = builder.message(message, *role, &schema.package, diags);
        schema.messages.push(ir);
    }

    mark_modules(&mut schema);
    check_scopes(&schema, diags);
    check_command_ids(&schema, diags);

    schema
}

/// Every non-map message with a role, sorted by full name.
fn roled_messages(
    pool: &DescriptorPool,
    role_of: &impl Fn(&str, &str) -> Option<Role>,
) -> Vec<(MessageDescriptor, Role)> {
    let mut messages: Vec<(MessageDescriptor, Role)> = pool
        .all_messages()
        .filter(|message| !message.is_map_entry())
        .filter_map(|message| {
            let role = role_of(message.parent_file().name(), message.package_name())?;
            Some((message, role))
        })
        .collect();

    messages.sort_by(|a, b| a.0.full_name().cmp(b.0.full_name()));

    messages
}

/// Every enum with a role, sorted by full name.
fn roled_enums(
    pool: &DescriptorPool,
    role_of: &impl Fn(&str, &str) -> Option<Role>,
) -> Vec<(EnumDescriptor, Role)> {
    let mut enums: Vec<(EnumDescriptor, Role)> = pool
        .all_enums()
        .filter_map(|enumeration| {
            let role = role_of(enumeration.parent_file().name(), enumeration.package_name())?;
            Some((enumeration, role))
        })
        .collect();

    enums.sort_by(|a, b| a.0.full_name().cmp(b.0.full_name()));

    enums
}

/// The package of the first message or enum that is not common, else empty.
fn primary_package(
    messages: &[(MessageDescriptor, Role)],
    enums: &[(EnumDescriptor, Role)],
) -> String {
    messages
        .iter()
        .find(|(_, role)| *role != Role::Common)
        .map(|(message, _)| message.package_name().to_owned())
        .or_else(|| {
            enums
                .iter()
                .find(|(_, role)| *role != Role::Common)
                .map(|(enumeration, _)| enumeration.package_name().to_owned())
        })
        .unwrap_or_default()
}

struct Builder<'a> {
    options: &'a Options,
    by_name: &'a HashMap<String, MessageId>,
    enum_by_name: &'a HashMap<String, EnumId>,
}

impl Builder<'_> {
    fn rust_path(&self, parent: Option<MessageDescriptor>, name: &str) -> Vec<String> {
        let mut path = Vec::new();
        let mut ancestor = parent;
        while let Some(message) = ancestor {
            path.push(snake_ident(strip_marker(message.name())));
            ancestor = message.parent_message();
        }

        path.reverse();
        path.push(type_ident(strip_marker(name)));

        path
    }

    fn enumeration(
        &self,
        enumeration: &EnumDescriptor,
        role: Role,
        package: &str,
        diags: &mut Diagnostics,
    ) -> EnumIr {
        let dotted = dotted_name(enumeration.full_name(), package);
        let proto_name = strip_marker(enumeration.name()).to_owned();
        let mut values = Vec::new();
        let mut seen = HashSet::new();
        for value in enumeration.values() {
            let value_name = strip_marker(value.name()).to_owned();
            let rust_name = enum_constant(&proto_name, &value_name);
            if rust_name.is_empty() {
                let location = format!("{dotted}.{value_name}");
                let message = format!("a value of {dotted} is empty once the marker is stripped");
                diags.error(DiagnosticKind::NameCollision, &location, message);
            } else if !seen.insert(rust_name.clone()) {
                let location = format!("{dotted}.{value_name}");
                let message = format!("two values of {dotted} are both named {rust_name}");
                diags.error(DiagnosticKind::NameCollision, &location, message);
            }

            let payload = option_str(&value.options(), &self.options.payload);
            if payload.is_some() && !matches!(role, Role::Base | Role::Shared) {
                let location = format!("{dotted}.{value_name}");
                let message = "`payload` belongs on base enum values".to_owned();
                diags.error(DiagnosticKind::OptionOutsideRole, &location, message);
            }

            values.push(EnumValueIr {
                proto_name: value_name,
                rust_name,
                number: value.number(),
                payload,
                lookup_names: Vec::new(),
                short_name: String::new(),
            });
        }

        claim_lookup_names(&dotted, &mut values, diags);

        EnumIr {
            dotted,
            proto_name,
            role,
            rust_path: self.rust_path(enumeration.parent_message(), enumeration.name()),
            parent: enumeration
                .parent_message()
                .and_then(|parent| self.by_name.get(parent.full_name()).copied()),
            values,
        }
    }

    fn message(
        &self,
        message: &MessageDescriptor,
        role: Role,
        package: &str,
        diags: &mut Diagnostics,
    ) -> MessageIr {
        let dotted = dotted_name(message.full_name(), package);
        let options = message.options();
        let command = option_u32(&options, &self.options.command);
        let standalone = option_bool(&options, &self.options.standalone);
        self.check_message_options(&dotted, role, &options, diags);
        let command_id = command.and_then(|id| checked_command_id(id, role, &dotted, diags));

        let mut oneofs = Vec::new();
        let mut oneof_index = HashMap::new();
        for oneof in message.oneofs().filter(|oneof| !oneof.is_synthetic()) {
            oneof_index.insert(oneof.full_name().to_owned(), oneofs.len());
            oneofs.push(OneofIr {
                proto_name: oneof.name().to_owned(),
                rust_name: camel_ident(oneof.name()),
            });
        }

        let mut rust_names = HashSet::new();
        let fields =
            self.message_fields(message, role, &dotted, &oneof_index, &mut rust_names, diags);
        for oneof in &oneofs {
            let name = snake_ident(&oneof.proto_name);
            if !rust_names.insert(name.clone()) {
                let text = format!("oneof `{name}` collides with a field of {dotted}");
                diags.error(DiagnosticKind::NameCollision, &dotted, text);
            }
        }

        MessageIr {
            dotted,
            proto_name: strip_marker(message.name()).to_owned(),
            role,
            rust_path: self.rust_path(message.parent_message(), message.name()),
            parent: message
                .parent_message()
                .and_then(|parent| self.by_name.get(parent.full_name()).copied()),
            fields,
            oneofs,
            command_id,
            standalone: standalone && role == Role::Base,
            has_module: false,
            reserved: message
                .reserved_ranges()
                .map(|range| (range.start, range.end - 1))
                .collect(),
        }
    }

    /// The message's fields in declaration order, each with its label and options checked.
    ///
    /// Claims each Rust name in `rust_names`.
    fn message_fields(
        &self,
        message: &MessageDescriptor,
        role: Role,
        dotted: &str,
        oneof_index: &HashMap<String, usize>,
        rust_names: &mut HashSet<String>,
        diags: &mut Diagnostics,
    ) -> Vec<FieldIr> {
        let mut fields = Vec::new();
        for field in message.fields() {
            let proto_name = strip_marker(field.name()).to_owned();
            let location = format!("{dotted}.{proto_name}");
            let ty = match self.field_type(&field) {
                Ok(Some(ty)) => ty,
                Ok(None) => continue,
                Err(referent) => {
                    let text = format!("{referent} is not in any schema file of this build");
                    diags.error(DiagnosticKind::ReferencedMessageMissing, &location, text);
                    continue;
                }
            };

            let rust_name = claim_rust_name(&proto_name, dotted, &location, rust_names, diags);
            let oneof = field
                .containing_oneof()
                .and_then(|oneof| oneof_index.get(oneof.full_name()).copied());
            let label = field_label(&field, oneof, &ty);

            let field_options = field.options();
            let entity_id = option_bool(&field_options, &self.options.entity_id);
            let payload_by = option_str(&field_options, &self.options.payload_by);
            let alts = option_strings(&field_options, &self.options.alts);
            self.check_field_options(&location, role, &field_options, diags);
            if entity_id && !entity_id_fits(&ty, label) {
                let text = "entity_id needs a uint32 field or a map with a uint32 key".to_owned();
                diags.error(DiagnosticKind::EntityIdOnUnsupported, &location, text);
            }

            fields.push(FieldIr {
                proto_name,
                rust_name,
                number: field.number(),
                ty,
                label,
                oneof,
                alts: alts
                    .iter()
                    .map(|alt| strip_marker(alt).to_owned())
                    .collect(),
                payload_by,
                payload: None,
                entity_id: entity_id && role == Role::Base,
                boxed: false,
            });
        }

        fields
    }

    /// None for a placeholder field, which is left out.
    ///
    /// Err names a referent outside the IR.
    fn field_type(&self, field: &FieldDescriptor) -> Result<Option<FieldType>, String> {
        if field.is_map() {
            let Kind::Message(entry) = field.kind() else {
                unreachable!("map fields are entry messages");
            };

            let key = Scalar::of(&entry.map_entry_key_field().kind())
                .expect("protoc allows only scalar map keys");
            let value = self.single_type(&entry.map_entry_value_field().kind())?;

            return Ok(value.map(|value| FieldType::Map { key, value: Box::new(value) }));
        }

        self.single_type(&field.kind())
    }

    fn single_type(&self, kind: &Kind) -> Result<Option<FieldType>, String> {
        let missing = |name: &str| name.to_owned();
        match kind {
            Kind::Message(message) if is_placeholder(message.name()) => Ok(None),
            Kind::Enum(enumeration) if is_placeholder(enumeration.name()) => Ok(None),
            Kind::Message(message) => self
                .by_name
                .get(message.full_name())
                .map(|id| Some(FieldType::Message(*id)))
                .ok_or_else(|| missing(message.full_name())),
            Kind::Enum(enumeration) => self
                .enum_by_name
                .get(enumeration.full_name())
                .map(|id| Some(FieldType::Enum(*id)))
                .ok_or_else(|| missing(enumeration.full_name())),
            scalar => Ok(Scalar::of(scalar).map(FieldType::Scalar)),
        }
    }

    fn check_message_options(
        &self,
        location: &str,
        role: Role,
        options: &DynamicMessage,
        diags: &mut Diagnostics,
    ) {
        let extensions = self.options;
        let banned: &[(&ExtensionDescriptor, &str)] = match role {
            Role::Base => &[(&extensions.cmd_id, "cmd_id")],
            Role::Shared | Role::Internal => &[
                (&extensions.command, "command"),
                (&extensions.cmd_id, "cmd_id"),
                (&extensions.standalone, "standalone"),
            ],
            Role::Common => &[],
        };

        for (ext, name) in banned {
            if options.has_extension(ext) {
                let text = format!("`{name}` is not allowed on a {role:?} message");
                diags.error(DiagnosticKind::OptionOutsideRole, location, text);
            }
        }
    }

    fn check_field_options(
        &self,
        location: &str,
        role: Role,
        options: &DynamicMessage,
        diags: &mut Diagnostics,
    ) {
        let extensions = self.options;
        if matches!(role, Role::Base | Role::Shared) && options.has_extension(&extensions.mask) {
            let text = "masks belong in version files".to_owned();
            diags.error(DiagnosticKind::MaskOutsideVersion, location, text);
        }

        let banned: &[(&ExtensionDescriptor, &str)] = match role {
            Role::Base => &[],
            Role::Shared => &[
                (&extensions.alts, "alts"),
                (&extensions.payload_by, "payload_by"),
                (&extensions.entity_id, "entity_id"),
            ],
            Role::Internal => &[
                (&extensions.mask, "mask"),
                (&extensions.payload_by, "payload_by"),
                (&extensions.entity_id, "entity_id"),
            ],
            Role::Common => &[],
        };

        for (ext, name) in banned {
            if options.has_extension(ext) {
                let text = format!("`{name}` is not allowed on a {role:?} field");
                diags.error(DiagnosticKind::OptionOutsideRole, location, text);
            }
        }
    }
}

/// Full names claim first and clash as an error; a short name only takes what is left.
fn claim_lookup_names(dotted: &str, values: &mut [EnumValueIr], diags: &mut Diagnostics) {
    let upper: Vec<String> = values
        .iter()
        .map(|value| value.proto_name.to_ascii_uppercase())
        .collect();
    let names: Vec<&str> = upper.iter().map(String::as_str).collect();
    let prefix = shared_prefix(&names).len();

    let mut owners: HashMap<String, usize> = HashMap::new();
    for index in 0..values.len() {
        let rust_name = values[index].rust_name.trim_start_matches("r#");
        let mut full = vec![upper[index].clone(), rust_name.to_ascii_uppercase()];
        full.dedup();
        for name in full {
            match owners.get(&name) {
                Some(&owner) if values[owner].number != values[index].number => {
                    let (first, second) = (&values[owner].proto_name, &values[index].proto_name);
                    let location = format!("{dotted}.{second}");
                    let message = format!("{first} and {second} of {dotted} both answer to {name}");
                    diags.error(DiagnosticKind::NameCollision, &location, message);
                }
                Some(_) => {}
                None => {
                    owners.insert(name.clone(), index);
                    values[index].lookup_names.push(name);
                }
            }
        }
    }

    for (index, name) in upper.iter().enumerate() {
        let short = &name[prefix..];
        let owner = *owners.entry(short.to_owned()).or_insert_with(|| {
            values[index].lookup_names.push(short.to_owned());
            index
        });

        let found_by_short = values[owner].number == values[index].number;
        let value = &mut values[index];
        value.short_name = if found_by_short {
            value.proto_name[prefix..].to_owned()
        } else {
            value.proto_name.clone()
        };
    }
}

/// The field's Rust name, reported when empty or colliding, and claimed in `rust_names`.
fn claim_rust_name(
    proto_name: &str,
    dotted: &str,
    location: &str,
    rust_names: &mut HashSet<String>,
    diags: &mut Diagnostics,
) -> String {
    let rust_name = snake_ident(proto_name);
    if rust_name.is_empty() {
        let text = format!("a field of {dotted} is empty once the marker is stripped");
        diags.error(DiagnosticKind::NameCollision, location, text);
    } else if rust_name == "unknown_fields" || !rust_names.insert(rust_name.clone()) {
        let text = format!("field name `{rust_name}` collides in {dotted}");
        diags.error(DiagnosticKind::NameCollision, location, text);
    }

    rust_name
}

fn field_label(field: &FieldDescriptor, oneof: Option<usize>, ty: &FieldType) -> Label {
    if field.is_list() || field.is_map() {
        Label::Repeated
    } else if field.field_descriptor_proto().proto3_optional()
        || (oneof.is_none() && field.supports_presence() && ty_is_scalar_or_enum(ty))
    {
        Label::Optional
    } else {
        Label::Implicit
    }
}

fn ty_is_scalar_or_enum(ty: &FieldType) -> bool {
    matches!(ty, FieldType::Scalar(_) | FieldType::Enum(_))
}

fn entity_id_fits(ty: &FieldType, label: Label) -> bool {
    match ty {
        FieldType::Scalar(Scalar::UInt32) => true,
        FieldType::Map { key, .. } => *key == Scalar::UInt32 && label == Label::Repeated,
        _ => false,
    }
}

fn mark_modules(schema: &mut Schema) {
    let mut parents: Vec<MessageId> = schema.messages.iter().filter_map(|m| m.parent).collect();
    parents.extend(
        schema
            .enums
            .iter()
            .filter_map(|enumeration| enumeration.parent),
    );
    for parent in parents {
        schema.messages[parent.0].has_module = true;
    }

    for message in &mut schema.messages {
        let has_payload = message
            .fields
            .iter()
            .any(|field| field.payload_by.is_some());
        message.has_module |= !message.oneofs.is_empty() || has_payload;
    }
}

/// Types, modules and oneof enums sharing one Rust scope must not collide.
fn check_scopes(schema: &Schema, diags: &mut Diagnostics) {
    check_generated_names(schema, diags);
    check_rust_scopes(schema, diags);
}

/// Codec suffixes and `MessageKind` and `StandaloneRef` variants must be unique.
fn check_generated_names(schema: &Schema, diags: &mut Diagnostics) {
    let mut codecs = HashSet::new();
    let mut kinds = HashSet::new();
    let mut standalones = HashSet::new();
    let mut unique = |set: &mut HashSet<String>, name: String, what: &str, location: &str| {
        if !set.insert(name.clone()) {
            let text = format!("{what} `{name}` is also generated for another message");
            diags.error(DiagnosticKind::NameCollision, location, text);
        }
    };

    for message in &schema.messages {
        if message.role == Role::Common {
            continue;
        }

        let location = &message.dotted;
        let variant = message
            .rust_path
            .last()
            .expect("rust paths are never empty");
        let variant = variant.trim_start_matches("r#").to_owned();
        let suffix = codec_suffix(&message.rust_path);
        unique(&mut codecs, suffix, "codec suffix", location);
        if message.command_id.is_some() {
            unique(
                &mut kinds,
                variant.clone(),
                "`MessageKind` variant",
                location,
            );
        }

        if message.standalone {
            unique(
                &mut standalones,
                variant,
                "`StandaloneRef` variant",
                location,
            );
        }
    }
}

fn check_rust_scopes(schema: &Schema, diags: &mut Diagnostics) {
    let mut scopes: HashMap<Vec<String>, HashSet<String>> = HashMap::new();
    let mut claim = |path: &[String], location: &str, diags: &mut Diagnostics| {
        let (name, scope) = path.split_last().expect("rust paths are never empty");
        let key = name.trim_start_matches("r#").to_owned();
        if key.is_empty() {
            let text = format!("{location} is empty once the marker is stripped");
            diags.error(DiagnosticKind::NameCollision, location, text);
        } else if !scopes.entry(scope.to_vec()).or_default().insert(key) {
            let text = format!("`{}` collides with another item", path.join("::"));
            diags.error(DiagnosticKind::NameCollision, location, text);
        }
    };

    for message in &schema.messages {
        if message.role == Role::Common {
            continue;
        }

        claim(&message.rust_path, &message.dotted, diags);

        if message.has_module {
            let mut module = message.rust_path.clone();
            module.pop();
            module.push(snake_ident(&message.proto_name));
            claim(&module, &message.dotted, diags);
            for oneof in &message.oneofs {
                let mut path = module.clone();
                path.push(oneof.rust_name.clone());
                claim(&path, &message.dotted, diags);
            }

            for field in message.fields.iter().filter(|f| f.payload_by.is_some()) {
                let mut path = module.clone();
                path.push(camel_ident(&field.proto_name));
                claim(&path, &message.dotted, diags);
            }
        }
    }

    for enumeration in &schema.enums {
        if enumeration.role != Role::Common {
            claim(&enumeration.rust_path, &enumeration.dotted, diags);
        }
    }
}

fn check_command_ids(schema: &Schema, diags: &mut Diagnostics) {
    let mut seen: HashMap<u16, &str> = HashMap::new();
    for message in &schema.messages {
        let Some(id) = message.command_id else {
            continue;
        };

        if let Some(first) = seen.insert(id, &message.dotted) {
            let text = format!("command id {id} is also given to {first}");
            diags.error(DiagnosticKind::DuplicateCommandId, &message.dotted, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::base;

    fn field<'s>(schema: &'s Schema, message: &str, field: &str) -> &'s FieldIr {
        let id = schema.by_name[&format!("open_shen.proto.{message}")];
        let message = schema.message(id);

        message
            .fields
            .iter()
            .find(|f| f.proto_name == field)
            .expect("field exists")
    }

    #[test]
    fn fields_colliding_after_snake_case_are_an_error() {
        // protox already refuses this pair in proto3, before the IR sees it.
        let (schema, _) = base("message A { uint32 avatar_id = 1; uint32 _avatarId = 2; }");
        assert!(schema.is_none());
        let (_, kinds) = base("message A { uint32 unknown_fields = 1; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
        // `a` takes both the module of `A` and its codec names.
        let (_, kinds) = base("message A { message B {} } message a {}");
        assert_eq!(kinds, [DiagnosticKind::NameCollision; 2]);
    }

    #[test]
    fn field_of_a_type_outside_the_schema_is_an_error() {
        let (_, kinds) = base(
            "import \"google/protobuf/any.proto\";\n\
             message A { google.protobuf.Any any = 1; uint32 b = 2; }",
        );
        assert_eq!(kinds, [DiagnosticKind::ReferencedMessageMissing]);
    }

    #[test]
    fn messages_sharing_a_codec_name_are_an_error() {
        let (_, kinds) = base("message FooBar { uint32 a = 1; } message Foo_Bar { uint32 b = 1; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
    }

    #[test]
    fn nested_commands_sharing_a_simple_name_are_an_error() {
        let (_, kinds) = base(
            "message A { message Ping { option (open_shen.command) = 1; } }\n\
             message B { message Ping { option (open_shen.command) = 2; } }",
        );
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
        let (_, kinds) = base(
            "message A { message Rsp { option (open_shen.standalone) = true; } }\n\
             message B { message Rsp { option (open_shen.standalone) = true; } }",
        );
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
    }

    #[test]
    fn a_name_that_is_only_the_marker_is_an_error() {
        let (_, kinds) = base("message A { uint32 _ = 1; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
        let (_, kinds) = base("message _ { uint32 a = 1; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
        let (_, kinds) = base("enum E { _ = 0; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
    }

    fn enum_values<'s>(schema: &'s Schema, name: &str) -> &'s [EnumValueIr] {
        let enumeration = schema
            .enums
            .iter()
            .find(|e| e.proto_name == name)
            .expect("enum exists");

        &enumeration.values
    }

    fn lookup_names<'s>(schema: &'s Schema, name: &str) -> Vec<&'s [String]> {
        enum_values(schema, name)
            .iter()
            .map(|value| value.lookup_names.as_slice())
            .collect()
    }

    fn short_names<'s>(schema: &'s Schema, name: &str) -> Vec<&'s str> {
        enum_values(schema, name)
            .iter()
            .map(|value| value.short_name.as_str())
            .collect()
    }

    #[test]
    fn enum_values_are_looked_up_by_full_and_unprefixed_names() {
        let (schema, kinds) = base(
            "enum GCGLevelType { GCG_LEVEL_TYPE_NONE = 0; GCG_LEVEL_TYPE_WEEK = 1; }\n\
             enum PropType { PROP_NONE = 0; PROP_LEVEL = 1; }\n\
             enum Mixed { MIXED_A = 0; Mixed_b = 1; }",
        );
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        assert_eq!(
            lookup_names(&schema, "GCGLevelType"),
            [
                ["GCG_LEVEL_TYPE_NONE", "NONE"],
                ["GCG_LEVEL_TYPE_WEEK", "WEEK"]
            ]
        );
        assert_eq!(
            lookup_names(&schema, "PropType"),
            [["PROP_NONE", "NONE"], ["PROP_LEVEL", "LEVEL"]]
        );
        assert_eq!(
            lookup_names(&schema, "Mixed"),
            [["MIXED_A", "A"], ["MIXED_B", "B"]]
        );
    }

    #[test]
    fn a_short_enum_name_never_shadows_a_full_one() {
        let (schema, kinds) = base("enum Shadow { FOO_NONE = 0; FOO_BAR = 1; FOO_FOO_BAR = 2; }");
        assert_eq!(kinds, []);
        let shadow: [&[&str]; 3] = [&["FOO_NONE", "NONE"], &["FOO_BAR", "BAR"], &["FOO_FOO_BAR"]];
        assert_eq!(lookup_names(&schema.unwrap(), "Shadow"), shadow);
    }

    #[test]
    fn short_names_keep_the_case_and_never_find_another_number() {
        let (schema, kinds) = base(
            "enum Mixed { MIXED_A = 0; Mixed_b = 1; }\n\
             enum Shadow { FOO_NONE = 0; FOO_BAR = 1; FOO_FOO_BAR = 2; }\n\
             enum Bare { NONE = 0; FIRE = 1; }",
        );
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        assert_eq!(short_names(&schema, "Mixed"), ["A", "b"]);
        assert_eq!(
            short_names(&schema, "Shadow"),
            ["NONE", "BAR", "FOO_FOO_BAR"]
        );
        assert_eq!(short_names(&schema, "Bare"), ["NONE", "FIRE"]);
    }

    #[test]
    fn an_alias_can_lose_every_lookup_name_to_its_twin() {
        let (schema, kinds) =
            base("enum Twin { option allow_alias = true; KIND_A = 0; Kind_a = 0; }");
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        let mut twin = lookup_names(&schema, "Twin");
        twin.sort();
        let expected: [&[&str]; 2] = [&[], &["KIND_A", "A"]];
        assert_eq!(twin, expected);
    }

    #[test]
    fn two_enum_values_sharing_a_full_name_in_any_case_are_an_error() {
        // `CROSS_A` is the first value's proto name and the second's Rust name.
        let (_, kinds) = base("enum Cross { CROSS_A = 0; CROSS_CROSS_A = 1; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
        let (_, kinds) = base("enum Dup { DUP_A = 0; dup_a = 1; }");
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
    }

    #[test]
    fn nested_types_get_a_module_path_and_markers_are_stripped() {
        let (schema, kinds) = base(
            "message _SceneEntityInfo { message Motion { uint32 performID = 1; } Motion m = 1; }",
        );
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        let id = schema.by_name["open_shen.proto._SceneEntityInfo.Motion"];
        let motion = schema.message(id);
        assert_eq!(motion.rust_path, ["scene_entity_info", "Motion"]);
        assert_eq!(motion.dotted, "SceneEntityInfo.Motion");
        assert_eq!(motion.fields[0].rust_name, "perform_id");
        assert!(schema.message(motion.parent.unwrap()).has_module);
    }

    #[test]
    fn duplicate_command_id_in_base_is_an_error() {
        let (_, kinds) = base(
            "message PingReq { option (open_shen.command) = 7; }\n\
             message PingRsp { option (open_shen.command) = 7; }",
        );
        assert_eq!(kinds, [DiagnosticKind::DuplicateCommandId]);
    }

    #[test]
    fn command_id_above_65535_is_an_error() {
        let (_, kinds) = base("message PingReq { option (open_shen.command) = 65536; }");
        assert_eq!(kinds, [DiagnosticKind::CommandIdRange]);
        let (_, kinds) = base("message PingReq { option (open_shen.command) = 0; }");
        assert_eq!(kinds, [DiagnosticKind::CommandIdRange]);
        let (schema, _) = base("message PingReq { option (open_shen.command) = 65535; }");
        assert_eq!(schema.unwrap().messages[0].command_id, Some(65535));
    }

    #[test]
    fn mask_in_a_base_or_shared_file_is_an_error() {
        let (_, kinds) = base("message A { uint32 a = 1 [(open_shen.mask) = \"value ^ 3\"]; }");
        assert_eq!(kinds, [DiagnosticKind::MaskOutsideVersion]);
        let (_, kinds) = base("message A { option (open_shen.cmd_id) = 3; }");
        assert_eq!(kinds, [DiagnosticKind::OptionOutsideRole]);
    }

    #[test]
    fn entity_id_on_a_non_uint32_field_is_an_error() {
        let (_, kinds) = base("message A { uint64 a = 1 [(open_shen.entity_id) = true]; }");
        assert_eq!(kinds, [DiagnosticKind::EntityIdOnUnsupported]);
        let (_, kinds) =
            base("message A { map<uint64, uint32> a = 1 [(open_shen.entity_id) = true]; }");
        assert_eq!(kinds, [DiagnosticKind::EntityIdOnUnsupported]);
        let (schema, kinds) = base(
            "message A { uint32 a = 1 [(open_shen.entity_id) = true];\n\
             repeated uint32 b = 2 [(open_shen.entity_id) = true];\n\
             optional uint32 c = 3 [(open_shen.entity_id) = true]; }",
        );
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        assert!(schema.messages[0].fields.iter().all(|f| f.entity_id));
        assert_eq!(field(&schema, "A", "c").label, Label::Optional);
    }

    #[test]
    fn entity_id_on_a_map_with_a_uint32_key_marks_the_key() {
        let (schema, kinds) =
            base("message A { map<uint32, string> a = 1 [(open_shen.entity_id) = true]; }");
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        let a = field(&schema, "A", "a");
        assert!(a.entity_id);
        assert_eq!(
            a.ty,
            FieldType::Map {
                key: Scalar::UInt32,
                value: Box::new(FieldType::Scalar(Scalar::String))
            }
        );
    }

    #[test]
    fn placeholder_fields_are_left_out() {
        let (schema, kinds) =
            base("message UnknownMessage {} message A { UnknownMessage a = 1; uint32 b = 2; }");
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        let id = schema.by_name["open_shen.proto.A"];
        assert_eq!(schema.message(id).fields.len(), 1);
    }
}
