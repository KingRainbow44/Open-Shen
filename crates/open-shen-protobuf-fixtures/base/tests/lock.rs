use std::path::Path;

#[test]
fn fixture_schemas_match_their_lock_files() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
    open_shen_protobuf_compiler::lock::check(&path, open_shen_protobuf_fixtures_base::SCHEMA_LOCK);
}
