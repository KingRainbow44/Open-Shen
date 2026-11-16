//! Rebuilding a hooked `ntdll` system call stub from its neighbour.

/// `mov r10, rcx; mov eax, <number>` of the next stub, with the number one lower.
pub fn protect_stub_head(neighbour: [u8; 8]) -> [u8; 8] {
    let mut head = neighbour;
    let number = u32::from_le_bytes([neighbour[4], neighbour[5], neighbour[6], neighbour[7]]);
    head[4..].copy_from_slice(&number.wrapping_sub(1).to_le_bytes());
    head
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_stub_head_decrements_the_neighbours_syscall_number() {
        let neighbour = [0x4c, 0x8b, 0xd1, 0xb8, 0x51, 0x00, 0x00, 0x00];
        let head = [0x4c, 0x8b, 0xd1, 0xb8, 0x50, 0x00, 0x00, 0x00];
        assert_eq!(protect_stub_head(neighbour), head);
    }
}
