use crate::diag::{DiagnosticKind, Diagnostics};
use crate::ir::{EnumId, FieldType, Label, Role, Scalar, Schema};

/// Checks every `payload_by` field; typed payload emission is not built, so each is refused.
pub(crate) fn check_payloads(schema: &Schema, diags: &mut Diagnostics) {
    for message in &schema.messages {
        for field in &message.fields {
            let Some(selector_name) = &field.payload_by else {
                continue;
            };
            let location = format!("{}.{}", message.dotted, field.proto_name);
            let mut error =
                |text: String| diags.error(DiagnosticKind::PayloadInvalid, &location, text);
            let singular = field.label != Label::Repeated && field.oneof.is_none();
            if field.ty != FieldType::Scalar(Scalar::Bytes) || !singular {
                error("payload_by belongs on a singular bytes field".to_owned());
            }
            let selector = message
                .fields
                .iter()
                .find(|f| f.proto_name == *selector_name);
            match selector {
                Some(selector) if selector.label != Label::Repeated && selector.oneof.is_none() => {
                    if let FieldType::Enum(enumeration) = selector.ty {
                        check_mappings(schema, enumeration, &mut error);
                    } else {
                        error(format!("payload_by `{selector_name}` is not an enum"));
                    }
                }
                _ => error(format!(
                    "payload_by `{selector_name}` is not a singular sibling"
                )),
            }
            error(
                "typed payload emission is not built yet: the selector order, the empty `Raw` \
                 and reflective drop counting are still open"
                    .to_owned(),
            );
        }
    }
}

fn check_mappings(schema: &Schema, enumeration: EnumId, error: &mut impl FnMut(String)) {
    for value in &schema.enumeration(enumeration).values {
        let Some(target) = &value.payload else {
            continue;
        };
        let full = format!("{}.{target}", schema.package);
        let found = schema
            .by_name
            .get(&full)
            .or_else(|| schema.by_name.get(target))
            .map(|id| schema.message(*id).role);
        if !matches!(found, Some(Role::Base | Role::Shared)) {
            error(format!(
                "{} names `{target}`, which is not a base message",
                value.proto_name
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::diag::DiagnosticKind;
    use crate::test_support::base;

    const ENUM: &str = "enum CombatTypeArgument {\n  COMBAT_TYPE_ARGUMENT_NONE = 0;\n\
        COMBAT_TYPE_ARGUMENT_EVT_BEING_HIT = 1 [(open_shen.payload) = \"EvtBeingHitInfo\"];\n}\n";

    #[test]
    fn payload_naming_a_missing_message_is_an_error() {
        let (_, kinds) = base(&format!(
            "{ENUM}message CombatInvokeEntry {{\n\
             bytes combat_data = 1 [(open_shen.payload_by) = \"argument_type\"];\n\
             CombatTypeArgument argument_type = 2; }}"
        ));
        assert!(
            kinds
                .iter()
                .all(|kind| *kind == DiagnosticKind::PayloadInvalid)
        );
        assert_eq!(
            kinds.len(),
            2,
            "the missing message, then the unbuilt emission"
        );
    }

    #[test]
    fn payload_by_naming_a_non_enum_sibling_is_an_error() {
        let (_, kinds) = base(
            "message EvtBeingHitInfo {}\nmessage CombatInvokeEntry {\n\
             bytes combat_data = 1 [(open_shen.payload_by) = \"argument_type\"];\n\
             uint32 argument_type = 2; }",
        );
        assert_eq!(kinds.len(), 2);
        assert!(
            kinds
                .iter()
                .all(|kind| *kind == DiagnosticKind::PayloadInvalid)
        );
    }
}
