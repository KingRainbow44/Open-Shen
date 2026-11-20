use open_shen_protobuf::wire::{CARRIER_FIELD, MAX_FIELD_NUMBER};
use open_shen_protobuf::{Mask, MaskStep, entity_id};

use crate::correlate::Numbering;
use crate::emit::{Paths, RT, Writer, scalar_type};
use crate::ir::{FieldIr, FieldType, Label, MessageId, PayloadIr, Role, Scalar, Schema};
use crate::names::{codec_suffix, snake_ident};

/// `encode_`, `len_`, `merge_` and `fresh_` functions for one numbering.
pub(crate) struct Codec<'a> {
    pub(crate) schema: &'a Schema,
    pub(crate) paths: &'a Paths,
    /// None writes base numbers.
    pub(crate) numbering: Option<&'a Numbering>,
    /// Some when this numbering converts entity ids.
    pub(crate) shift: Option<u32>,
    /// True in a version crate: shared codecs live in the base crate, remap gates are checked.
    pub(crate) version: bool,
}

#[derive(Clone, Copy)]
struct Wire<'a> {
    number: u32,
    mask: Option<&'a [MaskStep]>,
}

#[derive(Clone)]
enum Leaf {
    Scalar(Scalar),
    Enum(String),
    Message(MessageId),
}

/// A value expression: a place of type `T`, or a reference `&T`.
#[derive(Clone)]
struct Val {
    expr: String,
    is_ref: bool,
}

impl Val {
    fn place(expr: impl Into<String>) -> Self {
        Self {
            expr: expr.into(),
            is_ref: false,
        }
    }

    fn reference(expr: impl Into<String>) -> Self {
        Self {
            expr: expr.into(),
            is_ref: true,
        }
    }

    fn borrow(&self) -> String {
        if self.is_ref {
            self.expr.clone()
        } else {
            format!("&{}", self.expr)
        }
    }

