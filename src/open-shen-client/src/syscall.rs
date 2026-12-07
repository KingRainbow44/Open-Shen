//! Rebuilding a hooked `ntdll` system call stub from its neighbour.

/// `mov r10, rcx; mov eax, `: how an x86-64 `ntdll` system call stub starts.
const STUB_PREFIX: [u8; 4] = [0x4c, 0x8b, 0xd1, 0xb8];

/// The stub prefix is intact, so the head is unhooked whatever its system call number.
pub fn is_stub_head(head: [u8; 8]) -> bool {
    head.starts_with(&STUB_PREFIX)
}

/// The neighbour's `mov r10, rcx; mov eax, <number>`, number one lower; `None` if it is no stub.
pub fn protect_stub_head(neighbour: [u8; 8]) -> Option<[u8; 8]> {
    if !is_stub_head(neighbour) {
        return None;
    }

    let mut head = neighbour;
    let number = u32::from_le_bytes([neighbour[4], neighbour[5], neighbour[6], neighbour[7]]);
    head[4..].copy_from_slice(&number.checked_sub(1)?.to_le_bytes());

    Some(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_stub_head_decrements_the_neighbours_syscall_number() {
        let neighbour = [0x4c, 0x8b, 0xd1, 0xb8, 0x51, 0x00, 0x00, 0x00];
        let head = [0x4c, 0x8b, 0xd1, 0xb8, 0x50, 0x00, 0x00, 0x00];
        assert_eq!(protect_stub_head(neighbour), Some(head));
    }

    #[test]
    fn a_head_is_unhooked_while_its_stub_prefix_is_intact() {
        let original = [0x4c, 0x8b, 0xd1, 0xb8, 0x50, 0x00, 0x00, 0x00];
        let renumbered = [0x4c, 0x8b, 0xd1, 0xb8, 0xba, 0x00, 0x00, 0x00];
        let hooked = [0xe9, 0x10, 0x20, 0x30, 0x40, 0x00, 0x00, 0x00];
        assert!(is_stub_head(original));
        assert!(is_stub_head(renumbered));
        assert!(!is_stub_head(hooked));
    }

    #[test]
    fn a_neighbour_that_is_not_a_stub_gives_no_head() {
        let hooked = [0xe9, 0x10, 0x20, 0x30, 0x40, 0x00, 0x00, 0x00];
        assert_eq!(protect_stub_head(hooked), None);
        let number_zero = [0x4c, 0x8b, 0xd1, 0xb8, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(protect_stub_head(number_zero), None);
    }
}
