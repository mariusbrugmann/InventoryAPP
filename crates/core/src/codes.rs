//! Short random codes that people read aloud, type and print.

/// No 0/O or 1/I. 32 characters, so one random byte maps on without bias.
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// Bytes of a v4 UUID that are fully random (6 and 8 carry the version and variant).
const RANDOM_BYTES: [usize; 14] = [0, 1, 2, 3, 4, 5, 7, 9, 10, 11, 12, 13, 14, 15];

/// Cryptographically random; five bits per character.
pub fn random_code(len: usize) -> String {
    let mut out = String::with_capacity(len);
    while out.len() < len {
        let id = uuid::Uuid::new_v4();
        let bytes = id.as_bytes();
        out.extend(RANDOM_BYTES.iter().take(len - out.len()).map(|&i| ALPHABET[bytes[i] as usize % 32] as char));
    }
    out
}

/// Two characters, printed at the front of every receipt number.
pub fn register_code() -> String {
    random_code(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_have_the_length_and_alphabet() {
        for len in [0, 2, 14, 15, 40] {
            let code = random_code(len);
            assert_eq!(code.len(), len);
            assert!(code.bytes().all(|b| ALPHABET.contains(&b)));
        }
        assert_ne!(random_code(20), random_code(20));
    }
}
