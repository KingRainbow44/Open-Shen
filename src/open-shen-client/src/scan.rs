//! Resolving every site's signature inside its section.

use crate::pattern::Pattern;
use crate::sites::{Need, SIGNATURES, Section, Signature};

/// The bytes of one section and the RVA its first byte maps to.
#[derive(Clone, Copy, Debug)]
pub struct SectionView<'a> {
    pub bytes: &'a [u8],
    pub rva: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    Found { rva: u32, candidate: usize },
    Missing,
    Ambiguous { candidate: usize, rvas: Vec<u32> },
}

#[derive(Debug)]
pub struct SiteReport {
    pub signature: &'static Signature,
    pub resolution: Resolution,
}

#[derive(Debug)]
pub struct ScanReport {
    pub sites: Vec<SiteReport>,
}

const AMBIGUOUS_RVAS_SHOWN: usize = 4;

/// The first candidate matching once wins: never the first of several, nor a site past the end.
pub fn resolve(view: &SectionView<'_>, signature: &Signature) -> Resolution {
    let mut ambiguous = None;
    for (candidate, text) in signature.candidates.iter().enumerate() {
        let pattern = Pattern::parse(text).expect("signatures are checked by a unit test");
        let starts: Vec<usize> = pattern
            .find_all(view.bytes)
            .into_iter()
            .filter(|start| start + (signature.offset as usize) < view.bytes.len())
            .collect();
        let rva = |start: usize| view.rva + start as u32 + signature.offset;
        match starts.as_slice() {
            [] => {}
            [start] => {
                return Resolution::Found {
                    rva: rva(*start),
                    candidate,
                };
            }
            _ => {
                ambiguous.get_or_insert_with(|| Resolution::Ambiguous {
                    candidate,
                    rvas: starts
                        .iter()
                        .take(AMBIGUOUS_RVAS_SHOWN)
                        .map(|&start| rva(start))
                        .collect(),
                });
            }
        }
    }
    ambiguous.unwrap_or(Resolution::Missing)
}

impl ScanReport {
    /// Every entry of `SIGNATURES`, in table order.
    pub fn scan(text: &SectionView<'_>, il2cpp: &SectionView<'_>) -> Self {
        let sites = SIGNATURES
            .iter()
            .map(|signature| {
                let view = match signature.section {
                    Section::Text => text,
                    Section::Il2cpp => il2cpp,
                };
                SiteReport {
                    signature,
                    resolution: resolve(view, signature),
                }
            })
            .collect();
        Self { sites }
    }

    pub fn failed_required(&self) -> impl Iterator<Item = &SiteReport> {
        self.sites.iter().filter(|site| {
            site.signature.need == Need::Required
                && !matches!(site.resolution, Resolution::Found { .. })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::Site;

    static ENTRY: Signature = Signature {
        site: Site::SignCheck,
        section: Section::Text,
        need: Need::Required,
        offset: 0,
        candidates: &["48 89 5c 24 ?? 57"],
    };
    static MID: Signature = Signature {
        site: Site::ServerKeyLoad,
        section: Section::Text,
        need: Need::Required,
        offset: 3,
        candidates: &["cc cc"],
    };
    static FALLBACK: Signature = Signature {
        site: Site::MakeInitialUrl,
        section: Section::Il2cpp,
        need: Need::Required,
        offset: 0,
        candidates: &["de ad be ef", "90 90 c3"],
    };
    static OPTIONAL: Signature = Signature {
        site: Site::BrowserLoadUrl,
        section: Section::Il2cpp,
        need: Need::Optional,
        offset: 0,
        candidates: &["de ad"],
    };

    const BYTES: [u8; 16] = [
        0x90, 0x90, 0x48, 0x89, 0x5c, 0x24, 0x08, 0x57, 0xcc, 0xcc, 0x90, 0xcc, 0xcc, 0x90, 0x90,
        0xc3,
    ];
    const VIEW: SectionView<'static> = SectionView {
        bytes: &BYTES,
        rva: 0x1000,
    };

    #[test]
    fn a_single_match_resolves_to_section_rva_plus_start_plus_offset() {
        assert_eq!(
            resolve(&VIEW, &ENTRY),
            Resolution::Found {
                rva: 0x1002,
                candidate: 0
            }
        );
        let one_cc_pair = SectionView {
            bytes: &BYTES[..12],
            rva: 0x2000,
        };
        assert_eq!(
            resolve(&one_cc_pair, &MID),
            Resolution::Found {
                rva: 0x200b,
                candidate: 0
            }
        );
    }

    #[test]
    fn a_match_whose_site_falls_past_its_section_is_not_found() {
        let site_past_the_end = SectionView {
            bytes: &BYTES[..10],
            rva: 0x2000,
        };
        assert_eq!(resolve(&site_past_the_end, &MID), Resolution::Missing);
    }

    #[test]
    fn two_matches_are_reported_as_ambiguous_never_as_the_first() {
        let resolution = resolve(&VIEW, &MID);
        assert_eq!(
            resolution,
            Resolution::Ambiguous {
                candidate: 0,
                rvas: vec![0x100b, 0x100e]
            }
        );
        let later = Signature {
            candidates: &["de ad be ef", "cc cc"],
            ..MID
        };
        assert!(matches!(
            resolve(&VIEW, &later),
            Resolution::Ambiguous { candidate: 1, .. }
        ));
    }

    #[test]
    fn a_later_candidate_is_used_when_an_earlier_one_is_missing() {
        assert_eq!(
            resolve(&VIEW, &FALLBACK),
            Resolution::Found {
                rva: 0x100d,
                candidate: 1
            }
        );
        assert_eq!(resolve(&VIEW, &OPTIONAL), Resolution::Missing);
    }

    #[test]
    fn a_missing_required_site_fails_the_report() {
        let report = ScanReport {
            sites: vec![
                SiteReport {
                    signature: &ENTRY,
                    resolution: resolve(&VIEW, &ENTRY),
                },
                SiteReport {
                    signature: &MID,
                    resolution: resolve(&VIEW, &MID),
                },
                SiteReport {
                    signature: &FALLBACK,
                    resolution: Resolution::Missing,
                },
            ],
        };
        let failed: Vec<Site> = report
            .failed_required()
            .map(|site| site.signature.site)
            .collect();
        assert_eq!(failed, [Site::ServerKeyLoad, Site::MakeInitialUrl]);
    }

    #[test]
    fn a_missing_optional_site_does_not_fail_the_report() {
        let report = ScanReport {
            sites: vec![
                SiteReport {
                    signature: &ENTRY,
                    resolution: resolve(&VIEW, &ENTRY),
                },
                SiteReport {
                    signature: &OPTIONAL,
                    resolution: resolve(&VIEW, &OPTIONAL),
                },
            ],
        };
        assert_eq!(report.failed_required().count(), 0);
    }

    #[test]
    fn a_scan_reports_every_site_in_table_order() {
        let report = ScanReport::scan(&VIEW, &VIEW);
        let sites: Vec<Site> = report
            .sites
            .iter()
            .map(|site| site.signature.site)
            .collect();
        let table: Vec<Site> = SIGNATURES.iter().map(|signature| signature.site).collect();
        assert_eq!(sites, table);
    }
}
