use std::collections::HashSet;

use crate::diag::{DiagnosticKind, Diagnostics};
use crate::ir::{
    EnumId, FieldType, Label, MessageId, MessageIr, PayloadIr, PayloadVariant, Role, Scalar, Schema,
};
use crate::names::camel_ident;

/// Checks every `payload_by` field and fills in its `PayloadIr`.
pub(crate) fn resolve_payloads(schema: &mut Schema, diags: &mut Diagnostics) {
    let mut resolved = Vec::new();
    for id in schema.ids() {
        let message = schema.message(id);
        let mut count = 0;

        for (index, field) in message.fields.iter().enumerate() {
            let Some(selector_name) = &field.payload_by else {
                continue;
            };

            count += 1;
            let location = format!("{}.{}", message.dotted, field.proto_name);
            let mut error =
                |text: String| diags.error(DiagnosticKind::PayloadInvalid, &location, text);
            if count == 2 {
                error("a message holds at most one payload_by field".to_owned());
            }

            if message.command_id.is_some() || message.standalone {
                error("a command or standalone message cannot carry a payload".to_owned());
            }

            let implicit_bytes = field.ty == FieldType::Scalar(Scalar::Bytes)
                && field.label == Label::Implicit
                && field.oneof.is_none();
            if !implicit_bytes {
                error("payload_by belongs on an implicit bytes field outside a oneof".to_owned());
            }

            let Some((selector, argument)) = selector(message, selector_name, &mut error) else {
                continue;
            };

            let Some(variants) = variants(schema, argument, &location, diags) else {
                continue;
            };

            let payload = PayloadIr {
                selector,
                argument,
                rust_name: camel_ident(&field.proto_name),
                variants,
            };

            resolved.push((id, index, payload));
        }
    }

    for (id, index, payload) in resolved {
        schema.messages[id.0].fields[index].payload = Some(payload);
    }
}

fn selector(
    message: &MessageIr,
    name: &str,
    error: &mut impl FnMut(String),
) -> Option<(usize, EnumId)> {
    let found = message
        .fields
        .iter()
        .position(|field| field.proto_name == name);
    let Some(index) = found else {
        error(format!("payload_by `{name}` is not a sibling field"));
        return None;
    };

    let field = &message.fields[index];

    match field.ty {
        FieldType::Enum(argument) if field.label == Label::Implicit && field.oneof.is_none() => {
            Some((index, argument))
        }
        _ => {
            error(format!(
                "payload_by `{name}` is not an implicit enum outside a oneof"
            ));
            None
        }
    }
}

/// One variant per mapped number.
///
/// None once a mapping is invalid.
fn variants(
    schema: &Schema,
    argument: EnumId,
    location: &str,
    diags: &mut Diagnostics,
) -> Option<Vec<PayloadVariant>> {
    let mut variants = Vec::new();
    let mut numbers = HashSet::new();
    let mut names = HashSet::from(["Raw".to_owned()]);
    let mut valid = true;
    for value in &schema.enumeration(argument).values {
        let Some(target) = &value.payload else {
            continue;
        };

        let Some(message) = payload_message(schema, target) else {
            let text = format!(
                "{} names `{target}`, which is not a base or shared message",
                value.proto_name
            );
            diags.error(DiagnosticKind::PayloadInvalid, location, text);
            valid = false;
            continue;
        };

        if !numbers.insert(value.number) {
            let text = format!(
                "{} names a payload for number {}, which another constant already maps",
                value.proto_name, value.number
            );
            diags.error(DiagnosticKind::PayloadInvalid, location, text);
            valid = false;
            continue;
        }

        let rust_name = camel_ident(value.rust_name.trim_start_matches("r#"));
        if !names.insert(rust_name.clone()) {
            let text = format!("payload variant `{rust_name}` is taken");
            diags.error(DiagnosticKind::NameCollision, location, text);
            valid = false;
        }

        variants.push(PayloadVariant {
            number: value.number,
            rust_name,
            message,
            boxed: false,
        });
    }

    valid.then_some(variants)
}

fn payload_message(schema: &Schema, target: &str) -> Option<MessageId> {
    let full = format!("{}.{target}", schema.package);
    let id = *schema
        .by_name
        .get(&full)
        .or_else(|| schema.by_name.get(target))?;

    matches!(schema.message(id).role, Role::Base | Role::Shared).then_some(id)
}

#[cfg(test)]
mod tests {
    use crate::diag::DiagnosticKind;
    use crate::ir::{MessageIr, Schema};
    use crate::test_support::base;

