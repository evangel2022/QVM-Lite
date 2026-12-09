//! CRC-32 (IEEE 802.3) checksums, computed with a 256-entry table built once.
//!
//! The same polynomial as PNG/zlib (`0xEDB88320` reflected) is used, which is
//! well specified and easy to reproduce in a third-party verifier.

use std::sync::OnceLock;

const POLY: u32 = 0xEDB8_8320;

fn table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        let mut i = 0usize;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ POLY
                } else {
                    crc >> 1
                };
                bit += 1;
            }
            t[i] = crc;
            i += 1;
        }
        t
    })
}

/// Compute the CRC-32 of `data`.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let t = table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = (crc >> 8) ^ t[((crc ^ u32::from(b)) & 0xFF) as usize];
    }
    crc ^ 0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known-answer tests from the CRC catalogue.
    #[test]
    fn known_answer_tests() {
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    #[test]
    fn detects_single_bit_flips() {
        let data = b"qvm-lite bytecode integrity";
        let base = crc32(data);
        for i in 0..data.len() {
            for bit in 0..8 {
                let mut copy = *data;
                copy[i] ^= 1 << bit;
                assert_ne!(crc32(&copy), base, "flip {i}:{bit} not detected");
            }
        }
    }
}