    /// The value itself, for `Copy` leaves.
    fn copied(&self) -> String {
        if self.is_ref {
            format!("*{}", self.expr)
        } else {
            self.expr.clone()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Len,
    /// Counts left-out entity ids when `count` is set.
    Encode {
        count: bool,
    },
}

const WIRE_VARINT: u32 = 0;
const WIRE_FIXED64: u32 = 1;
const WIRE_LEN: u32 = 2;
const WIRE_FIXED32: u32 = 5;
const MAP_KEY: u32 = 1;
const MAP_VALUE: u32 = 2;

fn wire_type(leaf: &Leaf) -> u32 {
    match leaf {
        Leaf::Scalar(Scalar::Double | Scalar::Fixed64 | Scalar::SFixed64) => WIRE_FIXED64,
        Leaf::Scalar(Scalar::Float | Scalar::Fixed32 | Scalar::SFixed32) => WIRE_FIXED32,
        Leaf::Scalar(Scalar::String | Scalar::Bytes) | Leaf::Message(_) => WIRE_LEN,
        Leaf::Scalar(_) | Leaf::Enum(_) => WIRE_VARINT,
    }
}

fn is_copy(leaf: &Leaf) -> bool {
    !matches!(
        leaf,
        Leaf::Scalar(Scalar::String | Scalar::Bytes) | Leaf::Message(_)
    )
}

fn varint_bytes(mut value: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

fn tag_value(number: u32, wire: u32) -> u32 {
    number << 3 | wire
}

fn put_tag(number: u32, wire: u32) -> String {
    let bytes = varint_bytes(tag_value(number, wire));
    if let [byte] = bytes[..] {
        return format!("out.push({byte:#04x});");
    }
    let list: Vec<String> = bytes.iter().map(|byte| format!("{byte:#04x}")).collect();
    format!("out.extend_from_slice(&[{}]);", list.join(", "))
}

fn tag_len(number: u32, wire: u32) -> usize {
    varint_bytes(tag_value(number, wire)).len()
}

pub(crate) fn mask_expr(steps: &[MaskStep]) -> String {
    let steps: Vec<String> = steps
        .iter()
        .map(|step| match step {
            MaskStep::Add(operand) => format!("{RT}::MaskStep::Add({operand})"),
            MaskStep::Sub(operand) => format!("{RT}::MaskStep::Sub({operand})"),
            MaskStep::Xor(operand) => format!("{RT}::MaskStep::Xor({operand})"),
        })
        .collect();
    format!("{RT}::Mask::new(&[{}])", steps.join(", "))
}

fn widen(scalar: Scalar, value: &str) -> String {
    match scalar {
        Scalar::UInt32 | Scalar::Fixed32 => format!("u64::from({value})"),
        Scalar::UInt64 | Scalar::Fixed64 => value.to_owned(),
        _ => format!("{value} as u64"),
    }
}

fn narrow(scalar: Scalar, wide: &str) -> String {
    match scalar {
        Scalar::UInt64 | Scalar::Fixed64 => wide.to_owned(),
        _ => format!("{wide} as {}", scalar_type(scalar)),
    }
}

impl Codec<'_> {
    pub(crate) fn emits(&self, id: MessageId) -> bool {
        match self.numbering {
            Some(numbering) => numbering.messages.contains_key(&id),
            None => self.schema.message(id).role != Role::Common,
        }
    }

    fn wire(&self, id: MessageId, index: usize) -> Option<Wire<'_>> {
        let message = self.schema.message(id);
        if self.numbering.is_none() || message.role == Role::Shared {
            return Some(Wire {
                number: message.fields[index].number,
                mask: None,
            });
        }
        let wire = self.numbering?.wire(id, index)?;
        Some(Wire {
            number: wire.number,
            mask: wire.mask.as_deref(),
        })
    }

    fn masked_default(&self, id: MessageId, index: usize) -> Option<&[MaskStep]> {
        let field = &self.schema.message(id).fields[index];
        if field.label != Label::Implicit || field.oneof.is_some() {
            return None;
        }
        self.wire(id, index)?.mask
    }

    /// The neutral id an absent masked entity id field reads as; None fails the decode.
    fn unmasked_zero_id(&self, id: MessageId, index: usize) -> Option<Option<u32>> {
        let field = &self.schema.message(id).fields[index];
        let (mask, shift) = (self.masked_default(id, index)?, self.shift?);
        if !field.entity_id {
            return None;
        }
        // Leaked: `Mask` wants a static slice, and the build script exits right after.
        let wire = Mask::new(mask.to_vec().leak()).decode(0) as u32;
        Some(entity_id::from_wire(wire, shift))
    }

    fn absent_fails(&self, id: MessageId, index: usize) -> bool {
        self.unmasked_zero_id(id, index) == Some(None)
    }

    pub(crate) fn has_fresh(&self, id: MessageId) -> bool {
        let count = self.schema.message(id).fields.len();
        (0..count).any(|index| self.masked_default(id, index).is_some())
    }

    pub(crate) fn fn_name(&self, prefix: &str, id: MessageId) -> String {
        let message = self.schema.message(id);
        let name = format!("{prefix}_{}", codec_suffix(&message.rust_path));
        if self.version && message.role == Role::Shared {
            format!("{}::{name}", self.paths.base_codec)
        } else {
            name
        }
    }

    /// A function path that builds an empty message for decoding into.
    fn init_fn(&self, id: MessageId) -> String {
        if self.emits(id) && self.has_fresh(id) {
            self.fn_name("fresh", id)
        } else {
            format!(
                "<{} as ::core::default::Default>::default",
                self.paths.message(self.schema, id)
            )
        }
    }

    fn leaf(&self, ty: &FieldType) -> Leaf {
        match ty {
            FieldType::Scalar(scalar) => Leaf::Scalar(*scalar),
            FieldType::Enum(id) => Leaf::Enum(self.paths.enumeration(self.schema, *id)),
            FieldType::Message(id) => Leaf::Message(*id),
            FieldType::Map { value, .. } => self.leaf(value),
        }
    }

    pub(crate) fn emit_all(&self, w: &mut Writer) {
        for id in self.schema.ids() {
            if self.emits(id) {
                self.emit_message(w, id);
            }
        }
    }

    fn emit_message(&self, w: &mut Writer, id: MessageId) {
        let message = self.schema.message(id);
        let ty = self.paths.message(self.schema, id);

        let mut body = Writer::default();
        for index in 0..message.fields.len() {
            self.field_code(&mut body, id, index, Mode::Len);
        }
        self.origin_code(&mut body, id, Mode::Len);
        self.unknown_code(&mut body, id, Mode::Len);
        let fields = body.finish();
        let gate = self.version.then(|| {
            format!(
                "if let Some(len) = crate::remap_len({}, m) {{ return len; }}",
                id.0
            )
        });
        let param = if fields.is_empty() && gate.is_none() {
            "_m"
        } else {
            "m"
        };
        w.open(format!(
            "pub fn {}({param}: &{ty}) -> usize {{",
            self.fn_name("len", id)
        ));
        if let Some(gate) = gate {
            w.line(gate);
        }
        if fields.is_empty() {
            w.line("0");
        } else {
            w.line("let mut len = 0;");
            push_lines(w, &fields);
            w.line("len");
        }
        w.close("}");

        let mut fields = Writer::default();
        for index in 0..message.fields.len() {
            self.field_code(&mut fields, id, index, Mode::Encode { count: true });
        }
        self.origin_code(&mut fields, id, Mode::Encode { count: true });
        self.unknown_code(&mut fields, id, Mode::Encode { count: true });
        let fields = fields.finish();
        let mut body = Writer::default();
        if self.version {
            let gate = format!("crate::remap_encode({}, m, out)", id.0);
            if fields.is_empty() {
                body.line(format!("{gate};"));
            } else {
                body.line(format!("if {gate} {{ return; }}"));
            }
        }
        push_lines(&mut body, &fields);
        let body = body.finish();
        let (m, out) = if body.is_empty() {
            ("_m", "_out")
        } else {
            ("m", "out")
        };
        w.open(format!(
            "pub fn {}({m}: &{ty}, {out}: &mut ::std::vec::Vec<u8>) {{",
            self.fn_name("encode", id)
        ));
        push_lines(w, &body);
        w.close("}");

        w.open(format!(
            "pub fn {}(m: &mut {ty}, r: &mut {RT}::Reader<'_>) -> ::core::result::Result<(), {RT}::DecodeError> {{",
            self.fn_name("merge", id)
        ));
        if self.version {
            w.line(format!(
                "if let Some(result) = crate::remap_merge({}, m, r) {{ return result; }}",
                id.0
            ));
        }
        let mut arms = Writer::default();
        for index in 0..message.fields.len() {
            self.decode_arm(&mut arms, id, index);
        }
        let keeps_origin = !self.version && message.payload_fields().next().is_some();
        if keeps_origin {
            arms.open(format!(
                "{} => {{",
                tag_value(MAX_FIELD_NUMBER, WIRE_VARINT)
            ));
            arms.line("let origin = r.read_varint()?;");
            arms.line(format!(
                "let origin = u16::try_from(origin).map_err(|_| {RT}::DecodeError::InvalidOrigin {{ origin }})?;"
            ));
            arms.line("payload_origin = ::core::option::Option::Some(origin);");
            arms.close("}");
        }
        if !self.version && message.role == Role::Base {
            arms.line(format!(
                "{} => m.unknown_fields.merge_carried(r)?,",
                tag_value(CARRIER_FIELD, WIRE_LEN)
            ));
        }
        let arms = arms.finish();
        self.payload_locals(w, id, keeps_origin);
        let must_appear: Vec<usize> = (0..message.fields.len())
            .filter(|index| self.absent_fails(id, *index))
            .collect();
        for index in &must_appear {
            w.line(format!("let mut present_{index} = false;"));
        }
        w.open("while !r.is_empty() {");
        if arms.is_empty() {
            w.line("let tag = r.read_tag()?;");
            w.line("r.read_unknown(tag, &mut m.unknown_fields)?;");
        } else {
            w.open("match r.read_tag()? {");
            push_lines(w, &arms);
            w.line("tag => r.read_unknown(tag, &mut m.unknown_fields)?,");
            w.close("}");
        }
        w.close("}");
        if self.version && message.role == Role::Base {
            w.line("m.unknown_fields.set_origin(crate::ORIGIN);");
        }
        self.payload_resolution(w, id);
        for index in must_appear {
            let number = self
                .wire(id, index)
                .expect("masked fields are paired")
                .number;
            w.open(format!("if !present_{index} {{"));
            w.line(format!(
                "return Err({RT}::DecodeError::InvalidEntityId {{ field: {number} }});"
            ));
            w.close("}");
        }
        w.line("Ok(())");
        w.close("}");

        if self.has_fresh(id) {
            self.emit_fresh(w, id, &ty);
        }
    }

    fn emit_fresh(&self, w: &mut Writer, id: MessageId, ty: &str) {
        w.open(format!("pub fn {}() -> {ty} {{", self.fn_name("fresh", id)));
        w.open(format!("{ty} {{"));
        for (index, field) in self.schema.message(id).fields.iter().enumerate() {
            let Some(mask) = self.masked_default(id, index) else {
                continue;
            };
            let FieldType::Scalar(scalar) = field.ty else {
                unreachable!("masks are only accepted on integer fields");
            };
            let value = match self.unmasked_zero_id(id, index) {
                Some(Some(neutral)) => format!("{neutral:#x}"),
                // `merge_` fails the message when the field stays absent.
                Some(None) => continue,
                None => narrow(scalar, &format!("{}.decode(0)", mask_expr(mask))),
            };
            w.line(format!("{}: {value},", field.rust_name));
        }
        w.line("..::core::default::Default::default()");
        w.close("}");
        w.close("}");
    }

    fn oneof_variant(&self, id: MessageId, field: &FieldIr) -> Option<(String, String)> {
        let message = self.schema.message(id);
        let oneof = &message.oneofs[field.oneof?];
        let path = format!(
            "{}::{}::{}",
            self.paths.module(self.schema, id),
            oneof.rust_name,
            crate::names::camel_ident(&field.proto_name)
        );
        Some((path, snake_ident(&oneof.proto_name)))
    }

    fn field_code(&self, w: &mut Writer, id: MessageId, index: usize, mode: Mode) {
        let Some(wire) = self.wire(id, index) else {
            return;
        };
        let message = self.schema.message(id);
        let field = &message.fields[index];
        if let Some(payload) = message.payload_of_selector(index) {
            self.selector_code(w, id, index, payload, wire, mode);
            return;
        }
        if let Some(payload) = &field.payload {
            self.payload_code(w, id, index, payload, wire, mode);
            return;
        }
        let leaf = self.leaf(&field.ty);
        let shift = self.shift.filter(|_| field.entity_id);
        let access = format!("m.{}", field.rust_name);
        if let FieldType::Map { key, .. } = &field.ty {
            self.map_code(w, &access, *key, &leaf, wire.number, shift, mode);
            return;
        }
        let write = |w: &mut Writer| {
            self.value_code(w, &leaf, &Val::reference("v"), wire, None, mode, true);
        };
        let singular_message = |w: &mut Writer, guard: String, target: MessageId| {
            match (self.deliverable(target), mode) {
                // Nothing is counted while measuring, so the check joins the guard.
                (Some(deliverable), Mode::Len) => {
                    w.open(format!("if {guard} && {deliverable} {{"));
                    write(w);
                }
                _ => {
                    w.open(format!("if {guard} {{"));
                    self.delivered(w, target, mode, write);
                }
            }
            w.close("}");
        };
        if let Some((variant, oneof_field)) = self.oneof_variant(id, field) {
            if let Leaf::Message(target) = leaf {
                let guard = format!("let Some({variant}(v)) = &m.{oneof_field}");
                singular_message(w, guard, target);
                return;
            }
            // A copied binding, since `*v.0` parses as `*(v.0)`.
            let (borrow, binding) = if is_copy(&leaf) {
                ("", Val::place("v"))
            } else {
                ("&", Val::reference("v"))
            };
            let guard = format!("let Some({variant}(v)) = {borrow}m.{oneof_field}");
            self.guarded(w, &guard, &leaf, &binding, wire, shift, mode);
            return;
        }
        match (field.label, &leaf) {
            (Label::Repeated, Leaf::Message(target)) => {
                w.open(format!("for v in &{access} {{"));
                self.delivered(w, *target, mode, write);
                w.close("}");
            }
            (Label::Repeated, Leaf::Scalar(Scalar::String | Scalar::Bytes)) => {
                w.open(format!("for v in &{access} {{"));
                write(w);
                w.close("}");
            }
            (Label::Repeated, _) => self.packed_code(w, &access, &leaf, wire.number, shift, mode),
            (_, Leaf::Message(target)) => {
                singular_message(w, format!("let Some(v) = &{access}"), *target);
            }
            (Label::Optional, _) if is_copy(&leaf) => {
                let guard = format!("let Some(v) = {access}");
                self.guarded(w, &guard, &leaf, &Val::place("v"), wire, shift, mode);
            }
            (Label::Optional, _) => {
                let guard = format!("let Some(v) = &{access}");
                self.guarded(w, &guard, &leaf, &Val::reference("v"), wire, shift, mode);
            }
            (_, _) => {
                let value = Val::place(access.clone());
                if wire.mask.is_some() {
                    self.value_code(w, &leaf, &value, wire, shift, mode, true);
                } else {
                    let guard = non_default(&leaf, &access);
                    self.guarded(w, &guard, &leaf, &value, wire, shift, mode);
                }
            }
        }
    }

    /// `if guard { value }`, as one let chain when nothing would follow the id conversion.
    // Each argument varies on its own per call site; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    fn guarded(
        &self,
        w: &mut Writer,
        guard: &str,
        leaf: &Leaf,
        value: &Val,
        wire: Wire<'_>,
        shift: Option<u32>,
        mode: Mode,
    ) {
        match (shift, mode) {
            (Some(shift), Mode::Len) => {
                w.open(format!(
                    "if {guard} && let Some(v) = {RT}::entity_id::to_wire({}, {shift}) {{",
                    value.copied()
                ));
                self.value_code(w, leaf, &Val::place("v"), wire, None, mode, true);
            }
            _ => {
                w.open(format!("if {guard} {{"));
                self.value_code(w, leaf, value, wire, shift, mode, true);
            }
        }
        w.close("}");
    }

