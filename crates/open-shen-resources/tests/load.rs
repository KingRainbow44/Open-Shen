use std::path::PathBuf;

use open_shen_resources::{PackDir, PackError, ResourcesConfig};

#[test]
fn a_missing_pack_directory_names_the_configured_path() {
    let path = PathBuf::from("packs/does-not-exist/7.2");

    let Err(error) = PackDir::open(&ResourcesConfig { path: path.clone() }) else {
        panic!("opened a pack that does not exist");
    };

    assert!(
        matches!(&error, PackError::Missing(missing) if *missing == path),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "resource pack not found at packs/does-not-exist/7.2 (resources.path)"
    );
}
