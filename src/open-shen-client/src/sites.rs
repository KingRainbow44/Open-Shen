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
        offset: 0,
        candidates: &[],
    },
    Signature {
        site: Site::SignCheck,
        section: Section::Text,
        need: Need::Required,
        offset: 0,
        candidates: &[],
    },
    Signature {
        site: Site::PtrToStringAnsi,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &[],
    },
    Signature {
        site: Site::SdkRsaEncrypt,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &[],
    },
    Signature {
        site: Site::MakeInitialUrl,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &[],
    },
    Signature {
        site: Site::BrowserLoadUrl,
        section: Section::Il2cpp,
        need: Need::Optional,
        offset: 0,
        candidates: &[],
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
