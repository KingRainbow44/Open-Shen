use super::tables::{INV_SBOX, gf_mul};

const ROUNDS: usize = 10;
pub(super) const ROUND_KEYS_LEN: usize = 16 * (ROUNDS + 1);

/// Starlight's `EncryptMhy`: AES-128 encryption with every step swapped for its inverse.
pub(super) fn inverted_aes(block: [u8; 16], round_keys: &[u8; ROUND_KEYS_LEN]) -> [u8; 16] {
    let mut state = block;
    add_round_key(&mut state, round_keys, 0);
    for round in 1..ROUNDS {
        inv_sub_bytes(&mut state);
        inv_shift_rows(&mut state);
        inv_mix_columns(&mut state);
        add_round_key(&mut state, round_keys, round);
    }

    inv_sub_bytes(&mut state);
    inv_shift_rows(&mut state);
    add_round_key(&mut state, round_keys, ROUNDS);

    state
}

fn add_round_key(state: &mut [u8; 16], round_keys: &[u8; ROUND_KEYS_LEN], round: usize) {
    for (byte, key) in state.iter_mut().zip(&round_keys[16 * round..]) {
        *byte ^= key;
    }
}

fn inv_sub_bytes(state: &mut [u8; 16]) {
    for byte in state {
        *byte = INV_SBOX[usize::from(*byte)];
    }
}

/// The state is column-major (byte `4 * column + row`).
///
/// Row r rotates right by r.
fn inv_shift_rows(state: &mut [u8; 16]) {
    let old = *state;
    for column in 0..4 {
        for row in 0..4 {
            state[4 * column + row] = old[4 * ((column + 4 - row) % 4) + row];
        }
    }
}

fn inv_mix_columns(state: &mut [u8; 16]) {
    for column in state.as_chunks_mut::<4>().0 {
        let [a0, a1, a2, a3] = *column;
        *column = [
            gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9),
            gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13),
            gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11),
            gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14),
        ];
    }
}