    const ENUM: &str = "enum CombatTypeArgument {\n  COMBAT_TYPE_ARGUMENT_NONE = 0;\n\
        COMBAT_TYPE_ARGUMENT_EVT_BEING_HIT = 1 [(open_shen.payload) = \"EvtBeingHitInfo\"];\n}\n";
    const ENTRY: &str = "message CombatInvokeEntry {\n\
        bytes combat_data = 1 [(open_shen.payload_by) = \"argument_type\"];\n\
        CombatTypeArgument argument_type = 2; }\n";
    const HIT: &str = "message EvtBeingHitInfo { uint32 attacker_id = 1; }\n";

    fn message<'s>(schema: &'s Schema, name: &str) -> &'s MessageIr {
        schema.message(schema.by_name[&format!("open_shen.proto.{name}")])
    }

    #[test]
    fn payload_naming_a_missing_message_is_an_error() {
        let (_, kinds) = base(&format!("{ENUM}{ENTRY}"));
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid]);
    }

    #[test]
    fn payload_by_naming_a_non_enum_sibling_is_an_error() {
        let (_, kinds) = base(
            "message EvtBeingHitInfo {}\nmessage CombatInvokeEntry {\n\
             bytes combat_data = 1 [(open_shen.payload_by) = \"argument_type\"];\n\
             uint32 argument_type = 2; }",
        );
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid]);
        let (_, kinds) = base(&format!(
            "{ENUM}{HIT}message CombatInvokeEntry {{\n\
             bytes combat_data = 1 [(open_shen.payload_by) = \"argument_type\"];\n\
             optional CombatTypeArgument argument_type = 2; }}"
        ));
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid], "optional selector");
    }

    #[test]
    fn payload_by_on_a_command_or_twice_in_one_message_is_an_error() {
        let (_, kinds) = base(&format!(
            "{ENUM}{HIT}message CombatInvocationsNotify {{\n\
             option (open_shen.command) = 1;\n\
             bytes combat_data = 1 [(open_shen.payload_by) = \"argument_type\"];\n\
             CombatTypeArgument argument_type = 2; }}"
        ));
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid], "command");
        let (_, kinds) = base(&format!(
            "{ENUM}{HIT}message E {{\n\
             bytes a = 1 [(open_shen.payload_by) = \"t\"];\n\
             bytes b = 2 [(open_shen.payload_by) = \"t\"];\n\
             CombatTypeArgument t = 3; }}"
        ));
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid], "twice");
        let (_, kinds) = base(&format!(
            "{ENUM}{HIT}message E {{\n\
             optional bytes a = 1 [(open_shen.payload_by) = \"t\"];\n\
             CombatTypeArgument t = 3; }}"
        ));
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid], "optional bytes");
    }

    #[test]
    fn payload_variants_are_the_camel_cased_constants_of_each_mapped_value() {
        let (schema, kinds) = base(&format!("{ENUM}{HIT}{ENTRY}"));
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        let entry = message(&schema, "CombatInvokeEntry");
        assert!(entry.has_module);
        let payload = entry.fields[0].payload.as_ref().expect("resolved");
        assert_eq!(
            (payload.selector, payload.rust_name.as_str()),
            (1, "CombatData")
        );
        let hit = schema.by_name["open_shen.proto.EvtBeingHitInfo"];
        let variants: Vec<_> = payload
            .variants
            .iter()
            .map(|v| (v.number, v.rust_name.as_str(), v.message))
            .collect();
        assert_eq!(variants, [(1, "EvtBeingHit", hit)]);
        assert_eq!(entry.payload_of_selector(1), Some(0));

        let raw = "enum CombatTypeArgument {\n  COMBAT_TYPE_ARGUMENT_NONE = 0;\n\
            COMBAT_TYPE_ARGUMENT_RAW = 1 [(open_shen.payload) = \"EvtBeingHitInfo\"];\n}\n";
        let (_, kinds) = base(&format!("{raw}{HIT}{ENTRY}"));
        assert_eq!(kinds, [DiagnosticKind::NameCollision]);
    }

    #[test]
    fn payload_on_two_aliases_of_one_number_is_an_error() {
        let aliased = "enum CombatTypeArgument {\n  option allow_alias = true;\n\
            COMBAT_TYPE_ARGUMENT_NONE = 0;\n\
            COMBAT_TYPE_ARGUMENT_HIT = 1 [(open_shen.payload) = \"EvtBeingHitInfo\"];\n\
            COMBAT_TYPE_ARGUMENT_STRIKE = 1 [(open_shen.payload) = \"EvtBeingHitInfo\"];\n}\n";
        let (_, kinds) = base(&format!("{aliased}{HIT}{ENTRY}"));
        assert_eq!(kinds, [DiagnosticKind::PayloadInvalid]);
    }
}
