//! The section table of an AMD64 PE image.

use std::ops::Range;

use crate::sites::Section;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionHeader {
    pub name: [u8; 8],
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeHeaders {
    pub sections: Vec<SectionHeader>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PeError {
    #[error("headers end at byte {0}")]
    Truncated(usize),
    #[error("no MZ signature")]
    NotMz,
    #[error("no PE signature at {0:#x}")]
    NotPe(u32),
    #[error("machine {0:#06x} is not AMD64")]
    Machine(u16),
    #[error("no {0} section")]
    MissingSection(&'static str),
}

impl PeHeaders {
    /// MZ, e_lfanew, PE signature, machine 0x8664, then the table after SizeOfOptionalHeader.
    pub fn parse(headers: &[u8]) -> Result<Self, PeError> {
        let read_u16 = |at: usize| read::<2>(headers, at).map(u16::from_le_bytes);
        let read_u32 = |at: usize| read::<4>(headers, at).map(u32::from_le_bytes);

        if read::<2>(headers, 0)? != *b"MZ" {
            return Err(PeError::NotMz);
        }

        let e_lfanew = read_u32(E_LFANEW_AT)?;
        let pe = e_lfanew as usize;
        if read::<4>(headers, pe)? != *b"PE\0\0" {
            return Err(PeError::NotPe(e_lfanew));
        }

        let coff = pe + 4;
        let machine = read_u16(coff)?;
        if machine != MACHINE_AMD64 {
            return Err(PeError::Machine(machine));
        }

        let count = usize::from(read_u16(coff + 2)?);
        let table = coff + COFF_HEADER_LEN + usize::from(read_u16(coff + 16)?);
        let mut sections = Vec::with_capacity(count);
        for index in 0..count {
            let at = table + index * SECTION_HEADER_LEN;
            sections.push(SectionHeader {
                name: read::<8>(headers, at)?,
                virtual_size: read_u32(at + 8)?,
                virtual_address: read_u32(at + 12)?,
                raw_size: read_u32(at + 16)?,
                raw_offset: read_u32(at + 20)?,
            });
        }
        read::<0>(headers, table + count * SECTION_HEADER_LEN)?;

        Ok(Self { sections })
    }

    pub fn find(&self, section: Section) -> Result<&SectionHeader, PeError> {
        let name = section.name().as_bytes();
        self.sections
            .iter()
            .find(|header| header.name.split(|&byte| byte == 0).next() == Some(name))
            .ok_or(PeError::MissingSection(section.name()))
    }
}

impl SectionHeader {
    pub fn file_range(&self) -> Range<usize> {
        let start = self.raw_offset as usize;
        start..start + self.raw_size as usize
    }

    pub fn mapped_len(&self) -> usize {
        self.virtual_size.min(self.raw_size) as usize
    }
}

const E_LFANEW_AT: usize = 0x3c;
const MACHINE_AMD64: u16 = 0x8664;
const COFF_HEADER_LEN: usize = 20;
const SECTION_HEADER_LEN: usize = 40;

/// `N` bytes at `at`.
///
/// Reading past the end names where the headers stopped.
fn read<const N: usize>(headers: &[u8], at: usize) -> Result<[u8; N], PeError> {
    at.checked_add(N)
        .and_then(|end| headers.get(at..end))
        .map(|bytes| bytes.try_into().expect("the slice is N bytes long"))
        .ok_or(PeError::Truncated(headers.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const E_LFANEW: usize = 0x80;

    /// MZ stub, PE signature at 0x80, COFF header, an optional header of `optional_len` zeros.
    fn image(machine: u16, optional_len: u16, sections: &[(&[u8], [u32; 4])]) -> Vec<u8> {
        let mut bytes = vec![0; E_LFANEW];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&(E_LFANEW as u32).to_le_bytes());
        bytes.extend_from_slice(b"PE\0\0");
        bytes.extend_from_slice(&machine.to_le_bytes());
        bytes.extend_from_slice(&(sections.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&[0; 12]);
        bytes.extend_from_slice(&optional_len.to_le_bytes());
        bytes.extend_from_slice(&[0; 2]);
        bytes.resize(bytes.len() + usize::from(optional_len), 0xee);
        for (name, [virtual_size, virtual_address, raw_size, raw_offset]) in sections {
            let mut padded = [0; 8];
            padded[..name.len()].copy_from_slice(name);
            bytes.extend_from_slice(&padded);
            for field in [virtual_size, virtual_address, raw_size, raw_offset] {
                bytes.extend_from_slice(&field.to_le_bytes());
            }
            bytes.extend_from_slice(&[0; 16]);
        }
        bytes
    }

    #[test]
    fn sections_are_read_from_a_minimal_amd64_image() {
        let bytes = image(
            0x8664,
            0xf0,
            &[
                (b".text", [0x2000, 0x1000, 0x1e00, 0x400]),
                (b"il2cpp", [0x500, 0x4000, 0x600, 0x2200]),
            ],
        );
        let headers = PeHeaders::parse(&bytes).unwrap();
        assert_eq!(headers.sections.len(), 2);
        let text = headers.find(Section::Text).unwrap();
        assert_eq!(&text.name, b".text\0\0\0");
        assert_eq!((text.virtual_address, text.virtual_size), (0x1000, 0x2000));
        assert_eq!(text.file_range(), 0x400..0x2200);
        let il2cpp = headers.find(Section::Il2cpp).unwrap();
        assert_eq!(il2cpp.raw_offset, 0x2200);
    }

    #[test]
    fn the_section_table_is_found_through_size_of_optional_header() {
        let bytes = image(0x8664, 0x10, &[(b"il2cpp", [0x10, 0x3000, 0x10, 0x800])]);
        let headers = PeHeaders::parse(&bytes).unwrap();
        assert_eq!(
            headers.find(Section::Il2cpp).unwrap().virtual_address,
            0x3000
        );
        assert_eq!(
            headers.find(Section::Text),
            Err(PeError::MissingSection(".text"))
        );
    }

    #[test]
    fn a_truncated_section_table_is_an_error() {
        let bytes = image(0x8664, 0xf0, &[(b".text", [1, 2, 3, 4])]);
        let cut = bytes.len() - 1;
        assert_eq!(
            PeHeaders::parse(&bytes[..cut]),
            Err(PeError::Truncated(cut))
        );
        assert_eq!(
            PeHeaders::parse(&bytes[..0x3e]),
            Err(PeError::Truncated(0x3e))
        );
        assert_eq!(
            PeHeaders::parse(&bytes[..E_LFANEW + 10]),
            Err(PeError::Truncated(E_LFANEW + 10))
        );
    }

    #[test]
    fn a_non_amd64_image_is_rejected() {
        let bytes = image(0x014c, 0xe0, &[]);
        assert_eq!(PeHeaders::parse(&bytes), Err(PeError::Machine(0x014c)));
        let mut not_mz = bytes.clone();
        not_mz[0] = b'X';
        assert_eq!(PeHeaders::parse(&not_mz), Err(PeError::NotMz));
        let mut not_pe = bytes;
        not_pe[E_LFANEW] = b'X';
        assert_eq!(
            PeHeaders::parse(&not_pe),
            Err(PeError::NotPe(E_LFANEW as u32))
        );
    }

    #[test]
    fn mapped_length_is_the_smaller_of_virtual_and_raw_size() {
        let header = |virtual_size, raw_size| SectionHeader {
            name: *b".text\0\0\0",
            virtual_address: 0x1000,
            virtual_size,
            raw_offset: 0x400,
            raw_size,
        };
        assert_eq!(header(0x2096, 0x2200).mapped_len(), 0x2096);
        assert_eq!(header(0x3000, 0x2200).mapped_len(), 0x2200);
    }
}
