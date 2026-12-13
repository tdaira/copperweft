//! A short fingerprint for noticing that the contents of a file have changed.
//!
//! # What it is for, and what it is not for
//!
//! It is used **to find accidents and mix-ups**.
//!
//! - a saved project was edited by hand, or was corrupted in transfer
//! - a referenced footprint was swapped out on the library side
//!
//! **It cannot detect tampering.** It has no cryptographic strength.
//! Making different contents with the same fingerprint is easy for a malicious party.
//! Anything stronger (SHA-256) is a change of format: it raises the format version.
//!
//! It is written here, with no dependency, because carrying a cryptography library for this one use
//! would make the dependencies of the permissive layer heavy (DESIGN.md, "Licence layers").
//!
//! Inside it is FNV-1a (64-bit). Short, fast, and the implementation can be read in a few lines.

/// The initial value and the multiplier of FNV-1a (64-bit).
const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// The fingerprint of a string, returned as 16 hexadecimal digits.
///
/// **It is computed over the bytes.** Interpreted as characters, the same contents
/// could give different fingerprints depending on the environment.
pub fn digest_of(text: &str) -> String {
    let mut hash = OFFSET;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_always_gives_the_same_digest() {
        assert_eq!(digest_of("copperweft"), digest_of("copperweft"));
    }

    #[test]
    fn a_different_text_gives_a_different_digest() {
        assert_ne!(digest_of("copperweft"), digest_of("copperwefu"));
    }

    /// **A one-byte difference is not missed.** A coordinate that differs by just 1nm is a different board.
    #[test]
    fn a_single_byte_change_is_caught() {
        let a = digest_of(r#"{"x":"1.000mm"}"#);
        let b = digest_of(r#"{"x":"1.001mm"}"#);
        assert_ne!(a, b);
    }

    #[test]
    fn the_digest_is_a_fixed_width_hex_string() {
        for text in ["", "a", "とても長い日本語の文字列", "{}"] {
            let d = digest_of(text);
            assert_eq!(d.len(), 16, "{text:?} -> {d}");
            assert!(d.chars().all(|c| c.is_ascii_hexdigit()), "{d}");
        }
    }

    /// Even the empty string has a fingerprint. An empty file can be told from "no file".
    #[test]
    fn the_empty_string_has_a_digest() {
        assert_eq!(digest_of(""), format!("{OFFSET:016x}"));
    }

    /// Matches the known values of FNV-1a. **Pins that the formula written here really is FNV.**
    #[test]
    fn it_matches_the_reference_values_for_fnv_1a() {
        // Published values of 64-bit FNV-1a
        assert_eq!(digest_of("a"), "af63dc4c8601ec8c");
        assert_eq!(digest_of("foobar"), "85944171f73967e8");
    }
}
