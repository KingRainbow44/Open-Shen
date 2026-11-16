//! Golden vectors; the pads match Starlight's code, the blobs use our domain, not Starlight's.

use open_shen_crypto::{Ec2b, Mt19937_64, SessionSeed, session_pad};
use rsa::sha2::{Digest, Sha256};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[test]
fn mt19937_64_matches_the_cpp_standard_check_value() {
    let mut mt = Mt19937_64::new(5489);
    for _ in 1..10_000 {
        mt.next_u64();
    }
    assert_eq!(mt.next_u64(), 9981545732273789042);
}

#[test]
fn session_pad_matches_the_golden_vectors() {
    let vectors = [
        (
            0,
            "00d553eb7a1b830f3c9b3239e4b40977",
            "4e9e927e41b4a46e746dd83cbead2819be86f3c841a62581d41d538479e3a51e",
        ),
        (
            0x0123_4567_89AB_CDEF,
            "d88d9e32f92a4309381f36b62916185c",
            "178eb674152c801822ff41fe7f2b734f4c03050bc62383fe52a3d2e52e5dfb98",
        ),
        // Grasscutter's `ENCRYPT_SEED`; the pad equals its shipped `secretKey.bin`.
        (
            11468049314633205968,
            "a15408f45fbdffdf97418e1dd75830a9",
            "6469a0786dcf191e4f7794aaf839c4f20e8c9b98574f4fd1b4d2b128a987296a",
        ),
    ];
    for (seed, first_16, digest) in vectors {
        let pad = session_pad(SessionSeed(seed));
        assert_eq!(hex(&pad.as_bytes()[..16]), first_16, "seed {seed}");
        assert_eq!(sha256_hex(pad.as_bytes()), digest, "seed {seed}");
    }
}

#[test]
fn generate_matches_the_golden_blob() {
    let blob = Ec2b::generate(b"dev");
    assert_eq!(
        sha256_hex(blob.as_bytes()),
        "27e1469cc34c82b98c3b786c6c4cfa3a4d4b348677d28e135aa9ac4f6406ef48"
    );
    assert_eq!(
        hex(&blob.as_bytes()[8..24]),
        "7b43ab11ca299656853bab3cd005156b"
    );
}

#[test]
fn for_region_is_generate_over_the_region_name() {
    assert_eq!(
        sha256_hex(Ec2b::for_region("dev").as_bytes()),
        "27e1469cc34c82b98c3b786c6c4cfa3a4d4b348677d28e135aa9ac4f6406ef48"
    );
}

#[test]
fn derive_pad_matches_the_golden_vector() {
    let pad = Ec2b::generate(b"dev").derive_pad();
    assert_eq!(
        hex(&pad.as_bytes()[..16]),
        "c0cda6ba295e09648ea0440a59fabd7f"
    );
    assert_eq!(
        sha256_hex(pad.as_bytes()),
        "d0179060fb26f0b9a4503710e19b6eb3352ef7a2fd370cf15de0e40f62d70854"
    );
}