    /// Writes or measures one value with its tag (or without, inside a packed run).
    // Each argument varies on its own per call site; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    fn value_code(
        &self,
        w: &mut Writer,
        leaf: &Leaf,
        value: &Val,
        wire: Wire<'_>,
        shift: Option<u32>,
        mode: Mode,
        with_tag: bool,
    ) {
        let wire_kind = wire_type(leaf);
        let tag = with_tag.then(|| {
            (
                put_tag(wire.number, wire_kind),
                tag_len(wire.number, wire_kind),
            )
        });
        let mut current = if is_copy(leaf) {
            Val::place(value.copied())
        } else {
            value.clone()
        };
        if let Some(shift) = shift {
            w.open(format!(
                "if let Some(v) = {RT}::entity_id::to_wire({}, {shift}) {{",
                current.expr
            ));
            current = Val::place("v");
        }
        if let (Some(mask), Leaf::Scalar(scalar)) = (wire.mask, leaf) {
            let wide = widen(*scalar, &current.expr);
            w.line(format!(
                "let v = {};",
                narrow(*scalar, &format!("{}.encode({wide})", mask_expr(mask)))
            ));
            current = Val::place("v");
        }
        let accumulator = if with_tag { "len" } else { "body" };
        match mode {
            Mode::Len => {
                let tag_len = tag.as_ref().map_or(0, |(_, len)| *len);
                let size = self.len_expr(leaf, &current);
                if tag_len == 0 {
                    w.line(format!("{accumulator} += {size};"));
                } else {
                    w.line(format!("{accumulator} += {tag_len} + {size};"));
                }
            }
            Mode::Encode { .. } => {
                if let Some((put, _)) = &tag {
                    w.line(put);
                }
                for line in self.put_lines(leaf, &current) {
                    w.line(line);
                }
            }
        }
        if shift.is_some() {
            if mode == (Mode::Encode { count: true }) {
                w.reopen("} else {");
                w.line(DROP_ENTITY);
            }
            w.close("}");
        }
    }

    fn packed_code(
        &self,
        w: &mut Writer,
        access: &str,
        leaf: &Leaf,
        number: u32,
        shift: Option<u32>,
        mode: Mode,
    ) {
        let element = Wire { number, mask: None };
        let size_loop = |w: &mut Writer, count: bool| {
            w.line("let mut body = 0;");
            w.open(format!("for &v in &{access} {{"));
            let mode = if count {
                Mode::Encode { count: true }
            } else {
                Mode::Len
            };
            self.measure_element(w, leaf, shift, mode);
            w.close("}");
        };
        match mode {
            Mode::Len => {
                size_loop(w, false);
                w.open("if body != 0 {");
                w.line(format!(
                    "len += {} + {RT}::encode::bytes_len(body);",
                    tag_len(number, WIRE_LEN)
                ));
                w.close("}");
            }
            Mode::Encode { .. } => {
                w.open(format!("if !{access}.is_empty() {{"));
                size_loop(w, true);
                w.open("if body != 0 {");
                w.line(put_tag(number, WIRE_LEN));
                w.line(format!("{RT}::encode::put_varint(out, body as u64);"));
                w.open(format!("for &v in &{access} {{"));
                self.value_code(
                    w,
                    leaf,
                    &Val::place("v"),
                    element,
                    shift,
                    Mode::Encode { count: false },
                    false,
                );
                w.close("}");
                w.close("}");
                w.close("}");
            }
        }
    }

    /// Adds one packed element's size to `body`, counting a left-out id when `mode` says so.
    fn measure_element(&self, w: &mut Writer, leaf: &Leaf, shift: Option<u32>, mode: Mode) {
        let size = |current: &str| self.len_expr(leaf, &Val::place(current));
        match shift {
            None => w.line(format!("body += {};", size("v"))),
            Some(shift) => {
                w.open(format!(
                    "if let Some(v) = {RT}::entity_id::to_wire(v, {shift}) {{"
                ));
                w.line(format!("body += {};", size("v")));
                if mode == (Mode::Encode { count: true }) {
                    w.reopen("} else {");
                    w.line(DROP_ENTITY);
                }
                w.close("}");
            }
        }
    }

    // Each argument varies on its own per call site; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    fn map_code(
        &self,
        w: &mut Writer,
        access: &str,
        key: Scalar,
        value: &Leaf,
        number: u32,
        shift: Option<u32>,
        mode: Mode,
    ) {
        let key_leaf = Leaf::Scalar(key);
        let key_pattern = if is_copy(&key_leaf) { "&k" } else { "k" };
        let value_pattern = if is_copy(value) { "&v" } else { "v" };
        w.open(format!(
            "for ({key_pattern}, {value_pattern}) in &{access} {{"
        ));
        let key_val = if is_copy(&key_leaf) {
            Val::place("k")
        } else {
            Val::reference("k")
        };
        let value_val = if is_copy(value) {
            Val::place("v")
        } else {
            Val::reference("v")
        };
        if let Leaf::Message(target) = value
            && let Some(deliverable) = self.deliverable(*target)
        {
            w.open(format!("if !({deliverable}) {{"));
            if mode == (Mode::Encode { count: true }) {
                w.line(DROP_RAW);
            }
            w.line("continue;");
            w.close("}");
        }
        if let Some(shift) = shift {
            w.open(format!(
                "let Some(k) = {RT}::entity_id::to_wire(k, {shift}) else {{"
            ));
            if mode == (Mode::Encode { count: true }) {
                w.line(DROP_ENTITY);
            }
            w.line("continue;");
            w.close("};");
        }
        let key_wire = wire_type(&key_leaf);
        let value_wire = wire_type(value);
        let value_size = if let Leaf::Message(_) = value {
            w.line(format!(
                "let inner = {}({});",
                self.fn_name_or_trait("len", value),
                value_val.borrow()
            ));
            format!("{RT}::encode::bytes_len(inner)")
        } else {
            self.len_expr(value, &value_val)
        };
        let entry = format!(
            "{} + {} + {} + {value_size}",
            tag_len(MAP_KEY, key_wire),
            self.len_expr(&key_leaf, &key_val),
            tag_len(MAP_VALUE, value_wire)
        );
        match mode {
            Mode::Len => {
                w.line(format!(
                    "len += {} + {RT}::encode::bytes_len({entry});",
                    tag_len(number, WIRE_LEN)
                ));
            }
            Mode::Encode { .. } => {
                w.line(put_tag(number, WIRE_LEN));
                w.line(format!("{RT}::encode::put_varint(out, ({entry}) as u64);"));
                w.line(put_tag(MAP_KEY, key_wire));
                for line in self.put_lines(&key_leaf, &key_val) {
                    w.line(line);
                }
                w.line(put_tag(MAP_VALUE, value_wire));
                if let Leaf::Message(_) = value {
                    w.line(format!("{RT}::encode::put_varint(out, inner as u64);"));
                    w.line(format!(
                        "{}({}, out);",
                        self.fn_name_or_trait("encode", value),
                        value_val.borrow()
                    ));
                } else {
                    for line in self.put_lines(value, &value_val) {
                        w.line(line);
                    }
                }
            }
        }
        w.close("}");
    }

    /// The codec function for a message leaf, or the `Message` method for a common type.
    fn fn_name_or_trait(&self, prefix: &str, leaf: &Leaf) -> String {
        let Leaf::Message(id) = leaf else {
            unreachable!("only message leaves have codec functions");
        };
        if self.schema.message(*id).role == Role::Common {
            let method = match prefix {
                "len" => "encoded_len",
                other => other,
            };
            return format!("{RT}::Message::{method}");
        }
        self.fn_name(prefix, *id)
    }

    fn len_expr(&self, leaf: &Leaf, value: &Val) -> String {
        match leaf {
            // Names the value so its binding counts as used; each Rust width is the wire width.
            Leaf::Scalar(
                Scalar::Double
                | Scalar::Fixed64
                | Scalar::SFixed64
                | Scalar::Float
                | Scalar::Fixed32
                | Scalar::SFixed32,
            ) => format!("::core::mem::size_of_val({})", value.borrow()),
            Leaf::Scalar(Scalar::String | Scalar::Bytes) => {
                format!("{RT}::encode::bytes_len({}.len())", value.expr)
            }
            Leaf::Message(_) => format!(
                "{RT}::encode::bytes_len({}({}))",
                self.fn_name_or_trait("len", leaf),
                value.borrow()
            ),
            Leaf::Scalar(_) | Leaf::Enum(_) => {
                format!(
                    "{RT}::encode::varint_len({})",
                    varint_u64(leaf, &value.expr)
                )
            }
        }
    }

    fn put_lines(&self, leaf: &Leaf, value: &Val) -> Vec<String> {
        let v = &value.expr;
        let fixed32 = |expr: String| vec![format!("{RT}::encode::put_fixed32(out, {expr});")];
        let fixed64 = |expr: String| vec![format!("{RT}::encode::put_fixed64(out, {expr});")];
        match leaf {
            Leaf::Scalar(Scalar::Fixed32) => fixed32(v.clone()),
            Leaf::Scalar(Scalar::SFixed32) => fixed32(format!("{v} as u32")),
            Leaf::Scalar(Scalar::Float) => fixed32(format!("{v}.to_bits()")),
            Leaf::Scalar(Scalar::Fixed64) => fixed64(v.clone()),
            Leaf::Scalar(Scalar::SFixed64) => fixed64(format!("{v} as u64")),
            Leaf::Scalar(Scalar::Double) => fixed64(format!("{v}.to_bits()")),
            Leaf::Scalar(Scalar::String) => {
                vec![format!("{RT}::encode::put_bytes(out, {v}.as_bytes());")]
            }
            Leaf::Scalar(Scalar::Bytes) => {
                vec![format!("{RT}::encode::put_bytes(out, {});", value.borrow())]
            }
            Leaf::Message(_) => vec![
                format!(
                    "let inner = {}({});",
                    self.fn_name_or_trait("len", leaf),
                    value.borrow()
                ),
                format!("{RT}::encode::put_varint(out, inner as u64);"),
                format!(
                    "{}({}, out);",
                    self.fn_name_or_trait("encode", leaf),
                    value.borrow()
                ),
            ],
            Leaf::Scalar(_) | Leaf::Enum(_) => {
                vec![format!(
                    "{RT}::encode::put_varint(out, {});",
                    varint_u64(leaf, v)
                )]
            }
        }
    }

    fn decode_arm(&self, w: &mut Writer, id: MessageId, index: usize) {
        let Some(wire) = self.wire(id, index) else {
            return;
        };
        let message = self.schema.message(id);
        let field = &message.fields[index];
        if message.payload_of_selector(index).is_some() {
            w.line(format!(
                "{} => payload_argument = ::core::option::Option::Some(r.read_varint()? as i32),",
                tag_value(wire.number, WIRE_VARINT)
            ));
            return;
        }
        if field.payload.is_some() {
            w.line(format!(
                "{} => payload_body = ::core::option::Option::Some(r.nested()?),",
                tag_value(wire.number, WIRE_LEN)
            ));
            return;
        }
        let leaf = self.leaf(&field.ty);
        let shift = self.shift.filter(|_| field.entity_id);
        let number = wire.number;
        let access = format!("m.{}", field.rust_name);
        let tag = tag_value(number, wire_type(&leaf));
        if let FieldType::Map { key, .. } = &field.ty {
            self.map_arm(w, &access, *key, &leaf, number, shift);
            return;
        }
        if let Some((variant, oneof_field)) = self.oneof_variant(id, field) {
            let slot = format!("m.{oneof_field}");
            if let Leaf::Message(target) = leaf {
                let init = self.boxed_init(target, field.boxed);
                w.open(format!("{tag} => {{"));
                w.open(format!(
                    "if !::core::matches!({slot}, Some({variant}(_))) {{"
                ));
                w.line(format!("{slot} = Some({variant}({init}));"));
                w.close("}");
                w.open(format!("if let Some({variant}(v)) = &mut {slot} {{"));
                w.line(format!(
                    "{}(v, &mut r.nested()?)?;",
                    self.fn_name_or_trait("merge", &leaf)
                ));
                w.close("}");
                w.close("}");
            } else {
                let read = self.read_transformed(&leaf, "r", wire, shift);
                w.line(format!("{tag} => {slot} = Some({variant}({read})),"));
            }
            return;
        }
        match (field.label, &leaf) {
            (Label::Repeated, Leaf::Message(target)) => {
                w.open(format!("{tag} => {{"));
                w.line(format!("let mut v = {}();", self.init_fn(*target)));
                w.line(format!(
                    "{}(&mut v, &mut r.nested()?)?;",
                    self.fn_name_or_trait("merge", &leaf)
                ));
                w.line(format!("{access}.push(v);"));
                w.close("}");
            }
            (Label::Repeated, Leaf::Scalar(Scalar::String | Scalar::Bytes)) => {
                let read = read_expr(&leaf, "r", number);
                w.line(format!("{tag} => {access}.push({read}),"));
            }
            (Label::Repeated, _) => {
                let packed_tag = tag_value(number, WIRE_LEN);
                w.open(format!("{packed_tag} => {{"));
                w.line("let mut p = r.packed()?;");
                w.open("while !p.is_empty() {");
                w.line(format!(
                    "{access}.push({});",
                    self.read_transformed(&leaf, "p", wire, shift)
                ));
                w.close("}");
                w.close("}");
                let read = self.read_transformed(&leaf, "r", wire, shift);
                w.line(format!("{tag} => {access}.push({read}),"));
            }
            (_, Leaf::Message(target)) => {
                let init = if field.boxed {
                    format!("|| ::std::boxed::Box::new({}())", self.init_fn(*target))
                } else {
                    self.init_fn(*target)
                };
                w.line(format!(
                    "{tag} => {}({access}.get_or_insert_with({init}), &mut r.nested()?)?,",
                    self.fn_name_or_trait("merge", &leaf)
                ));
            }
            (Label::Optional, _) => {
                let read = self.read_transformed(&leaf, "r", wire, shift);
                w.line(format!("{tag} => {access} = Some({read}),"));
            }
            (_, _) if self.absent_fails(id, index) => {
                let read = self.read_transformed(&leaf, "r", wire, shift);
                w.line(format!(
                    "{tag} => {{ {access} = {read}; present_{index} = true; }}"
                ));
            }
            (_, _) => {
                let read = self.read_transformed(&leaf, "r", wire, shift);
                w.line(format!("{tag} => {access} = {read},"));
            }
        }
    }

    /// In a version codec, what `v` of message `target` needs before it may be written.
    fn deliverable(&self, target: MessageId) -> Option<String> {
        if !self.version {
            return None;
        }
        let message = self.schema.message(target);
        let checks: Vec<String> = message
            .payload_fields()
            .map(|(index, _)| {
                format!(
                    "v.{}.deliverable_to(crate::ORIGIN)",
                    message.fields[index].rust_name
                )
            })
            .collect();
        (!checks.is_empty()).then(|| checks.join(" && "))
    }

    /// `write`, skipped and counted when `v` holds a `Raw` from another version.
    fn delivered(
        &self,
        w: &mut Writer,
        target: MessageId,
        mode: Mode,
        write: impl FnOnce(&mut Writer),
    ) {
        let Some(deliverable) = self.deliverable(target) else {
            write(w);
            return;
        };
        w.open(format!("if {deliverable} {{"));
        write(w);
        if mode == (Mode::Encode { count: true }) {
            w.reopen("} else {");
            w.line(DROP_RAW);
        }
        w.close("}");
    }

    fn payload_path(&self, id: MessageId, payload: &PayloadIr) -> String {
        format!(
            "{}::{}",
            self.paths.module(self.schema, id),
            payload.rust_name
        )
    }

    fn has_payload_message(&self, target: MessageId) -> bool {
        self.schema.message(target).role == Role::Shared || self.emits(target)
    }

    /// The selector, written from the payload's variant.
    fn selector_code(
        &self,
        w: &mut Writer,
        id: MessageId,
        selector: usize,
        payload: usize,
        wire: Wire<'_>,
        mode: Mode,
    ) {
        let fields = &self.schema.message(id).fields;
        let leaf = self.leaf(&fields[selector].ty);
        w.line(format!(
            "let argument = m.{}.argument();",
            fields[payload].rust_name
        ));
        let value = Val::place("argument");
        self.guarded(w, "argument.0 != 0", &leaf, &value, wire, None, mode);
    }

    fn payload_code(
        &self,
        w: &mut Writer,
        id: MessageId,
        index: usize,
        payload: &PayloadIr,
        wire: Wire<'_>,
        mode: Mode,
    ) {
        let field = &self.schema.message(id).fields[index];
        let path = self.payload_path(id, payload);
        let tag_len = tag_len(wire.number, WIRE_LEN);
        w.open(format!("match &m.{} {{", field.rust_name));
        w.open(format!("{path}::Raw {{ bytes, .. }} => {{"));
        w.open("if !bytes.is_empty() {");
        match mode {
            Mode::Len => w.line(format!(
                "len += {tag_len} + {RT}::encode::bytes_len(bytes.len());"
            )),
            Mode::Encode { .. } => {
                w.line(put_tag(wire.number, WIRE_LEN));
                w.line(format!("{RT}::encode::put_bytes(out, bytes);"));
            }
        }
        w.close("}");
        w.close("}");
        for variant in &payload.variants {
            if !self.has_payload_message(variant.message) {
                w.line(format!("{path}::{}(_) => {{}}", variant.rust_name));
                continue;
            }
            let leaf = Leaf::Message(variant.message);
            let encode = self.fn_name_or_trait("encode", &leaf);
            w.open(format!("{path}::{}(v) => {{", variant.rust_name));
            self.delivered(w, variant.message, mode, |w| {
                w.line(format!(
                    "let inner = {}(v);",
                    self.fn_name_or_trait("len", &leaf)
                ));
                w.open("if inner != 0 {");
                match mode {
                    Mode::Len => w.line(format!(
                        "len += {tag_len} + {RT}::encode::bytes_len(inner);"
                    )),
                    Mode::Encode { .. } => {
                        w.line(put_tag(wire.number, WIRE_LEN));
                        w.line(format!("{RT}::encode::put_varint(out, inner as u64);"));
                        w.line(format!("{encode}(v, out);"));
                    }
                }
                if mode == (Mode::Encode { count: true }) {
                    // Encoding nothing still counts what the inner encode leaves out.
                    w.reopen("} else {");
                    w.line(format!("{encode}(v, &mut ::std::vec::Vec::new());"));
                }
                w.close("}");
            });
            w.close("}");
        }
        w.close("}");
    }

    /// The base codec keeps a raw payload's origin as varint field `MAX_FIELD_NUMBER`.
    fn origin_code(&self, w: &mut Writer, id: MessageId, mode: Mode) {
        if self.version {
            return;
        }
        let message = self.schema.message(id);
        for (index, payload) in message.payload_fields() {
            w.open(format!(
                "if let {}::Raw {{ origin, bytes, .. }} = &m.{} && !bytes.is_empty() && *origin != 0 {{",
                self.payload_path(id, payload),
                message.fields[index].rust_name
            ));
            match mode {
                Mode::Len => w.line(format!(
                    "len += {} + {RT}::encode::varint_len(u64::from(*origin));",
                    tag_len(MAX_FIELD_NUMBER, WIRE_VARINT)
                )),
                Mode::Encode { .. } => {
                    w.line(put_tag(MAX_FIELD_NUMBER, WIRE_VARINT));
                    w.line(format!(
                        "{RT}::encode::put_varint(out, u64::from(*origin));"
                    ));
                }
            }
            w.close("}");
        }
    }

    /// A version's unknown fields go back to that version only, through base in `CARRIER_FIELD`.
    fn unknown_code(&self, w: &mut Writer, id: MessageId, mode: Mode) {
        let call = match (self.schema.message(id).role, self.version, mode) {
            (Role::Shared | Role::Internal, _, Mode::Len) => {
                "len += m.unknown_fields.encoded_len();"
            }
            (Role::Shared | Role::Internal, _, Mode::Encode { .. }) => {
                "m.unknown_fields.encode(out);"
            }
            (Role::Base, true, Mode::Len) => {
                "len += m.unknown_fields.encoded_len_for(crate::ORIGIN);"
            }
            (Role::Base, true, Mode::Encode { .. }) => {
                "m.unknown_fields.encode_for(crate::ORIGIN, out);"
            }
            (Role::Base, false, Mode::Len) => "len += m.unknown_fields.carried_len();",
            (Role::Base, false, Mode::Encode { .. }) => "m.unknown_fields.encode_carried(out);",
            _ => return,
        };
        w.line(call);
    }

    /// What `merge_` keeps until both the selector and the payload may have arrived.
    fn payload_locals(&self, w: &mut Writer, id: MessageId, keeps_origin: bool) {
        let Some((index, payload)) = self.schema.message(id).payload_fields().next() else {
            return;
        };
        if self.wire(id, payload.selector).is_some() {
            w.line("let mut payload_argument: ::core::option::Option<i32> = ::core::option::Option::None;");
        }
        if self.wire(id, index).is_some() {
            w.line(format!(
                "let mut payload_body: ::core::option::Option<{RT}::Reader<'_>> = ::core::option::Option::None;"
            ));
        }
        if keeps_origin {
            w.line("let mut payload_origin: ::core::option::Option<u16> = ::core::option::Option::None;");
        }
    }

    /// Builds the payload from what `merge_` read; a version without the payload field reads none.
    fn payload_resolution(&self, w: &mut Writer, id: MessageId) {
        let message = self.schema.message(id);
        let Some((index, payload)) = message.payload_fields().next() else {
            return;
        };
        if self.wire(id, payload.selector).is_none() {
            return;
        }
        let access = format!("m.{}", message.fields[index].rust_name);
        let path = self.payload_path(id, payload);
        let argument = self.paths.enumeration(self.schema, payload.argument);
        let has_body = self.wire(id, index).is_some();
        let changed =
            format!("payload_argument.is_some_and(|argument| argument != {access}.argument().0)");
        // A chunk with only the selector keeps the earlier payload, as proto3 keeps absent bytes.
        if has_body {
            w.open(format!("if payload_body.is_some() || {changed} {{"));
        } else {
            w.open(format!("if {changed} {{"));
        }
        w.line(format!(
            "let argument = payload_argument.unwrap_or({access}.argument().0);"
        ));
        let variants: Vec<_> = payload
            .variants
            .iter()
            .filter(|variant| self.has_payload_message(variant.message))
            .collect();
        let binding = if variants.is_empty() {
            "body"
        } else {
            "mut body"
        };
        let empty = format!("{RT}::Reader::new(&[])");
        if has_body {
            w.line(format!(
                "let {binding} = payload_body.unwrap_or_else(|| {empty});"
            ));
        } else {
            w.line(format!("let {binding} = {empty};"));
        }
        w.open(format!("{access} = match argument {{"));
        // A base payload carrying an origin is in that version's numbering, so it stays raw.
        let guard = if self.version {
            ""
        } else {
            " if payload_origin.is_none()"
        };
        for variant in variants {
            w.open(format!("{}{guard} => {{", variant.number));
            w.line(format!("let mut v = {}();", self.init_fn(variant.message)));
            w.line(format!(
                "{}(&mut v, &mut body)?;",
                self.fn_name_or_trait("merge", &Leaf::Message(variant.message))
            ));
            let value = if variant.boxed {
                "::std::boxed::Box::new(v)"
            } else {
                "v"
            };
            w.line(format!("{path}::{}({value})", variant.rust_name));
            w.close("}");
        }
        let origin = if self.version {
            "crate::ORIGIN"
        } else {
            "payload_origin.unwrap_or(0)"
        };
        w.open("_ => {");
        w.line("let bytes = body.remaining().to_vec();");
        w.line(format!(
            "let origin = if bytes.is_empty() {{ 0 }} else {{ {origin} }};"
        ));
        w.line(format!(
            "{path}::Raw {{ argument: {argument}(argument), origin, bytes }}"
        ));
        w.close("}");
        w.close("};");
        w.close("}");
    }

    fn boxed_init(&self, target: MessageId, boxed: bool) -> String {
        let init = format!("{}()", self.init_fn(target));
        if boxed {
            format!("::std::boxed::Box::new({init})")
        } else {
            init
        }
    }

    fn map_arm(
        &self,
        w: &mut Writer,
        access: &str,
        key: Scalar,
        value: &Leaf,
        number: u32,
        shift: Option<u32>,
    ) {
        let key_leaf = Leaf::Scalar(key);
        // Errors inside an entry name the map field, as the reflective decoder does.
        let key_wire = Wire { number, mask: None };
        w.open(format!("{} => {{", tag_value(number, WIRE_LEN)));
        w.line("let mut e = r.nested()?;");
        w.line("let mut k = ::core::default::Default::default();");
        match value {
            Leaf::Message(target) => w.line(format!("let mut v = {}();", self.init_fn(*target))),
            _ => w.line("let mut v = ::core::default::Default::default();"),
        }
        w.open("while !e.is_empty() {");
        w.open("match e.read_tag()? {");
        w.line(format!(
            "{} => k = {},",
            tag_value(MAP_KEY, wire_type(&key_leaf)),
            self.read_transformed(&key_leaf, "e", key_wire, shift)
        ));
        let value_tag = tag_value(MAP_VALUE, wire_type(value));
        if let Leaf::Message(_) = value {
            w.line(format!(
                "{value_tag} => {}(&mut v, &mut e.nested()?)?,",
                self.fn_name_or_trait("merge", value)
            ));
        } else {
            w.line(format!(
                "{value_tag} => v = {},",
                read_expr(value, "e", number)
            ));
        }
        w.line("tag => e.skip(tag)?,");
        w.close("}");
        w.close("}");
        w.line(format!("{access}.insert(k, v);"));
        w.close("}");
    }

    /// The read expression with the mask removed, then the entity id made neutral.
    fn read_transformed(
        &self,
        leaf: &Leaf,
        reader: &str,
        wire: Wire<'_>,
        shift: Option<u32>,
    ) -> String {
        let read = read_expr(leaf, reader, wire.number);
        let mask = wire.mask.filter(|_| matches!(leaf, Leaf::Scalar(_)));
        if mask.is_none() && shift.is_none() {
            return read;
        }
        let Leaf::Scalar(scalar) = leaf else {
            unreachable!("only integer scalars carry masks and entity ids");
        };
        let unmask = |value: &str| {
            let wide = widen(*scalar, value);
            narrow(
                *scalar,
                &format!("{}.decode({wide})", mask_expr(mask.expect("checked"))),
            )
        };
        let entity = |value: &str, shift: u32| {
            format!(
                "{RT}::entity_id::from_wire({value}, {shift}).ok_or({RT}::DecodeError::InvalidEntityId {{ field: {} }})?",
                wire.number
            )
        };
        match (mask, shift) {
            (Some(_), Some(shift)) => {
                format!(
                    "{{ let v = {read}; let v = {}; {} }}",
                    unmask("v"),
                    entity("v", shift)
                )
            }
            (Some(_), None) => format!("{{ let v = {read}; {} }}", unmask("v")),
            (None, Some(shift)) => entity(&read, shift),
            (None, None) => unreachable!("returned above"),
        }
    }
}

