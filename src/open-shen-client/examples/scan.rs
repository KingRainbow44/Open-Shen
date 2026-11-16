//! Offline signature report: `cargo run --release -p open-shen-client --example scan -- <exe>`.

use std::error::Error;
use std::process::ExitCode;
use std::{env, fs};

use iced_x86::{Decoder, DecoderOptions};
use openshen::pe::{PeError, PeHeaders};
use openshen::scan::{Resolution, ScanReport, SectionView};
use openshen::sites::{Section, Site};

/// detour writes a `jmp rel32` at the site and relocates every instruction it overlaps.
const PATCH_LEN: usize = 5;

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let path = env::args_os()
        .nth(1)
        .ok_or("usage: scan <path to the client executable>")?;
    let image = fs::read(&path)?;
    let headers = PeHeaders::parse(&image)?;
    let text = view(&image, &headers, Section::Text)?;
    let il2cpp = view(&image, &headers, Section::Il2cpp)?;
    let report = ScanReport::scan(&text, &il2cpp);
    for site in &report.sites {
        let signature = site.signature;
        let outcome = match &site.resolution {
            Resolution::Found { rva, candidate } if signature.site == Site::ServerKeyLoad => {
                let lengths = relocated_lengths(&text, *rva);
                format!("ok {rva:#x} (candidate {candidate}), relocates {lengths:?} bytes")
            }
            Resolution::Found { rva, candidate } => format!("ok {rva:#x} (candidate {candidate})"),
            Resolution::Missing => "MISSING".to_string(),
            Resolution::Ambiguous { candidate, rvas } => {
                format!("AMBIGUOUS {rvas:#x?} (candidate {candidate})")
            }
        };
        println!(
            "{:?} ({:?}, {}): {outcome}",
            signature.site,
            signature.need,
            signature.section.name()
        );
    }
    Ok(if report.failed_required().next().is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// On disk the section starts at its raw offset; RVAs still count from its virtual address.
fn view<'a>(
    image: &'a [u8],
    headers: &PeHeaders,
    section: Section,
) -> Result<SectionView<'a>, PeError> {
    let header = headers.find(section)?;
    let start = header.raw_offset as usize;
    let bytes = image
        .get(start..start + header.mapped_len())
        .ok_or(PeError::Truncated(image.len()))?;
    Ok(SectionView {
        bytes,
        rva: header.virtual_address,
    })
}

fn relocated_lengths(text: &SectionView<'_>, rva: u32) -> Vec<usize> {
    let start = (rva - text.rva) as usize;
    let mut decoder = Decoder::new(64, &text.bytes[start..], DecoderOptions::NONE);
    let mut lengths = Vec::new();
    while lengths.iter().sum::<usize>() < PATCH_LEN && decoder.can_decode() {
        lengths.push(decoder.decode().len());
    }
    lengths
}
