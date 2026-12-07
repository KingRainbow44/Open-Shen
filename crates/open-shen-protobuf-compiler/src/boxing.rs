use crate::ir::{FieldType, Label, MessageId, Schema};

/// Boxes each singular message field and payload variant inside its owner's component.
pub(crate) fn mark_boxed(schema: &mut Schema) {
    let component = components(schema);
    for (owner, message) in schema.messages.iter_mut().enumerate() {
        for field in &mut message.fields {
            if let FieldType::Message(target) = field.ty {
                field.boxed =
                    field.label != Label::Repeated && component[target.0] == component[owner];
            }
            for variant in field.payload.iter_mut().flat_map(|p| &mut p.variants) {
                variant.boxed = component[variant.message.0] == component[owner];
            }
        }
    }
}

/// Tarjan's algorithm with an explicit stack.
///
/// Returns the component index per message.
fn components(schema: &Schema) -> Vec<usize> {
    const UNVISITED: usize = usize::MAX;
    let count = schema.messages.len();
    let mut index = vec![UNVISITED; count];
    let mut low = vec![0; count];
    let mut on_stack = vec![false; count];
    let mut component = vec![UNVISITED; count];
    let mut stack = Vec::new();
    let mut next_index = 0;
    let mut next_component = 0;
    for root in schema.ids() {
        if index[root.0] != UNVISITED {
            continue;
        }

        let mut work: Vec<(MessageId, Vec<MessageId>)> = Vec::new();
        index[root.0] = next_index;
        low[root.0] = next_index;
        next_index += 1;
        stack.push(root);
        on_stack[root.0] = true;
        work.push((root, singular_edges(schema, root).collect()));

        while let Some((node, edges)) = work.last_mut() {
            let node = *node;
            if let Some(target) = edges.pop() {
                if index[target.0] == UNVISITED {
                    index[target.0] = next_index;
                    low[target.0] = next_index;
                    next_index += 1;
                    stack.push(target);
                    on_stack[target.0] = true;
                    work.push((target, singular_edges(schema, target).collect()));
                } else if on_stack[target.0] {
                    low[node.0] = low[node.0].min(index[target.0]);
                }

                continue;
            }

            work.pop();
            if let Some((parent, _)) = work.last() {
                low[parent.0] = low[parent.0].min(low[node.0]);
            }

            if low[node.0] == index[node.0] {
                while let Some(member) = stack.pop() {
                    on_stack[member.0] = false;
                    component[member.0] = next_component;

                    if member == node {
                        break;
                    }
                }

                next_component += 1;
            }
        }
    }

    component
}

fn singular_edges(schema: &Schema, id: MessageId) -> impl Iterator<Item = MessageId> + '_ {
    let fields = &schema.message(id).fields;
    let singular = fields.iter().filter_map(|field| match field.ty {
        FieldType::Message(target) if field.label != Label::Repeated => Some(target),
        _ => None,
    });
    let payloads = fields
        .iter()
        .flat_map(|field| field.payload.iter().flat_map(|p| &p.variants))
        .map(|variant| variant.message);

    singular.chain(payloads)
}

#[cfg(test)]
mod tests {
    use crate::test_support::base;

    #[test]
    fn self_recursive_singular_fields_are_boxed_and_repeated_ones_are_not() {
        let (schema, _) = base(
            "message Node { Node next = 1; repeated Node children = 2; Leaf leaf = 3;\n\
             oneof pick { Node other = 4; } }\n\
             message Leaf { uint32 a = 1; }\n\
             message Ping { Pong pong = 1; } message Pong { Ping ping = 1; Leaf leaf = 2; }",
        );
        let schema = schema.unwrap();
        let boxed = |message: &str| -> Vec<bool> {
            let id = schema.by_name[&format!("open_shen.proto.{message}")];
            schema.message(id).fields.iter().map(|f| f.boxed).collect()
        };

        assert_eq!(boxed("Node"), [true, false, false, true]);
        assert_eq!(boxed("Ping"), [true]);
        assert_eq!(boxed("Pong"), [true, false]);
    }

    #[test]
    fn payload_variant_in_its_owners_component_is_boxed() {
        let (schema, kinds) = base(
            "enum Arg { ARG_NONE = 0; ARG_SELF = 1 [(open_shen.payload) = \"Node\"];\n\
             ARG_LEAF = 2 [(open_shen.payload) = \"Leaf\"]; }\n\
             message Node { bytes data = 1 [(open_shen.payload_by) = \"arg\"]; Arg arg = 2; }\n\
             message Leaf { uint32 a = 1; }",
        );
        assert_eq!(kinds, []);
        let schema = schema.unwrap();
        let node = schema.message(schema.by_name["open_shen.proto.Node"]);
        let payload = node.fields[0].payload.as_ref().unwrap();
        let boxed: Vec<bool> = payload.variants.iter().map(|v| v.boxed).collect();
        assert_eq!(boxed, [true, false]);
    }
}