const DROP_ENTITY: &str =
    "crate::ENTITY_DROPS.fetch_add(1, ::core::sync::atomic::Ordering::Relaxed);";
const DROP_RAW: &str = "crate::RAW_DROPS.fetch_add(1, ::core::sync::atomic::Ordering::Relaxed);";

fn push_lines(w: &mut Writer, text: &str) {
    for line in text.lines() {
        w.line(line);
    }
}

fn non_default(leaf: &Leaf, access: &str) -> String {
    match leaf {
        Leaf::Scalar(Scalar::Float | Scalar::Double) => format!("{access}.to_bits() != 0"),
        Leaf::Scalar(Scalar::Bool) => access.to_owned(),
        Leaf::Scalar(Scalar::String | Scalar::Bytes) => format!("!{access}.is_empty()"),
        Leaf::Enum(_) => format!("{access}.0 != 0"),
        Leaf::Scalar(_) => format!("{access} != 0"),
        Leaf::Message(_) => unreachable!("messages are optional"),
    }
}

fn varint_u64(leaf: &Leaf, v: &str) -> String {
    match leaf {
        Leaf::Scalar(Scalar::Int32) => format!("{v} as i64 as u64"),
        Leaf::Scalar(Scalar::Int64) => format!("{v} as u64"),
        Leaf::Scalar(Scalar::UInt32 | Scalar::Bool) => format!("u64::from({v})"),
        Leaf::Scalar(Scalar::SInt32) => format!("u64::from({RT}::encode::zigzag32({v}))"),
        Leaf::Scalar(Scalar::SInt64) => format!("{RT}::encode::zigzag64({v})"),
        Leaf::Enum(_) => format!("{v}.0 as i64 as u64"),
        _ => v.to_owned(),
    }
}

