include!(concat!(
    env!("OUT_DIR"),
    "/open_shen.feature_role_combat.rs"
));

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, SCHEMA_LOCK);
    }
}
