//! The 7.2 client's patch points and the signatures that find them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    ServerKeyLoad,
    SignCheck,
    SdkRsaEncrypt,
    PtrToStringAnsi,
    MakeInitialUrl,
    BrowserLoadUrl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Text,
    Il2cpp,
}

impl Section {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => ".text",
            Self::Il2cpp => "il2cpp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Required,
    Optional,
}

/// The x86-64 encoding number of a register, which is also its slot in the server key stub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpr {
    Rbx = 3,
    Rdi = 7,
}

impl Gpr {
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// At `ServerKeyLoad`, after the client checked its own key: the DER buffer, `30 82` first.
pub const SERVER_KEY_BUFFER: Gpr = Gpr::Rdi;
/// At `ServerKeyLoad`: the DER length, 270 for the built-in server key.
pub const SERVER_KEY_LEN: Gpr = Gpr::Rbx;
/// `SignCheck` takes digest, digest length, signature, its length, DER key, its length. 1 is valid.
pub const SIGN_CHECK_OK: u32 = 1;

#[derive(Debug)]
pub struct Signature {
    pub site: Site,
    pub section: Section,
    pub need: Need,
    pub offset: u32, // 0 for an entry; the mid-function distance
    pub candidates: &'static [&'static str], // oldest first; a new client build appends one
}

/// Table order is resolve order: `PtrToStringAnsi` must come before the string hooks.
pub static SIGNATURES: [Signature; 6] = [
    Signature {
        site: Site::ServerKeyLoad,
        section: Section::Text,
        need: Need::Required,
        offset: 0x2bf2,
        candidates: &[
            "55 41 57 41 56 41 55 41 54 56 57 53 48 83 EC 48 48 8D 6C 24 40 44 8B 9D 88 00 00 00 4C 8B B5 80 00 00 00 48 8B 75 78 48 8B 5D 70 48 8B 05 ? ? ? ? 48 31 E8 48 89 45 00 8B 05 ? ? ? ? 83 E0 01 4C 8D 15 ? ? ? ? 4D 8B 14 C2 4D 85 D2 74 ?",
        ],
    },
    Signature {
        site: Site::SignCheck,
        section: Section::Text,
        need: Need::Required,
        offset: 0,
        candidates: &[
            "55 41 57 41 56 41 54 56 57 53 48 83 EC 10 48 8D 6C 24 10 8B 75 68 48 8B 7D 60 48 8B 05 ? ? ? ? 48 31 E8 48 89 45 F8 8B 05 ? ? ? ? 83 E0 01 4C 8D 15 ? ? ? ? 4D 8B 14 C2 4D 85 D2 74 ?",
        ],
    },
    Signature {
        site: Site::PtrToStringAnsi,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &["56 48 83 EC 20 48 85 C9 74 17 48 89 CE E8 ? ? ? ? 48 89 F1 89 C2"],
    },
    Signature {
        site: Site::SdkRsaEncrypt,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &[
            "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 78 49 89 D6 48 89 CE 48 8B 0D ? ? ? ? E8 ? ? ? ? 49 89 C5 C6 40 33 01",
        ],
    },
    Signature {
        site: Site::MakeInitialUrl,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &[
            "55 41 56 56 57 53 48 81 EC 90 00 00 00 48 8D AC 24 80 00 00 00 48 C7 45 F8 FE FF FF FF 48 89 D6 48 89 CF",
        ],
    },
    Signature {
        site: Site::BrowserLoadUrl,
        section: Section::Il2cpp,
        need: Need::Optional,
        offset: 0,
        candidates: &[
            "56 57 55 53 48 83 EC 28 44 89 C5 48 89 D3 48 89 CE 80 3D ? ? ? ? 00 0F 84 ? ? ? ? 48 8B 0D ? ? ? ? E8 ? ? ? ? 48 85 C0 0F 84 ? ? ? ? 48 89 C7 48 89 70 18 48 89 58 10 40 88 68 20",
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::Pattern;

    fn position(site: Site) -> usize {
        SIGNATURES
            .iter()
            .position(|signature| signature.site == site)
            .unwrap()
    }

    #[test]
    fn every_signature_parses() {
        for signature in &SIGNATURES {
            for candidate in signature.candidates {
                assert!(
                    Pattern::parse(candidate).is_ok(),
                    "{:?}: {candidate}",
                    signature.site
                );
            }
        }
    }

    #[test]
    fn server_key_load_is_never_hooked_at_the_function_entry() {
        let site = &SIGNATURES[position(Site::ServerKeyLoad)];
        assert!(
            site.candidates.is_empty() || site.offset != 0,
            "ServerKeyLoad needs the mid-function offset read from the client"
        );
    }

    #[test]
    fn required_sites_come_before_the_sites_that_use_them() {
        let allocator = position(Site::PtrToStringAnsi);
        assert_eq!(SIGNATURES[allocator].need, Need::Required);
        for user in [
            Site::SdkRsaEncrypt,
            Site::MakeInitialUrl,
            Site::BrowserLoadUrl,
        ] {
            assert!(
                allocator < position(user),
                "{user:?} resolves before PtrToStringAnsi"
            );
        }
    }
}