fn read_expr(leaf: &Leaf, r: &str, number: u32) -> String {
    match leaf {
        Leaf::Scalar(scalar) => match scalar {
            Scalar::Int32 => format!("{r}.read_varint()? as i32"),
            Scalar::Int64 => format!("{r}.read_varint()? as i64"),
            Scalar::UInt32 => format!("{r}.read_varint()? as u32"),
            Scalar::UInt64 => format!("{r}.read_varint()?"),
            Scalar::SInt32 => format!("{RT}::encode::unzigzag32({r}.read_varint()? as u32)"),
            Scalar::SInt64 => format!("{RT}::encode::unzigzag64({r}.read_varint()?)"),
            Scalar::Bool => format!("{r}.read_varint()? != 0"),
            Scalar::Fixed32 => format!("{r}.read_fixed32()?"),
            Scalar::SFixed32 => format!("{r}.read_fixed32()? as i32"),
            Scalar::Float => format!("f32::from_bits({r}.read_fixed32()?)"),
            Scalar::Fixed64 => format!("{r}.read_fixed64()?"),
            Scalar::SFixed64 => format!("{r}.read_fixed64()? as i64"),
            Scalar::Double => format!("f64::from_bits({r}.read_fixed64()?)"),
            Scalar::String => format!("{r}.read_string({number})?.to_owned()"),
            Scalar::Bytes => format!("{r}.read_bytes()?.to_vec()"),
        },
        Leaf::Enum(path) => format!("{path}({r}.read_varint()? as i32)"),
        Leaf::Message(_) => unreachable!("messages are merged, not read"),
    }
}
